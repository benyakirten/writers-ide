//! Model-only gate checks. No native traces or desktop claims are produced.

#[test]
fn lost_reply_retains_the_original_effect_and_exact_model_projection() {
    let owner = fresh_owner();
    let tag = CloseTag {
        owner: owner.clone(),
        request: CloseRequestId::parse(&"b".repeat(32)).unwrap(),
        attempt: CleanupAttemptId::parse(&"c".repeat(32)).unwrap(),
        fence: FenceId::parse(&"d".repeat(32)).unwrap(),
        generation: Counter::ZERO,
    };
    let mut model = Lifecycle::new(
        NativeClock(Instant::now()),
        Platform::MacOs,
        owner.clone(),
        Counter::ZERO,
    );
    model.native_close(tag.clone()).unwrap();
    let pending = wire::CloseState::project(&model.close_status(&owner, &tag.request).unwrap());
    assert_eq!(pending.outcome, wire::Outcome::Awaiting);
    assert_eq!(pending.accepted_generation, None);
    assert!(!pending.retained("0"));
    let mut effects = model.accept(&tag).unwrap();
    let original = effects.pop().unwrap();
    assert!(matches!(&original, Effect::CleanupHost { tag: held } if held == &tag));
    model
        .complete(Completion::Hidden {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    let state = wire::CloseState::project(&model.close_status(&owner, &tag.request).unwrap());
    assert!(state.retained("0"));
    assert!(!state.retained("1"));
    let mut recovery = Recovery {
        held: Some(original),
        withheld: Some("injected-reply-failure".into()),
        ..Recovery::default()
    };
    assert!(!recovery.ready(&state, "0"));
    recovery.reads.push((state.clone(), "first-read".into()));
    assert!(model.accept(&tag).unwrap().is_empty());
    recovery.duplicate = Some("no-effects".into());
    assert!(model.cancel(&tag).is_err());
    recovery.late_cancel = Some("refused".into());
    assert!(!recovery.ready(&state, "0"));
    let second = wire::CloseState::project(&model.close_status(&owner, &tag.request).unwrap());
    assert_eq!(state, second);
    recovery.reads.push((second, "second-read".into()));
    assert!(recovery.ready(&state, "0"));
    assert!(!recovery.ready(&state, "1"));
    let mut stale = tag.clone();
    stale.generation = Counter::new(1).unwrap();
    assert!(model.accept(&stale).is_err());
    stale = tag.clone();
    stale.attempt = CleanupAttemptId::parse(&"e".repeat(32)).unwrap();
    assert!(model.accept(&stale).is_err());
    stale = tag.clone();
    stale.owner.document = DocumentId::parse(&"f".repeat(32)).unwrap();
    assert!(model.accept(&stale).is_err());
    recovery.acknowledged = Some("fenced-acknowledgement".into());
    assert!(!recovery.ready(&state, "0"));
    let original = recovery.held.take().unwrap();
    assert!(matches!(original, Effect::CleanupHost { tag: held } if held == tag));
    assert!(recovery.held.take().is_none());
    assert_eq!(model.owner(), Some(&owner));
}

#[test]
fn hidden_deadline_and_manual_release_use_injected_instants_without_sleep() {
    let since = Instant::now();
    let mut progress = HiddenProgress {
        since: Some(since),
        ..HiddenProgress::default()
    };
    assert!(!progress.due(since));
    assert!(!progress.due(since + Duration::from_millis(59_999)));
    assert!(progress.due(since + Duration::from_secs(60)));
    assert!(progress.startable());
    assert!(!progress.reportable(wire::Probe::Timer, since + HIDDEN_INTERVAL));
    progress.scheduled = Some("scheduled-once".into());
    assert!(!progress.startable());
    assert!(!progress.reportable(wire::Probe::Timer, since + Duration::from_millis(59_999)));
    assert!(progress.reportable(wire::Probe::Timer, since + HIDDEN_INTERVAL));
    assert!(!progress.reportable(wire::Probe::Ipc, since + HIDDEN_INTERVAL));
    progress.sent = Some("bound-event-sent-once".into());
    assert!(progress.reportable(wire::Probe::Ipc, since + HIDDEN_INTERVAL));
    assert!(!progress.releasable(false));
    progress.timer = Some("timer".into());
    assert!(!progress.reportable(wire::Probe::Timer, since + HIDDEN_INTERVAL));
    assert!(!progress.releasable(false));
    progress.ipc = Some("ipc".into());
    assert!(!progress.reportable(wire::Probe::Ipc, since + HIDDEN_INTERVAL));
    assert!(progress.releasable(false));
    assert!(!progress.releasable(true));
    assert!(!progress.needs_status_notification(true, false));
    assert!(!progress.needs_status_notification(false, true));
    assert!(progress.needs_status_notification(true, true));
    progress.operator = Some("operator-self-report".into());
    assert!(!progress.releasable(true));
    progress.readiness_sent = Some("status-notified-once".into());
    assert!(!progress.needs_status_notification(true, true));
    assert!(progress.releasable(true));
    progress.released = Some("release".into());
    assert!(!progress.releasable(false));
    assert!(!progress.releasable(true));
}
use super::*;
fn model() -> (Lifecycle<NativeClock>, Owner, CloseTag) {
    let owner = fresh_owner();
    let tag = CloseTag {
        owner: owner.clone(),
        request: CloseRequestId::parse(&"b".repeat(32)).unwrap(),
        attempt: CleanupAttemptId::parse(&"c".repeat(32)).unwrap(),
        fence: FenceId::parse(&"d".repeat(32)).unwrap(),
        generation: Counter::ZERO,
    };
    let mut model = Lifecycle::new(
        NativeClock(Instant::now()),
        Platform::MacOs,
        owner.clone(),
        Counter::ZERO,
    );
    model.native_close(tag.clone()).unwrap();
    model.accept(&tag).unwrap();
    (model, owner, tag)
}
#[test]
fn each_gate_requires_its_exact_pending_boundary() {
    let (mut model, owner, tag) = model();
    let status = model.close_status(&owner, &tag.request).unwrap();
    assert!(held_barrier(
        GateKind::Frontend,
        &status,
        true,
        false,
        false
    ));
    assert!(!held_barrier(
        GateKind::Frontend,
        &status,
        false,
        false,
        false
    ));
    assert!(!held_barrier(
        GateKind::Frontend,
        &status,
        true,
        true,
        false
    ));
    assert!(!held_barrier(GateKind::Native, &status, true, false, false));
    model
        .complete(Completion::HostCleanup {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    let status = model.close_status(&owner, &tag.request).unwrap();
    assert!(held_barrier(GateKind::Native, &status, true, false, false));
    assert!(!held_barrier(
        GateKind::Frontend,
        &status,
        true,
        false,
        false
    ));
    assert!(!held_barrier(
        GateKind::Destroyed,
        &status,
        true,
        true,
        true
    ));
    model
        .complete(Completion::NativeDrain {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    model
        .complete(Completion::DestroyRequested {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    let status = model.close_status(&owner, &tag.request).unwrap();
    assert!(!status.destroyed);
    assert_eq!(model.owner(), Some(&owner));
    assert!(held_barrier(GateKind::Destroyed, &status, true, true, true));
    assert!(!held_barrier(
        GateKind::Destroyed,
        &status,
        true,
        true,
        false
    ));
    assert!(!held_barrier(
        GateKind::Destroyed,
        &status,
        true,
        false,
        true
    ));
    assert!(!held_barrier(
        GateKind::Destroyed,
        &status,
        false,
        true,
        true
    ));
}
#[test]
fn pending_and_failed_frontend_never_gain_native_drain_by_time() {
    for failed in [false, true] {
        let (mut model, owner, tag) = model();
        if failed {
            model
                .complete(Completion::HostCleanup {
                    tag: tag.clone(),
                    success: false,
                })
                .unwrap();
        }
        for _ in 0..10 {
            model.tick();
        }
        let status = model.close_status(&owner, &tag.request).unwrap();
        assert_eq!(status.drain, Barrier::NotRequested);
        assert_ne!(status.host, Barrier::Complete);
        assert!(!status.destroyed);
        assert_eq!(model.owner(), Some(&owner));
    }
}
