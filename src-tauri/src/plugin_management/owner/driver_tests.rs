use super::*;
use crate::{
    plugin_integrity::IntegrityLimits,
    plugin_registry::{
        BlockedActivationPolicy, BundledChoiceEdit, BundledComponent, EnablementWriteKind,
        Registry, RegistryCapacity, RegistryLimits, RegistryWorkerFault,
    },
};
use std::{
    future::Future,
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

fn run(test: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut test = std::pin::pin!(test);
        loop {
            assert!(Instant::now() < deadline, "driver test timed out");
            let progress =
                std::future::poll_fn(|context| Poll::Ready(test.as_mut().poll(context))).await;
            if progress.is_ready() {
                break;
            }
            tokio::task::yield_now().await;
        }
    });
}

async fn session(path: &std::path::Path, configured: bool) -> RegistrySession {
    let limits = RegistryLimits {
        integrity: IntegrityLimits::default(),
        max_rows: 512,
        max_snapshot_bytes: 1024 * 1024,
        max_text_bytes: 65536,
        max_location_bytes: 4096,
        max_review_items: 100,
    };
    let session = Registry::create(
        path.to_owned(),
        limits,
        RegistryCapacity::with_observers(8, 2, 1).unwrap(),
    )
    .await
    .unwrap();
    if configured {
        session.handle.ensure_bundled_configuration().await.unwrap();
    }
    session
}

fn tag(attempt: u64) -> Tag {
    Tag {
        service: ServiceId::parse("11111111111111111111111111111111").unwrap(),
        document: DocumentId::parse("22222222222222222222222222222222").unwrap(),
        attempt: Counter::new(attempt).unwrap(),
    }
}

fn choices(expected: bool, enabled: bool) -> planner::WriteIntent {
    planner::WriteIntent::Choices(vec![BundledChoiceEdit {
        component: BundledComponent::BasicMenu,
        expected,
        enabled,
    }])
}

async fn completion(driver: &mut Driver) -> Completion {
    loop {
        if let Some(completion) = driver.poll() {
            return completion;
        }
        tokio::task::yield_now().await;
    }
}

async fn read(driver: &mut Driver, attempt: u64) -> Option<BundledManagementRead> {
    let expected = tag(attempt);
    driver.start(expected.clone(), Operation::Read).unwrap();
    let result = completion(driver).await;
    assert_eq!(result.tag, expected);
    assert!(!driver.pending());
    match result.output {
        Output::Read(result) => result.unwrap(),
        _ => panic!("expected read"),
    }
}

fn assert_write(output: Output, expected: wire::Durable, expected_invalidated: bool) {
    match output {
        Output::Write {
            durable,
            invalidated,
        } => {
            assert_eq!(durable, expected);
            assert_eq!(invalidated, expected_invalidated);
        }
        _ => panic!("expected write"),
    }
}

#[test]
fn configured_reads_choice_noop_policy_and_retry_keep_exact_revisions() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let session = session(&dir.path().join("db"), true).await;
        let mut driver = Driver::new(session, Handle::current()).unwrap();
        let initial = read(&mut driver, 1).await.unwrap();
        assert_eq!(initial.choices.stamp.revision().value(), 1);
        assert!(initial.choices.editor_enabled && initial.choices.menu_enabled);
        assert_eq!(
            initial.blocked_activation_policy,
            BlockedActivationPolicy::Automatic
        );
        let mut stamp = initial.choices.stamp;
        for (attempt, intent, revision) in [
            (2, choices(true, false), 2),
            (3, choices(false, false), 3),
            (
                4,
                planner::WriteIntent::Policy {
                    expected: BlockedActivationPolicy::Automatic,
                    policy: BlockedActivationPolicy::Manual,
                },
                4,
            ),
            (5, planner::WriteIntent::None, 4),
        ] {
            let retry = matches!(&intent, planner::WriteIntent::None);
            driver
                .start(tag(attempt), Operation::Write { stamp, intent })
                .unwrap();
            let result = completion(&mut driver).await;
            assert_eq!(result.tag, tag(attempt));
            let expected = if retry {
                wire::Durable::NotNeeded {}
            } else {
                wire::Durable::Saved {
                    revision: Counter::new(revision).unwrap(),
                }
            };
            assert_write(result.output, expected, false);
            let saved = read(&mut driver, attempt + 10).await.unwrap();
            assert_eq!(saved.choices.stamp.revision().value(), revision as i64);
            assert!(saved.choices.editor_enabled);
            assert!(!saved.choices.menu_enabled);
            assert_eq!(
                saved.blocked_activation_policy,
                if revision < 4 {
                    BlockedActivationPolicy::Automatic
                } else {
                    BlockedActivationPolicy::Manual
                }
            );
            stamp = saved.choices.stamp;
        }
        assert!(driver.is_valid());
        let (completion, result) = driver.shutdown().await;
        assert!(completion.is_none());
        result.unwrap();
    });
}

#[test]
fn unconfigured_read_never_initializes_and_observer_is_reserved_upfront() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let session = session(&dir.path().join("db"), false).await;
        let mut driver = Driver::new(session, Handle::current()).unwrap();
        assert!(matches!(
            driver.session.handle.observe_validity(),
            Err(RegistryError::LimitExceeded(_))
        ));
        assert!(read(&mut driver, 1).await.is_none());
        assert!(read(&mut driver, 2).await.is_none());
        driver.shutdown().await.1.unwrap();
    });
}

#[test]
fn constructor_refuses_missing_observer_capacity() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let session = session(&dir.path().join("db"), true).await;
        let observer = session.handle.observe_validity().unwrap();
        assert!(matches!(
            Driver::new(session, Handle::current()),
            Err(RegistryError::LimitExceeded(_))
        ));
        drop(observer);
    });
}

#[test]
fn busy_and_requester_drop_retain_one_original_tagged_task_until_shutdown_drain() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let session = session(&dir.path().join("db"), true).await;
        let mut driver = Driver::new(session, Handle::current()).unwrap();
        let stamp = read(&mut driver, 1).await.unwrap().choices.stamp;
        let mut requester = Box::pin(async {
            driver
                .start(
                    tag(2),
                    Operation::Write {
                        stamp,
                        intent: choices(true, false),
                    },
                )
                .unwrap();
            std::future::pending::<()>().await;
        });
        let mut context = Context::from_waker(Waker::noop());
        assert!(matches!(
            requester.as_mut().poll(&mut context),
            Poll::Pending
        ));
        drop(requester);
        assert!(driver.pending());
        assert_eq!(
            driver.start(tag(3), Operation::Read),
            Err(ProtocolError::Busy)
        );
        assert!(
            driver.poll().is_none(),
            "current-thread task has not run yet"
        );
        let (completion, result) = driver.shutdown().await;
        result.unwrap();
        let completion = completion.unwrap();
        assert_eq!(completion.tag, tag(2));
        assert_write(
            completion.output,
            wire::Durable::Saved {
                revision: Counter::new(2).unwrap(),
            },
            false,
        );
    });
}

#[test]
fn stale_original_stamp_and_foreign_service_stamp_conflict_without_invalidating() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let first = session(&dir.path().join("first"), true).await;
        let foreign = session(&dir.path().join("foreign"), true).await;
        let foreign_stamp = foreign
            .handle
            .read_bundled_management()
            .await
            .unwrap()
            .unwrap()
            .choices
            .stamp;
        let foreign_stamp = foreign
            .handle
            .set_blocked_activation_policy(
                foreign_stamp,
                BlockedActivationPolicy::Automatic,
                BlockedActivationPolicy::Automatic,
            )
            .await
            .unwrap()
            .stamp;
        assert_eq!(foreign_stamp.revision().value(), 2);
        let mut driver = Driver::new(first, Handle::current()).unwrap();
        let original = read(&mut driver, 1).await.unwrap().choices.stamp;
        driver
            .start(
                tag(2),
                Operation::Write {
                    stamp: original.clone(),
                    intent: choices(true, true),
                },
            )
            .unwrap();
        assert_write(
            completion(&mut driver).await.output,
            wire::Durable::Saved {
                revision: Counter::new(2).unwrap(),
            },
            false,
        );
        for (attempt, stamp) in [(3, original), (4, foreign_stamp)] {
            driver
                .start(
                    tag(attempt),
                    Operation::Write {
                        stamp,
                        intent: choices(true, false),
                    },
                )
                .unwrap();
            assert_write(
                completion(&mut driver).await.output,
                wire::Durable::Conflict {},
                false,
            );
            assert!(driver.is_valid());
        }
        assert_eq!(
            read(&mut driver, 5)
                .await
                .unwrap()
                .choices
                .stamp
                .revision()
                .value(),
            2
        );
        driver.shutdown().await.1.unwrap();
        foreign.owner.shutdown().await.unwrap();
    });
}

#[test]
fn actual_worker_faults_distinguish_transaction_invalidation_from_completion_loss() {
    run(async {
        for policy in [false, true] {
            for fault in [
                RegistryWorkerFault::DeferredConstraintCommitFailure,
                RegistryWorkerFault::DropWriteCompletion,
            ] {
                let dir = tempfile::tempdir().unwrap();
                let session = session(&dir.path().join("db"), true).await;
                let mut driver = Driver::new(session, Handle::current()).unwrap();
                let stamp = read(&mut driver, 1).await.unwrap().choices.stamp;
                let kind = if policy {
                    EnablementWriteKind::BlockedActivationPolicy
                } else {
                    EnablementWriteKind::BundledBatch
                };
                let guard = driver
                    .session
                    .handle
                    .arm_worker_fault(kind, stamp.clone(), fault)
                    .unwrap();
                let intent = if policy {
                    planner::WriteIntent::Policy {
                        expected: BlockedActivationPolicy::Automatic,
                        policy: BlockedActivationPolicy::Manual,
                    }
                } else {
                    choices(true, false)
                };
                driver
                    .start(tag(2), Operation::Write { stamp, intent })
                    .unwrap();
                let transaction = fault == RegistryWorkerFault::DeferredConstraintCommitFailure;
                let kind = if transaction {
                    wire::Uncertainty::Transaction
                } else {
                    wire::Uncertainty::Completion
                };
                assert_write(
                    completion(&mut driver).await.output,
                    wire::Durable::Unknown { kind },
                    transaction,
                );
                assert!(guard.is_admitted());
                assert_eq!(driver.is_valid(), !transaction);
                if !transaction {
                    let saved = read(&mut driver, 3).await.unwrap();
                    assert_eq!(saved.choices.stamp.revision().value(), 2);
                    assert_eq!(saved.choices.menu_enabled, policy);
                    assert_eq!(
                        saved.blocked_activation_policy,
                        if policy {
                            BlockedActivationPolicy::Manual
                        } else {
                            BlockedActivationPolicy::Automatic
                        }
                    );
                }
                driver.shutdown().await.1.unwrap();
            }
        }
    });
}

#[test]
fn later_service_invalidation_cannot_rewrite_retained_saved_completion() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let session = session(&dir.path().join("db"), true).await;
        let mut driver = Driver::new(session, Handle::current()).unwrap();
        let stamp = read(&mut driver, 1).await.unwrap().choices.stamp;
        driver
            .start(
                tag(2),
                Operation::Write {
                    stamp,
                    intent: choices(true, false),
                },
            )
            .unwrap();
        (&mut driver.pending.as_mut().unwrap().task).await.unwrap();
        assert!(driver.pending());
        assert_eq!(
            driver.start(tag(3), Operation::Read),
            Err(ProtocolError::Busy)
        );
        let saved = driver
            .session
            .handle
            .read_bundled_management()
            .await
            .unwrap()
            .unwrap();
        let stamp = saved.choices.stamp;
        let guard = driver
            .session
            .handle
            .arm_worker_fault(
                EnablementWriteKind::BlockedActivationPolicy,
                stamp.clone(),
                RegistryWorkerFault::DeferredConstraintCommitFailure,
            )
            .unwrap();
        let result = driver
            .session
            .handle
            .set_blocked_activation_policy(
                stamp,
                BlockedActivationPolicy::Automatic,
                BlockedActivationPolicy::Manual,
            )
            .await;
        assert!(matches!(result, Err(RegistryError::OutcomeUnknown(_))));
        assert!(guard.is_admitted());
        assert!(
            !driver.is_valid(),
            "original observer sees invalidation before poll"
        );
        let completion = driver.poll().unwrap();
        assert_eq!(completion.tag, tag(2));
        assert_write(
            completion.output,
            wire::Durable::Saved {
                revision: Counter::new(2).unwrap(),
            },
            true,
        );
        // The test already joined the retained task; poll retired it before shutdown.
        driver.shutdown().await.1.unwrap();
    });
}

#[test]
fn mapper_preserves_saved_even_when_invalid_and_classifies_errors_without_text_parsing() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let session = session(&dir.path().join("db"), true).await;
        let stamp = session
            .handle
            .read_bundled_management()
            .await
            .unwrap()
            .unwrap()
            .choices
            .stamp;
        assert_write(
            map_write(Ok(Some(stamp)), true),
            wire::Durable::Saved {
                revision: Counter::new(1).unwrap(),
            },
            true,
        );
        for (error, durable, invalidated) in [
            (
                RegistryError::transaction_unknown("anything".into()),
                wire::Durable::Unknown {
                    kind: wire::Uncertainty::Transaction,
                },
                true,
            ),
            (
                RegistryError::completion_unknown("transaction is only text".into()),
                wire::Durable::Unknown {
                    kind: wire::Uncertainty::Completion,
                },
                false,
            ),
            (
                RegistryError::publication_unknown("impossible for bundled writes".into()),
                wire::Durable::Unknown {
                    kind: wire::Uncertainty::Completion,
                },
                false,
            ),
            (
                RegistryError::Conflict("stale".into()),
                wire::Durable::Conflict {},
                false,
            ),
            (
                RegistryError::VersionConflict("version".into()),
                wire::Durable::Conflict {},
                false,
            ),
            (
                RegistryError::Unavailable("queue refused".into()),
                wire::Durable::KnownFailed {},
                false,
            ),
            (
                RegistryError::InvalidInput("bad edit".into()),
                wire::Durable::KnownFailed {},
                false,
            ),
            (
                RegistryError::RecoveryRequired("invalid domain".into()),
                wire::Durable::KnownFailed {},
                true,
            ),
        ] {
            assert_write(map_write(Err(error), false), durable, invalidated);
        }
        session.owner.shutdown().await.unwrap();
    });
}

#[test]
fn panicked_task_is_not_silently_lost_and_retains_original_operation_and_tag() {
    run(async {
        for write in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let session = session(&dir.path().join("db"), true).await;
            let mut driver = Driver::new(session, Handle::current()).unwrap();
            let (sender, receiver) = oneshot::channel();
            let task = Handle::current().spawn(async move {
                let _sender = sender;
                panic!("injected driver task panic");
            });
            driver.pending = Some(Pending {
                tag: tag(7),
                write,
                receiver,
                task,
            });
            let completion = completion(&mut driver).await;
            assert_eq!(completion.tag, tag(7));
            if write {
                assert_write(
                    completion.output,
                    wire::Durable::Unknown {
                        kind: wire::Uncertainty::Completion,
                    },
                    false,
                );
            } else {
                assert!(matches!(
                    completion.output,
                    Output::Read(Err(RegistryError::Unavailable(_)))
                ));
            }
            assert!(driver.is_valid());
            assert!(!driver.pending());
            assert!(driver.poll().is_none());
            driver.shutdown().await.1.unwrap();
        }
    });
}

#[test]
fn cancelled_shutdown_does_not_abort_owned_task_or_claim_completion() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let session = session(&dir.path().join("db"), true).await;
        let mut driver = Driver::new(session, Handle::current()).unwrap();
        let (sender, receiver) = oneshot::channel();
        let (release, wait) = oneshot::channel();
        let (finished, done) = oneshot::channel();
        let task = Handle::current().spawn(async move {
            wait.await.unwrap();
            let _ = sender.send(lost_completion(true));
            let _ = finished.send(());
        });
        driver.pending = Some(Pending {
            tag: tag(1),
            write: true,
            receiver,
            task,
        });
        let mut shutdown = Box::pin(driver.shutdown());
        let mut context = Context::from_waker(Waker::noop());
        assert!(matches!(
            shutdown.as_mut().poll(&mut context),
            Poll::Pending
        ));
        drop(shutdown);
        release.send(()).unwrap();
        done.await.expect("dropping shutdown must not abort task");
    });
}
