mod manuscript;

use super::*;
use serde_json::{json, Value};

const ATTEMPT: [u8; 16] = [0x51; 16];
const HANDLE: &str = "abcdef1234567890abcdef1234567890";
const PAYLOAD: usize = 65504;
const EMPTY: &[u8] = br#"{"edits":[]}"#;
const ONE: &str = "00000000000000000000000000000001";
const TWO: &str = "00000000000000000000000000000002";
const THREE: &str = "00000000000000000000000000000003";
const NEW: &str = "00000000000000000000000000000004";

fn live() -> Upload {
    Upload::new(Baseline::default(), true, RETAINED_LIMIT)
}
fn frame(stream: u16, offset: usize, total: usize, part: &[u8]) -> Vec<u8> {
    let mut bytes = vec![1, if stream == 0 { 1 } else { 2 }];
    bytes.extend(ATTEMPT);
    bytes.extend(stream.to_be_bytes());
    for n in [offset, total, part.len()] {
        bytes.extend((n as u32).to_be_bytes());
    }
    bytes.extend(part);
    bytes
}
fn send(upload: &mut Upload, stream: u16, input: &[u8]) -> Result<(), Code> {
    for (i, part) in input.chunks(PAYLOAD).enumerate() {
        let offset = i * PAYLOAD;
        let bytes = frame(stream, offset, input.len(), part);
        let ack = upload.frame(&ATTEMPT, &bytes)?;
        assert_eq!(ack, (stream, offset + part.len()));
        let reserved = if ack.1 == input.len() { 0 } else { input.len() };
        assert_eq!(upload.staged_bytes(), reserved);
    }
    Ok(())
}
fn result(bytes: &[u8]) -> Value {
    let envelope: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(envelope["v"], 1);
    assert_eq!(envelope.as_object().unwrap().len(), 2);
    envelope["result"].clone()
}
fn paragraph(text: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":text}]}]})).unwrap()
}
fn planned() -> Upload {
    let mut upload = live();
    send(
        &mut upload,
        0,
        json!({"edits":[ONE]}).to_string().as_bytes(),
    )
    .unwrap();
    upload
}

#[test]
fn recorded_pins_are_immutable_and_never_accept_data() {
    fn shareable<T: Send + Sync>() {}
    shareable::<Snapshot>();
    let mut baseline = Baseline::default();
    let pin = Upload::new(baseline.clone(), false, RETAINED_LIMIT);
    baseline.advance();
    let (old, bytes) = pin.finish(HANDLE).unwrap();
    let desc = result(&bytes);
    assert_eq!(desc["freshness"], "recorded");
    assert_eq!(desc["title"], "Manuscript");
    assert_eq!(desc["snapshotId"], HANDLE);
    assert_eq!(old.bytes(), bytes.len());
    for (index, id) in [ONE, TWO, THREE].iter().enumerate() {
        let summary = &desc["chapters"][index];
        assert_eq!(summary.as_object().unwrap().len(), 3);
        assert_eq!(summary["id"], *id);
        assert_eq!(summary["title"], format!("Chapter {}", index + 1));
        assert_eq!(
            result(&old.read(id).unwrap())[0]["runs"][0]["text"],
            format!("Recorded {}", index + 1)
        );
    }
    let mut forbidden = Upload::new(baseline.clone(), false, RETAINED_LIMIT);
    assert_eq!(send(&mut forbidden, 0, EMPTY), Err(Code::InvalidInput));
    assert!(forbidden.finish(HANDLE).is_err());
    let (current, _) = Upload::new(baseline, false, RETAINED_LIMIT)
        .finish(HANDLE)
        .unwrap();
    assert_eq!(
        result(&current.read(THREE).unwrap())[0]["runs"][0]["text"],
        "Revised 3"
    );
    assert_ne!(old.read(THREE), current.read(THREE));
}

#[test]
fn outline_overlay_converts_authored_blocks_and_excludes_retired_bodies() {
    let mut upload = live();
    let plan = json!({"edits":[NEW,ONE],"outline":[{"id":NEW,"title":"New"},{"id":TWO,"title":"Renamed"},{"id":ONE,"title":"Moved"}]});
    send(&mut upload, 0, plan.to_string().as_bytes()).unwrap();
    let doc = json!({"type":"doc","content":[{"type":"heading","attrs":{"level":6},"content":[{"type":"text","marks":[{"type":"italic"},{"type":"bold"}],"text":"é\n\""}]},{"type":"pageEnd"},{"type":"paragraph"}]});
    send(&mut upload, 1, doc.to_string().as_bytes()).unwrap();
    send(&mut upload, 2, &paragraph("changed")).unwrap();
    let (snapshot, bytes) = upload.finish(HANDLE).unwrap();
    let desc = result(&bytes);
    assert_eq!(desc["freshness"], "live");
    assert_eq!(desc["chapters"][0]["id"], NEW);
    assert_eq!(desc["chapters"][1]["title"], "Renamed");
    assert_eq!(snapshot.read(THREE), Err(Code::NotFound));
    let added = snapshot.read(NEW).unwrap();
    assert_eq!(
        result(&added),
        json!([{"kind":"heading","level":6,"runs":[{"text":"é\n\"","bold":true,"italic":true}]},{"kind":"pageBreak"},{"kind":"paragraph","runs":[]}])
    );
    let changed = snapshot.read(ONE).unwrap();
    assert_eq!(result(&changed)[0]["runs"][0]["text"], "changed");
    assert_eq!(snapshot.bytes(), bytes.len() + added.len() + changed.len());
}

#[test]
fn versions_track_formatting_and_outline_but_not_recording_equivalent_text() {
    let mut baseline = Baseline::default();
    let capture = |pin: &Baseline, plan: Value, doc: Option<Vec<u8>>| {
        let mut upload = Upload::new(pin.clone(), true, RETAINED_LIMIT);
        send(&mut upload, 0, plan.to_string().as_bytes()).unwrap();
        if let Some(body) = doc {
            send(&mut upload, 1, &body).unwrap();
        }
        result(&upload.finish(HANDLE).unwrap().1)
    };
    let original = capture(&baseline, json!({"edits":[]}), None);
    let moved = capture(
        &baseline,
        json!({"edits":[],"outline":[{"id":THREE,"title":"First"},{"id":ONE,"title":"Last"}]}),
        None,
    );
    assert_ne!(original["version"], moved["version"]);
    assert_eq!(
        original["chapters"][2]["contentVersion"],
        moved["chapters"][0]["contentVersion"]
    );
    let pending = capture(
        &baseline,
        json!({"edits":[THREE]}),
        Some(paragraph("Revised 3")),
    );
    assert_ne!(
        original["chapters"][2]["contentVersion"],
        pending["chapters"][2]["contentVersion"]
    );
    baseline.advance();
    assert_eq!(pending, capture(&baseline, json!({"edits":[]}), None));
    let mut formatted: Value = serde_json::from_slice(&paragraph("Revised 3")).unwrap();
    formatted["content"][0]["content"][0]["marks"] = json!([{"type":"bold"}]);
    let bold = capture(
        &baseline,
        json!({"edits":[THREE]}),
        Some(formatted.to_string().into_bytes()),
    );
    assert_ne!(
        pending["chapters"][2]["contentVersion"],
        bold["chapters"][2]["contentVersion"]
    );
    formatted["content"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"pageEnd"}));
    let broken = capture(
        &baseline,
        json!({"edits":[THREE]}),
        Some(formatted.to_string().into_bytes()),
    );
    assert_ne!(
        bold["chapters"][2]["contentVersion"],
        broken["chapters"][2]["contentVersion"]
    );
}

#[test]
fn invalid_plans_and_incomplete_transfers_never_publish() {
    for plan in [
        "{}",
        r#"[[]]"#,
        r#"{"edits":[],"edits":[]}"#,
        r#"{"edits":[],"outline":null}"#,
        r#"{"edits":[],"outline":[]}"#,
        r#"{"edits":[],"path":"file"}"#,
    ] {
        assert_eq!(
            send(&mut live(), 0, plan.as_bytes()),
            Err(Code::InvalidInput)
        );
    }
    for plan in [
        json!({"edits":[TWO,ONE]}),
        json!({"edits":[TWO,TWO]}),
        json!({"edits":[NEW]}),
        json!({"edits":[ONE],"outline":[{"id":TWO,"title":"Only"}]}),
        json!({"edits":[],"outline":[{"id":NEW,"title":"New"}]}),
        json!({"edits":[],"outline":[{"id":ONE,"title":"A"},{"id":ONE,"title":"B"}]}),
        json!({"edits":[],"outline":[[ONE,"Title"]]}),
    ] {
        assert_eq!(
            send(&mut live(), 0, plan.to_string().as_bytes()),
            Err(Code::InvalidInput)
        );
    }
    for title in [" ".into(), "Bad\n".into(), "é".repeat(513)] {
        let plan = json!({"edits":[],"outline":[{"id":ONE,"title":title}]});
        assert_eq!(
            send(&mut live(), 0, plan.to_string().as_bytes()),
            Err(Code::InvalidInput)
        );
    }
    assert!(live().finish(HANDLE).is_err());
    assert!(planned().finish(HANDLE).is_err());
    let mut done = live();
    send(&mut done, 0, EMPTY).unwrap();
    assert_eq!(
        send(&mut done, 1, &paragraph("extra")),
        Err(Code::InvalidInput)
    );
    assert!(done.finish(HANDLE).is_err());
}

#[test]
fn invalid_documents_fail_on_the_last_ack() {
    for block in [
        json!(["paragraph"]),
        json!({"type":"paragraph","content":[["text","x"]]}),
        json!({"type":"paragraph","content":[{"type":"text","text":"x","marks":[["bold"]]}]}),
    ] {
        let doc = json!({"type":"doc","content":[block]});
        assert!(send(&mut planned(), 1, doc.to_string().as_bytes()).is_err());
    }
    for block in [
        json!({"type":"page"}),
        json!({"type":"pageEnd","attrs":{}}),
        json!({"type":"heading","attrs":{"level":0}}),
        json!({"type":"heading","attrs":{"level":7}}),
        json!({"type":"heading","attrs":[1]}),
        json!({"type":"paragraph","content":[{"type":"text","text":""}]}),
        json!({"type":"paragraph","content":[{"type":"text","text":"x","marks":[{"type":"bold"},{"type":"bold"}]}]}),
    ] {
        let doc = json!({"type":"doc","content":[block]});
        let mut upload = planned();
        assert_eq!(
            send(&mut upload, 1, doc.to_string().as_bytes()),
            Err(Code::UnsupportedEntry)
        );
        assert!(upload.finish(HANDLE).is_err());
    }
    for doc in [
        r#"{"type":"doc","content":[]}"#,
        r#"{"type":"doc","content":[{"type":"paragraph"}],"caret":1}"#,
        r#"{"type":"doc","content":[{"type":"paragraph","type":"paragraph"}]}"#,
        r#"{"type":"doc","content":[{"type":"paragraph"}]}{}"#,
    ] {
        assert!(send(&mut planned(), 1, doc.as_bytes()).is_err());
    }
    assert_eq!(send(&mut planned(), 1, &[0xff]), Err(Code::InvalidInput));
}

#[test]
fn framing_rejects_wrong_headers_gaps_short_frames_and_replays() {
    let single = frame(0, 0, EMPTY.len(), EMPTY);
    for i in [0, 1, 18, 19, 20, 23, 24, 27, 28, 31] {
        let mut bad = single.clone();
        bad[i] ^= 1;
        assert!(live().frame(&ATTEMPT, &bad).is_err());
    }
    for bad in [&single[..31], &single[..32], &single[..single.len() - 1]] {
        assert!(live().frame(&ATTEMPT, bad).is_err());
    }
    let mut upload = live();
    assert!(upload.frame(&[0; 16], &single).is_err());
    assert_eq!(upload.frame(&ATTEMPT, &single), Ok((0, EMPTY.len())));
    assert!(upload.frame(&ATTEMPT, &single).is_err());
    assert!(upload.finish(HANDLE).is_err());
    let total = PAYLOAD + 2;
    let start = frame(0, 0, total, &vec![b' '; PAYLOAD]);
    for bad in [
        start.clone(),
        frame(0, PAYLOAD, total + 1, b"   "),
        frame(0, PAYLOAD - 1, total, b"   "),
        frame(0, PAYLOAD + 1, total, b" "),
        frame(1, PAYLOAD, total, b"  "),
    ] {
        let mut upload = live();
        assert_eq!(upload.frame(&ATTEMPT, &start), Ok((0, PAYLOAD)));
        assert_eq!(upload.staged_bytes(), total);
        assert_eq!(upload.frame(&ATTEMPT, &bad), Err(Code::InvalidInput));
        assert_eq!(upload.staged_bytes(), 0);
    }
    assert_eq!(
        live().frame(&ATTEMPT, &frame(0, 0, 0, &[])),
        Err(Code::InvalidInput)
    );
    assert_eq!(
        live().frame(&ATTEMPT, &frame(0, 0, total, EMPTY)),
        Err(Code::InvalidInput)
    );
}

#[test]
fn stream_limits_allow_split_utf8_and_distinguish_input_from_response_size() {
    let mut upload = live();
    let mut plan = json!({"edits":[ONE]}).to_string().into_bytes();
    plan.resize(PLAN_LIMIT, b' ');
    send(&mut upload, 0, &plan).unwrap();
    let mut doc = paragraph("🌍");
    let at = doc.iter().position(|&b| b == 0xf0).unwrap();
    let mut input = vec![b' '; PAYLOAD - at - 1];
    input.append(&mut doc);
    input.resize(BODY_LIMIT, b' ');
    send(&mut upload, 1, &input).unwrap();
    let snapshot = upload.finish(HANDLE).unwrap().0;
    assert_eq!(
        result(&snapshot.read(ONE).unwrap())[0]["runs"][0]["text"],
        "🌍"
    );
    for (mut upload, stream, limit) in [(live(), 0, PLAN_LIMIT), (planned(), 1, BODY_LIMIT)] {
        let bytes = frame(stream, 0, limit + 1, &input[..PAYLOAD]);
        assert_eq!(upload.frame(&ATTEMPT, &bytes), Err(Code::LimitExceeded));
        assert_eq!(upload.staged_bytes(), 0);
    }
    let oversized = frame(0, 0, PAYLOAD + 1, &input[..PAYLOAD + 1]);
    assert_eq!(live().frame(&ATTEMPT, &oversized), Err(Code::LimitExceeded));
}

#[test]
fn escaped_reply_envelope_and_retention_have_independent_exact_caps() {
    let overhead = authored::generated(String::new()).len();
    let mut text = "\"".repeat((BODY_LIMIT - overhead) / 2);
    if !(BODY_LIMIT - overhead).is_multiple_of(2) {
        text.push('x');
    }
    let mut upload = planned();
    send(&mut upload, 1, &paragraph(&text)).unwrap();
    let (snapshot, description) = upload.finish(HANDLE).unwrap();
    assert_eq!(snapshot.read(ONE).unwrap().len(), BODY_LIMIT);
    assert_eq!(snapshot.bytes(), BODY_LIMIT + description.len());
    text.push('x');
    let doc = paragraph(&text);
    assert!(doc.len() <= BODY_LIMIT);
    assert_eq!(send(&mut planned(), 1, &doc), Err(Code::LimitExceeded));
    let mut small = planned();
    send(&mut small, 1, &paragraph("A")).unwrap();
    let charge = small.finish(HANDLE).unwrap().0.bytes();
    for limit in [charge, charge - 1] {
        let mut upload = Upload::new(Baseline::default(), true, limit);
        send(
            &mut upload,
            0,
            json!({"edits":[ONE]}).to_string().as_bytes(),
        )
        .unwrap();
        let accepted = send(&mut upload, 1, &paragraph("A"));
        if limit == charge {
            accepted.unwrap();
            assert_eq!(upload.finish(HANDLE).unwrap().0.bytes(), limit);
        } else {
            assert_eq!(accepted, Err(Code::LimitExceeded));
        }
    }
}

#[test]
fn outline_count_and_encoded_description_caps_are_independent() {
    let make_plan = |count: usize, title: &str| {
        let edits: Vec<_> = (1..=count).map(|n| format!("{n:032x}")).collect();
        let outline: Vec<_> = edits
            .iter()
            .map(|id| json!({"id":id,"title":title}))
            .collect();
        serde_json::to_vec(&json!({"edits":edits,"outline":outline})).unwrap()
    };
    send(&mut live(), 0, &make_plan(10000, "X")).unwrap();
    assert_eq!(
        send(&mut live(), 0, &make_plan(10001, "X")),
        Err(Code::LimitExceeded)
    );
    let large = make_plan(10000, &"x".repeat(80));
    assert!(large.len() < PLAN_LIMIT);
    assert_eq!(send(&mut live(), 0, &large), Err(Code::LimitExceeded));
}
