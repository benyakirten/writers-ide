#[cfg(test)]
mod local_project;

// Compile the actual registry types and evaluator, but never open a registry.
#[allow(dead_code)]
#[path = "../../../../src-tauri/src/plugin_integrity/mod.rs"]
mod plugin_integrity;
#[allow(dead_code)]
#[path = "../../../../src-tauri/src/plugin_manifest/mod.rs"]
mod plugin_manifest;
mod plugin_native;
#[allow(dead_code)]
#[path = "../../../../src-tauri/src/plugin_registry/mod.rs"]
mod plugin_registry;

fn main() {
    plugin_native::run();
}
