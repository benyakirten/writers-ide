use super::*;

fn fixture() -> Value {
    let id = json!({"packageId":"fixture","componentId":"provider"});
    let declaration = json!({"packageId":"fixture","componentId":"provider","displayName":"Provider","description":"Fixture provider","scope":"application","entry":"entry.js","styles":[],"runtimeProfile":"fixture-v1","defaultEnabled":true,"capabilities":[],"permissions":[],"provides":[],"commands":[],"dependencies":[]});
    json!({
        "complete":true,"source":{"association":"source","revision":1},
        "catalog":{"schemaVersion":1,"caseId":"native-tests","supportedProfiles":["fixture-v1"],
            "fingerprints":[{"packageId":"fixture","sha256":"a".repeat(64)}],
            "packages":[{"packageId":"fixture","version":"1.0.0","displayName":"Fixture","description":"Native tests"}],
            "components":[declaration],
            "resolution":{"components":[{"packageId":"fixture","componentId":"provider","blockers":[],"dependencies":[]}],"requiredOrder":[id],"requiredCycles":[]}},
        "artifacts":[{"packageId":"fixture","artifactId":"artifact","version":"1.0.0","fingerprint":"a".repeat(64)}],
        "projects":[],"windows":[{"id":"window","name":"Window","openings":[]}],
        "applications":[{"packageId":"fixture","componentId":"provider","choice":"enabled"}],"overrides":[],
        "prerequisites":[{"packageId":"fixture","componentId":"provider","projectId":null,"blockers":[]}],
        "instances":[{"packageId":"fixture","componentId":"provider","projectId":null,"windowId":"window","openingId":null,"status":"inactive","activationId":null,"unavailableRequiredPublications":[],"history":{"blocked":false,"setup":"not-run"}}],
        "retryPolicy":"automatic"
    })
}

#[test]
fn enablement_planner_start_and_setup_failure_retry() {
    let mut snapshot = fixture();
    let recheck = json!({"kind":"recheck"});
    let result = preview(&snapshot, &recheck).unwrap();
    assert_eq!(result["starts"].as_array().unwrap().len(), 1);
    snapshot["instances"][0]["history"]["setup"] = json!("failed");
    assert!(preview(&snapshot, &recheck).unwrap()["starts"]
        .as_array()
        .unwrap()
        .is_empty());
    let retry = json!({"kind":"retry","instance":instance_target(&snapshot["instances"][0])});
    assert_eq!(
        preview(&snapshot, &retry).unwrap()["starts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    snapshot["prerequisites"][0]["blockers"] = json!(["permission"]);
    assert!(preview(&snapshot, &retry).unwrap()["starts"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn enablement_planner_manual_history_and_noop() {
    let mut snapshot = fixture();
    snapshot["retryPolicy"] = json!("manual");
    snapshot["instances"][0]["history"]["blocked"] = json!(true);
    let result = preview(&snapshot, &json!({"kind":"recheck"})).unwrap();
    assert_eq!(
        result["instances"][0]["blockers"],
        json!([{"code":"manual-retry"}])
    );
    let request = json!({"kind":"application-choice","component":identity(&snapshot["applications"][0]),"choice":"enabled"});
    assert_eq!(preview(&snapshot, &request).unwrap()["changes"], json!([]));
}

#[test]
fn enablement_planner_rejects_incomplete_duplicate_unknown_and_stale_data() {
    let original = fixture();
    let recheck = json!({"kind":"recheck"});
    for field in [
        "complete",
        "source",
        "catalog",
        "artifacts",
        "projects",
        "windows",
        "applications",
        "overrides",
        "prerequisites",
        "instances",
        "retryPolicy",
    ] {
        let mut snapshot = original.clone();
        snapshot.as_object_mut().unwrap().remove(field);
        assert!(preview(&snapshot, &recheck).is_err(), "missing {field}");
    }
    let mut snapshot = original.clone();
    snapshot["instances"] = json!([]);
    assert!(preview(&snapshot, &recheck).is_err());
    let mut snapshot = original.clone();
    snapshot["applications"]
        .as_array_mut()
        .unwrap()
        .push(original["applications"][0].clone());
    assert!(preview(&snapshot, &recheck).is_err());
    let mut snapshot = original.clone();
    snapshot["source"]["revision"] = json!(SAFE_INTEGER + 1);
    assert!(preview(&snapshot, &recheck).is_err());
    let mut snapshot = original.clone();
    snapshot["artifacts"][0]["version"] = json!("2.0.0");
    assert!(preview(&snapshot, &recheck).is_err());
    assert!(preview(&original, &json!({"kind":"recheck","extra":true})).is_err());
    let mut stale = instance_target(&original["instances"][0]);
    stale["windowId"] = json!("old-window");
    assert!(preview(&original, &json!({"kind":"retry","instance":stale})).is_err());
}

#[test]
fn enablement_planner_required_graph_orders_starts_and_cascade_without_rewriting_consumers() {
    let mut snapshot = fixture();
    for field in ["applications", "prerequisites", "instances"] {
        let mut consumer = snapshot[field][0].clone();
        consumer["componentId"] = json!("consumer");
        snapshot[field].as_array_mut().unwrap().push(consumer);
    }
    let mut consumer = snapshot["catalog"]["components"][0].clone();
    consumer["componentId"] = json!("consumer");
    consumer["dependencies"] = json!([{
        "alias":"provider", "provider":{"packageId":"fixture","componentId":"provider"},
        "version":null,"optional":false,"binding":"instance","apis":[],"commands":[]
    }]);
    snapshot["catalog"]["components"]
        .as_array_mut()
        .unwrap()
        .push(consumer);
    snapshot["catalog"]["resolution"]["components"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "packageId":"fixture","componentId":"consumer","blockers":[],
            "dependencies":[{"alias":"provider","binding":"same-window","issues":[]}]
        }));
    snapshot["catalog"]["resolution"]["requiredOrder"]
        .as_array_mut()
        .unwrap()
        .push(json!({"packageId":"fixture","componentId":"consumer"}));
    for row in snapshot["applications"].as_array_mut().unwrap() {
        row["choice"] = json!("disabled");
    }
    let request = json!({"kind":"application-choice","component":{"packageId":"fixture","componentId":"consumer"},"choice":"enabled"});
    let result = preview(&snapshot, &request).unwrap();
    assert_eq!(result["changes"].as_array().unwrap().len(), 2);
    assert_eq!(result["starts"][0]["componentId"], "provider");
    assert_eq!(result["starts"][1]["componentId"], "consumer");
    assert_eq!(result["requiresConsent"], true);
    for row in snapshot["applications"].as_array_mut().unwrap() {
        row["choice"] = json!("enabled");
    }
    for (index, row) in snapshot["instances"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        row["status"] = json!("active");
        row["activationId"] = json!(format!("activation-{index}"));
        row["history"]["setup"] = json!("succeeded");
    }
    let request = json!({"kind":"application-choice","component":{"packageId":"fixture","componentId":"provider"},"choice":"disabled"});
    let result = preview(&snapshot, &request).unwrap();
    assert_eq!(result["changes"].as_array().unwrap().len(), 1);
    assert_eq!(result["stops"][0]["componentId"], "consumer");
    assert_eq!(result["stops"][1]["componentId"], "provider");
    assert_eq!(result["requiresConsent"], true);
}

#[test]
fn enablement_planner_json_number_representations_match_javascript() {
    let mut snapshot = fixture();
    snapshot["catalog"]["schemaVersion"] = json!(1.0);
    snapshot["source"]["revision"] = json!(-0.0);
    let result = preview(&snapshot, &json!({"kind":"recheck"})).unwrap();
    assert_eq!(result["source"]["revision"], json!(0));
    snapshot["catalog"]["components"][0]["provides"] = json!([
        {"id":"api","major":1}, {"id":"api","major":1.0}
    ]);
    assert!(preview(&snapshot, &json!({"kind":"recheck"})).is_err());
}

#[test]
fn enablement_planner_observation_and_encoded_bounds() {
    let mut snapshot = fixture();
    snapshot["instances"][0]["status"] = json!("active");
    assert!(preview(&snapshot, &json!({"kind":"recheck"})).is_err());
    snapshot["instances"][0]["activationId"] = json!("activation");
    snapshot["instances"][0]["history"]["setup"] = json!("succeeded");
    assert!(preview(&snapshot, &json!({"kind":"recheck"})).is_ok());
    assert!(serialize_bounded(&json!("x".repeat(1024)), 1024).is_err());
    assert_eq!(serialize_bounded(&json!("x"), 3).unwrap(), b"\"x\"");
}
