//! Codec mutation inputs only. These records are never emitted as native
//! observations or successful desktop reports.
use super::*;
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
