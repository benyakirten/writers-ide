fn main() {
    #[cfg(feature = "desktop")]
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "read_catalog",
            "read_payload",
            "read_project_snapshot",
            "save_snapshot",
            "save_status",
            "release_save",
            "finish_smoke",
        ]),
    ))
    .expect("build standalone save/reopen fixture");
}
