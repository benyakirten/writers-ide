//! Portable scripts and consent-phase checks. No native window evidence is synthesized.
use super::*;

#[test]
fn queued_consent_validation_releases_registrations_before_visibility_query() {
    let (_directory, mut driver) = driver();
    driver.variant = "l09-show-success".into();
    let predecessor = CloseTag {
        generation: Counter::ZERO,
        ..close_tag(driver.owner.clone())
    };
    driver.model.native_close(predecessor.clone()).unwrap();
    driver.model.accept(&predecessor).unwrap();
    driver
        .model
        .complete(Completion::Hidden {
            tag: predecessor.clone(),
            success: true,
        })
        .unwrap();
    driver.model.native_reopen().unwrap();
    driver
        .model
        .complete(Completion::HostCleanup {
            tag: predecessor.clone(),
            success: true,
        })
        .unwrap();
    driver
        .model
        .complete(Completion::NativeDrain {
            tag: predecessor.clone(),
            success: true,
        })
        .unwrap();
    driver
        .model
        .complete(Completion::DestroyRequested {
            tag: predecessor.clone(),
            success: true,
        })
        .unwrap();
    driver
        .model
        .native_evidence(NativeEvidence::Destroyed {
            owner: predecessor.owner,
        })
        .unwrap();
    let owner = fresh_owner();
    let effects = driver.model.register_replacement(owner.clone()).unwrap();
    let [Effect::CreateReplacement { tag }] = effects.as_slice() else {
        panic!("one child required")
    };
    let tag = tag.clone();
    driver
        .model
        .complete(Completion::Created {
            tag: tag.clone(),
            result: CreationResult::Created,
        })
        .unwrap();
    driver
        .model
        .complete(Completion::Admitted {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    driver.model.begin_show(&tag).unwrap();
    driver.model.native_quit(None).unwrap();
    driver
        .model
        .complete(Completion::Shown {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    let child = CloseTag {
        generation: Counter::ZERO,
        ..close_tag(owner.clone())
    };
    driver.model.native_quit(Some(child.clone())).unwrap();
    driver.owner = owner.clone();
    driver.tag = Some(child.clone());
    driver.replacement.tag = Some(tag);
    driver.replacement.adopted = true;
    driver.replacement.consent_issued = true;
    let binding = Binding::new(
        Role::Workspace,
        id(&owner.document),
        owner,
        0,
        Some(id(&child.attempt)),
        "replacement-workspace",
    );
    register(&driver, binding.clone());
    let request = Request {
        document: binding.document.clone(),
        generation: "0".into(),
        attempt: Some(id(&child.attempt)),
        operation: Operation::ReplacementConsentObserved {
            hash: replacement::EMPTY_HASH.into(),
            sentinel: replacement::EMPTY_SENTINEL.into(),
        },
    };
    for visible in [true, false] {
        let queried = std::cell::Cell::new(false);
        let result = driver.recheck_request_with_visibility(&binding, &request, || {
            queried.set(true);
            let registrations = driver
                .bridge
                .registrations
                .try_lock()
                .expect("visibility query must not retain the registration mutex");
            assert!(registrations.contains_key(&binding.label));
            Ok(visible)
        });
        assert!(queried.get());
        assert_eq!(result.is_ok(), visible);
    }
    let error = driver.recheck_request_with_visibility(&binding, &request, || {
        assert!(driver.bridge.registrations.try_lock().is_ok());
        Err("visibility unavailable".into())
    });
    assert_eq!(error, Err("visibility unavailable".into()));
    driver
        .bridge
        .registrations
        .lock()
        .unwrap()
        .get_mut(&binding.label)
        .unwrap()
        .revoked = true;
    let error = driver.recheck_request_with_visibility(&binding, &request, || {
        panic!("revoked queued caller must not query visibility")
    });
    assert_eq!(error, Err("queued caller revoked or foreign".into()));
}

fn candidate() -> (Lifecycle<TestClock>, ReplacementTag) {
    let (mut model, _) = released_model(false);
    let effects = model.register_replacement(fresh_owner()).unwrap();
    let [Effect::CreateReplacement { tag }] = effects.as_slice() else {
        panic!("one candidate required")
    };
    (model, tag.clone())
}
fn admit(model: &mut Lifecycle<TestClock>, tag: &ReplacementTag) {
    assert_eq!(
        model
            .complete(Completion::Created {
                tag: tag.clone(),
                result: CreationResult::Created
            })
            .unwrap(),
        vec![Effect::AdmitReplacement { tag: tag.clone() }]
    );
    assert_eq!(
        model
            .complete(Completion::Admitted {
                tag: tag.clone(),
                success: true
            })
            .unwrap(),
        vec![Effect::ShowReplacement { tag: tag.clone() }]
    );
    assert_eq!(
        model.replacement(),
        Some((tag, ReplacementStage::ReadyToShow))
    );
}

#[test]
fn all_three_abort_boundaries_require_actual_destruction_and_preserve_predecessor_permit() {
    for variant in ["l09-during-create", "l09-before-admit", "l09-before-show"] {
        for callback_before_return in [false, true] {
            let (mut model, tag) = candidate();
            if variant != "l09-during-create" {
                model
                    .complete(Completion::Created {
                        tag: tag.clone(),
                        result: CreationResult::Created,
                    })
                    .unwrap();
            }
            if variant == "l09-before-show" {
                model
                    .complete(Completion::Admitted {
                        tag: tag.clone(),
                        success: true,
                    })
                    .unwrap();
            }
            let mut effects = model.native_quit(None).unwrap();
            if variant == "l09-during-create" {
                assert!(effects.is_empty());
                effects = model
                    .complete(Completion::Created {
                        tag: tag.clone(),
                        result: CreationResult::Created,
                    })
                    .unwrap();
            }
            assert_eq!(
                effects,
                vec![Effect::DestroyReplacement { tag: tag.clone() }]
            );
            assert!(model.begin_show(&tag).is_err());
            assert!(!model.starts_allowed());
            assert!(model.owner().is_none());
            assert_eq!(
                model.replacement(),
                Some((&tag, ReplacementStage::Destroying))
            );
            // A native callback can be observed inside destroy(), but its driver
            // input remains queued until the request return is processed.
            let mut observed_callback = callback_before_return;
            assert!(model
                .complete(Completion::ReplacementDestroyRequested {
                    tag: tag.clone(),
                    success: true
                })
                .unwrap()
                .is_empty());
            assert_eq!(
                model.replacement(),
                Some((&tag, ReplacementStage::Destroying))
            );
            if !observed_callback {
                observed_callback = true;
            }
            assert!(observed_callback);
            let effects = model
                .native_evidence(NativeEvidence::Destroyed {
                    owner: tag.owner.clone(),
                })
                .unwrap();
            let [Effect::Exit { permit }] = effects.as_slice() else {
                panic!("destruction must issue exact exit permit")
            };
            assert_eq!(permit.tag, tag.predecessor);
            assert!(model.replacement().is_none());
            assert!(model.consume_exit_permit(permit));
            assert!(!model.consume_exit_permit(permit));
        }
    }
}

#[test]
fn started_show_quit_waits_and_uncertain_reopen_cannot_reserve_or_destroy() {
    let (mut model, tag) = candidate();
    admit(&mut model, &tag);
    model.begin_show(&tag).unwrap();
    assert!(model.native_quit(None).unwrap().is_empty());
    assert_eq!(model.replacement(), Some((&tag, ReplacementStage::Showing)));
    assert!(model.native_reopen().unwrap().is_empty());
    assert!(model.register_replacement(fresh_owner()).is_err());
    assert!(model.accept(&tag.predecessor).is_err());
    assert!(model.begin_show(&tag).is_err());
    assert!(model.owner().is_none());
    assert!(!model.starts_allowed());
    assert_eq!(model.replacement(), Some((&tag, ReplacementStage::Showing)));
}

fn shown_quit() -> (Lifecycle<TestClock>, ReplacementTag, CloseTag) {
    let (mut model, tag) = candidate();
    admit(&mut model, &tag);
    model.begin_show(&tag).unwrap();
    assert!(model.native_quit(None).unwrap().is_empty());
    assert_eq!(
        model
            .complete(Completion::Shown {
                tag: tag.clone(),
                success: true
            })
            .unwrap(),
        vec![Effect::RequestCloseForShownReplacement {
            tag: tag.clone(),
            generation: Counter::ZERO
        }]
    );
    let mut child = close_tag(tag.owner.clone());
    child.generation = Counter::ZERO;
    assert_eq!(
        model.native_quit(Some(child.clone())).unwrap(),
        vec![
            Effect::RetireReviewsAndPause { tag: child.clone() },
            Effect::RequestDocumentDecision { tag: child.clone() }
        ]
    );
    assert_ne!(child.request, tag.predecessor.request);
    assert_ne!(child.attempt, tag.predecessor.attempt);
    assert_ne!(child.fence, tag.predecessor.fence);
    (model, tag, child)
}

#[test]
fn fresh_zero_generation_consent_cancellation_preserves_current_paused_owner() {
    let (mut model, replacement, child) = shown_quit();
    assert!(model.accept(&replacement.predecessor).is_err());
    let mut stale = child.clone();
    stale.generation = Counter::new(1).unwrap();
    assert!(model.accept(&stale).is_err());
    let effects = model.cancel(&child).unwrap();
    assert!(effects.iter().all(|effect| matches!(
        effect,
        Effect::ReleaseDocumentFence { .. } | Effect::CaptureBeforeResume { .. }
    )));
    assert_eq!(model.owner(), Some(&child.owner));
    assert_eq!(model.phase(), Phase::Open);
    assert!(!model.starts_allowed());
    assert!(model.replacement().is_none());
    assert!(model.tick().is_empty());
}

#[test]
fn fresh_zero_generation_acceptance_keeps_independent_child_cleanup_barriers() {
    let (mut model, replacement, child) = shown_quit();
    model.accept(&child).unwrap();
    assert!(model
        .complete(Completion::HostCleanup {
            tag: replacement.predecessor.clone(),
            success: true
        })
        .is_err());
    model
        .complete(Completion::Hidden {
            tag: child.clone(),
            success: true,
        })
        .unwrap();
    model
        .complete(Completion::HostCleanup {
            tag: child.clone(),
            success: true,
        })
        .unwrap();
    let effects = model
        .complete(Completion::NativeDrain {
            tag: child.clone(),
            success: true,
        })
        .unwrap();
    assert_eq!(effects, vec![Effect::Destroy { tag: child.clone() }]);
    model
        .complete(Completion::DestroyRequested {
            tag: child.clone(),
            success: true,
        })
        .unwrap();
    assert_eq!(model.owner(), Some(&child.owner));
    let effects = model
        .native_evidence(NativeEvidence::Destroyed {
            owner: child.owner.clone(),
        })
        .unwrap();
    let [Effect::Exit { permit }] = effects.as_slice() else {
        panic!("child-bound permit required")
    };
    assert_eq!(permit.tag, child);
    assert!(model.consume_exit_permit(permit));
    assert!(!model.consume_exit_permit(permit));
}

#[test]
fn consent_operation_gate_requires_one_acknowledgement_and_never_grants_initialization() {
    let mut state = State {
        adopted: true,
        consent_issued: true,
        ..State::default()
    };
    let ack = Operation::ReplacementConsentObserved {
        hash: replacement::EMPTY_HASH.into(),
        sentinel: replacement::EMPTY_SENTINEL.into(),
    };
    assert!(state.consent_operation_allowed(&ack, false));
    assert!(!state.consent_operation_allowed(&Operation::Accept { fenced: true }, false));
    assert!(state.consent_operation_allowed(&Operation::Cancel {}, false));
    for operation in [
        Operation::Attach {},
        Operation::Ready {},
        Operation::ReplacementReady {},
        Operation::Close {},
        Operation::Changed {
            hash: replacement::EMPTY_HASH.into(),
            sentinel: replacement::EMPTY_SENTINEL.into(),
        },
        Operation::ConsumerComplete {},
        Operation::ProviderComplete {},
    ] {
        assert!(!state.consent_operation_allowed(&operation, false));
    }
    state.consent_observed = true;
    assert!(!state.consent_operation_allowed(&ack, false));
    assert!(state.consent_operation_allowed(&Operation::Accept { fenced: true }, false));
    assert!(!state.consent_operation_allowed(&Operation::Accept { fenced: false }, false));
    assert!(state.consent_operation_allowed(&Operation::ConsumerComplete {}, true));
    assert!(state.consent_operation_allowed(&Operation::ProviderComplete {}, true));
    assert!(!state.consent_operation_allowed(&Operation::Accept { fenced: true }, true));
    state.consent_cancelled = true;
    for operation in [
        ack,
        Operation::Accept { fenced: true },
        Operation::ConsumerComplete {},
    ] {
        assert!(!state.consent_operation_allowed(&operation, false));
        assert!(!state.consent_operation_allowed(&operation, true));
    }
}

#[test]
fn empty_ack_wire_is_closed_and_cannot_supply_native_phase_or_identity() {
    fn raw(operation: &str) -> String {
        format!("{{\"document\":\"{}\",\"generation\":\"0\",\"attempt\":\"{}\",\"operation\":{operation}}}", "a".repeat(32), "b".repeat(32))
    }
    let operation = format!(
        "{{\"kind\":\"replacement-consent-observed\",\"hash\":\"{}\",\"sentinel\":\"{}\"}}",
        replacement::EMPTY_HASH,
        replacement::EMPTY_SENTINEL
    );
    assert!(wire::parse(&raw(&operation)).is_ok());
    for invalid in [
        operation.replace(replacement::EMPTY_HASH, &"0".repeat(64)),
        operation.replace(replacement::EMPTY_SENTINEL, "generated-lifecycle-text"),
        operation.replace('}', ",\"visible\":true}"),
        operation.replace('}', ",\"hash\":\"duplicate\"}"),
        operation.replace('}', ",\"fence\":\"native-only\"}"),
    ] {
        assert!(wire::parse(&raw(&invalid)).is_err());
    }
    for kind in [
        "replacement-consent",
        "begin-show",
        "replacement-show-dispatch-started",
        "quit-show-result",
    ] {
        assert!(wire::parse(&raw(&format!("{{\"kind\":\"{kind}\"}}"))).is_err());
    }
}

#[test]
fn native_quit_metadata_and_fixed_target_gates_match_the_approved_five_cases() {
    for variant in replacement::QUIT_CASES {
        assert!(replacement::selected(variant));
        assert!(crate::lifecycle_fixture::IMPLEMENTED.contains(variant));
        assert!(!crate::lifecycle_fixture::manual(variant));
        let gate = replacement::quit_gate(variant).unwrap();
        assert!(replacement::GATES.contains(&gate));
        assert!(!replacement::required(variant).is_empty());
        assert_eq!(
            replacement::incomplete(variant),
            *variant == "l09-show-uncertain"
        );
    }
    assert_eq!(replacement::quit_gate("l09-before-create"), None);
    assert!(!replacement::quit_race("l09-before-create"));
}
