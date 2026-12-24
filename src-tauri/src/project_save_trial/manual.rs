use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
};

use rusqlite::{limits::Limit, Connection, OpenFlags, TransactionBehavior};
use tauri::{State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tokio::sync::{oneshot, Mutex, OwnedMutexGuard};

use super::{
    check_no_sidecars, check_project_schema, checked_directory, checked_existing_database,
    configure_writer, read_saved_project, validate_project, SavedProject, TrialMode, TrialResult,
    Writer, WriterLock, DATABASE, PROJECT_SCHEMA, SQL_LENGTH_LIMIT, WRITER_LOCK,
};

pub(super) const FLAG: &str =
    "Object.defineProperty(window, '__writersIdeProjectManualTrial', { value: true });";
const SAMPLE_FOLDER: &str = "WIDE Sample Project";
const APPLICATION_ID: u32 = 0x5749_4445; // WIDE
const USER_VERSION: u32 = 1;
const NOT_MARKED: &str = "This folder is not a supported WIDE manual sample project.";

type SessionGuard = OwnedMutexGuard<Option<ActiveSample>>;

#[derive(Clone, Default)]
pub(super) struct Session(Arc<Mutex<Option<ActiveSample>>>);

struct ActiveSample {
    writer: Writer,
    saved: SavedProject,
    last_save: Option<(String, u32)>,
}

impl ActiveSample {
    fn save(
        &mut self,
        attempt: String,
        base_revision: u32,
        project: SavedProject,
    ) -> TrialResult<u32> {
        if self.saved.revision != base_revision {
            return Err("The requested base does not match the open sample session.".into());
        }
        let revision = save_sample(&mut self.writer, base_revision, &project)?;
        self.saved = project;
        self.last_save = Some((attempt, base_revision));
        Ok(revision)
    }

    fn check_save(&mut self, attempt: &str, base_revision: u32) -> TrialResult<Option<u32>> {
        let tx = self.writer.connection.transaction()?;
        let disk = read_sample(&tx)?;
        tx.commit()?;
        if disk == self.saved {
            if disk.revision == base_revision {
                return Ok(None);
            }
            if self
                .last_save
                .as_ref()
                .is_some_and(|(id, base)| id == attempt && *base == base_revision)
            {
                return Ok(Some(disk.revision));
            }
        }
        Err("The saved project changed and does not match this save attempt.".into())
    }
}

impl Session {
    fn try_access(&self) -> Result<SessionGuard, String> {
        Arc::clone(&self.0)
            .try_lock_owned()
            .map_err(|_| "A sample project operation is already in progress.".into())
    }

    fn begin_selection(&self) -> Result<SessionGuard, String> {
        let guard = self.try_access()?;
        if guard.is_some() {
            return Err(
                "A sample project is already active. Restart the trial to open another.".into(),
            );
        }
        Ok(guard)
    }
}

enum Selection {
    Create(SavedProject),
    Open,
}

impl Selection {
    fn title(&self) -> &str {
        match self {
            Self::Create(_) => "Choose a parent folder for WIDE Sample Project",
            Self::Open => "Open a WIDE sample project folder",
        }
    }

    fn finish(
        self,
        mut session: SessionGuard,
        folder: Option<PathBuf>,
    ) -> TrialResult<Option<SavedProject>> {
        let Some(folder) = folder else {
            return Ok(None);
        };
        let (writer, project) = match self {
            Self::Create(project) => (create_sample(&folder, &project)?, project),
            Self::Open => open_sample(&folder)?,
        };
        *session = Some(ActiveSample {
            writer,
            saved: project.clone(),
            last_save: None,
        });
        Ok(Some(project))
    }
}

async fn select_sample(
    window: WebviewWindow,
    session: &Session,
    selection: Selection,
) -> Result<Option<SavedProject>, String> {
    let guard = session.begin_selection()?;
    let title = selection.title().to_owned();
    let (sender, receiver) = oneshot::channel();
    let parent = window.clone();
    window
        .run_on_main_thread(move || {
            parent
                .dialog()
                .file()
                .set_title(title)
                .set_parent(&parent)
                .pick_folder(move |folder| {
                    // The callback owns admission until the physical dialog closes.
                    let _ = sender.send((guard, folder));
                });
        })
        .map_err(|error| error.to_string())?;
    let (guard, folder) = receiver
        .await
        .map_err(|_| "The folder picker did not finish.")?;
    let folder = match folder {
        Some(FilePath::Path(path)) => Some(path),
        Some(_) => return Err("Choose a local filesystem folder.".into()),
        None => None,
    };
    tauri::async_runtime::spawn_blocking(move || selection.finish(guard, folder))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[tauri::command(rename_all = "camelCase")]
pub(super) async fn project_save_trial_create(
    window: WebviewWindow,
    state: State<'_, TrialMode>,
    outline: String,
    chapter_five: String,
    chapter_six: String,
) -> Result<Option<SavedProject>, String> {
    let session = state.manual()?;
    let project = SavedProject {
        revision: 0,
        outline,
        chapter_five,
        chapter_six,
    };
    select_sample(window, session, Selection::Create(project)).await
}

#[tauri::command]
pub(super) async fn project_save_trial_open(
    window: WebviewWindow,
    state: State<'_, TrialMode>,
) -> Result<Option<SavedProject>, String> {
    select_sample(window, state.manual()?, Selection::Open).await
}

#[tauri::command(rename_all = "camelCase")]
pub(super) async fn project_save_trial_manual_save(
    state: State<'_, TrialMode>,
    attempt: String,
    base_revision: u32,
    revision: u32,
    outline: String,
    chapter_five: String,
    chapter_six: String,
) -> Result<u32, String> {
    let mut session = state.manual()?.try_access()?;
    let project = SavedProject {
        revision,
        outline,
        chapter_five,
        chapter_six,
    };
    tauri::async_runtime::spawn_blocking(move || {
        let sample = session.as_mut().ok_or("No sample project is open.")?;
        sample.save(attempt, base_revision, project)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command(rename_all = "camelCase")]
pub(super) async fn project_save_trial_manual_check_save(
    state: State<'_, TrialMode>,
    attempt: String,
    base_revision: u32,
) -> Result<Option<u32>, String> {
    let mut session = state.manual()?.try_access()?;
    tauri::async_runtime::spawn_blocking(move || {
        let sample = session.as_mut().ok_or("No sample project is open.")?;
        sample.check_save(&attempt, base_revision)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

fn create_sample(parent: &Path, project: &SavedProject) -> TrialResult<Writer> {
    validate_project(
        &project.outline,
        &project.chapter_five,
        &project.chapter_six,
    )?;
    let parent = checked_directory(parent)?;
    let directory = parent.join(SAMPLE_FOLDER);
    match fs::create_dir(&directory) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            return Err(format!("{SAMPLE_FOLDER} already exists. Nothing was replaced.").into());
        }
        Err(error) => return Err(format!("Cannot create {SAMPLE_FOLDER}: {error}").into()),
    }
    // Leave partial files in place. Never recursively clean up a path another process could change.
    initialize_sample(&directory, project).map_err(|error| {
        format!("Could not initialize {SAMPLE_FOLDER}: {error}. The new folder was left in place.")
            .into()
    })
}

fn initialize_sample(directory: &Path, project: &SavedProject) -> TrialResult<Writer> {
    let lock_file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(directory.join(WRITER_LOCK))?;
    let lock = WriterLock::acquire(lock_file)?;
    check_no_sidecars(directory)?;
    let path = directory.join(DATABASE);
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    let mut writer = Writer::open(&path, lock)?;
    configure_writer(&writer.connection)?;
    let tx = writer
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.pragma_update(None, "application_id", APPLICATION_ID)?;
    tx.pragma_update(None, "user_version", USER_VERSION)?;
    tx.execute_batch(PROJECT_SCHEMA)?;
    tx.execute(
        "INSERT INTO project (id, revision, outline, chapter_five, chapter_six)
         VALUES (1, 0, ?1, ?2, ?3)",
        rusqlite::params![project.outline, project.chapter_five, project.chapter_six],
    )?;
    tx.commit()?;
    Ok(writer)
}

fn open_sample(directory: &Path) -> TrialResult<(Writer, SavedProject)> {
    let directory = checked_directory(directory)?;
    // Check contention first. The current owner may temporarily have a journal.
    let lock = WriterLock::open_existing(&directory)?;
    let path = checked_existing_database(&directory)?;
    let (version, application_id) = read_header_marker(&path)?;
    if application_id != APPLICATION_ID || version != USER_VERSION {
        return Err(NOT_MARKED.into());
    }
    {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let mut reader = Connection::open_with_flags(&path, flags)?;
        reader.set_limit(Limit::SQLITE_LIMIT_LENGTH, SQL_LENGTH_LIMIT)?;
        let tx = reader.transaction()?;
        read_sample(&tx)?;
        tx.commit()?;
    }
    let mut writer = Writer::open(&path, lock)?;
    if writer.connection.is_readonly("main")? {
        return Err("The sample project database is not writable.".into());
    }
    configure_writer(&writer.connection)?;
    let tx = writer.connection.transaction()?;
    let project = read_sample(&tx)?;
    tx.commit()?;
    Ok((writer, project))
}

// The header stores user_version at byte 60 and application_id at byte 68.
fn read_header_marker(path: &Path) -> TrialResult<(u32, u32)> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(60))?;
    let mut marker = [0; 12];
    file.read_exact(&mut marker)?;
    let version = u32::from_be_bytes(marker[..4].try_into()?);
    let application_id = u32::from_be_bytes(marker[8..].try_into()?);
    Ok((version, application_id))
}

pub(super) fn refuse_scripted_database(path: &Path) -> TrialResult<()> {
    let (_, application_id) = read_header_marker(path)?;
    if application_id == APPLICATION_ID {
        return Err("Manual sample projects must be opened in the manual phase.".into());
    }
    Ok(())
}

fn check_sample_schema(connection: &Connection) -> TrialResult<()> {
    let app_id: u32 = connection.pragma_query_value(None, "application_id", |row| row.get(0))?;
    let version: u32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if app_id != APPLICATION_ID || version != USER_VERSION {
        return Err(NOT_MARKED.into());
    }
    check_project_schema(connection)
}

fn read_sample(connection: &Connection) -> TrialResult<SavedProject> {
    check_sample_schema(connection)?;
    read_saved_project(connection, None)
}

fn save_sample(
    writer: &mut Writer,
    base_revision: u32,
    project: &SavedProject,
) -> TrialResult<u32> {
    let revision = project.revision;
    if revision <= base_revision {
        return Err("A save must advance the project revision.".into());
    }
    validate_project(
        &project.outline,
        &project.chapter_five,
        &project.chapter_six,
    )?;
    let tx = writer
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_sample_schema(&tx)?;
    let updated = tx.execute(
        "UPDATE main.project SET revision = ?1, outline = ?2, chapter_five = ?3, chapter_six = ?4
         WHERE id = 1 AND revision = ?5",
        rusqlite::params![
            revision,
            project.outline,
            project.chapter_five,
            project.chapter_six,
            base_revision,
        ],
    )?;
    if updated != 1 {
        return Err(
            "The saved project revision no longer matches the requested base revision.".into(),
        );
    }
    tx.commit()?;
    Ok(revision)
}

#[cfg(test)]
mod tests;
