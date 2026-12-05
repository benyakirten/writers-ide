use crate::{
    owned::{OwnedParent, UpgradeScenario},
    plugin_registry::{self as registry, schema, selector, LocationLease},
    upgrade_data,
};

pub(crate) fn run() -> Result<(), String> {
    let parent = OwnedParent::arguments()?;
    if parent.inspect || parent.resource_denial_policy || parent.shutdown_scenario.is_some() {
        return Err("seed accepts only --parent, --run-id and an optional campaign".into());
    }
    if let Some(scenario) = parent.enablement_scenario {
        seed_enablement(&parent.root())?;
        println!(
            "APPLICATION_INTEGRATION_SEED {}",
            serde_json::json!({"schema":schema::VERSION,"campaign":"enablement","scenario":scenario.name(),"runId":parent.run_id,"closed":true,"preseeded":true,"publicationAttempted":false})
        );
        return Ok(());
    }
    if let Some(scenario) = parent.upgrade_scenario {
        seed_input(&parent.root(), Some(scenario)).map_err(|e| e.to_string())?;
        upgrade_data::seed_evidence(&parent.parent, scenario).map_err(|e| e.to_string())?;
        println!(
            "APPLICATION_INTEGRATION_SEED {}",
            serde_json::json!({"version":1,"runId":parent.run_id,"upgradeScenario":scenario.name(),"schema":scenario.source_schema(),"closed":true,"preseeded":true,"publicationAttempted":false})
        );
        return Ok(());
    }
    seed(&parent.root()).map_err(|e| e.to_string())?;
    seed(&parent.replacement_root()).map_err(|e| e.to_string())?;
    println!(
        "APPLICATION_INTEGRATION_SEED {}",
        serde_json::json!({"schema":schema::VERSION,"closed":true,"preseeded":true,"replacementPreseeded":true,"replacementRevision":"0","publicationAttempted":false,"runId":parent.run_id})
    );
    Ok(())
}

pub fn seed_enablement(root: &std::path::Path) -> Result<(), String> {
    seed(root).map_err(|error| error.to_string())?;
    let lease = LocationLease::acquire(root).map_err(|error| error.to_string())?;
    let selected = selector::read(&lease).map_err(|error| error.to_string())?;
    let path =
        selector::validate_generation(&lease, selected).map_err(|error| error.to_string())?;
    crate::enablement_campaign::seed(&path)
}
pub fn seed(root: &std::path::Path) -> registry::Result<()> {
    seed_input(root, None)
}
pub fn seed_input(
    root: &std::path::Path,
    scenario: Option<UpgradeScenario>,
) -> registry::Result<()> {
    let lease = LocationLease::acquire(root)?;
    // create_dir refuses any prior root, including an empty or malformed seed.
    std::fs::create_dir(lease.root())?;
    let id = selector::GenerationId::random()?;
    std::fs::create_dir(id.directory(&lease))?;
    let path = id.database_path(&lease);
    let mut connection = rusqlite::Connection::open_with_flags(
        &path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_CREATE,
    )?;
    schema::initialize(&mut connection)?;
    if let Some(scenario) = scenario {
        upgrade_data::populate(&connection, scenario)?;
    }
    schema::validate_supported(&connection)?;
    if scenario == Some(UpgradeScenario::Unknown) {
        connection.execute(
            "UPDATE registry_metadata SET schema_version=?1",
            [schema::VERSION + 1],
        )?;
    }
    connection
        .close()
        .map_err(|(_, e)| registry::RegistryError::from(e))?;
    if let Some(scenario) = scenario {
        upgrade_data::write_baseline(&path, scenario.source_schema())
            .map_err(|e| registry::RegistryError::Unavailable(e.to_string()))?;
    }
    use std::io::Write;
    let mut active = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(lease.root().join(selector::ACTIVE))?;
    active.write_all(&selector::encode(id))?;
    active.sync_all()?;
    Ok(())
}
