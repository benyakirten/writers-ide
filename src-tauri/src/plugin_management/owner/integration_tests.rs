use super::*;
use crate::plugin_integrity::IntegrityLimits;
use crate::plugin_registry::{Registry, RegistryCapacity, RegistryLimits};
use serde_json::json;
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
struct Time(Rc<Cell<u64>>);
impl Clock for Time {
    fn now_ms(&self) -> u64 {
        self.0.get()
    }
}
struct Ids(u128);
impl IdSource for Ids {
    fn next128(&mut self) -> [u8; 16] {
        self.0 += 1;
        self.0.to_be_bytes()
    }
}
type TestOwner = Owner<Time, Ids>;

#[test]
fn large_receipt_requires_the_protected_full_read_reservation() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("large-result")).await;
        let _caller = attached(&mut owner).await;
        let binding = owner.binding().unwrap();
        let text = wire::Nullable(Some(wire::Diagnostic::new(&"\0".repeat(512)).unwrap()));
        let outcome = wire::ComponentOutcome {
            outcome: wire::Outcome::Unchanged,
            activation_id: wire::Nullable(None),
        };
        let body = wire::ReplyBody::Receipt {
            receipt: wire::Receipt {
                sequence: Counter::new(1).unwrap(),
                result_version: Counter::new(3).unwrap(),
                admission: wire::Admission::Admitted {},
                durable: wire::Durable::Saved {
                    revision: Counter::new(2).unwrap(),
                },
                runtime: wire::Runtime::Complete {
                    outcomes: wire::RuntimeOutcomes {
                        editor_integration: outcome.clone(),
                        basic_menu: outcome,
                    },
                },
                diagnostics: wire::Diagnostics {
                    global: text.clone(),
                    editor_integration: text.clone(),
                    basic_menu: text,
                },
            },
        };
        let ordinary = owner.reserve_call(false).unwrap();
        let delivery = owner
            .encode_reply(&binding, body.clone(), Some(ordinary))
            .unwrap();
        assert!(delivery.bytes.len() > wire::CONTROL_CAP);
        drop(delivery);
        let usage = owner.capacity.usage();
        let control = owner.reserve_call(true).unwrap();
        assert!(matches!(
            owner.encode_reply(&binding, body.clone(), Some(control)),
            Err(ProtocolError::LimitExceeded)
        ));
        assert_eq!(owner.capacity.usage(), usage);
        let full = owner.capacity.reserve_full_read_call().unwrap();
        let delivery = owner
            .encode_reply(&binding, body.clone(), Some(full))
            .unwrap();
        assert!(delivery.bytes.len() > wire::CONTROL_CAP);
        assert!(delivery.bytes.len() <= wire::REPLY_CAP);
        let decoded: wire::Reply = serde_json::from_slice(&delivery.bytes).unwrap();
        assert_eq!(decoded.body, body);
        assert_eq!(owner.capacity.usage().full_read_calls, 1);
        drop(delivery);
        assert_eq!(owner.capacity.usage(), usage);
    });
}

#[test]
fn attachment_and_reconnection_deliver_fresh_usable_renewal_challenges() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("renewal")).await;
        let native = owner.register_workspace().unwrap();
        let attach = wire::AttachRequest {
            version: wire::ProtocolVersion,
            operation: wire::AttachOperation::Attach {
                catalog: wire::Catalog::compiled(),
            },
        };
        owner
            .attach(&native, &wire::encode(&attach, wire::CONTROL_CAP).unwrap())
            .unwrap();
        let wire::ReplyBody::Attached { attached } = reply(&mut owner).await.body else {
            panic!("attached reply");
        };
        let initial_challenge = attached.renewal_challenge;
        let observation = observation(attached.saved.revision, 0);
        send(
            &mut owner,
            &native,
            wire::Operation::Observe {
                observation: observation.clone(),
            },
        );
        reply(&mut owner).await;
        let binding = owner.binding().unwrap();
        owner.synchronize(&native, &binding).unwrap();
        assert!(owner.lease_deadline.is_none());
        let renewed = send(
            &mut owner,
            &native,
            wire::Operation::Renew {
                challenge: initial_challenge.clone(),
                request_sequence: Counter::new(1).unwrap(),
            },
        )
        .unwrap();
        let wire::ReplyBody::Renewed {
            challenge: next_challenge,
            ..
        } = renewed.body
        else {
            panic!("renewed reply");
        };
        let old_frame = raw(&owner, wire::Operation::Status {});
        let reconnect = wire::ReattachRequest {
            version: wire::ProtocolVersion,
            service: owner.service.clone(),
            document: owner.document.clone(),
            operation: wire::ReattachOperation::Reattach {},
        };
        owner
            .reattach(
                &native,
                &wire::encode(&reconnect, wire::CONTROL_CAP).unwrap(),
            )
            .unwrap();
        let wire::ReplyBody::Attached { attached } = reply(&mut owner).await.body else {
            panic!("reattached reply");
        };
        assert_ne!(attached.renewal_challenge, initial_challenge);
        assert_ne!(attached.renewal_challenge, next_challenge);
        assert!(owner.lease_deadline.is_none());
        assert!(matches!(
            owner.request(&native, &old_frame),
            Err(ProtocolError::Stale)
        ));
        send(
            &mut owner,
            &native,
            wire::Operation::Observe { observation },
        );
        reply(&mut owner).await;
        let binding = owner.binding().unwrap();
        owner.synchronize(&native, &binding).unwrap();
        for challenge in [initial_challenge, next_challenge] {
            let stale = raw(
                &owner,
                wire::Operation::Renew {
                    challenge,
                    request_sequence: Counter::new(2).unwrap(),
                },
            );
            assert!(matches!(
                owner.request(&native, &stale),
                Err(ProtocolError::Stale)
            ));
            assert!(owner.lease_deadline.is_none());
        }
        send(
            &mut owner,
            &native,
            wire::Operation::Renew {
                challenge: attached.renewal_challenge,
                request_sequence: Counter::new(2).unwrap(),
            },
        );
        assert!(owner.authority.may_start(&native, &binding));
    });
}

#[test]
fn result_queries_deliver_full_receipts_and_share_one_slot_with_status() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("full-result")).await;
        let native = attached(&mut owner).await;
        let id = review(
            &mut owner,
            &native,
            wire::ReviewRequest::Choice {
                component: Component::BasicMenu,
                enabled: false,
            },
        )
        .await;
        let execution = admit(&mut owner, &native, id).await;
        written(&mut owner).await;
        let execute = take_execute(&mut owner);
        let wire::EventBody::Execute {
            source_revision, ..
        } = execute.body
        else {
            unreachable!();
        };
        let affected = wire::ComponentOutcome {
            outcome: wire::Outcome::Unchanged,
            activation_id: wire::Nullable(Some(
                wire::ActivationId::new(&"\0".repeat(128)).unwrap(),
            )),
        };
        let text = wire::Nullable(Some(wire::Diagnostic::new(&"\0".repeat(512)).unwrap()));
        let diagnostics = wire::Diagnostics {
            global: text.clone(),
            editor_integration: text.clone(),
            basic_menu: text,
        };
        send(
            &mut owner,
            &native,
            wire::Operation::Applied {
                action: execution.action,
                execution_sequence: execution.execution_sequence,
                delivery_sequence: execute.delivery_sequence,
                fence: execution.fence,
                source_revision,
                report: wire::Report {
                    editor_integration: affected.clone(),
                    basic_menu: affected,
                    complete: true,
                    diagnostics: diagnostics.clone(),
                },
            },
        );
        let result_frame = raw(
            &owner,
            wire::Operation::Result {
                sequence: Counter::new(1).unwrap(),
            },
        );
        let (delivery, _) = owner.request(&native, &result_frame).unwrap();
        let delivery = delivery.unwrap();
        assert!(delivery.bytes.len() > wire::CONTROL_CAP);
        assert!(delivery.bytes.len() <= wire::REPLY_CAP);
        let reply: wire::Reply = serde_json::from_slice(&delivery.bytes).unwrap();
        let wire::ReplyBody::Receipt { receipt } = reply.body else {
            panic!("receipt");
        };
        assert_eq!(receipt.diagnostics, diagnostics);
        assert!(matches!(receipt.runtime, wire::Runtime::Complete { .. }));
        let held = owner.capacity.usage();
        assert_eq!(held.full_read_calls, 1);
        assert!(matches!(
            owner.request(&native, &result_frame),
            Err(ProtocolError::Busy)
        ));
        let status_frame = raw(&owner, wire::Operation::Status {});
        assert!(matches!(
            owner.request(&native, &status_frame),
            Err(ProtocolError::Busy)
        ));
        assert_eq!(owner.capacity.usage(), held);
        send(
            &mut owner,
            &native,
            wire::Operation::ResultAck {
                sequence: receipt.sequence,
                result_version: receipt.result_version,
            },
        );
        send(
            &mut owner,
            &native,
            wire::Operation::StatusAck {
                delivery_sequence: execute.delivery_sequence,
            },
        );
        assert_eq!(owner.capacity.usage(), held);
        drop(delivery);
        assert_eq!(owner.capacity.usage().full_read_calls, 0);
        let (again, _) = owner.request(&native, &result_frame).unwrap();
        let again: wire::Reply = serde_json::from_slice(&again.unwrap().bytes).unwrap();
        assert_eq!(again.body, wire::ReplyBody::Receipt { receipt });
    });
}

#[test]
fn rejected_full_read_requests_release_both_slot_and_call_capacity() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("rejected-read")).await;
        let native = attached(&mut owner).await;
        let usage = owner.capacity.usage();
        let valid = raw(&owner, wire::Operation::Status {});
        let mut foreign = authority::Authority::new(Time::default(), owner.service.clone());
        let foreign = foreign.register_workspace(owner.document.clone()).unwrap();
        assert!(matches!(
            owner.request(&foreign, &valid),
            Err(ProtocolError::Stale)
        ));
        assert_eq!(owner.capacity.usage(), usage);
        let mut unknown: serde_json::Value = serde_json::from_slice(&valid).unwrap();
        unknown["operation"]["unexpected"] = json!(true);
        let invalid = serde_json::to_vec(&unknown).unwrap();
        assert!(matches!(
            owner.request(&native, &invalid),
            Err(ProtocolError::InvalidInput)
        ));
        assert_eq!(owner.capacity.usage(), usage);
        let mut oversized = valid.clone();
        oversized.resize(wire::CONTROL_CAP + 1, b' ');
        assert!(matches!(
            owner.request(&native, &oversized),
            Err(ProtocolError::LimitExceeded)
        ));
        assert_eq!(owner.capacity.usage(), usage);
        let mut invalid_status = owner.status().unwrap();
        invalid_status.basic_menu.blockers = wire::List(vec![wire::BlockerCode::Disabled; 9]);
        let full = owner.capacity.reserve_full_read_call().unwrap();
        let binding = owner.binding().unwrap();
        assert!(owner
            .encode_reply(
                &binding,
                wire::ReplyBody::Status {
                    status: invalid_status
                },
                Some(full)
            )
            .is_err());
        assert_eq!(owner.capacity.usage(), usage);
        let (delivery, _) = owner.request(&native, &valid).unwrap();
        assert_eq!(owner.capacity.usage().full_read_calls, 1);
        drop(delivery);
        assert_eq!(owner.capacity.usage(), usage);
    });
}

#[test]
fn full_status_remains_available_under_ordinary_call_pressure() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("full-status")).await;
        let native = attached(&mut owner).await;
        owner.request_recheck().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while owner.action.is_none() && Instant::now() < deadline {
            owner.poll().unwrap();
            tokio::task::yield_now().await;
        }
        let wire::EventBody::Prepare {
            binding: execution, ..
        } = event(&mut owner).body
        else {
            panic!("prepare");
        };
        send(
            &mut owner,
            &native,
            wire::Operation::PrepareAck {
                action: execution.action.clone(),
                execution_sequence: execution.execution_sequence,
                fence: execution.fence.clone(),
                generation: execution.expected_generation,
                accepted: true,
            },
        );
        reply(&mut owner).await;
        let execute = take_execute(&mut owner);
        let wire::EventBody::Execute {
            source_revision, ..
        } = execute.body
        else {
            unreachable!();
        };
        let editor_id = wire::ActivationId::new(&"\0".repeat(128)).unwrap();
        let menu_id = wire::ActivationId::new(&"\u{0001}".repeat(128)).unwrap();
        send(
            &mut owner,
            &native,
            wire::Operation::Applied {
                action: execution.action,
                execution_sequence: execution.execution_sequence,
                delivery_sequence: execute.delivery_sequence,
                fence: execution.fence,
                source_revision,
                report: wire::Report {
                    editor_integration: wire::ComponentOutcome {
                        outcome: wire::Outcome::Started,
                        activation_id: wire::Nullable(Some(editor_id.clone())),
                    },
                    basic_menu: wire::ComponentOutcome {
                        outcome: wire::Outcome::Started,
                        activation_id: wire::Nullable(Some(menu_id.clone())),
                    },
                    complete: true,
                    diagnostics: diagnostics(),
                },
            },
        );
        let mut observation = observation(source_revision, 1);
        observation.0.execution_highwater = execution.execution_sequence;
        for (instance, activation_id) in [
            (&mut observation.0.editor_integration, editor_id.clone()),
            (&mut observation.0.basic_menu, menu_id),
        ] {
            instance.status = wire::InstanceStatus::Active;
            instance.activation_id = wire::Nullable(Some(activation_id));
            instance.history.setup = wire::Setup::Succeeded;
        }
        observation.0.basic_menu.unavailable_required_publications =
            wire::List(vec![wire::Publication {
                alias: wire::EditorAlias::Editor,
                activation_id: editor_id,
            }]);
        send(
            &mut owner,
            &native,
            wire::Operation::Observe { observation },
        );
        reply(&mut owner).await;
        let ordinary: Vec<_> = (0..capacity::ORDINARY_CALLS)
            .map(|_| owner.reserve_call(false).unwrap())
            .collect();
        let raw = raw(&owner, wire::Operation::Status {});
        let (delivery, _) = owner.request(&native, &raw).unwrap();
        let delivery = delivery.unwrap();
        assert!(delivery.bytes.len() > wire::CONTROL_CAP);
        assert!(delivery.bytes.len() <= wire::REPLY_CAP);
        let full: wire::Reply = serde_json::from_slice(&delivery.bytes).unwrap();
        assert_eq!(
            full.body,
            wire::ReplyBody::Status {
                status: owner.status().unwrap()
            }
        );
        assert_eq!(
            owner.capacity.usage().ordinary_calls,
            capacity::ORDINARY_CALLS
        );
        assert!(matches!(
            owner.request(&native, &raw),
            Err(ProtocolError::Busy)
        ));
        let delivery_sequence = owner.delivery;
        send(
            &mut owner,
            &native,
            wire::Operation::StatusAck { delivery_sequence },
        );
        drop(delivery);
        let (next, _) = owner.request(&native, &raw).unwrap();
        assert!(next.unwrap().bytes.len() > wire::CONTROL_CAP);
        drop(ordinary);
        assert_eq!(owner.capacity.usage().full_read_calls, 0);
    });
}

fn take_execute(owner: &mut TestOwner) -> wire::Event {
    while let Some(delivery) = owner.take_event() {
        let event: wire::Event = serde_json::from_slice(&delivery.bytes).unwrap();
        if matches!(event.body, wire::EventBody::Execute { .. }) {
            return event;
        }
    }
    panic!("execute delivery required");
}

#[test]
fn preparation_expiry_after_read_starts_cannot_write_a_copied_intent() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        for (index, request) in [
            wire::ReviewRequest::Choice {
                component: Component::BasicMenu,
                enabled: false,
            },
            wire::ReviewRequest::Policy {
                policy: Policy::Manual,
            },
        ]
        .into_iter()
        .enumerate()
        {
            let (mut owner, handle) =
                owner_with_handle(&dir.path().join(format!("expiry-{index}"))).await;
            let caller = attached(&mut owner).await;
            let id = review(&mut owner, &caller, request).await;
            send(
                &mut owner,
                &caller,
                wire::Operation::Confirm {
                    review: id,
                    sequence: Counter::new(1).unwrap(),
                    consent: true,
                },
            );
            let wire::EventBody::Prepare { binding, .. } = event(&mut owner).body else {
                panic!("prepare")
            };
            send(
                &mut owner,
                &caller,
                wire::Operation::PrepareAck {
                    action: binding.action,
                    execution_sequence: binding.execution_sequence,
                    fence: binding.fence,
                    generation: binding.expected_generation,
                    accepted: true,
                },
            );
            assert!(owner.reading.is_some());
            owner.clock.0.set(PREPARATION_MS);
            // Poll the real driver without running the owner's later timer sweep.
            // This isolates the completion-first ordering used by Owner::poll().
            let mut completed = false;
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                if let Some(completion) = owner.driver.as_mut().unwrap().poll() {
                    owner.completed(completion).unwrap();
                    completed = true;
                    break;
                }
                tokio::task::yield_now().await;
            }
            assert!(completed);
            assert!(owner.writing.is_none());
            assert!(owner.action.is_none());
            let result = receipt(&mut owner, &caller);
            assert_eq!(
                result.admission,
                wire::Admission::NotAdmitted {
                    reason: wire::RefusalReason::Expired
                }
            );
            assert_eq!(result.durable, wire::Durable::NotAttempted {});
            while let Some(delivery) = owner.take_event() {
                let event: wire::Event = serde_json::from_slice(&delivery.bytes).unwrap();
                assert!(!matches!(event.body, wire::EventBody::Execute { .. }));
            }
            let read = handle.read_bundled_management().await.unwrap().unwrap();
            assert_eq!(read.choices.stamp.revision().value(), 1);
            assert!(read.choices.menu_enabled);
            assert_eq!(
                read.blocked_activation_policy,
                crate::plugin_registry::BlockedActivationPolicy::Automatic
            );
        }
    });
}

#[test]
fn cancelled_shutdown_waiter_preserves_real_drain_for_poll_and_later_waiters() {
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };
    run(async {
        let dir = tempfile::tempdir().unwrap();
        for poll_completion in [false, true] {
            let mut owner = owner(&dir.path().join(format!("drain-{poll_completion}"))).await;
            let caller = attached(&mut owner).await;
            let id = review(
                &mut owner,
                &caller,
                wire::ReviewRequest::Choice {
                    component: Component::BasicMenu,
                    enabled: false,
                },
            )
            .await;
            admit(&mut owner, &caller, id).await;
            owner.native_close(false).unwrap();
            let tag = owner.close_tag.clone().unwrap();
            let bytes = raw(
                &owner,
                wire::Operation::CloseDecision(wire::CloseDecision::Accept {
                    request: tag.request.clone(),
                    document_generation: tag.generation,
                }),
            );
            owner.request(&caller, &bytes).unwrap();
            owner
                .native_complete(lifecycle::Completion::HostCleanup {
                    tag: tag.clone(),
                    success: true,
                })
                .unwrap();
            written(&mut owner).await;
            let saved = receipt(&mut owner, &caller);
            assert!(matches!(saved.durable, wire::Durable::Saved { .. }));
            let (entered, reached) = tokio::sync::oneshot::channel();
            let (release, released) = tokio::sync::oneshot::channel();
            owner.drain_barrier = Some(drain::DrainBarrier {
                entered,
                release: released,
            });
            let mut waiter = Box::pin(owner.shutdown_registry());
            assert!(matches!(
                waiter
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop())),
                Poll::Pending
            ));
            reached.await.unwrap();
            drop(waiter);
            assert!(owner.driver.is_none());
            assert!(owner.drain.is_some());
            owner.poll().unwrap();
            assert!(owner.drain_result.is_none());
            assert!(!owner.registry_drained);
            assert_eq!(
                owner
                    .native_complete(lifecycle::Completion::NativeDrain {
                        tag: tag.clone(),
                        success: true
                    })
                    .unwrap_err(),
                ProtocolError::Busy
            );
            release.send(()).unwrap();
            if poll_completion {
                let deadline = Instant::now() + Duration::from_secs(10);
                while Instant::now() < deadline {
                    owner.poll().unwrap();
                    if owner.drain_result.is_some() {
                        break;
                    }
                    tokio::task::yield_now().await;
                }
                assert!(owner.drain_result.is_some());
            }
            owner.shutdown_registry().await.unwrap();
            owner.shutdown_registry().await.unwrap();
            assert!(owner.registry_drained);
            assert!(owner.drain.is_none());
            assert_eq!(receipt(&mut owner, &caller), saved);
            owner
                .native_complete(lifecycle::Completion::NativeDrain { tag, success: true })
                .unwrap();
        }
    });
}

#[test]
fn held_ordinary_deliveries_cannot_starve_invalidation_controls_or_reorder_status() {
    use crate::plugin_registry::{
        BlockedActivationPolicy, EnablementWriteKind, RegistryWorkerFault,
    };
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let (mut owner, handle) = owner_with_handle(&dir.path().join("control-pressure")).await;
        let _caller = attached(&mut owner).await;
        let mut held = Vec::new();
        for _ in 0..10000 {
            owner
                .emit(wire::EventBody::SavedState {
                    saved: owner.saved.clone().unwrap(),
                })
                .unwrap();
            match owner.take_event() {
                Some(delivery) => held.push(delivery),
                None => break,
            }
        }
        assert!(held.len() < 10000);
        let discarded = owner.event_sequences[0].expect("blocked ordinary status");
        let read = handle.read_bundled_management().await.unwrap().unwrap();
        let guard = handle
            .arm_worker_fault(
                EnablementWriteKind::BlockedActivationPolicy,
                read.choices.stamp.clone(),
                RegistryWorkerFault::DeferredConstraintCommitFailure,
            )
            .unwrap();
        assert!(handle
            .set_blocked_activation_policy(
                read.choices.stamp,
                BlockedActivationPolicy::Automatic,
                BlockedActivationPolicy::Manual
            )
            .await
            .is_err());
        owner.poll().unwrap();
        assert!(owner.invalidated);
        let retire = event(&mut owner);
        assert!(matches!(retire.body, wire::EventBody::Retire { .. }));
        assert!(retire.delivery_sequence > discarded);
        let unavailable = event(&mut owner);
        assert!(matches!(
            unavailable.body,
            wire::EventBody::ServiceUnavailable { .. }
        ));
        assert!(unavailable.delivery_sequence > retire.delivery_sequence);
        assert!(owner.events[0].is_none());
        assert!(!held.is_empty());
        assert!(owner.take_event().is_none());
        drop(held);
        assert!(
            owner.take_event().is_none(),
            "discarded lower sequence must never be sent later"
        );
        drop(guard);
    });
}

#[test]
fn cancelled_native_close_requires_fresh_capture_before_resume() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("db")).await;
        let caller = attached(&mut owner).await;
        owner.native_close(false).unwrap();
        let tag = owner.close_tag.clone().unwrap();
        let bytes = raw(
            &owner,
            wire::Operation::CloseDecision(wire::CloseDecision::Cancel {
                request: tag.request.clone(),
            }),
        );
        let (_, effects) = owner.request(&caller, &bytes).unwrap();
        assert!(effects
            .iter()
            .any(|effect| matches!(effect, lifecycle::Effect::CaptureBeforeResume { .. })));
        assert!(!owner.lifecycle.starts_allowed());
        send(
            &mut owner,
            &caller,
            wire::Operation::Observe {
                observation: observation(Counter::new(1).unwrap(), 1),
            },
        );
        reply(&mut owner).await;
        owner
            .native_complete(lifecycle::Completion::FreshCapture {
                tag,
                generation: Counter::ZERO,
            })
            .unwrap();
        assert!(owner.lifecycle.starts_allowed());
        let bytes = String::from_utf8(raw(&owner, wire::Operation::Status {})).unwrap();
        let escaped = bytes.replace("status", "st\\u0061tus");
        assert!(owner
            .request(&caller, escaped.as_bytes())
            .unwrap()
            .0
            .is_some());
    });
}

#[test]
fn startup_uses_system_lane_without_receipt_write_or_retry() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("db")).await;
        let caller = attached(&mut owner).await;
        owner.request_recheck().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            owner.poll().unwrap();
            if owner.action.is_some() {
                break;
            }
            tokio::task::yield_now().await;
        }
        let wire::EventBody::Prepare { binding, .. } = event(&mut owner).body else {
            panic!("prepare")
        };
        assert_eq!(owner.book().unwrap().highest_reserved(), Counter::ZERO);
        send(
            &mut owner,
            &caller,
            wire::Operation::PrepareAck {
                action: binding.action,
                execution_sequence: binding.execution_sequence,
                fence: binding.fence,
                generation: binding.expected_generation,
                accepted: true,
            },
        );
        reply(&mut owner).await;
        let wire::EventBody::Execute { work, .. } = event(&mut owner).body else {
            panic!("execute")
        };
        assert!(!work.editor_integration.allow_retry && !work.basic_menu.allow_retry);
        assert!(owner.writing.is_none());
        assert_eq!(
            owner.saved.as_ref().unwrap().revision,
            Counter::new(1).unwrap()
        );
        assert_eq!(owner.book().unwrap().highest_reserved(), Counter::ZERO);
    });
}

#[test]
fn changed_observation_during_preparation_read_blocks_admission() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("db")).await;
        let caller = attached(&mut owner).await;
        let id = review(
            &mut owner,
            &caller,
            wire::ReviewRequest::Choice {
                component: Component::BasicMenu,
                enabled: false,
            },
        )
        .await;
        send(
            &mut owner,
            &caller,
            wire::Operation::Confirm {
                review: id,
                sequence: Counter::new(1).unwrap(),
                consent: true,
            },
        );
        let wire::EventBody::Prepare { binding, .. } = event(&mut owner).body else {
            panic!("prepare")
        };
        send(
            &mut owner,
            &caller,
            wire::Operation::PrepareAck {
                action: binding.action,
                execution_sequence: binding.execution_sequence,
                fence: binding.fence,
                generation: binding.expected_generation,
                accepted: true,
            },
        );
        let report = observation(Counter::new(1).unwrap(), 1);
        assert!(send(
            &mut owner,
            &caller,
            wire::Operation::Observe {
                observation: report
            }
        )
        .is_some());
        assert!(matches!(
            reply(&mut owner).await.body,
            wire::ReplyBody::Refused { .. }
        ));
        assert!(matches!(
            receipt(&mut owner, &caller).admission,
            wire::Admission::NotAdmitted { .. }
        ));
        assert!(owner.writing.is_none());
    });
}

#[test]
fn transferred_event_bytes_remain_accounted_and_backpressure_keeps_latest_status() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("db")).await;
        let _caller = attached(&mut owner).await;
        let mut held = Vec::new();
        for _ in 0..10000 {
            owner
                .emit(wire::EventBody::SavedState {
                    saved: owner.saved.clone().unwrap(),
                })
                .unwrap();
            match owner.take_event() {
                Some(delivery) => held.push(delivery),
                None => break,
            }
        }
        assert!(held.len() < 10000);
        assert!(owner.events[0].is_some());
        let usage = owner.capacity.usage();
        let charged = usage.ordinary.encoded
            + usage.ordinary.decoded
            + usage.control.encoded
            + usage.control.decoded;
        assert!(charged <= capacity::PAYLOAD_LIMIT);
        drop(held);
        assert!(owner.take_event().is_some());
    });
}

#[test]
fn preparation_reacquires_real_stamp_and_refuses_changed_durable_state() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let (mut owner, handle) = owner_with_handle(&dir.path().join("db")).await;
        let caller = attached(&mut owner).await;
        let id = review(
            &mut owner,
            &caller,
            wire::ReviewRequest::Choice {
                component: Component::BasicMenu,
                enabled: false,
            },
        )
        .await;
        let stamp = owner.review.as_ref().unwrap().plan.capture.stamp.clone();
        handle
            .apply_bundled_choice_batch(
                stamp,
                vec![crate::plugin_registry::BundledChoiceEdit {
                    component: crate::plugin_registry::BundledComponent::BasicMenu,
                    expected: true,
                    enabled: true,
                }],
            )
            .await
            .unwrap();
        send(
            &mut owner,
            &caller,
            wire::Operation::Confirm {
                review: id,
                sequence: Counter::new(1).unwrap(),
                consent: true,
            },
        );
        let wire::EventBody::Prepare { binding, .. } = event(&mut owner).body else {
            panic!("prepare")
        };
        send(
            &mut owner,
            &caller,
            wire::Operation::PrepareAck {
                action: binding.action,
                execution_sequence: binding.execution_sequence,
                fence: binding.fence,
                generation: binding.expected_generation,
                accepted: true,
            },
        );
        assert!(matches!(
            reply(&mut owner).await.body,
            wire::ReplyBody::Refused { .. }
        ));
        assert!(matches!(
            receipt(&mut owner, &caller).admission,
            wire::Admission::NotAdmitted { .. }
        ));
        assert!(!owner.current);
        assert!(owner.writing.is_none());
        assert_eq!(
            handle
                .read_bundled_management()
                .await
                .unwrap()
                .unwrap()
                .choices
                .stamp
                .revision()
                .value(),
            2
        );
    });
}

#[test]
fn receipt_capacity_requires_latest_terminal_ack_and_never_evicts_preparing() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("db")).await;
        let caller = attached(&mut owner).await;
        for value in 1..=8 {
            let id = review(
                &mut owner,
                &caller,
                wire::ReviewRequest::Policy {
                    policy: Policy::Manual,
                },
            )
            .await;
            send(
                &mut owner,
                &caller,
                wire::Operation::Confirm {
                    review: id.clone(),
                    sequence: Counter::new(value).unwrap(),
                    consent: true,
                },
            );
            send(
                &mut owner,
                &caller,
                wire::Operation::CancelReview { review: id },
            );
            while owner.take_event().is_some() {}
        }
        let id = review(
            &mut owner,
            &caller,
            wire::ReviewRequest::Policy {
                policy: Policy::Manual,
            },
        )
        .await;
        let bytes = raw(
            &owner,
            wire::Operation::Confirm {
                review: id.clone(),
                sequence: Counter::new(9).unwrap(),
                consent: true,
            },
        );
        assert!(matches!(
            owner.request(&caller, &bytes),
            Err(ProtocolError::Busy)
        ));
        let first = receipt(&mut owner, &caller);
        send(
            &mut owner,
            &caller,
            wire::Operation::ResultAck {
                sequence: first.sequence,
                result_version: first.result_version,
            },
        );
        send(
            &mut owner,
            &caller,
            wire::Operation::Confirm {
                review: id,
                sequence: Counter::new(9).unwrap(),
                consent: true,
            },
        );
        assert!(matches!(
            send(
                &mut owner,
                &caller,
                wire::Operation::Result {
                    sequence: Counter::new(1).unwrap()
                }
            )
            .unwrap()
            .body,
            wire::ReplyBody::Expired { .. }
        ));
        send(
            &mut owner,
            &caller,
            wire::Operation::ResultAck {
                sequence: Counter::new(9).unwrap(),
                result_version: Counter::new(1).unwrap(),
            },
        );
        owner.clock.0.set(RECEIPT_MS);
        // Pending native work expires only through its preparation refusal, not receipt eviction.
        let binding = owner.binding().unwrap();
        assert!(matches!(
            owner
                .book()
                .unwrap()
                .result(&binding, Counter::new(9).unwrap())
                .unwrap()
                .admission,
            wire::Admission::Preparing {}
        ));
    });
}

#[test]
fn real_worker_uncertainty_keeps_transaction_invalidation_distinct_from_completion_loss() {
    run(async {
        use crate::plugin_registry::{EnablementWriteKind, RegistryWorkerFault};
        let dir = tempfile::tempdir().unwrap();
        for (index, fault) in [
            RegistryWorkerFault::DeferredConstraintCommitFailure,
            RegistryWorkerFault::DropWriteCompletion,
        ]
        .into_iter()
        .enumerate()
        {
            let (mut owner, handle) =
                owner_with_handle(&dir.path().join(format!("fault-{index}"))).await;
            let caller = attached(&mut owner).await;
            let id = review(
                &mut owner,
                &caller,
                wire::ReviewRequest::Choice {
                    component: Component::BasicMenu,
                    enabled: false,
                },
            )
            .await;
            let stamp = owner.review.as_ref().unwrap().plan.capture.stamp.clone();
            let guard = handle
                .arm_worker_fault(EnablementWriteKind::BundledBatch, stamp, fault)
                .unwrap();
            admit(&mut owner, &caller, id).await;
            owner.request_recheck().unwrap();
            written(&mut owner).await;
            let result = receipt(&mut owner, &caller);
            let transaction = fault == RegistryWorkerFault::DeferredConstraintCommitFailure;
            assert_eq!(
                result.durable,
                wire::Durable::Unknown {
                    kind: if transaction {
                        wire::Uncertainty::Transaction
                    } else {
                        wire::Uncertainty::Completion
                    }
                }
            );
            assert!(matches!(result.runtime, wire::Runtime::Unfinished { .. }));
            assert_eq!(owner.invalidated, transaction);
            assert_eq!(owner.service_cleanup.is_some(), transaction);
            assert!(owner.explicit_recovery_required);
            assert!(!owner.recheck);
            assert_eq!(
                owner.request_recheck().unwrap_err(),
                if transaction {
                    ProtocolError::Unavailable
                } else {
                    ProtocolError::Stale
                }
            );
            assert!(owner.action.is_some());
            assert!(!owner.current);
            drop(guard);
        }
    });
}

#[test]
fn noop_retry_and_policy_keep_distinct_durable_semantics() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        for mode in [0, 1, 2] {
            let mut owner = owner(&dir.path().join(format!("db-{mode}"))).await;
            let caller = attached(&mut owner).await;
            let request = match mode {
                0 => wire::ReviewRequest::Choice {
                    component: Component::BasicMenu,
                    enabled: true,
                },
                1 => {
                    let mut observation = observation(Counter::new(1).unwrap(), 1);
                    observation.0.editor_integration.status = wire::InstanceStatus::Failed;
                    observation.0.editor_integration.history.setup = wire::Setup::Failed;
                    send(
                        &mut owner,
                        &caller,
                        wire::Operation::Observe { observation },
                    );
                    reply(&mut owner).await;
                    wire::ReviewRequest::Retry {
                        target: owner.targets.editor_integration.0.clone().unwrap(),
                    }
                }
                _ => wire::ReviewRequest::Policy {
                    policy: Policy::Manual,
                },
            };
            let id = review(&mut owner, &caller, request).await;
            admit(&mut owner, &caller, id).await;
            written(&mut owner).await;
            let result = receipt(&mut owner, &caller);
            if mode == 1 {
                assert_eq!(result.durable, wire::Durable::NotNeeded {});
            } else {
                assert_eq!(
                    result.durable,
                    wire::Durable::Saved {
                        revision: Counter::new(2).unwrap()
                    }
                );
            }
            if mode == 2 {
                assert_eq!(
                    owner.saved.as_ref().unwrap().blocked_activation_policy,
                    Policy::Manual
                );
                assert!(owner.recheck);
                let action = owner.action.as_ref().unwrap();
                assert!(matches!(action.write, planner::WriteIntent::Policy { .. }));
                while let Some(delivery) = owner.take_event() {
                    let event: wire::Event = serde_json::from_slice(&delivery.bytes).unwrap();
                    if let wire::EventBody::Execute { work, .. } = event.body {
                        assert_eq!(work.editor_integration.action, wire::RuntimeAction::None);
                        assert_eq!(work.basic_menu.action, wire::RuntimeAction::None);
                        assert!(
                            !work.editor_integration.allow_retry && !work.basic_menu.allow_retry
                        );
                    }
                }
            }
        }
    });
}

#[test]
fn full_ordinary_calls_leave_control_status_and_ack_capacity() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("db")).await;
        let caller = attached(&mut owner).await;
        let tokens: Vec<_> = (0..4)
            .map(|_| {
                owner
                    .capacity
                    .reserve_call(
                        capacity::Lane::Ordinary,
                        capacity::Payload {
                            encoded: 48 * 1024,
                            decoded: 48 * 1024,
                        },
                    )
                    .unwrap()
            })
            .collect();
        assert!(matches!(
            send(&mut owner, &caller, wire::Operation::Status {})
                .unwrap()
                .body,
            wire::ReplyBody::Status { .. }
        ));
        let bytes = raw(
            &owner,
            wire::Operation::Review {
                request: wire::ReviewRequest::Policy {
                    policy: Policy::Manual,
                },
            },
        );
        assert!(matches!(
            owner.request(&caller, &bytes),
            Err(ProtocolError::Busy)
        ));
        drop(tokens);
    });
}

#[test]
fn expired_prepare_never_admits_and_invalidated_service_requests_cleanup_only() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("db")).await;
        let caller = attached(&mut owner).await;
        let id = review(
            &mut owner,
            &caller,
            wire::ReviewRequest::Choice {
                component: Component::BasicMenu,
                enabled: false,
            },
        )
        .await;
        send(
            &mut owner,
            &caller,
            wire::Operation::Confirm {
                review: id,
                sequence: Counter::new(1).unwrap(),
                consent: true,
            },
        );
        owner.clock.0.set(PREPARATION_MS);
        owner.poll().unwrap();
        assert!(matches!(
            receipt(&mut owner, &caller).admission,
            wire::Admission::NotAdmitted { .. }
        ));
        assert!(owner.writing.is_none());
        let effects = owner
            .native_evidence(lifecycle::NativeEvidence::RegistryInvalidated {
                owner: owner.native_owner(),
                generation: Counter::ZERO,
            })
            .unwrap();
        assert!(effects
            .iter()
            .any(|effect| matches!(effect, lifecycle::Effect::SuspendStarts { .. })));
        let mut retire = false;
        while let Some(delivery) = owner.take_event() {
            let event: wire::Event = serde_json::from_slice(&delivery.bytes).unwrap();
            retire |= matches!(event.body, wire::EventBody::Retire { .. });
        }
        assert!(retire);
        assert!(owner.invalidated);
        assert!(owner.service_cleanup_outcome.is_none());
        assert_eq!(owner.lifecycle.phase(), lifecycle::Phase::Open);
        assert!(owner.driver.is_some());
    });
}

fn service_cleanup_ack(
    tag: &lifecycle::CloseTag,
    outcome: wire::CleanupOutcome,
) -> wire::Operation {
    wire::Operation::CleanupAck {
        attempt: tag.attempt.clone(),
        fence: tag.fence.clone(),
        document_generation: tag.generation,
        outcome,
        diagnostic: wire::Nullable(None),
    }
}

#[test]
fn invalidated_service_drain_requires_the_first_successful_cleanup_ack() {
    run(async {
        for first in [wire::CleanupOutcome::Complete, wire::CleanupOutcome::Failed] {
            let dir = tempfile::tempdir().unwrap();
            let mut owner = owner(&dir.path().join("db")).await;
            let caller = attached(&mut owner).await;
            owner
                .native_evidence(lifecycle::NativeEvidence::RegistryInvalidated {
                    owner: owner.native_owner(),
                    generation: Counter::ZERO,
                })
                .unwrap();
            let tag = owner.service_cleanup.clone().unwrap();
            assert!(owner.shutdown_registry().await.is_err());
            assert!(owner.driver.is_some());
            let mut wrong = tag.clone();
            wrong.generation = Counter::new(1).unwrap();
            let stale = raw(&owner, service_cleanup_ack(&wrong, first.clone()));
            assert!(matches!(
                owner.request(&caller, &stale),
                Err(ProtocolError::Stale)
            ));
            assert!(owner.service_cleanup_outcome.is_none());

            let ack = raw(&owner, service_cleanup_ack(&tag, first.clone()));
            for _ in 0..2 {
                let (reply, effects) = owner.request(&caller, &ack).unwrap();
                let reply: wire::Reply = serde_json::from_slice(&reply.unwrap().bytes).unwrap();
                assert!(matches!(reply.body, wire::ReplyBody::Acknowledged {}));
                assert!(effects.is_empty());
            }
            let conflict = match first {
                wire::CleanupOutcome::Complete => wire::CleanupOutcome::Failed,
                wire::CleanupOutcome::Failed => wire::CleanupOutcome::Complete,
            };
            let conflict = raw(&owner, service_cleanup_ack(&tag, conflict));
            assert!(matches!(
                owner.request(&caller, &conflict),
                Err(ProtocolError::Stale)
            ));
            assert_eq!(owner.service_cleanup_outcome, Some(first.clone()));
            if first == wire::CleanupOutcome::Complete {
                owner.shutdown_registry().await.unwrap();
                owner.shutdown_registry().await.unwrap();
                assert!(owner.registry_drained);
            } else {
                assert!(owner.shutdown_registry().await.is_err());
                assert!(owner.driver.is_some());
                assert!(!owner.registry_drained);
            }
            assert_eq!(owner.lifecycle.phase(), lifecycle::Phase::Open);
            assert!(owner.lifecycle.owner().is_some());
            assert!(!owner.lifecycle.starts_allowed());
        }
    });
}

#[test]
fn late_service_invalidation_blocks_normal_finalization_after_registry_drain() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("db")).await;
        let caller = attached(&mut owner).await;
        owner.native_close(true).unwrap();
        let tag = owner.close_tag.clone().unwrap();
        let accept = raw(
            &owner,
            wire::Operation::CloseDecision(wire::CloseDecision::Accept {
                request: tag.request.clone(),
                document_generation: tag.generation,
            }),
        );
        owner.request(&caller, &accept).unwrap();
        owner
            .native_complete(lifecycle::Completion::HostCleanup {
                tag: tag.clone(),
                success: true,
            })
            .unwrap();
        owner.shutdown_registry().await.unwrap();
        let drain = lifecycle::Completion::NativeDrain {
            tag: tag.clone(),
            success: true,
        };
        assert!(matches!(
            owner.native_complete(drain).unwrap().as_slice(),
            [lifecycle::Effect::Destroy { .. }]
        ));
        owner
            .native_evidence(lifecycle::NativeEvidence::RegistryInvalidated {
                owner: tag.owner.clone(),
                generation: tag.generation,
            })
            .unwrap();
        assert!(owner.shutdown_registry().await.is_err());
        assert!(matches!(
            owner.native_complete(lifecycle::Completion::NativeDrain {
                tag: tag.clone(),
                success: true,
            }),
            Err(ProtocolError::Busy)
        ));
        let service_tag = owner.service_cleanup.clone().unwrap();
        let failed = raw(
            &owner,
            service_cleanup_ack(&service_tag, wire::CleanupOutcome::Failed),
        );
        owner.request(&caller, &failed).unwrap();
        let effects = owner
            .native_evidence(lifecycle::NativeEvidence::Destroyed { owner: tag.owner })
            .unwrap();
        assert!(effects.is_empty());
        assert!(owner.lifecycle.owner().is_some());
        assert_ne!(owner.lifecycle.phase(), lifecycle::Phase::Exiting);
        assert!(owner.shutdown_registry().await.is_err());
    });
}

#[test]
fn shutdown_role_cannot_forge_workspace_authority_or_skip_force_warning() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("db")).await;
        let caller = attached(&mut owner).await;
        owner.native_close(false).unwrap();
        let tag = owner.close_tag.clone().unwrap();
        let bytes = raw(
            &owner,
            wire::Operation::CloseDecision(wire::CloseDecision::Accept {
                request: tag.request.clone(),
                document_generation: tag.generation,
            }),
        );
        owner.request(&caller, &bytes).unwrap();
        owner.clock.0.set(STATUS_MS);
        owner.poll().unwrap();
        let document = DocumentId::parse(&"3".repeat(32)).unwrap();
        let shutdown = owner.register_shutdown(document.clone()).unwrap();
        let bytes = raw(&owner, wire::Operation::Status {});
        assert!(matches!(
            owner.request(&shutdown, &bytes),
            Err(ProtocolError::Stale)
        ));
        let request = wire::ShutdownRequest {
            version: wire::ProtocolVersion,
            operation: wire::ShutdownOperation::PrepareForce {
                attempt: tag.attempt.clone(),
            },
        };
        let raw = wire::encode(&request, wire::CONTROL_CAP).unwrap();
        assert!(owner.shutdown_request(&caller, &document, &raw).is_err());
        let (delivery, _) = owner.shutdown_request(&shutdown, &document, &raw).unwrap();
        let reply: wire::ShutdownReply = serde_json::from_slice(&delivery.bytes).unwrap();
        assert!(matches!(
            reply.body,
            wire::ShutdownReplyBody::ForcePrepared { .. }
        ));
        assert!(!owner.registry_drained);
    });
}

fn run(test: impl std::future::Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(test);
}

async fn owner(path: &std::path::Path) -> TestOwner {
    owner_with_handle(path).await.0
}

async fn owner_with_handle(
    path: &std::path::Path,
) -> (TestOwner, crate::plugin_registry::RegistryHandle) {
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
        RegistryCapacity::with_observers(8, 2, 2).unwrap(),
    )
    .await
    .unwrap();
    session.handle.ensure_bundled_configuration().await.unwrap();
    let handle = session.handle.clone();
    let owner = Owner::new(
        session,
        tokio::runtime::Handle::current(),
        Time::default(),
        Ids(100),
        lifecycle::Platform::MacOs,
        ServiceId::parse(&"1".repeat(32)).unwrap(),
        DocumentId::parse(&"2".repeat(32)).unwrap(),
    )
    .unwrap();
    (owner, handle)
}

async fn reply(owner: &mut TestOwner) -> wire::Reply {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        owner.poll().unwrap();
        if let Some(delivery) = owner.take_reply() {
            return serde_json::from_slice(&delivery.bytes).unwrap();
        }
        tokio::task::yield_now().await;
    }
    panic!("reply did not finish");
}

fn raw(owner: &TestOwner, operation: wire::Operation) -> Vec<u8> {
    let binding = owner.binding().unwrap();
    wire::encode(
        &wire::Request {
            version: wire::ProtocolVersion,
            service: binding.service,
            document: binding.document,
            attachment: binding.attachment,
            operation,
        },
        wire::OBSERVATION_CAP,
    )
    .unwrap()
}
fn send(
    owner: &mut TestOwner,
    caller: &authority::NativeCaller,
    operation: wire::Operation,
) -> Option<wire::Reply> {
    let raw = raw(owner, operation);
    let (delivery, effects) = owner.request(caller, &raw).unwrap();
    assert!(effects.is_empty());
    delivery.map(|delivery| serde_json::from_slice(&delivery.bytes).unwrap())
}
fn observation(revision: Counter, generation: u64) -> wire::Observation {
    let instance = json!({"status":"inactive","activationId":null,"history":{"blocked":false,"setup":"not-run"},"unavailableRequiredPublications":[]});
    serde_json::from_value(json!({"generation":generation.to_string(),"sourceRevision":revision,
        "planningCurrent":true,"recorderHealthy":true,"entered":false,"executionHighwater":"0","ownedExecution":null,
        "editorIntegration":instance,"basicMenu":instance})).unwrap()
}
async fn attached(owner: &mut TestOwner) -> authority::NativeCaller {
    let caller = owner.register_workspace().unwrap();
    let attach = wire::AttachRequest {
        version: wire::ProtocolVersion,
        operation: wire::AttachOperation::Attach {
            catalog: wire::Catalog::compiled(),
        },
    };
    owner
        .attach(&caller, &wire::encode(&attach, wire::CONTROL_CAP).unwrap())
        .unwrap();
    let wire::ReplyBody::Attached { attached } = reply(owner).await.body else {
        panic!("attached reply required");
    };
    let challenge = attached.renewal_challenge;
    let revision = owner.saved.as_ref().unwrap().revision;
    send(
        owner,
        &caller,
        wire::Operation::Observe {
            observation: observation(revision, 0),
        },
    );
    assert!(matches!(
        reply(owner).await.body,
        wire::ReplyBody::Status { .. }
    ));
    let binding = owner.binding().unwrap();
    owner.synchronize(&caller, &binding).unwrap();
    send(
        owner,
        &caller,
        wire::Operation::Renew {
            challenge,
            request_sequence: Counter::new(1).unwrap(),
        },
    );
    caller
}
async fn review(
    owner: &mut TestOwner,
    caller: &authority::NativeCaller,
    request: wire::ReviewRequest,
) -> ReviewId {
    send(owner, caller, wire::Operation::Review { request });
    match reply(owner).await.body {
        wire::ReplyBody::Review { review } => review.review,
        body => panic!("{body:?}"),
    }
}
fn event(owner: &mut TestOwner) -> wire::Event {
    serde_json::from_slice(&owner.take_event().expect("event").bytes).unwrap()
}
async fn admit(
    owner: &mut TestOwner,
    caller: &authority::NativeCaller,
    review: ReviewId,
) -> wire::ExecutionBinding {
    send(
        owner,
        caller,
        wire::Operation::Confirm {
            review,
            sequence: Counter::new(1).unwrap(),
            consent: true,
        },
    );
    let prepare = event(owner);
    let wire::EventBody::Prepare { binding, .. } = prepare.body else {
        panic!("prepare")
    };
    send(
        owner,
        caller,
        wire::Operation::PrepareAck {
            action: binding.action.clone(),
            execution_sequence: binding.execution_sequence,
            fence: binding.fence.clone(),
            generation: binding.expected_generation,
            accepted: true,
        },
    );
    assert!(matches!(
        reply(owner).await.body,
        wire::ReplyBody::Acknowledged {}
    ));
    binding
}
async fn written(owner: &mut TestOwner) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        owner.poll().unwrap();
        if owner.writing.is_none() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("write did not finish");
}
fn receipt(owner: &mut TestOwner, caller: &authority::NativeCaller) -> wire::Receipt {
    match send(
        owner,
        caller,
        wire::Operation::Result {
            sequence: Counter::new(1).unwrap(),
        },
    )
    .unwrap()
    .body
    {
        wire::ReplyBody::Receipt { receipt } => receipt,
        body => panic!("{body:?}"),
    }
}

#[test]
fn real_review_confirm_prepare_save_applied_and_duplicate() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("db")).await;
        let caller = attached(&mut owner).await;
        let id = review(
            &mut owner,
            &caller,
            wire::ReviewRequest::Choice {
                component: Component::BasicMenu,
                enabled: false,
            },
        )
        .await;
        let binding = admit(&mut owner, &caller, id.clone()).await;
        written(&mut owner).await;
        let mut execute = None;
        while let Some(delivery) = owner.take_event() {
            let value: wire::Event = serde_json::from_slice(&delivery.bytes).unwrap();
            if matches!(value.body, wire::EventBody::Execute { .. }) {
                execute = Some(value);
            }
        }
        let execute = execute.unwrap();
        let wire::EventBody::Execute {
            source_revision, ..
        } = execute.body
        else {
            unreachable!()
        };
        let unchanged = wire::ComponentOutcome {
            outcome: wire::Outcome::Unchanged,
            activation_id: wire::Nullable(None),
        };
        send(
            &mut owner,
            &caller,
            wire::Operation::Applied {
                action: binding.action,
                execution_sequence: binding.execution_sequence,
                delivery_sequence: execute.delivery_sequence,
                fence: binding.fence,
                source_revision,
                report: wire::Report {
                    editor_integration: unchanged.clone(),
                    basic_menu: unchanged,
                    complete: true,
                    diagnostics: diagnostics(),
                },
            },
        );
        let receipt = receipt(&mut owner, &caller);
        assert_eq!(
            receipt.durable,
            wire::Durable::Saved {
                revision: Counter::new(2).unwrap()
            }
        );
        assert!(matches!(receipt.runtime, wire::Runtime::Complete { .. }));
        let duplicate = send(
            &mut owner,
            &caller,
            wire::Operation::Confirm {
                review: id,
                sequence: Counter::new(1).unwrap(),
                consent: true,
            },
        )
        .unwrap();
        assert_eq!(duplicate.body, wire::ReplyBody::Receipt { receipt });
        assert!(owner.writing.is_none());
    });
}

#[test]
fn cancellation_preparing_is_terminal_and_never_writes() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("db")).await;
        let caller = attached(&mut owner).await;
        let id = review(
            &mut owner,
            &caller,
            wire::ReviewRequest::Choice {
                component: Component::BasicMenu,
                enabled: false,
            },
        )
        .await;
        send(
            &mut owner,
            &caller,
            wire::Operation::Confirm {
                review: id.clone(),
                sequence: Counter::new(1).unwrap(),
                consent: true,
            },
        );
        send(
            &mut owner,
            &caller,
            wire::Operation::CancelReview { review: id.clone() },
        );
        let first = receipt(&mut owner, &caller);
        assert!(matches!(
            first.admission,
            wire::Admission::NotAdmitted { .. }
        ));
        let duplicate = send(
            &mut owner,
            &caller,
            wire::Operation::Confirm {
                review: id,
                sequence: Counter::new(1).unwrap(),
                consent: true,
            },
        )
        .unwrap();
        assert_eq!(duplicate.body, wire::ReplyBody::Receipt { receipt: first });
        assert_eq!(
            owner.saved.as_ref().unwrap().revision,
            Counter::new(1).unwrap()
        );
    });
}

#[test]
fn admitted_close_preserves_saved_unfinished_and_blocks_premature_drain() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("db")).await;
        let caller = attached(&mut owner).await;
        let id = review(
            &mut owner,
            &caller,
            wire::ReviewRequest::Choice {
                component: Component::BasicMenu,
                enabled: false,
            },
        )
        .await;
        admit(&mut owner, &caller, id.clone()).await;
        let effects = owner.native_close(false).unwrap();
        assert!(effects
            .iter()
            .any(|effect| matches!(effect, lifecycle::Effect::RequestDocumentDecision { .. })));
        let tag = owner.close_tag.clone().unwrap();
        let bytes = raw(
            &owner,
            wire::Operation::CloseDecision(wire::CloseDecision::Accept {
                request: tag.request.clone(),
                document_generation: tag.generation,
            }),
        );
        let (_, effects) = owner.request(&caller, &bytes).unwrap();
        assert!(effects
            .iter()
            .any(|effect| matches!(effect, lifecycle::Effect::CleanupHost { .. })));
        owner
            .native_complete(lifecycle::Completion::HostCleanup {
                tag: tag.clone(),
                success: true,
            })
            .unwrap();
        assert_eq!(
            owner
                .native_complete(lifecycle::Completion::NativeDrain {
                    tag: tag.clone(),
                    success: true
                })
                .unwrap_err(),
            ProtocolError::Busy
        );
        written(&mut owner).await;
        let result = receipt(&mut owner, &caller);
        assert!(matches!(result.durable, wire::Durable::Saved { .. }));
        assert!(matches!(result.runtime, wire::Runtime::Unfinished { .. }));
        owner.shutdown_registry().await.unwrap();
        owner
            .native_complete(lifecycle::Completion::NativeDrain { tag, success: true })
            .unwrap();
    });
}

#[test]
fn expiration_and_foreign_capability_fail_closed_but_status_is_available() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("db")).await;
        let caller = attached(&mut owner).await;
        let id = review(
            &mut owner,
            &caller,
            wire::ReviewRequest::Choice {
                component: Component::BasicMenu,
                enabled: false,
            },
        )
        .await;
        let mut foreign = authority::Authority::new(Time::default(), owner.service.clone());
        let foreign = foreign.register_workspace(owner.document.clone()).unwrap();
        let bytes = raw(&owner, wire::Operation::Status {});
        assert!(matches!(
            owner.request(&foreign, &bytes),
            Err(ProtocolError::Stale)
        ));
        owner.clock.0.set(REVIEW_MS);
        owner.poll().unwrap();
        let bytes = raw(
            &owner,
            wire::Operation::Confirm {
                review: id,
                sequence: Counter::new(1).unwrap(),
                consent: true,
            },
        );
        assert!(owner.request(&caller, &bytes).is_err());
        assert!(matches!(
            send(&mut owner, &caller, wire::Operation::Status {})
                .unwrap()
                .body,
            wire::ReplyBody::Status { .. }
        ));
    });
}

#[test]
fn reconnect_discards_start_delivery_and_requires_reconciliation() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let mut owner = owner(&dir.path().join("db")).await;
        let caller = attached(&mut owner).await;
        let id = review(
            &mut owner,
            &caller,
            wire::ReviewRequest::Choice {
                component: Component::BasicMenu,
                enabled: false,
            },
        )
        .await;
        admit(&mut owner, &caller, id).await;
        written(&mut owner).await;
        let old = raw(&owner, wire::Operation::Status {});
        let reconnect = wire::ReattachRequest {
            version: wire::ProtocolVersion,
            service: owner.service.clone(),
            document: owner.document.clone(),
            operation: wire::ReattachOperation::Reattach {},
        };
        owner
            .reattach(
                &caller,
                &wire::encode(&reconnect, wire::CONTROL_CAP).unwrap(),
            )
            .unwrap();
        reply(&mut owner).await;
        assert!(matches!(
            owner.request(&caller, &old),
            Err(ProtocolError::Stale)
        ));
        while let Some(delivery) = owner.take_event() {
            let value: wire::Event = serde_json::from_slice(&delivery.bytes).unwrap();
            assert!(!matches!(value.body, wire::EventBody::Execute { .. }));
        }
        assert!(owner.action.is_some());
        assert!(!owner.current);
    });
}
