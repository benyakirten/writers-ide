//! Codec mutation inputs only. These records are never emitted as native
//! observations or successful desktop reports.
use super::*;

mod quit_validators {
    use crate::lifecycle_fixture::{
        replacement::{self, CloseBinding, RegistrationDetail},
        replacement_assertions,
        report::Trace,
    };

    fn binding(base: u32, generation: &str) -> CloseBinding {
        CloseBinding {
            service: format!("{base:032x}"),
            document: format!("{:032x}", base + 1),
            request: format!("{:032x}", base + 2),
            attempt: format!("{:032x}", base + 3),
            fence: format!("{:032x}", base + 4),
            generation: generation.into(),
        }
    }
    struct Input {
        trace: Vec<Trace>,
    }
    impl Input {
        fn push(
            &mut self,
            binding: &CloseBinding,
            bootstrap: bool,
            kind: &str,
            origin: &'static str,
            detail: &str,
        ) {
            let sequence = (self.trace.len() + 1).to_string();
            self.trace.push(Trace {
                sequence: sequence.clone(),
                elapsed_ms: sequence,
                origin,
                kind: kind.into(),
                document: binding.document.clone(),
                attempt: if bootstrap {
                    None
                } else {
                    Some(binding.attempt.clone())
                },
                generation: if bootstrap {
                    "0".into()
                } else {
                    binding.generation.clone()
                },
                detail: detail.into(),
            });
        }
        fn fixed(&mut self, binding: &CloseBinding, bootstrap: bool, kind: &str) {
            if let Some((_, origin, detail)) = replacement::RECORDS
                .iter()
                .find(|(name, _, _)| *name == kind)
            {
                self.push(binding, bootstrap, kind, origin, detail);
                return;
            }
            let (origin, detail) = match kind {
                "creation-reserved" | "creation-returned" | "visible" => ("native-observation", "workspace"),
                "generated-text-hash" => ("application-report", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
                "workspace-ready" => ("application-report", "generated textarea ready; case armed"),
                "close-veto" => ("native-hook", "prevent_close called synchronously"),
                "visible-decision" => ("native-observation", "same registered workspace visible; no cleanup or destruction requested"),
                "accepted-fenced-generation" => ("application-report", "application reports closed textarea mutation gate; exact tuple accepted by shared model"),
                "hidden" => ("native-observation", "native is_visible false after hide"),
                "consumer-complete" => ("application-report", "awaited synthetic consumer callback"),
                "provider-complete" => ("application-report", "awaited synthetic provider callback"),
                "native-sentinel-started" => ("native-observation", "separate owned asynchronous task; no registry involved"),
                "native-sentinel-joined" => ("native-observation", "owned asynchronous sentinel task joined; completion delivery may still be held"),
                "native-sentinel-complete" => ("native-observation", "owned asynchronous task joined; not registry drain"),
                "destroy-requested" => ("native-observation", "request only; completion is not destruction"),
                "destroy-request-returned" => ("native-observation", super::DESTROY_REQUEST_SUCCEEDED),
                "destroyed" => ("native-hook", "exact pre-registered native label"),
                "destroyed-delivered" => ("native-observation", "exact native Destroyed observation delivered to shared model"),
                "status-requested" => ("native-observation", "shared model effect; native scheduler or failure transition"),
                "status-ready" => ("application-report", "independent document ready"),
                "status-destroy-requested" => ("native-observation", "workspace released; await separate status Destroyed callback"),
                "status-destroy-request-returned" => ("native-observation", "request result only; not actual status destruction"),
                _ => panic!("unknown test record {kind}"),
            };
            self.push(binding, bootstrap, kind, origin, detail);
        }
        fn group(&mut self, binding: &CloseBinding, bootstrap: bool, kinds: &[&str]) {
            for kind in kinds {
                self.fixed(binding, bootstrap, kind);
            }
        }
        fn register(&mut self, binding: &CloseBinding, predecessor: Option<&CloseBinding>) {
            let detail = serde_json::to_string(&RegistrationDetail {
                service: binding.service.clone(),
                predecessor: predecessor.cloned(),
            })
            .unwrap();
            self.push(
                binding,
                true,
                "workspace-registered",
                "native-observation",
                &detail,
            );
            self.group(binding, true, &["creation-reserved", "creation-returned"]);
        }
        fn gate(&mut self, binding: &CloseBinding, bootstrap: bool, held: bool, name: &str) {
            self.push(
                binding,
                bootstrap,
                if held {
                    "replacement-gate-held"
                } else {
                    "replacement-gate-released"
                },
                "fixture-failpoint",
                name,
            );
        }
        fn destroy(
            &mut self,
            binding: &CloseBinding,
            bootstrap: bool,
            inside: bool,
            delivered: bool,
        ) {
            self.fixed(binding, bootstrap, "destroy-requested");
            if inside {
                self.fixed(binding, bootstrap, "destroyed");
            }
            self.fixed(binding, bootstrap, "destroy-request-returned");
            if !inside {
                self.fixed(binding, bootstrap, "destroyed");
            }
            if delivered {
                self.fixed(binding, bootstrap, "destroyed-delivered");
            }
        }
        fn retire(&mut self, status: &CloseBinding, inside: bool) {
            self.fixed(status, false, "status-destroy-requested");
            if inside {
                self.fixed(status, false, "destroyed");
            }
            self.fixed(status, false, "status-destroy-request-returned");
            if !inside {
                self.fixed(status, false, "destroyed");
            }
        }
    }
    fn synthetic(variant: &str, inside: bool) -> Vec<Trace> {
        let old = binding(10, "1");
        let child = binding(20, "0");
        let mut status = old.clone();
        status.document = format!("{:032x}", 100);
        let mut input = Input { trace: Vec::new() };
        input.register(&old, None);
        input.fixed(&old, true, "visible");
        input.group(&old, false, &["generated-text-hash", "workspace-ready"]);
        // Initialization and the real callback precede issuance of the close attempt.
        for entry in &mut input.trace[4..6] {
            entry.attempt = None;
        }
        input.push(
            &old,
            false,
            "close-veto",
            "native-hook",
            "prevent_close called synchronously",
        );
        input.trace.last_mut().unwrap().attempt = None;
        input.push(
            &old,
            false,
            "workspace-close-bound",
            "native-observation",
            &serde_json::to_string(&old).unwrap(),
        );
        input.group(
            &old,
            false,
            &[
                "visible-decision",
                "accepted-fenced-generation",
                "hidden",
                "consumer-complete",
                "provider-complete",
            ],
        );
        input.gate(&old, false, true, "predecessor-frontend");
        input.fixed(&old, false, "fixture-reopen-injected");
        input.fixed(&old, false, "status-requested");
        input.fixed(&old, false, "fixture-reopen-injected");
        input.fixed(&old, false, "fixture-reopen-injected");
        input.fixed(&old, false, "reopen-coalesced");
        for kind in ["creation-reserved", "creation-returned", "visible"] {
            input.push(&status, false, kind, "native-observation", "status");
        }
        input.fixed(&status, false, "status-ready");
        input.gate(&old, false, false, "predecessor-frontend");
        input.group(
            &old,
            false,
            &[
                "native-sentinel-started",
                "native-sentinel-joined",
                "native-sentinel-complete",
            ],
        );
        input.destroy(&old, false, inside, true);
        input.fixed(&status, false, "status-readonly");
        input.register(&child, Some(&old));
        input.fixed(&child, true, "replacement-build-returned-hidden");
        let show = variant.starts_with("l09-show-");
        if variant != "l09-during-create" {
            input.group(
                &child,
                true,
                &[
                    "replacement-created-delivered",
                    "replacement-ready-observed",
                ],
            );
        }
        if show || variant == "l09-before-show" {
            input.group(
                &child,
                true,
                &["replacement-admitted", "replacement-show-ready"],
            );
        }
        if show {
            input.group(
                &child,
                true,
                &[
                    "replacement-show-dispatch-started",
                    "replacement-show-requested",
                    "replacement-visible",
                    "show-completion-held",
                ],
            );
        }
        let gate = replacement::quit_gate(variant).unwrap();
        input.gate(&child, true, true, gate);
        input.push(
            &child,
            true,
            "fixture-quit-injected",
            "fixture-failpoint",
            &format!("fixed native Quit at {gate}; not an OS route"),
        );
        input.gate(&child, true, false, gate);
        if show {
            input.fixed(&child, true, "quit-race-retained");
            if variant == "l09-show-uncertain" {
                input.fixed(&child, true, "show-completion-withheld");
                input.push(
                    &child,
                    true,
                    "fixture-reopen-injected",
                    "fixture-failpoint",
                    replacement::EXTRA_SHOW_REOPEN,
                );
                input.fixed(&child, true, "quit-race-reopen-refused");
            } else {
                input.group(
                    &child,
                    true,
                    &["replacement-shown-delivered", "shown-quit-close-requested"],
                );
                input.retire(&status, inside);
                input.push(
                    &child,
                    false,
                    "workspace-close-bound",
                    "native-observation",
                    &serde_json::to_string(&child).unwrap(),
                );
                input.group(
                    &child,
                    false,
                    &["visible-decision", "replacement-consent-issued"],
                );
                input.push(
                    &child,
                    false,
                    "replacement-consent-observed",
                    "application-report",
                    &format!(
                        "{{\"hash\":\"{}\",\"sentinel\":\"{}\"}}",
                        replacement::EMPTY_HASH,
                        replacement::EMPTY_SENTINEL
                    ),
                );
                input.group(
                    &child,
                    false,
                    &[
                        "accepted-fenced-generation",
                        "hidden",
                        "consumer-complete",
                        "provider-complete",
                        "native-sentinel-started",
                        "native-sentinel-joined",
                        "native-sentinel-complete",
                    ],
                );
                input.destroy(&child, false, inside, true);
                input.group(
                    &child,
                    false,
                    &["model-exit-permit-issued", "model-exit-permit-consumed"],
                );
            }
        } else {
            if variant == "l09-during-create" {
                input.fixed(&child, true, "replacement-created-delivered");
            }
            if variant == "l09-before-show" {
                input.fixed(&child, true, "replacement-show-dispatch-refused");
            }
            input.fixed(&child, true, "replacement-abort-requested");
            input.destroy(&child, true, inside, false);
            input.fixed(&child, true, "replacement-abort-delivered");
            input.fixed(&old, false, "model-exit-permit-issued");
            input.retire(&status, inside);
            input.fixed(&old, false, "model-exit-permit-consumed");
        }
        input.trace
    }
    fn renumber(trace: &mut [Trace]) {
        for (index, entry) in trace.iter_mut().enumerate() {
            entry.sequence = (index + 1).to_string();
            entry.elapsed_ms = entry.sequence.clone();
        }
    }
    #[test]
    fn five_exact_quit_proofs_accept_both_callback_orders_without_initialization() {
        for variant in replacement::QUIT_CASES {
            for inside in [false, true] {
                let trace = synthetic(variant, inside);
                assert_eq!(
                    replacement_assertions::validate_case(variant, &trace),
                    Ok(()),
                    "{variant}"
                );
                assert_eq!(
                    replacement_assertions::case_proofs(variant, &trace)
                        .unwrap()
                        .len(),
                    replacement::required(variant).len()
                );
            }
        }
    }
    #[test]
    fn every_quit_record_rejects_missing_duplicate_foreign_tuple_or_origin() {
        for variant in replacement::QUIT_CASES {
            let baseline = synthetic(variant, true);
            for index in 0..baseline.len() {
                for mutation in 0..6 {
                    let mut trace = baseline.clone();
                    match mutation {
                        0 => {
                            trace.remove(index);
                        }
                        1 => {
                            trace.insert(index, trace[index].clone());
                        }
                        2 => trace[index].document = "f".repeat(32),
                        3 => trace[index].generation = "9".into(),
                        4 => trace[index].attempt = Some("f".repeat(32)),
                        _ => trace[index].origin = "operator-action",
                    }
                    renumber(&mut trace);
                    assert!(
                        replacement_assertions::validate_case(variant, &trace).is_err(),
                        "{variant}: {} mutation {mutation}",
                        baseline[index].kind
                    );
                }
            }
        }
    }
    #[test]
    fn closed_quit_details_and_forbidden_record_cardinalities_are_independent() {
        let kinds = [
            "replacement-show-ready",
            "replacement-show-dispatch-started",
            "replacement-show-dispatch-refused",
            "show-completion-held",
            "show-completion-withheld",
            "quit-race-retained",
            "replacement-abort-requested",
            "replacement-abort-delivered",
            "replacement-consent-issued",
            "replacement-consent-observed",
            "replacement-consent-cancelled",
            "shown-quit-close-requested",
            "quit-race-reopen-refused",
        ];
        for variant in replacement::QUIT_CASES {
            let baseline = synthetic(variant, true);
            for kind in kinds {
                let mut trace = baseline.clone();
                if let Some(entry) = trace.iter_mut().find(|entry| entry.kind == kind) {
                    entry.detail.push(' ');
                } else {
                    let mut entry = trace
                        .iter()
                        .find(|entry| entry.kind == "replacement-build-returned-hidden")
                        .unwrap()
                        .clone();
                    entry.kind = kind.into();
                    if let Some((_, origin, detail)) = replacement::RECORDS
                        .iter()
                        .find(|(name, _, _)| *name == kind)
                    {
                        entry.origin = origin;
                        entry.detail = (*detail).into();
                    }
                    trace.push(entry);
                }
                renumber(&mut trace);
                assert!(
                    replacement_assertions::validate_case(variant, &trace).is_err(),
                    "{variant}: {kind}"
                );
            }
        }
    }
    #[test]
    fn quit_cases_forbid_normal_initialization_and_synthetic_close_callbacks() {
        for variant in replacement::QUIT_CASES {
            for kind in [
                "replacement-start-granted",
                "generated-text-hash",
                "workspace-ready",
                "close-veto",
            ] {
                let mut trace = synthetic(variant, true);
                let child = binding(20, "0");
                let mut input = Input { trace: Vec::new() };
                input.fixed(&child, true, kind);
                trace.extend(input.trace);
                renumber(&mut trace);
                assert!(
                    replacement_assertions::validate_case(variant, &trace).is_err(),
                    "{variant}: {kind}"
                );
            }
        }
    }
    #[test]
    fn consent_acknowledgement_and_fresh_identity_cannot_be_borrowed_or_cancelled() {
        let baseline = synthetic("l09-show-success", true);
        for field in ["service", "request", "attempt", "fence"] {
            let mut trace = baseline.clone();
            let old = binding(10, "1");
            let mut child = binding(20, "0");
            match field {
                "service" => child.service = old.service,
                "request" => child.request = old.request,
                "attempt" => child.attempt = old.attempt,
                _ => child.fence = old.fence,
            }
            let close = trace
                .iter_mut()
                .find(|entry| {
                    entry.kind == "workspace-close-bound" && entry.document == child.document
                })
                .unwrap();
            close.detail = serde_json::to_string(&child).unwrap();
            if field == "attempt" {
                for entry in &mut trace {
                    if entry.document == child.document && entry.attempt.is_some() {
                        entry.attempt = Some(child.attempt.clone());
                    }
                }
            }
            assert!(
                replacement_assertions::validate_case("l09-show-success", &trace).is_err(),
                "borrowed {field}"
            );
        }
        for detail in [
            format!(
                "{{\"hash\":\"{}\",\"sentinel\":\"{}\"}}",
                "a".repeat(64),
                replacement::EMPTY_SENTINEL
            ),
            format!(
                "{{\"sentinel\":\"{}\",\"hash\":\"{}\"}}",
                replacement::EMPTY_SENTINEL,
                replacement::EMPTY_HASH
            ),
            format!(
                "{{\"hash\":\"{}\",\"hash\":\"{}\",\"sentinel\":\"{}\"}}",
                replacement::EMPTY_HASH,
                replacement::EMPTY_HASH,
                replacement::EMPTY_SENTINEL
            ),
        ] {
            let mut trace = baseline.clone();
            trace
                .iter_mut()
                .find(|entry| entry.kind == "replacement-consent-observed")
                .unwrap()
                .detail = detail;
            assert!(replacement_assertions::validate_case("l09-show-success", &trace).is_err());
        }
    }
    #[test]
    fn exact_exit_owner_and_terminal_disposition_are_rechecked() {
        for variant in replacement::QUIT_CASES {
            let mut trace = synthetic(variant, true);
            let uncertain = *variant == "l09-show-uncertain";
            let owner = if *variant == "l09-show-success" {
                binding(20, "0")
            } else {
                binding(10, "1")
            };
            let detail = if uncertain {
                "fixed expected-incomplete lab termination; not production Force"
            } else {
                "fixture ends after graceful workspace release; not last-window platform qualification"
            };
            let mut terminal = Input { trace: Vec::new() };
            terminal.push(
                &owner,
                false,
                "test-termination-permit",
                "fixture-failpoint",
                detail,
            );
            trace.extend(terminal.trace);
            renumber(&mut trace);
            assert_eq!(
                replacement_assertions::validate_case(variant, &trace),
                Ok(())
            );
            let mut changed = trace.clone();
            changed.last_mut().unwrap().attempt = Some("f".repeat(32));
            assert!(replacement_assertions::validate_case(variant, &changed).is_err());
            if uncertain {
                let mut input = Input {
                    trace: trace.clone(),
                };
                input.fixed(&owner, false, "model-exit-permit-issued");
                renumber(&mut input.trace);
                assert!(replacement_assertions::validate_case(variant, &input.trace).is_err());
            }
        }
    }
    #[test]
    fn quit_contract_edges_cannot_be_reordered() {
        for variant in replacement::QUIT_CASES {
            let baseline = synthetic(variant, true);
            let edges = [
                (
                    "replacement-show-ready",
                    "replacement-show-dispatch-started",
                ),
                (
                    "replacement-show-dispatch-started",
                    "replacement-show-requested",
                ),
                ("replacement-visible", "show-completion-held"),
                ("fixture-quit-injected", "quit-race-retained"),
                ("replacement-abort-requested", "replacement-abort-delivered"),
                ("replacement-shown-delivered", "shown-quit-close-requested"),
                ("replacement-consent-issued", "replacement-consent-observed"),
                ("show-completion-withheld", "quit-race-reopen-refused"),
            ];
            for (left, right) in edges {
                let first = baseline.iter().position(|entry| entry.kind == left);
                let second = baseline.iter().position(|entry| entry.kind == right);
                if let (Some(first), Some(second)) = (first, second) {
                    let mut trace = baseline.clone();
                    trace.swap(first, second);
                    renumber(&mut trace);
                    assert!(
                        replacement_assertions::validate_case(variant, &trace).is_err(),
                        "{variant}: {left} before {right}"
                    );
                }
            }
        }
    }
}
fn record(sequence: usize, origin: &'static str, kind: &str, detail: &str) -> Trace {
    Trace {
        sequence: sequence.to_string(),
        elapsed_ms: sequence.to_string(),
        origin,
        kind: kind.into(),
        document: "a".repeat(32),
        attempt: Some("b".repeat(32)),
        generation: "1".into(),
        detail: detail.into(),
    }
}
fn graceful(callback_inside_request: bool) -> Vec<Trace> {
    let (returned, destroyed) = if callback_inside_request {
        (7, 6)
    } else {
        (6, 7)
    };
    vec![
        record(
            1,
            "native-observation",
            "hidden",
            "portable validation input",
        ),
        record(
            2,
            "application-report",
            "consumer-complete",
            "portable validation input",
        ),
        record(
            3,
            "application-report",
            "provider-complete",
            "portable validation input",
        ),
        record(
            4,
            "native-observation",
            "native-sentinel-complete",
            "portable validation input",
        ),
        record(
            5,
            "native-observation",
            "destroy-requested",
            "request only; completion is not destruction",
        ),
        record(
            returned,
            "native-observation",
            "destroy-request-returned",
            DESTROY_REQUEST_SUCCEEDED,
        ),
        record(
            destroyed,
            "native-hook",
            "destroyed",
            "portable validation input",
        ),
    ]
}
fn validate_records(variant: &str, name: &str, records: &[Trace]) -> Result<(), String> {
    let references: Vec<&Trace> = records.iter().collect();
    validate(variant, name, &references)
}
#[test]
fn destruction_callback_is_allowed_inside_request_before_api_return() {
    for inside in [false, true] {
        assert!(
            validate_records("l03-fast", "separate-graceful-barriers", &graceful(inside)).is_ok()
        );
    }
}
#[test]
fn destruction_before_request_cannot_certify_graceful_release() {
    let mut records = graceful(false);
    records[4].sequence = "6".into();
    records[5].sequence = "7".into();
    records[6].sequence = "5".into();
    assert!(validate_records("l03-fast", "separate-graceful-barriers", &records).is_err());
}
#[test]
fn request_must_follow_sentinel_and_precede_both_callback_and_return() {
    for (index, sequence) in [(4, "3"), (5, "4"), (6, "5")] {
        let mut records = graceful(false);
        records[index].sequence = sequence.into();
        assert!(validate_records("l03-fast", "separate-graceful-barriers", &records).is_err());
    }
}
#[test]
fn failed_or_unrecognized_request_return_cannot_certify_graceful_release() {
    for detail in [
        "destroy request failed",
        "success",
        "request result only",
        "",
    ] {
        let mut records = graceful(true);
        records[5].detail = detail.into();
        assert!(validate_records("l03-fast", "separate-graceful-barriers", &records).is_err());
    }
}
fn gate(variant: &str) -> Vec<Trace> {
    let (precursor_origin, precursor, hold, successor) = match variant {
        "l06-front" => (
            "application-report",
            "provider-complete",
            "hold frontend completion delivery",
            "native-sentinel-started",
        ),
        "l06-native" => (
            "native-observation",
            "native-sentinel-joined",
            "hold joined native sentinel delivery",
            "native-sentinel-complete",
        ),
        "l06-destroy" => (
            "native-hook",
            "destroyed",
            "hold actual native Destroyed delivery to model",
            "destroyed-delivered",
        ),
        _ => panic!("portable gate case required"),
    };
    vec![
        record(1, precursor_origin, precursor, "portable validation input"),
        record(2, "fixture-failpoint", "gate-held", hold),
        record(
            3,
            "native-observation",
            "held-barrier-owner-retained",
            "shared model retains exact owner and missing barrier; next stage blocked",
        ),
        record(
            4,
            "fixture-failpoint",
            "gate-released",
            "explicit release only after retained-owner observation",
        ),
        record(
            5,
            "native-observation",
            successor,
            "portable validation input",
        ),
    ]
}
#[test]
fn each_l06_gate_requires_explicit_precursor_hold_observation_release_and_successor() {
    for variant in ["l06-front", "l06-native", "l06-destroy"] {
        let records = gate(variant);
        assert!(validate_records(variant, "held-barrier-blocks-next-stage", &records).is_ok());
        for index in 0..records.len() {
            let mut missing = records.clone();
            missing.remove(index);
            assert!(validate_records(variant, "held-barrier-blocks-next-stage", &missing).is_err());
        }
        for (index, sequence) in [(1, "0"), (2, "1"), (3, "2"), (4, "3")] {
            let mut reordered = records.clone();
            reordered[index].sequence = sequence.into();
            assert!(
                validate_records(variant, "held-barrier-blocks-next-stage", &reordered).is_err()
            );
        }
    }
}
#[test]
fn l06_gate_rejects_foreign_variant_detail_or_binding() {
    let records = gate("l06-native");
    assert!(validate_records("l06-front", "held-barrier-blocks-next-stage", &records).is_err());
    let mut wrong_detail = records.clone();
    wrong_detail[1].detail = "hold frontend completion delivery".into();
    assert!(validate_records(
        "l06-native",
        "held-barrier-blocks-next-stage",
        &wrong_detail
    )
    .is_err());
    let mut wrong_attempt = records.clone();
    wrong_attempt[2].attempt = Some("c".repeat(32));
    assert!(validate_records(
        "l06-native",
        "held-barrier-blocks-next-stage",
        &wrong_attempt
    )
    .is_err());
    let mut wrong_generation = records.clone();
    wrong_generation[3].generation = "2".into();
    assert!(validate_records(
        "l06-native",
        "held-barrier-blocks-next-stage",
        &wrong_generation
    )
    .is_err());
    let mut wrong_document = records;
    wrong_document[4].document = "d".repeat(32);
    assert!(validate_records(
        "l06-native",
        "held-barrier-blocks-next-stage",
        &wrong_document
    )
    .is_err());
}
