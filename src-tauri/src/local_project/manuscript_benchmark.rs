use std::{
    ffi::OsStr,
    io::{self, Write},
    sync::Arc,
    time::Instant,
};

use serde::Serialize;
use serde_json::{json, Value};
#[cfg(target_os = "macos")]
use tauri::{
    menu::{Menu, PredefinedMenuItem, Submenu},
    AppHandle,
};
use tauri::{
    utils::config::AppConfig, webview::NewWindowResponse, App, Context, Manager, State, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, Wry,
};
use tempfile::TempDir;
use tokio::sync::Mutex;

use super::{pick_folder, storage, work, Chapter, ChapterEdit, Project};
use crate::startup_mode::MANUSCRIPT_PRODUCT;

mod branching;
mod comparison;
mod history_trial;

const OPT_IN: &str = include_str!("../../tauri.manuscript-benchmark.conf.json");
const LABEL: &str = "manuscript-benchmark";
const STRATEGY_ENV: &str = "WIDE_MANUSCRIPT_BENCHMARK_STRATEGY";
const PROJECT_TITLE: &str = "Manuscript Benchmark";
const CHAPTERS: usize = 64;
const PARAGRAPHS: usize = 24;
const REPORT_LIMIT: usize = 64 * 1024;
// Match performance/manuscript-benchmark-helpers.ts.
const PASSAGE: &str = "The lantern swung above the empty road as the last carriage carried a sealed letter across the valley before sunrise.";

struct Fixture {
    // Release the project and its writer lease before removing the directory.
    project: Project,
    _directory: TempDir,
    chapters: Vec<Chapter>,
}

impl Fixture {
    fn create() -> storage::Result<Self> {
        let directory = tempfile::Builder::new()
            .prefix("wide-manuscript-benchmark-")
            .tempdir_in("/private/tmp")?;
        let mut project = Project::create(directory.path(), PROJECT_TITLE)?;
        let initial = project.summary();
        let mut chapters = initial.chapters;
        chapters.extend((2..=CHAPTERS).map(|number| Chapter {
            id: format!("{number:032}"),
            title: format!("Chapter {number}"),
        }));
        let edits = chapters
            .iter()
            .map(|chapter| ChapterEdit {
                id: chapter.id.clone(),
                document: generate_body(&chapter.title).to_string(),
            })
            .collect();
        let receipt = project.save(
            "manuscript benchmark seed".into(),
            initial.commit,
            chapters.clone(),
            edits,
            &[],
        )?;
        if !receipt.visible_files_current || !receipt.index_current {
            return Err("The benchmark project did not finish saving.".into());
        }
        drop(project);
        let project = Project::open(&directory.path().join(PROJECT_TITLE))?;
        let reopened = project.summary();
        if reopened.commit != receipt.commit || reopened.chapters != chapters {
            return Err("The benchmark project did not reopen at the seeded revision.".into());
        }
        Ok(Self {
            project,
            _directory: directory,
            chapters: reopened.chapters,
        })
    }

    fn chapter(&self, index: usize) -> storage::Result<ChapterRead> {
        let id = &self.chapters[index].id;
        let started = Instant::now();
        let document = self.project.chapter(id)?;
        let native_read_ms = started.elapsed().as_secs_f64() * 1_000.0;
        Ok(ChapterRead {
            document,
            native_read_ms,
        })
    }
}

fn generate_body(title: &str) -> Value {
    generate_body_with_break(title, 12)
}

fn generate_body_with_break(title: &str, break_after: usize) -> Value {
    let mut content = Vec::with_capacity(PARAGRAPHS + 2);
    content.push(json!({
        "type": "heading",
        "attrs": { "level": 2 },
        "content": [{ "type": "text", "text": title }],
    }));
    for paragraph in 1..=PARAGRAPHS {
        content.push(json!({
            "type": "paragraph",
            "content": [
                { "type": "text", "text": format!("{title} paragraph {paragraph}: {PASSAGE} ") },
                { "type": "text", "text": PASSAGE, "marks": [{ "type": "italic" }] },
                { "type": "text", "text": format!(" {PASSAGE}") },
            ],
        }));
        if paragraph == break_after {
            content.push(json!({ "type": "pageEnd" }));
        }
    }
    json!({ "type": "doc", "content": content })
}

enum Workload {
    Chapters(Box<Fixture>),
    Branching(branching::History),
    Comparison(comparison::Comparison),
    HistoryTrial(history_trial::Trial),
    HistoryScaling(history_trial::Trial),
    HistoryCopy {
        trial: history_trial::Trial,
        allow_merges: bool,
    },
    HistoryCopyPending {
        allow_merges: bool,
    },
}

#[derive(Clone)]
struct Session(Arc<Mutex<Option<Workload>>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChapterRead {
    document: String,
    native_read_ms: f64,
}

fn check_label(label: &str) -> Result<(), String> {
    if label != LABEL {
        return Err("Only the benchmark window can use the benchmark commands.".into());
    }
    Ok(())
}

fn chapter_index(number: usize) -> Result<usize, String> {
    if !(1..=CHAPTERS).contains(&number) {
        return Err("Chapter number must be between 1 and 64.".into());
    }
    Ok(number - 1)
}

#[tauri::command]
async fn manuscript_benchmark_chapter(
    window: WebviewWindow,
    session: State<'_, Session>,
    number: usize,
) -> Result<ChapterRead, String> {
    check_label(window.label())?;
    let index = chapter_index(number)?;
    let guard = Arc::clone(&session.0)
        .try_lock_owned()
        .map_err(|_| "A benchmark chapter read is already in progress.")?;
    work(move || {
        let Some(Workload::Chapters(fixture)) = guard.as_ref() else {
            return Err("No chapter benchmark is active.".into());
        };
        fixture.chapter(index)
    })
    .await
}

#[tauri::command]
async fn manuscript_benchmark_branching(
    window: WebviewWindow,
    session: State<'_, Session>,
    operation: branching::Operation,
) -> Result<branching::Revision, String> {
    check_label(window.label())?;
    let mut guard = Arc::clone(&session.0)
        .try_lock_owned()
        .map_err(|_| "A benchmark operation is already in progress.")?;
    work(move || {
        let Some(Workload::Branching(history)) = guard.as_mut() else {
            return Err("No branching benchmark is active.".into());
        };
        history.run(operation)
    })
    .await
}

#[tauri::command]
async fn manuscript_benchmark_compare_history(
    window: WebviewWindow,
    session: State<'_, Session>,
    operation: branching::Operation,
) -> Result<comparison::Reply, String> {
    check_label(window.label())?;
    let mut guard = Arc::clone(&session.0)
        .try_lock_owned()
        .map_err(|_| "A benchmark operation is already in progress.")?;
    work(move || {
        let Some(Workload::Comparison(history)) = guard.as_mut() else {
            return Err("No history comparison is active.".into());
        };
        history.run(operation)
    })
    .await
}

#[tauri::command]
async fn manuscript_benchmark_history_footprint(
    window: WebviewWindow,
    session: State<'_, Session>,
) -> Result<comparison::Footprint, String> {
    check_label(window.label())?;
    let guard = Arc::clone(&session.0)
        .try_lock_owned()
        .map_err(|_| "A benchmark operation is already in progress.")?;
    work(move || {
        let Some(Workload::Comparison(history)) = guard.as_ref() else {
            return Err("No history comparison is active.".into());
        };
        history.footprint()
    })
    .await
}

#[tauri::command]
async fn manuscript_history_trial(
    window: WebviewWindow,
    session: State<'_, Session>,
    request: history_trial::Request,
) -> Result<history_trial::State, String> {
    check_label(window.label())?;
    let mut guard = Arc::clone(&session.0)
        .try_lock_owned()
        .map_err(|_| "A benchmark operation is already in progress.")?;
    work(move || match guard.as_mut() {
        Some(Workload::HistoryScaling(trial)) => {
            let start = Instant::now();
            let mut state = trial.run(request)?;
            state.native_ms = Some(start.elapsed().as_secs_f64() * 1000.0);
            Ok(state)
        }
        Some(Workload::HistoryTrial(trial) | Workload::HistoryCopy { trial, .. }) => {
            trial.run(request)
        }
        _ => Err("No Git history trial is active.".into()),
    })
    .await
}

#[tauri::command]
async fn manuscript_history_copy_project(
    window: WebviewWindow,
    session: State<'_, Session>,
) -> Result<Option<history_trial::State>, String> {
    check_label(window.label())?;
    let guard = Arc::clone(&session.0)
        .try_lock_owned()
        .map_err(|_| "A benchmark operation is already in progress.")?;
    let Some(&Workload::HistoryCopyPending { allow_merges }) = guard.as_ref() else {
        return Err("The project copy picker is only available before a copy is loaded.".into());
    };
    let (mut guard, folder) =
        pick_folder(window, guard, "Choose a saved WIDE project to copy").await?;
    let Some(folder) = folder else {
        return Ok(None);
    };
    work(move || {
        let mut trial = history_trial::Trial::copy_project(&folder, allow_merges)?;
        let snapshot = trial.run(history_trial::Request::Status)?;
        *guard = Some(Workload::HistoryCopy {
            trial,
            allow_merges,
        });
        Ok(Some(snapshot))
    })
    .await
}

fn close_history_copy(workload: &mut Option<Workload>) -> storage::Result<()> {
    match workload.as_ref() {
        Some(Workload::HistoryCopy { allow_merges, .. }) => {
            *workload = Some(Workload::HistoryCopyPending {
                allow_merges: *allow_merges,
            });
            Ok(())
        }
        Some(Workload::HistoryCopyPending { .. }) => Ok(()),
        _ => Err("Only a copy opened through the trial picker can be closed here.".into()),
    }
}

#[tauri::command]
async fn manuscript_history_close_copy(
    window: WebviewWindow,
    session: State<'_, Session>,
) -> Result<(), String> {
    check_label(window.label())?;
    let mut guard = Arc::clone(&session.0)
        .try_lock_owned()
        .map_err(|_| "A benchmark operation is already in progress.")?;
    work(move || close_history_copy(&mut guard)).await
}

fn format_report(report: &Value) -> Result<(String, i32), String> {
    let fields = report.as_object().ok_or("The report must be an object.")?;
    let json = serde_json::to_string(report).map_err(|error| error.to_string())?;
    if json.len() > REPORT_LIMIT {
        return Err("The report exceeds 64 KiB.".into());
    }
    let exit_code = i32::from(fields.contains_key("error"));
    Ok((json, exit_code))
}

#[tauri::command]
fn manuscript_benchmark_finish(
    window: WebviewWindow,
    session: State<'_, Session>,
    mut report: Value,
) -> Result<(), String> {
    check_label(window.label())?;
    let mut guard = session
        .0
        .try_lock()
        .map_err(|_| "A benchmark chapter read is still in progress.")?;
    if guard.is_none() {
        return Err("The benchmark has already reported a result.".into());
    }
    if let (Some(Workload::HistoryScaling(_)), Some(fields)) =
        (guard.as_ref(), report.as_object_mut())
    {
        fields.insert("nativePeakRssBytes".into(), json!(native_peak_rss_bytes()));
    }
    let (json, exit_code) = format_report(&report)?;
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "manuscript-benchmark:{json}").map_err(|error| error.to_string())?;
    stdout.flush().map_err(|error| error.to_string())?;
    drop(stdout);
    drop(guard.take());
    drop(guard);
    window.app_handle().exit(exit_code);
    Ok(())
}

fn native_peak_rss_bytes() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
        // On success getrusage initializes the output. macOS reports ru_maxrss in bytes.
        if unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) } == 0 {
            return u64::try_from(unsafe { usage.assume_init() }.ru_maxrss).ok();
        }
    }
    None
}

fn window_path(value: Option<&OsStr>) -> storage::Result<&'static str> {
    match value.and_then(OsStr::to_str) {
        Some("contiguous") => Ok("index.html?case=sparse-manuscript&native=1&strategy=contiguous"),
        Some("windowed") => Ok("index.html?case=sparse-manuscript&native=1&strategy=windowed"),
        Some("bulk-edit-32") => Ok("index.html?case=native-bulk-manuscript&chapters=32"),
        Some("bulk-edit-64") => Ok("index.html?case=native-bulk-manuscript&chapters=64"),
        Some("bulk-edit-64-no-layout") => {
            Ok("index.html?case=native-bulk-manuscript&chapters=64&layout=off")
        }
        Some("branching-undo") => Ok("index.html?case=native-branching-undo"),
        Some("history-git") => Ok("index.html?case=native-branching-undo&store=git"),
        Some("history-sqlite") => Ok("index.html?case=native-branching-undo&store=sqlite"),
        Some("git-history-trial") => Ok("index.html?case=git-history-trial"),
        Some("git-history-trial-check") => Ok("index.html?case=git-history-trial&check=1"),
        Some("git-history-copy") => Ok("index.html?case=git-history-trial&copy=1"),
        Some("git-history-copy-check") => Ok("index.html?case=git-history-trial&copyCheck=1"),
        Some("git-history-workspace") => Ok("index.html?case=git-history-workspace"),
        Some("git-history-workspace-contiguous") => {
            Ok("index.html?case=git-history-workspace&contiguous=1")
        }
        Some("git-workspace-scale-2") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=2"),
        Some("git-workspace-scale-8") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=8"),
        Some("git-workspace-scale-16") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=16"),
        Some("git-workspace-scale-cooperative-2") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=2&open=cooperative"),
        Some("git-workspace-scale-cooperative-8") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=8&open=cooperative"),
        Some("git-workspace-scale-cooperative-16") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=16&open=cooperative"),
        Some("git-workspace-scale-record-sync-2") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=2&record=sync"),
        Some("git-workspace-scale-record-sync-8") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=8&record=sync"),
        Some("git-workspace-scale-record-sync-16") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=16&record=sync"),
        Some("git-workspace-scale-record-cooperative-2") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=2&record=cooperative"),
        Some("git-workspace-scale-record-cooperative-8") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=8&record=cooperative"),
        Some("git-workspace-scale-record-cooperative-16") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=16&record=cooperative"),
        Some("git-workspace-scale-staged-switch-2") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=2&switch=staged"),
        Some("git-workspace-scale-staged-switch-8") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=8&switch=staged"),
        Some("git-workspace-scale-staged-switch-16") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=16&switch=staged"),
        Some("git-workspace-scale-staged-switch-cooperative-2") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=2&switch=cooperative"),
        Some("git-workspace-scale-staged-switch-cooperative-8") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=8&switch=cooperative"),
        Some("git-workspace-scale-staged-switch-cooperative-16") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=16&switch=cooperative"),
        Some("git-workspace-scale-viewport-switch-2") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=2&switch=viewport"),
        Some("git-workspace-scale-viewport-switch-8") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=8&switch=viewport"),
        Some("git-workspace-scale-viewport-switch-16") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=16&switch=viewport"),
        Some("git-workspace-scale-viewport-restart-2") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=2&switch=viewport-restart"),
        Some("git-workspace-scale-viewport-restart-8") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=8&switch=viewport-restart"),
        Some("git-workspace-scale-viewport-restart-16") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=16&switch=viewport-restart"),
        Some("git-workspace-manual-repeat-16") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=16&switch=viewport-restart&manualRepeat=1"),
        Some("git-workspace-manual-clipboard-2") => Ok("index.html?case=git-history-workspace&contiguous=1&scale=2&switch=viewport-restart&manualClipboard=1"),
        Some("git-history-workspace-check") => Ok("index.html?case=git-history-workspace&check=1"),
        Some("git-history-workspace-restart-write") => {
            Ok("index.html?case=git-history-workspace&contiguous=1&restart=write")
        }
        Some("git-history-workspace-restart-read") => {
            Ok("index.html?case=git-history-workspace&contiguous=1&restart=read")
        }
        Some("git-history-restart-write") => Ok("index.html?case=git-history-trial&restart=write"),
        Some("git-history-restart-read") => Ok("index.html?case=git-history-trial&restart=read"),
        Some("chapter-add") => {
            Ok("index.html?case=native-bulk-manuscript&chapters=64&workload=chapter-add")
        }
        _ => Err(format!(
            "Set {STRATEGY_ENV} to contiguous, windowed, bulk-edit-32, bulk-edit-64, bulk-edit-64-no-layout, chapter-add, branching-undo, history-git, history-sqlite, git-history-trial, git-history-trial-check, git-history-copy, git-history-copy-check, git-history-workspace, git-history-workspace-contiguous, git-history-workspace-check, git-history-workspace-restart-write, git-history-workspace-restart-read, git-history-restart-write, git-history-restart-read, git-workspace-manual-repeat-16, git-workspace-manual-clipboard-2, or a git-workspace-scale strategy (2, 8, or 16 with optional cooperative-, record-sync-, record-cooperative-, staged-switch-, staged-switch-cooperative-, viewport-switch-, or viewport-restart- prefix)."
        )
        .into()),
    }
}

#[cfg(target_os = "macos")]
fn workspace_menu(app: &AppHandle<Wry>) -> tauri::Result<Menu<Wry>> {
    let quit = PredefinedMenuItem::quit(app, None)?;
    let application = Submenu::with_items(app, MANUSCRIPT_PRODUCT, true, &[&quit])?;
    let cut = PredefinedMenuItem::cut(app, None)?;
    let copy = PredefinedMenuItem::copy(app, None)?;
    let paste = PredefinedMenuItem::paste(app, None)?;
    let select_all = PredefinedMenuItem::select_all(app, None)?;
    let edit = Submenu::with_items(app, "Edit", true, &[&cut, &copy, &paste, &select_all])?;
    Menu::with_items(app, &[&application, &edit])
}

fn create_window(app: &mut App<Wry>, path: &str) -> tauri::Result<WebviewWindow> {
    // WebviewUrl::App joins this with the built-in asset origin as a URL, not a filesystem path.
    let allowed_url = format!("tauri://localhost/{path}");
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(path.into()))
        .title(MANUSCRIPT_PRODUCT)
        .inner_size(1280.0, 900.0)
        .disable_drag_drop_handler()
        .devtools(false)
        .on_navigation(move |url| url.as_str() == allowed_url)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()
}

fn check_config(context: &Context<Wry>) -> storage::Result<()> {
    crate::startup_mode::check(context)?;
    let config = context.config();
    let expected: Value = serde_json::from_str(OPT_IN)?;
    let approved: AppConfig = serde_json::from_value(expected["app"].clone())?;
    if tauri::is_dev()
        || config.build.dev_url.is_some()
        || config.build.before_dev_command.is_some()
        || serde_json::to_value(&config.app)? != serde_json::to_value(approved)?
        || context.assets().get(&"index.html".into()).is_none()
    {
        return Err(
            "The benchmark requires its embedded fixture and exact window and security config."
                .into(),
        );
    }
    Ok(())
}

pub(crate) fn run(context: Context<Wry>) {
    match run_benchmark(context) {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("Manuscript benchmark: {error}");
            std::process::exit(1);
        }
    }
}

fn run_benchmark(context: Context<Wry>) -> storage::Result<i32> {
    check_config(&context)?;
    let input = std::env::var_os(STRATEGY_ENV);
    let path = window_path(input.as_deref())?;
    let strategy = input.as_deref().and_then(OsStr::to_str);
    let manual_workspace = matches!(
        strategy,
        Some("git-workspace-manual-repeat-16" | "git-workspace-manual-clipboard-2")
    );
    let workload = match strategy {
        Some("branching-undo") => Workload::Branching(branching::History::create()?),
        Some("history-git") => {
            Workload::Comparison(comparison::Comparison::create(comparison::Backend::Git)?)
        }
        Some("history-sqlite") => {
            Workload::Comparison(comparison::Comparison::create(comparison::Backend::Sqlite)?)
        }
        Some("git-workspace-manual-clipboard-2") => {
            Workload::HistoryScaling(history_trial::Trial::manual_clipboard()?)
        }
        Some("git-history-trial" | "git-history-trial-check") => {
            Workload::HistoryTrial(history_trial::Trial::create()?)
        }
        Some("git-history-copy" | "git-history-workspace") => Workload::HistoryCopyPending {
            allow_merges: false,
        },
        Some("git-history-workspace-contiguous") => {
            Workload::HistoryCopyPending { allow_merges: true }
        }
        Some("git-history-copy-check" | "git-history-workspace-check") => {
            Workload::HistoryTrial(history_trial::Trial::copy_check()?)
        }
        Some("git-history-restart-write" | "git-history-workspace-restart-write") => {
            Workload::HistoryTrial(history_trial::Trial::restart_run(true)?)
        }
        Some("git-history-restart-read" | "git-history-workspace-restart-read") => {
            Workload::HistoryTrial(history_trial::Trial::restart_run(false)?)
        }
        Some(
            "git-workspace-scale-2"
            | "git-workspace-scale-cooperative-2"
            | "git-workspace-scale-record-sync-2"
            | "git-workspace-scale-record-cooperative-2",
        ) => Workload::HistoryScaling(history_trial::Trial::scaling(2)?),
        Some(
            "git-workspace-scale-8"
            | "git-workspace-scale-cooperative-8"
            | "git-workspace-scale-record-sync-8"
            | "git-workspace-scale-record-cooperative-8",
        ) => Workload::HistoryScaling(history_trial::Trial::scaling(8)?),
        Some(
            "git-workspace-scale-16"
            | "git-workspace-scale-cooperative-16"
            | "git-workspace-scale-record-sync-16"
            | "git-workspace-scale-record-cooperative-16",
        ) => Workload::HistoryScaling(history_trial::Trial::scaling(16)?),
        Some(
            "git-workspace-scale-staged-switch-2"
            | "git-workspace-scale-staged-switch-cooperative-2"
            | "git-workspace-scale-viewport-switch-2"
            | "git-workspace-scale-viewport-restart-2",
        ) => Workload::HistoryScaling(history_trial::Trial::staged_switch(2)?),
        Some(
            "git-workspace-scale-staged-switch-8"
            | "git-workspace-scale-staged-switch-cooperative-8"
            | "git-workspace-scale-viewport-switch-8"
            | "git-workspace-scale-viewport-restart-8",
        ) => Workload::HistoryScaling(history_trial::Trial::staged_switch(8)?),
        Some(
            "git-workspace-scale-staged-switch-16"
            | "git-workspace-scale-staged-switch-cooperative-16"
            | "git-workspace-scale-viewport-switch-16"
            | "git-workspace-scale-viewport-restart-16"
            | "git-workspace-manual-repeat-16",
        ) => Workload::HistoryScaling(history_trial::Trial::staged_switch(16)?),
        _ => Workload::Chapters(Box::new(Fixture::create()?)),
    };
    let allow_copy_picker = matches!(workload, Workload::HistoryCopyPending { .. });
    let session = Session(Arc::new(Mutex::new(Some(workload))));
    let builder = tauri::Builder::default();
    let builder = if allow_copy_picker {
        builder.plugin(tauri_plugin_dialog::init())
    } else {
        builder
    };
    #[cfg(target_os = "macos")]
    let builder = if path.starts_with("index.html?case=git-history-workspace") {
        builder.menu(workspace_menu)
    } else {
        builder
    };
    let app = builder
        .enable_macos_default_menu(false)
        .manage(session.clone())
        .invoke_handler(tauri::generate_handler![
            manuscript_benchmark_chapter,
            manuscript_benchmark_branching,
            manuscript_benchmark_compare_history,
            manuscript_benchmark_history_footprint,
            manuscript_history_trial,
            manuscript_history_copy_project,
            manuscript_history_close_copy,
            manuscript_benchmark_finish,
        ])
        .setup(move |app| {
            create_window(app, path)?;
            Ok(())
        })
        .build(context)?;
    let exit_code = app.run_return(|_, _| {});
    // A manual close is not a successful benchmark. Wait for any admitted read before cleanup.
    let unfinished = session.0.blocking_lock().take();
    if let Some(workload) = unfinished {
        if !manual_workspace
            && !matches!(
                workload,
                Workload::HistoryTrial(_)
                    | Workload::HistoryCopy { .. }
                    | Workload::HistoryCopyPending { .. }
            )
        {
            return Err("The window closed without a benchmark report.".into());
        }
    }
    Ok(exit_code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_and_reopens_all_chapters_then_removes_the_owned_directory() {
        let fixture = Fixture::create().unwrap();
        let directory = fixture._directory.path().to_owned();
        assert_eq!(fixture.chapters.len(), CHAPTERS);
        for number in 1..=CHAPTERS {
            let index = chapter_index(number).unwrap();
            let title = format!("Chapter {number}");
            let read = fixture.chapter(index).unwrap();
            let document: Value = serde_json::from_str(&read.document).unwrap();
            assert_eq!(document, generate_body(&title));
            let blocks = document["content"].as_array().unwrap();
            assert_eq!(blocks.len(), 26);
            assert_eq!(blocks[0]["attrs"]["level"], 2);
            assert_eq!(blocks[13]["type"], "pageEnd");
            assert_eq!(blocks[25]["content"][1]["marks"][0]["type"], "italic");
            assert!(read.native_read_ms.is_finite() && read.native_read_ms >= 0.0);
        }
        drop(fixture);
        assert!(!directory.exists());
    }

    #[test]
    fn validates_request_inputs_and_formats_bounded_reports() {
        assert!(check_label(LABEL).is_ok());
        assert!(check_label("main").is_err());
        assert!(chapter_index(0).is_err());
        assert!(chapter_index(65).is_err());

        assert_eq!(format_report(&json!({})).unwrap().1, 0);
        let (json, status) = format_report(&json!({ "error": "first\nsecond" })).unwrap();
        assert_eq!(status, 1);
        assert_eq!(json.lines().count(), 1);
        assert!(format_report(&json!(null)).is_err());
        assert!(format_report(&json!({ "data": "x".repeat(REPORT_LIMIT) })).is_err());
    }

    #[test]
    fn maps_only_supported_strategies_to_exact_fixture_urls() {
        assert!(window_path(None).is_err());
        for value in [
            "windowed&case=other",
            "bulk-edit-16",
            "bulk-edit-32&chapters=64",
            "bulk-edit-64&layout=off",
            "chapter-add&chapters=32",
            "chapter-add ",
            "branching-undo&case=other",
        ] {
            assert!(window_path(Some(OsStr::new(value))).is_err());
        }

        let base = tauri::Url::parse("tauri://localhost").unwrap();
        for (value, expected) in [
            (
                "contiguous",
                "tauri://localhost/index.html?case=sparse-manuscript&native=1&strategy=contiguous",
            ),
            (
                "windowed",
                "tauri://localhost/index.html?case=sparse-manuscript&native=1&strategy=windowed",
            ),
            (
                "bulk-edit-32",
                "tauri://localhost/index.html?case=native-bulk-manuscript&chapters=32",
            ),
            (
                "bulk-edit-64",
                "tauri://localhost/index.html?case=native-bulk-manuscript&chapters=64",
            ),
            ("history-git", "tauri://localhost/index.html?case=native-branching-undo&store=git"),
            ("history-sqlite", "tauri://localhost/index.html?case=native-branching-undo&store=sqlite"),
            ("git-history-restart-write", "tauri://localhost/index.html?case=git-history-trial&restart=write"),
            ("git-history-restart-read", "tauri://localhost/index.html?case=git-history-trial&restart=read"),
            ("git-history-copy", "tauri://localhost/index.html?case=git-history-trial&copy=1"),
            ("git-history-copy-check", "tauri://localhost/index.html?case=git-history-trial&copyCheck=1"),
            ("git-history-workspace", "tauri://localhost/index.html?case=git-history-workspace"),
            (
                "git-history-workspace-contiguous",
                "tauri://localhost/index.html?case=git-history-workspace&contiguous=1",
            ),
            ("git-history-workspace-check", "tauri://localhost/index.html?case=git-history-workspace&check=1"),
            ("git-workspace-scale-2", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=2"),
            ("git-workspace-scale-8", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=8"),
            ("git-workspace-scale-16", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=16"),
            ("git-workspace-scale-cooperative-2", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=2&open=cooperative"),
            ("git-workspace-scale-cooperative-8", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=8&open=cooperative"),
            ("git-workspace-scale-cooperative-16", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=16&open=cooperative"),
            ("git-workspace-scale-record-sync-2", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=2&record=sync"),
            ("git-workspace-scale-record-cooperative-16", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=16&record=cooperative"),
            ("git-workspace-scale-staged-switch-16", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=16&switch=staged"),
            ("git-workspace-scale-staged-switch-cooperative-2", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=2&switch=cooperative"),
            ("git-workspace-scale-staged-switch-cooperative-8", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=8&switch=cooperative"),
            ("git-workspace-scale-staged-switch-cooperative-16", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=16&switch=cooperative"),
            ("git-workspace-scale-viewport-switch-2", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=2&switch=viewport"),
            ("git-workspace-scale-viewport-switch-8", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=8&switch=viewport"),
            ("git-workspace-scale-viewport-switch-16", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=16&switch=viewport"),
            ("git-workspace-scale-viewport-restart-2", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=2&switch=viewport-restart"),
            ("git-workspace-scale-viewport-restart-8", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=8&switch=viewport-restart"),
            ("git-workspace-scale-viewport-restart-16", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=16&switch=viewport-restart"),
            ("git-workspace-manual-repeat-16", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=16&switch=viewport-restart&manualRepeat=1"),
            ("git-workspace-manual-clipboard-2", "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&scale=2&switch=viewport-restart&manualClipboard=1"),
            (
                "git-history-workspace-restart-write",
                "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&restart=write",
            ),
            (
                "git-history-workspace-restart-read",
                "tauri://localhost/index.html?case=git-history-workspace&contiguous=1&restart=read",
            ),
            (
                "git-history-trial-check",
                "tauri://localhost/index.html?case=git-history-trial&check=1",
            ),
            (
                "git-history-trial",
                "tauri://localhost/index.html?case=git-history-trial",
            ),
            (
                "branching-undo",
                "tauri://localhost/index.html?case=native-branching-undo",
            ),
            (
                "chapter-add",
                "tauri://localhost/index.html?case=native-bulk-manuscript&chapters=64&workload=chapter-add",
            ),
            (
                "bulk-edit-64-no-layout",
                "tauri://localhost/index.html?case=native-bulk-manuscript&chapters=64&layout=off",
            ),
        ] {
            let path = window_path(Some(OsStr::new(value))).unwrap();
            let url = base.join(path).unwrap();
            assert_eq!(url.as_str(), expected);
        }
    }

    #[test]
    fn requires_the_dedicated_config_without_starting_a_window() {
        let mut context = crate::startup_context();
        check_config(&context).unwrap();
        context.config_mut().app.security.csp = None;
        assert!(check_config(&context).is_err());
    }
}
