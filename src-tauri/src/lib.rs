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

#[cfg(any(test, all(feature = "session-close-safety", target_os = "linux")))]
mod startup_evidence;
#[cfg(any(test, all(feature = "session-close-safety", target_os = "linux")))]
mod startup_exit;
#[cfg(all(feature = "session-close-safety", target_os = "linux"))]
mod startup_linux;
mod startup_mode;
#[cfg(all(feature = "session-close-safety", target_os = "linux"))]
#[allow(dead_code)] // Status verification is not yet wired to startup.
mod startup_status_linux;
#[cfg(any(test, all(feature = "session-close-safety", target_os = "linux")))]
mod startup_work;

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[cfg(not(feature = "session-close-safety"))]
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

#[cfg(not(feature = "session-close-safety"))]
fn run_mode(context: tauri::Context<tauri::Wry>) {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![greet])
        .run(context)
        .expect("error while running tauri application");
}

#[cfg(all(feature = "session-close-safety", target_os = "linux"))]
fn run_mode(context: tauri::Context<tauri::Wry>) {
    startup_linux::run(context);
}

#[cfg(all(feature = "session-close-safety", not(target_os = "linux")))]
fn run_mode(_: tauri::Context<tauri::Wry>) {
    panic!("session-close-safety requires Linux with WebKitGTK");
}
