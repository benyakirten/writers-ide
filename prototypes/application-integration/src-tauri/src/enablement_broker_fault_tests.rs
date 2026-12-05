use super::*;
use crate::enablement_broker::faults::Cutoff;

async fn begin(f: &Fixture) -> (String, String) {
    let raw = f.broker.begin_review("manager", &f.manager, json!({"kind":"application-choice","component":{"packageId":enablement_catalog::PACKAGE_ID,"componentId":"provider"},"choice":"disabled"}), None).await.unwrap();
    let review: Value = serde_json::from_str(&raw).unwrap();
    let result = f
        .broker
        .confirm(
            "manager",
            &f.manager,
            review["review"].as_str().unwrap(),
            "1",
            true,
            "cutoff-fault",
        )
        .unwrap();
    (
        review["review"].as_str().unwrap().into(),
        result["action"].as_str().unwrap().into(),
    )
}
#[test]
fn ordinary_brokers_do_not_expose_native_fault_controls() {
    run(async {
        let f = Fixture::start().await;
        assert_eq!(
            f.broker
                .campaign_arm(Cutoff::BeforeAdmission)
                .err()
                .unwrap()["code"],
            "fault-controls-disabled"
        );
        assert_eq!(
            f.broker.campaign_expire_receipt("missing").unwrap_err()["code"],
            "fault-controls-disabled"
        );
        assert_eq!(
            f.broker.campaign_fill_budget().err().unwrap()["code"],
            "fault-controls-disabled"
        );
        f.stop().await;
    });
}
#[test]
fn native_participant_termination_on_each_side_of_cutoff_preserves_ownership() {
    for point in [Cutoff::BeforeAdmission, Cutoff::AfterAdmission] {
        run(async move {
            let f = Fixture::start_mode(true).await;
            let (session, _) = f.member("w", true);
            f.broker.lock().dirty = false;
            let before = f.broker.campaign_durable().await.unwrap();
            let ticket = f.broker.campaign_arm(point).unwrap();
            let (_, action) = begin(&f).await;
            progress(|| ticket.observation()["action"] == action).await;
            let held = f.broker.campaign_receipt(&action).unwrap();
            assert!(!f.broker.campaign_quiescent().unwrap());
            assert_eq!(
                held["admission"],
                if point == Cutoff::BeforeAdmission {
                    "preparing"
                } else {
                    "admitted"
                }
            );
            assert!(f.broker.campaign_expire_receipt(&action).is_err());
            assert!(f.broker.authority.revoke_lifetime("w", &session));
            f.broker.terminated("w", &session);
            ticket.release();
            progress(|| {
                f.broker
                    .campaign_receipt(&action)
                    .is_ok_and(|r| r["terminal"] == true)
            })
            .await;
            let receipt = f.broker.campaign_receipt(&action).unwrap();
            let after = f.broker.campaign_durable().await.unwrap();
            if point == Cutoff::BeforeAdmission {
                assert_eq!(receipt["admission"], "not-admitted");
                assert_eq!(receipt["durable"]["kind"], "not-admitted");
                assert_eq!(before, after);
            } else {
                assert_eq!(receipt["admission"], "admitted");
                assert_eq!(receipt["durable"]["kind"], "saved");
                assert_eq!(after["providerChoice"], false);
                assert_eq!(receipt["runtime"]["members"]["w"]["kind"], "departed");
            }
            assert_eq!(ticket.observation()["forcedRelease"], false);
            progress(|| f.broker.campaign_quiescent().unwrap()).await;
            f.stop().await;
        });
    }
}
#[test]
fn lost_manager_and_dropped_fault_ticket_cannot_cancel_an_admitted_write() {
    run(async {
        let f = Fixture::start_mode(true).await;
        f.member("w", true);
        f.broker.lock().dirty = false;
        let ticket = f.broker.campaign_arm(Cutoff::AfterAdmission).unwrap();
        let (_, action) = begin(&f).await;
        progress(|| ticket.observation()["action"] == action).await;
        assert!(f.broker.authority.revoke_lifetime("manager", &f.manager));
        f.broker.terminated("manager", &f.manager);
        drop(ticket);
        progress(|| {
            f.broker
                .campaign_receipt(&action)
                .is_ok_and(|r| r["durable"]["kind"] == "saved")
        })
        .await;
        assert_eq!(
            f.broker.campaign_durable().await.unwrap()["providerChoice"],
            false
        );
        f.stop().await;
    });
}
#[test]
fn abandoned_gate_capacity_is_reusable_and_shutdown_releases_an_admitted_gate() {
    run(async {
        let f = Fixture::start_mode(true).await;
        f.member("w", true);
        f.broker.lock().dirty = false;
        let abandoned = f.broker.campaign_arm(Cutoff::BeforeAdmission).unwrap();
        drop(abandoned);
        let ticket = f.broker.campaign_arm(Cutoff::AfterAdmission).unwrap();
        let (_, action) = begin(&f).await;
        progress(|| ticket.observation()["action"] == action).await;
        f.broker.stop_admission();
        progress(|| {
            f.broker
                .campaign_receipt(&action)
                .is_ok_and(|r| r["durable"]["kind"] == "saved")
        })
        .await;
        assert_eq!(ticket.observation()["forcedRelease"], true);
        assert_eq!(
            f.broker.campaign_durable().await.unwrap()["providerChoice"],
            false
        );
        f.stop().await;
        drop(ticket);
    });
}

#[test]
fn real_worker_faults_retain_admitted_uncertainty_and_prevent_replay() {
    use crate::plugin_registry::RegistryWorkerFault;
    for (fault, expected) in [
        (
            RegistryWorkerFault::DeferredConstraintCommitFailure,
            "transaction-outcome-unknown",
        ),
        (
            RegistryWorkerFault::DropWriteCompletion,
            "completion-outcome-unknown",
        ),
    ] {
        run(async move {
            let f = Fixture::start_mode(true).await;
            f.broker.lock().dirty = false;
            let ticket = f.broker.campaign_arm_write_fault(fault).unwrap();
            let (review, action) = begin(&f).await;
            progress(|| {
                f.broker
                    .campaign_receipt(&action)
                    .is_ok_and(|r| r["terminal"] == true)
            })
            .await;
            let receipt = f.broker.campaign_receipt(&action).unwrap();
            assert_eq!(receipt["admission"], "admitted");
            assert_eq!(receipt["durable"]["kind"], expected);
            assert_eq!(ticket.observation()["action"], action);
            assert_eq!(ticket.observation()["armed"], true);
            assert_eq!(ticket.observation()["admitted"], true);
            assert_eq!(f.broker.result(&f.manager, "1").unwrap(), receipt);
            assert_eq!(
                f.broker
                    .confirm("manager", &f.manager, &review, "1", true, "cutoff-fault")
                    .unwrap(),
                receipt
            );
            assert!(f.broker.lock().invalid);
            assert_eq!(
                f.broker
                    .begin_review("manager", &f.manager, json!({"kind":"recheck"}), None)
                    .await
                    .unwrap_err()["code"],
                "unavailable"
            );
            f.stop().await;
        });
    }
}

#[test]
fn native_expiry_uses_retirement_highwater_and_releases_only_completed_details() {
    run(async {
        let f = Fixture::start_mode(true).await;
        f.broker.lock().dirty = false;
        let (_, action) = begin(&f).await;
        progress(|| {
            f.broker
                .campaign_receipt(&action)
                .is_ok_and(|r| r["terminal"] == true)
        })
        .await;
        let before = f.broker.campaign_durable().await.unwrap();
        f.broker.campaign_expire_receipt(&action).unwrap();
        assert_eq!(
            f.broker.campaign_receipt(&action).unwrap_err()["code"],
            "result-expired"
        );
        assert_eq!(
            f.broker.result(&f.manager, "1").unwrap_err()["code"],
            "result-expired"
        );
        assert_eq!(
            f.broker
                .confirm(
                    "manager",
                    &f.manager,
                    "missing-review",
                    "1",
                    true,
                    "cutoff-fault"
                )
                .unwrap_err()["code"],
            "result-expired"
        );
        assert_eq!(f.broker.campaign_durable().await.unwrap(), before);
        assert_eq!(f.broker.lock().manager_highwater[&f.manager], 1);
        f.stop().await;
    });
}
