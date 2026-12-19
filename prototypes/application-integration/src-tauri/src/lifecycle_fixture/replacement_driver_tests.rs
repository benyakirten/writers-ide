//! Portable model/adapter regressions with injected clocks; no app or native event loop.
#[path = "quit_race_tests.rs"]
mod quit_races;
use super::*;
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
};

#[derive(Clone)]
struct TestClock(Arc<AtomicU64>);
impl Clock for TestClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}
fn close_tag(owner: Owner) -> CloseTag {
    CloseTag {
        owner,
        request: CloseRequestId::parse(&crate::owned::random_marker()).unwrap(),
        attempt: CleanupAttemptId::parse(&crate::owned::random_marker()).unwrap(),
        fence: FenceId::parse(&crate::owned::random_marker()).unwrap(),
        generation: Counter::new(1).unwrap(),
    }
}
fn held_model(native: bool) -> (Lifecycle<TestClock>, CloseTag, TestClock) {
    let owner = fresh_owner();
    let clock = TestClock(Arc::new(AtomicU64::new(0)));
    let mut model = Lifecycle::new(clock.clone(), Platform::Linux, owner.clone(), Counter::ZERO);
    model
        .document_changed(&owner, Counter::new(1).unwrap())
        .unwrap();
    let tag = close_tag(owner);
    model.native_close(tag.clone()).unwrap();
    model.accept(&tag).unwrap();
    model
        .complete(Completion::Hidden {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    if native {
        model
            .complete(Completion::HostCleanup {
                tag: tag.clone(),
                success: true,
            })
            .unwrap();
    }
    (model, tag, clock)
}
fn released_model(native: bool) -> (Lifecycle<TestClock>, CloseTag) {
    let (mut model, tag, _) = held_model(native);
    for index in 0..3 {
        let effects = model.native_reopen().unwrap();
        assert_eq!(
            effects
                .iter()
                .filter(|effect| matches!(effect, Effect::ShowStatus { .. }))
                .count(),
            usize::from(index == 0)
        );
    }
    if !native {
        model
            .complete(Completion::HostCleanup {
                tag: tag.clone(),
                success: true,
            })
            .unwrap();
    }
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
    let effects = model
        .native_evidence(NativeEvidence::Destroyed {
            owner: tag.owner.clone(),
        })
        .unwrap();
    assert_eq!(
        effects,
        vec![Effect::ReplacementReady {
            predecessor: tag.clone()
        }]
    );
    (model, tag)
}
#[test]
fn three_reopens_retain_one_intent_and_one_status_behind_either_exact_barrier() {
    for native in [false, true] {
        let (mut model, tag, clock) = held_model(native);
        for index in 0..3 {
            let effects = model.native_reopen().unwrap();
            assert_eq!(
                effects,
                if index == 0 {
                    vec![Effect::ShowStatus { tag: tag.clone() }]
                } else {
                    Vec::new()
                }
            );
            let status = model.close_status(&tag.owner, &tag.request).unwrap();
            assert!(status.reopen);
            assert!(held_barrier(
                if native {
                    GateKind::Native
                } else {
                    GateKind::Frontend
                },
                &status,
                model.owner() == Some(&tag.owner),
                false,
                false
            ));
            assert!(model.register_replacement(fresh_owner()).is_err());
        }
        clock.0.store(5001, Ordering::SeqCst);
        assert!(model.tick().is_empty());
    }
}
#[test]
fn pre_registration_quit_issues_exact_one_shot_permit_without_candidate() {
    let (mut model, predecessor) = released_model(false);
    let effects = model.native_quit(None).unwrap();
    let [Effect::Exit { permit }] = effects.as_slice() else {
        panic!("exact exit permit required")
    };
    assert_eq!(permit.tag, predecessor);
    assert!(!permit.unfinished_cleanup);
    assert!(model.replacement().is_none());
    assert!(model.register_replacement(fresh_owner()).is_err());
    assert!(model.consume_exit_permit(permit));
    assert!(!model.consume_exit_permit(permit));
}
#[test]
fn withholding_created_cannot_admit_show_or_replace_and_actual_destruction_is_uncertain() {
    for destroyed in [false, true] {
        let (mut model, _) = released_model(false);
        let owner = fresh_owner();
        let effects = model.register_replacement(owner.clone()).unwrap();
        let [Effect::CreateReplacement { tag }] = effects.as_slice() else {
            panic!("hidden creation required")
        };
        let tag = tag.clone();
        assert_eq!(
            model.replacement(),
            Some((&tag, ReplacementStage::Creating))
        );
        assert!(model
            .complete(Completion::Admitted {
                tag: tag.clone(),
                success: true
            })
            .is_err());
        assert!(model
            .complete(Completion::Shown {
                tag: tag.clone(),
                success: true
            })
            .is_err());
        assert!(model.native_reopen().unwrap().is_empty());
        assert!(model.register_replacement(fresh_owner()).is_err());
        if destroyed {
            assert!(model
                .native_evidence(NativeEvidence::Destroyed { owner })
                .unwrap()
                .is_empty());
            assert_eq!(
                model.replacement(),
                Some((&tag, ReplacementStage::Uncertain))
            );
            assert!(model
                .complete(Completion::Created {
                    tag,
                    result: CreationResult::Created
                })
                .is_err());
        } else {
            assert_eq!(
                model.replacement(),
                Some((&tag, ReplacementStage::Creating))
            );
        }
        assert!(model.owner().is_none());
        assert!(!model.starts_allowed());
    }
}
#[test]
fn predecessor_replay_is_stale_and_cannot_finish_fresh_child_cleanup() {
    let (mut model, predecessor) = released_model(false);
    let owner = fresh_owner();
    let effects = model.register_replacement(owner.clone()).unwrap();
    let [Effect::CreateReplacement { tag }] = effects.as_slice() else {
        panic!("creation required")
    };
    let tag = tag.clone();
    model
        .complete(Completion::Created {
            tag: tag.clone(),
            result: CreationResult::Created,
        })
        .unwrap();
    model
        .complete(Completion::Admitted {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    model.begin_show(&tag).unwrap();
    model
        .complete(Completion::Shown { tag, success: true })
        .unwrap();
    assert_eq!(
        model.native_evidence(NativeEvidence::Destroyed {
            owner: predecessor.owner.clone()
        }),
        Err(crate::plugin_management::ProtocolError::Stale)
    );
    assert_eq!(model.owner(), Some(&owner));
    assert_eq!(model.phase(), Phase::Open);
    assert!(model.starts_allowed());
    assert!(model.replacement().is_none());
    assert!(model.accept(&predecessor).is_err());
    model
        .document_changed(&owner, Counter::new(1).unwrap())
        .unwrap();
    let child = close_tag(owner.clone());
    model.native_close(child.clone()).unwrap();
    model.accept(&child).unwrap();
    assert_eq!(
        model.native_evidence(NativeEvidence::Destroyed {
            owner: predecessor.owner
        }),
        Err(crate::plugin_management::ProtocolError::Stale)
    );
    assert_eq!(model.owner(), Some(&owner));
    assert!(
        !model
            .close_status(&owner, &child.request)
            .unwrap()
            .destroyed
    );
}
fn driver() -> (tempfile::TempDir, Driver) {
    let directory = tempfile::tempdir().unwrap();
    let parent = std::fs::canonicalize(directory.path()).unwrap();
    let run_id = "a".repeat(32);
    std::fs::write(
        parent.join(crate::owned::MARKER),
        format!("{{\"schema\":1,\"runId\":\"{run_id}\"}}"),
    )
    .unwrap();
    let owned = crate::owned::OwnedParent::validate(parent, run_id, false).unwrap();
    let recorder = super::super::super::report::Recorder::new(&owned, "l08-reopen-frontend");
    let (sender, _receiver) = std::sync::mpsc::sync_channel(128);
    let bridge = Arc::new(Bridge {
        sender,
        evidence: Arc::new(Mutex::new(recorder)),
        owned,
        registrations: Mutex::new(BTreeMap::new()),
        exit: Mutex::new(None),
        deadline: Mutex::new(Instant::now() + Duration::from_secs(30)),
        stopped: AtomicBool::new(false),
    });
    (directory, Driver::new(bridge, "l08-reopen-frontend".into()))
}
fn register(driver: &Driver, binding: Binding) {
    driver.bridge.registrations.lock().unwrap().insert(
        binding.label.clone(),
        native::Registration {
            document: binding.document.clone(),
            role: binding.role,
            binding,
            navigated: true,
            attached: true,
            revoked: false,
            destroyed: false,
        },
    );
}
fn request(binding: &Binding, operation: Operation) -> Request {
    Request {
        document: binding.document.clone(),
        attempt: None,
        generation: "0".into(),
        operation,
    }
}
#[test]
fn queued_requests_recheck_revocation_and_reserved_phase_not_only_ipc_admission() {
    let (_directory, mut driver) = driver();
    let owner = fresh_owner();
    let binding = Binding::new(
        Role::Workspace,
        id(&owner.document),
        owner.clone(),
        0,
        None,
        "replacement-workspace",
    );
    let tag = ReplacementTag {
        predecessor: close_tag(driver.owner.clone()),
        owner,
        generation: Counter::ZERO,
    };
    driver.replacement.tag = Some(tag);
    register(&driver, binding.clone());
    assert!(driver
        .recheck_request(&binding, &request(&binding, Operation::ReplacementReady {}))
        .is_ok());
    for operation in [
        Operation::Ready {},
        Operation::Close {},
        Operation::Accept { fenced: true },
        Operation::ConsumerComplete {},
    ] {
        assert!(driver
            .recheck_request(&binding, &request(&binding, operation))
            .is_err());
    }
    driver
        .bridge
        .registrations
        .lock()
        .unwrap()
        .get_mut(&binding.label)
        .unwrap()
        .destroyed = true;
    assert!(driver
        .recheck_request(&binding, &request(&binding, Operation::ReplacementReady {}))
        .is_err());
}
#[test]
fn callback_snapshot_keeps_registered_label_tuple_after_current_owner_changes() {
    let (_directory, mut driver) = driver();
    let old = Binding::new(
        Role::Status,
        crate::owned::random_marker(),
        driver.owner.clone(),
        7,
        Some(crate::owned::random_marker()),
        "status",
    );
    register(&driver, old.clone());
    driver.owner = fresh_owner();
    driver.generation = 99;
    driver
        .bridge
        .note_binding(
            &old,
            "native-hook",
            "destroyed",
            "exact pre-registered native label",
        )
        .unwrap();
    let recorder = driver.bridge.evidence.lock().unwrap();
    let entry = &recorder.report.trace[0];
    assert_eq!(entry.document, old.document);
    assert_eq!(entry.attempt, old.attempt);
    assert_eq!(entry.generation, "7");
}

#[test]
fn completed_child_cleanup_waits_for_late_status_ready_without_duplicate_destruction() {
    let mut state = State::default();
    // Workspace cleanup and actual workspace destruction have completed, but the
    // separately created status page has not sent Ready yet.
    assert_eq!(
        state.status_finalization(true, false, false),
        StatusFinalization::WaitForReady
    );
    assert!(state.graceful_pending);
    assert_eq!(
        state.status_finalization(true, false, false),
        StatusFinalization::WaitForReady
    );
    assert!(state.graceful_pending);
    // The late Ready input resumes the same finalization, not the predecessor's.
    assert_eq!(
        state.status_finalization(true, true, false),
        StatusFinalization::RequestDestruction
    );
    assert!(!state.graceful_pending);
    assert_eq!(
        state.status_finalization(true, true, true),
        StatusFinalization::AwaitDestroyed
    );
    assert_eq!(
        state.status_finalization(false, true, true),
        StatusFinalization::Complete
    );
}
