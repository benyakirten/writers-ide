use super::super::{CleanupAttemptId, FenceId, ServiceId};
use super::*;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Default)]
struct TestClock(Rc<Cell<u64>>);
impl Clock for TestClock {
    fn now_ms(&self) -> u64 {
        self.0.get()
    }
}
impl TestClock {
    fn set(&self, value: u64) {
        self.0.set(value);
    }
}

fn id(value: u64) -> String {
    format!("{value:032x}")
}
fn owner(value: u64) -> Owner {
    Owner {
        service: ServiceId::parse(&id(value)).unwrap(),
        document: DocumentId::parse(&id(value + 1)).unwrap(),
    }
}
fn tag(value: u64, owner: Owner, generation: Counter) -> CloseTag {
    CloseTag {
        owner,
        request: CloseRequestId::parse(&id(value)).unwrap(),
        attempt: CleanupAttemptId::parse(&id(value + 1)).unwrap(),
        fence: FenceId::parse(&id(value + 2)).unwrap(),
        generation,
    }
}
fn fixture(platform: Platform) -> (Lifecycle<TestClock>, TestClock, CloseTag) {
    let clock = TestClock::default();
    let owner = owner(1);
    let tag = tag(10, owner.clone(), Counter::ZERO);
    let model = Lifecycle::new(clock.clone(), platform, owner, Counter::ZERO);
    (model, clock, tag)
}
fn closing(model: &mut Lifecycle<TestClock>, tag: &CloseTag) {
    let effects = model.native_close(tag.clone()).unwrap();
    assert_eq!(effects.len(), 2);
    let effects = model.accept(tag).unwrap();
    assert!(effects.contains(&Effect::Hide { tag: tag.clone() }));
    assert!(effects.contains(&Effect::CleanupHost { tag: tag.clone() }));
    assert!(!model.starts_allowed());
}
fn host(model: &mut Lifecycle<TestClock>, tag: &CloseTag) -> Vec<Effect> {
    model
        .complete(Completion::HostCleanup {
            tag: tag.clone(),
            success: true,
        })
        .unwrap()
}
fn drain(model: &mut Lifecycle<TestClock>, tag: &CloseTag) -> Vec<Effect> {
    model
        .complete(Completion::NativeDrain {
            tag: tag.clone(),
            success: true,
        })
        .unwrap()
}
fn destroyed(model: &mut Lifecycle<TestClock>, tag: &CloseTag) -> Vec<Effect> {
    model
        .native_evidence(NativeEvidence::Destroyed {
            owner: tag.owner.clone(),
        })
        .unwrap()
}
fn cleanup(model: &mut Lifecycle<TestClock>, tag: &CloseTag) -> Vec<Effect> {
    host(model, tag);
    drain(model, tag);
    destroyed(model, tag)
}
fn replacement(model: &mut Lifecycle<TestClock>, tag: &CloseTag) -> ReplacementTag {
    closing(model, tag);
    model.native_reopen().unwrap();
    let effects = cleanup(model, tag);
    assert!(matches!(
        effects.as_slice(),
        [Effect::ReplacementReady { .. }]
    ));
    let effects = model.register_replacement(owner(100)).unwrap();
    let [Effect::CreateReplacement { tag }] = effects.as_slice() else {
        panic!("expected create")
    };
    tag.clone()
}
fn created(model: &mut Lifecycle<TestClock>, tag: &ReplacementTag) -> Vec<Effect> {
    model
        .complete(Completion::Created {
            tag: tag.clone(),
            result: CreationResult::Created,
        })
        .unwrap()
}
fn admitted(model: &mut Lifecycle<TestClock>, tag: &ReplacementTag) -> Vec<Effect> {
    model
        .complete(Completion::Admitted {
            tag: tag.clone(),
            success: true,
        })
        .unwrap()
}
fn warning(model: &mut Lifecycle<TestClock>, tag: &CloseTag, token: u64) -> ForceWarning {
    model.native_reopen().unwrap();
    let caller = DocumentId::parse(&id(200)).unwrap();
    model.register_status(caller.clone()).unwrap();
    model
        .prepare_force(&caller, tag, ForceToken::parse(&id(token)).unwrap())
        .unwrap()
}

#[test]
fn generation_and_fence_are_exact_and_cancel_requires_fresh_capture() {
    let (mut model, _, original) = fixture(Platform::MacOs);
    model.native_close(original.clone()).unwrap();
    assert!(!model.starts_allowed());
    let generation = Counter::new(1).unwrap();
    model.document_changed(&original.owner, generation).unwrap();
    assert_eq!(model.accept(&original), Err(ProtocolError::Stale));
    let current = CloseTag {
        generation,
        ..original
    };
    let mut wrong = current.clone();
    wrong.fence = FenceId::parse(&id(300)).unwrap();
    assert_eq!(model.accept(&wrong), Err(ProtocolError::Stale));
    let effects = model.cancel(&current).unwrap();
    assert!(effects.contains(&Effect::ReleaseDocumentFence {
        tag: current.clone()
    }));
    assert!(!model.starts_allowed());
    assert_eq!(model.accept(&current), Err(ProtocolError::Stale));
    model
        .complete(Completion::FreshCapture {
            tag: current.clone(),
            generation,
        })
        .unwrap();
    assert!(model.starts_allowed());
    let next = tag(40, current.owner.clone(), generation);
    model.native_close(next).unwrap();
    assert_eq!(model.cancel(&current), Err(ProtocolError::Stale));
}

#[test]
fn accepted_wins_cancel_lost_reply_query_and_time_never_unlock() {
    let (mut model, clock, tag) = fixture(Platform::MacOs);
    closing(&mut model, &tag);
    assert!(model.accept(&tag).unwrap().is_empty());
    assert!(model.native_close(tag.clone()).unwrap().is_empty());
    assert_eq!(model.cancel(&tag), Err(ProtocolError::Busy));
    clock.set(1_000_000);
    let effects = model.tick();
    assert_eq!(effects, vec![Effect::ShowStatus { tag: tag.clone() }]);
    let status = model.close_status(&tag.owner, &tag.request).unwrap();
    assert_eq!(status.outcome, CloseOutcome::Accepted);
    assert_eq!(status.accepted_generation, Some(tag.generation));
    assert_eq!(status.attempt, Some(tag.attempt.clone()));
    assert!(!model.starts_allowed());
    assert_eq!(status.host, Barrier::Pending);
    assert!(model.owner().is_some());
}

#[test]
fn cancelled_wins_late_accept_and_query_reports_terminal_cancellation() {
    let (mut model, _, tag) = fixture(Platform::MacOs);
    assert_eq!(
        model.close_status(&tag.owner, &tag.request),
        Err(ProtocolError::NotReserved)
    );
    model.native_close(tag.clone()).unwrap();
    model.cancel(&tag).unwrap();
    assert_eq!(model.accept(&tag), Err(ProtocolError::Stale));
    let status = model.close_status(&tag.owner, &tag.request).unwrap();
    assert_eq!(status.outcome, CloseOutcome::Cancelled);
    assert_eq!(status.attempt, None);
}

#[test]
fn five_second_clock_starts_at_acceptance_and_reopen_is_immediate() {
    let (mut model, clock, tag) = fixture(Platform::MacOs);
    model.native_close(tag.clone()).unwrap();
    clock.set(100_000);
    assert!(model.tick().is_empty());
    model.accept(&tag).unwrap();
    clock.set(104_999);
    assert!(model.tick().is_empty());
    clock.set(105_000);
    assert_eq!(model.tick(), vec![Effect::ShowStatus { tag: tag.clone() }]);
    assert!(model.tick().is_empty());
    let (mut model, _, tag) = fixture(Platform::MacOs);
    closing(&mut model, &tag);
    assert_eq!(
        model.native_reopen().unwrap(),
        vec![Effect::ShowStatus { tag }]
    );
    assert!(model.native_reopen().unwrap().is_empty());
}

#[test]
fn three_barriers_never_substitute_for_one_another() {
    let (mut model, _, tag) = fixture(Platform::MacOs);
    closing(&mut model, &tag);
    assert_eq!(
        model.complete(Completion::NativeDrain {
            tag: tag.clone(),
            success: true
        }),
        Err(ProtocolError::Stale)
    );
    assert_eq!(
        host(&mut model, &tag),
        vec![Effect::DrainNative { tag: tag.clone() }]
    );
    assert!(host(&mut model, &tag).is_empty());
    assert_eq!(model.phase(), Phase::Finalizing);
    assert_eq!(
        drain(&mut model, &tag),
        vec![Effect::Destroy { tag: tag.clone() }]
    );
    model
        .complete(Completion::DestroyRequested {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    assert!(model.owner().is_some());
    assert_eq!(
        model.register_replacement(owner(100)),
        Err(ProtocolError::Unavailable)
    );
    assert_eq!(destroyed(&mut model, &tag), vec![Effect::EnterIdle { tag }]);
    assert!(model.owner().is_none());
}

#[test]
fn unexpected_death_does_not_prove_cleanup_drain_or_rollback() {
    let (mut model, _, tag) = fixture(Platform::MacOs);
    closing(&mut model, &tag);
    assert_eq!(
        destroyed(&mut model, &tag),
        vec![Effect::ShowStatus { tag: tag.clone() }]
    );
    assert!(model.owner().is_some());
    let status = model.close_status(&tag.owner, &tag.request).unwrap();
    assert_eq!(status.host, Barrier::Pending);
    assert_eq!(status.drain, Barrier::NotRequested);
    assert!(status.destroyed);
    // Even if cleanup evidence later arrives, native drain remains independent.
    host(&mut model, &tag);
    assert!(model.owner().is_some());
    drain(&mut model, &tag);
    assert!(model.owner().is_none());
}

#[test]
fn cleanup_and_drain_failures_retain_ownership_without_duplicate_work() {
    for fail_host in [true, false] {
        let (mut model, clock, tag) = fixture(Platform::MacOs);
        closing(&mut model, &tag);
        let completion = if fail_host {
            Completion::HostCleanup {
                tag: tag.clone(),
                success: false,
            }
        } else {
            host(&mut model, &tag);
            Completion::NativeDrain {
                tag: tag.clone(),
                success: false,
            }
        };
        assert_eq!(
            model.complete(completion).unwrap(),
            vec![Effect::ShowStatus { tag: tag.clone() }]
        );
        assert_eq!(model.phase(), Phase::CleanupFailed);
        clock.set(u64::MAX);
        assert!(model.tick().is_empty());
        assert!(model.native_close(tag.clone()).unwrap().is_empty());
        assert!(model.owner().is_some());
        assert!(!model.starts_allowed());
        assert_eq!(
            model.register_replacement(owner(100)),
            Err(ProtocolError::Unavailable)
        );
    }
}

#[test]
fn hide_failure_is_visible_but_not_destruction_evidence() {
    let (mut model, _, tag) = fixture(Platform::MacOs);
    closing(&mut model, &tag);
    let effects = model
        .complete(Completion::Hidden {
            tag: tag.clone(),
            success: false,
        })
        .unwrap();
    assert_eq!(effects, vec![Effect::ShowStatus { tag: tag.clone() }]);
    assert!(model.owner().is_some());
    host(&mut model, &tag);
    drain(&mut model, &tag);
    assert!(model.owner().is_some());
}

#[test]
fn stale_completion_fields_and_foreign_native_evidence_are_rejected() {
    let (mut model, _, tag) = fixture(Platform::MacOs);
    closing(&mut model, &tag);
    let mut tags = Vec::new();
    let mut wrong = tag.clone();
    wrong.owner = owner(100);
    tags.push(wrong);
    let mut wrong = tag.clone();
    wrong.request = CloseRequestId::parse(&id(100)).unwrap();
    tags.push(wrong);
    let mut wrong = tag.clone();
    wrong.attempt = CleanupAttemptId::parse(&id(100)).unwrap();
    tags.push(wrong);
    let mut wrong = tag.clone();
    wrong.fence = FenceId::parse(&id(100)).unwrap();
    tags.push(wrong);
    let mut wrong = tag.clone();
    wrong.generation = Counter::new(1).unwrap();
    tags.push(wrong);
    for wrong in tags {
        assert_eq!(
            model.complete(Completion::HostCleanup {
                tag: wrong,
                success: true
            }),
            Err(ProtocolError::Stale)
        );
    }
    assert_eq!(
        model.native_evidence(NativeEvidence::Destroyed { owner: owner(100) }),
        Err(ProtocolError::Stale)
    );
    assert_eq!(
        model.close_status(&tag.owner, &tag.request).unwrap().host,
        Barrier::Pending
    );
}

#[test]
fn force_requires_accepted_close_actual_status_role_and_exact_live_warning() {
    let (mut model, clock, tag) = fixture(Platform::MacOs);
    model.native_close(tag.clone()).unwrap();
    model.native_reopen().unwrap();
    let caller = DocumentId::parse(&id(200)).unwrap();
    model.register_status(caller.clone()).unwrap();
    let token = ForceToken::parse(&id(201)).unwrap();
    assert_eq!(
        model.prepare_force(&caller, &tag, token.clone()),
        Err(ProtocolError::Stale)
    );
    model.accept(&tag).unwrap();
    assert_eq!(
        model.prepare_force(&tag.owner.document, &tag, token.clone()),
        Err(ProtocolError::Unavailable)
    );
    let first = model.prepare_force(&caller, &tag, token.clone()).unwrap();
    clock.set(FORCE_MS);
    assert_eq!(
        model.confirm_force(&caller, &first),
        Err(ProtocolError::Expired)
    );
    let second = model.prepare_force(&caller, &tag, token).unwrap();
    assert_ne!(first.version, second.version);
    assert_eq!(
        model.confirm_force(&caller, &first),
        Err(ProtocolError::Stale)
    );
    model.keep_waiting(&caller, &tag).unwrap();
    assert_eq!(
        model.confirm_force(&caller, &second),
        Err(ProtocolError::Stale)
    );
    let third = warning(&mut model, &tag, 202);
    let effects = model.confirm_force(&caller, &third).unwrap();
    let [Effect::Exit { permit }] = effects.as_slice() else {
        panic!("expected exit")
    };
    assert!(permit.unfinished_cleanup);
    assert!(model.owner().is_some());
    let status = model.close_status(&tag.owner, &tag.request).unwrap();
    assert_eq!(status.host, Barrier::Pending);
    assert!(status.unfinished_termination);
    assert!(model.consume_exit_permit(permit));
    assert!(!model.consume_exit_permit(permit));
}

#[test]
fn platform_idle_and_exit_are_explicit_and_one_shot() {
    for platform in [Platform::MacOs, Platform::Windows, Platform::Linux] {
        let (mut model, _, tag) = fixture(platform);
        closing(&mut model, &tag);
        let effects = cleanup(&mut model, &tag);
        if platform == Platform::MacOs {
            assert!(matches!(effects.as_slice(), [Effect::EnterIdle { .. }]));
            assert_eq!(model.phase(), Phase::Idle);
        } else {
            let [Effect::Exit { permit }] = effects.as_slice() else {
                panic!("expected exit")
            };
            assert!(!permit.unfinished_cleanup);
            assert!(model.consume_exit_permit(permit));
            assert!(!model.consume_exit_permit(permit));
        }
    }
}

#[test]
fn quit_upgrades_close_clears_reopen_and_exits_macos() {
    let (mut model, _, tag) = fixture(Platform::MacOs);
    closing(&mut model, &tag);
    model.native_reopen().unwrap();
    model.native_quit(None).unwrap();
    assert!(model.native_reopen().unwrap().is_empty());
    let status = model.close_status(&tag.owner, &tag.request).unwrap();
    assert!(status.quit);
    assert!(!status.reopen);
    assert!(matches!(
        cleanup(&mut model, &tag).as_slice(),
        [Effect::Exit { .. }]
    ));
    assert_eq!(
        model.register_replacement(owner(100)),
        Err(ProtocolError::Unavailable)
    );
}

#[test]
fn quit_after_release_before_create_rechecks_intent() {
    let (mut model, _, tag) = fixture(Platform::MacOs);
    closing(&mut model, &tag);
    model.native_reopen().unwrap();
    cleanup(&mut model, &tag);
    model.native_quit(None).unwrap();
    assert_eq!(
        model.register_replacement(owner(100)),
        Err(ProtocolError::Unavailable)
    );
}

#[test]
fn quit_during_create_never_admits_and_awaits_native_destruction() {
    let (mut model, _, tag) = fixture(Platform::MacOs);
    let replacement = replacement(&mut model, &tag);
    assert!(model.native_quit(None).unwrap().is_empty());
    assert_eq!(
        created(&mut model, &replacement),
        vec![Effect::DestroyReplacement {
            tag: replacement.clone()
        }]
    );
    assert!(!model.starts_allowed());
    model
        .complete(Completion::ReplacementDestroyRequested {
            tag: replacement.clone(),
            success: true,
        })
        .unwrap();
    assert!(model.replacement().is_some());
    let effects = model
        .native_evidence(NativeEvidence::Destroyed {
            owner: replacement.owner,
        })
        .unwrap();
    assert!(matches!(effects.as_slice(), [Effect::Exit { .. }]));
}

#[test]
fn quit_during_admission_never_shows_or_grants_starts() {
    let (mut model, _, tag) = fixture(Platform::MacOs);
    let replacement = replacement(&mut model, &tag);
    created(&mut model, &replacement);
    assert_eq!(
        model.native_quit(None).unwrap(),
        vec![Effect::DestroyReplacement {
            tag: replacement.clone()
        }]
    );
    assert_eq!(
        model.complete(Completion::Admitted {
            tag: replacement,
            success: true
        }),
        Err(ProtocolError::Stale)
    );
    assert!(!model.starts_allowed());
}

#[test]
fn quit_racing_show_gets_new_loss_decision_not_old_destruction() {
    let (mut model, _, old) = fixture(Platform::MacOs);
    let replacement = replacement(&mut model, &old);
    created(&mut model, &replacement);
    assert_eq!(
        admitted(&mut model, &replacement),
        vec![Effect::ShowReplacement {
            tag: replacement.clone()
        }]
    );
    assert!(model.native_quit(None).unwrap().is_empty());
    let effects = model
        .complete(Completion::Shown {
            tag: replacement.clone(),
            success: true,
        })
        .unwrap();
    assert!(matches!(
        effects.as_slice(),
        [Effect::RequestCloseForShownReplacement { .. }]
    ));
    assert!(!model.starts_allowed());
    let new = tag(400, replacement.owner.clone(), Counter::ZERO);
    model.native_quit(Some(new.clone())).unwrap();
    assert_eq!(model.accept(&old), Err(ProtocolError::Stale));
    assert_eq!(
        model.native_evidence(NativeEvidence::Destroyed { owner: old.owner }),
        Err(ProtocolError::Stale)
    );
    assert_eq!(model.owner(), Some(&replacement.owner));
    model
        .document_changed(&replacement.owner, Counter::new(1).unwrap())
        .unwrap();
    assert_eq!(model.accept(&new), Err(ProtocolError::Stale));
}

#[test]
fn partial_creation_retains_registration_and_never_retries_or_exits_gracefully() {
    let (mut model, clock, tag) = fixture(Platform::MacOs);
    let replacement = replacement(&mut model, &tag);
    let effects = model
        .complete(Completion::Created {
            tag: replacement.clone(),
            result: CreationResult::FailedOrUncertain,
        })
        .unwrap();
    assert!(effects.is_empty()); // Reopen already requested the independent status.
    assert_eq!(model.replacement().unwrap().1, ReplacementStage::Uncertain);
    assert_eq!(
        model.register_replacement(owner(300)),
        Err(ProtocolError::Unavailable)
    );
    assert!(model.native_quit(None).unwrap().is_empty());
    clock.set(u64::MAX);
    assert!(model.tick().is_empty());
    assert!(model.replacement().is_some());
    assert!(!model.starts_allowed());
}

#[test]
fn normal_replacement_has_fresh_owner_and_stale_completions_cannot_retire_it() {
    let (mut model, _, old) = fixture(Platform::MacOs);
    let replacement = replacement(&mut model, &old);
    created(&mut model, &replacement);
    admitted(&mut model, &replacement);
    assert!(!model.starts_allowed());
    model
        .complete(Completion::Shown {
            tag: replacement.clone(),
            success: true,
        })
        .unwrap();
    assert!(model.starts_allowed());
    assert_eq!(model.owner(), Some(&replacement.owner));
    assert_eq!(
        model.complete(Completion::HostCleanup {
            tag: old.clone(),
            success: true
        }),
        Err(ProtocolError::Stale)
    );
    assert_eq!(
        model.native_evidence(NativeEvidence::Destroyed { owner: old.owner }),
        Err(ProtocolError::Stale)
    );
    assert_eq!(
        model.complete(Completion::Shown {
            tag: replacement,
            success: true
        }),
        Err(ProtocolError::Stale)
    );
}

#[test]
fn invalidation_and_document_uncertainty_cannot_be_cleared_by_cancel_or_fresh_capture() {
    for document_uncertain in [false, true] {
        let (mut model, _, tag) = fixture(Platform::MacOs);
        model.native_close(tag.clone()).unwrap();
        let evidence = if document_uncertain {
            NativeEvidence::DocumentUncertain {
                owner: tag.owner.clone(),
                generation: Counter::ZERO,
            }
        } else {
            NativeEvidence::RegistryInvalidated {
                owner: tag.owner.clone(),
                generation: Counter::ZERO,
            }
        };
        let effects = model.native_evidence(evidence).unwrap();
        assert!(effects.contains(&Effect::SuspendStarts {
            owner: tag.owner.clone(),
            generation: Counter::ZERO
        }));
        let effects = model.cancel(&tag).unwrap();
        assert!(!effects.contains(&Effect::ReleaseDocumentFence { tag: tag.clone() }));
        assert_eq!(
            model.complete(Completion::FreshCapture {
                tag,
                generation: Counter::ZERO
            }),
            Err(ProtocolError::Stale)
        );
        assert!(!model.starts_allowed());
    }
}

#[test]
fn unexpected_death_of_shown_replacement_cannot_reuse_old_cleanup_evidence() {
    let (mut model, _, old) = fixture(Platform::MacOs);
    let replacement = replacement(&mut model, &old);
    created(&mut model, &replacement);
    admitted(&mut model, &replacement);
    model
        .complete(Completion::Shown {
            tag: replacement.clone(),
            success: true,
        })
        .unwrap();
    let effects = model
        .native_evidence(NativeEvidence::Destroyed {
            owner: replacement.owner.clone(),
        })
        .unwrap();
    assert!(matches!(
        effects.as_slice(),
        [Effect::ShowUnavailable { .. }]
    ));
    assert_eq!(model.owner(), Some(&replacement.owner));
    assert!(!model.starts_allowed());
    let new = tag(400, replacement.owner, Counter::ZERO);
    model.native_close(new.clone()).unwrap();
    assert_eq!(model.accept(&new), Err(ProtocolError::Unavailable));
}

#[test]
fn partial_creation_can_only_force_with_a_new_live_warning_and_retains_uncertainty() {
    let (mut model, _, tag) = fixture(Platform::MacOs);
    let replacement = replacement(&mut model, &tag);
    model
        .complete(Completion::Created {
            tag: replacement.clone(),
            result: CreationResult::FailedOrUncertain,
        })
        .unwrap();
    let warning = warning(&mut model, &tag, 250);
    let effects = model
        .confirm_force(&warning.status_document, &warning)
        .unwrap();
    assert!(matches!(
        effects.as_slice(),
        [Effect::Exit {
            permit: ExitPermit {
                unfinished_cleanup: true,
                ..
            }
        }]
    ));
    assert_eq!(model.replacement().unwrap().1, ReplacementStage::Uncertain);
}

#[test]
fn uncertain_show_never_uses_old_acceptance_to_destroy_new_writing() {
    let (mut model, _, tag) = fixture(Platform::MacOs);
    let replacement = replacement(&mut model, &tag);
    created(&mut model, &replacement);
    admitted(&mut model, &replacement);
    model
        .complete(Completion::Shown {
            tag: replacement.clone(),
            success: false,
        })
        .unwrap();
    assert_eq!(model.replacement().unwrap().1, ReplacementStage::Uncertain);
    assert!(model.native_quit(None).unwrap().is_empty());
    assert!(!model.starts_allowed());
    let caller = DocumentId::parse(&id(200)).unwrap();
    model.register_status(caller.clone()).unwrap();
    assert_eq!(
        model.prepare_force(&caller, &tag, ForceToken::parse(&id(250)).unwrap()),
        Err(ProtocolError::Unavailable)
    );
}

#[test]
fn replacement_completions_require_owner_predecessor_attempt_and_generation() {
    let (mut model, _, tag) = fixture(Platform::MacOs);
    let replacement = replacement(&mut model, &tag);
    let mut wrong = replacement.clone();
    wrong.generation = Counter::new(1).unwrap();
    assert_eq!(
        model.complete(Completion::Created {
            tag: wrong,
            result: CreationResult::Created
        }),
        Err(ProtocolError::Stale)
    );
    let mut wrong = replacement.clone();
    wrong.predecessor.attempt = CleanupAttemptId::parse(&id(500)).unwrap();
    assert_eq!(
        model.complete(Completion::Created {
            tag: wrong,
            result: CreationResult::Created
        }),
        Err(ProtocolError::Stale)
    );
    let mut wrong = replacement.clone();
    wrong.owner = owner(500);
    assert_eq!(
        model.complete(Completion::Created {
            tag: wrong,
            result: CreationResult::Created
        }),
        Err(ProtocolError::Stale)
    );
    assert_eq!(
        model.complete(Completion::Admitted {
            tag: replacement.clone(),
            success: true
        }),
        Err(ProtocolError::Stale)
    );
    assert_eq!(
        created(&mut model, &replacement),
        vec![Effect::AdmitReplacement { tag: replacement }]
    );
}

#[test]
fn idle_reopen_reserves_once_and_rejects_old_native_labels() {
    let (mut model, _, tag) = fixture(Platform::MacOs);
    closing(&mut model, &tag);
    cleanup(&mut model, &tag);
    let effects = model.native_reopen().unwrap();
    assert!(effects
        .iter()
        .any(|effect| matches!(effect, Effect::ReplacementReady { .. })));
    assert!(model.native_reopen().unwrap().is_empty());
    assert_eq!(
        model.register_replacement(tag.owner.clone()),
        Err(ProtocolError::Stale)
    );
    model.register_replacement(owner(100)).unwrap();
    assert_eq!(
        model.native_evidence(NativeEvidence::Destroyed { owner: tag.owner }),
        Err(ProtocolError::Stale)
    );
}

#[test]
fn force_cancellation_and_status_read_are_bound_to_actual_status_registration() {
    let (mut model, _, tag) = fixture(Platform::MacOs);
    closing(&mut model, &tag);
    let warning = warning(&mut model, &tag, 250);
    assert_eq!(
        model.shutdown_status(&tag.owner.document),
        Err(ProtocolError::Unavailable)
    );
    let status = model.shutdown_status(&warning.status_document).unwrap();
    assert_eq!(status.outcome, CloseOutcome::Accepted);
    model.cancel_force(&warning.status_document, &tag).unwrap();
    assert_eq!(
        model.confirm_force(&warning.status_document, &warning),
        Err(ProtocolError::Stale)
    );
}

#[test]
fn replacement_invalidation_prevents_late_admission_and_show() {
    for showing in [false, true] {
        let (mut model, _, tag) = fixture(Platform::MacOs);
        let replacement = replacement(&mut model, &tag);
        created(&mut model, &replacement);
        if showing {
            admitted(&mut model, &replacement);
        }
        let wrong = NativeEvidence::RegistryInvalidated {
            owner: replacement.owner.clone(),
            generation: Counter::new(1).unwrap(),
        };
        assert_eq!(model.native_evidence(wrong), Err(ProtocolError::Stale));
        let evidence = NativeEvidence::RegistryInvalidated {
            owner: replacement.owner.clone(),
            generation: replacement.generation,
        };
        let effects = model.native_evidence(evidence).unwrap();
        assert!(matches!(
            effects.first(),
            Some(Effect::SuspendStarts { .. })
        ));
        let late = if showing {
            Completion::Shown {
                tag: replacement.clone(),
                success: true,
            }
        } else {
            Completion::Admitted {
                tag: replacement.clone(),
                success: true,
            }
        };
        assert_eq!(model.complete(late), Err(ProtocolError::Stale));
        assert_eq!(model.replacement().unwrap().1, ReplacementStage::Uncertain);
        assert!(!model.starts_allowed());
    }
}

#[test]
fn counter_exhaustion_does_not_block_cleanup_or_exit() {
    let (mut model, _, mut tag) = fixture(Platform::Windows);
    let maximum = Counter::new(i64::MAX as u64).unwrap();
    model.document_changed(&tag.owner, maximum).unwrap();
    tag.generation = maximum;
    closing(&mut model, &tag);
    assert!(matches!(
        cleanup(&mut model, &tag).as_slice(),
        [Effect::Exit { .. }]
    ));
}
