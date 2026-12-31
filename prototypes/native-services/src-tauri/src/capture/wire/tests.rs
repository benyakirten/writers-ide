use super::*;
use serde_json::{json, Value};

const SESSION: &str = "0123456789abcdef0123456789abcdef";
const ATTEMPT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const POSITION: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CREDENTIAL: &str = "cccccccccccccccccccccccccccccccc";
const SNAPSHOT: &str = "dddddddddddddddddddddddddddddddd";
const CHAPTER: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";

fn pin() -> Value {
    json!({"v":1,"op":"pin","session":SESSION,"attemptId":ATTEMPT,"positionId":POSITION})
}

fn request(op: &str) -> Value {
    json!({"v":1,"op":op,"credential":CREDENTIAL,"requestId":"1"})
}

fn snapshot() -> Value {
    let mut message = request("snapshotContent");
    message["freshness"] = json!("live");
    message
}

fn read() -> Value {
    let mut message = request("readContent");
    message["snapshotId"] = json!(SNAPSHOT);
    message["chapterId"] = json!(CHAPTER);
    message
}

#[test]
fn only_enrollment_requires_a_channel() {
    let enroll = json!({"v":1,"op":"enroll","session":SESSION}).to_string();
    assert!(matches!(editor(&enroll, true), Ok(Editor::Enroll { session }) if session == SESSION));
    assert_eq!(editor(&enroll, false).err(), Some(Code::InvalidInput));
    assert_eq!(
        editor(&pin().to_string(), true).err(),
        Some(Code::InvalidInput)
    );
    for op in ["finish", "abort"] {
        let raw = json!({"v":1,"op":op,"session":SESSION,"attemptId":ATTEMPT}).to_string();
        assert_eq!(editor(&raw, true).err(), Some(Code::InvalidInput));
        match editor(&raw, false).unwrap() {
            Editor::Finish {
                session,
                attempt_id,
            } if op == "finish" => {
                assert!(session == SESSION && attempt_id == ATTEMPT);
            }
            Editor::Abort {
                session,
                attempt_id,
            } if op == "abort" => {
                assert!(session == SESSION && attempt_id == ATTEMPT);
            }
            _ => panic!("wrong editor operation"),
        }
    }
}

#[test]
fn pin_distinguishes_recorded_from_live_at_both_u64_boundaries() {
    let mut message = pin();
    for expected in [None, Some(0), Some(1), Some(u64::MAX)] {
        if let Some(number) = expected {
            message["sequence"] = json!(number.to_string());
        }
        assert!(matches!(editor(&message.to_string(), false),
            Ok(Editor::Pin { session, attempt_id, position_id, sequence })
            if session == SESSION && attempt_id == ATTEMPT && position_id == POSITION && sequence == expected));
    }
    for invalid in json!([
        null,
        0,
        true,
        [],
        {},
        "",
        "00",
        "01",
        "+1",
        "-0",
        "-1",
        "1.0",
        "1e0",
        " 1",
        "１",
        "18446744073709551616"
    ])
    .as_array()
    .unwrap()
    {
        message["sequence"] = invalid.clone();
        assert_eq!(
            editor(&message.to_string(), false).err(),
            Some(Code::InvalidInput)
        );
    }
}

#[test]
fn consumer_routes_are_disjoint() {
    let mut setup = snapshot();
    for mode in ["live", "recorded"] {
        setup["freshness"] = json!(mode);
        let raw = setup.to_string();
        assert_eq!(consumer(&raw, true).err(), Some(Code::InvalidInput));
        let decoded = consumer(&raw, false).unwrap();
        assert!(decoded.credential == CREDENTIAL && decoded.request_id == "1");
        assert!(
            matches!(decoded.operation, Operation::Snapshot { live } if live == (mode == "live"))
        );
    }
    let raw = read().to_string();
    assert_eq!(consumer(&raw, true).err(), Some(Code::InvalidInput));
    assert!(matches!(consumer(&raw, false).unwrap().operation,
        Operation::Read { snapshot_id, chapter_id } if snapshot_id == SNAPSHOT && chapter_id == CHAPTER));
    for op in ["claimContent", "disposeContent", "cancel"] {
        let mut message = request(op);
        if op != "cancel" {
            message["snapshotId"] = json!(SNAPSHOT);
        }
        let raw = message.to_string();
        assert_eq!(consumer(&raw, false).err(), Some(Code::InvalidInput));
        match consumer(&raw, true).unwrap().operation {
            Operation::Claim { snapshot_id } if op == "claimContent" => {
                assert!(snapshot_id == SNAPSHOT)
            }
            Operation::Dispose { snapshot_id } if op == "disposeContent" => {
                assert!(snapshot_id == SNAPSHOT)
            }
            Operation::Cancel if op == "cancel" => {}
            _ => panic!("wrong control operation"),
        }
    }
}

#[test]
fn request_ids_are_positive_decimal_strings_on_both_routes() {
    for (mut message, control) in [(snapshot(), false), (request("cancel"), true)] {
        for invalid in json!([null, 1, "", "0", "00", "01", "+1", "-1", "1.0", "1e0", "1 ", "１"])
            .as_array()
            .unwrap()
        {
            message["requestId"] = invalid.clone();
            assert_eq!(
                consumer(&message.to_string(), control).err(),
                Some(Code::InvalidInput)
            );
        }
        let max = "9".repeat(128);
        message["requestId"] = json!(max);
        assert!(consumer(&message.to_string(), control).unwrap().request_id == max);
        message["requestId"] = json!("1".repeat(129));
        assert_eq!(
            consumer(&message.to_string(), control).err(),
            Some(Code::LimitExceeded)
        );
    }
}

#[test]
fn all_opaque_fields_require_exact_lowercase_hex() {
    for bad in [
        "a".repeat(31),
        "a".repeat(33),
        "A".repeat(32),
        "g".repeat(32),
        "é".repeat(16),
    ] {
        for key in ["session", "attemptId", "positionId"] {
            let mut message = pin();
            message[key] = json!(bad);
            assert_eq!(
                editor(&message.to_string(), false).err(),
                Some(Code::InvalidInput)
            );
        }
        for key in ["credential", "snapshotId", "chapterId"] {
            let mut message = read();
            message[key] = json!(bad);
            assert_eq!(
                consumer(&message.to_string(), false).err(),
                Some(Code::InvalidInput)
            );
        }
    }
}

#[test]
fn require_exact_fields_and_reject_duplicates_after_unescaping() {
    for (message, decode) in [
        (pin(), editor_error as fn(&str) -> Option<Code>),
        (read(), consumer_error),
        (snapshot(), consumer_error),
    ] {
        let raw = message.to_string();
        for (key, value) in message.as_object().unwrap() {
            let mut missing = message.clone();
            missing.as_object_mut().unwrap().remove(key);
            assert_eq!(decode(&missing.to_string()), Some(Code::InvalidInput));
            let duplicate = format!("{{\"{key}\":{value},{}", &raw[1..]);
            assert_eq!(decode(&duplicate), Some(Code::InvalidInput));
        }
        for extra in [
            r#""\u006fp":"pin""#,
            r#""projectId":"x""#,
            r#""channel":null"#,
            r#""edits":[]"#,
        ] {
            assert_eq!(
                decode(&format!("{{{extra},{}", &raw[1..])),
                Some(Code::InvalidInput)
            );
        }
        for version in ["1.0", "1e0", "01", "2", "-1", "null", "\"1\""] {
            let bad = raw.replace("\"v\":1", &format!("\"v\":{version}"));
            assert_eq!(decode(&bad), Some(Code::InvalidInput));
        }
        assert_eq!(decode(&format!("{raw}{{}}")), Some(Code::InvalidInput));
    }
}

fn editor_error(raw: &str) -> Option<Code> {
    editor(raw, false).err()
}

fn consumer_error(raw: &str) -> Option<Code> {
    consumer(raw, false).err()
}

#[test]
fn reject_arrays_mixed_operations_and_explicit_nulls() {
    let finish = json!([1, "finish", SESSION, ATTEMPT]);
    let setup = json!([1, "snapshotContent", CREDENTIAL, "1", "live"]);
    assert_eq!(editor_error(&finish.to_string()), Some(Code::InvalidInput));
    assert_eq!(consumer_error(&setup.to_string()), Some(Code::InvalidInput));
    let mut message = pin();
    message["op"] = json!("finish");
    assert_eq!(editor_error(&message.to_string()), Some(Code::InvalidInput));
    let mut message = snapshot();
    message["freshness"] = json!("latest");
    assert_eq!(
        consumer_error(&message.to_string()),
        Some(Code::InvalidInput)
    );
    for extra in [Value::Null, json!(SNAPSHOT)] {
        let mut message = snapshot();
        message["snapshotId"] = extra.clone();
        assert_eq!(
            consumer_error(&message.to_string()),
            Some(Code::InvalidInput)
        );
        let mut cancel = request("cancel");
        cancel["snapshotId"] = extra;
        assert_eq!(
            consumer(&cancel.to_string(), true).err(),
            Some(Code::InvalidInput)
        );
    }
}

#[test]
fn limits_apply_to_raw_utf8_including_escapes_before_parsing() {
    let cases = [
        (pin(), 4096, editor_error as fn(&str) -> Option<Code>),
        (snapshot(), 65536, consumer_error),
        (request("cancel"), 4096, |raw| consumer(raw, true).err()),
    ];
    for (message, limit, decode) in cases {
        let raw = message.to_string().replace("\"op\"", r#""\u006fp""#);
        let padding = " ".repeat(limit - raw.len());
        let exact = raw + &padding;
        assert_eq!(decode(&exact), None);
        assert_eq!(decode(&format!("{exact} ")), Some(Code::LimitExceeded));
        let multibyte = format!("{}é", &exact[..limit - 1]);
        assert_eq!(decode(&multibyte), Some(Code::LimitExceeded));
    }
}
