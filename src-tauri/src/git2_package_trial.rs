use std::{ffi::OsString, path::PathBuf};

use tauri::{Context, RunEvent, Wry};

const DIRECTORY_ENV: &str = "WIDE_GIT2_PACKAGE_TRIAL_DIR";

pub(super) fn run(context: Context<Wry>, phase: OsString) {
    assert_eq!(
        context.config().identifier,
        "com.writers-ide.git2-package-trial"
    );
    let folder = std::env::var_os(DIRECTORY_ENV)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .expect("WIDE_GIT2_PACKAGE_TRIAL_DIR must be an absolute path");
    let phase = match phase.to_str() {
        Some("save") => "save",
        Some("reopen") => "reopen",
        _ => panic!("WIDE_GIT2_PACKAGE_TRIAL_PHASE must be save or reopen"),
    };
    tauri::Builder::default()
        .build(context)
        .expect("build embedded Git packaging trial")
        .run(move |app, event| {
            if !matches!(event, RunEvent::Ready) {
                return;
            }
            let result = if phase == "save" {
                git_backend_trial::package_save(&folder)
            } else {
                git_backend_trial::package_reopen(&folder)
            };
            match result {
                Ok(()) => {
                    println!("Embedded Git packaging trial: {phase} passed.");
                    app.exit(0);
                }
                Err(error) => {
                    eprintln!("Embedded Git packaging trial: {phase} failed: {error}");
                    app.exit(1);
                }
            }
        });
}
