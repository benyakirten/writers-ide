#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::{Arc, Weak};
use std::time::Duration;

use save_reopen_fixture::fixture::{Fixture, SaveReceipt};
use save_reopen_fixture::project_session;
use save_reopen_fixture::store::{self, Catalog, Payload, ProjectSnapshot, SaveRequest};
use serde::Serialize;
use tauri::{webview::PageLoadEvent, AppHandle, State, WebviewWindowBuilder};

struct SmokeMode {
    enabled: bool,
    project_session: bool,
}

fn owner(fixture: &State<'_, Weak<Fixture>>) -> Result<Arc<Fixture>, String> {
    fixture.upgrade().ok_or_else(|| "fixture is closed".into())
}

#[tauri::command]
async fn read_catalog(fixture: State<'_, Weak<Fixture>>) -> Result<Catalog, String> {
    let project = owner(&fixture)?.project();
    tauri::async_runtime::spawn_blocking(move || store::read_catalog(project.path()))
        .await
        .map_err(|cause| cause.to_string())?
}

#[tauri::command]
async fn read_payload(fixture: State<'_, Weak<Fixture>>, id: String) -> Result<Payload, String> {
    let project = owner(&fixture)?.project();
    tauri::async_runtime::spawn_blocking(move || store::read_payload(project.path(), &id))
        .await
        .map_err(|cause| cause.to_string())?
}

#[tauri::command]
async fn read_project_snapshot(
    fixture: State<'_, Weak<Fixture>>,
) -> Result<ProjectSnapshot, String> {
    let project = owner(&fixture)?.project_session_root()?;
    tauri::async_runtime::spawn_blocking(move || store::read_project_snapshot(project.path()))
        .await
        .map_err(|cause| cause.to_string())?
}

#[tauri::command]
async fn save_snapshot(
    fixture: State<'_, Weak<Fixture>>,
    request: SaveRequest,
    pause: bool,
    fail: bool,
) -> Result<SaveReceipt, String> {
    let receipt = owner(&fixture)?.submit(request, pause, fail)?;
    receipt.await.map_err(|cause| cause.to_string())?
}

#[derive(Serialize)]
struct SaveStatus {
    paused: bool,
}

#[tauri::command]
fn save_status(fixture: State<'_, Weak<Fixture>>) -> Result<SaveStatus, String> {
    Ok(SaveStatus {
        paused: owner(&fixture)?.paused(),
    })
}

#[tauri::command]
fn release_save(fixture: State<'_, Weak<Fixture>>) -> Result<(), String> {
    owner(&fixture)?.release()
}

fn verify_smoke(fixture: &Fixture) -> Result<(), String> {
    let project = fixture.project();
    let catalog = store::read_catalog(project.path())?;
    let chapter = store::read_payload(project.path(), "chapter")?;
    let text = String::from_utf8(chapter.bytes).map_err(|cause| cause.to_string())?;
    let scene = catalog.items.iter().find(|item| item.id == "scene-1");
    let parent = scene.and_then(|item| item.parent_id.as_deref());
    if catalog.revision != 4
        || parent != Some("work-b")
        || !text.contains("Captured before native pause.")
        || !text.contains("Edited during native pause.")
        || !text.contains("page_break")
        || !text.contains("strong")
    {
        return Err(
            "final SQLite revision is missing the expected authored content or move".into(),
        );
    }
    let unknown = store::read_payload(project.path(), "unknown")?;
    if unknown.bytes != [0, 255, b'T', b'L', 128] {
        return Err("unfamiliar content changed".into());
    }
    Ok(())
}

#[tauri::command]
fn finish_smoke(
    app: AppHandle,
    mode: State<'_, SmokeMode>,
    fixture: State<'_, Weak<Fixture>>,
    error: Option<String>,
) -> Result<(), String> {
    if !mode.enabled {
        return Err("desktop smoke mode is not enabled".into());
    }
    let result = match error {
        Some(cause) => Err(cause),
        None if mode.project_session => owner(&fixture).and_then(|fixture| {
            let project = fixture.project_session_root()?;
            project_session::verify_smoke(project.path())
        }),
        None => owner(&fixture).and_then(|fixture| verify_smoke(&fixture)),
    };
    match result {
        Ok(()) => {
            if mode.project_session {
                println!("project session desktop smoke passed: final authored chapter and note verified on disk");
            } else {
                println!("desktop smoke passed: captured revision 2 and committed revision 4");
            }
            app.exit(0);
        }
        Err(cause) => {
            eprintln!("desktop smoke failed: {cause}");
            app.exit(1);
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (project_session, smoke) = match args.as_slice() {
        [] => (false, false),
        [flag] if flag == "--smoke" => (false, true),
        [flag] if flag == "--project-session" => (true, false),
        [flag] if flag == "--project-session-smoke" => (true, true),
        _ => {
            eprintln!(
                "usage: save-reopen-fixture [--smoke|--project-session|--project-session-smoke]"
            );
            std::process::exit(2);
        }
    };
    let fixture = if project_session {
        Fixture::start_project_session()
    } else {
        Fixture::start()
    };
    let fixture = fixture.expect("start generated save/reopen project");
    let fixture = Arc::new(fixture);
    let app = tauri::Builder::default()
        .manage(Arc::downgrade(&fixture))
        .manage(SmokeMode {
            enabled: smoke,
            project_session,
        })
        .setup(move |app| {
            let config = &app.config().app.windows[0];
            let mut window = WebviewWindowBuilder::from_config(app, config)?;
            if project_session {
                window =
                    window.initialization_script("globalThis.__WIDE_PROJECT_SESSION__ = true;");
            }
            if smoke {
                window = window.initialization_script(
                    "globalThis.__WIDE_FIXTURE_SMOKE__ = true;\n\
                     window.addEventListener('error', event => {\n\
                       const message = event.message || 'fixture asset failed to load';\n\
                       window.__TAURI_INTERNALS__?.invoke('finish_smoke', { error: message });\n\
                     }, true);",
                );
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(25));
                    eprintln!("desktop smoke timed out");
                    handle.exit(1);
                });
            }
            window
                .on_page_load(move |_webview, payload| {
                    if smoke && matches!(payload.event(), PageLoadEvent::Finished) {
                        println!("desktop smoke loaded {}", payload.url());
                    }
                })
                .build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            read_catalog,
            read_payload,
            read_project_snapshot,
            save_snapshot,
            save_status,
            release_save,
            finish_smoke,
        ])
        .build(tauri::generate_context!())
        .expect("build standalone save/reopen fixture");
    let code = app.run_return(|_, _| {});
    drop(fixture);
    std::process::exit(code);
}
