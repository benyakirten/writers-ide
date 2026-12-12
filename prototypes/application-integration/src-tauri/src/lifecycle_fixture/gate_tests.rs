//! Model-only gate checks. No native traces or desktop claims are produced.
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
