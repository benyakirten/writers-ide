use super::*;
use serde_json::{json, Value};

const SERVICE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const WORKSPACE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const STATUS: &str = "cccccccccccccccccccccccccccccccc";
const REQUEST: &str = "dddddddddddddddddddddddddddddddd";
const ATTEMPT: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const FENCE: &str = "ffffffffffffffffffffffffffffffff";
const TOKEN: &str = "11111111111111111111111111111111";
const MAX_COUNTER: &str = "9223372036854775807";

fn owner_json() -> Value {
    json!({"service": SERVICE, "document": WORKSPACE})
}

fn tag_json() -> Value {
    json!({"owner": owner_json(), "request": REQUEST, "attempt": ATTEMPT,
        "fence": FENCE, "generation": MAX_COUNTER})
}

fn workspace(operation: Value) -> Value {
    json!({"version": 1, "owner": owner_json(), "operation": operation})
}

fn status(operation: Value) -> Value {
    json!({"version": 1, "document": STATUS, "operation": operation})
}

fn workspace_decodes(value: Value) -> WorkspaceRequest {
    decode_workspace(value.to_string().as_bytes()).unwrap()
}

fn status_decodes(value: Value) -> StatusRequest {
    decode_status(value.to_string().as_bytes()).unwrap()
}

#[test]
fn workspace_operations_decode() {
    use WorkspaceOperation::*;
    let attach = workspace_decodes(json!({"version": 1, "operation": {"kind": "attach"}}));
    assert_eq!(
        attach,
        WorkspaceRequest {
            owner: None,
            operation: Attach
        }
    );
    let tag = decode_tag(tag_json()).unwrap();
    let generation = Counter::ZERO;
    for (operation, expected) in [
        (json!({"kind": "read"}), Read),
        (
            json!({"kind": "fenced", "tag": tag_json(), "generation": "0"}),
            Fenced {
                tag: tag.clone(),
                generation,
            },
        ),
        (
            json!({"kind": "cancel", "tag": tag_json()}),
            Cancel { tag: tag.clone() },
        ),
        (
            json!({"kind": "accept", "tag": tag_json()}),
            Accept { tag: tag.clone() },
        ),
        (
            json!({"kind": "hostComplete", "tag": tag_json(), "success": false}),
            HostComplete {
                tag: tag.clone(),
                success: false,
            },
        ),
        (
            json!({"kind": "resumeReady", "tag": tag_json(), "generation": "0"}),
            ResumeReady {
                tag: tag.clone(),
                generation,
            },
        ),
    ] {
        let decoded = workspace_decodes(workspace(operation));
        assert_eq!(decoded.owner.as_ref(), Some(&tag.owner));
        assert_eq!(decoded.operation, expected);
    }
}

#[test]
fn status_operations_decode() {
    use StatusOperation::*;
    let connect = status_decodes(json!({"version": 1, "operation": {"kind": "connect"}}));
    assert_eq!(
        connect,
        StatusRequest {
            document: None,
            operation: Connect
        }
    );
    let tag = decode_tag(tag_json()).unwrap();
    let token = ForceToken::parse(TOKEN).unwrap();
    let warning_version = Counter::new(1).unwrap();
    for (operation, expected) in [
        (
            json!({"kind": "read", "tag": tag_json()}),
            Read { tag: tag.clone() },
        ),
        (
            json!({"kind": "keepWaiting", "tag": tag_json()}),
            KeepWaiting { tag: tag.clone() },
        ),
        (
            json!({"kind": "cancelForce", "tag": tag_json()}),
            CancelForce { tag: tag.clone() },
        ),
        (
            json!({"kind": "prepareForce", "tag": tag_json()}),
            PrepareForce { tag: tag.clone() },
        ),
        (
            json!({"kind": "confirmForce", "tag": tag_json(), "token": TOKEN, "warningVersion": "1"}),
            ConfirmForce {
                tag,
                token,
                warning_version,
            },
        ),
    ] {
        assert_eq!(
            status_decodes(status(operation)),
            StatusRequest {
                document: Some(DocumentId::parse(STATUS).unwrap()),
                operation: expected,
            }
        );
    }
}

fn invalid_workspace(value: Value) {
    assert_eq!(
        decode_workspace(value.to_string().as_bytes()),
        Err(ProtocolError::InvalidInput),
        "{value}"
    );
}

fn invalid_status(value: Value) {
    assert_eq!(
        decode_status(value.to_string().as_bytes()),
        Err(ProtocolError::InvalidInput),
        "{value}"
    );
}

#[test]
fn rejects_wrong_shape_roles_and_bindings() {
    for value in [
        json!({"version": 1, "operation": {"kind": "read"}}),
        json!({"version": 1, "owner": null, "operation": {"kind": "attach"}}),
        json!({"version": 1, "owner": [SERVICE, WORKSPACE], "operation": {"kind": "read"}}),
        json!({"version": 1, "owner": {"service": SERVICE}, "operation": {"kind": "read"}}),
        json!({"version": 1, "owner": {"service": SERVICE, "document": WORKSPACE, "label": "main"}, "operation": {"kind": "read"}}),
        json!({"version": 1, "role": "workspace", "operation": {"kind": "attach"}}),
        json!({"version": 1, "operation": {"kind": "attach", "label": "main"}}),
        json!({"version": 1, "operation": {"kind": "connect"}}),
        json!({"version": 1, "operation": ["attach"]}),
        workspace(json!({"kind": "attach"})),
        workspace(json!({"kind": "read", "tag": tag_json()})),
        workspace(json!({"kind": "prepareForce", "tag": tag_json()})),
        workspace(
            json!({"kind": "accept", "tag": [owner_json(), REQUEST, ATTEMPT, FENCE, MAX_COUNTER]}),
        ),
        workspace(
            json!({"kind": "accept", "tag": {"owner": owner_json(), "request": REQUEST, "attempt": ATTEMPT, "fence": FENCE}}),
        ),
        workspace(json!({"kind": "fenced", "tag": tag_json()})),
        workspace(json!({"kind": "hostComplete", "tag": tag_json()})),
        workspace(json!({"kind": "hostComplete", "tag": tag_json(), "success": "true"})),
    ] {
        invalid_workspace(value);
    }
    for (field, different) in [("service", STATUS), ("document", STATUS)] {
        let mut frame = workspace(json!({"kind": "cancel", "tag": tag_json()}));
        frame["operation"]["tag"]["owner"][field] = json!(different);
        invalid_workspace(frame);
    }
    for value in [
        json!({"version": 1, "operation": {"kind": "read", "tag": tag_json()}}),
        json!({"version": 1, "document": null, "operation": {"kind": "connect"}}),
        json!({"version": 1, "owner": owner_json(), "operation": {"kind": "connect"}}),
        json!({"version": 1, "operation": {"kind": "connect", "tag": tag_json()}}),
        status(json!({"kind": "connect"})),
        status(json!({"kind": "read"})),
        status(json!({"kind": "accept", "tag": tag_json()})),
        status(json!({"kind": "confirmForce", "tag": tag_json(), "token": TOKEN})),
        status(
            json!({"kind": "confirmForce", "tag": tag_json(), "token": TOKEN, "warning_version": "1"}),
        ),
    ] {
        invalid_status(value);
    }
}

#[test]
fn rejects_invalid_scalars_versions_and_missing_fields() {
    for version in [json!(0), json!(2), json!(1.0), json!("1"), Value::Null] {
        invalid_workspace(json!({"version": version, "operation": {"kind": "attach"}}));
        invalid_status(json!({"version": version, "operation": {"kind": "connect"}}));
    }
    for frame in [
        json!({"operation": {"kind": "attach"}}),
        json!({"version": 1}),
        json!({"version": 1, "operation": {}}),
    ] {
        invalid_workspace(frame);
    }
    for counter in [
        json!(1),
        json!(""),
        json!("01"),
        json!("+1"),
        json!("-1"),
        json!("1.0"),
        json!("9223372036854775808"),
        json!("１"),
    ] {
        invalid_workspace(workspace(
            json!({"kind": "resumeReady", "tag": tag_json(), "generation": counter}),
        ));
        invalid_status(status(
            json!({"kind": "confirmForce", "tag": tag_json(), "token": TOKEN, "warningVersion": counter}),
        ));
    }
    for id in [
        "",
        "a",
        "Ａ",
        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "gaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ] {
        invalid_status(status(
            json!({"kind": "confirmForce", "tag": tag_json(), "token": id, "warningVersion": "1"}),
        ));
        let mut tag = tag_json();
        tag["fence"] = json!(id);
        invalid_workspace(workspace(json!({"kind": "cancel", "tag": tag})));
    }
}

#[test]
fn rejects_duplicates_and_handles_unicode_escapes() {
    let attach = br#"{"version":1,"operation":{"\u006bind":"\u0061ttach"}}"#;
    assert_eq!(
        decode_workspace(attach).unwrap().operation,
        WorkspaceOperation::Attach
    );
    let nested = tag_json()
        .to_string()
        .replace("\"fence\":", &format!(r#""\u0066ence":"{FENCE}","fence":"#));
    let nested = format!(
        r#"{{"version":1,"owner":{},"operation":{{"kind":"accept","tag":{nested}}}}}"#,
        owner_json()
    );
    for raw in [
        r#"{"version":1,"\u0076ersion":1,"operation":{"kind":"attach"}}"#,
        r#"{"version":1,"operation":{"kind":"attach","kind":"attach"}}"#,
        r#"{"version":1,"operation":{"kind":"\ud800ttach"}}"#,
        &nested,
    ] {
        assert_eq!(
            decode_workspace(raw.as_bytes()),
            Err(ProtocolError::InvalidInput)
        );
    }
    let raw = br#"{"version":1,"operation":{"kind":"connect","\u006bind":"connect"}}"#;
    assert_eq!(decode_status(raw), Err(ProtocolError::InvalidInput));
}

#[test]
fn checks_encoded_request_limit_and_utf8() {
    let mut workspace = br#"{"version":1,"operation":{"kind":"attach"}}"#.to_vec();
    workspace.resize(CONTROL_CAP, b' ');
    assert!(decode_workspace(&workspace).is_ok());
    workspace.push(b' ');
    assert_eq!(
        decode_workspace(&workspace),
        Err(ProtocolError::LimitExceeded)
    );
    let mut status = br#"{"version":1,"operation":{"kind":"connect"}}"#.to_vec();
    status.resize(CONTROL_CAP, b' ');
    assert!(decode_status(&status).is_ok());
    status.push(b' ');
    assert_eq!(decode_status(&status), Err(ProtocolError::LimitExceeded));
    assert_eq!(
        decode_workspace(b"{\"version\":1,\"operation\":{\"kind\":\"\xff\"}}"),
        Err(ProtocolError::InvalidInput)
    );
    assert_eq!(
        decode_status(br#"{"version":1,"operation":{"kind":"connect"}}{}"#),
        Err(ProtocolError::InvalidInput)
    );
}

fn reply_json(reply: Reply) -> Value {
    let raw = encode_reply(&reply).unwrap();
    wire::preflight(&raw, CONTROL_CAP).unwrap();
    serde_json::from_slice(&raw).unwrap()
}

#[test]
fn maximal_replies_fit_and_have_exact_fields() {
    let tag = decode_tag(tag_json()).unwrap();
    let generation = tag.generation;
    let document = DocumentId::parse(STATUS).unwrap();
    let state = State {
        owner: Some(tag.owner.clone()),
        generation,
        close: Some(CloseStatus {
            tag: tag.clone(),
            outcome: CloseOutcome::Cancelled,
            phase: Phase::AwaitingDocumentDecision,
            accepted_generation: Some(generation),
            attempt: Some(tag.attempt.clone()),
            quit: false,
            reopen: false,
            host: Barrier::NotRequested,
            drain: Barrier::NotRequested,
            destroyed: false,
            failure: Some(Failure::UnexpectedDestruction),
            unfinished_termination: false,
        }),
        fenced: false,
        release: Some(tag.clone()),
        managed_starts_allowed: false,
        native_finalization_pending: false,
    };
    let expected = json!({"owner": owner_json(), "generation": MAX_COUNTER,
        "close": {"tag": tag_json(), "outcome": "cancelled", "phase": "awaiting-document-decision",
            "acceptedGeneration": MAX_COUNTER, "attempt": ATTEMPT, "quit": false, "reopen": false,
            "host": "not-requested", "drain": "not-requested", "destroyed": false,
            "failure": "unexpected-destruction", "unfinishedTermination": false},
        "fenced": false, "release": tag_json(), "managedStartsAllowed": false, "nativeFinalizationPending": false});
    assert_eq!(
        reply_json(Reply::Attached(state.clone())),
        json!({"version": 1, "body": {"kind": "attached", "state": expected}})
    );
    assert_eq!(
        reply_json(Reply::Connected {
            document: document.clone(),
            state: state.clone()
        }),
        json!({"version": 1, "body": {"kind": "connected", "document": STATUS, "state": expected}})
    );
    assert_eq!(
        reply_json(Reply::State(state)),
        json!({"version": 1, "body": {"kind": "state", "state": expected}})
    );
    let warning = ForceWarning {
        tag,
        status_document: document,
        token: ForceToken::parse(TOKEN).unwrap(),
        version: generation,
        expires_at_ms: u64::MAX,
        unfinished_cleanup: true,
    };
    assert_eq!(
        reply_json(Reply::ForceWarning(warning)),
        json!({"version": 1, "body": {"kind": "forceWarning", "warning": {
        "tag": tag_json(), "statusDocument": STATUS, "token": TOKEN, "version": MAX_COUNTER,
        "expiresAtMs": "18446744073709551615", "unfinishedCleanup": true}}})
    );
}

#[test]
fn absent_state_and_typed_refusal_are_closed() {
    let state = State {
        owner: None,
        generation: Counter::ZERO,
        close: None,
        fenced: false,
        release: None,
        managed_starts_allowed: false,
        native_finalization_pending: false,
    };
    assert_eq!(
        reply_json(Reply::State(state)),
        json!({"version": 1, "body": {"kind": "state", "state": {
        "owner": null, "generation": "0", "close": null, "fenced": false, "release": null,
        "managedStartsAllowed": false, "nativeFinalizationPending": false}}})
    );
    for (code, text) in [
        (Refusal::Invalid, "invalid"),
        (Refusal::Stale, "stale"),
        (Refusal::Busy, "busy"),
        (Refusal::Unavailable, "unavailable"),
        (Refusal::Exhausted, "exhausted"),
    ] {
        assert_eq!(
            reply_json(Reply::Refused(code)),
            json!({"version": 1, "body": {"kind": "refused", "refusal": text}})
        );
    }
}
