use super::*;
use std::time::Duration;

const MARKER: &str = "0123456789abcdef0123456789abcdef";
const ATTACH: &[u8] = br#"{"version":1,"operation":{"kind":"attach"}}"#;

fn enroll(marker: &str) -> String {
    format!(r#"{{"version":1,"operation":{{"kind":"enroll","marker":"{marker}"}}}}"#)
}

fn ack(marker: &str, challenge: &str) -> String {
    format!(
        r#"{{"version":1,"operation":{{"kind":"acknowledge","marker":"{marker}","challenge":"{challenge}"}}}}"#
    )
}

fn refused(code: Code) -> Reply {
    Reply::Refused { code }
}

#[test]
fn strict_frames_and_byte_boundary() {
    let valid = enroll(MARKER);
    let escaped_duplicate = valid.replace("\"kind\":", "\"k\\u0069nd\":\"enroll\",\"kind\":");
    for invalid in [
        escaped_duplicate,
        valid.replace("\"version\":1", "\"version\":1,\"version\":1"),
        valid.replace("\"version\":1", "\"version\":2"),
        valid.replace("\"version\":1", "\"version\":1.0"),
        valid.replace("\"version\":1,", ""),
        valid.replace("\"operation\":", "\"extra\":null,\"operation\":"),
        valid.replace("\"marker\":", "\"challenge\":null,\"marker\":"),
        valid.replace("enroll", "acknowledge"),
        valid.replace("enroll", "attach"),
        format!("{valid}{{}}"),
        format!(r#"[1,{{"kind":"enroll","marker":"{MARKER}"}}]"#),
        format!(r#"{{"version":1,"operation":["enroll","{MARKER}"]}}"#),
        enroll(&MARKER.to_uppercase()),
        enroll(&MARKER[..31]),
        enroll(&"é".repeat(16)),
        ack(MARKER, "invalid"),
    ] {
        assert!(
            matches!(decode(invalid.as_bytes()), Err(Code::Invalid)),
            "{invalid}"
        );
    }
    assert!(matches!(decode(b"\xff"), Err(Code::Invalid)));
    let at_limit = format!("{valid:CONTROL_CAP$}");
    assert!(decode(at_limit.as_bytes()).is_ok());
    let over_limit = format!("{at_limit} ");
    assert!(matches!(decode(over_limit.as_bytes()), Err(Code::Invalid)));
}

#[test]
fn busy_retains_nothing_and_gate_accepts_one_proof() {
    let now = Instant::now();
    let mut gate = Gate::new(now + Duration::from_secs(1));
    let early = enroll(&"f".repeat(32));
    let enroll = enroll(MARKER);
    assert_eq!(gate.request(early.as_bytes(), now), refused(Code::Busy));
    assert!(gate.take_delivery(now).is_none());
    assert_eq!(
        gate.workspace_request(ATTACH, CloseVerification::Off)
            .unwrap_err(),
        ProtocolError::Unavailable
    );
    gate.initial_load_finished(now);
    assert_eq!(
        gate.request(enroll.as_bytes(), now).encode(),
        r#"{"version":1,"kind":"enrolled"}"#
    );
    assert_eq!(gate.request(enroll.as_bytes(), now), refused(Code::Stale));
    assert_eq!(
        gate.workspace_request(ATTACH, CloseVerification::Off)
            .unwrap_err(),
        ProtocolError::Unavailable
    );
    let delivery = gate.take_delivery(now).unwrap();
    let (marker, challenge) = delivery.proof();
    assert_eq!(marker, MARKER);
    assert_eq!(challenge.len(), 32);
    assert!(gate.take_delivery(now).is_none());
    let ack = ack(marker, challenge);
    assert_eq!(
        gate.request(ack.as_bytes(), now).encode(),
        r#"{"version":1,"kind":"ready"}"#
    );
    assert_eq!(gate.request(ack.as_bytes(), now), refused(Code::Stale));
    assert!(gate
        .workspace_request(ATTACH, CloseVerification::Off)
        .is_ok());
    let owner = format!(r#""owner":{{"service":"{MARKER}","document":"{MARKER}"}}"#);
    let read = format!(r#"{{"version":1,{owner},"operation":{{"kind":"read"}}}}"#);
    assert!(gate
        .workspace_request(read.as_bytes(), CloseVerification::Off)
        .is_ok());
    let write = format!(
        r#"{{"version":1,{owner},"operation":{{"kind":"hostComplete","tag":{{{owner},"request":"{MARKER}","attempt":"{MARKER}","fence":"{MARKER}","generation":"0"}},"success":true}}}}"#
    );
    assert!(decode_workspace(write.as_bytes()).is_ok());
    assert_eq!(
        gate.workspace_request(write.as_bytes(), CloseVerification::Off)
            .unwrap_err(),
        ProtocolError::InvalidInput
    );
    let tag = format!(
        r#""tag":{{{owner},"request":"{MARKER}","attempt":"{MARKER}","fence":"{MARKER}","generation":"0"}}"#
    );
    for (kind, extra, cancel_allowed) in [
        ("cancel", "", true),
        ("resumeReady", r#", "generation":"1""#, true),
        ("fenced", r#", "generation":"1""#, false),
        ("accept", "", false),
        ("hostComplete", r#", "success":true"#, false),
    ] {
        let raw =
            format!(r#"{{"version":1,{owner},"operation":{{"kind":"{kind}",{tag}{extra}}}}}"#);
        assert!(decode_workspace(raw.as_bytes()).is_ok(), "{kind}");
        assert_eq!(
            gate.workspace_request(raw.as_bytes(), CloseVerification::Cancel)
                .is_ok(),
            cancel_allowed,
            "{kind}"
        );
        assert_eq!(
            gate.workspace_request(raw.as_bytes(), CloseVerification::Discard)
                .is_ok(),
            cancel_allowed || kind == "fenced",
            "{kind}"
        );
        assert!(
            gate.workspace_request(raw.as_bytes(), CloseVerification::Accepted)
                .is_ok(),
            "{kind}"
        );
        assert_eq!(
            gate.workspace_request(raw.as_bytes(), CloseVerification::Off)
                .unwrap_err(),
            ProtocolError::InvalidInput
        );
    }
    gate.revoke();
    assert_eq!(
        gate.workspace_request(read.as_bytes(), CloseVerification::Cancel)
            .unwrap_err(),
        ProtocolError::Unavailable
    );
    assert_eq!(
        gate.workspace_request(ATTACH, CloseVerification::Off)
            .unwrap_err(),
        ProtocolError::Unavailable
    );
    assert_eq!(
        gate.request(enroll.as_bytes(), now),
        refused(Code::Unavailable)
    );
}

#[test]
fn wrong_proof_duplicate_load_and_expiry_are_terminal() {
    let now = Instant::now();
    let deadline = now + Duration::from_secs(1);
    for failure in [
        "wrong marker",
        "wrong challenge",
        "duplicate load",
        "expiry",
        "before delivery",
    ] {
        let mut gate = Gate::new(deadline);
        gate.initial_load_finished(now);
        let enroll = enroll(MARKER);
        assert_eq!(gate.request(enroll.as_bytes(), now), Reply::Enrolled);
        if failure == "before delivery" {
            let ack = ack(MARKER, &"0".repeat(32));
            assert_eq!(gate.request(ack.as_bytes(), now), refused(Code::Stale));
        } else {
            let proof = gate.take_delivery(now).unwrap();
            let (marker, challenge) = proof.proof();
            match failure {
                "wrong marker" => {
                    let wrong = ack(&"f".repeat(32), challenge);
                    assert_eq!(gate.request(wrong.as_bytes(), now), refused(Code::Stale));
                }
                "wrong challenge" => {
                    let first = if challenge.starts_with('0') { "1" } else { "0" };
                    let wrong_challenge = format!("{first}{}", &challenge[1..]);
                    let wrong = ack(marker, &wrong_challenge);
                    assert_eq!(gate.request(wrong.as_bytes(), now), refused(Code::Stale));
                }
                "duplicate load" => gate.initial_load_finished(now),
                "expiry" => {
                    let correct = ack(marker, challenge);
                    assert_eq!(
                        gate.request(correct.as_bytes(), deadline),
                        refused(Code::Unavailable)
                    );
                }
                _ => unreachable!(),
            }
            let correct = ack(marker, challenge);
            assert_eq!(
                gate.request(correct.as_bytes(), deadline),
                refused(Code::Unavailable)
            );
        }
        assert!(gate.take_delivery(deadline).is_none());
        assert_eq!(
            gate.workspace_request(ATTACH, CloseVerification::Off)
                .unwrap_err(),
            ProtocolError::Unavailable
        );
        assert_eq!(
            gate.request(enroll.as_bytes(), deadline),
            refused(Code::Unavailable)
        );
    }
    assert_eq!(
        refused(Code::Busy).encode(),
        r#"{"version":1,"kind":"refused","code":"busy"}"#
    );
}
