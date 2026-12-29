#[cfg(target_os = "macos")]
mod file_menu;
#[cfg(feature = "manuscript-window-benchmark")]
pub(crate) mod manuscript_benchmark;
mod storage;

use std::{path::PathBuf, sync::Arc};

use tauri::{Emitter, Manager, RunEvent, State, WebviewWindow, WindowEvent, Wry};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tokio::sync::{oneshot, Mutex, OwnedMutexGuard};

use self::storage::{
    Chapter, ChapterEdit, HistoryCaret, HistoryMove, HistoryRevision, HistoryVisit, Project,
    Receipt, Summary,
};

const EXIT_REQUESTED: &str = "local-project-exit-requested";
const MERGE_TRIAL_ENV: &str = "WIDE_MANUSCRIPT_MERGE_TRIAL";
const MERGE_TRIAL_FLAG: &str =
    "Object.defineProperty(window, '__writersIdeManuscriptMergeTrial', { value: true });";
const CHAPTER_EDITOR_ENV: &str = "WIDE_PROJECT_CHAPTER_EDITOR";
const CHAPTER_EDITOR_FLAG: &str =
    "Object.defineProperty(window, '__writersIdeProjectChapterEditor', { value: true });";
const MAIN_WINDOW: &str = "main";
const HISTORY_TRIAL_ENV: &str = "WIDE_PROJECT_GIT_UNDO_TRIAL";
const BOUNDED_PAGE_TRIAL_ENV: &str = "WIDE_PROJECT_BOUNDED_PAGE_TRIAL";

fn history_enabled() -> bool {
    cfg!(debug_assertions) && std::env::var(HISTORY_TRIAL_ENV).as_deref() == Ok("1")
}

fn require_history() -> Result<(), String> {
    if history_enabled() {
        Ok(())
    } else {
        Err("The Git Undo trial is not enabled.".into())
    }
}

#[derive(Default)]
struct Workspace {
    project: Option<Project>,
    exiting: bool,
}

#[derive(Clone, Default)]
struct Session(Arc<Mutex<Workspace>>);

type Access = OwnedMutexGuard<Workspace>;

impl Session {
    fn access(&self, window: &WebviewWindow) -> Result<Access, String> {
        if window.label() != MAIN_WINDOW {
            return Err("Only the main window can access the local project.".into());
        }
        let guard = Arc::clone(&self.0)
            .try_lock_owned()
            .map_err(|_| "Another project operation is in progress. Try again when it finishes.")?;
        if guard.exiting {
            return Err("Writer's IDE is exiting.".into());
        }
        Ok(guard)
    }

    fn begin_exit(&self) -> bool {
        let Ok(mut guard) = self.0.try_lock() else {
            return false;
        };
        if guard.project.is_some() {
            return false;
        }
        guard.exiting = true;
        true
    }
}

fn opened(guard: &Workspace) -> storage::Result<&Project> {
    guard
        .project
        .as_ref()
        .ok_or_else(|| "No project is open.".into())
}

async fn work<T: Send + 'static>(
    task: impl FnOnce() -> storage::Result<T> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

async fn pick_folder<G: Send + 'static>(
    window: WebviewWindow,
    guard: G,
    title: &'static str,
) -> Result<(G, Option<PathBuf>), String> {
    let (send, receive) = oneshot::channel();
    let parent = window.clone();
    window
        .run_on_main_thread(move || {
            parent
                .dialog()
                .file()
                .set_title(title)
                .set_parent(&parent)
                .pick_folder(move |folder| {
                    // Keep admission until the physical picker returns, even if IPC goes away.
                    let _ = send.send((guard, folder));
                });
        })
        .map_err(|error| error.to_string())?;
    let (guard, folder) = receive
        .await
        .map_err(|_| "The folder picker did not finish.")?;
    match folder {
        None => Ok((guard, None)),
        Some(FilePath::Path(path)) => Ok((guard, Some(path))),
        Some(_) => Err("Choose a local filesystem folder.".into()),
    }
}

enum Selection {
    Create(String),
    Open,
}

async fn select(
    window: WebviewWindow,
    session: &Session,
    selection: Selection,
) -> Result<Option<Summary>, String> {
    let guard = session.access(&window)?;
    if guard.project.is_some() {
        return Err("Close the current project before opening another.".into());
    }
    let title = match &selection {
        Selection::Create(_) => "Choose where to create the new project",
        Selection::Open => "Open a Writer's IDE project folder",
    };
    let (mut guard, folder) = pick_folder(window, guard, title).await?;
    let Some(folder) = folder else {
        return Ok(None);
    };
    work(move || {
        let history = history_enabled();
        let project = match selection {
            Selection::Create(title) => Project::create(&folder, &title)?,
            Selection::Open if history => Project::open_history(&folder)?,
            Selection::Open => Project::open(&folder)?,
        };
        let summary = if history {
            project.history_summary()
        } else {
            project.summary()
        };
        guard.project = Some(project);
        Ok(Some(summary))
    })
    .await
}

#[tauri::command]
async fn local_project_create(
    window: WebviewWindow,
    session: State<'_, Session>,
    title: String,
) -> Result<Option<Summary>, String> {
    select(window, &session, Selection::Create(title)).await
}

#[tauri::command]
async fn local_project_open(
    window: WebviewWindow,
    session: State<'_, Session>,
) -> Result<Option<Summary>, String> {
    select(window, &session, Selection::Open).await
}

#[tauri::command]
async fn local_project_chapter(
    window: WebviewWindow,
    session: State<'_, Session>,
    id: String,
) -> Result<String, String> {
    let guard = session.access(&window)?;
    work(move || opened(&guard)?.chapter(&id)).await
}

#[tauri::command(rename_all = "camelCase")]
async fn local_project_save(
    window: WebviewWindow,
    session: State<'_, Session>,
    attempt: String,
    base_commit: String,
    chapters: Vec<Chapter>,
    edits: Vec<ChapterEdit>,
    retired_chapter_ids: Option<Vec<String>>,
) -> Result<Receipt, String> {
    let mut guard = session.access(&window)?;
    work(move || {
        let project = guard.project.as_mut().ok_or("No project is open.")?;
        let retired_chapter_ids = retired_chapter_ids.as_deref().unwrap_or_default();
        project.save(attempt, base_commit, chapters, edits, retired_chapter_ids)
    })
    .await
}

#[tauri::command(rename_all = "camelCase")]
async fn local_project_record_history(
    window: WebviewWindow,
    session: State<'_, Session>,
    base_commit: String,
    chapters: Vec<Chapter>,
    edits: Vec<ChapterEdit>,
    retired_chapter_ids: Vec<String>,
    caret: Option<HistoryCaret>,
) -> Result<HistoryRevision, String> {
    require_history()?;
    let mut guard = session.access(&window)?;
    work(move || {
        guard
            .project
            .as_mut()
            .ok_or("No project is open.")?
            .record_history_with_caret(base_commit, chapters, edits, &retired_chapter_ids, caret)
    })
    .await
}

#[tauri::command(rename_all = "camelCase")]
async fn local_project_move_history(
    window: WebviewWindow,
    session: State<'_, Session>,
    base_commit: String,
    direction: HistoryMove,
    loaded: Vec<String>,
) -> Result<Option<HistoryVisit>, String> {
    require_history()?;
    let mut guard = session.access(&window)?;
    work(move || {
        guard
            .project
            .as_mut()
            .ok_or("No project is open.")?
            .move_history(&base_commit, direction, loaded)
    })
    .await
}

#[tauri::command(rename_all = "camelCase")]
async fn local_project_preview_history(
    window: WebviewWindow,
    session: State<'_, Session>,
    commit: String,
    preferred_chapter: Option<String>,
) -> Result<storage::HistoryPreview, String> {
    require_history()?;
    let guard = session.access(&window)?;
    work(move || opened(&guard)?.preview_history(&commit, preferred_chapter.as_deref())).await
}

#[tauri::command]
async fn local_project_history_revisions(
    window: WebviewWindow,
    session: State<'_, Session>,
) -> Result<Vec<HistoryRevision>, String> {
    require_history()?;
    let guard = session.access(&window)?;
    work(move || opened(&guard)?.history_revisions()).await
}

#[tauri::command]
async fn local_project_file_update_interval(
    window: WebviewWindow,
    session: State<'_, Session>,
) -> Result<Option<u32>, String> {
    require_history()?;
    let guard = session.access(&window)?;
    work(move || opened(&guard)?.file_update_interval()).await
}

#[tauri::command]
async fn local_project_set_file_update_interval(
    window: WebviewWindow,
    session: State<'_, Session>,
    seconds: Option<u32>,
) -> Result<(), String> {
    require_history()?;
    let guard = session.access(&window)?;
    work(move || opened(&guard)?.set_file_update_interval(seconds)).await
}

#[tauri::command(rename_all = "camelCase")]
async fn local_project_save_history(
    window: WebviewWindow,
    session: State<'_, Session>,
    attempt: String,
    base_commit: String,
    current_commit: String,
) -> Result<Receipt, String> {
    require_history()?;
    let mut guard = session.access(&window)?;
    work(move || {
        guard
            .project
            .as_mut()
            .ok_or("No project is open.")?
            .save_history(attempt, base_commit, current_commit)
    })
    .await
}

#[tauri::command(rename_all = "camelCase")]
async fn local_project_check_save(
    window: WebviewWindow,
    session: State<'_, Session>,
    attempt: String,
    base_commit: String,
) -> Result<Option<Receipt>, String> {
    let guard = session.access(&window)?;
    work(move || opened(&guard)?.check_save(&attempt, &base_commit)).await
}

#[tauri::command]
async fn local_project_copy_saved(
    window: WebviewWindow,
    session: State<'_, Session>,
) -> Result<bool, String> {
    let guard = session.access(&window)?;
    opened(&guard).map_err(|error| error.to_string())?;
    let (guard, parent) = pick_folder(window, guard, "Choose where to create a saved copy").await?;
    let Some(parent) = parent else {
        return Ok(false);
    };
    work(move || {
        opened(&guard)?.copy_saved(&parent)?;
        Ok(true)
    })
    .await
}

#[tauri::command]
async fn local_project_close(
    window: WebviewWindow,
    session: State<'_, Session>,
) -> Result<(), String> {
    let mut guard = session.access(&window)?;
    work(move || {
        guard.project = None;
        Ok(())
    })
    .await
}

#[tauri::command]
fn local_project_finish_exit(
    window: WebviewWindow,
    session: State<'_, Session>,
) -> Result<(), String> {
    let mut guard = session.access(&window)?;
    if guard.project.is_some() {
        return Err("Close the project before exiting.".into());
    }
    guard.exiting = true;
    drop(guard);
    window.app_handle().exit(0);
    Ok(())
}

pub(super) fn install(builder: tauri::Builder<Wry>) -> tauri::Builder<Wry> {
    #[cfg(target_os = "macos")]
    let builder = file_menu::install(builder);

    builder
        .plugin(tauri_plugin_dialog::init())
        .manage(Session::default())
        .append_invoke_initialization_script(
            if std::env::var(MERGE_TRIAL_ENV).as_deref() == Ok("1") {
                MERGE_TRIAL_FLAG
            } else {
                ""
            },
        )
        .append_invoke_initialization_script(
            if std::env::var(CHAPTER_EDITOR_ENV).as_deref() == Ok("1") {
                CHAPTER_EDITOR_FLAG
            } else {
                ""
            },
        )
        .append_invoke_initialization_script(
            if cfg!(debug_assertions)
                && std::env::var("WIDE_MANUSCRIPT_PAGINATION_TRIAL").as_deref() == Ok("1")
            {
                "Object.defineProperty(window, '__writersIdeManuscriptPaginationTrial', { value: true });"
            } else {
                ""
            },
        )
        .append_invoke_initialization_script(
            if cfg!(debug_assertions)
                && std::env::var("WIDE_PROJECT_PAGED_CHAPTER_TRIAL").as_deref() == Ok("1")
            {
                "Object.defineProperty(window, '__writersIdePagedChapterTrial', { value: true });"
            } else {
                ""
            },
        )
        .append_invoke_initialization_script(
            if cfg!(debug_assertions)
                && std::env::var("WIDE_PROJECT_PAGED_NEIGHBOR_TRIAL").as_deref() == Ok("1")
            {
                "Object.defineProperty(window, '__writersIdePagedNeighborTrial', { value: true });"
            } else {
                ""
            },
        )
        .append_invoke_initialization_script(if history_enabled() {
            "Object.defineProperty(window, '__writersIdeGitUndoTrial', { value: true });"
        } else { "" })
        .append_invoke_initialization_script(if history_enabled() && std::env::var(BOUNDED_PAGE_TRIAL_ENV).as_deref() == Ok("1") {
            "Object.defineProperty(window, '__writersIdeBoundedPageTrial', { value: true });"
        } else { "" })
        .invoke_handler(tauri::generate_handler![
            super::greet,
            local_project_create,
            local_project_open,
            local_project_chapter,
            local_project_save,
            local_project_record_history,
            local_project_move_history,
            local_project_preview_history,
            local_project_history_revisions,
            local_project_file_update_interval,
            local_project_set_file_update_interval,
            local_project_save_history,
            local_project_check_save,
            local_project_copy_saved,
            local_project_close,
            local_project_finish_exit,
            #[cfg(target_os = "macos")]
            file_menu::local_project_file_menu_state,
        ])
        .on_window_event(|window, event| {
            if window.label() != MAIN_WINDOW {
                return;
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                let session = window.state::<Session>();
                if !session.begin_exit() {
                    api.prevent_close();
                    let _ = window.emit(EXIT_REQUESTED, ());
                }
            }
        })
}

pub(super) fn run_event(app: &tauri::AppHandle, event: RunEvent) {
    if let RunEvent::ExitRequested { api, .. } = event {
        if !app.state::<Session>().begin_exit() {
            api.prevent_exit();
            if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
                let _ = window.emit(EXIT_REQUESTED, ());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_waits_for_admitted_work_and_for_explicit_project_close() {
        let session = Session::default();
        let mut guard = session.0.try_lock().unwrap();
        assert!(!session.begin_exit());
        assert!(!guard.exiting);
        let directory = tempfile::tempdir().unwrap();
        let parent = directory.path().canonicalize().unwrap();
        guard.project = Some(Project::create(&parent, "Exit test").unwrap());
        drop(guard);

        assert!(!session.begin_exit());
        let mut guard = session.0.try_lock().unwrap();
        assert!(!guard.exiting);
        guard.project = None;
        drop(guard);
        assert!(session.begin_exit());
        assert!(session.0.try_lock().unwrap().exiting);
    }
}
