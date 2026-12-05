use super::*;
use std::future::Future;

fn limits() -> RegistryLimits {
    RegistryLimits {
        integrity: integrity_limits(),
        max_rows: 1024,
        max_snapshot_bytes: 1024 * 1024,
        max_text_bytes: 4096,
        max_location_bytes: 4096,
        max_review_items: 100,
    }
}
fn run<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}
fn prepare() -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("registry.sqlite");
    let session = run(Registry::create(
        path.clone(),
        limits(),
        RegistryCapacity::with_observers(16, 8, 8).unwrap(),
    ))
    .unwrap();
    run(session.owner.shutdown()).unwrap();
    seed(&path, limits()).unwrap();
    (directory, path)
}
fn open(path: &Path) -> RegistrySession {
    run(Registry::open(
        path.to_owned(),
        limits(),
        RegistryCapacity::with_observers(16, 8, 8).unwrap(),
    ))
    .unwrap()
}
fn identity(component: &str) -> Value {
    json!({"packageId": PACKAGE_ID, "componentId": component})
}
fn request(component: &str, project: Option<&str>, choice: &str) -> Value {
    if let Some(project) = project {
        json!({"kind": "project-choice", "component": identity(component), "projectId": project, "choice": choice})
    } else {
        json!({"kind": "application-choice", "component": identity(component), "choice": choice})
    }
}
fn change(component: &str, project: Option<&str>, before: &str, after: &str) -> Value {
    json!({"component": identity(component), "projectId": project, "before": before,
        "after": after, "reason": "requested"})
}
#[test]
fn closed_seed_roundtrip_and_complete_wire_projection() {
    let (_directory, path) = prepare();
    assert!(seed(&path, limits()).is_err());
    let session = open(&path);
    let captured = run(capture(&session.handle)).unwrap();
    assert_eq!(captured.catalog_id, fixture_catalog_id().unwrap());
    assert_eq!(
        captured.planning["catalog"]["components"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
    assert_eq!(captured.planning["projects"].as_array().unwrap().len(), 3);
    assert_eq!(captured.planning["windows"], json!([]));
    assert_eq!(captured.planning["instances"], json!([]));
    assert_eq!(captured.planning["source"]["revision"], "0");
    assert_eq!(captured.planning["overrides"].as_array().unwrap().len(), 15);
    assert_eq!(captured.project("project-3").unwrap().0, ProjectId(3));
    assert!(captured.project("3").is_err());
    let serialized = serde_json::to_string(&captured.planning).unwrap();
    assert!(!serialized.contains("path_bytes"));
    assert!(!serialized.contains("enablement-project-"));
    println!("fixture catalog identity: {}", captured.catalog_id);
    run(session.owner.shutdown()).unwrap();
}
#[test]
fn exact_selected_identity_version_fingerprint_component_scope_and_requirements_reject() {
    let (_directory, path) = prepare();
    let session = open(&path);
    let durable = run(session.handle.read_enablement()).unwrap();
    let (verified, manifest) = acquire().unwrap();
    for mutate in [
        |value: &mut EnablementSnapshot| value.packages[0].canonical_id = "other".into(),
        |value: &mut EnablementSnapshot| value.packages[0].artifact.id = ArtifactId([0; 16]),
        |value: &mut EnablementSnapshot| value.packages[0].artifact.version = "1.0.0+other".into(),
        |value: &mut EnablementSnapshot| value.packages[0].artifact.fingerprint = [0; 32],
        |value: &mut EnablementSnapshot| value.packages[0].components[0].local_id = "other".into(),
        |value: &mut EnablementSnapshot| {
            value.packages[0].components[0].scope = ActivationScope::Project
        },
        |value: &mut EnablementSnapshot| {
            value.packages[0].components[0]
                .requirements
                .push(NativePermission::ExternalOpen)
        },
        |value: &mut EnablementSnapshot| {
            value.packages[0].components.pop();
        },
    ] {
        let mut altered = durable.clone();
        mutate(&mut altered);
        assert!(check_selected(&altered, &manifest, &verified).is_err());
    }
    let details = run(session
        .handle
        .package_details(durable.packages[0].artifact.package))
    .unwrap();
    check_declarations(&durable, &manifest, &details).unwrap();
    for mutate in [
        |value: &mut PackageDetails| value.artifacts[0].components[0].display_name = "wrong".into(),
        |value: &mut PackageDetails| value.artifacts[0].components[0].default_enabled = false,
        |value: &mut PackageDetails| {
            value.artifacts[0].components.pop();
        },
    ] {
        let mut altered = details.clone();
        mutate(&mut altered);
        assert!(check_declarations(&durable, &manifest, &altered).is_err());
    }
    run(session.owner.shutdown()).unwrap();
}
#[test]
fn scope_acknowledgement_does_not_bypass_gate_and_native_styles_profile_stay_blocked() {
    let (_directory, path) = prepare();
    let session = open(&path);
    let captured = run(capture(&session.handle)).unwrap();
    let component = captured.durable.packages[0]
        .components
        .iter()
        .find(|component| component.local_id == "unreviewed")
        .unwrap();
    assert!(component.acknowledgement.is_some());
    assert!(component.blocker.is_some());
    let gates = captured.planning["prerequisites"].as_array().unwrap();
    let unreviewed = gates
        .iter()
        .find(|row| row["componentId"] == "unreviewed")
        .unwrap();
    assert!(unreviewed["blockers"]
        .as_array()
        .unwrap()
        .contains(&json!("scope-review")));
    let provider = gates
        .iter()
        .find(|row| row["componentId"] == "provider")
        .unwrap();
    assert_eq!(provider["blockers"], json!([]));
    let components = captured.planning["catalog"]["components"]
        .as_array()
        .unwrap();
    let native = components
        .iter()
        .find(|row| row["componentId"] == "native")
        .unwrap();
    assert_eq!(
        native["permissions"],
        json!([{"operation":"project.files.read","resource":"project"}])
    );
    let styles = components
        .iter()
        .find(|row| row["componentId"] == "styles")
        .unwrap();
    assert_eq!(styles["styles"], json!(["blocked.css"]));
    let resolved = captured.planning["catalog"]["resolution"]["components"]
        .as_array()
        .unwrap();
    let profile = resolved
        .iter()
        .find(|row| row["componentId"] == "profile")
        .unwrap();
    assert_eq!(profile["blockers"][0]["code"], "unsupported-profile");
    run(session.owner.shutdown()).unwrap();
}
#[test]
fn permission_gate_uses_native_coverage_and_denial_precedence() {
    let (_directory, path) = prepare();
    let session = open(&path);
    let mut durable = run(session.handle.read_enablement()).unwrap();
    let (verified, manifest) = acquire().unwrap();
    let native = durable.packages[0]
        .components
        .iter_mut()
        .find(|component| component.local_id == "native")
        .unwrap();
    native.decisions[0].recovered = Some((true, true));
    let baseline = project(durable.clone(), manifest.clone(), verified).unwrap();
    let permission_gate = |value: &Value| {
        value["prerequisites"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["componentId"] == "native" && row["projectId"] == "project-1")
            .unwrap()["blockers"]
            .as_array()
            .unwrap()
            .contains(&json!("permission"))
    };
    assert!(permission_gate(&baseline.planning));
    let native = durable.packages[0]
        .components
        .iter_mut()
        .find(|component| component.local_id == "native")
        .unwrap();
    native.decisions[0].approval = Some(ApprovalSource::Explicit);
    let (verified, _) = acquire().unwrap();
    let approved = project(durable.clone(), manifest.clone(), verified).unwrap();
    assert!(!permission_gate(&approved.planning));
    // Native permission coverage does not supply an implementation or native context.
    assert!(
        approved.planning["catalog"]["components"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["componentId"] == "native")
            .unwrap()["permissions"]
            .as_array()
            .unwrap()
            .len()
            == 1
    );
    let native = durable.packages[0]
        .components
        .iter_mut()
        .find(|component| component.local_id == "native")
        .unwrap();
    native.decisions[1].denied = true;
    let (verified, _) = acquire().unwrap();
    let denied = project(durable, manifest, verified).unwrap();
    assert!(permission_gate(&denied.planning));
    run(session.owner.shutdown()).unwrap();
}
#[test]
fn raw_choice_mapping_and_nonempty_storage_noop_advance_revision() {
    let (_directory, path) = prepare();
    let session = open(&path);
    let captured = run(capture(&session.handle)).unwrap();
    let changes = json!([change("required", Some("project-1"), "inherit", "disabled")]);
    let edits = captured
        .edits(
            &changes,
            &request("required", Some("project-1"), "disabled"),
        )
        .unwrap();
    assert_eq!(edits[0].expected, None);
    assert_eq!(edits[0].enabled, Some(false));
    let changes = json!([change("required", Some("project-2"), "disabled", "inherit")]);
    let edits = captured
        .edits(&changes, &request("required", Some("project-2"), "inherit"))
        .unwrap();
    assert_eq!(edits[0].expected, Some(false));
    assert_eq!(edits[0].enabled, None);
    let edits = captured
        .edits(&json!([]), &request("provider", None, "enabled"))
        .unwrap();
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].expected, Some(true));
    assert_eq!(edits[0].enabled, Some(true));
    run(session
        .handle
        .apply_enablement_batch(captured.durable.stamp.clone(), edits))
    .unwrap();
    let after = run(capture(&session.handle)).unwrap();
    assert_eq!(after.planning["source"]["revision"], "1");
    let noop = after
        .edits(
            &json!([]),
            &request("required", Some("project-1"), "inherit"),
        )
        .unwrap();
    assert_eq!(noop[0].expected, None);
    assert_eq!(noop[0].enabled, None);
    assert!(after
        .edits(
            &json!([]),
            &request("required", Some("project-2"), "inherit")
        )
        .is_err());
    assert!(after
        .edits(
            &json!([change("required", Some("project-1"), "enabled", "disabled")]),
            &request("required", Some("project-1"), "disabled")
        )
        .is_err());
    assert!(after
        .edits(
            &json!([change("provider", Some("project-1"), "inherit", "disabled")]),
            &request("provider", Some("project-1"), "disabled")
        )
        .is_err());
    assert!(after
        .edits(&json!([]), &request("provider", None, "inherit"))
        .is_err());
    let unconfigured = after
        .edits(
            &json!([change("styles", None, "unconfigured", "enabled")]),
            &request("styles", None, "enabled"),
        )
        .unwrap();
    assert_eq!(unconfigured[0].expected, None);
    assert!(after
        .edits(&json!([]), &json!({"kind":"retry"}))
        .unwrap()
        .is_empty());
    assert_eq!(
        policy(&json!("manual")).unwrap(),
        BlockedActivationPolicy::Manual
    );
    assert!(policy(&json!(0)).is_err());
    run(session.owner.shutdown()).unwrap();
}
#[test]
fn native_revision_stays_an_exact_string_above_javascript_safe_integer() {
    let (_directory, path) = prepare();
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection.execute_batch("UPDATE host_settings SET enablement_review_revision=9223372036854775806,blocked_activation_policy='manual'").unwrap();
    connection.close().unwrap();
    let session = open(&path);
    let captured = run(capture(&session.handle)).unwrap();
    assert_eq!(
        captured.planning["source"]["revision"],
        "9223372036854775806"
    );
    assert_eq!(captured.planning["retryPolicy"], "manual");
    run(session.owner.shutdown()).unwrap();
}

#[test]
fn candidate_bytes_cannot_regenerate_trust_and_tight_limits_rollback_seed() {
    let candidate = tempfile::tempdir().unwrap();
    for (name, bytes) in FILES {
        std::fs::write(candidate.path().join(name), bytes).unwrap();
    }
    acquire_at(candidate.path()).unwrap();
    std::fs::write(candidate.path().join("provider.js"), "changed callback").unwrap();
    assert!(acquire_at(candidate.path()).is_err());
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("registry.sqlite");
    let session = run(Registry::create(
        path.clone(),
        limits(),
        RegistryCapacity::with_observers(16, 8, 8).unwrap(),
    ))
    .unwrap();
    run(session.owner.shutdown()).unwrap();
    let mut tight = limits();
    tight.max_rows = 20;
    assert!(seed(&path, tight).is_err());
    seed(&path, limits()).unwrap();
    assert!(seed(&directory.path().join("missing.sqlite"), limits()).is_err());
    assert!(!directory.path().join("missing.sqlite").exists());
}
