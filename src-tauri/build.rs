fn main() {
    let mut attributes = tauri_build::Attributes::new();
    let close_safety = std::env::var_os("CARGO_FEATURE_SESSION_CLOSE_SAFETY").is_some();
    let project_save_trial = std::env::var_os("CARGO_FEATURE_PROJECT_SAVE_TRIAL").is_some();
    assert!(
        !(close_safety && project_save_trial),
        "project-save-trial cannot be combined with session-close-safety"
    );
    if project_save_trial {
        println!("cargo:rerun-if-changed=project-save-trial-permissions");
        attributes = attributes.app_manifest(
            tauri_build::AppManifest::new()
                .permissions_path_pattern("./project-save-trial-permissions/*.toml"),
        );
    } else if close_safety {
        println!("cargo:rerun-if-changed=startup-permissions");
        attributes = attributes.app_manifest(
            tauri_build::AppManifest::new()
                .permissions_path_pattern("./startup-permissions/*.toml"),
        );
    }
    tauri_build::try_build(attributes).expect("build Writer's IDE Tauri context");
}
