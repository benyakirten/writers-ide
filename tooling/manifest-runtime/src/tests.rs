use super::*;
use plugin_integrity::IntegrityEntry;
use sha2::{Digest, Sha256};
use std::cell::Cell;

fn source(name: &str, count: usize) -> String {
    let mut source = format!("manifest_version = 1\n[package]\nname = \"{name}\"\nversion = \"1.0.0\"\ndisplay_name = \"Package\"\ndescription = \"Test package\"\n");
    for index in 0..count {
        source.push_str(&format!("\n[[components]]\nid = \"c{index}\"\ndisplay_name = \"Component\"\ndescription = \"Test component\"\nkind = \"frontend\"\nentry = \"entry.js\"\nactivation_scope = \"project\"\nruntime_profile = \"{PROFILE}\"\ncapabilities = []\n"));
    }
    source
}

fn snapshot(source: &str, include_entry: bool) -> VerifiedPackage {
    let directory = tempfile::tempdir().unwrap();
    let mut files = vec![("manifest.toml", source.as_bytes())];
    if include_entry {
        files.push(("entry.js", b"export function activate() {}"));
    }
    // These expectations derive from test-owned literal bytes before filesystem reads.
    let entries = files.iter().map(|(path, bytes)| {
        std::fs::write(directory.path().join(path), bytes).unwrap();
        Ok::<_, String>(IntegrityEntry {
            path: (*path).into(),
            byte_length: bytes.len() as u64,
            sha256: Sha256::digest(bytes).into(),
        })
    });
    let record = IntegrityRecord::from_entries(1, entries, &limits()).unwrap();
    plugin_integrity::verify_package(directory.path(), &record, &limits()).unwrap()
}

#[test]
fn fixed_case_uses_verified_files_and_actual_resolution() {
    let first = generate().unwrap();
    assert_eq!(first, generate().unwrap());
    let value: Value = serde_json::from_slice(&first).unwrap();
    assert_eq!(value["packages"].as_array().unwrap().len(), MAX_PACKAGES);
    assert_eq!(
        value["components"].as_array().unwrap().len(),
        MAX_COMPONENTS
    );
    assert_eq!(value["caseId"], CASE_ID);
    let resolved = value["resolution"]["components"].as_array().unwrap();
    let panel = resolved
        .iter()
        .find(|value| value["componentId"] == "panel")
        .unwrap();
    let dependencies = panel["dependencies"].as_array().unwrap();
    assert_eq!(
        dependencies
            .iter()
            .find(|value| value["alias"] == "wrong-version")
            .unwrap()["issues"],
        json!([{ "code": "version-mismatch" }])
    );
    assert_eq!(
        dependencies
            .iter()
            .find(|value| value["alias"] == "selected")
            .unwrap()["binding"],
        "selected-project-lease"
    );
    assert_eq!(
        dependencies
            .iter()
            .find(|value| value["alias"] == "wrong-scope")
            .unwrap()["issues"],
        json!([{ "code": "invalid-binding" }])
    );
}

#[test]
fn package_cap_is_checked_before_any_acquisition() {
    let acquired = Cell::new(false);
    let error = produce(
        &[0; MAX_PACKAGES + 1],
        |_| {
            acquired.set(true);
            panic!("must not acquire")
        },
        |_| panic!("must not resolve"),
    )
    .unwrap_err();
    assert!(error.contains("4-package"));
    assert!(!acquired.get());
}

#[test]
fn component_exact_cap_resolves_and_overflow_never_calls_resolver() {
    let calls = Cell::new(0);
    let exact = produce(
        &[MAX_COMPONENTS],
        |count| Ok(snapshot(&source("exact", *count), true)),
        |catalog| {
            calls.set(calls.get() + 1);
            resolve(catalog, &[PROFILE]).map_err(|error| format!("{error:?}"))
        },
    )
    .unwrap();
    assert!(!exact.is_empty());
    assert_eq!(calls.get(), 1);
    let error = produce(
        &[MAX_COMPONENTS + 1],
        |count| Ok(snapshot(&source("over", *count), true)),
        |_| {
            calls.set(calls.get() + 1);
            panic!("must not resolve")
        },
    )
    .unwrap_err();
    assert!(error.contains("8-component"));
    assert_eq!(calls.get(), 1);
}

#[test]
fn malformed_manifest_and_missing_declared_resource_never_resolve() {
    for (source, include_entry, expected) in [
        (
            "manifest_version = \"1\"".to_owned(),
            true,
            "manifest_version",
        ),
        (source("missing", 1), false, "components[0].entry"),
        (
            source("styled", 1) + "styles = [\"missing.css\"]\n",
            true,
            "components[0].styles[0]",
        ),
    ] {
        let error = produce(
            &[0],
            |_| Ok(snapshot(&source, include_entry)),
            |_| panic!("must not resolve"),
        )
        .unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn producer_writer_counts_exact_encoded_bytes_without_partial_overflow() {
    let mut writer = BoundedWriter::new(MAX_JSON_BYTES);
    let exact = "é".repeat(MAX_JSON_BYTES / 2);
    writer.write_all(exact.as_bytes()).unwrap();
    assert_eq!(writer.bytes.len(), MAX_JSON_BYTES);
    assert!(writer.write_all(b"x").is_err());
    assert_eq!(writer.bytes.len(), MAX_JSON_BYTES);
    let mut writer = BoundedWriter::new(MAX_JSON_BYTES);
    assert!(writer.write_all(&vec![b'x'; MAX_JSON_BYTES + 1]).is_err());
    assert!(writer.bytes.is_empty());
    let exact_json = "é".repeat((MAX_JSON_BYTES - 2) / 2);
    let mut writer = BoundedWriter::new(MAX_JSON_BYTES);
    serde_json::to_writer(&mut writer, &exact_json).unwrap();
    assert_eq!(writer.bytes.len(), MAX_JSON_BYTES);
    let mut writer = BoundedWriter::new(MAX_JSON_BYTES);
    assert!(serde_json::to_writer(&mut writer, &(exact_json + "x")).is_err());
    assert!(writer.bytes.len() <= MAX_JSON_BYTES);
}

#[test]
fn structured_cycle_and_contract_issues_preserve_resolver_data() {
    let first = source("cycle", 1)
        + "[[components.dependencies]]\nalias = \"other\"\npackage = \"other\"\ncomponent = \"c0\"\napis = [{id = \" Exact/敏感 \", major = 9007199254740991}]\ncommands = [{alias = \"go\", id = \"run\", contract = \" ExactCommand \", major = 2}]\n";
    let second = source("other", 1)
        + "[[components.dependencies]]\nalias = \"cycle\"\npackage = \"cycle\"\ncomponent = \"c0\"\n";
    let bytes = produce(
        &[first, second],
        |source| Ok(snapshot(source, true)),
        |catalog| resolve(catalog, &[PROFILE]).map_err(|error| format!("{error:?}")),
    )
    .unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        value["resolution"]["requiredCycles"],
        json!([[identity("cycle", "c0"), identity("other", "c0")]])
    );
    assert!(value["resolution"]["requiredOrder"]
        .as_array()
        .unwrap()
        .is_empty());
    let component = &value["resolution"]["components"][0];
    assert!(component["blockers"]
        .as_array()
        .unwrap()
        .contains(&json!({"code": "required-cycle", "cycleIndex": 0})));
    let issues = component["dependencies"][0]["issues"].as_array().unwrap();
    assert!(issues.contains(
        &json!({"code": "missing-api", "id": " Exact/敏感 ", "major": 9007199254740991_u64})
    ));
    assert!(issues.contains(
        &json!({"code": "missing-command", "id": "run", "contractId": " ExactCommand ", "major": 2})
    ));
}

#[test]
fn modified_source_cannot_replace_the_developer_expectation() {
    let directory = tempfile::tempdir().unwrap();
    let original = source("original", 1);
    let record = IntegrityRecord::from_entries(
        1,
        [Ok::<_, String>(IntegrityEntry {
            path: "manifest.toml".into(),
            byte_length: original.len() as u64,
            sha256: Sha256::digest(original.as_bytes()).into(),
        })],
        &limits(),
    )
    .unwrap();
    std::fs::write(
        directory.path().join("manifest.toml"),
        original.replace("original", "modified"),
    )
    .unwrap();
    assert!(plugin_integrity::verify_package(directory.path(), &record, &limits()).is_err());
}
