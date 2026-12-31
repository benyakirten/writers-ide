use super::*;
use serde_json::{json, Value};

const SESSION: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const A: &str = "0000000000000000000000000000002a";
const B: &str = "0000000000000000000000000000002b";
const SEED: &str = "1111111111111111111111111111111111111111";
const NEXT: &str = "2222222222222222222222222222222222222222";
const DOC: &str = r#"{"type":"doc","content":[{"type":"paragraph"}]}"#;

fn message(id: u64, op: &str, fields: Value) -> Value {
    let mut value = json!({"v":1,"session":SESSION,"operationId":id.to_string(),"op":op});
    value
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    value
}

fn record(id: u64, position: &str) -> Value {
    message(
        id,
        "record",
        json!({"positionId":position,"baseCommit":SEED,"chapters":[{"id":A,"title":"42"}],"edits":[],"retiredChapterIds":[]}),
    )
}

fn movement(id: u64, position: &str, base: &str, direction: Value) -> Value {
    message(
        id,
        "move",
        json!({"positionId":position,"baseCommit":base,"loaded":[A],"direction":direction}),
    )
}

fn chapter(id: u64, position: &str) -> Value {
    message(id, "chapter", json!({"positionId":position,"chapterId":A}))
}

fn admit(writer: &mut Writer, value: Value, now: Instant) -> Result<Request> {
    writer.admit(decode(&value.to_string())?, now)
}

fn summary(commit: &str) -> Summary {
    Summary {
        commit: commit.into(),
        published_commit: Some(SEED.into()),
        title: "Generated".into(),
        chapters: vec![Chapter {
            id: A.into(),
            title: "42".into(),
        }],
    }
}

fn result(bytes: Vec<u8>) -> Value {
    let envelope: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(envelope["v"], 1);
    envelope["result"].clone()
}

fn opened(now: Instant) -> (Writer, String) {
    let mut writer = Writer::new(SESSION.into(), SEED.into(), A.into());
    let ticket = admit(&mut writer, message(1, "open", json!({})), now).unwrap();
    let reply = result(
        writer
            .settle(ticket, Ok(Outcome::Open(summary(SEED))), now)
            .unwrap(),
    );
    assert_eq!(reply["initialChapterId"], A);
    assert_eq!(reply["outline"]["publishedCommit"], SEED);
    (writer, reply["positionId"].as_str().unwrap().into())
}

fn recorded(commit: &str) -> Outcome {
    Outcome::Record(Revision {
        commit: commit.into(),
        parent: None,
    })
}

#[test]
fn strict_envelopes_and_canonical_positive_ids() {
    let open = message(u64::MAX, "open", json!({}));
    assert_eq!(decode(&open.to_string()).unwrap().id, u64::MAX);
    for id in [
        json!(1),
        json!(null),
        json!(""),
        json!("0"),
        json!("01"),
        json!("+1"),
        json!("18446744073709551616"),
    ] {
        let mut bad = open.clone();
        bad["operationId"] = id;
        assert!(decode(&bad.to_string()).is_err());
    }
    for extra in [
        json!({"v":2}),
        json!({"op":"save"}),
        json!({"session":SESSION.to_uppercase()}),
        json!({"channel":null}),
        json!({"path":"x"}),
        json!({"positionId":null}),
    ] {
        assert!(decode(&message(1, "open", extra).to_string()).is_err());
    }
    for key in ["session", "op", "operationId", "v"] {
        let duplicate = format!("{{\"{key}\":{},{}", open[key], &open.to_string()[1..]);
        assert!(decode(&duplicate).is_err());
    }
    assert!(decode(&json!([1, SESSION, "1", "open"]).to_string()).is_err());
}

#[test]
fn nested_objects_reject_arrays_duplicates_nulls_and_unknown_fields() {
    let endpoint = json!({"chapter":A,"block":0,"offset":0,"affinity":"before"});
    let mut valid = record(2, B);
    valid["caret"] = json!({"before":endpoint});
    valid["edits"] = json!([{"id":A,"document":DOC}]);
    assert!(decode(&valid.to_string()).is_ok());
    for (key, value) in [
        ("chapters", json!([[A, "42"]])),
        ("chapters", json!([{"id":A,"title":" "}])),
        ("edits", json!([[A, DOC]])),
        ("edits", json!([{"id":A,"document":"{}"}])),
        (
            "edits",
            json!([{"id":A,"document":DOC},{"id":A,"document":DOC}]),
        ),
        ("caret", Value::Null),
        ("caret", json!([])),
        ("caret", json!({"after":null})),
        ("caret", json!({"before":[A,0,0,"before"]})),
        ("caret", json!({"after":endpoint,"other":0})),
        ("retiredChapterIds", json!([A, A])),
        ("baseCommit", json!(A)),
    ] {
        let mut bad = valid.clone();
        bad[key] = value;
        assert!(decode(&bad.to_string()).is_err());
    }
    for key in ["title", "document", "block"] {
        let prefix = format!("\"{key}\":");
        let duplicate = valid
            .to_string()
            .replace(&prefix, &format!("{prefix}0,{prefix}"));
        assert!(decode(&duplicate).is_err());
    }
    for direction in [
        json!(["undo"]),
        json!({"kind":"redo","commit":SEED}),
        json!({"kind":"visit"}),
        json!({"kind":"undo","extra":1}),
    ] {
        assert!(decode(&movement(2, B, SEED, direction).to_string()).is_err());
    }
}

#[test]
fn limits_include_the_entire_encoded_message() {
    for (value, limit) in [(record(2, B), LARGE), (chapter(2, B), CONTROL)] {
        let mut raw = value.to_string();
        raw.push_str(&" ".repeat(limit - raw.len()));
        assert!(decode(&raw).is_ok());
        raw.push(' ');
        assert_eq!(decode(&raw).err(), Some(Code::LimitExceeded));
        let overhead = codec::reply("", limit).unwrap().len();
        assert_eq!(
            codec::reply("x".repeat(limit - overhead), limit)
                .unwrap()
                .len(),
            limit
        );
        assert_eq!(
            codec::reply("x".repeat(limit - overhead + 1), limit),
            Err(Code::LimitExceeded)
        );
    }
    let mut request = record(2, B);
    let chapters: Vec<_> = (0..102)
        .map(|i| json!({"id":format!("{i:032x}"),"title":"x"}))
        .collect();
    request["chapters"] = json!(chapters);
    assert_eq!(
        decode(&request.to_string()).err(),
        Some(Code::LimitExceeded)
    );
    request["chapters"] = json!(&chapters[..101]);
    assert!(decode(&request.to_string()).is_ok());
    for key in ["edits", "retiredChapterIds", "loaded"] {
        let mut value = if key == "loaded" {
            movement(2, B, SEED, json!({"kind":"undo"}))
        } else {
            request.clone()
        };
        let list: Vec<_> = chapters[..5]
            .iter()
            .map(|c| {
                if key == "edits" {
                    json!({"id":c["id"],"document":DOC})
                } else {
                    c["id"].clone()
                }
            })
            .collect();
        value[key] = json!(list);
        assert_eq!(decode(&value.to_string()).err(), Some(Code::LimitExceeded));
    }
}

#[test]
fn admission_checks_the_current_edge_and_seed_before_consuming_an_id() {
    let now = Instant::now();
    let (mut writer, p) = opened(now);
    let mut replacement = record(2, &p);
    replacement["chapters"] = json!([{"id":B,"title":"New"}]);
    replacement["retiredChapterIds"] = json!([A]);
    assert!(admit(&mut writer, replacement.clone(), now).is_err());
    replacement["edits"] = json!([{"id":B,"document":DOC}]);
    for (field, value) in [
        ("retiredChapterIds", json!([])),
        ("retiredChapterIds", json!([B])),
        ("baseCommit", json!(NEXT)),
        ("session", json!(B)),
        ("positionId", json!(A)),
        (
            "caret",
            json!({"after":{"chapter":A,"block":0,"offset":1,"affinity":"after"}}),
        ),
    ] {
        let mut bad = replacement.clone();
        bad[field] = value;
        assert!(admit(&mut writer, bad, now).is_err());
    }
    let mut foreign = movement(2, &p, SEED, json!({"kind":"undo"}));
    foreign["loaded"] = json!([B]);
    assert!(admit(&mut writer, foreign, now).is_err());
    assert!(admit(
        &mut writer,
        movement(2, &p, SEED, json!({"kind":"visit","commit":NEXT})),
        now
    )
    .is_err());
    let ticket = admit(&mut writer, replacement, now).unwrap();
    let reply = result(writer.settle(ticket, Ok(recorded(NEXT)), now).unwrap());
    let next = reply["positionId"].as_str().unwrap();
    assert!(admit(&mut writer, chapter(3, next), now).is_err());
    let mut read = chapter(3, next);
    read["chapterId"] = json!(B);
    let ticket = admit(&mut writer, read, now).unwrap();
    let reply = result(
        writer
            .settle(ticket, Ok(Outcome::Chapter(DOC.into())), now)
            .unwrap(),
    );
    assert_eq!(reply, json!({"document":DOC}));
}

#[test]
fn writer_interrupts_pin_and_no_op_record_rotates_but_null_move_does_not() {
    let now = Instant::now();
    let (mut writer, p) = opened(now);
    assert!(writer.begin_pin(B, &p).is_err());
    let pending = writer.begin_pin(SESSION, &p).unwrap();
    assert!(writer.begin_pin(SESSION, &p).is_err());
    let ticket = admit(&mut writer, record(2, &p), now).unwrap();
    assert!(writer.begin_pin(SESSION, &p).is_err());
    assert!(admit(&mut writer, chapter(3, &p), now).is_err());
    let reply = result(writer.settle(ticket, Ok(recorded(SEED)), now).unwrap());
    let next = reply["positionId"].as_str().unwrap();
    assert_ne!(next, p);
    assert!(writer.begin_pin(SESSION, &p).is_err());
    let fresh = writer.begin_pin(SESSION, next).unwrap();
    assert_eq!(writer.finish_pin(pending), Err(Code::Revoked));
    writer.finish_pin(fresh).unwrap();
    let ticket = admit(
        &mut writer,
        movement(3, next, SEED, json!({"kind":"redo"})),
        now,
    )
    .unwrap();
    let reply = result(writer.settle(ticket, Ok(Outcome::Move(None)), now).unwrap());
    assert_eq!(reply, json!({"positionId":next,"visit":null}));
}

#[test]
fn moving_away_and_back_preserves_loaded_bodies_and_never_reuses_a_position() {
    let now = Instant::now();
    let (mut writer, p) = opened(now);
    let ticket = admit(&mut writer, record(2, &p), now).unwrap();
    let recorded = result(writer.settle(ticket, Ok(recorded(NEXT)), now).unwrap());
    let next = recorded["positionId"].as_str().unwrap();
    let ticket = admit(
        &mut writer,
        movement(3, next, NEXT, json!({"kind":"undo"})),
        now,
    )
    .unwrap();
    let visit = Visit {
        current: summary(SEED),
        changed: vec![A.into()],
        bodies: BTreeMap::from([(A.into(), DOC.into())]),
        caret: Some(Caret {
            before: Some(Endpoint {
                chapter: A.into(),
                block: 1,
                offset: 2,
                affinity: "after".into(),
            }),
            after: None,
        }),
    };
    let reply = result(
        writer
            .settle(ticket, Ok(Outcome::Move(Some(visit))), now)
            .unwrap(),
    );
    assert_eq!(reply["visit"]["bodies"][A], DOC);
    assert_eq!(reply["visit"]["changed"], json!([A]));
    assert_eq!(reply["visit"]["caret"]["before"]["offset"], 2);
    let back = reply["positionId"].as_str().unwrap();
    assert_ne!(back, next);
    assert_ne!(back, p);
    let ticket = admit(
        &mut writer,
        movement(4, back, SEED, json!({"kind":"visit","commit":SEED})),
        now,
    )
    .unwrap();
    writer.settle(ticket, Ok(Outcome::Move(None)), now).unwrap();
}

#[test]
fn failed_reads_consume_ids_without_freezing_history() {
    let now = Instant::now();
    let (mut writer, p) = opened(now);
    let ticket = admit(&mut writer, chapter(4, &p), now).unwrap();
    assert_eq!(writer.settle(ticket, Err(Code::Io), now), Err(Code::Io));
    for id in [3, 4] {
        assert!(admit(&mut writer, chapter(id, &p), now).is_err());
    }
    assert!(admit(&mut writer, message(5, "open", json!({})), now).is_err());
    let ticket = admit(&mut writer, chapter(5, &p), now).unwrap();
    assert_eq!(
        writer.settle(ticket, Ok(Outcome::Chapter("x".repeat(LARGE))), now),
        Err(Code::LimitExceeded)
    );
    let ticket = admit(&mut writer, chapter(6, &p), now).unwrap();
    assert_eq!(
        writer.settle(
            ticket,
            Ok(Outcome::Chapter(DOC.into())),
            now + Duration::from_secs(30)
        ),
        Err(Code::DeadlineExceeded)
    );
    assert!(writer.begin_pin(SESSION, &p).is_ok());
}

#[test]
fn mutation_failure_or_lost_reply_allows_only_cleanup() {
    let now = Instant::now();
    for error in [Code::Io, Code::DeadlineExceeded, Code::LimitExceeded] {
        let (mut writer, p) = opened(now);
        let ticket = admit(&mut writer, record(2, &p), now).unwrap();
        let (outcome, end) = match error {
            Code::DeadlineExceeded => (Ok(recorded(SEED)), now + Duration::from_secs(30)),
            Code::LimitExceeded => (Ok(recorded(&"x".repeat(CONTROL))), now),
            _ => (Err(error), now),
        };
        assert_eq!(writer.settle(ticket, outcome, end), Err(error));
        assert!(writer.begin_pin(SESSION, &p).is_err());
        assert!(admit(&mut writer, record(3, &p), end).is_err());
        let close = admit(&mut writer, message(3, "close", json!({})), end).unwrap();
        assert_eq!(result(writer.close_reply(&close).unwrap()), Value::Null);
    }
}

#[test]
fn close_stops_admission_but_drains_the_timed_out_worker() {
    let now = Instant::now();
    let (mut writer, p) = opened(now);
    let ticket = admit(&mut writer, record(2, &p), now).unwrap();
    let end = now + Duration::from_secs(30);
    writer.expire(end);
    assert!(writer.busy.is_some());
    let close = admit(&mut writer, message(3, "close", json!({})), end).unwrap();
    assert!(writer.close_reply(&close).is_err());
    assert!(admit(&mut writer, chapter(4, &p), end).is_err());
    assert_eq!(
        writer.settle(ticket, Ok(recorded(NEXT)), end),
        Err(Code::Revoked)
    );
    assert_eq!(result(writer.close_reply(&close).unwrap()), Value::Null);
    assert!(writer.position.is_none());
    let mut reopened = Writer::new(B.into(), SEED.into(), A.into());
    assert!(admit(&mut reopened, message(1, "open", json!({})), end).is_err());
    let open = message(1, "open", json!({"session":B}));
    let ticket = admit(&mut reopened, open, end).unwrap();
    reopened
        .settle(ticket, Ok(Outcome::Open(summary(SEED))), end)
        .unwrap();
    assert!(reopened.begin_pin(B, &p).is_err());
}

#[test]
fn stalled_reader_keeps_its_revision_without_delaying_record_or_close() {
    use std::sync::mpsc::sync_channel;

    let now = Instant::now();
    let (mut writer, p) = opened(now);
    let pin = writer.begin_pin(SESSION, &p).unwrap();
    let frozen = writer.finish_pin(pin).unwrap();
    let (started, ready) = sync_channel(0);
    let (release, wait) = sync_channel(0);
    let reader = std::thread::spawn(move || {
        started.send(()).unwrap();
        wait.recv().unwrap();
        frozen
    });
    ready.recv().unwrap();
    let ticket = admit(&mut writer, record(2, &p), now).unwrap();
    let reply = result(writer.settle(ticket, Ok(recorded(NEXT)), now).unwrap());
    let next = reply["positionId"].as_str().unwrap();
    let late = writer.begin_pin(SESSION, next).unwrap();
    let close = admit(&mut writer, message(3, "close", json!({})), now).unwrap();
    assert_eq!(writer.finish_pin(late), Err(Code::Revoked));
    assert_eq!(result(writer.close_reply(&close).unwrap()), Value::Null);
    release.send(()).unwrap();
    assert_eq!(reader.join().unwrap(), SEED);
}
