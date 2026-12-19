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
mod platform_validators {
    use super::*;
    fn normalize(trace: &mut [Trace]) {
        let mut time = 0;
        for (index, entry) in trace.iter_mut().enumerate() {
            time += if matches!(
                entry.kind.as_str(),
                "status-requested" | "platform-idle-observation-complete"
            ) {
                5000
            } else {
                1
            };
            entry.sequence = (index + 1).to_string();
            entry.elapsed_ms = time.to_string();
        }
    }
    fn synthetic(variant: &str, status: bool) -> Vec<Trace> {
        let mut trace = Vec::new();
        let mut push = |kind: &str,
                        origin: &'static str,
                        detail: &str,
                        attempt: bool,
                        status_document: bool| {
            let mut entry = record(1, origin, kind, detail);
            if !attempt {
                entry.attempt = None;
            }
            if status_document {
                entry.document = "c".repeat(32);
            }
            trace.push(entry);
        };
        for kind in ["creation-reserved", "creation-returned", "visible"] {
            push(kind, "native-observation", "workspace", false, false);
        }
        push(
            "generated-text-hash",
            "application-report",
            &"e".repeat(64),
            false,
            false,
        );
        push(
            "workspace-ready",
            "application-report",
            "generated textarea ready; case armed",
            false,
            false,
        );
        if variant == "l10-fixture-quit" {
            push(
                "fixture-quit-scripted",
                "fixture-failpoint",
                "fixed native Quit through shared dispatcher; no menu callback claimed",
                false,
                false,
            );
            push(
                "fixture-quit-dispatched",
                "native-observation",
                "shared native Quit dispatcher accepted fixed fixture source",
                false,
                false,
            );
        } else {
            push(
                "programmatic-close-request",
                "application-report",
                "request only; not a native close hook",
                false,
                false,
            );
            push(
                "close-veto",
                "native-hook",
                "prevent_close called synchronously",
                false,
                false,
            );
        }
        let binding = serde_json::json!({"service": "2".repeat(32), "document": "a".repeat(32), "request": "3".repeat(32), "attempt": "b".repeat(32), "fence": "4".repeat(32), "generation": "1"});
        let binding: crate::lifecycle_fixture::replacement::CloseBinding =
            serde_json::from_value(binding).unwrap();
        push(
            "workspace-close-bound",
            "native-observation",
            &serde_json::to_string(&binding).unwrap(),
            true,
            false,
        );
        push(
            "visible-decision",
            "native-observation",
            "same registered workspace visible; no cleanup or destruction requested",
            true,
            false,
        );
        push(
            "accepted-fenced-generation",
            "application-report",
            "exact tuple accepted",
            true,
            false,
        );
        push(
            "hidden",
            "native-observation",
            "workspace hidden",
            true,
            false,
        );
        if status {
            push(
                "status-requested",
                "native-observation",
                "five-second native cleanup threshold",
                true,
                false,
            );
            for kind in ["creation-reserved", "creation-returned", "visible"] {
                push(kind, "native-observation", "status", true, true);
            }
            push(
                "status-ready",
                "application-report",
                "independent document ready",
                true,
                true,
            );
        }
        for (kind, origin) in [
            ("consumer-complete", "application-report"),
            ("provider-complete", "application-report"),
            ("native-sentinel-started", "native-observation"),
            ("native-sentinel-joined", "native-observation"),
            ("native-sentinel-complete", "native-observation"),
            ("destroy-requested", "native-observation"),
            ("destroyed", "native-hook"),
        ] {
            push(kind, origin, "separate cleanup barrier", true, false);
        }
        push(
            "destroy-request-returned",
            "native-observation",
            DESTROY_REQUEST_SUCCEEDED,
            true,
            false,
        );
        push(
            "destroyed-delivered",
            "native-observation",
            "exact native Destroyed observation delivered to shared model",
            true,
            false,
        );
        let idle = variant == "l10-last-window" && cfg!(target_os = "macos");
        if idle {
            push(
                "platform-idle-entered",
                "native-observation",
                "shared model entered Idle after final workspace cleanup",
                true,
                false,
            );
        }
        if !idle {
            push(
                "platform-exit-permit-issued",
                "native-observation",
                "exact graceful model exit permit retained for finalization",
                true,
                false,
            );
        }
        if status {
            push(
                "status-destroy-requested",
                "native-observation",
                "workspace released; await separate status Destroyed callback",
                true,
                true,
            );
            push(
                "destroyed",
                "native-hook",
                "exact pre-registered native label",
                true,
                true,
            );
            push(
                "status-destroy-request-returned",
                "native-observation",
                "request result only; not actual status destruction",
                true,
                true,
            );
        }
        if idle {
            for (kind, origin, detail) in [
                ("platform-idle-observation-start", "native-observation", "native UI acknowledgement: no live windows; released owner remains Idle"),
                ("platform-idle-observation-complete", "native-observation", "native UI acknowledgement: no live windows; Idle retained for at least 5000 ms"),
                ("fixture-quit-scripted", "fixture-failpoint", "fixed native Quit through shared dispatcher; no menu callback claimed"),
                ("fixture-quit-dispatched", "native-observation", "shared native Quit dispatcher accepted fixed fixture source"),
                ("platform-exit-permit-issued", "native-observation", "exact graceful model exit permit retained for finalization"),
            ] { push(kind, origin, detail, true, false); }
        }
        push(
            "platform-exit-permit-consumed",
            "native-observation",
            "exact graceful model exit permit consumed once after all native destruction",
            true,
            false,
        );
        push(
            "test-termination-permit",
            "fixture-failpoint",
            "fixture requests code 0 only after exact graceful model permit consumption",
            true,
            false,
        );
        normalize(&mut trace);
        trace
    }
    fn with_unclassified_exit_veto(variant: &str, status: bool) -> Vec<Trace> {
        let mut trace = synthetic(variant, status);
        let anchor = if variant == "l10-last-window" && cfg!(target_os = "macos") {
            "platform-idle-entered"
        } else {
            "hidden"
        };
        let index = trace.iter().position(|entry| entry.kind == anchor).unwrap();
        let veto = record(
            1,
            "native-observation",
            "exit-source-gate-retained",
            "source unclassified; code=None is not explicit Quit",
        );
        trace.insert(index + 1, veto);
        normalize(&mut trace);
        trace
    }
    fn validate_platform_proofs(variant: &str, trace: &[Trace]) {
        validate_case(variant, trace).unwrap();
        let proofs = case_proofs(variant, &trace[..trace.len() - 1]).unwrap();
        assert_eq!(proofs.len(), 3);
        for (name, evidence) in proofs {
            let entries: Vec<_> = evidence
                .iter()
                .map(|sequence| &trace[sequence.parse::<usize>().unwrap() - 1])
                .collect();
            validate(variant, name, &entries).unwrap();
        }
    }
    #[test]
    fn observed_idle_exit_veto_schedule_accepts_proofs_before_terminal() {
        let variant = "l10-last-window";
        let mut trace = with_unclassified_exit_veto(variant, false);
        if cfg!(target_os = "macos") {
            // Reconstitute the retained 28-record failure, then add only a synthetic terminal.
            let returned = trace
                .iter()
                .position(|entry| entry.kind == "destroy-request-returned")
                .unwrap();
            trace.swap(returned - 1, returned);
            let times = [
                98, 212, 223, 344, 346, 347, 347, 347, 347, 348, 360, 366, 371, 371, 372, 372, 372,
                373, 376, 377, 377, 377, 380, 5385, 5385, 5386, 5387, 5388, 5389,
            ];
            assert_eq!(trace.len(), times.len());
            for (index, (entry, time)) in trace.iter_mut().zip(times).enumerate() {
                entry.sequence = (index + 1).to_string();
                entry.elapsed_ms = time.to_string();
                if index < 3 {
                    entry.generation = "0".into();
                }
            }
            assert_eq!(trace[21].kind, "exit-source-gate-retained");
        }
        validate_platform_proofs(variant, &trace);
        trace.pop();
        case_proofs(variant, &trace).unwrap();
        assert!(validate_case(variant, &trace).is_err());
    }
    #[test]
    fn unclassified_exit_veto_is_optional_and_allows_distinct_repeated_observations() {
        for variant in ["l10-last-window", "l10-fixture-quit"] {
            for status in [false, true] {
                let mut trace = with_unclassified_exit_veto(variant, status);
                validate_platform_proofs(variant, &trace);
                let index = trace
                    .iter()
                    .position(|entry| entry.kind == "exit-source-gate-retained")
                    .unwrap();
                let observation = trace[index].clone();
                trace.insert(index + 2, observation.clone());
                trace.insert(trace.len() - 1, observation);
                normalize(&mut trace);
                validate_platform_proofs(variant, &trace);
                trace.retain(|entry| entry.kind != "exit-source-gate-retained");
                normalize(&mut trace);
                validate_platform_proofs(variant, &trace);
            }
        }
    }
    #[test]
    fn unclassified_exit_veto_rejects_foreign_details_tuples_and_boundaries() {
        for variant in ["l10-last-window", "l10-fixture-quit"] {
            let baseline = with_unclassified_exit_veto(variant, true);
            let index = baseline
                .iter()
                .position(|entry| entry.kind == "exit-source-gate-retained")
                .unwrap();
            for mutation in 0..12 {
                let mut trace = baseline.clone();
                match mutation {
                    0 => {
                        trace[index].detail =
                            "unpermitted programmatic exit; not explicit Quit".into()
                    }
                    1 => trace[index].detail.push(' '),
                    2 => trace[index].origin = "native-hook",
                    3 => trace[index].origin = "fixture-failpoint",
                    4 => trace[index].document = "c".repeat(32),
                    5 => trace[index].document = "9".repeat(32),
                    6 => trace[index].attempt = None,
                    7 => trace[index].attempt = Some("8".repeat(32)),
                    8 => trace[index].generation = "0".into(),
                    9 => trace[index].generation = "2".into(),
                    10 => {
                        let observation = trace.remove(index);
                        let accepted = trace
                            .iter()
                            .position(|entry| entry.kind == "accepted-fenced-generation")
                            .unwrap();
                        trace.insert(accepted, observation);
                    }
                    _ => {
                        let observation = trace.remove(index);
                        trace.push(observation);
                    }
                }
                normalize(&mut trace);
                assert!(
                    validate_case(variant, &trace).is_err(),
                    "{variant} mutation {mutation}"
                );
                assert!(
                    case_proofs(variant, &trace).is_err(),
                    "{variant} mutation {mutation}"
                );
            }
        }
    }
    #[test]
    fn optional_exit_veto_never_substitutes_for_required_platform_proof() {
        for variant in ["l10-last-window", "l10-fixture-quit"] {
            let baseline = with_unclassified_exit_veto(variant, true);
            for (index, entry) in baseline.iter().enumerate() {
                if entry.kind == "exit-source-gate-retained" {
                    continue;
                }
                let mut trace = baseline.clone();
                trace.remove(index);
                normalize(&mut trace);
                assert!(
                    validate_case(variant, &trace).is_err(),
                    "{variant} missing {}",
                    entry.kind
                );
                if entry.kind != "test-termination-permit" {
                    trace.pop();
                    assert!(
                        case_proofs(variant, &trace).is_err(),
                        "{variant} missing {}",
                        entry.kind
                    );
                }
            }
        }
    }
    #[test]
    fn platform_proofs_accept_optional_status_and_both_callback_orders() {
        for variant in ["l10-last-window", "l10-fixture-quit"] {
            for status in [false, true] {
                let mut trace = synthetic(variant, status);
                for swapped in [false, true] {
                    if swapped {
                        for kind in [
                            "destroy-request-returned",
                            "status-destroy-request-returned",
                        ] {
                            if let Some(index) = trace.iter().position(|entry| entry.kind == kind) {
                                trace.swap(index - 1, index);
                            }
                        }
                        normalize(&mut trace);
                    }
                    validate_case(variant, &trace).unwrap();
                    let proofs = case_proofs(variant, &trace[..trace.len() - 1]).unwrap();
                    assert_eq!(proofs.len(), 3);
                    for (name, evidence) in proofs {
                        let entries: Vec<_> = evidence
                            .iter()
                            .map(|sequence| &trace[sequence.parse::<usize>().unwrap() - 1])
                            .collect();
                        validate(variant, name, &entries).unwrap();
                    }
                }
            }
        }
    }
    #[test]
    fn every_new_platform_record_rejects_status_document_substitution() {
        let kinds = [
            "fixture-quit-scripted",
            "fixture-quit-dispatched",
            "platform-idle-entered",
            "platform-idle-observation-start",
            "platform-idle-observation-complete",
            "platform-exit-permit-issued",
            "platform-exit-permit-consumed",
        ];
        for variant in ["l10-last-window", "l10-fixture-quit"] {
            for status in [false, true] {
                let baseline = synthetic(variant, status);
                validate_case(variant, &baseline).unwrap();
                for (index, original) in baseline.iter().enumerate() {
                    if !kinds.contains(&original.kind.as_str()) {
                        continue;
                    }
                    let mut trace = baseline.clone();
                    // Keep the original attempt, including null before the Quit decision.
                    trace[index].document = "c".repeat(32);
                    let error = validate_case(variant, &trace).unwrap_err();
                    assert_eq!(
                        error,
                        format!("foreign workspace document for {}", original.kind),
                        "{variant}, status={status}"
                    );
                }
            }
        }
    }
    #[test]
    fn every_platform_record_rejects_missing_duplicate_wrong_source_and_tuple() {
        for variant in ["l10-last-window", "l10-fixture-quit"] {
            let baseline = synthetic(variant, true);
            for index in 0..baseline.len() {
                for mutation in 0..7 {
                    let mut trace = baseline.clone();
                    match mutation {
                        0 => {
                            trace.remove(index);
                        }
                        1 => {
                            trace.insert(index, trace[index].clone());
                        }
                        2 => trace[index].origin = "operator-action",
                        3 => trace[index].document = "9".repeat(32),
                        4 => trace[index].attempt = Some("8".repeat(32)),
                        5 => trace[index].generation = "2".into(),
                        _ => trace[index].generation = "0".into(),
                    }
                    // Initial creation observations may legitimately precede Changed.
                    if mutation == 6 && index < 3 {
                        continue;
                    }
                    normalize(&mut trace);
                    assert!(
                        validate_case(variant, &trace).is_err(),
                        "{variant} {} mutation {mutation}",
                        baseline[index].kind
                    );
                }
            }
        }
    }
    #[test]
    fn platform_closed_details_order_and_forbidden_initialization_are_independent() {
        for variant in ["l10-last-window", "l10-fixture-quit"] {
            let baseline = synthetic(variant, true);
            for (index, original) in baseline.iter().enumerate() {
                if original.kind.starts_with("platform-")
                    || original.kind.starts_with("fixture-quit-")
                    || matches!(
                        original.kind.as_str(),
                        "test-termination-permit" | "workspace-close-bound"
                    )
                {
                    let mut trace = baseline.clone();
                    trace[index].detail.push(' ');
                    assert!(validate_case(variant, &trace).is_err());
                }
                if index > 0 {
                    let mut trace = baseline.clone();
                    trace.swap(index - 1, index);
                    normalize(&mut trace);
                    // Actual callbacks and successful request returns may arrive in either order.
                    let pair = [&original.kind[..], &baseline[index - 1].kind[..]];
                    if pair.contains(&"destroyed")
                        && (pair.contains(&"destroy-request-returned")
                            || pair.contains(&"status-destroy-request-returned"))
                    {
                        continue;
                    }
                    // Permit issuance can precede status retirement; unrelated status creation can overlap cleanup.
                    if (pair.contains(&"status-ready") && pair.contains(&"consumer-complete"))
                        || pair.contains(&"platform-exit-permit-issued")
                        || pair.contains(&"platform-idle-entered")
                        || pair.contains(&"status-requested")
                    {
                        continue;
                    }
                    assert!(
                        validate_case(variant, &trace).is_err(),
                        "accepted reordered {variant} {} and {}",
                        pair[0],
                        pair[1]
                    );
                }
            }
            for kind in [
                "replacement-start-granted",
                "workspace-registered",
                "replacement-consent-observed",
                "fixture-native-quit-menu",
                "exit-veto",
                "cancel",
                "normal-start-granted",
            ] {
                let mut trace = baseline.clone();
                let mut extra = trace[10].clone();
                extra.kind = kind.into();
                trace.insert(11, extra);
                normalize(&mut trace);
                assert!(validate_case(variant, &trace).is_err(), "accepted {kind}");
            }
        }
    }
    #[test]
    fn platform_close_binding_rejects_foreign_fields_reused_roles_and_noncanonical_json() {
        for variant in ["l10-last-window", "l10-fixture-quit"] {
            let baseline = synthetic(variant, false);
            let index = baseline
                .iter()
                .position(|entry| entry.kind == "workspace-close-bound")
                .unwrap();
            for mutation in 0..6 {
                let mut trace = baseline.clone();
                let detail = &mut trace[index].detail;
                let mut value: serde_json::Value = serde_json::from_str(detail).unwrap();
                match mutation {
                    0 => {
                        value["document"] = serde_json::json!("9".repeat(32));
                    }
                    1 => {
                        value["attempt"] = serde_json::json!("9".repeat(32));
                    }
                    2 => {
                        value["fence"] = value["request"].clone();
                    }
                    3 => {
                        value["generation"] = serde_json::json!("0");
                    }
                    4 => {
                        value["extra"] = serde_json::json!(false);
                    }
                    _ => {
                        value["service"] = serde_json::json!(12);
                    }
                }
                *detail = serde_json::to_string(&value).unwrap();
                assert!(validate_case(variant, &trace).is_err());
            }
        }
    }
    #[test]
    fn late_status_readiness_preserves_retained_permit_until_actual_destruction() {
        for variant in ["l10-last-window", "l10-fixture-quit"] {
            let mut trace = synthetic(variant, true);
            let index = trace
                .iter()
                .position(|entry| entry.kind == "status-ready")
                .unwrap();
            let ready = trace.remove(index);
            let retirement = trace
                .iter()
                .position(|entry| entry.kind == "status-destroy-requested")
                .unwrap();
            trace.insert(retirement, ready);
            normalize(&mut trace);
            validate_case(variant, &trace).unwrap();
        }
    }
    #[test]
    fn idle_interval_requires_two_exact_ui_acknowledgements_and_five_seconds() {
        if !cfg!(target_os = "macos") {
            return;
        }
        let mut trace = synthetic("l10-last-window", false);
        let end = trace
            .iter()
            .position(|entry| entry.kind == "platform-idle-observation-complete")
            .unwrap();
        let start = trace[end - 1].elapsed_ms.parse::<u64>().unwrap();
        trace[end].elapsed_ms = (start + 4999).to_string();
        assert!(validate_case("l10-last-window", &trace).is_err());
        trace[end].elapsed_ms = (start + 5000).to_string();
        validate_case("l10-last-window", &trace).unwrap();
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
