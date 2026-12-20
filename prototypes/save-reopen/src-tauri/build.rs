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
            "incremental_catalog",
            "incremental_body",
            "incremental_load_body_raw",
            "incremental_benchmark_stats",
            "incremental_save",
            "incremental_status",
            "incremental_release",
            "transfer_benchmark_control",
            "transfer_benchmark_json",
            "transfer_benchmark_raw",
        ]),
    ))
    .expect("build standalone save/reopen fixture");
}
