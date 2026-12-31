fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "fixture_session",
        "fixture_report",
        "fixture_enroll",
        "fixture_recover",
        "fixture_status",
        "fixture_advance",
        "editor_capture",
        "fixture_writer",
        "fixture_display",
        "fixture_counter",
        "plugin_activation",
        "plugin_request",
        "plugin_control",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("build native services fixture");
}
