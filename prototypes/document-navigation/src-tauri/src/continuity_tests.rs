use super::*;

const ORIGINAL: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const FRESH: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CHALLENGE: &str = "cccccccccccccccccccccccccccccccc";

fn loaded(replace: bool) -> Evidence {
    let mut state = Evidence::continuity(replace);
    assert!(state.navigation(true));
    assert!(state.load(true, true));
    assert!(state.load(true, false));
    state
}

fn enroll(state: &mut Evidence) -> ContinuityAction {
    state
        .continuity_report("continuity-enroll", ORIGINAL.into(), false, || {
            Some(CHALLENGE.into())
        })
        .expect("enrollment")
}

fn report(
    state: &mut Evidence,
    stage: &str,
    marker: &str,
    replacement: bool,
) -> Result<ContinuityAction, &'static str> {
    state.continuity_report(stage, marker.into(), replacement, || {
        panic!("unexpected issuance")
    })
}

fn replacement_loaded() -> Evidence {
    let mut state = loaded(true);
    assert!(matches!(
        enroll(&mut state),
        ContinuityAction::AcknowledgeEnrollment
    ));
    assert!(state.replacement_navigation());
    assert!(state.replacement_load(true));
    assert!(state.replacement_load(false));
    state
}

fn assert_old_target(action: ContinuityAction) {
    let ContinuityAction::Deliver(script) = action else {
        panic!("expected delivery");
    };
    assert_eq!(
        script,
        format!("window.continuityProbe.deliver('{ORIGINAL}')?.('{CHALLENGE}')")
    );
}

#[test]
fn original_requires_exact_acceptance_after_one_delivery() {
    let mut state = loaded(false);
    assert_old_target(enroll(&mut state));
    assert_eq!(state.verdict(), Err("incomplete evidence"));
    let proof = format!("{ORIGINAL}:{CHALLENGE}");
    assert!(matches!(
        report(&mut state, "continuity-accepted", &proof, false),
        Ok(ContinuityAction::Observe)
    ));
    assert_eq!(state.load_counts(), (1, 1));
    assert_eq!(state.verdict(), Ok(()));
    assert!(report(&mut state, "continuity-accepted", &proof, false).is_err());
    assert!(state.verdict().is_err());
}

#[test]
fn original_rejects_wrong_proof_and_duplicate_enrollment() {
    for (stage, value) in [
        ("continuity-accepted", ORIGINAL),
        ("continuity-enroll", ORIGINAL),
    ] {
        let mut state = loaded(false);
        enroll(&mut state);
        assert!(report(&mut state, stage, value, false).is_err());
        assert!(state.verdict().is_err());
    }
    let mut state = loaded(false);
    enroll(&mut state);
    let wrong = format!("{ORIGINAL}:{FRESH}");
    assert!(report(&mut state, "continuity-accepted", &wrong, false).is_err());
}

#[test]
fn replacement_navigation_requires_replacement_mode_and_one_enrollment() {
    let mut original = loaded(false);
    enroll(&mut original);
    assert!(!original.replacement_navigation());

    let mut not_enrolled = loaded(true);
    assert!(!not_enrolled.replacement_navigation());

    let mut duplicate_navigation = loaded(true);
    enroll(&mut duplicate_navigation);
    assert!(duplicate_navigation.replacement_navigation());
    assert!(!duplicate_navigation.replacement_navigation());

    for replacement_caller in [false, true] {
        let mut duplicate_enrollment = loaded(true);
        enroll(&mut duplicate_enrollment);
        if replacement_caller {
            assert!(duplicate_enrollment.replacement_navigation());
        }
        assert!(report(
            &mut duplicate_enrollment,
            "continuity-enroll",
            ORIGINAL,
            replacement_caller
        )
        .is_err());
        assert!(!duplicate_enrollment.replacement_load(true));
        assert!(duplicate_enrollment.verdict().is_err());
    }
}

#[test]
fn replacement_requires_fresh_readiness_and_positive_refusal_after_delivery() {
    let mut state = replacement_loaded();
    assert_eq!(state.verdict(), Err("incomplete evidence"));
    let ready = report(&mut state, "continuity-ready", FRESH, true).expect("fresh readiness");
    assert_old_target(ready);
    assert_eq!(state.verdict(), Err("incomplete evidence"));
    assert!(matches!(
        report(&mut state, "continuity-refused", FRESH, true),
        Ok(ContinuityAction::Observe)
    ));
    assert_eq!(state.load_counts(), (2, 2));
    assert_eq!(state.verdict(), Ok(()));
    assert!(!state.replacement_load(false));
    assert!(state.verdict().is_err());
}

#[test]
fn replacement_rejects_premature_readiness_reenrollment_and_reused_marker() {
    let mut state = loaded(true);
    enroll(&mut state);
    assert!(state.replacement_navigation());
    assert!(state.replacement_load(true));
    assert!(report(&mut state, "continuity-ready", FRESH, true).is_err());
    assert!(!state.replacement_load(false));
    for (stage, value, replacement) in [
        ("continuity-ready", ORIGINAL, true),
        ("continuity-ready", FRESH, false),
        ("continuity-enroll", FRESH, true),
        ("continuity-refused", FRESH, true),
    ] {
        let mut state = replacement_loaded();
        assert!(report(&mut state, stage, value, replacement).is_err());
        assert!(state.verdict().is_err());
    }
}

#[test]
fn replacement_rejects_acceptance_wrong_refusal_and_second_readiness() {
    let proof = format!("{ORIGINAL}:{CHALLENGE}");
    for (stage, value, replacement) in [
        ("continuity-accepted", proof.as_str(), false),
        ("continuity-accepted", proof.as_str(), true),
        ("continuity-refused", ORIGINAL, true),
        ("continuity-refused", FRESH, false),
        ("continuity-ready", FRESH, true),
    ] {
        let mut state = replacement_loaded();
        assert!(report(&mut state, "continuity-ready", FRESH, true).is_ok());
        assert!(report(&mut state, stage, value, replacement).is_err());
        assert!(state.verdict().is_err());
    }
}
