use super::*;
const MAX: &str = "9223372036854775807";
fn activation() -> Value {
    json!("\0".repeat(128))
}
fn diagnostic() -> Value {
    json!("\0".repeat(512))
}
fn blockers() -> Value {
    json!([
        "disabled",
        "required-provider",
        "required-publication",
        "activation-failed",
        "manual-retry",
        "static",
        "native-unavailable",
        "styles-unavailable"
    ])
}
fn max_observation() -> Value {
    let mut value = observation();
    for key in ["generation", "sourceRevision", "executionHighwater"] {
        value[key] = json!(MAX);
    }
    value["ownedExecution"] = json!({"action":ID,"executionSequence":MAX});
    for key in ["editorIntegration", "basicMenu"] {
        value[key]["status"] = json!("active");
        value[key]["activationId"] = activation();
        value[key]["history"] = json!({"blocked":true,"setup":"succeeded"});
    }
    value["basicMenu"]["unavailableRequiredPublications"] =
        json!([{"alias":"editor","activationId":activation()}]);
    value
}
fn max_report() -> Value {
    let mut value = report();
    value["diagnostics"] = diagnostics(diagnostic());
    for key in ["editorIntegration", "basicMenu"] {
        value[key] = json!({"outcome":"setup-failed","activationId":activation()});
    }
    value
}
fn max_receipt() -> Value {
    let report = max_report();
    json!({"sequence":MAX,"resultVersion":MAX,"admission":{"state":"admitted"},"durable":{"state":"unknown","kind":"transaction"},"runtime":{"state":"unfinished","outcomes":{"editorIntegration":report["editorIntegration"],"basicMenu":report["basicMenu"]}},"diagnostics":diagnostics(diagnostic())})
}
fn max_review() -> Value {
    let observation = max_observation();
    let context = json!({"before":true,"effective":true,"blockers":blockers(),"required":["editor-integration"]});
    json!({"review":ID,"sourceRevision":MAX,"generation":MAX,"expiresInMs":MAX,"plan":{
        "request":{"kind":"retry","target":ID},
        "changes":[{"component":"editor-integration","before":true,"after":false},{"component":"basic-menu","before":false,"after":true}],
        "contexts":{"editorIntegration":context,"basicMenu":context},
        "instances":{"editorIntegration":{"observed":observation["editorIntegration"],"blockers":blockers(),"action":"start"},"basicMenu":{"observed":observation["basicMenu"],"blockers":blockers(),"action":"stop"}},
        "starts":["editor-integration"],"stops":["basic-menu"],"requiresConsent":true
    }})
}
fn max_status() -> Value {
    let observation = max_observation();
    let receipt = max_receipt();
    json!({"saved":{"revision":MAX,"editorEnabled":true,"menuEnabled":true,"blockedActivationPolicy":"automatic"},"generation":MAX,"planningCurrent":false,"recorderHealthy":false,
        "editorIntegration":{"observation":observation["editorIntegration"],"target":ID,"blockers":blockers()},
        "basicMenu":{"observation":observation["basicMenu"],"target":ID,"blockers":blockers()},
        "execution":{"action":ID,"executionSequence":MAX},"currentSequence":MAX,"systemRuntime":receipt["runtime"],"diagnostics":diagnostics(diagnostic())})
}

#[test]
fn maximum_observation_applied_and_consumed_records_fit_both_reservations() {
    let observation = max_observation();
    let report = max_report();
    let consumed = json!({"action":ID,"executionSequence":MAX,"report":report});
    let operations = [
        json!({"kind":"observe","observation":observation}),
        json!({"kind":"applied","action":ID,"executionSequence":MAX,"deliverySequence":MAX,"fence":ID,"sourceRevision":MAX,"report":report}),
        json!({"kind":"reconcileAction","action":ID,"executionSequence":MAX,"consumed":consumed,"observation":observation}),
    ];
    for operation in operations {
        let raw = bound(operation).to_string();
        assert!(parse(raw.as_bytes()).is_ok(), "{}", raw.len());
        let usage = preflight(raw.as_bytes(), OBSERVATION_CAP).unwrap();
        assert!(usage.encoded <= OBSERVATION_CAP);
        assert!(usage.decoded <= OBSERVATION_CAP);
    }
    let record: ConsumedExecution = serde_json::from_value(consumed).unwrap();
    assert!(retained_usage(&record).unwrap().total().unwrap() <= RETAINED_CAP);
}

#[test]
fn maximum_review_receipt_and_status_fit_retained_and_delivery_reservations() {
    let review: Review = serde_json::from_value(max_review()).unwrap();
    let receipt: Receipt = serde_json::from_value(max_receipt()).unwrap();
    assert!(retained_usage(&review).unwrap().total().unwrap() <= RETAINED_CAP);
    assert!(retained_usage(&receipt).unwrap().total().unwrap() <= RETAINED_CAP);
    for body in [
        json!({"kind":"review","review":review}),
        json!({"kind":"receipt","receipt":receipt}),
        json!({"kind":"status","status":max_status()}),
    ] {
        let dto: Reply = serde_json::from_value(reply(body.clone())).unwrap();
        let encoded = encode_reply(&dto).unwrap();
        let usage = preflight(&encoded, REPLY_CAP).unwrap();
        assert!(usage.encoded <= REPLY_CAP && usage.decoded <= REPLY_CAP);
        assert!(usage.total().unwrap() <= 64 * 1024);
        if body["kind"] == "status" {
            let mut event = reply(body);
            event["deliverySequence"] = json!(MAX);
            let dto: Event = serde_json::from_value(event).unwrap();
            assert!(encode_event(&dto).unwrap().len() <= REPLY_CAP);
        }
    }
}

#[test]
fn maximum_small_control_replies_and_shutdown_warning_fit_four_kib() {
    let mut closing = close();
    closing["diagnostic"] = diagnostic();
    closing["documentGeneration"] = json!(MAX);
    let refusal = json!({"reason":"limit-exceeded","diagnostic":diagnostic()});
    for body in [
        json!({"kind":"close","close":closing}),
        json!({"kind":"refused","refusal":refusal}),
        json!({"kind":"renewed","requestSequence":MAX,"challenge":ID,"remainingLeaseMs":MAX}),
    ] {
        let dto: Reply = serde_json::from_value(reply(body)).unwrap();
        assert!(encode_reply(&dto).unwrap().len() <= CONTROL_CAP);
    }
    let initial: InitialRefusal =
        serde_json::from_value(json!({"version":1,"body":{"kind":"refused","refusal":refusal}}))
            .unwrap();
    assert!(encode_initial_refusal(&initial).unwrap().len() <= CONTROL_CAP);
    for body in [
        json!({"kind":"forcePrepared","attempt":ID,"token":ID,"warningVersion":MAX,"expiresInMs":MAX,"diagnostic":diagnostic()}),
        json!({"kind":"status","close":closing}),
        json!({"kind":"refused","refusal":refusal}),
        json!({"kind":"acknowledged"}),
    ] {
        let dto: ShutdownReply = serde_json::from_value(json!({"version":1,"body":body})).unwrap();
        assert!(encode_shutdown_reply(&dto).unwrap().len() <= CONTROL_CAP);
    }
    let operation = json!({"kind":"cleanupAck","attempt":ID,"fence":ID,"documentGeneration":MAX,"outcome":"failed","diagnostic":diagnostic()});
    assert!(parse_value(operation).is_ok());
}

#[test]
fn excessive_counts_duplicates_and_unknown_plan_fields_reject_without_truncation() {
    let base = max_review();
    for path in [
        "/plan/changes",
        "/plan/starts",
        "/plan/stops",
        "/plan/contexts/editorIntegration/blockers",
        "/plan/instances/basicMenu/blockers",
    ] {
        let mut value = base.clone();
        let array = value.pointer_mut(path).unwrap().as_array_mut().unwrap();
        let duplicate = array[0].clone();
        array.push(duplicate);
        assert!(serde_json::from_value::<Review>(value).is_err(), "{path}");
    }
    let mut repeated_component = base.clone();
    repeated_component["plan"]["changes"][1]["component"] =
        repeated_component["plan"]["changes"][0]["component"].clone();
    assert!(serde_json::from_value::<Review>(repeated_component).is_err());
    let mut foreign_plan = base;
    foreign_plan["plan"]["edits"] = json!([{ "databaseKey":"anything" }]);
    assert!(serde_json::from_value::<Review>(foreign_plan).is_err());
}

#[test]
fn every_admission_durable_runtime_and_outcome_tag_is_closed() {
    for state in [
        json!({"state":"preparing"}),
        json!({"state":"admitted"}),
        json!({"state":"not-admitted","reason":"stale"}),
    ] {
        assert!(serde_json::from_value::<Admission>(state).is_ok());
    }
    for state in [
        json!({"state":"not-attempted"}),
        json!({"state":"not-needed"}),
        json!({"state":"pending"}),
        json!({"state":"saved","revision":MAX}),
        json!({"state":"conflict"}),
        json!({"state":"known-failed"}),
        json!({"state":"unknown","kind":"transaction"}),
        json!({"state":"unknown","kind":"completion"}),
    ] {
        assert!(serde_json::from_value::<Durable>(state).is_ok());
    }
    for outcome in [
        "unchanged",
        "started",
        "stopped",
        "blocked",
        "setup-failed",
        "departed",
        "unfinished",
    ] {
        assert!(serde_json::from_value::<ComponentOutcome>(
            json!({"outcome":outcome,"activationId":activation()})
        )
        .is_ok());
    }
    assert!(
        serde_json::from_value::<Durable>(json!({"state":"unknown","kind":"success"})).is_err()
    );
    assert!(serde_json::from_value::<Runtime>(json!({"state":"complete","outcomes":{"editorIntegration":{"outcome":"started","activationId":null},"basicMenu":{"outcome":"unchanged","activationId":null}}})).is_ok());
}

#[test]
fn maximum_execution_and_control_events_fit_their_delivery_reservations() {
    let binding = json!({"action":ID,"executionSequence":MAX,"fence":ID,"expectedGeneration":MAX});
    let work = json!({"action":"start","target":ID,"activationId":activation(),"allowRetry":true});
    let mut closing = close();
    closing["diagnostic"] = diagnostic();
    closing["documentGeneration"] = json!(MAX);
    let bodies = [
        json!({"kind":"prepare","binding":binding,"sourceRevision":MAX,"expiresInMs":MAX}),
        json!({"kind":"releasePreparation","binding":binding}),
        json!({"kind":"execute","binding":binding,"sourceRevision":MAX,"work":{"editorIntegration":work,"basicMenu":work}}),
        json!({"kind":"retire","attempt":ID,"fence":ID,"documentGeneration":MAX}),
        json!({"kind":"serviceUnavailable","diagnostic":diagnostic()}),
        json!({"kind":"closeProgress","close":closing}),
        json!({"kind":"reconcileAction","action":ID,"executionSequence":MAX}),
    ];
    for body in bodies {
        let mut value = reply(body);
        value["deliverySequence"] = json!(MAX);
        let dto: Event = serde_json::from_value(value).unwrap();
        // Even the largest execution message fits the small cap in this catalog.
        let bytes = encode_event(&dto).unwrap();
        let usage = preflight(&bytes, CONTROL_CAP).unwrap();
        assert!(usage.decoded <= CONTROL_CAP);
    }
}

#[test]
fn observation_and_applied_input_caps_include_the_complete_envelope() {
    for operation in [
        json!({"kind":"observe","observation":max_observation()}),
        json!({"kind":"applied","action":ID,"executionSequence":MAX,"deliverySequence":MAX,"fence":ID,"sourceRevision":MAX,"report":max_report()}),
    ] {
        let raw = bound(operation).to_string();
        let padded = format!("{raw}{}", " ".repeat(OBSERVATION_CAP - raw.len()));
        assert!(parse(padded.as_bytes()).is_ok());
        assert_eq!(
            parse(format!("{padded} ").as_bytes()).unwrap_err(),
            ProtocolError::LimitExceeded
        );
    }
    let mut overlong = max_report();
    overlong["diagnostics"]["global"] = json!("é".repeat(257));
    assert!(parse_value(json!({"kind":"applied","action":ID,"executionSequence":MAX,"deliverySequence":MAX,"fence":ID,"sourceRevision":MAX,"report":overlong})).is_err());
}

#[test]
fn changed_consumed_execution_is_not_evidence_for_a_different_action() {
    let base = json!({"kind":"reconcileAction","action":ID,"executionSequence":MAX,"consumed":{"action":ID,"executionSequence":MAX,"report":max_report()},"observation":max_observation()});
    assert!(parse_value(base.clone()).is_ok());
    for (field, value) in [
        ("action", json!("f".repeat(32))),
        ("executionSequence", json!("1")),
    ] {
        let mut changed = base.clone();
        changed["consumed"][field] = value;
        assert!(parse_value(changed).is_err());
    }
    let mut missing = base;
    missing["observation"]["executionHighwater"] = json!("0");
    missing["observation"]["ownedExecution"] = Value::Null;
    assert!(parse_value(missing).is_err());
}
