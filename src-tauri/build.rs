fn main() {
    let mut attributes = tauri_build::Attributes::new();
    if std::env::var_os("CARGO_FEATURE_SESSION_CLOSE_SAFETY").is_some() {
        println!("cargo:rerun-if-changed=startup-permissions/workspace.toml");
        attributes = attributes.app_manifest(
            tauri_build::AppManifest::new()
                .permissions_path_pattern("./startup-permissions/workspace.toml"),
        );
    }
    tauri_build::try_build(attributes).expect("build Writer's IDE Tauri context");
}
