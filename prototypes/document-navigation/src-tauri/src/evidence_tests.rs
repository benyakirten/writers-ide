use super::{Event, Evidence};

const ORIGINAL: &str = "0123456789abcdef0123456789abcdef";
const REPLACEMENT: &str = "fedcba9876543210fedcba9876543210";

fn popup_armed() -> Evidence {
    let mut state = load_initial(Evidence::popup_denial());
    assert!(state.arm(ORIGINAL.into()));
    state
}

#[test]
fn popup_requires_native_denial_then_original_marker() {
    let mut state = popup_armed();
    state.popup_requested(true);
    assert_eq!(state.verdict(), Err("incomplete evidence"));
    assert!(state.survive(ORIGINAL));
    assert_eq!(state.verdict(), Ok(()));
    assert_eq!(state.load_counts(), (1, 1));
    assert_eq!(&state.trace()[4..], &[Event::PopupDenied, Event::Survived]);

    let mut replacement = popup_armed();
    replacement.popup_requested(true);
    assert!(!replacement.survive(REPLACEMENT));
    assert!(replacement.verdict().is_err());
}

#[test]
fn blocked_popup_without_callback_fails_even_if_original_survives() {
    let mut state = popup_armed();
    assert_eq!(state.verdict(), Err("incomplete evidence"));
    assert!(!state.survive(ORIGINAL));
    assert_eq!(
        state.verdict(),
        Err("survival report without exactly one preceding native popup denial")
    );
    state.popup_requested(true);
    assert!(!state.trace().contains(&Event::PopupDenied));
}

#[test]
fn popup_callback_rejects_other_cases_wrong_urls_early_and_duplicate_requests() {
    for (mut state, exact) in [
        (armed(), true),
        (popup_armed(), false),
        (load_initial(Evidence::popup_denial()), true),
    ] {
        state.popup_requested(exact);
        assert!(!state.trace().contains(&Event::PopupDenied));
        assert!(!state.survive(ORIGINAL));
    }
    for survived in [false, true] {
        let mut state = popup_armed();
        state.popup_requested(true);
        if survived {
            assert!(state.survive(ORIGINAL));
        }
        state.popup_requested(true);
        assert_eq!(
            state.verdict(),
            Err("unexpected popup order or duplicate popup")
        );
    }
}

#[test]
fn popup_pass_candidate_is_invalidated_by_destination_activity_or_source_loss() {
    let invalidations: [fn(&mut Evidence) -> bool; 6] = [
        |state: &mut Evidence| state.load(false, true),
        |state: &mut Evidence| state.load(false, false),
        |state: &mut Evidence| state.load(true, false),
        |state: &mut Evidence| state.fail("unexpected popup destination asset response"),
        |state: &mut Evidence| state.fail("unexpected destination readiness report"),
        |state: &mut Evidence| state.fail("original document reported pagehide"),
    ];
    for invalidate in invalidations {
        let mut state = popup_armed();
        state.popup_requested(true);
        assert!(state.survive(ORIGINAL));
        assert!(!invalidate(&mut state));
        assert!(state.verdict().is_err());
    }
}

fn popup_click_armed() -> Evidence {
    let mut state = load_initial(Evidence::popup_denial_click());
    assert!(state.arm(ORIGINAL.into()));
    state
}

fn popup_click_ready() -> Evidence {
    let mut state = popup_click_armed();
    assert!(state.click_ready(ORIGINAL));
    state
}

#[test]
fn popup_click_requires_readiness_and_both_observations_before_survival() {
    for click_first in [true, false] {
        let mut state = popup_click_ready();
        let (first, second) = if click_first {
            assert!(state.trusted_click(ORIGINAL));
            state.popup_requested(true);
            (Event::TrustedClickReported, Event::PopupDenied)
        } else {
            state.popup_requested(true);
            assert!(state.trusted_click(ORIGINAL));
            (Event::PopupDenied, Event::TrustedClickReported)
        };
        assert_eq!(state.verdict(), Err("incomplete evidence"));
        assert!(state.survive(ORIGINAL));
        assert_eq!(state.verdict(), Ok(()));
        assert_eq!(state.load_counts(), (1, 1));
        assert_eq!(
            &state.trace()[4..],
            &[Event::ClickReady, first, second, Event::Survived]
        );
    }
}

#[test]
fn popup_click_rejects_missing_wrong_early_or_duplicate_evidence() {
    let mut early = popup_click_armed();
    early.popup_requested(true);
    assert!(early.verdict().is_err());
    assert!(!early.click_ready(ORIGINAL));
    assert!(!popup_click_armed().trusted_click(ORIGINAL));
    assert!(!popup_click_armed().click_ready(REPLACEMENT));
    assert!(!popup_armed().click_ready(ORIGINAL));
    assert!(!popup_click_ready().click_ready(ORIGINAL));
    assert!(!popup_click_ready().trusted_click(REPLACEMENT));

    let mut missing_denial = popup_click_ready();
    assert!(missing_denial.trusted_click(ORIGINAL));
    assert!(!missing_denial.survive(ORIGINAL));
    let mut missing_click = popup_click_ready();
    missing_click.popup_requested(true);
    assert!(!missing_click.survive(ORIGINAL));

    let mut wrong_url = popup_click_ready();
    wrong_url.popup_requested(false);
    assert!(!wrong_url.trusted_click(ORIGINAL));

    let mut duplicate_click = popup_click_ready();
    assert!(duplicate_click.trusted_click(ORIGINAL));
    duplicate_click.popup_requested(true);
    assert!(!duplicate_click.trusted_click(ORIGINAL));
    assert!(!duplicate_click.survive(ORIGINAL));

    let mut duplicate_denial = popup_click_ready();
    duplicate_denial.popup_requested(true);
    assert!(duplicate_denial.trusted_click(ORIGINAL));
    duplicate_denial.popup_requested(true);
    assert!(!duplicate_denial.survive(ORIGINAL));
}

#[test]
fn popup_click_rejects_replacement_and_late_destination_activity() {
    let mut candidate = popup_click_ready();
    candidate.popup_requested(true);
    assert!(candidate.trusted_click(ORIGINAL));
    assert!(!candidate.survive(REPLACEMENT));

    let mut candidate = popup_click_ready();
    candidate.popup_requested(true);
    assert!(candidate.trusted_click(ORIGINAL));
    assert!(candidate.survive(ORIGINAL));
    assert!(!candidate.fail("unexpected popup destination asset response"));
    assert!(candidate.verdict().is_err());
}

fn loaded() -> Evidence {
    load_initial(Evidence::new(false))
}

fn load_initial(mut state: Evidence) -> Evidence {
    assert!(state.navigation(true));
    assert!(state.load(true, true));
    assert!(state.load(true, false));
    state
}

fn armed() -> Evidence {
    let mut state = loaded();
    assert!(state.arm(ORIGINAL.into()));
    state
}

fn vetoed() -> Evidence {
    let mut state = armed();
    assert!(!state.navigation(true));
    state
}

fn windows_armed() -> Evidence {
    let mut state = load_initial(Evidence::new(true));
    assert!(state.arm(ORIGINAL.into()));
    state
}

fn windows_vetoed() -> Evidence {
    let mut state = windows_armed();
    assert!(!state.navigation(true));
    state
}

#[test]
fn windows_accepts_original_trace_or_one_finish_on_either_side_of_survival() {
    for extra_before_survival in [None, Some(true), Some(false)] {
        let mut state = windows_vetoed();
        if extra_before_survival == Some(true) {
            assert!(state.load(true, false));
        }
        assert_eq!(state.verdict(), Err("incomplete evidence"));
        assert!(state.survive(ORIGINAL));
        if extra_before_survival == Some(false) {
            assert!(state.load(true, false));
        }
        let (finishes, tail): (_, &[Event]) = match extra_before_survival {
            None => (1, &[Event::Survived]),
            Some(true) => (2, &[Event::PostVetoLoadFinished, Event::Survived]),
            Some(false) => (2, &[Event::Survived, Event::PostVetoLoadFinished]),
        };
        assert_eq!(state.verdict(), Ok(()));
        assert_eq!(state.load_counts(), (1, finishes));
        assert_eq!(&state.trace()[5..], tail);
    }
}

#[test]
fn rejects_extra_finish_before_veto_or_off_windows() {
    for mut state in [load_initial(Evidence::new(true)), windows_armed(), vetoed()] {
        assert!(!state.load(true, false));
        assert!(!state.survive(ORIGINAL));
        assert_eq!(state.verdict(), Err("unexpected load finish"));
    }
    let mut state = windows_armed();
    assert!(!state.navigation(false));
    assert!(!state.load(true, false));
    assert!(!state.trace().contains(&Event::PostVetoLoadFinished));
    assert_eq!(state.verdict(), Err("unexpected navigation URL"));
}

#[test]
fn windows_rejects_wrong_url_or_second_start_before_or_after_survival() {
    for survived in [false, true] {
        for (exact_url, started, reason) in [
            (false, false, "unexpected load URL"),
            (true, true, "unexpected load start"),
        ] {
            let mut state = windows_vetoed();
            if survived {
                assert!(state.survive(ORIGINAL));
            }
            assert!(!state.load(exact_url, started));
            assert!(!state.load(true, false));
            assert_eq!(state.verdict(), Err(reason));
        }
    }
}

#[test]
fn windows_rejects_additional_finishes_and_reports() {
    let mut state = windows_vetoed();
    assert!(state.load(true, false));
    assert!(!state.load(true, false));
    assert_eq!(state.verdict(), Err("unexpected load finish"));

    for extra_before_survival in [true, false] {
        let mut state = windows_vetoed();
        if extra_before_survival {
            assert!(state.load(true, false));
        }
        assert!(state.survive(ORIGINAL));
        if !extra_before_survival {
            assert!(state.load(true, false));
        }
        assert!(!state.load(true, false));
        assert_eq!(state.verdict(), Err("unexpected load finish"));
    }

    let mut state = windows_vetoed();
    assert!(state.survive(ORIGINAL));
    assert!(state.load(true, false));
    assert!(!state.survive(ORIGINAL));
    assert!(state.verdict().is_err());
}

#[test]
fn windows_finish_cannot_rescue_a_wrong_marker_or_pagehide() {
    let mut state = windows_vetoed();
    assert!(state.load(true, false));
    assert!(!state.survive(REPLACEMENT));
    assert!(!state.survive(ORIGINAL));
    assert_eq!(
        state.verdict(),
        Err("survival marker did not match original")
    );

    for survived in [false, true] {
        let mut state = windows_vetoed();
        if survived {
            assert!(state.survive(ORIGINAL));
        }
        assert!(state.load(true, false));
        state.fail("original document reported pagehide");
        assert!(!state.survive(ORIGINAL));
        assert_eq!(state.verdict(), Err("original document reported pagehide"));
    }
}

#[test]
fn accepts_exact_order_with_veto_and_original_marker() {
    let mut state = vetoed();
    assert!(state.survive(ORIGINAL));
    assert_eq!(state.verdict(), Ok(()));
    assert_eq!(state.load_counts(), (1, 1));
    assert_eq!(
        state.trace(),
        [
            Event::Navigation,
            Event::LoadStarted,
            Event::LoadFinished,
            Event::Armed,
            Event::SameUrlVeto,
            Event::Survived
        ]
    );
}

#[test]
fn requires_veto_before_survival_and_does_not_recover_from_bad_order() {
    let mut state = armed();
    assert!(!state.survive(ORIGINAL));
    assert!(!state.navigation(true));
    assert!(!state.survive(ORIGINAL));
    assert!(!state.trace().contains(&Event::SameUrlVeto));
    assert!(state.verdict().is_err());
}

#[test]
fn veto_without_positive_survival_is_incomplete() {
    assert_eq!(vetoed().verdict(), Err("incomplete evidence"));
}

#[test]
fn rejects_wrong_marker_even_if_original_report_arrives_later() {
    let mut state = vetoed();
    assert!(!state.survive(REPLACEMENT));
    assert!(!state.survive(ORIGINAL));
    assert!(state.verdict().is_err());
}

#[test]
fn rejects_replacement_arm_even_with_a_recovered_original_marker() {
    let mut state = vetoed();
    assert!(!state.arm(ORIGINAL.into()));
    assert!(!state.survive(ORIGINAL));
    assert!(state.verdict().is_err());
}

#[test]
fn rejects_duplicate_navigation_or_survival_report() {
    let mut duplicate_veto = vetoed();
    assert!(!duplicate_veto.navigation(true));
    assert!(!duplicate_veto.survive(ORIGINAL));
    assert!(duplicate_veto.verdict().is_err());

    let mut duplicate_survival = vetoed();
    assert!(duplicate_survival.survive(ORIGINAL));
    assert!(!duplicate_survival.survive(ORIGINAL));
    assert!(duplicate_survival.verdict().is_err());
}

#[test]
fn rejects_second_load_even_after_survival() {
    for started in [true, false] {
        let mut state = vetoed();
        assert!(state.survive(ORIGINAL));
        assert!(!state.load(true, started));
        let expected_counts = if started { (2, 1) } else { (1, 2) };
        assert_eq!(state.load_counts(), expected_counts);
        assert!(state.verdict().is_err());
    }
}

#[test]
fn rejects_missing_or_out_of_order_initial_callbacks() {
    let mut missing_navigation = Evidence::default();
    assert!(!missing_navigation.load(true, true));
    assert!(!missing_navigation.navigation(true));
    assert!(missing_navigation.verdict().is_err());

    let mut early_finish = Evidence::default();
    assert!(early_finish.navigation(true));
    assert!(!early_finish.load(true, false));
    assert!(early_finish.verdict().is_err());

    let mut early_arm = Evidence::default();
    assert!(early_arm.navigation(true));
    assert!(early_arm.load(true, true));
    assert!(!early_arm.arm(ORIGINAL.into()));
    assert!(early_arm.verdict().is_err());
}

#[test]
fn alternate_url_does_not_count_as_reload_veto() {
    let mut state = armed();
    assert!(!state.navigation(false));
    assert!(!state.trace().contains(&Event::SameUrlVeto));
    assert!(state.verdict().is_err());
}

#[test]
fn invalidation_after_survival_overrides_the_candidate_pass() {
    let mut state = vetoed();
    assert!(state.survive(ORIGINAL));
    state.fail("original document reported pagehide");
    assert_eq!(state.verdict(), Err("original document reported pagehide"));
}

fn child_armed() -> Evidence {
    let mut state = load_initial(Evidence::child_frame());
    assert!(state.arm(ORIGINAL.into()));
    state
}

fn child_vetoed() -> Evidence {
    let mut state = child_armed();
    assert!(!state.child_destination());
    state
}

#[test]
fn child_navigation_requires_exact_veto_and_original_marker() {
    let mut state = child_vetoed();
    assert_eq!(state.verdict(), Err("incomplete evidence"));
    assert!(state.survive(ORIGINAL));
    assert_eq!(state.verdict(), Ok(()));
    assert_eq!(state.load_counts(), (1, 1));
    assert_eq!(
        state.trace(),
        [
            Event::Navigation,
            Event::LoadStarted,
            Event::LoadFinished,
            Event::Armed,
            Event::ChildFrameVeto,
            Event::Survived
        ]
    );

    let mut no_veto = child_armed();
    assert!(!no_veto.survive(ORIGINAL));
    assert!(!no_veto.child_destination());
    assert!(!no_veto.survive(ORIGINAL));
    assert!(no_veto.verdict().is_err());

    let mut wrong_marker = child_vetoed();
    assert!(!wrong_marker.survive(REPLACEMENT));
    assert!(!wrong_marker.survive(ORIGINAL));
}

#[test]
fn child_rejects_early_veto_and_wrong_navigation() {
    let mut early = load_initial(Evidence::child_frame());
    assert!(!early.child_destination());
    assert!(!early.arm(ORIGINAL.into()));
    for exact_source in [false, true] {
        let mut state = child_armed();
        assert!(!state.navigation(exact_source));
        assert!(!state.child_destination());
        assert!(!state.survive(ORIGINAL));
        assert!(!state.trace().contains(&Event::ChildFrameVeto));
    }
}

#[test]
fn child_rejects_any_extra_load_including_windows_style_finish() {
    for survived in [false, true] {
        for exact_source in [false, true] {
            for started in [false, true] {
                let mut state = child_vetoed();
                if survived {
                    assert!(state.survive(ORIGINAL));
                }
                assert!(!state.load(exact_source, started));
                assert!(state.verdict().is_err());
            }
        }
    }
}

#[test]
fn child_late_negative_evidence_overrides_candidate_pass() {
    let mut duplicate = child_vetoed();
    assert!(duplicate.survive(ORIGINAL));
    assert!(!duplicate.child_destination());
    assert!(duplicate.verdict().is_err());

    for reason in [
        "unexpected destination readiness report",
        "unexpected child destination load report",
        "unexpected child destination asset response",
        "original document reported pagehide",
    ] {
        let mut state = child_vetoed();
        assert!(state.survive(ORIGINAL));
        assert!(!state.fail(reason));
        assert_eq!(state.verdict(), Err(reason));
    }
}

fn redirect_vetoed() -> Evidence {
    redirect_vetoed_with_allowance(false)
}

fn redirect_vetoed_with_allowance(allow: bool) -> Evidence {
    let mut state = load_initial(Evidence::initial_redirect(allow));
    assert!(!state.redirect_destination());
    assert_eq!(state.trace().last(), Some(&Event::RedirectVeto));
    state
}

#[test]
fn redirect_requires_exact_veto_before_arm_and_positive_survival() {
    let mut state = redirect_vetoed();
    assert!(state.arm(ORIGINAL.into()));
    assert_eq!(state.verdict(), Err("incomplete evidence"));
    assert!(state.survive(ORIGINAL));
    assert_eq!(state.verdict(), Ok(()));
    assert_eq!(state.load_counts(), (1, 1));
}

#[test]
fn redirect_rejects_early_or_missing_veto_and_unexpected_navigation() {
    let mut early = Evidence::initial_redirect(false);
    assert!(!early.redirect_destination());
    assert!(!early.navigation(true));

    let mut unfinished = Evidence::initial_redirect(false);
    assert!(unfinished.navigation(true));
    assert!(unfinished.load(true, true));
    assert!(!unfinished.redirect_destination());
    assert!(!unfinished.load(true, false));
    assert!(unfinished.verdict().is_err());

    let mut missing = load_initial(Evidence::initial_redirect(false));
    assert!(!missing.arm(ORIGINAL.into()));
    assert!(!missing.redirect_destination());
    assert!(!missing.survive(ORIGINAL));

    for exact_source in [false, true] {
        let mut state = load_initial(Evidence::initial_redirect(false));
        assert!(!state.navigation(exact_source));
        assert!(!state.redirect_destination());
        assert!(!state.arm(ORIGINAL.into()));
        assert!(state.verdict().is_err());
    }
}

#[test]
fn redirect_rejects_every_extra_load_after_arm_even_with_windows_allowance() {
    for survived in [false, true] {
        for exact_source in [false, true] {
            for started in [false, true] {
                let mut state = redirect_vetoed_with_allowance(true);
                assert!(state.arm(ORIGINAL.into()));
                if survived {
                    assert!(state.survive(ORIGINAL));
                }
                assert!(!state.load(exact_source, started));
                assert!(state.verdict().is_err());
            }
        }
    }
}

#[test]
fn windows_redirect_accepts_one_source_finish_before_arm_but_still_requires_survival() {
    let mut state = redirect_vetoed_with_allowance(true);
    assert!(state.load(true, false));
    assert_eq!(state.trace().last(), Some(&Event::PostVetoLoadFinished));
    assert_eq!(state.load_counts(), (1, 2));
    assert_eq!(state.verdict(), Err("incomplete evidence"));
    assert!(state.arm(ORIGINAL.into()));
    assert_eq!(state.verdict(), Err("incomplete evidence"));
    assert!(state.survive(ORIGINAL));
    assert_eq!(state.verdict(), Ok(()));
    assert!(!state.fail("original document reported pagehide"));
    assert!(state.verdict().is_err());
}

#[test]
fn redirect_rejects_disallowed_loads_before_arm() {
    for (allow, exact_source, started) in [
        (false, true, false),
        (true, false, false),
        (true, true, true),
    ] {
        let mut state = redirect_vetoed_with_allowance(allow);
        assert!(!state.load(exact_source, started));
        assert!(!state.arm(ORIGINAL.into()));
        assert!(state.verdict().is_err());
    }

    let mut duplicate = redirect_vetoed_with_allowance(true);
    assert!(duplicate.load(true, false));
    assert!(!duplicate.load(true, false));
    assert!(duplicate.verdict().is_err());
}

#[test]
fn redirect_rejects_wrong_marker_and_invalidates_candidate_pass_on_late_evidence() {
    let mut wrong_marker = redirect_vetoed_with_allowance(true);
    assert!(wrong_marker.load(true, false));
    assert!(wrong_marker.arm(ORIGINAL.into()));
    assert!(!wrong_marker.survive(REPLACEMENT));
    assert!(wrong_marker.verdict().is_err());

    let mut duplicate = redirect_vetoed();
    assert!(duplicate.arm(ORIGINAL.into()));
    assert!(duplicate.survive(ORIGINAL));
    let mut ready = redirect_vetoed();
    assert!(ready.arm(ORIGINAL.into()));
    assert!(ready.survive(ORIGINAL));
    assert!(!duplicate.redirect_destination());
    assert!(!ready.fail("unexpected destination readiness report"));
    assert!(duplicate.verdict().is_err());
    assert!(ready.verdict().is_err());
}

fn csp_armed() -> Evidence {
    let mut state = load_initial(Evidence::child_frame_csp());
    assert!(state.arm(ORIGINAL.into()));
    state
}

#[test]
fn csp_requires_exact_enforcement_then_the_original_marker() {
    let mut state = csp_armed();
    assert_eq!(state.verdict(), Err("incomplete evidence"));
    assert!(state.frame_src_enforced(true));
    assert_eq!(state.verdict(), Err("incomplete evidence"));
    assert!(state.survive(ORIGINAL));
    assert_eq!(state.verdict(), Ok(()));
    assert_eq!(state.load_counts(), (1, 1));
    assert_eq!(
        state.trace(),
        [
            Event::Navigation,
            Event::LoadStarted,
            Event::LoadFinished,
            Event::Armed,
            Event::FrameSrcEnforced,
            Event::Survived,
        ]
    );
}

#[test]
fn csp_rejects_wrong_missing_duplicate_or_out_of_order_evidence() {
    let mut early = load_initial(Evidence::child_frame_csp());
    assert!(!early.frame_src_enforced(true));
    assert!(!early.arm(ORIGINAL.into()));
    let mut wrong_url = csp_armed();
    assert!(!wrong_url.frame_src_enforced(false));
    assert!(!wrong_url.frame_src_enforced(true));
    let mut missing = csp_armed();
    assert!(!missing.survive(ORIGINAL));
    let mut duplicate = csp_armed();
    assert!(duplicate.frame_src_enforced(true));
    assert!(!duplicate.frame_src_enforced(true));
    let mut replacement = csp_armed();
    assert!(replacement.frame_src_enforced(true));
    assert!(!replacement.survive(REPLACEMENT));
    for mut state in [early, wrong_url, missing, duplicate, replacement] {
        assert!(!state.survive(ORIGINAL));
        assert!(state.verdict().is_err());
    }
    for mut state in [armed(), child_armed()] {
        assert!(!state.frame_src_enforced(true));
        assert!(state.verdict().is_err());
    }
}

#[test]
fn csp_rejects_destination_activity_and_extra_callbacks_through_observation() {
    let invalidations: [fn(&mut Evidence) -> bool; 10] = [
        Evidence::child_destination,
        |state| state.load(false, true),
        |state| state.load(false, false),
        |state| state.load(true, true),
        |state| state.load(true, false),
        |state| state.fail("unexpected child destination asset response"),
        |state| state.fail("unexpected child destination load report"),
        |state| state.fail("unexpected destination readiness report"),
        |state| state.fail("original document reported pagehide"),
        |state| state.frame_src_enforced(true),
    ];
    for invalidate in invalidations {
        for survived in [false, true] {
            let mut state = csp_armed();
            assert!(state.frame_src_enforced(true));
            if survived {
                assert!(state.survive(ORIGINAL));
                assert_eq!(state.verdict(), Ok(()));
            }
            assert!(!invalidate(&mut state));
            assert!(state.verdict().is_err());
            assert!(!state.trace().contains(&Event::ChildFrameVeto));
        }
    }
}
