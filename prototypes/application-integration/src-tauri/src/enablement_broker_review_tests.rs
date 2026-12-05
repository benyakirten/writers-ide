//! Adversarial native state probes. No synthetic callback result is campaign evidence.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

async fn executing(f: &Fixture) -> (String, String, Value) {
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
            "review-probe",
        )
        .unwrap();
    progress(|| {
        f.broker.lock().members["w"]
            .prepared
            .as_ref()
            .is_some_and(|p| p.dispatched)
    })
    .await;
    (session, attachment, pending)
}
fn report(f: &Fixture) -> ApplicationReport {
    let observation = f.observation("w", 2);
    let state = f.broker.lock();
    let targets = state.members["w"]
        .prepared
        .as_ref()
        .unwrap()
        .targets
        .as_array()
        .unwrap();
    let instances = targets
        .iter()
        .map(|target| {
            let observed = observation
                .instances
                .iter()
                .find(|value| participants::identity(value) == *target)
                .unwrap();
            let mut result = target.clone();
            result["outcome"] = json!("unchanged");
            result["observed"] = observed.clone();
            result
        })
        .collect();
    ApplicationReport {
        instances,
        complete: true,
    }
}
#[test]
fn reattachment_does_not_retire_an_unfinished_execution_or_skip_an_entered_callback() {
    run(async {
        let f = Fixture::start().await;
        let (session, _attachment, _) = executing(&f).await;
        let attached = f
            .broker
            .attach(
                "w",
                &session,
                Role::Workspace,
                Some(Channel::new(|_| Ok(()))),
            )
            .unwrap();
        let attachment = attached["attachment"].as_str().unwrap().to_owned();
        {
            let state = f.broker.lock();
            assert_eq!(state.members["w"].retired, 0);
            assert_eq!(state.members["w"].prepared.as_ref().unwrap().sequence, 1);
            assert_eq!(
                state.members["w"].prepared.as_ref().unwrap().accepted,
                Some(false)
            );
            assert!(state.receipts[0].completed.is_none());
        }
        assert!(f
            .broker
            .participant(
                "w",
                &session,
                Operation::RetireAck {
                    attachment: attachment.clone(),
                    challenge: attached["retireThrough"]["challenge"]
                        .as_str()
                        .unwrap()
                        .into(),
                    highwater: "0".into()
                }
            )
            .is_err());
        progress(|| f.broker.lock().receipts[0].completed.is_some()).await;
        assert_eq!(f.broker.lock().members["w"].retired, 1);
        f.broker
            .participant(
                "w",
                &session,
                Operation::StatusAck {
                    attachment: attachment.clone(),
                    sequence: attached["statusSequence"].as_str().unwrap().into(),
                },
            )
            .unwrap();
        let mut observation = f.observation("w", 2);
        observation.entered = true;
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
        f.observe("w", &session, &attachment, 3);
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
        f.observe("w", &session, &attachment, 4);
        assert!(f.broker.lock().members["w"].available);
        f.stop().await;
    });
}
#[test]
fn retirement_reconciles_a_received_prepare_whose_ack_never_arrived() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", false);
        let review = f.review().await;
        f.broker
            .confirm(
                "manager",
                &f.manager,
                review["review"].as_str().unwrap(),
                "1",
                true,
                "lost-prepare-ack",
            )
            .unwrap();
        progress(|| f.broker.lock().members["w"].prepared.is_some()).await;
        {
            let mut state = f.broker.lock();
            state
                .members
                .get_mut("w")
                .unwrap()
                .prepared
                .as_mut()
                .unwrap()
                .accepted = Some(false);
        }
        f.broker.changed.notify_waiters();
        progress(|| f.broker.lock().members["w"].prepared.is_none()).await;
        let mut observation = f.observation("w", 2);
        observation.highwater = "1".into();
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
        let synchronized = f
            .broker
            .participant(
                "w",
                &session,
                Operation::Synchronize {
                    attachment: attachment.clone(),
                },
            )
            .unwrap();
        assert_eq!(synchronized["retireThrough"]["expectedHighwater"], "1");
        f.broker
            .participant(
                "w",
                &session,
                Operation::RetireAck {
                    attachment: attachment.clone(),
                    challenge: synchronized["retireThrough"]["challenge"]
                        .as_str()
                        .unwrap()
                        .into(),
                    highwater: "1".into(),
                },
            )
            .unwrap();
        f.observe("w", &session, &attachment, 3);
        assert!(f.broker.lock().members["w"].available);
        f.stop().await;
    });
}

#[test]
fn review_reports_busy_while_an_execution_owns_the_lane() {
    run(async {
        let f = Fixture::start().await;
        executing(&f).await;
        let refusal = f
            .broker
            .begin_review("manager", &f.manager, json!({"kind":"recheck"}), None)
            .await
            .unwrap_err();
        assert_eq!(refusal["code"], "busy");
        f.stop().await;
    });
}

#[test]
fn action_retirement_does_not_restart_the_initial_attachment_deadline() {
    run(async {
        let f = Fixture::start().await;
        let (_, attachment, _) = executing(&f).await;
        {
            let mut state = f.broker.lock();
            let member = state.members.get_mut("w").unwrap();
            assert_eq!(
                member.observed_attachment.as_deref(),
                Some(attachment.as_str())
            );
            member.initial_deadline = Instant::now() - Duration::from_secs(1);
        }
        f.broker
            .lock()
            .members
            .get_mut("w")
            .unwrap()
            .prepared
            .as_mut()
            .unwrap()
            .accepted = Some(false);
        f.broker.changed.notify_waiters();
        progress(|| f.broker.lock().members["w"].prepared.is_none()).await;
        f.broker.tick(Instant::now());
        {
            let state = f.broker.lock();
            let member = &state.members["w"];
            assert!(!member.attachment_retired);
            assert!(!member.available);
            assert!(member.sync_challenge.is_some());
        }
        f.stop().await;
    });
}

#[test]
fn timed_out_first_observation_cannot_revive_the_same_attachment() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", false);
        {
            let mut state = f.broker.lock();
            let member = state.members.get_mut("w").unwrap();
            member.observed_attachment = None;
            member.initial_deadline = Instant::now() - Duration::from_secs(1);
        }
        f.broker.tick(Instant::now());
        let observation = f.observation("w", 2);
        assert!(f
            .broker
            .participant(
                "w",
                &session,
                Operation::Observe {
                    attachment: attachment.clone(),
                    observation
                }
            )
            .is_err());
        assert!(f
            .broker
            .participant(
                "w",
                &session,
                Operation::Renew {
                    attachment,
                    challenge: "12345678-1234-1234-1234-123456789abc".into()
                }
            )
            .is_err());
        assert!(f.broker.lock().members["w"].attachment_retired);
        assert!(!f.broker.lock().members["w"].available);
        let attached = f
            .broker
            .attach(
                "w",
                &session,
                Role::Workspace,
                Some(Channel::new(|_| Ok(()))),
            )
            .unwrap();
        assert!(attached["attachment"].is_string());
        assert!(!f.broker.lock().members["w"].attachment_retired);
        f.stop().await;
    });
}
#[test]
fn rejected_new_generation_cannot_be_erased_by_replaying_the_last_healthy_observation() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", false);
        let old = f.observation("w", 1);
        let mut incomplete = f.observation("w", 2);
        incomplete.instances.clear();
        assert!(f
            .broker
            .participant(
                "w",
                &session,
                Operation::Observe {
                    attachment: attachment.clone(),
                    observation: incomplete
                }
            )
            .is_err());
        assert_eq!(f.broker.lock().members["w"].generation, 2);
        assert!(f.broker.lock().members["w"].observation_fault);
        assert!(f
            .broker
            .participant(
                "w",
                &session,
                Operation::Observe {
                    attachment: attachment.clone(),
                    observation: old
                }
            )
            .is_err());
        assert!(!f.broker.lock().members["w"].available);
        assert!(f
            .broker
            .begin_review("manager", &f.manager, json!({"kind":"recheck"}), None)
            .await
            .is_err());
        f.observe("w", &session, &attachment, 3);
        assert!(!f.broker.lock().members["w"].observation_fault);
        f.stop().await;
    });
}
#[test]
fn owned_progress_preserves_execution_but_external_progress_retires_it() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment, pending) = executing(&f).await;
        f.broker.lock().dirty = false;
        let mut observation = f.observation("w", 2);
        observation.owned_action = Some(pending["action"].as_str().unwrap().into());
        observation.entered = true;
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
        {
            let state = f.broker.lock();
            assert_eq!(
                state.members["w"].prepared.as_ref().unwrap().accepted,
                Some(true)
            );
            assert!(!state.dirty);
            assert!(!state.members["w"].available);
        }
        let observation = f.observation("w", 3);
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
        assert_eq!(
            f.broker.lock().members["w"]
                .prepared
                .as_ref()
                .unwrap()
                .accepted,
            Some(false)
        );
        assert!(f.broker.lock().dirty);
        f.stop().await;
    });
}
#[test]
fn application_ack_cannot_precede_dispatch_or_arrive_after_the_reporting_deadline() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment, pending) = executing(&f).await;
        let report = report(&f);
        let (source, revision) = {
            let state = f.broker.lock();
            (state.generation.to_string(), state.revision.clone())
        };
        {
            let mut state = f.broker.lock();
            state
                .members
                .get_mut("w")
                .unwrap()
                .prepared
                .as_mut()
                .unwrap()
                .dispatched = false;
        }
        let request = || Operation::Applied {
            attachment: attachment.clone(),
            action: pending["action"].as_str().unwrap().into(),
            sequence: "1".into(),
            source: source.clone(),
            revision: revision.clone(),
            report: report.clone(),
        };
        assert!(f.broker.participant("w", &session, request()).is_err());
        {
            let mut state = f.broker.lock();
            let prepared = state
                .members
                .get_mut("w")
                .unwrap()
                .prepared
                .as_mut()
                .unwrap();
            prepared.dispatched = true;
            prepared.report_deadline = Some(Instant::now() - Duration::from_secs(1));
        }
        assert_eq!(
            f.broker.participant("w", &session, request()).unwrap_err()["code"],
            "application-expired"
        );
        assert!(f.broker.lock().members["w"]
            .prepared
            .as_ref()
            .unwrap()
            .applied
            .is_none());
        f.stop().await;
    });
}
#[test]
fn release_sender_reentrancy_cannot_admit_a_second_writer_before_cleanup_finishes() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment, _) = executing(&f).await;
        let saved = f.settings.operations().read().await.unwrap();
        let manager = f.manager.clone();
        let weak = Arc::downgrade(&f.broker);
        let result = Arc::new(Mutex::new(None));
        let output = result.clone();
        let channel = Channel::new(move |body| {
            let tauri::ipc::InvokeResponseBody::Json(raw) = body else {
                panic!("JSON");
            };
            let raw: String = serde_json::from_str(&raw).unwrap();
            let event: Value = serde_json::from_str(&raw).unwrap();
            if event["kind"] == "release" {
                let broker = weak.upgrade().unwrap();
                let _ = broker.status(Role::Manager);
                let error = broker
                    .resource_save(
                        "manager",
                        &manager,
                        "2",
                        saved.saved.revision,
                        crate::wire::Limits::from(&saved.saved.settings),
                        "reentrant-writer",
                    )
                    .err();
                *output.lock().unwrap() = Some(error);
            }
            Ok(())
        });
        let old = {
            let mut state = f.broker.lock();
            state
                .members
                .get_mut("w")
                .unwrap()
                .events
                .replace(Arc::new(channel))
        };
        drop(old);
        f.broker
            .participant("w", &session, Operation::Release { attachment })
            .unwrap();
        progress(|| result.lock().unwrap().is_some()).await;
        assert_eq!(
            result.lock().unwrap().as_ref().unwrap().as_ref().unwrap()["code"],
            "busy"
        );
        progress(|| f.broker.lock().tasks == 0).await;
        assert!(f.broker.lock().lane.is_none());
        assert_eq!(f.broker.lock().manager_highwater[&f.manager], 1);
        f.stop().await;
    });
}
#[test]
fn policy_review_has_no_inline_lifecycle_work_and_manual_policy_still_rechecks() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", true);
        let ordinary = f.review().await;
        assert!(!ordinary["plan"]["starts"].as_array().unwrap().is_empty());
        let raw = f
            .broker
            .begin_review(
                "manager",
                &f.manager,
                json!({"kind":"recheck"}),
                Some(RetryPolicy::Manual),
            )
            .await
            .unwrap();
        let review: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(review["plan"]["starts"], json!([]));
        assert_eq!(review["plan"]["stops"], json!([]));
        assert!(review["plan"]["instances"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["action"] == "none"));
        f.broker
            .confirm(
                "manager",
                &f.manager,
                review["review"].as_str().unwrap(),
                "1",
                true,
                "manual-policy",
            )
            .unwrap();
        progress(|| f.broker.lock().receipts[0].durable["kind"] == "saved").await;
        f.broker
            .participant(
                "w",
                &session,
                Operation::Release {
                    attachment: attachment.clone(),
                },
            )
            .unwrap();
        progress(|| f.broker.lock().tasks == 0).await;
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
        f.broker.maybe_automatic();
        progress(|| f.broker.lock().receipts.len() == 2).await;
        assert_eq!(f.broker.lock().receipts[1].manager, "@automatic");
        f.stop().await;
    });
}
#[test]
fn zero_native_members_is_not_confused_with_a_missing_peer_for_unopened_choices() {
    run(async {
        let f = Fixture::start().await;
        let request = json!({"kind":"application-choice","component":{"packageId":enablement_catalog::PACKAGE_ID,"componentId":"provider"},"choice":"disabled"});
        let raw = f
            .broker
            .begin_review("manager", &f.manager, request, None)
            .await
            .unwrap();
        let review: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(review["plan"]["instances"], json!([]));
        f.broker
            .confirm(
                "manager",
                &f.manager,
                review["review"].as_str().unwrap(),
                "1",
                true,
                "unopened-choice",
            )
            .unwrap();
        progress(|| f.broker.lock().receipts[0].completed.is_some()).await;
        assert_eq!(f.broker.lock().receipts[0].durable["kind"], "saved");
        assert!(f.broker.lock().members.is_empty());
        f.stop().await;
    });
}
#[test]
fn refresh_cannot_hot_replace_the_fixed_registration_population() {
    run(async {
        let f = Fixture::start().await;
        let mut capture = enablement_catalog::capture(&f.session.handle)
            .await
            .unwrap();
        capture.planning["projects"].as_array_mut().unwrap().pop();
        assert_eq!(
            f.broker
                .validate_catalog_refresh(&capture, None)
                .unwrap_err()["code"],
            "catalog-replacement-required"
        );
        assert!(f.broker.lock().invalid);
        assert_eq!(
            f.broker.lock().catalog.planning["projects"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        f.stop().await;
    });
}
#[test]
fn retirement_ack_requires_a_new_generation_before_preparation_can_resume() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", false);
        f.broker.lock().dirty = false;
        let challenge = random_marker();
        {
            let mut state = f.broker.lock();
            let member = state.members.get_mut("w").unwrap();
            member.sync_challenge = Some(challenge.clone());
            member.sync_expected = member.synchronized;
        }
        f.observe("w", &session, &attachment, 2);
        let before_ack = f.observation("w", 2);
        f.broker
            .participant(
                "w",
                &session,
                Operation::RetireAck {
                    attachment: attachment.clone(),
                    challenge,
                    highwater: "0".into(),
                },
            )
            .unwrap();
        {
            let state = f.broker.lock();
            let member = &state.members["w"];
            assert!(member.refresh_required);
            assert_eq!(member.retirement_generation, Some(2));
            assert!(!member.available);
        }
        assert_eq!(
            f.broker
                .participant(
                    "w",
                    &session,
                    Operation::Observe {
                        attachment: attachment.clone(),
                        observation: before_ack
                    }
                )
                .unwrap_err()["code"],
            "stale-observation"
        );
        assert!(!f.broker.lock().members["w"].available);
        f.observe("w", &session, &attachment, 3);
        {
            let state = f.broker.lock();
            let member = &state.members["w"];
            assert!(!member.refresh_required);
            assert_eq!(member.retirement_generation, None);
            assert!(member.available);
        }
        f.stop().await;
    });
}

#[test]
fn full_ordinary_budget_preserves_renewal_and_stop_capacity() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", false);
        let retained = EnablementBroker::retained(&f.broker.lock()).unwrap();
        let budget = f.broker.reserve_work(NORMAL_CAP - retained).unwrap();
        assert!(f.broker.reserve_work(1).is_err());
        assert_eq!(
            EnablementBroker::retained(&f.broker.lock()).unwrap(),
            NORMAL_CAP
        );
        let payload = json!({"version":1,"session":session,"service":f.broker.service,"operation":{"kind":"renew","attachment":attachment,"challenge":"12345678-1234-1234-1234-123456789abc"}}).to_string();
        let renewed = f.broker.request("w", &payload, None).await.unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&renewed).unwrap()["valid"],
            true
        );
        assert_eq!(
            EnablementBroker::retained(&f.broker.lock()).unwrap(),
            NORMAL_CAP
        );
        f.broker.stop_admission();
        assert!(f.broker.lock().stopping);
        assert!(!f.broker.lock().members["w"].available);
        drop(budget);
        assert_eq!(f.broker.lock().reserved.load(Ordering::Acquire), 0);
        f.stop().await;
    });
}

#[test]
fn oversized_observation_growth_keeps_the_last_facts_and_closes_admission() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", false);
        let before = f.broker.lock().members["w"].observation.clone().unwrap();
        let observation = f.observation("w", 2);
        let bytes = protocol::encoded_len(&observation, OBSERVATION_CAP).unwrap();
        let retained = EnablementBroker::retained(&f.broker.lock()).unwrap();
        let budget = f
            .broker
            .reserve_work(NORMAL_CAP - retained - bytes + 1)
            .unwrap();
        let error = f
            .broker
            .participant(
                "w",
                &session,
                Operation::Observe {
                    attachment,
                    observation,
                },
            )
            .unwrap_err();
        assert_eq!(error["code"], "encoded-budget");
        {
            let state = f.broker.lock();
            let member = &state.members["w"];
            assert!(Arc::ptr_eq(member.observation.as_ref().unwrap(), &before));
            assert!(member.observation_fault);
            assert!(!member.available);
        }
        drop(budget);
        f.stop().await;
    });
}

#[test]
fn full_budget_refuses_confirmation_without_consuming_sequence_or_writing() {
    run(async {
        let f = Fixture::start().await;
        f.member("w", true);
        let review = f.review().await;
        let before = f.session.handle.read_enablement().await.unwrap();
        let retained = EnablementBroker::retained(&f.broker.lock()).unwrap();
        let budget = f.broker.reserve_work(NORMAL_CAP - retained).unwrap();
        let error = f
            .broker
            .confirm(
                "manager",
                &f.manager,
                review["review"].as_str().unwrap(),
                "1",
                true,
                "budget-refusal",
            )
            .unwrap_err();
        assert_eq!(error["code"], "encoded-budget");
        {
            let state = f.broker.lock();
            assert!(state.lane.is_none());
            assert_eq!(state.manager_highwater[&f.manager], 0);
            assert!(state.receipts.is_empty());
        }
        drop(budget);
        let after = f.session.handle.read_enablement().await.unwrap();
        assert!(before.stamp.same_provenance(&after.stamp));
        f.stop().await;
    });
}

#[test]
fn report_budget_exhaustion_preserves_saved_receipt_and_terminates_unfinished() {
    run(async {
        let f = Fixture::start().await;
        let (session, attachment) = f.member("w", true);
        let request = json!({"kind":"application-choice","component":{"packageId":enablement_catalog::PACKAGE_ID,"componentId":"provider"},"choice":"enabled"});
        let raw = f
            .broker
            .begin_review("manager", &f.manager, request, None)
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
                "saved-budget-fallback",
            )
            .unwrap();
        progress(|| {
            f.broker.lock().members["w"]
                .prepared
                .as_ref()
                .is_some_and(|p| p.dispatched)
        })
        .await;
        let report = report(&f);
        let (source, revision, retained) = {
            let state = f.broker.lock();
            assert_eq!(state.receipts[0].durable["kind"], "saved");
            (
                state.generation.to_string(),
                state.revision.clone(),
                EnablementBroker::retained(&state).unwrap(),
            )
        };
        let budget = f.broker.reserve_work(NORMAL_CAP - retained).unwrap();
        let error = f
            .broker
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
            .unwrap_err();
        assert_eq!(error["code"], "encoded-budget");
        progress(|| f.broker.lock().receipts[0].completed.is_some()).await;
        {
            let state = f.broker.lock();
            assert_eq!(state.receipts[0].durable["kind"], "saved");
            assert_eq!(state.receipts[0].admission, "admitted");
            assert_eq!(
                state.receipts[0].runtime["members"]["w"]["kind"],
                "unfinished"
            );
            assert!(EnablementBroker::retained(&state).unwrap() <= TOTAL_CAP);
        }
        drop(budget);
        f.stop().await;
    });
}

#[test]
fn typed_uncertainty_does_not_change_when_the_service_later_becomes_invalid() {
    use super::super::operations::native_outcome;
    use crate::plugin_registry::RegistryError;
    run(async {
        let f = Fixture::start().await;
        let completion = RegistryError::completion_unknown("transaction-looking diagnostic".into());
        let transaction =
            RegistryError::transaction_unknown("completion-looking diagnostic".into());
        assert!(f.session.handle.is_service_valid());
        assert_eq!(native_outcome(&completion), "completion-outcome-unknown");
        assert_eq!(native_outcome(&transaction), "transaction-outcome-unknown");
        f.session.owner.shutdown().await.unwrap();
        assert!(!f.session.handle.is_service_valid());
        assert_eq!(native_outcome(&completion), "completion-outcome-unknown");
        assert_eq!(native_outcome(&transaction), "transaction-outcome-unknown");
        f.broker.shutdown().await;
        f.settings.shutdown().await;
    });
}

#[test]
fn dropping_an_idle_owner_does_not_leave_a_strong_watcher_cycle_or_charged_reader() {
    run(async {
        let Fixture {
            broker,
            settings,
            session,
            _dir,
            manager: _,
        } = Fixture::start().await;
        let weak = Arc::downgrade(&broker);
        drop(broker);
        progress(|| weak.upgrade().is_none()).await;
        settings.shutdown().await;
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        let mut readers = Vec::new();
        for _ in 0..8 {
            readers.push(session.handle.observe_validity().unwrap());
        }
        drop(readers);
        session.owner.shutdown().await.unwrap();
        drop(_dir);
    });
}
#[test]
fn a_guarded_settings_authority_cannot_be_rebound_to_another_registry_service() {
    run(async {
        let first = Fixture::start().await;
        let second = Fixture::start().await;
        let result = EnablementBroker::start(
            second.session.handle.clone(),
            first.broker.authority.clone(),
            first.broker.writer.clone(),
        )
        .await;
        assert_eq!(
            result.err().unwrap()["code"],
            "guarded-settings-service-mismatch"
        );
        assert!(first.session.handle.is_service_valid());
        assert!(second.session.handle.is_service_valid());
        first.stop().await;
        second.stop().await;
    });
}
#[test]
fn foreign_channel_destructor_runs_outside_state_and_records_cleanup_failure() {
    run(async {
        struct Cleanup {
            broker: std::sync::Weak<EnablementBroker>,
            called: Arc<AtomicBool>,
        }
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let broker = self.broker.upgrade().unwrap();
                let _ = broker.status(Role::Manager);
                self.called.store(true, Ordering::SeqCst);
                panic!("injected transport destructor");
            }
        }
        let f = Fixture::start().await;
        let (session, _) = f.member("w", false);
        let called = Arc::new(AtomicBool::new(false));
        let cleanup = Cleanup {
            broker: Arc::downgrade(&f.broker),
            called: called.clone(),
        };
        let channel = Channel::new(move |_| {
            let _ = &cleanup;
            Ok(())
        });
        let old = {
            let mut state = f.broker.lock();
            state
                .members
                .get_mut("w")
                .unwrap()
                .events
                .replace(Arc::new(channel))
        };
        drop(old);
        assert_eq!(
            f.broker
                .attach(
                    "w",
                    &session,
                    Role::Workspace,
                    Some(Channel::new(|_| Ok(())))
                )
                .unwrap_err()["code"],
            "transport-cleanup-failed"
        );
        assert!(called.load(Ordering::SeqCst));
        f.broker.shutdown().await;
        assert!(!f.broker.cleanup_succeeded());
        f.settings.shutdown().await;
        f.session.owner.shutdown().await.unwrap();
    });
}
