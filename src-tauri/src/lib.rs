// Internal foundation only; the installer and verified-byte loader are not wired yet.
#[allow(dead_code)]
mod plugin_integrity;

// Pure declarations and static dependency analysis; no external execution is enabled.
#[allow(dead_code)]
mod plugin_manifest;

// No runtime owner or resource routes are connected in this internal slice.
#[allow(dead_code)]
mod plugin_resources;

// Persistent internal records only; no installer, credentials or application wiring.
#[allow(dead_code)]
mod plugin_registry;

// Pure protocol and lifetime models only; no production drivers are connected.
#[allow(dead_code)]
mod plugin_management;

#[cfg(feature = "git2-package-trial")]
mod git2_package_trial;
#[cfg(not(any(feature = "session-close-safety", feature = "project-save-trial")))]
mod local_project;
#[cfg(feature = "project-save-trial")]
mod project_save_trial;

#[cfg(any(test, all(feature = "session-close-safety", target_os = "linux")))]
mod startup_evidence;
#[cfg(any(test, all(feature = "session-close-safety", target_os = "linux")))]
mod startup_exit;
#[cfg(all(feature = "session-close-safety", target_os = "linux"))]
mod startup_linux;
mod startup_mode;
#[cfg(all(feature = "session-close-safety", target_os = "linux"))]
mod startup_status_linux;
#[cfg(any(test, all(feature = "session-close-safety", target_os = "linux")))]
mod startup_work;

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[cfg(not(any(feature = "session-close-safety", feature = "project-save-trial")))]
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

fn startup_context() -> tauri::Context<tauri::Wry> {
    tauri::generate_context!()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = startup_context();
    startup_mode::check(&context).expect("invalid startup mode");
    run_mode(context);
}

#[cfg(not(any(feature = "session-close-safety", feature = "project-save-trial")))]
fn run_mode(context: tauri::Context<tauri::Wry>) {
    let builder = tauri::Builder::default().plugin(tauri_plugin_opener::init());
    local_project::install(builder)
        .build(context)
        .expect("error while building tauri application")
        .run(local_project::run_event);
}

#[cfg(feature = "project-save-trial")]
fn run_mode(context: tauri::Context<tauri::Wry>) {
    project_save_trial::run(context);
}

#[cfg(all(feature = "session-close-safety", target_os = "linux"))]
fn run_mode(context: tauri::Context<tauri::Wry>) {
    startup_linux::run(context);
}

#[cfg(all(feature = "session-close-safety", not(target_os = "linux")))]
fn run_mode(_: tauri::Context<tauri::Wry>) {
    panic!("session-close-safety requires Linux with WebKitGTK");
}
