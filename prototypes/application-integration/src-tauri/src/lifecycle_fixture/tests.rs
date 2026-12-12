//! Portable checks only. No test here constitutes native hook evidence.
use super::{
    report::{required_assertions, Recorder},
    Arguments, IMPLEMENTED,
};
use crate::owned::{OwnedParent, MARKER};
use std::fs;
fn owned() -> (tempfile::TempDir, OwnedParent) {
    let directory = tempfile::tempdir().unwrap();
    let parent = fs::canonicalize(directory.path()).unwrap();
    let run_id = "a".repeat(32);
    fs::write(
        parent.join(MARKER),
        format!("{{\"schema\":1,\"runId\":\"{run_id}\"}}"),
    )
    .unwrap();
    let owned = OwnedParent::validate(parent, run_id, false).unwrap();
    (directory, owned)
}
// Synthetic validator inputs only. These are never emitted as desktop evidence.
fn new_case_trace(variant: &str) -> Vec<super::report::Trace> {
    use super::assertions::*;
    let workspace = "a".repeat(32);
    let status = "b".repeat(32);
    let mut entries: Vec<(&str, &str, &str, u64, String)> = vec![
        ("native-hook", "close-veto", workspace.as_str(), 0, "prevent_close called synchronously".into()),
        ("native-observation", "visible-decision", workspace.as_str(), 1, "same registered workspace visible; no cleanup or destruction requested".into()),
        ("application-report", "accepted-fenced-generation", workspace.as_str(), 2, "application reports closed textarea mutation gate; exact tuple accepted by shared model".into()),
        ("native-observation", "hidden", workspace.as_str(), 3, "native is_visible false after hide".into()),
    ];
    let completed_at = if variant == "l02-lost-reply" {
        let state = super::wire::CloseState {
            outcome: super::wire::Outcome::Accepted,
            accepted_generation: Some("1".into()),
            host: super::wire::BarrierState::Pending,
            drain: super::wire::BarrierState::NotRequested,
            destroyed: false,
        };
        let detail = serde_json::to_string(&state).unwrap();
        entries.extend([
            (
                "fixture-failpoint",
                "cleanup-delivery-held",
                workspace.as_str(),
                4,
                CLEANUP_HELD.into(),
            ),
            (
                "fixture-failpoint",
                "accept-reply-withheld",
                workspace.as_str(),
                5,
                REPLY_WITHHELD.into(),
            ),
            (
                "native-observation",
                "close-status-read",
                workspace.as_str(),
                6,
                detail.clone(),
            ),
            (
                "native-observation",
                "duplicate-accept-no-effects",
                workspace.as_str(),
                7,
                DUPLICATE_ACCEPT.into(),
            ),
            (
                "native-observation",
                "late-cancel-refused",
                workspace.as_str(),
                8,
                LATE_CANCEL.into(),
            ),
            (
                "native-observation",
                "close-status-read",
                workspace.as_str(),
                9,
                detail,
            ),
            (
                "application-report",
                "close-recovery-observed",
                workspace.as_str(),
                10,
                RECOVERY_FENCED.into(),
            ),
            (
                "fixture-failpoint",
                "cleanup-delivery-released",
                workspace.as_str(),
                11,
                CLEANUP_RELEASED.into(),
            ),
        ]);
        12
    } else {
        entries.extend([
            (
                "native-observation",
                "hidden-ipc-scheduled",
                workspace.as_str(),
                4,
                IPC_SCHEDULED.into(),
            ),
            (
                "native-observation",
                "status-requested",
                workspace.as_str(),
                5_002,
                "shared model effect; native scheduler or failure transition".into(),
            ),
            (
                "native-observation",
                "creation-reserved",
                status.as_str(),
                5_003,
                "status".into(),
            ),
            (
                "native-observation",
                "creation-returned",
                status.as_str(),
                5_004,
                "status".into(),
            ),
            (
                "native-observation",
                "visible",
                status.as_str(),
                5_005,
                "status".into(),
            ),
            (
                "application-report",
                "status-ready",
                status.as_str(),
                5_006,
                "independent document ready".into(),
            ),
            (
                "native-observation",
                "hidden-ipc-completion-sent",
                workspace.as_str(),
                60_003,
                IPC_SENT.into(),
            ),
            (
                "application-report",
                "hidden-timer-observed",
                workspace.as_str(),
                60_004,
                TIMER_OBSERVED.into(),
            ),
            (
                "application-report",
                "hidden-ipc-observed",
                workspace.as_str(),
                60_005,
                IPC_OBSERVED.into(),
            ),
        ]);
        if variant == "l04-other-application" {
            entries.push((
                "native-observation",
                "hidden-probes-ready-sent",
                status.as_str(),
                60_005,
                PROBES_READY.into(),
            ));
            entries.push((
                "application-report",
                "operator-switched-application",
                status.as_str(),
                60_006,
                OPERATOR_SWITCHED.into(),
            ));
        }
        entries.push((
            "native-observation",
            "hidden-check-released",
            workspace.as_str(),
            60_007,
            HIDDEN_RELEASED.into(),
        ));
        60_008
    };
    entries.extend([
        (
            "application-report",
            "consumer-complete",
            workspace.as_str(),
            completed_at,
            "awaited synthetic consumer callback".into(),
        ),
        (
            "application-report",
            "provider-complete",
            workspace.as_str(),
            completed_at + 1,
            "awaited synthetic provider callback".into(),
        ),
        (
            "native-observation",
            "native-sentinel-started",
            workspace.as_str(),
            completed_at + 2,
            "separate owned asynchronous task; no registry involved".into(),
        ),
        (
            "native-observation",
            "native-sentinel-joined",
            workspace.as_str(),
            completed_at + 3,
            "owned asynchronous sentinel task joined; completion delivery may still be held".into(),
        ),
        (
            "native-observation",
            "native-sentinel-complete",
            workspace.as_str(),
            completed_at + 4,
            "owned asynchronous task joined; not registry drain".into(),
        ),
        (
            "native-observation",
            "destroy-requested",
            workspace.as_str(),
            completed_at + 5,
            "request only; completion is not destruction".into(),
        ),
        (
            "native-observation",
            "destroy-request-returned",
            workspace.as_str(),
            completed_at + 6,
            DESTROY_REQUEST_SUCCEEDED.into(),
        ),
        (
            "native-hook",
            "destroyed",
            workspace.as_str(),
            completed_at + 7,
            "exact pre-registered native label".into(),
        ),
        (
            "native-observation",
            "destroyed-delivered",
            workspace.as_str(),
            completed_at + 8,
            "exact native Destroyed observation delivered to shared model".into(),
        ),
    ]);
    if variant != "l02-lost-reply" {
        entries.extend([
            (
                "native-observation",
                "status-destroy-requested",
                status.as_str(),
                completed_at + 9,
                "workspace released; await separate status Destroyed callback".into(),
            ),
            (
                "native-observation",
                "status-destroy-request-returned",
                status.as_str(),
                completed_at + 10,
                "request result only; not actual status destruction".into(),
            ),
            (
                "native-hook",
                "destroyed",
                status.as_str(),
                completed_at + 11,
                "exact pre-registered native label".into(),
            ),
        ]);
    }
    entries
        .into_iter()
        .enumerate()
        .map(
            |(index, (origin, kind, document, elapsed, detail))| super::report::Trace {
                sequence: (index + 1).to_string(),
                elapsed_ms: elapsed.to_string(),
                origin,
                kind: kind.into(),
                document: document.into(),
                attempt: Some("c".repeat(32)),
                generation: "1".into(),
                detail,
            },
        )
        .collect()
}
fn arguments(owned: &OwnedParent, variant: &str) -> Vec<String> {
    vec![
        "--lifecycle-variant".into(),
        variant.into(),
        "--parent".into(),
        owned.parent.to_str().unwrap().into(),
        "--run-id".into(),
        owned.run_id.clone(),
    ]
}
#[test]
fn exclusive_selection_validates_ownership_without_registry_creation() {
    let (_directory, owned) = owned();
    for variant in IMPLEMENTED {
        assert_eq!(
            Arguments::parse(arguments(&owned, variant))
                .unwrap()
                .variant,
            *variant
        );
    }
    for extra in [
        vec!["--inspect-ownership"],
        vec!["--enablement=normal"],
        vec!["--shutdown-scenario", "slow"],
        vec!["--parent", "/tmp"],
        vec!["--lifecycle-variant", "l03-fast"],
    ] {
        let mut mixed = arguments(&owned, "l03-fast");
        mixed.extend(extra.into_iter().map(str::to_owned));
        assert!(Arguments::parse(mixed).is_err());
    }
    for invalid in [
        "L01-cancel",
        "l00-cancel",
        "l13-future",
        "l01-",
        "l01-../escape",
        "l01-cancel\n",
        "l01-cancel-unknown",
        "l02-future",
        "l11-navigation",
    ] {
        assert!(Arguments::parse(arguments(&owned, invalid)).is_err());
    }
    assert!(!owned.root().exists());
    fs::remove_file(owned.parent.join(MARKER)).unwrap();
    assert!(Arguments::parse(arguments(&owned, "l03-fast")).is_err());
}
#[test]
fn catalogued_unimplemented_variant_closes_not_run_report_and_returns_error_without_windows() {
    let (_directory, owned) = owned();
    let selected = Arguments::parse(arguments(&owned, "l11-reload-before-attach")).unwrap();
    assert!(!IMPLEMENTED.contains(&selected.variant.as_str()));
    let result = super::finish_not_run(&selected);
    assert!(result.is_err());
    let encoded: serde_json::Value =
        serde_json::from_slice(&fs::read(owned.parent.join("report.json")).unwrap()).unwrap();
    assert_eq!(encoded["status"], "not-run");
    assert_eq!(encoded["termination"], "not-run");
    assert_eq!(encoded["gracefulCleanupComplete"], false);
    assert_eq!(encoded["error"], serde_json::Value::Null);
    assert!(encoded["trace"].as_array().unwrap().is_empty());
    assert!(encoded["assertions"].as_array().unwrap().is_empty());
    assert_eq!(encoded["schema"], "writers-ide.bundled-lifecycle/1");
    assert_eq!(encoded["registryUsed"], false);
    assert_eq!(encoded["realHostCleanup"], false);
    assert_eq!(encoded["qualification"], false);
    assert!(!owned.root().exists());
}
#[test]
fn missing_undefined_and_forged_assertions_cannot_finish_successfully() {
    let (_directory, owned) = owned();
    let mut recorder = Recorder::new(&owned, "l03-fast");
    assert!(recorder.finish(&owned, "graceful", None).is_err());
    assert!(recorder
        .assert("synchronous-close-veto", vec!["999".into()])
        .is_err());
    assert!(recorder
        .assert("synchronous-close-veto", Vec::new())
        .is_err());
    let ordinal = recorder
        .trace(
            "fixture-failpoint",
            "portable-test-only",
            &"b".repeat(32),
            None,
            0,
            "not a native callback",
        )
        .unwrap();
    assert!(recorder.assert("undefined", vec![ordinal.clone()]).is_err());
    // Pure tests never certify an actual native callback.
    assert!(recorder
        .assert("synchronous-close-veto", vec![ordinal.clone()])
        .is_err());
    assert!(recorder
        .assert("synchronous-close-veto", vec![ordinal])
        .is_err());
    recorder
        .finish(&owned, "failed", Some("portable expected failure".into()))
        .unwrap();
    assert_eq!(recorder.report.status, "failed");
    assert!(!recorder.report.graceful_cleanup_complete);
    assert!(recorder
        .trace(
            "fixture-failpoint",
            "late",
            &"b".repeat(32),
            None,
            0,
            "closed"
        )
        .is_err());
}
#[test]
fn trace_bounds_preserve_final_failure_space_and_canonical_ordinals() {
    let (_directory, owned) = owned();
    let mut recorder = Recorder::new(&owned, "l06-front");
    assert!(recorder
        .trace(
            "fixture-failpoint",
            "oversize",
            &"b".repeat(32),
            None,
            0,
            &"x".repeat(2048)
        )
        .is_err());
    assert!(recorder.report.trace.is_empty());
    let mut overflow = false;
    for index in 1..=513 {
        let result = recorder.trace(
            "fixture-failpoint",
            "portable-only",
            &"b".repeat(32),
            None,
            0,
            &"x".repeat(1000),
        );
        match result {
            Ok(ordinal) => assert_eq!(ordinal, index.to_string()),
            Err(_) => {
                overflow = true;
                break;
            }
        }
    }
    assert!(overflow);
    recorder
        .finish(&owned, "failed", Some("trace overflow".into()))
        .unwrap();
    assert!(
        fs::metadata(owned.parent.join("report.json"))
            .unwrap()
            .len()
            <= 256 * 1024
    );
}
#[test]
fn native_selection_and_smoke_metadata_match_actual_frozen_catalog() {
    let (_directory, owned) = owned();
    let catalog = super::catalog::load().unwrap();
    assert_eq!(catalog.schema, "writers-ide.bundled-lifecycle-catalog/1");
    assert_eq!(catalog.variants.len(), 47);
    let implemented: Vec<&str> = catalog
        .variants
        .iter()
        .filter(|case| case.implemented)
        .map(|case| case.id.as_str())
        .collect();
    assert_eq!(implemented.as_slice(), IMPLEMENTED);
    for case in &catalog.variants {
        let selected = Arguments::parse(arguments(&owned, &case.id)).unwrap();
        assert_eq!(selected.variant, case.id);
        assert_eq!(IMPLEMENTED.contains(&case.id.as_str()), case.implemented);
        assert!(!case.assertions.is_empty());
        assert!(!case.platforms.is_empty());
        assert_eq!(case.family.to_ascii_lowercase(), case.id[..3]);
        if case.implemented {
            let assertions: Vec<&str> = case.assertions.iter().map(String::as_str).collect();
            assert_eq!(required_assertions(&case.id), assertions.as_slice());
            assert_eq!(super::manual(&case.id), case.manual);
            assert_eq!(
                super::implemented_disposition(&case.id),
                Some(case.expected_disposition.as_str())
            );
        } else {
            assert_eq!(super::implemented_disposition(&case.id), None);
            assert!(required_assertions(&case.id).is_empty());
        }
    }
    assert!(!owned.root().exists());
}
#[test]
fn terminal_marker_and_report_close_share_one_evidence_lock() {
    let (_directory, owned) = owned();
    let mut recorder = Recorder::new(&owned, "l03-fast");
    // Synthetic assertion state isolates finalization from the desktop proof builders.
    for assertion in &mut recorder.report.assertions {
        assertion.passed = true;
    }
    let evidence = std::sync::Mutex::new(recorder);
    {
        let mut recorder = evidence.lock().unwrap();
        recorder
            .trace(
                "native-hook",
                "exit-veto",
                &"b".repeat(32),
                None,
                1,
                "before finalization",
            )
            .unwrap();
        recorder
            .finish_terminal(&owned, "graceful", &"b".repeat(32), None, 1)
            .unwrap();
    }
    let mut recorder = evidence.lock().unwrap();
    assert!(recorder.is_closed());
    assert!(recorder
        .trace(
            "native-hook",
            "exit-veto",
            &"b".repeat(32),
            None,
            1,
            "after finalization"
        )
        .is_err());
    let encoded: serde_json::Value =
        serde_json::from_slice(&fs::read(owned.parent.join("report.json")).unwrap()).unwrap();
    let trace = encoded["trace"].as_array().unwrap();
    assert_eq!(trace.len(), 2);
    assert_eq!(trace[0]["kind"], "exit-veto");
    assert_eq!(trace[1]["kind"], "test-termination-permit");
    assert_eq!(recorder.report.trace.len(), 2);
}
#[test]
fn every_smoke_variant_has_a_closed_nonempty_assertion_set() {
    for variant in IMPLEMENTED {
        let names = required_assertions(variant);
        assert!(!names.is_empty());
        let unique: std::collections::BTreeSet<_> = names.iter().collect();
        assert_eq!(names.len(), unique.len());
    }
}
#[test]
fn application_evidence_reordering_and_same_document_status_are_rejected() {
    let trace = |sequence: &str, kind: &str, document: &str| super::report::Trace {
        sequence: sequence.into(),
        elapsed_ms: sequence.into(),
        origin: "application-report",
        kind: kind.into(),
        document: document.into(),
        attempt: Some("c".repeat(32)),
        generation: "1".into(),
        detail: "portable validation input only".into(),
    };
    let start = trace("1", "workspace-stall-started", &"a".repeat(32));
    let keep = trace("2", "keep-waiting", &"b".repeat(32));
    let observed = trace("3", "keep-waiting-observed", &"b".repeat(32));
    let end = trace("4", "workspace-stall-finished", &"a".repeat(32));
    let name = "keep-waiting-during-workspace-stall";
    assert!(
        super::assertions::validate("l05-stall", name, &[&start, &keep, &observed, &end]).is_ok()
    );
    assert!(
        super::assertions::validate("l05-stall", name, &[&end, &keep, &observed, &start]).is_err()
    );
    let reversed_keep = trace("5", "keep-waiting", &"b".repeat(32));
    assert!(super::assertions::validate(
        "l05-stall",
        name,
        &[&start, &reversed_keep, &observed, &end]
    )
    .is_err());
    let foreign_status = trace("2", "keep-waiting", &"a".repeat(32));
    assert!(super::assertions::validate(
        "l05-stall",
        name,
        &[&start, &foreign_status, &observed, &end]
    )
    .is_err());
}
#[test]
fn negative_disposition_cannot_be_relabelled_graceful_or_not_run() {
    let (_directory, owned) = owned();
    let mut recorder = Recorder::new(&owned, "l05-pending");
    for disposition in ["graceful", "not-run", "arbitrary"] {
        assert!(recorder.finish(&owned, disposition, None).is_err());
    }
    assert!(!owned.parent.join("report.json").exists());
}
#[test]
fn report_never_replaces_existing_owned_path() {
    let (_directory, owned) = owned();
    fs::write(owned.parent.join("report.json"), b"preserve").unwrap();
    let mut recorder = Recorder::new(&owned, "l02-lost-reply");
    assert!(recorder.finish(&owned, "not-run", None).is_err());
    assert_eq!(
        fs::read(owned.parent.join("report.json")).unwrap(),
        b"preserve"
    );
}
#[test]
fn three_case_proofs_and_independent_validation_use_raw_bound_observations() {
    for variant in ["l02-lost-reply", "l04-hidden", "l04-other-application"] {
        let (_directory, owned) = owned();
        let mut recorder = Recorder::new(&owned, variant);
        recorder.report.trace = new_case_trace(variant);
        assert!(super::assertions::validate_case(variant, &recorder.report.trace).is_ok());
        recorder.prove_case().unwrap();
        assert!(recorder
            .report
            .assertions
            .iter()
            .all(|assertion| assertion.passed));
        // Independent validation still refuses missing raw evidence despite all flags being true.
        recorder.report.trace.retain(|entry| entry.kind != "hidden");
        assert!(recorder.finish(&owned, "graceful", None).is_err());
        assert!(!owned.parent.join("report.json").exists());
    }
}
#[test]
fn recovery_projection_rejects_unknown_missing_duplicate_noncanonical_and_changed_fields() {
    let trace = new_case_trace("l02-lost-reply");
    let read = trace
        .iter()
        .find(|entry| entry.kind == "close-status-read")
        .unwrap();
    for detail in [
        read.detail
            .replace("\"destroyed\":false", "\"destroyed\":true"),
        read.detail
            .replace("\"host\":\"pending\"", "\"host\":\"complete\""),
        read.detail.replace(
            "\"acceptedGeneration\":\"1\"",
            "\"acceptedGeneration\":null",
        ),
        read.detail.replace(
            "\"acceptedGeneration\":\"1\"",
            "\"acceptedGeneration\":\"2\"",
        ),
        read.detail.replace("\"acceptedGeneration\":\"1\",", ""),
        read.detail.replace(
            "\"destroyed\":false",
            "\"destroyed\":false,\"destroyed\":false",
        ),
        read.detail.replace(
            "\"destroyed\":false",
            "\"destroyed\":false,\"nativeProof\":true",
        ),
        format!(" {}", read.detail),
    ] {
        let mut invalid = trace.clone();
        invalid
            .iter_mut()
            .find(|entry| entry.kind == "close-status-read")
            .unwrap()
            .detail = detail;
        assert!(super::assertions::validate_case("l02-lost-reply", &invalid).is_err());
    }
}
#[test]
fn missing_forged_duplicate_stale_or_reordered_new_observations_cannot_pass() {
    for variant in ["l02-lost-reply", "l04-hidden", "l04-other-application"] {
        let trace = new_case_trace(variant);
        let kinds: &[&str] = if variant == "l02-lost-reply" {
            &[
                "cleanup-delivery-held",
                "accept-reply-withheld",
                "duplicate-accept-no-effects",
                "late-cancel-refused",
                "close-recovery-observed",
                "cleanup-delivery-released",
            ]
        } else {
            &[
                "hidden-ipc-scheduled",
                "hidden-ipc-completion-sent",
                "hidden-timer-observed",
                "hidden-ipc-observed",
                "hidden-check-released",
                "status-ready",
            ]
        };
        for kind in kinds {
            let index = trace.iter().position(|entry| entry.kind == *kind).unwrap();
            let mut missing = trace.clone();
            missing.remove(index);
            for (index, entry) in missing.iter_mut().enumerate() {
                entry.sequence = (index + 1).to_string();
            }
            assert!(
                super::assertions::validate_case(variant, &missing).is_err(),
                "missing {variant} {kind}"
            );
            let mut duplicate = trace.clone();
            duplicate.push(trace[index].clone());
            let last = duplicate.len();
            duplicate.last_mut().unwrap().sequence = last.to_string();
            duplicate.last_mut().unwrap().elapsed_ms = trace.last().unwrap().elapsed_ms.clone();
            assert!(
                super::assertions::validate_case(variant, &duplicate).is_err(),
                "duplicate {kind}"
            );
            let mut forged = trace.clone();
            forged[index].origin = if trace[index].origin == "fixture-failpoint" {
                "native-observation"
            } else {
                "fixture-failpoint"
            };
            assert!(
                super::assertions::validate_case(variant, &forged).is_err(),
                "forged {kind}"
            );
            for field in ["document", "generation", "attempt"] {
                let mut stale = trace.clone();
                match field {
                    "document" => stale[index].document = "f".repeat(32),
                    "generation" => stale[index].generation = "2".into(),
                    _ => stale[index].attempt = Some("e".repeat(32)),
                }
                assert!(
                    super::assertions::validate_case(variant, &stale).is_err(),
                    "stale {kind} {field}"
                );
            }
            let mut reordered = trace.clone();
            reordered[index].sequence = "0".into();
            assert!(
                super::assertions::validate_case(variant, &reordered).is_err(),
                "reordered {kind}"
            );
        }
    }
}
#[test]
fn hidden_probes_require_sixty_seconds_and_status_requires_five_seconds() {
    for variant in ["l04-hidden", "l04-other-application"] {
        let trace = new_case_trace(variant);
        for kind in [
            "hidden-ipc-completion-sent",
            "hidden-timer-observed",
            "hidden-ipc-observed",
            "hidden-check-released",
        ] {
            let mut early = trace.clone();
            early
                .iter_mut()
                .find(|entry| entry.kind == kind)
                .unwrap()
                .elapsed_ms = "60002".into();
            assert!(
                super::assertions::validate_case(variant, &early).is_err(),
                "early {kind}"
            );
        }
        let mut early = trace.clone();
        early
            .iter_mut()
            .find(|entry| entry.kind == "status-requested")
            .unwrap()
            .elapsed_ms = "5001".into();
        assert!(super::assertions::validate_case(variant, &early).is_err());
        // Either frontend continuation may report first, after the native IPC event.
        let mut reversed = trace.clone();
        let timer = reversed
            .iter()
            .position(|entry| entry.kind == "hidden-timer-observed")
            .unwrap();
        let ipc = reversed
            .iter()
            .position(|entry| entry.kind == "hidden-ipc-observed")
            .unwrap();
        reversed.swap(timer, ipc);
        reversed[timer].elapsed_ms = "60004".into();
        reversed[ipc].elapsed_ms = "60005".into();
        for (index, entry) in reversed.iter_mut().enumerate() {
            entry.sequence = (index + 1).to_string();
        }
        assert!(super::assertions::validate_case(variant, &reversed).is_ok());
    }
}
#[test]
fn manual_self_report_requires_both_probes_and_no_workspace_wake_is_accepted() {
    let variant = "l04-other-application";
    let trace = new_case_trace(variant);
    for kind in ["hidden-timer-observed", "hidden-ipc-observed"] {
        let mut early = trace.clone();
        let sequence = early
            .iter()
            .find(|entry| entry.kind == kind)
            .unwrap()
            .sequence
            .clone();
        early
            .iter_mut()
            .find(|entry| entry.kind == "operator-switched-application")
            .unwrap()
            .sequence = sequence;
        assert!(super::assertions::validate_case(variant, &early).is_err());
    }
    let mut missing = trace.clone();
    missing.retain(|entry| entry.kind != "operator-switched-application");
    assert!(super::assertions::validate_case(variant, &missing).is_err());
    for kind in ["visible", "script-evaluated", "heartbeat", "workspace-poll"] {
        let mut invalid = trace.clone();
        let mut wake = invalid
            .iter()
            .find(|entry| entry.kind == "hidden-ipc-scheduled")
            .unwrap()
            .clone();
        wake.kind = kind.into();
        invalid.push(wake);
        assert!(super::assertions::validate_case(variant, &invalid).is_err());
    }
}
#[test]
fn manual_readiness_notification_is_bound_one_shot_and_after_both_probes() {
    let variant = "l04-other-application";
    let trace = new_case_trace(variant);
    let notification = trace
        .iter()
        .find(|entry| entry.kind == "hidden-probes-ready-sent")
        .unwrap();
    for field in ["origin", "document", "attempt", "generation", "detail"] {
        let mut invalid = trace.clone();
        let entry = invalid
            .iter_mut()
            .find(|entry| entry.kind == notification.kind)
            .unwrap();
        match field {
            "origin" => entry.origin = "application-report",
            "document" => entry.document = "f".repeat(32),
            "attempt" => entry.attempt = Some("f".repeat(32)),
            "generation" => entry.generation = "9".into(),
            _ => entry.detail = "unverified readiness".into(),
        }
        assert!(super::assertions::validate_case(variant, &invalid).is_err());
    }
    for kind in [
        "hidden-timer-observed",
        "hidden-ipc-observed",
        "status-ready",
    ] {
        let mut early = trace.clone();
        let sequence = trace
            .iter()
            .find(|entry| entry.kind == kind)
            .unwrap()
            .sequence
            .clone();
        early
            .iter_mut()
            .find(|entry| entry.kind == notification.kind)
            .unwrap()
            .sequence = sequence;
        assert!(super::assertions::validate_case(variant, &early).is_err());
    }
    let mut missing = trace.clone();
    missing.retain(|entry| entry.kind != notification.kind);
    assert!(super::assertions::validate_case(variant, &missing).is_err());
    let mut duplicate = trace.clone();
    duplicate.push(notification.clone());
    assert!(super::assertions::validate_case(variant, &duplicate).is_err());
}
#[test]
fn new_closed_operations_cannot_forge_native_evidence_or_accept_extra_payloads() {
    use super::wire;
    let raw = |operation: &str| {
        format!("{{\"document\":\"{}\",\"generation\":\"1\",\"attempt\":\"{}\",\"operation\":{operation}}}", "a".repeat(32), "c".repeat(32))
    };
    for operation in [
        r#"{"kind":"close-status"}"#,
        r#"{"kind":"close-recovery-observed","fenced":true}"#,
        r#"{"kind":"hidden-ipc-start"}"#,
        r#"{"kind":"hidden-probe-observed","probe":"timer"}"#,
        r#"{"kind":"hidden-probe-observed","probe":"ipc"}"#,
        r#"{"kind":"operator-switched-application"}"#,
    ] {
        assert!(wire::parse(&raw(operation)).is_ok());
        let extra = operation.replace('}', ",\"nativeHidden\":true}");
        assert!(wire::parse(&raw(&extra)).is_err());
    }
    for operation in [
        r#"{"kind":"hidden-ipc-complete"}"#,
        r#"{"kind":"hidden-check-released"}"#,
        r#"{"kind":"hidden-probe-observed","probe":"native"}"#,
        r#"{"kind":"close-recovery-observed"}"#,
        r#"{"kind":"hidden-probe-observed","probe":"ipc","probe":"timer"}"#,
    ] {
        assert!(wire::parse(&raw(operation)).is_err());
    }
}
