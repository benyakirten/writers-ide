#[path = "../../../../src-tauri/src/plugin_registry/enablement_model.rs"]
mod enablement_model;
#[path = "../../../../src-tauri/src/plugin_registry/error.rs"]
mod error;
#[path = "../../../../src-tauri/src/plugin_registry/location.rs"]
mod location;
#[allow(unused_imports)]
#[path = "../../../../src-tauri/src/plugin_registry/model.rs"]
mod model;
#[path = "../../../../src-tauri/src/plugin_registry/schema/mod.rs"]
mod schema;
#[path = "../../../../src-tauri/src/plugin_registry/selector/mod.rs"]
mod selector;

pub fn seed_enablement(root: &std::path::Path) -> Result<(), String> {
    seed(root).map_err(|error| error.to_string())?;
    let lease = location::LocationLease::acquire(root).map_err(|error| error.to_string())?;
    let selected = selector::read(&lease).map_err(|error| error.to_string())?;
    let path =
        selector::validate_generation(&lease, selected).map_err(|error| error.to_string())?;
    #[cfg(test)]
    return crate::enablement_campaign::seed(&path);
    #[cfg(not(test))]
    application_integration_fixture::enablement_campaign::seed(&path)
}
pub fn seed(root: &std::path::Path) -> error::Result<()> {
    seed_input(root, None)
}
pub fn seed_input(
    root: &std::path::Path,
    scenario: Option<crate::owned::UpgradeScenario>,
) -> error::Result<()> {
    let lease = location::LocationLease::acquire(root)?;
    // create_dir refuses any prior root, including an empty or malformed seed.
    std::fs::create_dir(lease.root())?;
    let id = selector::GenerationId::random()?;
    std::fs::create_dir(id.directory(&lease))?;
    let path = id.database_path(&lease);
    let mut connection = rusqlite::Connection::open_with_flags(
        &path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_CREATE,
    )?;
    if scenario.is_some_and(|s| {
        !matches!(
            s,
            crate::owned::UpgradeScenario::Current | crate::owned::UpgradeScenario::Unknown
        )
    }) {
        connection.execute_batch(include_str!(
            "../../../../src-tauri/src/plugin_registry/schemas/schema_v1.sql"
        ))?;
        connection.execute(
            "INSERT INTO registry_metadata VALUES(1,1,?1)",
            [schema::fresh_namespace()?.as_slice()],
        )?;
        connection.execute_batch("INSERT INTO host_settings(singleton) VALUES(1)")?;
    } else {
        schema::initialize(&mut connection)?;
    }
    if let Some(scenario) = scenario {
        crate::upgrade_data::populate(&connection, scenario)?;
    }
    schema::validate_supported(&connection)?;
    if scenario == Some(crate::owned::UpgradeScenario::Unknown) {
        connection.execute_batch("UPDATE registry_metadata SET schema_version=4")?;
    }
    connection
        .close()
        .map_err(|(_, e)| error::RegistryError::from(e))?;
    if let Some(scenario) = scenario {
        let version = match scenario {
            crate::owned::UpgradeScenario::Current => schema::VERSION,
            crate::owned::UpgradeScenario::Unknown => 4,
            _ => 1,
        };
        crate::upgrade_data::write_baseline(&path, version)
            .map_err(|e| error::RegistryError::Unavailable(e.to_string()))?;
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
