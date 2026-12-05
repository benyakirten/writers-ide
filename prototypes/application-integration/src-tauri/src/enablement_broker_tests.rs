//! Native protocol probes. Simulated channels are not real runtime/campaign evidence.
use super::*;
use crate::plugin_registry::command_resource_settings::{SettingsOwner, SettingsWriteExecutor};
use crate::plugin_registry::{Registry, RegistryCapacity, RegistryLimits, RegistrySession};
use std::future::Future;
#[path = "enablement_broker_fault_tests.rs"]
mod campaign_faults;
#[path = "enablement_broker_review_tests.rs"]
mod review;
#[path = "enablement_broker_watcher_tests.rs"]
mod watcher;

fn run(future: impl Future<Output = ()> + Send + 'static) {
    let (send, receive) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(future)
        }));
        send.send(result).unwrap();
    });
    let result = receive
        .recv_timeout(Duration::from_secs(30))
        .expect("broker watchdog");
    thread.join().unwrap();
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}
fn limits() -> RegistryLimits {
    RegistryLimits {
        integrity: crate::plugin_integrity::IntegrityLimits::default(),
        max_rows: 1024,
        max_snapshot_bytes: 1024 * 1024,
        max_text_bytes: 4096,
        max_location_bytes: 4096,
        max_review_items: 100,
    }
}
struct Fixture {
    _dir: tempfile::TempDir,
    session: RegistrySession,
    settings: SettingsOwner,
    broker: Arc<EnablementBroker>,
    manager: String,
}
impl Fixture {
    async fn start() -> Self {
        Self::start_mode(false).await
    }
    async fn start_mode(faults: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("registry.sqlite");
        let session = Registry::create(
            path.clone(),
            limits(),
            RegistryCapacity::with_observers(16, 8, 8).unwrap(),
        )
        .await
        .unwrap();
        session.owner.shutdown().await.unwrap();
        enablement_catalog::seed(&path, limits()).unwrap();
        let session = Registry::open(
            path,
            limits(),
            RegistryCapacity::with_observers(16, 8, 8).unwrap(),
        )
        .await
        .unwrap();
        let authority = SettingsWriteAuthority::new();
        let registry = session.handle.clone();
        let executor: SettingsWriteExecutor = Arc::new(move |expected, settings| {
            let registry = registry.clone();
            Box::pin(async move {
                registry
                    .set_command_resource_settings(expected, settings)
                    .await
            })
        });
        let settings =
            SettingsOwner::start_guarded(session.handle.clone(), 4, 4, authority.clone(), executor)
                .await
                .unwrap();
        let host = Host::new(settings.operations(), settings.association());
        let manager = host.register("manager", Role::Manager).unwrap();
        let broker = if faults {
            EnablementBroker::start_faults(session.handle.clone(), host, authority).await
        } else {
            EnablementBroker::start(session.handle.clone(), host, authority).await
        }
        .unwrap();
        broker.register("manager").unwrap();
        Self {
            _dir: dir,
            session,
            settings,
            broker,
            manager,
        }
    }
    async fn stop(self) {
        self.broker.shutdown().await;
        {
            let state = self.broker.lock();
            assert_eq!(state.reserved.load(std::sync::atomic::Ordering::Acquire), 0);
            assert!(EnablementBroker::retained(&state).unwrap() <= TOTAL_CAP);
        }
        self.settings.shutdown().await;
        self.session.owner.shutdown().await.unwrap();
    }
    fn member(&self, label: &str, ack: bool) -> (String, String) {
        let session = self
            .broker
            .authority
            .register(label, Role::Workspace)
            .unwrap();
        self.broker.register(label).unwrap();
        let weak = Arc::downgrade(&self.broker);
        let label_owned = label.to_owned();
        let session_owned = session.clone();
        let channel = Channel::new(move |body| {
            let tauri::ipc::InvokeResponseBody::Json(raw) = body else {
                panic!("JSON string channel");
            };
            let raw: String = serde_json::from_str(&raw).unwrap();
            let event: Value = serde_json::from_str(&raw).unwrap();
            if ack && event["kind"] == "prepare" {
                let broker = weak.upgrade().unwrap();
                broker
                    .participant(
                        &label_owned,
                        &session_owned,
                        Operation::PrepareAck {
                            attachment: event["attachment"].as_str().unwrap().into(),
                            action: event["action"].as_str().unwrap().into(),
                            sequence: event["sequence"].as_str().unwrap().into(),
                            generation: event["generation"].as_str().unwrap().into(),
                            accepted: true,
                        },
                    )
                    .unwrap();
            }
            Ok(())
        });
        let attached = self
            .broker
            .attach(label, &session, Role::Workspace, Some(channel))
            .unwrap();
        let attachment = attached["attachment"].as_str().unwrap().to_owned();
        self.broker
            .participant(
                label,
                &session,
                Operation::RetireAck {
                    attachment: attachment.clone(),
                    challenge: attached["retireThrough"]["challenge"]
                        .as_str()
                        .unwrap()
                        .into(),
                    highwater: "0".into(),
                },
            )
            .unwrap();
        self.broker
            .participant(
                label,
                &session,
                Operation::StatusAck {
                    attachment: attachment.clone(),
                    sequence: attached["statusSequence"].as_str().unwrap().into(),
                },
            )
            .unwrap();
        self.observe(label, &session, &attachment, 1);
        (session, attachment)
    }
    fn observation(&self, label: &str, generation: i64) -> Observation {
        let state = self.broker.lock();
        let components = state.catalog.planning["catalog"]["components"]
            .as_array()
            .unwrap();
        let instances=components.iter().filter(|v|v["scope"]=="application").map(|component|json!({"packageId":component["packageId"],"componentId":component["componentId"],"projectId":null,"windowId":label,"openingId":null,"status":"inactive","activationId":null,"unavailableRequiredPublications":[],"history":{"blocked":false,"setup":"not-run"}})).collect();
        Observation {
            generation: generation.to_string(),
            source: state.generation.to_string(),
            revision: state.revision.clone(),
            catalog: state.catalog.catalog_id.clone(),
            planning_current: true,
            recorder_healthy: true,
            entered: false,
            highwater: state.members[label].synchronized.to_string(),
            owned_action: state.members[label].last_action.clone(),
            openings: vec![],
            instances,
        }
    }
    fn observe(&self, label: &str, session: &str, attachment: &str, generation: i64) {
        self.broker
            .participant(
                label,
                session,
                Operation::Observe {
                    attachment: attachment.into(),
                    observation: self.observation(label, generation),
                },
            )
            .unwrap();
    }
    async fn review(&self) -> Value {
        let raw = self
            .broker
            .begin_review("manager", &self.manager, json!({"kind":"recheck"}), None)
            .await
            .unwrap();
        serde_json::from_str(&raw).unwrap()
    }
}
async fn progress(mut predicate: impl FnMut() -> bool) {
    for _ in 0..10000 {
        if predicate() {
            return;
        }
        tokio::task::yield_now().await;
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("bounded progress");
}
#[test]
fn actual_roles_membership_and_transport_are_separate() {
    run(async {
        let f = Fixture::start().await;
        let workspace = f.broker.authority.register("w", Role::Workspace).unwrap();
        f.broker.register("w").unwrap();
        let payload=json!({"version":1,"session":workspace,"operation":{"kind":"review","request":{"kind":"recheck"}}}).to_string();
        assert_eq!(
            f.broker.request("w", &payload, None).await.unwrap_err()["code"],
            "denied"
        );
        assert!(f
            .broker
            .begin_review("manager", &f.manager, json!({"kind":"recheck"}), None)
            .await
            .is_err());
        f.broker.tick(Instant::now() + Duration::from_secs(31));
        assert_eq!(f.broker.lock().members.len(), 1);
        f.broker.terminated("w", &workspace);
        assert!(f.broker.lock().members.is_empty());
        f.stop().await;
    });
}
#[test]
fn complete_capture_rejects_missing_instances_and_unhealthy_history() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", false);
        let mut observation = f.observation("w", 2);
        observation.instances.clear();
        f.broker
            .participant(
                "w",
                &session,
                Operation::Observe {
                    attachment: attachment.clone(),
                    observation,
                },
            )
            .unwrap_err();
        assert!(!f.broker.lock().members["w"]
            .observation
            .as_ref()
            .unwrap()
            .instances
            .is_empty());
        let mut observation = f.observation("w", 3);
        observation.recorder_healthy = false;
        f.broker
            .participant(
                "w",
                &session,
                Operation::Observe {
                    attachment,
                    observation,
                },
            )
            .unwrap();
        assert!(f
            .broker
            .begin_review("manager", &f.manager, json!({"kind":"recheck"}), None)
            .await
            .is_err());
        f.stop().await;
    });
}
#[test]
fn capture_generation_aba_invalidates_retained_review() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", false);
        let review = f.review().await;
        f.observe("w", &session, &attachment, 2);
        f.observe("w", &session, &attachment, 3);
        assert!(f
            .broker
            .confirm(
                "manager",
                &f.manager,
                review["review"].as_str().unwrap(),
                "1",
                true,
                "same"
            )
            .is_err());
        assert_eq!(f.broker.lock().tasks, 0);
        f.stop().await;
    });
}
#[test]
fn missing_ack_and_manager_loss_refuse_before_native_admission_and_retire_sequence() {
    run(async {
        let f = Fixture::start().await;
        let (_session, attachment) = f.member("w", false);
        let review = f.review().await;
        let result = f
            .broker
            .confirm(
                "manager",
                &f.manager,
                review["review"].as_str().unwrap(),
                "1",
                true,
                "confirm",
            )
            .unwrap();
        progress(|| f.broker.lock().members["w"].prepared.is_some()).await;
        f.broker.authority.revoke("manager");
        f.broker.changed.notify_waiters();
        progress(|| f.broker.lock().receipts[0].completed.is_some()).await;
        let session = {
            let state = f.broker.lock();
            let receipt = &state.receipts[0];
            assert_eq!(receipt.admission, "not-admitted");
            assert_eq!(state.members["w"].retired, 1);
            assert!(state.members["w"].sync_challenge.is_some());
            state.members["w"].session.clone()
        };
        assert!(f
            .broker
            .participant(
                "w",
                &session,
                Operation::PrepareAck {
                    attachment,
                    action: result["action"].as_str().unwrap().into(),
                    sequence: "1".into(),
                    generation: "1".into(),
                    accepted: true
                }
            )
            .is_err());
        f.stop().await;
    });
}
#[test]
fn durable_result_is_immediate_runtime_timeout_is_separate_and_duplicate_never_reexecutes() {
    run(async {
        let f = Fixture::start().await;
        f.member("w", true);
        let review = f.review().await;
        let id = review["review"].as_str().unwrap();
        f.broker
            .confirm("manager", &f.manager, id, "1", true, "same")
            .unwrap();
        progress(|| f.broker.lock().receipts[0].durable["kind"] == "not-needed").await;
        assert!(f.broker.lock().receipts[0].completed.is_none());
        let duplicate = f
            .broker
            .confirm("manager", &f.manager, id, "1", true, "same")
            .unwrap();
        assert_eq!(duplicate["durable"]["kind"], "not-needed");
        assert!(f
            .broker
            .confirm("manager", &f.manager, id, "1", true, "different")
            .is_err());
        f.broker.stop_admission();
        progress(|| f.broker.lock().receipts[0].completed.is_some()).await;
        assert_eq!(f.broker.lock().receipts[0].durable["kind"], "not-needed");
        f.stop().await;
    });
}
#[test]
fn opening_expiry_and_failed_half_cleanup_keep_capacity_and_replay_identity() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", false);
        let first = f
            .broker
            .participant(
                "w",
                &session,
                Operation::OpeningReserve {
                    attachment: attachment.clone(),
                    sequence: "1".into(),
                    project: "project-1".into(),
                },
            )
            .unwrap();
        let duplicate = f
            .broker
            .participant(
                "w",
                &session,
                Operation::OpeningReserve {
                    attachment: attachment.clone(),
                    sequence: "1".into(),
                    project: "project-1".into(),
                },
            )
            .unwrap();
        assert_eq!(first, duplicate);
        f.broker.tick(Instant::now() + Duration::from_secs(11));
        let ticket = first["ticket"].as_str().unwrap().to_owned();
        assert_eq!(
            f.broker.lock().members["w"].tickets[&ticket].state,
            OpeningState::CleanupFailed
        );
        assert!(f
            .broker
            .participant(
                "w",
                &session,
                Operation::OpeningUpdate {
                    attachment: attachment.clone(),
                    ticket: ticket.clone(),
                    state: OpeningState::Live,
                    opening: Some("late".into()),
                    reference_closed: false,
                    definitions_removed: false
                }
            )
            .is_err());
        assert!(f
            .broker
            .participant(
                "w",
                &session,
                Operation::OpeningUpdate {
                    attachment: attachment.clone(),
                    ticket: ticket.clone(),
                    state: OpeningState::Closed,
                    opening: None,
                    reference_closed: true,
                    definitions_removed: false
                }
            )
            .is_err());
        assert_eq!(f.broker.lock().members["w"].tickets.len(), 1);
        f.broker
            .participant(
                "w",
                &session,
                Operation::OpeningUpdate {
                    attachment: attachment.clone(),
                    ticket,
                    state: OpeningState::Closed,
                    opening: None,
                    reference_closed: true,
                    definitions_removed: true,
                },
            )
            .unwrap();
        assert!(f
            .broker
            .participant(
                "w",
                &session,
                Operation::OpeningReserve {
                    attachment,
                    sequence: "1".into(),
                    project: "project-1".into()
                }
            )
            .is_err());
        f.stop().await;
    });
}
#[test]
fn retained_highwater_survives_receipt_expiry_and_pending_receipts_do_not_expire() {
    run(async {
        let f = Fixture::start().await;
        f.member("w", true);
        let review = f.review().await;
        f.broker
            .confirm(
                "manager",
                &f.manager,
                review["review"].as_str().unwrap(),
                "1",
                true,
                "same",
            )
            .unwrap();
        progress(|| f.broker.lock().receipts[0].durable["kind"] == "not-needed").await;
        f.broker.tick(Instant::now() + Duration::from_secs(1000));
        assert_eq!(f.broker.lock().receipts.len(), 1);
        progress(|| f.broker.lock().receipts[0].completed.is_some()).await;
        f.broker.tick(Instant::now() + Duration::from_secs(1000));
        assert!(f.broker.lock().receipts.is_empty());
        assert_eq!(
            f.broker
                .confirm("manager", &f.manager, "discarded", "1", true, "same")
                .unwrap_err()["code"],
            "result-expired"
        );
        f.stop().await;
    });
}
#[test]
fn resource_noop_is_owned_and_invalidates_source_even_without_resource_revision_change() {
    run(async {
        let f = Fixture::start().await;
        let saved = f.settings.operations().read().await.unwrap();
        let before = f.session.handle.read_enablement().await.unwrap();
        f.broker
            .resource_save(
                "manager",
                &f.manager,
                "1",
                saved.saved.revision,
                crate::wire::Limits::from(&saved.saved.settings),
                "resource",
            )
            .unwrap();
        // Caller disappearance after the atomic receipt/permit reservation cannot cancel it.
        f.broker.authority.revoke("manager");
        progress(|| f.broker.lock().receipts[0].completed.is_some()).await;
        assert_eq!(f.broker.lock().receipts[0].durable["kind"], "saved");
        let after = f.session.handle.read_enablement().await.unwrap();
        assert!(after.stamp.revision() > before.stamp.revision());
        assert!(f.broker.lock().generation > 0);
        assert_eq!(
            f.settings.operations().read().await.unwrap().saved.revision,
            saved.saved.revision
        );
        f.stop().await;
    });
}
#[test]
fn member_cap_and_encoded_reservation_refuse_without_leaking_lane() {
    run(async {
        let f = Fixture::start().await;
        f.member("a", false);
        f.member("b", false);
        f.broker.authority.register("c", Role::Workspace).unwrap();
        assert!(f.broker.register("c").is_err());
        let retained = EnablementBroker::retained(&f.broker.lock()).unwrap();
        let budget = f.broker.reserve_work(NORMAL_CAP - retained).unwrap();
        assert!(f
            .broker
            .begin_review("manager", &f.manager, json!({"kind":"recheck"}), None)
            .await
            .is_err());
        assert!(f.broker.lock().lane.is_none());
        drop(budget);
        f.stop().await;
    });
}
#[test]
fn publication_and_setup_history_cannot_be_replaced_by_incomplete_facts() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", false);
        let mut observation = f.observation("w", 2);
        observation.instances[0]["unavailableRequiredPublications"] =
            json!([{"alias":"unknown","activationId":"not-an-active-provider"}]);
        f.broker
            .participant(
                "w",
                &session,
                Operation::Observe {
                    attachment: attachment.clone(),
                    observation,
                },
            )
            .unwrap();
        assert!(f
            .broker
            .begin_review("manager", &f.manager, json!({"kind":"recheck"}), None)
            .await
            .is_err());
        let mut failed = f.observation("w", 3);
        failed.instances[0]["status"] = json!("failed");
        failed.instances[0]["history"]["setup"] = json!("failed");
        f.broker
            .participant(
                "w",
                &session,
                Operation::Observe {
                    attachment: attachment.clone(),
                    observation: failed,
                },
            )
            .unwrap();
        let lost = f.observation("w", 4);
        assert_eq!(
            f.broker
                .participant(
                    "w",
                    &session,
                    Operation::Observe {
                        attachment,
                        observation: lost
                    }
                )
                .unwrap_err()["code"],
            "lost-setup-history"
        );
        f.stop().await;
    });
}
#[test]
fn expired_preparation_late_ack_and_retirethrough_are_fail_closed() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", false);
        let review = f.review().await;
        let pending = f
            .broker
            .confirm(
                "manager",
                &f.manager,
                review["review"].as_str().unwrap(),
                "1",
                true,
                "expire",
            )
            .unwrap();
        progress(|| f.broker.lock().members["w"].prepared.is_some()).await;
        f.broker
            .lock()
            .members
            .get_mut("w")
            .unwrap()
            .prepared
            .as_mut()
            .unwrap()
            .deadline = Instant::now() - Duration::from_secs(1);
        assert_eq!(
            f.broker
                .participant(
                    "w",
                    &session,
                    Operation::PrepareAck {
                        attachment: attachment.clone(),
                        action: pending["action"].as_str().unwrap().into(),
                        sequence: "1".into(),
                        generation: "1".into(),
                        accepted: true
                    }
                )
                .unwrap_err()["code"],
            "prepare-expired"
        );
        f.broker.changed.notify_waiters();
        progress(|| f.broker.lock().receipts[0].completed.is_some()).await;
        let challenge = f.broker.lock().members["w"].sync_challenge.clone().unwrap();
        assert!(f
            .broker
            .participant(
                "w",
                &session,
                Operation::RetireAck {
                    attachment: attachment.clone(),
                    challenge: challenge.clone(),
                    highwater: "1".into()
                }
            )
            .is_err());
        f.observe("w", &session, &attachment, 2);
        f.broker
            .participant(
                "w",
                &session,
                Operation::RetireAck {
                    attachment: attachment.clone(),
                    challenge: challenge.clone(),
                    highwater: "1".into(),
                },
            )
            .unwrap();
        f.broker
            .participant(
                "w",
                &session,
                Operation::RetireAck {
                    attachment: attachment.clone(),
                    challenge,
                    highwater: "1".into(),
                },
            )
            .unwrap();
        f.observe("w", &session, &attachment, 3);
        assert_eq!(f.broker.lock().members["w"].synchronized, 1);
        assert!(f.broker.lock().members["w"].available);
        f.stop().await;
    });
}
#[test]
fn real_choice_commit_and_semantic_zero_delta_still_make_a_native_batch() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", true);
        let request = json!({"kind":"application-choice","component":{"packageId":enablement_catalog::PACKAGE_ID,"componentId":"provider"},"choice":"enabled"});
        let before = f.session.handle.read_enablement().await.unwrap();
        let raw = f
            .broker
            .begin_review("manager", &f.manager, request.clone(), None)
            .await
            .unwrap();
        let review: Value = serde_json::from_str(&raw).unwrap();
        let pending = f
            .broker
            .confirm(
                "manager",
                &f.manager,
                review["review"].as_str().unwrap(),
                "1",
                true,
                "choice1",
            )
            .unwrap();
        progress(|| f.broker.lock().receipts[0].durable["kind"] == "saved").await;
        // The simulated peer deliberately does not claim any callbacks ran.
        f.broker
            .participant(
                "w",
                &session,
                Operation::Release {
                    attachment: attachment.clone(),
                },
            )
            .unwrap();
        progress(|| f.broker.lock().receipts[0].completed.is_some()).await;
        assert_eq!(
            f.broker.lock().receipts[0].action,
            pending["action"].as_str().unwrap()
        );
        let after = f.session.handle.read_enablement().await.unwrap();
        assert!(after.stamp.revision() > before.stamp.revision());
        f.observe("w", &session, &attachment, 2);
        let challenge = f.broker.lock().members["w"].sync_challenge.clone().unwrap();
        f.broker
            .participant(
                "w",
                &session,
                Operation::RetireAck {
                    attachment: attachment.clone(),
                    challenge,
                    highwater: "1".into(),
                },
            )
            .unwrap();
        f.observe("w", &session, &attachment, 3);
        let raw = f
            .broker
            .begin_review("manager", &f.manager, request, None)
            .await
            .unwrap();
        let review: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(review["plan"]["changes"], json!([]));
        f.broker
            .confirm(
                "manager",
                &f.manager,
                review["review"].as_str().unwrap(),
                "2",
                true,
                "choice2",
            )
            .unwrap();
        progress(|| f.broker.lock().receipts[1].durable["kind"] == "saved").await;
        let noop = f.session.handle.read_enablement().await.unwrap();
        assert!(noop.stamp.revision() > after.stamp.revision());
        f.broker.stop_admission();
        f.stop().await;
    });
}
#[test]
fn applied_report_requires_exact_action_sequence_revision_and_instance_set() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", true);
        let review = f.review().await;
        let pending = f
            .broker
            .confirm(
                "manager",
                &f.manager,
                review["review"].as_str().unwrap(),
                "1",
                true,
                "apply",
            )
            .unwrap();
        progress(|| f.broker.lock().receipts[0].durable["kind"] == "not-needed").await;
        let (source, revision, targets) = {
            let s = f.broker.lock();
            (
                s.generation.to_string(),
                s.revision.clone(),
                s.members["w"]
                    .prepared
                    .as_ref()
                    .unwrap()
                    .targets
                    .as_array()
                    .unwrap()
                    .clone(),
            )
        };
        let current = f.observation("w", 1);
        let instances = targets
            .into_iter()
            .map(|mut value| {
                let observed = current
                    .instances
                    .iter()
                    .find(|i| participants::identity(i) == value)
                    .unwrap()
                    .clone();
                value["outcome"] = json!("unchanged");
                value["observed"] = observed;
                value
            })
            .collect::<Vec<_>>();
        let report = ApplicationReport {
            instances,
            complete: true,
        };
        assert!(f
            .broker
            .participant(
                "w",
                &session,
                Operation::Applied {
                    attachment: attachment.clone(),
                    action: pending["action"].as_str().unwrap().into(),
                    sequence: "2".into(),
                    source: source.clone(),
                    revision: revision.clone(),
                    report: report.clone()
                }
            )
            .is_err());
        assert!(f
            .broker
            .participant(
                "w",
                &session,
                Operation::Applied {
                    attachment: attachment.clone(),
                    action: pending["action"].as_str().unwrap().into(),
                    sequence: "1".into(),
                    source: source.clone(),
                    revision: "999".into(),
                    report: report.clone()
                }
            )
            .is_err());
        f.broker
            .participant(
                "w",
                &session,
                Operation::Applied {
                    attachment,
                    action: pending["action"].as_str().unwrap().into(),
                    sequence: "1".into(),
                    source,
                    revision,
                    report,
                },
            )
            .unwrap();
        progress(|| f.broker.lock().receipts[0].completed.is_some()).await;
        assert_eq!(
            f.broker.lock().receipts[0].runtime["members"]["w"]["kind"],
            "reported"
        );
        f.stop().await;
    });
}
#[test]
fn idle_registry_invalidation_closes_native_admission_without_an_ipc_poll() {
    run(async {
        let f = Fixture::start().await;
        f.member("w", false);
        f.session.owner.shutdown().await.unwrap();
        progress(|| f.broker.lock().invalid).await;
        assert!(!f.broker.lock().members["w"].available);
        f.broker.shutdown().await;
        f.settings.shutdown().await;
    });
}
