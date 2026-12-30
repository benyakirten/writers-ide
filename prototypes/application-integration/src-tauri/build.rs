use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
fn collect(root: &Path, files: &mut Vec<PathBuf>) {
    // Track directory membership as well as bytes, so newly added sources invalidate attribution.
    println!("cargo:rerun-if-changed={}", root.display());
    for entry in fs::read_dir(root).expect("attribution source directory") {
        let path = entry.expect("source entry").path();
        let metadata = fs::symlink_metadata(&path).expect("source metadata");
        assert!(!metadata.is_symlink(), "no source attribution symlinks");
        if metadata.is_dir() {
            collect(&path, files);
        } else {
            files.push(path);
        }
    }
}
fn fingerprint(name: &str, roots: &[&str]) {
    let mut files = Vec::new();
    for root in roots {
        let path = Path::new(root);
        if path.is_dir() {
            collect(path, &mut files);
        } else {
            files.push(path.to_owned());
        }
    }
    files.sort();
    let mut digest = Sha256::new();
    for file in files {
        println!("cargo:rerun-if-changed={}", file.display());
        let path = file.to_str().expect("UTF-8 source path").as_bytes();
        let bytes = fs::read(&file).expect("attribution source bytes");
        digest.update((path.len() as u64).to_be_bytes());
        digest.update(path);
        digest.update((bytes.len() as u64).to_be_bytes());
        digest.update(bytes);
    }
    println!("cargo:rustc-env={name}={:x}", digest.finalize());
}
fn main() {
    fingerprint(
        "FIXTURE_NATIVE_SHA256",
        &[
            "src",
            "permissions",
            "build.rs",
            "Cargo.toml",
            "Cargo.lock",
            "tauri.conf.json",
            "../../../src-tauri/src/plugin_registry",
            "../../../src-tauri/src/plugin_management/planner/semantic.rs",
            "../../../src-tauri/src/plugin_management/primitives.rs",
            "../../../src-tauri/src/plugin_management/lifecycle",
            "../lifecycle-cases.json",
            "../../../src/lib/plugins/bundled/bundled-catalog.json",
            "../../../src-tauri/src/plugin_integrity",
            "../../../src-tauri/src/plugin_manifest",
            "../../../src-tauri/src/plugin_resources",
        ],
    );
    fingerprint("FIXTURE_FRONTEND_SHA256", &["../dist"]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "lifecycle_workspace",
            "lifecycle_status",
            "session_handshake",
            "bootstrap_status",
            "settings_read",
            "settings_save",
            "settings_result",
            "settings_application_status",
            "settings_attach",
            "settings_attachment_read",
            "settings_ack",
            "settings_renew",
            "settings_detach",
            "fixture_report",
            "shutdown_connect",
            "shutdown_prepare_force_quit",
            "shutdown_cancel_force_quit",
            "shutdown_confirm_force_quit",
        ]),
    ))
    .expect("build isolated fixture");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        // Tauri embeds its Common Controls v6 manifest in binaries, not the library
        // test harness. Generic arguments also reach unit tests; -tests does not.
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
        // Keep this last: binaries already have Tauri's compiled manifest resource.
        println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
    }
}
