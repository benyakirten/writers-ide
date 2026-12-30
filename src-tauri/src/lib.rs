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
#[cfg(any(
    feature = "manuscript-window-benchmark",
    not(any(feature = "session-close-safety", feature = "project-save-trial"))
))]
#[cfg_attr(feature = "manuscript-window-benchmark", allow(dead_code))]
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
#[cfg(any(
    feature = "manuscript-window-benchmark",
    not(any(feature = "session-close-safety", feature = "project-save-trial"))
))]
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

#[cfg(all(
    feature = "manuscript-window-benchmark",
    any(feature = "project-save-trial", feature = "session-close-safety")
))]
compile_error!("manuscript-window-benchmark cannot be combined with other startup modes");

#[cfg(all(feature = "manuscript-window-benchmark", not(target_os = "macos")))]
compile_error!("manuscript-window-benchmark requires macOS");

#[cfg(feature = "manuscript-window-benchmark")]
fn run_mode(context: tauri::Context<tauri::Wry>) {
    local_project::manuscript_benchmark::run(context);
}

#[cfg(not(any(
    feature = "session-close-safety",
    feature = "project-save-trial",
    feature = "manuscript-window-benchmark"
)))]
fn run_mode(context: tauri::Context<tauri::Wry>) {
    let builder = tauri::Builder::default().plugin(tauri_plugin_opener::init());
    local_project::install(builder)
        .build(context)
        .expect("error while building tauri application")
        .run(local_project::run_event);
}

#[cfg(all(
    feature = "project-save-trial",
    not(feature = "manuscript-window-benchmark")
))]
fn run_mode(context: tauri::Context<tauri::Wry>) {
    project_save_trial::run(context);
}

#[cfg(all(
    feature = "session-close-safety",
    target_os = "linux",
    not(feature = "manuscript-window-benchmark")
))]
fn run_mode(context: tauri::Context<tauri::Wry>) {
    startup_linux::run(context);
}

#[cfg(all(
    feature = "session-close-safety",
    not(target_os = "linux"),
    not(feature = "manuscript-window-benchmark")
))]
fn run_mode(_: tauri::Context<tauri::Wry>) {
    panic!("session-close-safety requires Linux with WebKitGTK");
}
