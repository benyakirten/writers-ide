//! Portable tests only. These do not observe a desktop or native window.
use super::*;
use std::{
    collections::BTreeMap,
    sync::{atomic::AtomicBool, mpsc, Mutex},
};

fn driver(variant: &str) -> (tempfile::TempDir, Driver) {
    let directory = tempfile::tempdir().unwrap();
    let run_id = "a".repeat(32);
    std::fs::write(
        directory.path().join(crate::owned::MARKER),
        format!("{{\"schema\":1,\"runId\":\"{run_id}\"}}"),
    )
    .unwrap();
    let owned = crate::owned::OwnedParent::validate(
        std::fs::canonicalize(directory.path()).unwrap(),
        run_id,
        false,
    )
    .unwrap();
    let (sender, _) = mpsc::sync_channel(128);
    let bridge = Arc::new(Bridge {
        sender,
        evidence: Arc::new(Mutex::new(super::super::super::report::Recorder::new(
            &owned, variant,
        ))),
        owned,
        registrations: Mutex::new(BTreeMap::new()),
        exit: Mutex::new(None),
        deadline: Mutex::new(Instant::now()),
        stopped: AtomicBool::new(false),
    });
    (directory, Driver::new(bridge, variant.into()))
}
fn release(driver: &mut Driver, platform: Platform, quit: bool) -> Vec<Effect> {
    driver.model = Lifecycle::new(
        NativeClock(Instant::now()),
        platform,
        driver.owner.clone(),
        Counter::ZERO,
    );
    driver
        .model
        .document_changed(&driver.owner, counter(1).unwrap())
        .unwrap();
    let tag = CloseTag {
        owner: driver.owner.clone(),
        request: CloseRequestId::parse(&crate::owned::random_marker()).unwrap(),
        attempt: CleanupAttemptId::parse(&crate::owned::random_marker()).unwrap(),
        fence: FenceId::parse(&crate::owned::random_marker()).unwrap(),
        generation: counter(1).unwrap(),
    };
    if quit {
        driver.model.native_quit(Some(tag.clone())).unwrap();
    } else {
        driver.model.native_close(tag.clone()).unwrap();
    }
    driver.model.accept(&tag).unwrap();
    for completion in [
        Completion::Hidden {
            tag: tag.clone(),
            success: true,
        },
        Completion::HostCleanup {
            tag: tag.clone(),
            success: true,
        },
        Completion::NativeDrain {
            tag: tag.clone(),
            success: true,
        },
        Completion::DestroyRequested {
            tag: tag.clone(),
            success: true,
        },
    ] {
        driver.model.complete(completion).unwrap();
    }
    driver.tag = Some(tag);
    driver
        .model
        .native_evidence(NativeEvidence::Destroyed {
            owner: driver.owner.clone(),
        })
        .unwrap()
}
#[test]
fn acknowledged_idle_clock_has_exact_five_second_boundary() {
    let mut watch = IdleWatch::default();
    assert!(watch.schedule(IdleProbe::Complete, 0).is_err());
    watch.schedule(IdleProbe::Start, 0).unwrap();
    assert!(watch.schedule(IdleProbe::Start, 1).is_err());
    assert!(watch.acknowledge(IdleProbe::Complete, true, 2).is_err());
    watch.acknowledge(IdleProbe::Start, true, 4000).unwrap();
    assert!(watch.schedule(IdleProbe::Complete, 8999).is_err());
    watch.schedule(IdleProbe::Complete, 9000).unwrap();
    watch.acknowledge(IdleProbe::Complete, true, 10000).unwrap();
    assert!(watch.acknowledge(IdleProbe::Complete, true, 10001).is_err());
    assert!(watch.schedule(IdleProbe::Start, 10002).is_err());
}
#[test]
fn missing_late_nonempty_and_unsolicited_ui_acknowledgements_fail() {
    for probe in [IdleProbe::Start, IdleProbe::Complete] {
        let mut watch = IdleWatch::default();
        assert!(watch.acknowledge(probe, true, 0).is_err());
    }
    let mut watch = IdleWatch::default();
    watch.schedule(IdleProbe::Start, 10).unwrap();
    assert!(watch.check_timeout(5009).is_ok());
    assert!(watch.check_timeout(5010).is_err());
    assert!(watch.acknowledge(IdleProbe::Start, true, 5010).is_err());
    let mut watch = IdleWatch::default();
    watch.schedule(IdleProbe::Start, 0).unwrap();
    assert!(watch.acknowledge(IdleProbe::Start, false, 1).is_err());
}
#[test]
fn all_platforms_distinguish_normal_close_and_explicit_quit_and_exact_one_shot_permits() {
    for platform in [Platform::MacOs, Platform::Windows, Platform::Linux] {
        for quit in [false, true] {
            let (_directory, mut driver) = driver("l10-last-window");
            let effects = release(&mut driver, platform, quit);
            if platform == Platform::MacOs && !quit {
                assert!(matches!(effects.as_slice(), [Effect::EnterIdle { .. }]));
                assert_eq!(driver.model.phase(), Phase::Idle);
                assert!(driver.model.owner().is_none());
                assert!(!driver.model.starts_allowed());
                let effects = driver.model.native_quit(None).unwrap();
                assert!(matches!(effects.as_slice(), [Effect::Exit { .. }]));
            } else {
                let [Effect::Exit { permit }] = effects.as_slice() else {
                    panic!("expected exact Exit");
                };
                let mut foreign = permit.clone();
                foreign.tag.fence = FenceId::parse(&crate::owned::random_marker()).unwrap();
                assert!(!driver.model.consume_exit_permit(&foreign));
                assert!(driver.model.consume_exit_permit(permit));
                assert!(!driver.model.consume_exit_permit(permit));
            }
        }
    }
}
#[test]
fn fixed_quit_rejects_foreign_repeated_unready_and_early_idle_intents() {
    for variant in ["l03-fast", "l10-fixture-quit", "l10-last-window"] {
        let (_directory, mut driver) = driver(variant);
        assert!(driver.dispatch_quit(QuitSource::FixtureScript).is_err());
        driver.platform.scripted = true;
        assert!(driver.dispatch_quit(QuitSource::FixtureScript).is_err());
    }
}
#[test]
fn cancelled_quit_preserves_owner_and_lost_acceptance_cannot_dispose_twice() {
    let (_directory, mut driver) = driver("l10-fixture-quit");
    release(&mut driver, Platform::Linux, true);
    let tag = driver.tag.clone().unwrap();
    driver.model = Lifecycle::new(
        NativeClock(Instant::now()),
        Platform::Linux,
        driver.owner.clone(),
        Counter::ZERO,
    );
    driver
        .model
        .document_changed(&driver.owner, counter(1).unwrap())
        .unwrap();
    driver.model.native_quit(Some(tag.clone())).unwrap();
    let cancellation = driver.model.cancel(&tag).unwrap();
    assert!(!cancellation.iter().any(|effect| matches!(
        effect,
        Effect::Hide { .. }
            | Effect::CleanupHost { .. }
            | Effect::Destroy { .. }
            | Effect::Exit { .. }
    )));
    assert_eq!(driver.model.owner(), Some(&driver.owner));
    assert_eq!(
        driver
            .model
            .close_status(&driver.owner, &tag.request)
            .unwrap()
            .outcome,
        CloseOutcome::Cancelled
    );

    let mut fresh = tag.clone();
    fresh.request = CloseRequestId::parse(&crate::owned::random_marker()).unwrap();
    fresh.attempt = CleanupAttemptId::parse(&crate::owned::random_marker()).unwrap();
    fresh.fence = FenceId::parse(&crate::owned::random_marker()).unwrap();
    driver
        .model
        .complete(Completion::FreshCapture {
            tag,
            generation: counter(1).unwrap(),
        })
        .unwrap();
    driver.model.native_quit(Some(fresh.clone())).unwrap();
    let accepted = driver.model.accept(&fresh).unwrap();
    assert!(accepted
        .iter()
        .any(|effect| matches!(effect, Effect::Hide { .. })));
    // A transport reply loss does not undo acceptance or grant another cleanup.
    assert!(driver.model.accept(&fresh).unwrap().is_empty());
    assert!(driver.model.cancel(&fresh).is_err());
    assert_eq!(
        driver
            .model
            .close_status(&driver.owner, &fresh.request)
            .unwrap()
            .outcome,
        CloseOutcome::Accepted
    );
}
#[test]
fn retained_permit_waits_for_late_ready_and_actual_status_destruction() {
    for early_ready in [false, true] {
        let (_directory, mut driver) = driver("l10-last-window");
        let effects = release(&mut driver, Platform::Linux, false);
        let [Effect::Exit { permit }] = effects.as_slice() else {
            panic!("Exit missing");
        };
        driver.platform.permit = Some(permit.clone());
        if !early_ready {
            assert_eq!(status_action(true, false, false), StatusAction::Wait);
            assert_eq!(driver.platform.permit.as_ref(), Some(permit));
        }
        assert_eq!(status_action(true, true, false), StatusAction::Destroy);
        assert_eq!(status_action(true, true, true), StatusAction::Wait);
        assert_eq!(driver.platform.permit.as_ref(), Some(permit));
        assert_eq!(status_action(false, true, true), StatusAction::Complete);
        let retained = driver.platform.permit.take().unwrap();
        assert!(driver.model.consume_exit_permit(&retained));
        assert!(!driver.model.consume_exit_permit(&retained));
    }
}
#[test]
fn idle_checks_reject_live_model_ownership_and_unreleased_ledgers() {
    let (_directory, mut driver) = driver("l10-last-window");
    assert!(driver.check_idle().is_err());
    release(&mut driver, Platform::MacOs, false);
    driver.platform.released = driver.tag.clone();
    // Model Idle alone cannot certify native cleanup or destruction.
    assert!(driver.released_ledger().is_err());
    driver.actual_destroyed = Some("1".into());
    driver.destroyed_delivered = Some("2".into());
    driver.native_joined = Some("3".into());
    driver.consumer = Some("4".into());
    driver.provider = Some("5".into());
    driver.drain = Some("6".into());
    assert!(driver.released_ledger().is_ok());
    let binding = Binding::new(
        Role::Status,
        "b".repeat(32),
        driver.owner.clone(),
        1,
        None,
        "status",
    );
    driver.bridge.registrations.lock().unwrap().insert(
        binding.label.clone(),
        native::Registration {
            document: binding.document.clone(),
            role: Role::Status,
            binding,
            navigated: true,
            attached: true,
            revoked: false,
            destroyed: false,
        },
    );
    assert!(driver.released_ledger().is_err());
    for registration in driver.bridge.registrations.lock().unwrap().values_mut() {
        registration.destroyed = true;
        registration.revoked = true;
    }
    assert!(driver.released_ledger().is_ok());
}
#[test]
fn failed_terminal_commit_cannot_arm_graceful_bridge_slot() {
    let slot = Mutex::new(None);
    let result =
        native::commit_and_arm_exit(&slot, 0, || Err("injected terminal write failure".into()));
    assert!(result.is_err());
    assert_eq!(*slot.lock().unwrap(), None);
    let mut committed = false;
    native::commit_and_arm_exit(&slot, 0, || {
        assert!(slot.lock().unwrap().is_none());
        committed = true;
        Ok(())
    })
    .unwrap();
    assert!(committed);
    assert_eq!(*slot.lock().unwrap(), Some(0));
    assert!(
        native::commit_and_arm_exit(&slot, 0, || panic!("must not overwrite pending slot"))
            .is_err()
    );
}
#[test]
fn exit_callback_slot_matches_once_without_overwriting_or_classifying_none() {
    let mut slot = None;
    native::arm_exit(&mut slot, 0).unwrap();
    assert!(native::arm_exit(&mut slot, 0).is_err());
    assert!(!native::take_exit(&mut slot, None));
    assert!(!native::take_exit(&mut slot, Some(2)));
    assert_eq!(slot, Some(0));
    assert!(native::take_exit(&mut slot, Some(0)));
    assert!(!native::take_exit(&mut slot, Some(0)));
    assert!(!native::take_exit(&mut slot, None));
}
