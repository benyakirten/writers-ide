#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::ffi::OsString;
use std::sync::{Arc, Weak};
use std::time::Duration;

use save_reopen_fixture::fixture::{Fixture, SaveReceipt};
use save_reopen_fixture::incremental_session::{
    self, BenchmarkSize, IncrementalFixture, LoadBenchmarkProfile, TransferBenchmark,
    TransferControl, TransferSize,
};
use save_reopen_fixture::project_session;
use save_reopen_fixture::store::{self, Catalog, Payload, ProjectSnapshot, SaveRequest};
use serde::Serialize;
use tauri::{
    ipc::{CapabilityBuilder, Response},
    webview::PageLoadEvent,
    AppHandle, Manager, State, WebviewWindowBuilder, WindowEvent,
};

#[derive(Clone, Copy)]
enum FixtureMode {
    Baseline,
    ProjectSession,
    ProjectSessionPaste,
    ProjectSessionAutosave,
    InputObservation,
    IncrementalSession,
    IncrementalWritingPreview,
    #[cfg(feature = "desktop-sample-project")]
    SampleProject(SampleProjectAction),
    #[cfg(feature = "desktop-restart-trial")]
    IncrementalDesktopRestart(RestartPhase),
    IncrementalBenchmark(BenchmarkSize),
    IncrementalLoadBenchmark {
        profile: LoadBenchmarkProfile,
        raw: bool,
    },
    IncrementalTransferBenchmark,
    IncrementalBulkUndo(Option<BulkUndoBenchmark>),
}

#[cfg(feature = "desktop-restart-trial")]
#[derive(Clone, Copy)]
enum RestartPhase {
    Create,
    Reopen,
}

#[cfg(feature = "desktop-restart-trial")]
impl RestartPhase {
    fn name(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Reopen => "reopen",
        }
    }

    fn start(self) -> Result<IncrementalFixture, String> {
        const ROOT_ENV: &str = "WIDE_INCREMENTAL_DESKTOP_RESTART_ROOT";
        let root = std::env::var_os(ROOT_ENV)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| format!("{ROOT_ENV} must name the harness-owned project folder"))?;
        let root = std::path::Path::new(&root);
        match self {
            Self::Create => IncrementalFixture::create_desktop_restart(root),
            Self::Reopen => IncrementalFixture::reopen_desktop_restart(root),
        }
    }
}

#[cfg(feature = "desktop-sample-project")]
#[derive(Clone, Copy)]
enum SampleProjectAction {
    Create,
    Open,
}

#[cfg(feature = "desktop-sample-project")]
impl SampleProjectAction {
    fn start(
        self,
        path: &std::path::Path,
    ) -> Result<(IncrementalFixture, std::path::PathBuf), String> {
        match self {
            Self::Create => IncrementalFixture::create_sample_project(path),
            Self::Open => IncrementalFixture::open_sample_project(path),
        }
    }
}

#[derive(Clone, Copy)]
struct BulkUndoBenchmark {
    profile: LoadBenchmarkProfile,
    presentation: BulkUndoPresentation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BulkUndoPresentation {
    Mounted,
    Detached,
    StateOnly,
    LayoutCapped,
    ScrollLayout,
}

impl BulkUndoPresentation {
    fn name(self) -> &'static str {
        match self {
            Self::Mounted => "mounted",
            Self::Detached => "detached",
            Self::StateOnly => "state-only",
            Self::LayoutCapped => "layout-capped",
            Self::ScrollLayout => "scroll-layout",
        }
    }
}

impl FixtureMode {
    fn require_raw_load(self) -> Result<(), String> {
        if !matches!(self, Self::IncrementalLoadBenchmark { raw: true, .. }) {
            return Err("raw incremental load benchmark mode is not enabled".into());
        }
        Ok(())
    }

    fn prepare_transfer(self) -> Result<TransferBenchmarkState, String> {
        let fixture = match self {
            Self::IncrementalTransferBenchmark => Some(TransferBenchmark::prepare()?),
            _ => None,
        };
        Ok(TransferBenchmarkState(fixture))
    }
}

struct TransferBenchmarkState(Option<TransferBenchmark>);

impl TransferBenchmarkState {
    fn get(&self) -> Result<&TransferBenchmark, String> {
        self.0
            .as_ref()
            .ok_or_else(|| "incremental transfer benchmark mode is not enabled".into())
    }
}

struct SmokeMode {
    enabled: bool,
    fixture: FixtureMode,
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

fn incremental_owner(
    fixture: &State<'_, Weak<IncrementalFixture>>,
) -> Result<Arc<IncrementalFixture>, String> {
    fixture
        .upgrade()
        .ok_or_else(|| "incremental session mode is not enabled or is closed".into())
}

#[tauri::command]
async fn incremental_catalog(
    fixture: State<'_, Weak<IncrementalFixture>>,
    point: Option<i64>,
) -> Result<incremental_session::Catalog, String> {
    let reader = incremental_owner(&fixture)?.reader()?;
    tauri::async_runtime::spawn_blocking(move || reader.catalog(point))
        .await
        .map_err(|cause| cause.to_string())?
}

#[tauri::command]
async fn incremental_body(
    fixture: State<'_, Weak<IncrementalFixture>>,
    point: i64,
    item_id: String,
) -> Result<incremental_session::Body, String> {
    let reader = incremental_owner(&fixture)?.reader()?;
    tauri::async_runtime::spawn_blocking(move || reader.body(point, &item_id))
        .await
        .map_err(|cause| cause.to_string())?
}

#[tauri::command]
async fn incremental_load_body_raw(
    mode: State<'_, SmokeMode>,
    fixture: State<'_, Weak<IncrementalFixture>>,
    point: i64,
    item_id: String,
) -> Result<Response, String> {
    mode.fixture.require_raw_load()?;
    let reader = incremental_owner(&fixture)?.reader()?;
    let bytes = tauri::async_runtime::spawn_blocking(move || reader.load_body_raw(point, &item_id))
        .await
        .map_err(|cause| cause.to_string())??;
    Ok(Response::new(bytes))
}

#[tauri::command]
async fn transfer_benchmark_control(
    fixture: State<'_, TransferBenchmarkState>,
) -> Result<TransferControl, String> {
    Ok(fixture.get()?.control())
}

#[tauri::command]
async fn transfer_benchmark_json(
    fixture: State<'_, TransferBenchmarkState>,
    size: TransferSize,
) -> Result<incremental_session::Body, String> {
    Ok(fixture.get()?.json(size))
}

#[tauri::command]
async fn transfer_benchmark_raw(
    fixture: State<'_, TransferBenchmarkState>,
    size: TransferSize,
) -> Result<Response, String> {
    let bytes = fixture.get()?.raw(size);
    Ok(Response::new(bytes))
}

#[tauri::command]
async fn incremental_benchmark_stats(
    fixture: State<'_, Weak<IncrementalFixture>>,
) -> Result<incremental_session::BenchmarkStats, String> {
    let reader = incremental_owner(&fixture)?.reader()?;
    tauri::async_runtime::spawn_blocking(move || reader.benchmark_stats())
        .await
        .map_err(|cause| cause.to_string())?
}

#[tauri::command]
async fn incremental_save(
    fixture: State<'_, Weak<IncrementalFixture>>,
    request: incremental_session::SaveRequest,
    pause: bool,
    fail: bool,
) -> Result<incremental_session::SaveReceipt, String> {
    let receipt = incremental_owner(&fixture)?.submit(request, pause, fail)?;
    receipt.await.map_err(|cause| cause.to_string())?
}

#[tauri::command]
async fn incremental_status(
    fixture: State<'_, Weak<IncrementalFixture>>,
) -> Result<SaveStatus, String> {
    Ok(SaveStatus {
        paused: incremental_owner(&fixture)?.paused(),
    })
}

#[tauri::command]
async fn incremental_release(fixture: State<'_, Weak<IncrementalFixture>>) -> Result<(), String> {
    incremental_owner(&fixture)?.release()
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

const TRANSFER_REPORT_MAX_BYTES: usize = 16 * 1024;

fn transfer_report(measurements: Option<&str>) -> Result<serde_json::Value, String> {
    let text = measurements.ok_or("missing incremental transfer benchmark measurements")?;
    if text.len() > TRANSFER_REPORT_MAX_BYTES {
        return Err("incremental transfer benchmark measurements exceed the byte limit".into());
    }
    let report: serde_json::Value = serde_json::from_str(text)
        .map_err(|cause| format!("invalid incremental transfer benchmark measurements: {cause}"))?;
    if !report.is_object() {
        return Err("incremental transfer benchmark measurements must be a JSON object".into());
    }
    Ok(report)
}

#[tauri::command]
fn finish_smoke(
    app: AppHandle,
    mode: State<'_, SmokeMode>,
    fixture: State<'_, Weak<Fixture>>,
    incremental: State<'_, Weak<IncrementalFixture>>,
    transfer: State<'_, TransferBenchmarkState>,
    error: Option<String>,
    measurements: Option<String>,
) -> Result<(), String> {
    if !mode.enabled {
        return Err("desktop smoke mode is not enabled".into());
    }
    let fixture_mode = mode.fixture;
    match (fixture_mode, error) {
        (_, Some(cause)) => complete_smoke(app, fixture_mode, Err(cause)),
        #[cfg(feature = "desktop-restart-trial")]
        (FixtureMode::IncrementalDesktopRestart(_), None) => {
            let reader = incremental_owner(&incremental).and_then(|fixture| fixture.reader());
            tauri::async_runtime::spawn_blocking(move || {
                let result = reader.and_then(|reader| reader.verify_desktop_restart_smoke());
                complete_smoke(app, fixture_mode, result);
            });
        }
        (
            FixtureMode::IncrementalSession
            | FixtureMode::IncrementalWritingPreview
            | FixtureMode::IncrementalBenchmark(_)
            | FixtureMode::IncrementalLoadBenchmark { .. }
            | FixtureMode::IncrementalBulkUndo(_),
            None,
        ) => {
            let reader = incremental_owner(&incremental).and_then(|fixture| fixture.reader());
            tauri::async_runtime::spawn_blocking(move || {
                let result = reader.and_then(|reader| reader.verify_smoke());
                let measurements =
                    measurements.filter(|text| !text.is_empty() && text.len() <= 4096);
                let result = if matches!(fixture_mode, FixtureMode::IncrementalBulkUndo(Some(_)))
                    && measurements.is_none()
                {
                    result.and(Err("missing or oversized bulk Undo benchmark report".into()))
                } else {
                    result
                };
                if let (true, Some(timings)) = (result.is_ok(), measurements) {
                    match fixture_mode {
                        FixtureMode::IncrementalBenchmark(size) => println!(
                            "incremental session benchmark timings ({} points): {timings}",
                            size.points()
                        ),
                        FixtureMode::IncrementalLoadBenchmark { profile, .. } => println!(
                            "incremental load benchmark timings ({}): {timings}",
                            profile.name()
                        ),
                        FixtureMode::IncrementalBulkUndo(Some(benchmark)) => println!(
                            "incremental bulk undo benchmark timings ({}): {timings}",
                            benchmark.profile.name()
                        ),
                        FixtureMode::IncrementalBulkUndo(None) => {
                            println!("incremental bulk undo smoke report: {timings}")
                        }
                        _ => println!("incremental session smoke timings: {timings}"),
                    }
                }
                complete_smoke(app, fixture_mode, result);
            });
        }
        (FixtureMode::IncrementalTransferBenchmark, None) => {
            let result = transfer.get().and_then(TransferBenchmark::verify_smoke);
            let result = result.and_then(|()| {
                let report = transfer_report(measurements.as_deref())?;
                println!("incremental transfer benchmark timings: {report}");
                Ok(())
            });
            complete_smoke(app, fixture_mode, result);
        }
        (
            FixtureMode::ProjectSession
            | FixtureMode::ProjectSessionPaste
            | FixtureMode::ProjectSessionAutosave,
            None,
        ) => {
            let result = owner(&fixture).and_then(|fixture| {
                let project = fixture.project_session_root()?;
                match fixture_mode {
                    FixtureMode::ProjectSessionPaste => {
                        project_session::verify_paste_smoke(project.path())
                    }
                    FixtureMode::ProjectSessionAutosave => {
                        project_session::verify_autosave_smoke(project.path())
                    }
                    _ => project_session::verify_smoke(project.path()),
                }
            });
            complete_smoke(app, fixture_mode, result);
        }
        #[cfg(feature = "desktop-sample-project")]
        (FixtureMode::SampleProject(_), None) => {
            return Err("sample project mode does not run a desktop smoke".into());
        }
        (FixtureMode::InputObservation, None) => {
            return Err("input observation is a manual fixture".into());
        }
        (FixtureMode::Baseline, None) => {
            let result = owner(&fixture).and_then(|fixture| verify_smoke(&fixture));
            complete_smoke(app, fixture_mode, result);
        }
    }
    Ok(())
}

fn complete_smoke(app: AppHandle, mode: FixtureMode, result: Result<(), String>) {
    match result {
        Ok(()) => {
            match mode {
                FixtureMode::InputObservation => unreachable!("input observation has no smoke mode"),
                #[cfg(feature = "desktop-sample-project")]
                FixtureMode::SampleProject(_) => unreachable!("sample project mode has no smoke mode"),
                FixtureMode::Baseline => println!("desktop smoke passed: captured revision 2 and committed revision 4"),
                FixtureMode::ProjectSession => println!("project session desktop smoke passed: final authored chapter and note verified on disk"),
                                FixtureMode::ProjectSessionPaste => println!("project session paste smoke passed: authored chapter and both history versions verified on disk"),
                                                FixtureMode::ProjectSessionAutosave => println!("project session autosave smoke passed: final authored chapter and note verified on disk"),
                FixtureMode::IncrementalSession => println!("incremental session desktop smoke passed: committed history verified on disk"),
                FixtureMode::IncrementalWritingPreview => println!("incremental writing preview desktop smoke passed: seed and both authored edits verified on disk"),
                #[cfg(feature = "desktop-restart-trial")]
                FixtureMode::IncrementalDesktopRestart(phase) => println!("incremental desktop restart {} smoke passed: seed and authored edit verified on disk", phase.name()),
                FixtureMode::IncrementalBenchmark(size) => println!("incremental session desktop benchmark passed ({} seeded points): append and older history verified on disk", size.points()),
                FixtureMode::IncrementalLoadBenchmark { profile, .. } => println!("incremental load desktop benchmark passed ({}): seeded catalog and Chapter Five bodies verified on disk", profile.name()),
                FixtureMode::IncrementalTransferBenchmark => println!("incremental transfer desktop benchmark passed: cached Chapter Five samples verified"),
                FixtureMode::IncrementalBulkUndo(None) => println!("incremental bulk undo smoke passed: stored point 62 and 72 chapter edits verified"),
                                FixtureMode::IncrementalBulkUndo(Some(_)) => println!("incremental bulk undo benchmark passed: stored point 62 and 72 chapter edits verified"),
            }
            app.exit(0);
        }
        Err(cause) => {
            if matches!(mode, FixtureMode::IncrementalBulkUndo(_)) {
                eprintln!("incremental bulk undo smoke failed: {cause}");
            } else {
                eprintln!("desktop smoke failed: {cause}");
            }
            app.exit(1);
        }
    }
}

fn parse_mode(args: &[OsString]) -> Option<(FixtureMode, bool)> {
    let mode = match args {
        [] => (FixtureMode::Baseline, false),
        [flag] if flag == "--smoke" => (FixtureMode::Baseline, true),
        [flag] if flag == "--input-observation" => (FixtureMode::InputObservation, false),
        [flag] if flag == "--project-session" => (FixtureMode::ProjectSession, false),
        [flag] if flag == "--project-session-smoke" => (FixtureMode::ProjectSession, true),
        [flag] if flag == "--project-session-autosave" => {
            (FixtureMode::ProjectSessionAutosave, false)
        }
        [flag] if flag == "--project-session-autosave-smoke" => {
            (FixtureMode::ProjectSessionAutosave, true)
        }
        [flag] if flag == "--project-session-paste" => (FixtureMode::ProjectSessionPaste, false),
        [flag] if flag == "--project-session-paste-smoke" => {
            (FixtureMode::ProjectSessionPaste, true)
        }
        [flag] if flag == "--incremental-session" => (FixtureMode::IncrementalSession, false),
        [flag] if flag == "--incremental-session-smoke" => (FixtureMode::IncrementalSession, true),
        [flag] if flag == "--incremental-writing-preview" => {
            (FixtureMode::IncrementalWritingPreview, false)
        }
        [flag] if flag == "--incremental-writing-preview-smoke" => {
            (FixtureMode::IncrementalWritingPreview, true)
        }
        #[cfg(feature = "desktop-sample-project")]
        [flag, _] if flag == "--create-sample-project" => (
            FixtureMode::SampleProject(SampleProjectAction::Create),
            false,
        ),
        #[cfg(feature = "desktop-sample-project")]
        [flag, _] if flag == "--open-sample-project" => {
            (FixtureMode::SampleProject(SampleProjectAction::Open), false)
        }
        #[cfg(feature = "desktop-restart-trial")]
        [flag] if flag == "--incremental-desktop-restart-create" => (
            FixtureMode::IncrementalDesktopRestart(RestartPhase::Create),
            true,
        ),
        #[cfg(feature = "desktop-restart-trial")]
        [flag] if flag == "--incremental-desktop-restart-reopen" => (
            FixtureMode::IncrementalDesktopRestart(RestartPhase::Reopen),
            true,
        ),
        [flag] if flag == "--incremental-bulk-undo" => {
            (FixtureMode::IncrementalBulkUndo(None), false)
        }
        [flag] if flag == "--incremental-bulk-undo-smoke" => {
            (FixtureMode::IncrementalBulkUndo(None), true)
        }
        [flag, profile, rest @ ..] if flag == "--incremental-bulk-undo-benchmark" => {
            let profile = LoadBenchmarkProfile::from_name(profile.to_str()?)?;
            let presentation = match rest {
                [] => BulkUndoPresentation::Mounted,
                [flag] if flag == "--detached-mount" => BulkUndoPresentation::Detached,
                [flag] if flag == "--skip-mount" => BulkUndoPresentation::StateOnly,
                [flag] if flag == "--cap-layout" => BulkUndoPresentation::LayoutCapped,
                [flag] if flag == "--scroll-layout" => BulkUndoPresentation::ScrollLayout,
                _ => return None,
            };
            let benchmark = BulkUndoBenchmark {
                profile,
                presentation,
            };
            (FixtureMode::IncrementalBulkUndo(Some(benchmark)), true)
        }
        [flag, size] if flag == "--incremental-session-benchmark" && size == "61" => (
            FixtureMode::IncrementalBenchmark(BenchmarkSize::Points61),
            true,
        ),
        [flag, size] if flag == "--incremental-session-benchmark" && size == "601" => (
            FixtureMode::IncrementalBenchmark(BenchmarkSize::Points601),
            true,
        ),
        [flag] if flag == "--incremental-transfer-benchmark" => {
            (FixtureMode::IncrementalTransferBenchmark, true)
        }
        [flag, profile, rest @ ..]
            if flag == "--incremental-load-benchmark"
                && (rest.is_empty() || matches!(rest, [raw] if raw == "--raw")) =>
        {
            let profile = LoadBenchmarkProfile::from_name(profile.to_str()?)?;
            let raw = !rest.is_empty();
            (FixtureMode::IncrementalLoadBenchmark { profile, raw }, true)
        }
        _ => return None,
    };
    Some(mode)
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let Some((mode, smoke)) = parse_mode(&args) else {
        eprintln!(
            "usage: save-reopen-fixture [--smoke|--input-observation|--project-session|--project-session-smoke|--project-session-paste|--project-session-paste-smoke|--project-session-autosave|--project-session-autosave-smoke|--incremental-session|--incremental-session-smoke|--incremental-writing-preview|--incremental-writing-preview-smoke|--incremental-session-benchmark <61|601>|--incremental-load-benchmark <baseline|chapter|outline> [--raw]|--incremental-transfer-benchmark|--incremental-bulk-undo|--incremental-bulk-undo-smoke|--incremental-bulk-undo-benchmark <baseline|chapter|outline> [--skip-mount|--detached-mount|--cap-layout|--scroll-layout]]"
        );
        #[cfg(feature = "desktop-restart-trial")]
        eprintln!("restart harness: --incremental-desktop-restart-create | --incremental-desktop-restart-reopen (requires WIDE_INCREMENTAL_DESKTOP_RESTART_ROOT)");
        #[cfg(feature = "desktop-sample-project")]
        eprintln!("sample project: --create-sample-project <absolute new folder> | --open-sample-project <absolute existing folder>");
        std::process::exit(2);
    };
    #[cfg(feature = "desktop-sample-project")]
    let mut sample_title = None;
    let (fixture, incremental) = match mode {
        FixtureMode::Baseline => (Some(Fixture::start()), None),
        FixtureMode::ProjectSession | FixtureMode::ProjectSessionAutosave => {
            (Some(Fixture::start_project_session()), None)
        }
        FixtureMode::ProjectSessionPaste => (Some(Fixture::start_project_session_paste()), None),
        FixtureMode::IncrementalSession => (None, Some(IncrementalFixture::start())),
        FixtureMode::IncrementalWritingPreview => {
            (None, Some(IncrementalFixture::start_writing_preview()))
        }
        #[cfg(feature = "desktop-sample-project")]
        FixtureMode::SampleProject(action) => {
            let path = std::path::Path::new(&args[1]);
            match action.start(path) {
                Ok((project, root)) => {
                    sample_title =
                        Some(format!("Writer's IDE sample project — {}", root.display()));
                    (None, Some(Ok(project)))
                }
                Err(cause) => {
                    eprintln!("Sample project error for {path:?}: {cause}");
                    std::process::exit(1);
                }
            }
        }
        #[cfg(feature = "desktop-restart-trial")]
        FixtureMode::IncrementalDesktopRestart(phase) => (None, Some(phase.start())),
        FixtureMode::IncrementalBenchmark(size) => {
            (None, Some(IncrementalFixture::start_benchmark(size)))
        }
        FixtureMode::IncrementalLoadBenchmark { profile, .. } => (
            None,
            Some(IncrementalFixture::start_load_benchmark(profile)),
        ),
        FixtureMode::InputObservation | FixtureMode::IncrementalTransferBenchmark => (None, None),
        FixtureMode::IncrementalBulkUndo(benchmark) => (
            None,
            Some(IncrementalFixture::start_bulk_undo(
                benchmark.map_or(LoadBenchmarkProfile::Baseline, |benchmark| {
                    benchmark.profile
                }),
            )),
        ),
    };
    let transfer = mode
        .prepare_transfer()
        .expect("prepare generated transfer samples");
    let fixture =
        fixture.map(|result| Arc::new(result.expect("start generated save/reopen project")));
    let incremental =
        incremental.map(|result| Arc::new(result.expect("start generated incremental session")));
    let app = tauri::Builder::default()
        .manage(fixture.as_ref().map(Arc::downgrade).unwrap_or_default())
        .manage(incremental.as_ref().map(Arc::downgrade).unwrap_or_default())
        .manage(transfer)
        .manage(SmokeMode {
            enabled: smoke,
            fixture: mode,
        })
        .setup(move |app| {
            let config = &app.config().app.windows[0];
            let mut window = WebviewWindowBuilder::from_config(app, config)?;
            #[cfg(feature = "desktop-sample-project")]
            if let Some(title) = &sample_title {
                window = window.title(title);
            }
            let mode_script = match mode {
                FixtureMode::Baseline => None,
                FixtureMode::InputObservation => Some("globalThis.__WIDE_INPUT_OBSERVATION__ = true;".into()),
                FixtureMode::ProjectSession => Some("globalThis.__WIDE_PROJECT_SESSION__ = true;".into()),
                FixtureMode::ProjectSessionPaste => Some("globalThis.__WIDE_PROJECT_SESSION__ = true; globalThis.__WIDE_PROJECT_SESSION_PASTE__ = true;".into()),
                FixtureMode::ProjectSessionAutosave => Some("globalThis.__WIDE_PROJECT_SESSION__ = true; globalThis.__WIDE_PROJECT_SESSION_AUTOSAVE__ = true;".into()),
                FixtureMode::IncrementalSession => {
                    Some("globalThis.__WIDE_INCREMENTAL_SESSION__ = true;".into())
                }
                FixtureMode::IncrementalWritingPreview => Some("globalThis.__WIDE_INCREMENTAL_SESSION__ = true; globalThis.__WIDE_INCREMENTAL_WRITING_PREVIEW__ = true;".into()),
                #[cfg(feature = "desktop-sample-project")]
                FixtureMode::SampleProject(_) => Some("globalThis.__WIDE_INCREMENTAL_SESSION__ = true; globalThis.__WIDE_INCREMENTAL_WRITING_PREVIEW__ = true; globalThis.__WIDE_MANUAL_SAMPLE_PROJECT__ = true;".into()),
                #[cfg(feature = "desktop-restart-trial")]
                FixtureMode::IncrementalDesktopRestart(phase) => Some(format!(
                    "globalThis.__WIDE_INCREMENTAL_SESSION__ = true; globalThis.__WIDE_INCREMENTAL_WRITING_PREVIEW__ = true; globalThis.__WIDE_INCREMENTAL_RESTART_PHASE__ = '{}';",
                    phase.name()
                )),
                FixtureMode::IncrementalBenchmark(size) => {
                    app.add_capability(
                        CapabilityBuilder::new("save-reopen-benchmark-stats")
                            .webview(&config.label)
                            .permission("allow-incremental-benchmark-stats"),
                    )?;
                    Some(format!("globalThis.__WIDE_INCREMENTAL_SESSION__ = true; globalThis.__WIDE_INCREMENTAL_BENCHMARK__ = {};", size.points()))
                }
                FixtureMode::IncrementalLoadBenchmark { profile, raw } => {
                    let mut script = format!(
                        "globalThis.__WIDE_INCREMENTAL_SESSION__ = true; globalThis.__WIDE_INCREMENTAL_LOAD_BENCHMARK__ = '{}';",
                        profile.name()
                    );
                    if raw {
                        app.add_capability(
                            CapabilityBuilder::new("save-reopen-raw-load-benchmark")
                                .webview(&config.label)
                                .permission("allow-incremental-load-body-raw"),
                        )?;
                        script.push_str(" globalThis.__WIDE_INCREMENTAL_LOAD_RAW__ = true;");
                    }
                    Some(script)
                }
                FixtureMode::IncrementalTransferBenchmark => {
                    app.add_capability(
                        CapabilityBuilder::new("save-reopen-transfer-benchmark")
                            .webview(&config.label)
                            .permission("allow-transfer-benchmark-control")
                            .permission("allow-transfer-benchmark-json")
                            .permission("allow-transfer-benchmark-raw"),
                    )?;
                    Some("globalThis.__WIDE_INCREMENTAL_TRANSFER_BENCHMARK__ = true;".into())
                }
                FixtureMode::IncrementalBulkUndo(benchmark) => {
                    let mut script = "globalThis.__WIDE_INCREMENTAL_BULK_UNDO__ = true;".to_owned();
                    if let Some(benchmark) = benchmark {
                        script.push_str(&format!(
                            "globalThis.__WIDE_BULK_UNDO_BENCHMARK__ = {{ profile: '{}', presentation: '{}' }};",
                            benchmark.profile.name(), benchmark.presentation.name()
                        ));
                    }
                    Some(script)
                }
            };
            if let Some(script) = mode_script {
                window = window.initialization_script(script);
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
            let window = window
                .on_page_load(move |_webview, payload| {
                    if smoke && matches!(payload.event(), PageLoadEvent::Finished) {
                        println!("desktop smoke loaded {}", payload.url());
                    }
                    #[cfg(feature = "desktop-sample-project")]
                    if matches!(mode, FixtureMode::SampleProject(_)) && matches!(payload.event(), PageLoadEvent::Finished) {
                        println!("Sample project WebView loaded.");
                    }
                })
                .build()?;
            if matches!(mode, FixtureMode::InputObservation) {
                let observer = window.clone();
                window.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        if let Err(error) = observer.eval(
                            "window.dispatchEvent(new Event('wide-fixture-close-request'));",
                        ) {
                            eprintln!("input observation could not report native Close: {error}");
                        }
                    }
                });
                println!("Input observation window opened. Stop the fixture with Ctrl+C.");
            }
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
            incremental_catalog,
            incremental_body,
            incremental_load_body_raw,
            incremental_benchmark_stats,
            incremental_save,
            incremental_status,
            incremental_release,
            transfer_benchmark_control,
            transfer_benchmark_json,
            transfer_benchmark_raw,
        ])
        .build(tauri::generate_context!())
        .expect("build standalone save/reopen fixture");
    let code = app.run_return(|_, _| {});
    drop(fixture);
    drop(incremental);
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_observation_is_manual_only() {
        let flag = OsString::from("--input-observation");
        assert!(matches!(
            parse_mode(std::slice::from_ref(&flag)),
            Some((FixtureMode::InputObservation, false))
        ));
        assert!(parse_mode(&[flag, "--smoke".into()]).is_none());
    }

    #[test]
    fn writing_preview_flags_select_the_opt_in_mode_and_optional_smoke() {
        for (flag, smoke) in [
            ("--incremental-writing-preview", false),
            ("--incremental-writing-preview-smoke", true),
        ] {
            let flag = OsString::from(flag);
            let Some((FixtureMode::IncrementalWritingPreview, enabled)) =
                parse_mode(std::slice::from_ref(&flag))
            else {
                panic!("writing preview flag not accepted: {flag:?}");
            };
            assert_eq!(enabled, smoke);
            assert!(parse_mode(&[flag, "--smoke".into()]).is_none());
        }
        assert!(matches!(
            parse_mode(&["--incremental-session".into()]),
            Some((FixtureMode::IncrementalSession, false))
        ));
    }

    #[test]
    fn sample_project_commands_require_the_feature_and_exactly_one_path() {
        for (name, create) in [
            ("--create-sample-project", true),
            ("--open-sample-project", false),
        ] {
            let flag = OsString::from(name);
            assert!(parse_mode(std::slice::from_ref(&flag)).is_none());
            let mode = parse_mode(&[flag.clone(), "/sample folder".into()]);
            #[cfg(feature = "desktop-sample-project")]
            assert!(
                matches!(mode, Some((FixtureMode::SampleProject(SampleProjectAction::Create), false)) if create)
                    || matches!(mode, Some((FixtureMode::SampleProject(SampleProjectAction::Open), false)) if !create)
            );
            #[cfg(not(feature = "desktop-sample-project"))]
            assert!(
                mode.is_none(),
                "unexpected sample project command (create: {create})"
            );
            assert!(parse_mode(&[flag, "/sample folder".into(), "--smoke".into()]).is_none());
        }
    }

    #[test]
    fn desktop_restart_flags_require_the_trial_feature_and_accept_no_path() {
        for (flag, phase_name) in [
            ("--incremental-desktop-restart-create", "create"),
            ("--incremental-desktop-restart-reopen", "reopen"),
        ] {
            let flag = OsString::from(flag);
            let mode = parse_mode(std::slice::from_ref(&flag));
            #[cfg(feature = "desktop-restart-trial")]
            assert!(
                matches!(mode, Some((FixtureMode::IncrementalDesktopRestart(phase), true)) if phase.name() == phase_name)
            );
            #[cfg(not(feature = "desktop-restart-trial"))]
            assert!(
                mode.is_none(),
                "unexpectedly accepted restart phase {phase_name}"
            );
            assert!(parse_mode(&[flag, "project-folder".into()]).is_none());
        }
    }

    #[test]
    fn transfer_benchmark_requires_its_standalone_flag_and_enables_smoke() {
        let flag = OsString::from("--incremental-transfer-benchmark");
        let Some((FixtureMode::IncrementalTransferBenchmark, true)) =
            parse_mode(std::slice::from_ref(&flag))
        else {
            panic!("transfer benchmark mode not accepted");
        };
        for extra in ["small", "large", "--smoke", ""] {
            assert!(parse_mode(&[flag.clone(), extra.into()]).is_none());
        }
        assert!(parse_mode(&["--incremental-transfer-benchmark-smoke".into()]).is_none());
    }

    #[test]
    fn other_modes_do_not_install_transfer_samples() {
        for mode in [
            FixtureMode::Baseline,
            FixtureMode::ProjectSession,
            FixtureMode::IncrementalSession,
            FixtureMode::IncrementalBenchmark(BenchmarkSize::Points61),
            FixtureMode::IncrementalLoadBenchmark {
                profile: LoadBenchmarkProfile::Baseline,
                raw: false,
            },
            FixtureMode::IncrementalLoadBenchmark {
                profile: LoadBenchmarkProfile::Baseline,
                raw: true,
            },
        ] {
            assert!(mode.prepare_transfer().unwrap().get().is_err());
        }
    }

    #[test]
    fn transfer_report_requires_bounded_json_object() {
        assert_eq!(
            transfer_report(Some("{\n\"samples\": [1, 2]\n}"))
                .unwrap()
                .to_string(),
            "{\"samples\":[1,2]}"
        );
        for invalid in [None, Some("not JSON"), Some("[1,2]"), Some("null")] {
            assert!(transfer_report(invalid).is_err());
        }
        let json = r#"{"label":"é"}"#;
        let padding = " ".repeat(TRANSFER_REPORT_MAX_BYTES - json.len());
        let at_limit = format!("{json}{padding}");
        assert_eq!(at_limit.len(), TRANSFER_REPORT_MAX_BYTES);
        assert!(transfer_report(Some(&at_limit)).is_ok());
        assert!(transfer_report(Some(&format!("{at_limit} "))).is_err());
    }

    #[test]
    fn load_benchmark_requires_named_profile_and_optional_exact_final_raw_flag() {
        let flag = "--incremental-load-benchmark";
        for name in ["baseline", "chapter", "outline"] {
            for raw in [false, true] {
                let mut args = vec![flag.into(), name.into()];
                if raw {
                    args.push("--raw".into());
                }
                let Some((mode @ FixtureMode::IncrementalLoadBenchmark { profile, .. }, true)) =
                    parse_mode(&args)
                else {
                    panic!("load benchmark arguments not accepted: {args:?}");
                };
                assert_eq!(profile.name(), name);
                assert_eq!(mode.require_raw_load().is_ok(), raw);
            }
        }
        for invalid in ["Baseline", "61", "601", "", "./chapter"] {
            assert!(parse_mode(&[flag.into(), invalid.into()]).is_none());
            assert!(parse_mode(&[flag.into(), invalid.into(), "--raw".into()]).is_none());
        }
        for invalid in ["extra", "raw", "--Raw", "--raw=true", "--raw "] {
            assert!(parse_mode(&[flag.into(), "chapter".into(), invalid.into()]).is_none());
        }
        for invalid in [
            vec![flag],
            vec![flag, "--raw"],
            vec![flag, "--raw", "chapter"],
            vec![flag, "chapter", "--raw", "--raw"],
            vec!["--incremental-transfer-benchmark", "--raw"],
            vec!["--incremental-session-benchmark", "61", "--raw"],
            vec!["--raw"],
        ] {
            let args: Vec<_> = invalid.into_iter().map(OsString::from).collect();
            assert!(parse_mode(&args).is_none(), "{args:?}");
        }
    }

    #[test]
    fn bulk_undo_flags_select_only_the_readonly_trial_and_optional_smoke() {
        for (flag, smoke) in [
            ("--incremental-bulk-undo", false),
            ("--incremental-bulk-undo-smoke", true),
        ] {
            let flag = OsString::from(flag);
            let Some((mode @ FixtureMode::IncrementalBulkUndo(None), actual_smoke)) =
                parse_mode(std::slice::from_ref(&flag))
            else {
                panic!("bulk undo mode not accepted");
            };
            assert_eq!(actual_smoke, smoke);
            assert!(mode.require_raw_load().is_err());
            assert!(mode.prepare_transfer().unwrap().get().is_err());
            for extra in ["--raw", "--smoke", "./project"] {
                assert!(parse_mode(&[flag.clone(), extra.into()]).is_none());
            }
        }
    }

    #[test]
    fn bulk_undo_benchmark_requires_exact_profile_and_is_not_raw_mode() {
        let flag = OsString::from("--incremental-bulk-undo-benchmark");
        for profile in [
            LoadBenchmarkProfile::Baseline,
            LoadBenchmarkProfile::Chapter,
            LoadBenchmarkProfile::Outline,
        ] {
            for (option, presentation) in [
                (None, BulkUndoPresentation::Mounted),
                (Some("--detached-mount"), BulkUndoPresentation::Detached),
                (Some("--skip-mount"), BulkUndoPresentation::StateOnly),
                (Some("--cap-layout"), BulkUndoPresentation::LayoutCapped),
                (Some("--scroll-layout"), BulkUndoPresentation::ScrollLayout),
            ] {
                let mut args = vec![flag.clone(), profile.name().into()];
                args.extend(option.map(OsString::from));
                let Some((mode @ FixtureMode::IncrementalBulkUndo(Some(parsed)), true)) =
                    parse_mode(&args)
                else {
                    panic!("bulk Undo benchmark profile not accepted");
                };
                assert_eq!(parsed.profile, profile);
                assert_eq!(parsed.presentation, presentation);
                assert!(mode.require_raw_load().is_err());
            }
        }
        assert!(parse_mode(std::slice::from_ref(&flag)).is_none());
        assert!(parse_mode(&[flag.clone(), "unknown".into()]).is_none());
        assert!(parse_mode(&[flag.clone(), "chapter".into(), "--raw".into()]).is_none());
        assert!(parse_mode(&[flag.clone(), "--skip-mount".into(), "chapter".into()]).is_none());
        assert!(parse_mode(&[
            flag.clone(),
            "chapter".into(),
            "--skip-mount".into(),
            "--raw".into()
        ])
        .is_none());
        assert!(parse_mode(&[
            flag,
            "chapter".into(),
            "--scroll-layout".into(),
            "--cap-layout".into()
        ])
        .is_none());
    }

    #[test]
    fn only_raw_load_mode_passes_state_guard() {
        for mode in [
            FixtureMode::Baseline,
            FixtureMode::ProjectSession,
            FixtureMode::IncrementalSession,
            FixtureMode::IncrementalBenchmark(BenchmarkSize::Points61),
            FixtureMode::IncrementalTransferBenchmark,
        ] {
            assert!(mode.require_raw_load().is_err());
        }
    }
}
