#![allow(dead_code)]
pub mod campaign;
mod commands;
mod enablement_broker;
pub mod enablement_campaign;
mod enablement_catalog;
mod enablement_commands;
pub mod enablement_planner;
mod enablement_router;
mod enablement_wire;
pub mod lifecycle_fixture;
#[cfg(test)]
mod native_tests;
mod owned;
#[path = "../../../../src-tauri/src/plugin_integrity/mod.rs"]
pub(crate) mod plugin_integrity;
mod plugin_management;
#[path = "../../../../src-tauri/src/plugin_manifest/mod.rs"]
pub(crate) mod plugin_manifest;
#[path = "../../../../src-tauri/src/plugin_registry/mod.rs"]
pub(crate) mod plugin_registry;
#[path = "../../../../src-tauri/src/plugin_resources/mod.rs"]
pub(crate) mod plugin_resources;
mod policy;
mod replacement;
mod replacement_shell;
mod resources;
mod router;
mod seed_modules;
mod shutdown;
mod shutdown_campaign;
mod shutdown_commands;
mod shutdown_window;
mod transport;
mod upgrade;
mod upgrade_data;
#[cfg(test)]
mod upgrade_tests;
mod windows;
mod wire;
mod workspace_denial;

/// Runs the disposable fixture seed executable with the shared registry implementation.
pub fn seed_fixture() -> Result<(), String> {
    seed_modules::run()
}
