//! Synthetic inputs only. These tests neither create windows nor emit campaign evidence.
use super::{
    replacement::{self, CloseBinding, RegistrationDetail, ReplayDetail},
    replacement_assertions::*,
    report::Trace,
};

fn identity(number: u32) -> String {
    format!("{number:032x}")
}
fn binding(base: u32) -> CloseBinding {
    CloseBinding {
        service: identity(base),
        document: identity(base + 1),
        request: identity(base + 2),
        attempt: identity(base + 3),
        fence: identity(base + 4),
        generation: "1".into(),
    }
}
struct Synthetic {
    trace: Vec<Trace>,
    document: String,
    attempt: Option<String>,
    generation: String,
}
impl Synthetic {
    fn new() -> Self {
        Self {
            trace: Vec::new(),
            document: String::new(),
            attempt: None,
            generation: "0".into(),
        }
    }
    fn bootstrap(&mut self, document: &str) {
        self.document = document.into();
        self.attempt = None;
        self.generation = "0".into();
    }
    fn accepted(&mut self, binding: &CloseBinding) {
        self.document = binding.document.clone();
        self.attempt = Some(binding.attempt.clone());
        self.generation = binding.generation.clone();
    }
    fn status(&mut self, document: &str, binding: &CloseBinding) {
        self.accepted(binding);
        self.document = document.into();
    }
    fn push(&mut self, origin: &'static str, kind: &str, detail: &str) -> String {
        let sequence = (self.trace.len() + 1).to_string();
        self.trace.push(Trace {
            sequence: sequence.clone(),
            elapsed_ms: sequence.clone(),
            origin,
            kind: kind.into(),
            document: self.document.clone(),
            attempt: self.attempt.clone(),
            generation: self.generation.clone(),
            detail: detail.into(),
        });
        sequence
    }
    fn record(&mut self, kind: &str) {
        let (_, origin, detail) = replacement::RECORDS
            .iter()
            .find(|(record, _, _)| *record == kind)
            .unwrap();
        self.push(origin, kind, detail);
    }
    fn gate(&mut self, held: bool, name: &str) {
        self.push(
            "fixture-failpoint",
            if held {
                "replacement-gate-held"
            } else {
                "replacement-gate-released"
            },
            name,
        );
    }
    fn register(&mut self, binding: &CloseBinding, predecessor: Option<&CloseBinding>) {
        self.bootstrap(&binding.document);
        self.push(
            "native-observation",
            "workspace-registered",
            &serde_json::to_string(&RegistrationDetail {
                service: binding.service.clone(),
                predecessor: predecessor.cloned(),
            })
            .unwrap(),
        );
        self.push("native-observation", "creation-reserved", "workspace");
        self.push("native-observation", "creation-returned", "workspace");
    }
    fn initialize_and_close(&mut self, binding: &CloseBinding) {
        self.generation = "1".into();
        self.push("application-report", "generated-text-hash", &"a".repeat(64));
        self.push(
            "application-report",
            "workspace-ready",
            "generated textarea ready; case armed",
        );
        self.push(
            "native-hook",
            "close-veto",
            "prevent_close called synchronously",
        );
        self.accepted(binding);
        self.push(
            "native-observation",
            "workspace-close-bound",
            &serde_json::to_string(binding).unwrap(),
        );
        self.push(
            "native-observation",
            "visible-decision",
            "same registered workspace visible; no cleanup or destruction requested",
        );
        self.push("application-report", "accepted-fenced-generation", "application reports closed textarea mutation gate; exact tuple accepted by shared model");
        self.push(
            "native-observation",
            "hidden",
            "native is_visible false after hide",
        );
        self.push(
            "application-report",
            "consumer-complete",
            "awaited synthetic consumer callback",
        );
        self.push(
            "application-report",
            "provider-complete",
            "awaited synthetic provider callback",
        );
    }
    fn native_sentinel(&mut self, completed: bool) {
        self.push(
            "native-observation",
            "native-sentinel-started",
            "separate owned asynchronous task; no registry involved",
        );
        self.push(
            "native-observation",
            "native-sentinel-joined",
            "owned asynchronous sentinel task joined; completion delivery may still be held",
        );
        if completed {
            self.native_complete();
        }
    }
    fn native_complete(&mut self) {
        self.push(
            "native-observation",
            "native-sentinel-complete",
            "owned asynchronous task joined; not registry drain",
        );
    }
    fn destroy_workspace(&mut self, callback_before_return: bool, delivered: bool) -> String {
        self.push(
            "native-observation",
            "destroy-requested",
            "request only; completion is not destruction",
        );
        let mut source = String::new();
        if callback_before_return {
            source = self.push(
                "native-hook",
                "destroyed",
                "exact pre-registered native label",
            );
        }
        self.push(
            "native-observation",
            "destroy-request-returned",
            super::assertions::DESTROY_REQUEST_SUCCEEDED,
        );
        if !callback_before_return {
            source = self.push(
                "native-hook",
                "destroyed",
                "exact pre-registered native label",
            );
        }
        if delivered {
            self.push(
                "native-observation",
                "destroyed-delivered",
                "exact native Destroyed observation delivered to shared model",
            );
        }
        source
    }
    fn status_create(&mut self, document: &str, binding: &CloseBinding) {
        self.status(document, binding);
        self.push("native-observation", "creation-reserved", "status");
        self.push("native-observation", "creation-returned", "status");
        self.push("native-observation", "visible", "status");
    }
    fn status_destroy(
        &mut self,
        document: &str,
        binding: &CloseBinding,
        callback_before_return: bool,
    ) {
        self.status(document, binding);
        self.push(
            "native-observation",
            "status-destroy-requested",
            "workspace released; await separate status Destroyed callback",
        );
        if callback_before_return {
            self.push(
                "native-hook",
                "destroyed",
                "exact pre-registered native label",
            );
        }
        self.push(
            "native-observation",
            "status-destroy-request-returned",
            "request result only; not actual status destruction",
        );
        if !callback_before_return {
            self.push(
                "native-hook",
                "destroyed",
                "exact pre-registered native label",
            );
        }
    }
}
fn synthetic(variant: &str, callback_before_return: bool, early_ready: bool) -> Vec<Trace> {
    let predecessor = binding(10);
    let child = binding(20);
    let status = identity(100);
    let mut output = Synthetic::new();
    output.register(&predecessor, None);
    output.push("native-observation", "visible", "workspace");
    output.initialize_and_close(&predecessor);
    let native = variant == "l08-reopen-native";
    let gate = if native {
        "predecessor-native"
    } else {
        "predecessor-frontend"
    };
    if native {
        output.native_sentinel(false);
    }
    output.gate(true, gate);
    output.record("fixture-reopen-injected");
    output.push(
        "native-observation",
        "status-requested",
        "shared model effect; native scheduler or failure transition",
    );
    output.status_create(&status, &predecessor);
    output.accepted(&predecessor);
    output.record("fixture-reopen-injected");
    output.record("fixture-reopen-injected");
    output.record("reopen-coalesced");
    output.status(&status, &predecessor);
    output.push(
        "application-report",
        "status-ready",
        "independent document ready",
    );
    output.accepted(&predecessor);
    output.gate(false, gate);
    if native {
        output.native_complete();
    } else {
        output.native_sentinel(true);
    }
    let source = output.destroy_workspace(callback_before_return, true);
    output.status(&status, &predecessor);
    output.record("status-readonly");
    if variant == "l09-before-create" {
        output.accepted(&predecessor);
        output.gate(true, "before-replacement-registration");
        output.record("fixture-quit-injected");
        output.gate(false, "before-replacement-registration");
        output.record("model-exit-permit-issued");
        output.status_destroy(&status, &predecessor, callback_before_return);
        output.accepted(&predecessor);
        output.record("model-exit-permit-consumed");
    } else {
        output.register(&child, Some(&predecessor));
        output.record("replacement-build-returned-hidden");
        if replacement::incomplete(variant) {
            output.gate(true, "replacement-creation-delivery");
            output.record("creation-delivery-withheld");
            if variant == "l07-completion-loss" {
                output.accepted(&predecessor);
                output.push(
                    "fixture-failpoint",
                    "fixture-reopen-injected",
                    replacement::EXTRA_REOPEN,
                );
                output.bootstrap(&child.document);
            } else {
                output.destroy_workspace(callback_before_return, false);
            }
            output.record("replacement-ownership-retained");
        } else {
            if early_ready {
                output.record("replacement-ready-observed");
            }
            output.record("replacement-created-delivered");
            if !early_ready {
                output.record("replacement-ready-observed");
            }
            output.record("replacement-admitted");
            output.record("replacement-show-requested");
            output.record("replacement-visible");
            output.record("replacement-shown-delivered");
            if variant == "l06-old-incarnation-replay" {
                output.accepted(&predecessor);
                output.push(
                    "fixture-failpoint",
                    "old-destruction-replayed",
                    &serde_json::to_string(&ReplayDetail {
                        source_sequence: source,
                    })
                    .unwrap(),
                );
                output.bootstrap(&child.document);
                output.record("old-destruction-rejected");
            }
            output.status_destroy(&status, &predecessor, callback_before_return);
            output.bootstrap(&child.document);
            output.record("replacement-start-granted");
            output.initialize_and_close(&child);
            output.native_sentinel(true);
            output.destroy_workspace(callback_before_return, true);
        }
    }
    output.trace
}
#[test]
fn six_case_synthetic_proofs_allow_both_actual_callback_orders_and_early_readiness() {
    for variant in replacement::CASES {
        for callback_before_return in [false, true] {
            for early_ready in [false, true] {
                let trace = synthetic(variant, callback_before_return, early_ready);
                assert_eq!(validate_case(variant, &trace), Ok(()), "{variant}");
                let proofs = case_proofs(variant, &trace).unwrap();
                assert_eq!(proofs.len(), replacement::required(variant).len());
                for (name, _) in proofs {
                    let entries: Vec<_> = trace.iter().collect();
                    assert!(validate_assertion(variant, name, &entries).is_ok());
                }
            }
        }
    }
}
#[test]
fn every_required_raw_record_is_independent_of_assertion_flags() {
    for variant in replacement::CASES {
        let trace = synthetic(variant, true, false);
        for (index, entry) in trace.iter().enumerate() {
            if matches!(
                entry.kind.as_str(),
                "focus-changed" | "workspace-ready" | "generated-text-hash" | "visible"
            ) {
                continue;
            }
            let mut changed = trace.clone();
            changed[index].origin = "operator-action";
            // All contract records have closed source identities. Unchecked generic diagnostics are excluded.
            if replacement::RECORDS
                .iter()
                .any(|(kind, _, _)| entry.kind == *kind)
                || matches!(
                    entry.kind.as_str(),
                    "workspace-registered"
                        | "workspace-close-bound"
                        | "replacement-gate-held"
                        | "replacement-gate-released"
                        | "old-destruction-replayed"
                        | "destroyed"
                        | "status-destroy-requested"
                        | "status-destroy-request-returned"
                        | "creation-returned"
                        | "creation-reserved"
                        | "status-ready"
                        | "consumer-complete"
                        | "provider-complete"
                        | "hidden"
                        | "native-sentinel-complete"
                        | "native-sentinel-started"
                        | "native-sentinel-joined"
                        | "destroy-requested"
                        | "destroy-request-returned"
                        | "close-veto"
                        | "visible-decision"
                        | "accepted-fenced-generation"
                        | "destroyed-delivered"
                        | "status-requested"
                )
            {
                assert!(
                    validate_case(variant, &changed).is_err(),
                    "{variant}: forged {}",
                    entry.kind
                );
            }
        }
    }
}
#[test]
fn canonical_bindings_replay_sources_and_candidate_stages_are_not_diagnostics() {
    for variant in replacement::CASES {
        let trace = synthetic(variant, false, false);
        for (index, entry) in trace.iter().enumerate() {
            if replacement::RECORDS
                .iter()
                .any(|(kind, _, _)| entry.kind == *kind)
                || matches!(
                    entry.kind.as_str(),
                    "workspace-registered"
                        | "workspace-close-bound"
                        | "old-destruction-replayed"
                        | "replacement-gate-held"
                        | "replacement-gate-released"
                )
            {
                let mut changed = trace.clone();
                changed[index].detail.push(' ');
                assert!(
                    validate_case(variant, &changed).is_err(),
                    "{variant}: altered {} detail",
                    entry.kind
                );
                let mut foreign = trace.clone();
                foreign[index].document = identity(999);
                assert!(
                    validate_case(variant, &foreign).is_err(),
                    "{variant}: foreign {}",
                    entry.kind
                );
            }
        }
        let mut duplicated = trace.clone();
        duplicated.push(trace.last().unwrap().clone());
        assert!(validate_case(variant, &duplicated).is_err());
        assert!(reject_additions(&trace).is_err());
    }
}
#[test]
fn new_wire_operations_never_encode_native_facts_or_gate_releases() {
    fn request(operation: &str) -> String {
        format!("{{\"document\":\"{}\",\"generation\":\"0\",\"attempt\":null,\"operation\":{operation}}}", identity(1))
    }
    assert!(super::wire::parse(&request("{\"kind\":\"replacement-ready\"}")).is_ok());
    for kind in [
        "replacement-start",
        "replacement-status",
        "reopen",
        "quit",
        "created",
        "admitted",
        "shown",
        "replacement-gate-released",
        "destroyed",
    ] {
        assert!(super::wire::parse(&request(&format!("{{\"kind\":\"{kind}\"}}"))).is_err());
    }
    assert!(super::wire::parse(&request(
        "{\"kind\":\"replacement-ready\",\"release\":true}"
    ))
    .is_err());
}

#[test]
fn native_metadata_matches_exact_six_case_dispositions_and_nonmanual_contract() {
    for variant in replacement::CASES {
        assert!(super::IMPLEMENTED.contains(variant));
        assert!(!super::manual(variant));
        assert_eq!(
            super::implemented_disposition(variant),
            Some(if replacement::incomplete(variant) {
                "expected-incomplete"
            } else {
                "graceful"
            })
        );
    }
}

fn resequence(trace: &mut [Trace]) {
    for (index, entry) in trace.iter_mut().enumerate() {
        entry.sequence = (index + 1).to_string();
        entry.elapsed_ms = entry.sequence.clone();
    }
}
#[test]
fn admission_show_starts_and_generation_one_cannot_move_before_their_barriers() {
    let variant = "l08-reopen-frontend";
    let trace = synthetic(variant, false, false);
    for (earlier, later) in [
        ("replacement-created-delivered", "replacement-admitted"),
        ("replacement-ready-observed", "replacement-admitted"),
        ("replacement-admitted", "replacement-show-requested"),
        ("replacement-visible", "replacement-shown-delivered"),
        ("replacement-shown-delivered", "replacement-start-granted"),
        ("status-destroy-requested", "replacement-start-granted"),
    ] {
        let mut changed = trace.clone();
        let first = changed
            .iter()
            .position(|entry| entry.kind == earlier)
            .unwrap();
        let second = changed
            .iter()
            .position(|entry| entry.kind == later)
            .unwrap();
        changed.swap(first, second);
        resequence(&mut changed);
        assert!(
            validate_case(variant, &changed).is_err(),
            "{later} before {earlier}"
        );
    }
    for kind in [
        "replacement-admitted",
        "replacement-show-requested",
        "replacement-start-granted",
        "workspace-close-bound",
    ] {
        let mut changed = trace.clone();
        let index = changed
            .iter()
            .rposition(|entry| entry.kind == kind)
            .unwrap();
        changed[index].attempt = Some(identity(900));
        assert!(
            validate_case(variant, &changed).is_err(),
            "foreign attempt on {kind}"
        );
    }
}
#[test]
fn second_status_lifetime_requires_first_actual_destruction_and_its_own_binding() {
    let variant = "l08-reopen-frontend";
    let child = binding(20);
    let mut trace = synthetic(variant, false, false);
    let at = trace
        .iter()
        .position(|entry| entry.kind == "destroy-requested" && entry.document == child.document)
        .unwrap();
    let second_document = identity(101);
    let mut second = Synthetic::new();
    second.accepted(&child);
    second.push(
        "native-observation",
        "status-requested",
        "shared model effect; native scheduler or failure transition",
    );
    second.status_create(&second_document, &child);
    second.push(
        "application-report",
        "status-ready",
        "independent document ready",
    );
    trace.splice(at..at, second.trace);
    let mut retired = Synthetic::new();
    retired.status_destroy(&second_document, &child, true);
    trace.extend(retired.trace);
    resequence(&mut trace);
    assert!(validate_case(variant, &trace).is_ok());
    let mut foreign = trace.clone();
    for entry in foreign
        .iter_mut()
        .filter(|entry| entry.document == second_document)
    {
        entry.attempt = Some(binding(10).attempt.clone());
    }
    assert!(validate_case(variant, &foreign).is_err());
    let mut overlapping = trace.clone();
    let first_destroyed = overlapping
        .iter()
        .position(|entry| entry.kind == "destroyed" && entry.document == identity(100))
        .unwrap();
    let second_reserved = overlapping
        .iter()
        .position(|entry| entry.kind == "creation-reserved" && entry.document == second_document)
        .unwrap();
    overlapping.swap(first_destroyed, second_reserved);
    resequence(&mut overlapping);
    assert!(validate_case(variant, &overlapping).is_err());
}
#[test]
fn terminal_validation_rechecks_raw_proofs_and_keeps_negative_disposition_incomplete() {
    for variant in replacement::CASES {
        let directory = tempfile::tempdir().unwrap();
        let parent = std::fs::canonicalize(directory.path()).unwrap();
        let run_id = "a".repeat(32);
        std::fs::write(
            parent.join(crate::owned::MARKER),
            format!("{{\"schema\":1,\"runId\":\"{run_id}\"}}"),
        )
        .unwrap();
        let owned = crate::owned::OwnedParent::validate(parent, run_id, false).unwrap();
        let mut recorder = super::report::Recorder::new(&owned, variant);
        recorder.report.trace = synthetic(variant, true, true);
        for entry in &mut recorder.report.trace {
            entry.elapsed_ms = "0".into();
        }
        recorder.prove_case().unwrap();
        let mut forged = super::report::Recorder::new(&owned, variant);
        forged.report.trace = recorder.report.trace.clone();
        forged.report.assertions = recorder.report.assertions.clone();
        let index = forged
            .report
            .trace
            .iter()
            .position(|entry| entry.kind == "destroyed")
            .unwrap();
        forged.report.trace[index].origin = "application-report";
        let disposition = if replacement::incomplete(variant) {
            "expected-incomplete"
        } else {
            "graceful"
        };
        assert!(forged.finish(&owned, disposition, None).is_err());
        assert!(!owned.parent.join("report.json").exists());
        let last = recorder
            .report
            .trace
            .iter()
            .rfind(|entry| entry.kind == "accepted-fenced-generation")
            .unwrap()
            .clone();
        recorder
            .finish_terminal(
                &owned,
                disposition,
                &last.document,
                last.attempt,
                super::wire::decimal(&last.generation).unwrap(),
            )
            .unwrap();
        assert!(recorder.is_closed());
        assert_eq!(
            recorder.report.graceful_cleanup_complete,
            !replacement::incomplete(variant)
        );
        assert!(!recorder.report.qualification);
        assert!(recorder.finish(&owned, disposition, None).is_err());
    }
}

#[test]
fn negative_creation_rejects_bound_generic_visibility_and_visible_decisions() {
    for variant in ["l07-completion-loss", "l07-destroy-during-create"] {
        for kind in ["visible", "visible-decision"] {
            let mut trace = synthetic(variant, false, false);
            let candidate = binding(20);
            let at = trace
                .iter()
                .position(|entry| entry.kind == "replacement-ownership-retained")
                .unwrap();
            trace.insert(
                at,
                Trace {
                    sequence: "1".into(),
                    elapsed_ms: "0".into(),
                    origin: "native-observation",
                    kind: kind.into(),
                    document: candidate.document,
                    attempt: None,
                    generation: "0".into(),
                    detail: if kind == "visible" {
                        "workspace"
                    } else {
                        "same registered workspace visible; no cleanup or destruction requested"
                    }
                    .into(),
                },
            );
            resequence(&mut trace);
            assert!(
                validate_case(variant, &trace).is_err(),
                "{variant}: unexpected {kind}"
            );
        }
    }
}

#[test]
fn fresh_status_ready_after_child_cleanup_still_precedes_status_retirement() {
    let variant = "l08-reopen-frontend";
    let child = binding(20);
    let second_document = identity(101);
    let mut trace = synthetic(variant, false, false);
    let at = trace
        .iter()
        .position(|entry| entry.kind == "destroy-requested" && entry.document == child.document)
        .unwrap();
    let mut second = Synthetic::new();
    second.accepted(&child);
    second.push(
        "native-observation",
        "status-requested",
        "shared model effect; native scheduler or failure transition",
    );
    second.status_create(&second_document, &child);
    trace.splice(at..at, second.trace);
    // The fresh status page's Ready arrives only after the child's final actual
    // destruction has been delivered. Its native registration stays usable.
    let mut late = Synthetic::new();
    late.status(&second_document, &child);
    late.push(
        "application-report",
        "status-ready",
        "independent document ready",
    );
    late.status_destroy(&second_document, &child, true);
    trace.extend(late.trace);
    resequence(&mut trace);
    assert_eq!(validate_case(variant, &trace), Ok(()));
    let ready = trace
        .iter()
        .position(|entry| entry.kind == "status-ready" && entry.document == second_document)
        .unwrap();
    let requested = trace
        .iter()
        .position(|entry| {
            entry.kind == "status-destroy-requested" && entry.document == second_document
        })
        .unwrap();
    trace.swap(ready, requested);
    resequence(&mut trace);
    assert!(validate_case(variant, &trace).is_err());
}
