//! Opt-in differential tests. Expected semantics come from the independently built
//! TypeScript planner, never from `semantic` or the bundled adapter's graph builder.
use super::{preview, recheck, WriteIntent};
use crate::plugin_integrity::IntegrityLimits;
use crate::plugin_management::{wire, Component, InstanceId};
use crate::plugin_registry::{
    BlockedActivationPolicy, BundledComponent, BundledManagementRead, Registry, RegistryCapacity,
    RegistryLimits,
};
use serde_json::{json, Value};
use std::io::Read;

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

fn native_read() -> BundledManagementRead {
    let directory = tempfile::tempdir().unwrap();
    let limits = RegistryLimits {
        integrity: IntegrityLimits::default(),
        max_rows: 100,
        max_snapshot_bytes: 1024 * 1024,
        max_text_bytes: 65536,
        max_location_bytes: 4096,
        max_review_items: 100,
    };
    let capacity = RegistryCapacity::with_observers(4, 4, 4).unwrap();
    let session = run(Registry::create(
        directory.path().join("parity.sqlite"),
        limits,
        capacity,
    ))
    .unwrap();
    run(session.handle.ensure_bundled_configuration()).unwrap();
    let read = run(session.handle.read_bundled_management())
        .unwrap()
        .unwrap();
    run(session.owner.shutdown()).unwrap();
    read
}

fn component(value: &str) -> Component {
    match value {
        "editorIntegration" => Component::EditorIntegration,
        "basicMenu" => Component::BasicMenu,
        _ => panic!("unknown parity component: {value}"),
    }
}

fn write_value(write: &WriteIntent) -> Value {
    match write {
        WriteIntent::None => json!({"kind":"none"}),
        WriteIntent::Choices(edits) => {
            let edits: Vec<_> = edits
                .iter()
                .map(|edit| {
                    let component = match edit.component {
                        BundledComponent::EditorIntegration => "editor-integration",
                        BundledComponent::BasicMenu => "basic-menu",
                    };
                    json!({"component":component,"expected":edit.expected,"enabled":edit.enabled})
                })
                .collect();
            json!({"kind":"choices","edits":edits})
        }
        WriteIntent::Policy { expected, policy } => {
            fn name(policy: &BlockedActivationPolicy) -> &'static str {
                match policy {
                    BlockedActivationPolicy::Automatic => "automatic",
                    BlockedActivationPolicy::Manual => "manual",
                }
            }
            json!({"kind":"policy","expected":name(expected),"policy":name(policy)})
        }
    }
}

#[test]
#[ignore = "explicit Node-built TypeScript reference input required; run bundled-planner-parity.test.mjs"]
fn typescript_reference_cases() {
    const MAX_BYTES: u64 = 16 * 1024 * 1024;
    let path = std::env::var_os("BUNDLED_PLANNER_PARITY_INPUT")
        .expect("explicit BUNDLED_PLANNER_PARITY_INPUT path required");
    let file = std::fs::File::open(path).unwrap();
    assert!(file.metadata().unwrap().is_file());
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).unwrap();
    assert!(
        bytes.len() as u64 <= MAX_BYTES,
        "parity input exceeds bound"
    );
    let input: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(input["reference"], "TypeScript EnablementPlanner");
    let cases = input["cases"].as_array().unwrap();
    assert!((100..=4096).contains(&cases.len()));
    let base = native_read();
    let catalog = wire::Catalog::compiled();
    for (index, case) in cases.iter().enumerate() {
        let name = case["name"].as_str().unwrap();
        let mut read = base.clone();
        // Only fixture choices/policy vary. Preserve the real native read's stamp.
        read.choices.editor_enabled = case["choices"]["editorIntegration"].as_bool().unwrap();
        read.choices.menu_enabled = case["choices"]["basicMenu"].as_bool().unwrap();
        read.blocked_activation_policy = match case["policy"].as_str().unwrap() {
            "automatic" => BlockedActivationPolicy::Automatic,
            "manual" => BlockedActivationPolicy::Manual,
            _ => panic!("unknown policy in {name}"),
        };
        // Different native-owned handles in every case prevent a fixed-slot Retry
        // implementation from accidentally satisfying the reference projection.
        let targets = wire::InstanceTargets {
            editor_integration: wire::Nullable(Some(
                InstanceId::parse(&format!("{:032x}", index * 2 + 1)).unwrap(),
            )),
            basic_menu: wire::Nullable(Some(
                InstanceId::parse(&format!("{:032x}", index * 2 + 2)).unwrap(),
            )),
        };
        let observation: wire::Observation = serde_json::from_value(json!({
            "generation":"0", "sourceRevision":read.choices.stamp.revision().value().to_string(),
            "planningCurrent":true, "recorderHealthy":true, "entered":false,
            "executionHighwater":"0", "ownedExecution":null,
            "editorIntegration":case["observed"]["editorIntegration"],
            "basicMenu":case["observed"]["basicMenu"]
        }))
        .unwrap();
        let mut request = case["request"].clone();
        let system = request["kind"] == "recheck";
        if request["kind"] == "retry" {
            let target = match component(request["target"].as_str().unwrap()) {
                Component::EditorIntegration => &targets.editor_integration,
                Component::BasicMenu => &targets.basic_menu,
            };
            request["target"] = serde_json::to_value(target).unwrap();
        }
        let mut actual = if system {
            let result = recheck(&catalog, &read, &observation, &targets)
                .unwrap_or_else(|error| panic!("{name}: {error:?}"));
            result
                .capture
                .validate_current(&read, &observation, &targets)
                .unwrap();
            json!({
                "contexts":result.contexts, "instances":result.instances,
                "starts":result.starts, "stops":result.stops, "work":result.work
            })
        } else {
            let request: wire::ReviewRequest = serde_json::from_value(request).unwrap();
            let result = preview(&catalog, &read, &observation, &targets, &request)
                .unwrap_or_else(|error| panic!("{name}: {error:?}"));
            result
                .capture
                .validate_current(&read, &observation, &targets)
                .unwrap();
            json!({"plan":result.plan,"work":result.work,"write":write_value(&result.write)})
        };
        for key in ["editorIntegration", "basicMenu"] {
            let target = match component(key) {
                Component::EditorIntegration => &targets.editor_integration,
                Component::BasicMenu => &targets.basic_menu,
            };
            assert_eq!(
                actual["work"][key]["target"],
                serde_json::to_value(target).unwrap(),
                "{name}"
            );
            actual["work"][key]["target"] = json!(key);
        }
        if actual["plan"]["request"]["kind"] == "retry" {
            actual["plan"]["request"]["target"] = case["request"]["target"].clone();
        }
        assert_eq!(actual, case["expected"], "TypeScript/native parity: {name}");
    }
    println!(
        "Verified {} independent TypeScript bundled planner cases",
        cases.len()
    );
}
