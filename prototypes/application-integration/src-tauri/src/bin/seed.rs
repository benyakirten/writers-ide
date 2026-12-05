#![allow(dead_code, unused_imports)]
#[cfg(test)]
use application_integration_fixture::enablement_campaign;
#[path = "../owned.rs"]
mod owned;
#[path = "../../../../../src-tauri/src/plugin_integrity/mod.rs"]
mod plugin_integrity;
#[path = "../../../../../src-tauri/src/plugin_manifest/mod.rs"]
mod plugin_manifest;
#[path = "../seed_modules.rs"]
mod plugin_registry;
#[path = "../upgrade_data.rs"]
mod upgrade_data;
fn main() {
    let result = owned::OwnedParent::arguments().and_then(|parent| {
        if parent.inspect || parent.resource_denial_policy || parent.shutdown_scenario.is_some() {
                    return Err("seed accepts only --parent and --run-id".into());
                }
        if let Some(scenario) = parent.enablement_scenario {
                    plugin_registry::seed_enablement(&parent.root())?;
                    println!("APPLICATION_INTEGRATION_SEED {}", serde_json::json!({"schema":3,"campaign":"enablement","scenario":scenario.name(),"runId":parent.run_id,"closed":true,"preseeded":true,"publicationAttempted":false}));
                    return Ok(());
                }
                if let Some(scenario) = parent.upgrade_scenario {
                    plugin_registry::seed_input(&parent.root(), Some(scenario)).map_err(|e| e.to_string())?;
                    upgrade_data::seed_evidence(&parent.parent, scenario).map_err(|e| e.to_string())?;
                    println!("APPLICATION_INTEGRATION_SEED {}", serde_json::json!({"version":1,"runId":parent.run_id,"upgradeScenario":scenario.name(),"schema":if scenario == owned::UpgradeScenario::Current {3} else if scenario == owned::UpgradeScenario::Unknown {4} else {1},"closed":true,"preseeded":true,"publicationAttempted":false}));
                    return Ok(());
                }
                plugin_registry::seed(&parent.root()).map_err(|e| e.to_string())?;
        plugin_registry::seed(&parent.replacement_root()).map_err(|e| e.to_string())?;
        println!("APPLICATION_INTEGRATION_SEED {{\"schema\":3,\"closed\":true,\"preseeded\":true,\"replacementPreseeded\":true,\"replacementRevision\":\"0\",\"publicationAttempted\":false,\"runId\":\"{}\"}}", parent.run_id);
        Ok(())
    });
    if let Err(error) = result {
        eprintln!("seed refused: {error}");
        std::process::exit(1);
    }
}
