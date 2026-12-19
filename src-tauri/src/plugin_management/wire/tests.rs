use super::super::*;
use super::*;
use serde_json::{json, Value};

#[path = "maximum_tests.rs"]
mod maximum;

const ID: &str = "0123456789abcdef0123456789abcdef";
fn bound(operation: Value) -> Value {
    json!({"version":1,"service":ID,"document":ID,"attachment":ID,"operation":operation})
}
fn instance() -> Value {
    json!({"status":"inactive","activationId":null,"history":{"blocked":false,"setup":"not-run"},"unavailableRequiredPublications":[]})
}
fn observation() -> Value {
    json!({"generation":"0","sourceRevision":"0","planningCurrent":true,"recorderHealthy":true,"entered":false,"executionHighwater":"0","ownedExecution":null,"editorIntegration":instance(),"basicMenu":instance()})
}
fn diagnostics(text: Value) -> Value {
    json!({"global":text,"editorIntegration":text,"basicMenu":text})
}
fn report() -> Value {
    json!({"editorIntegration":{"outcome":"stopped","activationId":"ended"},"basicMenu":{"outcome":"unchanged","activationId":null},"complete":true,"diagnostics":diagnostics(Value::Null)})
}
fn saved() -> Value {
    json!({"revision":"0","editorEnabled":true,"menuEnabled":true,"blockedActivationPolicy":"automatic"})
}
fn close() -> Value {
    json!({"request":ID,"phase":"closing","documentGeneration":"0","attempt":ID,"diagnostic":null,"quit":false,"reopen":false})
}
fn reply(body: Value) -> Value {
    json!({"version":1,"service":ID,"document":ID,"attachment":ID,"body":body})
}
fn parse_value(operation: Value) -> Result<Request, ProtocolError> {
    parse(bound(operation).to_string().as_bytes())
}

#[test]
fn every_workspace_operation_and_reconnect_has_a_closed_shape() {
    let operations = vec![
        json!({"kind":"observe","observation":observation()}),
        json!({"kind":"review","request":{"kind":"choice","component":"basic-menu","enabled":false}}),
        json!({"kind":"review","request":{"kind":"retry","target":ID}}),
        json!({"kind":"review","request":{"kind":"policy","policy":"manual"}}),
        json!({"kind":"confirm","review":ID,"sequence":"1","consent":true}),
        json!({"kind":"cancelReview","review":ID}),
        json!({"kind":"result","sequence":"1"}),
        json!({"kind":"resultAck","sequence":"1","resultVersion":"0"}),
        json!({"kind":"status"}),
        json!({"kind":"prepareAck","action":ID,"executionSequence":"1","fence":ID,"generation":"0","accepted":true}),
        json!({"kind":"applied","action":ID,"executionSequence":"1","deliverySequence":"1","fence":ID,"sourceRevision":"0","report":report()}),
        json!({"kind":"statusAck","deliverySequence":"1"}),
        json!({"kind":"renew","challenge":ID,"requestSequence":"1"}),
        json!({"kind":"reconcileAction","action":ID,"executionSequence":"1","consumed":null,"observation":observation()}),
        json!({"kind":"closeDecision","request":ID,"decision":"accept","documentGeneration":"0"}),
        json!({"kind":"closeDecision","request":ID,"decision":"cancel"}),
        json!({"kind":"closeStatus","request":ID}),
        json!({"kind":"cleanupAck","attempt":ID,"fence":ID,"documentGeneration":"0","outcome":"complete","diagnostic":null}),
    ];
    for operation in operations {
        assert!(parse_value(operation.clone()).is_ok(), "{operation}");
        let fields: Vec<_> = operation.as_object().unwrap().keys().cloned().collect();
        for field in fields {
            let mut missing = operation.clone();
            missing.as_object_mut().unwrap().remove(&field);
            assert!(
                parse_value(missing).is_err(),
                "missing {field}: {operation}"
            );
        }
        let mut extra = operation;
        extra["nativeDestroyed"] = json!(true);
        assert!(parse_value(extra).is_err());
    }
    assert!(parse_reattach(
        json!({"version":1,"service":ID,"document":ID,"operation":{"kind":"reattach"}})
            .to_string()
            .as_bytes()
    )
    .is_ok());
    for field in ["role", "window", "caller", "documentGeneration"] {
        let mut raw = bound(json!({"kind":"status"}));
        raw[field] = json!(ID);
        assert!(parse(raw.to_string().as_bytes()).is_err());
    }
}

#[test]
fn nullable_fields_are_required_at_every_nested_level() {
    let operation = json!({"kind":"observe","observation":observation()});
    for path in [
        "/observation/ownedExecution",
        "/observation/editorIntegration/activationId",
        "/observation/basicMenu/activationId",
    ] {
        let mut value = operation.clone();
        let (parent, key) = path.rsplit_once('/').unwrap();
        value
            .pointer_mut(parent)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(key);
        assert!(parse_value(value).is_err(), "{path}");
    }
    for key in ["global", "editorIntegration", "basicMenu"] {
        let mut value = report();
        value["diagnostics"].as_object_mut().unwrap().remove(key);
        assert!(serde_json::from_value::<Report>(value).is_err());
    }
}

#[test]
fn descriptor_reuses_exact_shared_catalog_without_order_dependence() {
    let catalog = serde_json::to_value(Catalog::compiled()).unwrap();
    let attach = json!({"version":1,"operation":{"kind":"attach","catalog":catalog}});
    assert!(parse_attach(attach.to_string().as_bytes()).is_ok());
    let mut reordered = attach.clone();
    reordered["operation"]["catalog"]["packages"]
        .as_array_mut()
        .unwrap()
        .reverse();
    reordered["operation"]["catalog"]["components"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert!(parse_attach(reordered.to_string().as_bytes()).is_ok());
    for pointer in [
        "/operation/catalog/catalogId",
        "/operation/catalog/components/0/entry",
        "/operation/catalog/components/1/dependencies/0/alias",
    ] {
        let mut changed = attach.clone();
        *changed.pointer_mut(pointer).unwrap() = json!("foreign");
        assert!(parse_attach(changed.to_string().as_bytes()).is_err());
    }
    let mut duplicate = attach.clone();
    duplicate["operation"]["catalog"]["components"][1] =
        duplicate["operation"]["catalog"]["components"][0].clone();
    assert!(parse_attach(duplicate.to_string().as_bytes()).is_err());
    assert!(attach.to_string().len() <= CONTROL_CAP);
}

#[test]
fn preflight_rejects_duplicates_including_escaped_keys_and_unknown_subtrees() {
    for raw in [
        r#"{"a":0,"a":1}"#,
        r#"{"a":0,"\u0061":1}"#,
        r#"{"unknown":{"x":1,"x":2}}"#,
    ] {
        assert_eq!(
            preflight(raw.as_bytes(), CONTROL_CAP),
            Err(ProtocolError::InvalidInput)
        );
    }
    for raw in [
        b"{\"a\":\"\xff\"}".as_slice(),
        b"{} {}",
        b"[]",
        b"{",
        b"{\"x\":NaN}",
    ] {
        assert!(preflight(raw, CONTROL_CAP).is_err());
    }
    let valid = bound(json!({"kind":"status"})).to_string();
    let duplicate = valid.replace(
        "\"kind\":\"status\"",
        "\"kind\":\"status\",\"kind\":\"status\"",
    );
    assert_eq!(
        parse(duplicate.as_bytes()).unwrap_err(),
        ProtocolError::InvalidInput
    );
}

#[test]
fn exact_depth_field_item_and_byte_limits() {
    for (count, accepted) in [(MAX_DEPTH, true), (MAX_DEPTH + 1, false)] {
        let raw = format!("{}0{}", "{\"x\":".repeat(count), "}".repeat(count));
        assert_eq!(preflight(raw.as_bytes(), CONTROL_CAP).is_ok(), accepted);
    }
    for (count, accepted) in [(MAX_FIELDS, true), (MAX_FIELDS + 1, false)] {
        let fields: Vec<_> = (0..count).map(|i| format!("\"k{i}\":null")).collect();
        let raw = format!("{{{}}}", fields.join(","));
        assert_eq!(preflight(raw.as_bytes(), CONTROL_CAP).is_ok(), accepted);
    }
    for (count, accepted) in [(MAX_ITEMS, true), (MAX_ITEMS + 1, false)] {
        let raw = json!({"items":vec![0; count]}).to_string();
        assert_eq!(preflight(raw.as_bytes(), CONTROL_CAP).is_ok(), accepted);
    }
    let raw = bound(json!({"kind":"status"})).to_string();
    let padded = format!("{raw}{}", " ".repeat(CONTROL_CAP - raw.len()));
    assert!(parse(padded.as_bytes()).is_ok());
    assert_eq!(
        parse(format!("{padded} ").as_bytes()).unwrap_err(),
        ProtocolError::LimitExceeded
    );
    let large = format!("{raw}{}", " ".repeat(OBSERVATION_CAP));
    assert_eq!(
        parse(large.as_bytes()).unwrap_err(),
        ProtocolError::LimitExceeded
    );
}

#[test]
fn scalars_are_canonical_typed_and_utf8_byte_bounded() {
    for value in [
        json!(0),
        json!("00"),
        json!("+1"),
        json!("-1"),
        json!("1.0"),
        json!("9223372036854775808"),
        json!("١"),
    ] {
        assert!(serde_json::from_value::<Counter>(value).is_err());
    }
    assert!(serde_json::from_value::<Counter>(json!("9223372036854775807")).is_ok());
    for id in ["A".repeat(32), "a".repeat(31), "g".repeat(32)] {
        let mut value = bound(json!({"kind":"status"}));
        value["document"] = json!(id);
        assert!(parse(value.to_string().as_bytes()).is_err());
    }
    for (text, accepted) in [
        ("é".repeat(64), true),
        ("é".repeat(65), false),
        (String::new(), false),
    ] {
        assert_eq!(
            serde_json::from_value::<ActivationId>(json!(text)).is_ok(),
            accepted
        );
    }
    assert!(Diagnostic::new(&"é".repeat(256)).is_ok());
    assert!(Diagnostic::new(&"é".repeat(257)).is_err());
    assert!(
        parse_value(json!({"kind":"confirm","review":ID,"sequence":"0","consent":true})).is_err()
    );
    assert!(
        parse_value(json!({"kind":"confirm","review":ID,"sequence":"1","consent":"true"})).is_err()
    );
}

#[test]
fn observations_preserve_exact_provider_publication_and_execution_relationships() {
    let mut value = observation();
    value["editorIntegration"]["status"] = json!("active");
    value["editorIntegration"]["activationId"] = json!("command-component-activation-anything");
    value["editorIntegration"]["history"]["setup"] = json!("succeeded");
    value["basicMenu"]["unavailableRequiredPublications"] =
        json!([{"alias":"editor","activationId":"command-component-activation-anything"}]);
    assert!(parse_value(json!({"kind":"observe","observation":value})).is_ok());
    for change in [
        "wrong-provider",
        "wrong-alias",
        "provider-slot",
        "duplicate",
        "active-null",
        "owned-future",
    ] {
        let mut changed = value.clone();
        match change {
            "wrong-provider" => {
                changed["basicMenu"]["unavailableRequiredPublications"][0]["activationId"] =
                    json!("foreign")
            }
            "wrong-alias" => {
                changed["basicMenu"]["unavailableRequiredPublications"][0]["alias"] =
                    json!("anything")
            }
            "provider-slot" => {
                changed["editorIntegration"]["unavailableRequiredPublications"] =
                    changed["basicMenu"]["unavailableRequiredPublications"].clone()
            }
            "duplicate" => {
                let publication =
                    changed["basicMenu"]["unavailableRequiredPublications"][0].clone();
                changed["basicMenu"]["unavailableRequiredPublications"]
                    .as_array_mut()
                    .unwrap()
                    .push(publication);
            }
            "active-null" => changed["editorIntegration"]["activationId"] = Value::Null,
            _ => changed["ownedExecution"] = json!({"action":ID,"executionSequence":"1"}),
        }
        assert!(
            parse_value(json!({"kind":"observe","observation":changed})).is_err(),
            "{change}"
        );
    }
    let mut stopped = report();
    stopped["editorIntegration"]["activationId"] = json!("already-ended");
    assert!(serde_json::from_value::<Report>(stopped).is_ok());
}

#[test]
fn shutdown_entry_cannot_acquire_workspace_or_native_evidence_authority() {
    let operations = vec![
        json!({"kind":"connect"}),
        json!({"kind":"status","attempt":ID}),
        json!({"kind":"keepWaiting","attempt":ID}),
        json!({"kind":"prepareForce","attempt":ID}),
        json!({"kind":"cancelForce","attempt":ID}),
        json!({"kind":"confirmForce","attempt":ID,"token":ID,"warningVersion":"1"}),
    ];
    for operation in operations {
        let raw = json!({"version":1,"operation":operation}).to_string();
        assert!(parse_shutdown(raw.as_bytes()).is_ok());
        assert!(parse(raw.as_bytes()).is_err());
    }
    for operation in [
        json!({"kind":"destroyed"}),
        json!({"kind":"nativeDrainComplete"}),
        json!({"kind":"review","request":{}}),
        json!({"kind":"closeDecision","request":ID,"decision":"accept","documentGeneration":"0"}),
    ] {
        assert!(parse_shutdown(
            json!({"version":1,"operation":operation})
                .to_string()
                .as_bytes()
        )
        .is_err());
    }
}

#[test]
fn bounded_serializer_counts_worst_case_escaping_and_retained_representations() {
    for text in [
        "\0".repeat(512),
        "\\".repeat(512),
        "\"".repeat(512),
        "é".repeat(256),
    ] {
        let value = diagnostics(json!(text));
        let dto: Diagnostics = serde_json::from_value(value).unwrap();
        let expected = serde_json::to_vec(&dto).unwrap();
        assert_eq!(encode(&dto, expected.len()).unwrap(), expected);
        assert_eq!(
            encode(&dto, expected.len() - 1),
            Err(ProtocolError::LimitExceeded)
        );
        let usage = retained_usage(&dto).unwrap();
        assert_eq!(usage.encoded, expected.len());
        assert!(usage.decoded >= 1536);
        assert!(usage.total().unwrap() <= RETAINED_CAP);
    }
    assert_eq!(RESERVED_CONTROL_CAP, 224 * 1024);
    const {
        assert!(976 * 1024 <= AGGREGATE_CAP);
    }
}

#[test]
fn attached_requires_a_well_formed_initial_renewal_challenge() {
    let value = reply(json!({"kind":"attached","attached":{
        "saved":saved(),"instanceTargets":{"editorIntegration":ID,"basicMenu":ID},
        "highestReservedSequence":"9223372036854775807","nextSequence":null,
        "renewalChallenge":ID
    }}));
    let dto: Reply = serde_json::from_value(value.clone()).unwrap();
    assert!(encode_reply(&dto).unwrap().len() <= CONTROL_CAP);
    let mut missing = value.clone();
    missing["body"]["attached"]
        .as_object_mut()
        .unwrap()
        .remove("renewalChallenge");
    assert!(serde_json::from_value::<Reply>(missing).is_err());
    for challenge in [
        Value::Null,
        json!("ABCDEF0123456789abcdef0123456789"),
        json!("short"),
    ] {
        let mut invalid = value.clone();
        invalid["body"]["attached"]["renewalChallenge"] = challenge;
        assert!(serde_json::from_value::<Reply>(invalid).is_err());
    }
    let mut extra = value;
    extra["body"]["attached"]["challenge"] = json!(ID);
    assert!(serde_json::from_value::<Reply>(extra).is_err());
}

#[test]
fn reply_event_and_control_shapes_roundtrip_and_fit_caps() {
    let bodies = vec![
        json!({"kind":"attached","attached":{"saved":saved(),"instanceTargets":{"editorIntegration":null,"basicMenu":null},"highestReservedSequence":"0","nextSequence":"1","renewalChallenge":ID}}),
        json!({"kind":"expired","sequence":"1"}),
        json!({"kind":"notReserved","sequence":"1"}),
        json!({"kind":"acknowledged"}),
        json!({"kind":"renewed","requestSequence":"1","challenge":ID,"remainingLeaseMs":"20000"}),
        json!({"kind":"close","close":close()}),
        json!({"kind":"refused","refusal":{"reason":"busy","diagnostic":null}}),
    ];
    for body in bodies {
        let value: Reply = serde_json::from_value(reply(body)).unwrap();
        let raw = encode_reply(&value).unwrap();
        assert_eq!(serde_json::from_slice::<Reply>(&raw).unwrap(), value);
        assert!(raw.len() <= CONTROL_CAP);
    }
    let binding = json!({"action":ID,"executionSequence":"1","fence":ID,"expectedGeneration":"0"});
    let work = json!({"action":"start","target":ID,"activationId":null,"allowRetry":false});
    let events = vec![
        json!({"kind":"savedState","saved":saved()}),
        json!({"kind":"prepare","binding":binding,"sourceRevision":"0","expiresInMs":"5000"}),
        json!({"kind":"releasePreparation","binding":binding}),
        json!({"kind":"execute","binding":binding,"sourceRevision":"0","work":{"editorIntegration":work,"basicMenu":work}}),
        json!({"kind":"retire","attempt":ID,"fence":ID,"documentGeneration":"0"}),
        json!({"kind":"serviceUnavailable","diagnostic":null}),
        json!({"kind":"closeProgress","close":close()}),
        json!({"kind":"reconcileAction","action":ID,"executionSequence":"1"}),
    ];
    for body in events {
        let mut raw = reply(body);
        raw["deliverySequence"] = json!("1");
        let value: Event = serde_json::from_value(raw).unwrap();
        assert!(encode_event(&value).unwrap().len() <= CONTROL_CAP);
    }
}
