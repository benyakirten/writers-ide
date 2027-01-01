//! Fixture-only launch selection, diagnostic progress and terminal report syntax. The caller owns
//! document lifetime, phase and comparison with native evidence.
use super::data::authored::{hex, Object};
use super::{Code, Result};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::ffi::OsString;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::plugin_native) enum Trial {
    Idle,
    Active,
    Cancel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::plugin_native) enum Profile {
    Small,
    Diagnostic,
    Manuscript,
}

pub(in crate::plugin_native) fn select(
    args: &[OsString],
) -> std::result::Result<Option<(Trial, Profile)>, &'static str> {
    let measurement = args.iter().any(|arg| {
        let bytes = arg.as_encoded_bytes();
        bytes.starts_with(b"--measure-word-count")
            || bytes.starts_with(b"--diagnose-word-count")
            || bytes.starts_with(b"--measure-manuscript")
            || bytes.starts_with(b"--diagnose-manuscript")
    });
    if !measurement {
        return Ok(None);
    }
    match args {
        [arg] if arg == "--measure-word-count-idle" => Ok(Some((Trial::Idle, Profile::Small))),
        [arg] if arg == "--measure-word-count-active" => Ok(Some((Trial::Active, Profile::Small))),
        [arg] if arg == "--measure-word-count-cancel" => Ok(Some((Trial::Cancel, Profile::Small))),
        [arg] if arg == "--diagnose-word-count-active" => {
            Ok(Some((Trial::Active, Profile::Diagnostic)))
        }
        [arg] if arg == "--measure-manuscript-idle" => Ok(Some((Trial::Idle, Profile::Manuscript))),
        [arg] if arg == "--measure-manuscript-active" => {
            Ok(Some((Trial::Active, Profile::Manuscript)))
        }
        [arg] if arg == "--measure-manuscript-cancel" => {
            Ok(Some((Trial::Cancel, Profile::Manuscript)))
        }
        _ => Err("Expected one fixed word-count or manuscript trial as the sole argument"),
    }
}

// Require objects even inside arrays. Serde structs also accept positional rows.
fn rows<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<T>, D::Error> {
    let entries = Vec::<Object<T>>::deserialize(d)?;
    Ok(entries.into_iter().map(|entry| entry.0).collect())
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Report<T> {
    Success {
        v: u8,
        session: String,
        passed: bool,
        metrics: Object<T>,
    },
    Failure {
        v: u8,
        session: String,
        passed: bool,
        reason: String,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Probe {}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Editor {
    #[serde(deserialize_with = "rows")]
    gestures: Vec<Gesture>,
    #[serde(deserialize_with = "rows")]
    frames: Vec<Frame>,
    focus_changes: u16,
    visibility_changes: u16,
    stale_order: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Gesture {
    accept_us: u64,
    #[serde(
        default,
        deserialize_with = "interval",
        skip_serializing_if = "Option::is_none"
    )]
    first_frame_us: Option<u64>,
    #[serde(
        default,
        deserialize_with = "interval",
        skip_serializing_if = "Option::is_none"
    )]
    frame_gap_us: Option<u64>,
    second_frame_us: u64,
    send_us: u64,
    apply_us: u64,
    focused: bool,
    visible: bool,
    caret: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Frame {
    pass: usize,
    // Explicit null is allowed, omission is not.
    #[serde(deserialize_with = "Option::deserialize")]
    max_gap_us: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Consumer {
    #[serde(deserialize_with = "rows")]
    passes: Vec<Pass>,
    #[serde(deserialize_with = "Option::deserialize")]
    abort_us: Option<u64>,
    #[serde(deserialize_with = "Option::deserialize")]
    reject_us: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Pass {
    pass: usize,
    mode: String,
    reads: u64,
    dispose_us: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    receipt_us: Option<u64>,
}

fn check(valid: bool) -> Result<()> {
    valid.then_some(()).ok_or(Code::InvalidInput)
}

const MAX_US: u64 = 75_000_000;

fn check_rows(len: usize, trial: Trial) -> Result<()> {
    if len > 8 {
        return Err(Code::LimitExceeded);
    }
    match trial {
        Trial::Idle => check(len == 0),
        Trial::Active => check(len >= 6),
        Trial::Cancel => check(len == 2),
    }
}

// V1 omits these fields. Explicit null is not valid under either profile.
fn interval<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<u64>, D::Error> {
    u64::deserialize(d).map(Some)
}

fn editor(metrics: &Editor, trial: Trial, manuscript: bool) -> Result<()> {
    if metrics.gestures.len() > 2 {
        return Err(Code::LimitExceeded);
    }
    let expected = if trial == Trial::Cancel { 1 } else { 2 };
    check(metrics.gestures.len() == expected)?;
    for (gesture, caret) in metrics.gestures.iter().zip([16, 22]) {
        check(gesture.caret == caret)?;
        check(gesture.accept_us <= gesture.second_frame_us && gesture.second_frame_us <= MAX_US)?;
        match (manuscript, gesture.first_frame_us, gesture.frame_gap_us) {
            (false, None, None) => {}
            (true, Some(first), Some(gap)) => {
                check(
                    gesture.accept_us <= first && first <= gesture.second_frame_us && gap <= MAX_US,
                )?;
                check((first + gap).abs_diff(gesture.second_frame_us) <= 1)?;
            }
            _ => return Err(Code::InvalidInput),
        }
        check(gesture.send_us <= gesture.apply_us && gesture.apply_us <= MAX_US)?;
    }
    check_rows(metrics.frames.len(), trial)?;
    for (index, frame) in metrics.frames.iter().enumerate() {
        check(frame.pass == index + 1 && frame.max_gap_us.is_none_or(|us| us <= MAX_US))?;
    }
    match metrics.stale_order.as_str() {
        "none" => Ok(()),
        "beforeApply" | "afterApply" => check(trial != Trial::Idle),
        _ => Err(Code::InvalidInput),
    }
}

fn consumer(metrics: &Consumer, trial: Trial) -> Result<()> {
    check_rows(metrics.passes.len(), trial)?;
    for (index, row) in metrics.passes.iter().enumerate() {
        check(row.pass == index + 1 && matches!(row.mode.as_str(), "live" | "recorded"))?;
        check(row.reads <= 100 && row.dispose_us <= MAX_US)?;
        match row.receipt_us {
            Some(us) => check(row.dispose_us <= us && us <= MAX_US)?,
            None => check(trial == Trial::Cancel && row.pass == 2 && row.mode == "recorded")?,
        }
    }
    for us in [metrics.abort_us, metrics.reject_us].into_iter().flatten() {
        check(trial == Trial::Cancel && us <= MAX_US)?;
    }
    Ok(())
}

fn decode<T: serde::de::DeserializeOwned + Serialize>(
    raw: &str,
    session: &str,
    trial: Trial,
    validate: impl FnOnce(&T, Trial) -> Result<()>,
) -> Result<Option<Value>> {
    let report: Report<T> = serde_json::from_str(raw).map_err(|_| Code::InvalidInput)?;
    let (v, supplied, metrics) = match report {
        Report::Success {
            v,
            session,
            passed,
            metrics,
        } => {
            check(passed)?;
            (v, session, Some(metrics.0))
        }
        Report::Failure {
            v,
            session,
            passed,
            reason,
        } => {
            check(
                !passed
                    && matches!(
                        reason.as_str(),
                        "validation" | "timeout" | "transport" | "cleanup"
                    ),
            )?;
            (v, session, None)
        }
    };
    check(v == 1 && hex(&supplied, 32))?;
    if supplied != session {
        return Err(Code::Revoked);
    }
    let Some(metrics) = metrics else {
        return Ok(None);
    };
    validate(&metrics, trial)?;
    serde_json::to_value(metrics)
        .map(Some)
        .map_err(|_| Code::InvalidInput)
}

const REPORT_BYTES: usize = 4096;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProgressEnvelope {
    v: u8,
    session: String,
    progress: Object<Progress>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Progress {
    step: u64,
    phase: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pass: Option<u64>,
    #[serde(deserialize_with = "Option::deserialize")]
    ordinal: Option<u64>,
}

pub(super) fn progress(
    raw: &str,
    session: &str,
    role: &str,
    previous: u64,
) -> Result<Option<Value>> {
    if raw.len() > REPORT_BYTES {
        return Err(Code::LimitExceeded);
    }
    // Inspect keys only for routing. Decode from raw again to catch duplicate fields.
    let envelope: serde_json::Map<String, Value> =
        serde_json::from_str(raw).map_err(|_| Code::InvalidInput)?;
    if !envelope.contains_key("progress") {
        check(envelope.contains_key("passed"))?;
        return Ok(None);
    }
    if raw.len() > 256 {
        return Err(Code::LimitExceeded);
    }
    let Object(message): Object<ProgressEnvelope> =
        serde_json::from_str(raw).map_err(|_| Code::InvalidInput)?;
    check(message.v == 1 && hex(&message.session, 32))?;
    if message.session != session {
        return Err(Code::Revoked);
    }
    let marker = message.progress.0;
    if previous >= 64 || marker.step > 64 {
        return Err(Code::LimitExceeded);
    }
    check(marker.step == previous + 1)?;
    match (role, marker.phase.as_str(), marker.pass, marker.ordinal) {
        ("consumer", "read", Some(1..=8), Some(1..=100))
        | ("consumer", "setup" | "dispose" | "receipt", Some(1..=8), None)
        | ("editor", "checkpoint", Some(1..=8), None)
        | (
            "editor",
            "bind" | "start" | "frame" | "accept" | "apply" | "drained" | "close" | "report",
            None,
            None,
        )
        | ("consumer", "bind" | "hint" | "report", None, None)
        | ("probe", "denials" | "report", None, None) => {}
        _ => return Err(Code::InvalidInput),
    }
    serde_json::to_value(marker)
        .map(Some)
        .map_err(|_| Code::InvalidInput)
}

pub(super) fn report(
    raw: &str,
    session: &str,
    role: &str,
    trial: Trial,
    manuscript: bool,
) -> Result<Option<Value>> {
    if raw.len() > REPORT_BYTES {
        return Err(Code::LimitExceeded);
    }
    check(raw.trim_start().starts_with('{'))?;
    match role {
        "editor" => decode(raw, session, trial, |metrics, trial| {
            editor(metrics, trial, manuscript)
        }),
        "consumer" => decode(raw, session, trial, consumer),
        "probe" => decode::<Probe>(raw, session, trial, |_, _| Ok(())),
        _ => Err(Code::InvalidInput),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use Trial::*;

    const SESSION: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn selects_only_one_exact_measurement_flag() {
        assert_eq!(select(&[]), Ok(None));
        for flag in ["--capture", "--word-count", "unrelated"] {
            assert_eq!(select(&[flag.into()]), Ok(None));
        }
        for (name, trial) in [("idle", Idle), ("active", Active), ("cancel", Cancel)] {
            let large = OsString::from(format!("--measure-manuscript-{name}"));
            assert_eq!(
                select(std::slice::from_ref(&large)),
                Ok(Some((trial, Profile::Manuscript)))
            );
            let flag = OsString::from(format!("--measure-word-count-{name}"));
            assert!(select(&[large.clone(), flag.clone()]).is_err());
            assert!(select(&[large, "extra".into()]).is_err());
            assert_eq!(
                select(std::slice::from_ref(&flag)),
                Ok(Some((trial, Profile::Small)))
            );
            assert_eq!(serde_json::to_value(trial).unwrap(), name);
            assert!(select(&[flag.clone(), flag.clone()]).is_err());
            assert!(select(&["--capture".into(), flag.clone()]).is_err());
            assert!(select(&[flag, "extra".into()]).is_err());
        }
        for suffix in ["", "-", "-other", "-idle=1", "-Active"] {
            assert!(select(&[format!("--measure-word-count{suffix}").into()]).is_err());
            assert!(select(&[format!("--measure-manuscript{suffix}").into()]).is_err());
        }
    }

    #[test]
    fn diagnostics_require_the_sole_active_flag() {
        let flag = OsString::from("--diagnose-word-count-active");
        assert_eq!(
            select(std::slice::from_ref(&flag)),
            Ok(Some((Active, Profile::Diagnostic)))
        );
        for other in [
            "--capture",
            "--word-count",
            "--measure-word-count-active",
            "--diagnose-word-count-active",
            "extra",
        ] {
            assert!(select(&[other.into(), flag.clone()]).is_err());
            assert!(select(&[flag.clone(), other.into()]).is_err());
        }
        for suffix in ["", "-idle", "-cancel", "-Active", "-active=1"] {
            assert!(select(&[format!("--diagnose-word-count{suffix}").into()]).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_suffix_cannot_fall_back_to_ordinary_mode() {
        use std::os::unix::ffi::OsStringExt;
        for prefix in [
            "--measure-manuscript-active",
            "--measure-word-count-active",
            "--diagnose-word-count-active",
        ] {
            let mut bytes = prefix.as_bytes().to_vec();
            bytes.push(0xff);
            assert!(select(&[OsString::from_vec(bytes)]).is_err());
        }
    }

    fn success(metrics: &Value) -> String {
        json!({"v":1,"session":SESSION,"passed":true,"metrics":metrics}).to_string()
    }

    fn report(raw: &str, session: &str, role: &str, trial: Trial) -> Result<Option<Value>> {
        super::report(raw, session, role, trial, false)
    }

    fn parse(metrics: &Value, role: &str, trial: Trial) -> Result<Option<Value>> {
        report(&success(metrics), SESSION, role, trial)
    }

    fn marker(fields: &Value) -> String {
        json!({"v":1,"session":SESSION,"progress":fields}).to_string()
    }

    #[test]
    fn progress_returns_only_role_specific_fields() {
        for (role, phases, pass, ordinal) in [
            (
                "editor",
                "bind start frame accept apply drained close report",
                None,
                None,
            ),
            ("editor", "checkpoint", Some(1), None),
            ("consumer", "bind hint report", None, None),
            ("consumer", "setup dispose receipt", Some(8), None),
            ("consumer", "read", Some(1), Some(1)),
            ("consumer", "read", Some(8), Some(100)),
            ("probe", "denials report", None, None),
        ] {
            for phase in phases.split_whitespace() {
                let fields = json!({"step":1,"phase":phase,"pass":pass,"ordinal":ordinal});
                let raw = marker(&fields);
                assert_eq!(progress(&raw, SESSION, role, 0), Ok(Some(fields.clone())));
                assert_eq!(report(&raw, SESSION, role, Active), Err(Code::InvalidInput));
                for key in ["pass", "ordinal"] {
                    let mut wrong = fields.clone();
                    wrong[key] = if fields[key].is_null() {
                        json!(1)
                    } else {
                        Value::Null
                    };
                    assert_eq!(
                        progress(&marker(&wrong), SESSION, role, 0),
                        Err(Code::InvalidInput)
                    );
                }
            }
        }
    }

    #[test]
    fn progress_checks_session_sequence_and_capacity_without_blocking_reports() {
        let fields = json!({"step":64,"phase":"denials","pass":null,"ordinal":null});
        let raw = marker(&fields);
        let probe = |raw: &str, previous| progress(raw, SESSION, "probe", previous);
        let padded = format!("{raw:256}");
        assert_eq!(probe(&padded, 63), Ok(Some(fields)));
        assert_eq!(probe(&format!("{padded} "), 63), Err(Code::LimitExceeded));
        assert_eq!(probe(&raw, 62), Err(Code::InvalidInput));
        assert_eq!(probe(&raw.replace("64", "1"), 1), Err(Code::InvalidInput));
        assert_eq!(probe(&raw.replace("64", "0"), 0), Err(Code::InvalidInput));
        assert_eq!(
            probe(&raw.replace("64", "65"), 64),
            Err(Code::LimitExceeded)
        );
        assert_eq!(probe(&raw, u64::MAX), Err(Code::LimitExceeded));
        assert_eq!(
            probe(&raw.replace(SESSION, &"a".repeat(32)), 63),
            Err(Code::Revoked)
        );
        let terminal = success(&json!({}));
        assert_eq!(probe(&format!("{terminal:4096}"), 64), Ok(None));
        assert_eq!(
            probe(&format!("{terminal:4097}"), 64),
            Err(Code::LimitExceeded)
        );
        let failure = json!({"v":1,"session":SESSION,"passed":false,"reason":"timeout"});
        assert_eq!(probe(&failure.to_string(), 64), Ok(None));
    }

    #[test]
    fn rejects_malformed_or_foreign_progress_instead_of_falling_through() {
        let fields = json!({"step":1,"phase":"read","pass":1,"ordinal":1});
        let raw = marker(&fields);
        for role in ["editor", "probe", "unknown"] {
            assert_eq!(progress(&raw, SESSION, role, 0), Err(Code::InvalidInput));
        }
        let consumer = |raw: &str| progress(raw, SESSION, "consumer", 0);
        for invalid in [
            raw.replace(SESSION, &SESSION.to_uppercase()),
            raw.replace("\"v\":1", "\"v\":2"),
            raw.replace("\"v\":1", "\"v\":1,\"v\":1"),
            raw.replace("\"step\":1", "\"step\":1,\"step\":1"),
            raw.replace("\"step\":1", "\"step\":18446744073709551616"),
            raw.replace("\"step\":1", "\"step\":1,\"extra\":0"),
            raw.replace("\"v\":1", "\"v\":1,\"passed\":true"),
            raw.replace("\"progress\":", "\"progress\":null,\"progress\":"),
            marker(&json!([1, "read", 1, 1])),
            marker(&Value::Null),
            json!([1, SESSION, fields]).to_string(),
            format!("{raw}{{}}"),
        ] {
            assert_eq!(consumer(&invalid), Err(Code::InvalidInput));
        }
        for key in ["step", "phase", "pass", "ordinal"] {
            let mut missing = fields.clone();
            missing.as_object_mut().unwrap().remove(key);
            assert_eq!(consumer(&marker(&missing)), Err(Code::InvalidInput));
        }
        for (key, value) in [
            ("step", json!(1.5)),
            ("phase", json!("unknown")),
            ("phase", json!("checkpoint")),
            ("pass", json!(0)),
            ("pass", json!(9)),
            ("pass", json!("1")),
            ("ordinal", json!(0)),
            ("ordinal", json!(101)),
            ("ordinal", json!(1.5)),
        ] {
            let mut invalid = fields.clone();
            invalid[key] = value;
            assert_eq!(consumer(&marker(&invalid)), Err(Code::InvalidInput));
        }
    }

    #[test]
    fn enforces_envelope_identity_and_byte_limit() {
        let raw = success(&json!({}));
        let probe = |raw: &str| report(raw, SESSION, "probe", Idle);
        let padded = format!("{raw:4096}");
        assert_eq!(probe(&padded), Ok(Some(json!({}))));
        assert_eq!(probe(&format!("{padded} ")), Err(Code::LimitExceeded));
        assert_eq!(
            probe(&raw.replace(SESSION, &"a".repeat(32))),
            Err(Code::Revoked)
        );
        for invalid in [
            raw.replace(SESSION, &SESSION.to_uppercase()),
            raw.replace(SESSION, "abc"),
            raw.replace("\"v\":1", "\"v\":1,\"v\":1"),
            raw.replace("\"v\":1", "\"v\":2"),
            raw.replace("true", "false"),
            raw.replace("{}", "[]"),
            raw.replace("{}", r#"{"role":"probe"}"#),
            raw.replace("{}", r#"{},"reason":"timeout""#),
            json!([1, SESSION, true, {}]).to_string(),
        ] {
            assert_eq!(probe(&invalid), Err(Code::InvalidInput));
        }
        for role in ["editor", "consumer", "unknown"] {
            assert_eq!(report(&raw, SESSION, role, Idle), Err(Code::InvalidInput));
        }
    }

    #[test]
    fn failures_have_only_a_fixed_reason() {
        let failure = |reason: &str| {
            let raw = json!({"v":1,"session":SESSION,"passed":false,"reason":reason});
            report(&raw.to_string(), SESSION, "consumer", Active)
        };
        for reason in ["validation", "timeout", "transport", "cleanup"] {
            assert_eq!(failure(reason), Ok(None));
        }
        assert_eq!(failure("diagnostic"), Err(Code::InvalidInput));
    }

    fn editor_sample(count: usize) -> Value {
        let frames: Vec<_> = (1..=count)
            .map(|pass| json!({"pass":pass,"maxGapUs":null}))
            .collect();
        let mut gestures = vec![
            json!({"acceptUs":0,"secondFrameUs":0,"sendUs":1,"applyUs":1,
            "focused":false,"visible":true,"caret":16}),
        ];
        if count != 2 {
            let mut second = gestures[0].clone();
            second["caret"] = json!(22);
            gestures.push(second);
        }
        json!({"gestures":gestures,"frames":frames,"focusChanges":65535,
            "visibilityChanges":0,"staleOrder":"none"})
    }

    fn consumer_sample(count: usize) -> Value {
        let passes: Vec<_> = (1..=count)
            .map(|pass| {
                let mode = if pass % 2 == 1 { "live" } else { "recorded" };
                let reads = if pass <= 2 { 100 } else { 1 };
                json!({"pass":pass,"mode":mode,"reads":reads,"disposeUs":1,"receiptUs":MAX_US})
            })
            .collect();
        json!({"passes":passes,"abortUs":null,"rejectUs":null})
    }

    #[test]
    fn returns_only_metrics_including_focus_misses_and_interrupted_reads() {
        for (trial, count) in [(Idle, 0), (Active, 6), (Active, 8), (Cancel, 2)] {
            let editor = editor_sample(count);
            let consumer = consumer_sample(count);
            assert_eq!(parse(&editor, "editor", trial), Ok(Some(editor)));
            assert_eq!(parse(&consumer, "consumer", trial), Ok(Some(consumer)));
        }
        let mut cancelled = consumer_sample(2);
        cancelled["passes"][1]["reads"] = json!(1);
        cancelled["passes"][1]["receiptUs"] = Value::Null;
        cancelled["abortUs"] = json!(0);
        cancelled["rejectUs"] = json!(MAX_US);
        assert_eq!(parse(&cancelled, "consumer", Cancel), Ok(Some(cancelled)));
    }

    #[test]
    fn manuscript_gestures_require_bounded_consistent_intervals_for_each_edit() {
        let parse_large =
            |metrics: &Value| super::report(&success(metrics), SESSION, "editor", Active, true);
        let mut metrics = editor_sample(6);
        assert_eq!(parse_large(&metrics), Err(Code::InvalidInput));
        for gesture in metrics["gestures"].as_array_mut().unwrap() {
            gesture["acceptUs"] = json!(1);
            gesture["firstFrameUs"] = json!(4);
            gesture["frameGapUs"] = json!(5);
            gesture["secondFrameUs"] = json!(9);
        }
        assert_eq!(parse(&metrics, "editor", Active), Err(Code::InvalidInput));
        for total in [8, 9, 10] {
            metrics["gestures"][0]["secondFrameUs"] = json!(total);
            assert_eq!(parse_large(&metrics), Ok(Some(metrics.clone())));
        }
        for (field, invalid) in [
            ("firstFrameUs", json!(0)),
            ("frameGapUs", json!(null)),
            ("firstFrameUs", json!(u64::MAX)),
            ("frameGapUs", json!(u64::MAX)),
            ("secondFrameUs", json!(11)),
        ] {
            let mut row = metrics.clone();
            row["gestures"][1][field] = invalid;
            assert_eq!(parse_large(&row), Err(Code::InvalidInput));
        }
        let mut small = editor_sample(6);
        small["gestures"][0]["firstFrameUs"] = Value::Null;
        assert_eq!(parse(&small, "editor", Active), Err(Code::InvalidInput));
        metrics["gestures"][1]
            .as_object_mut()
            .unwrap()
            .remove("firstFrameUs");
        assert_eq!(parse_large(&metrics), Err(Code::InvalidInput));
    }

    #[test]
    fn rejects_wrong_lengths_and_over_capacity() {
        for (role, sample) in [
            ("editor", editor_sample as fn(usize) -> Value),
            ("consumer", consumer_sample),
        ] {
            assert_eq!(parse(&sample(9), role, Active), Err(Code::LimitExceeded));
            for (trial, count) in [(Idle, 6), (Active, 5), (Cancel, 0)] {
                assert_eq!(parse(&sample(count), role, trial), Err(Code::InvalidInput));
            }
        }
    }

    #[test]
    fn rejects_invalid_editor_rows_and_duplicate_keys() {
        let original = editor_sample(6);
        let raw = success(&original).replace("\"caret\":16", "\"caret\":16,\"caret\":16");
        assert_eq!(
            report(&raw, SESSION, "editor", Active),
            Err(Code::InvalidInput)
        );
        for (path, value) in [
            ("/gestures/0/caret", json!(22)),
            ("/gestures/1/focused", json!(1)),
            ("/gestures/0/sendUs", json!(2)),
            ("/gestures/0/acceptUs", json!(-1)),
            ("/frames/0", json!([1, null])),
            ("/frames/0", json!({"pass":1})),
            ("/frames/0/pass", json!(2)),
            ("/frames/0/maxGapUs", json!(MAX_US + 1)),
            ("/focusChanges", json!(65536)),
            ("/visibilityChanges", json!(0.5)),
            ("/staleOrder", json!("unknown")),
        ] {
            let mut metrics = original.clone();
            *metrics.pointer_mut(path).unwrap() = value;
            assert_eq!(
                parse(&metrics, "editor", Active),
                Err(Code::InvalidInput),
                "{path}"
            );
        }
    }

    #[test]
    fn requires_explicit_nullable_fields_and_ordered_consumer_times() {
        let original = consumer_sample(6);
        for (path, value) in [
            ("/passes/0/receiptUs", Value::Null),
            ("/passes/0/receiptUs", json!(0)),
            ("/passes/0/disposeUs", json!(MAX_US + 1)),
            ("/passes/0/reads", json!(101)),
            ("/passes/0/reads", json!(1.5)),
            ("/passes/1/pass", json!(1)),
            ("/passes/1/mode", json!({"recorded":null})),
            ("/abortUs", json!(0)),
        ] {
            let mut metrics = original.clone();
            *metrics.pointer_mut(path).unwrap() = value;
            assert_eq!(
                parse(&metrics, "consumer", Active),
                Err(Code::InvalidInput),
                "{path}"
            );
        }
        let mut missing = original;
        missing.as_object_mut().unwrap().remove("rejectUs");
        assert_eq!(parse(&missing, "consumer", Active), Err(Code::InvalidInput));
    }
}
