use std::{
    error::Error,
    ffi::OsStr,
    fmt,
    fs::{self, File, OpenOptions, TryLockError},
    io::{ErrorKind, Read},
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

use rusqlite::{limits::Limit, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::{
    utils::config::{AppConfig, FrontendDist},
    webview::NewWindowResponse,
    Context, State, WebviewUrl, WebviewWindowBuilder, Wry,
};
use tokio::sync::Mutex;

mod git_inspect;
mod manual;

const LABEL: &str = "project-save-trial";
const DIRECTORY_ENV: &str = "WIDE_PROJECT_SAVE_TRIAL_DIR";
const PHASE_ENV: &str = "WIDE_PROJECT_SAVE_TRIAL_PHASE";
const DATABASE: &str = "trial.sqlite3";
const WRITER_LOCK: &str = "writer.lock";
const WRITER_BUSY_MESSAGE: &str = "Project is already open for editing.";
const SIDECARS: [&str; 3] = [
    "trial.sqlite3-journal",
    "trial.sqlite3-wal",
    "trial.sqlite3-shm",
];
const SAVED_REVISION: u32 = 2;
const RESUMED_REVISION: u32 = 3;
// Compare the save-phase DDL verbatim with sqlite_schema.sql on resume.
const PROJECT_SCHEMA: &str = "CREATE TABLE project (
                 id INTEGER PRIMARY KEY CHECK (id=1),
                 revision INTEGER NOT NULL,
                 outline TEXT NOT NULL,
                 chapter_five TEXT NOT NULL,
                 chapter_six TEXT NOT NULL
             )";
const SAVE_TRIAL_FLAG: &str =
    "Object.defineProperty(window, '__writersIdeProjectSaveTrial', { value: true });";
const RESUME_TRIAL_FLAG: &str =
    "Object.defineProperty(window, '__writersIdeProjectResumeTrial', { value: true });";
const REOPEN_TRIAL_FLAG: &str =
    "Object.defineProperty(window, '__writersIdeProjectReopenTrial', { value: true });";
const WAIT_LIMIT: Duration = Duration::from_secs(15);
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const DOCUMENT_LIMIT: usize = 1024 * 1024;
// SQLite's length limit also applies to the encoded row. Leave room for the outline and record metadata.
const SQL_LENGTH_LIMIT: i32 = (2 * DOCUMENT_LIMIT + 1024) as i32;
const OPT_IN: &str = include_str!("../tauri.project-save-trial.conf.json");

type TrialResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Save,
    Resume,
    Reopen,
    Manual,
    GitInspect,
    GitEdit(git_inspect::Backend),
    #[cfg(feature = "git2-package-trial")]
    GitCatalog,
    #[cfg(feature = "git2-package-trial")]
    GitCatalogEdit,
}

impl Phase {
    fn parse(value: Option<&OsStr>) -> TrialResult<Self> {
        match value {
            None => Ok(Self::Save),
            Some(value) if value == "save" => Ok(Self::Save),
            Some(value) if value == "resume" => Ok(Self::Resume),
            Some(value) if value == "reopen" => Ok(Self::Reopen),
            Some(value) if value == "manual" => Ok(Self::Manual),
            Some(value) if value == "git-inspect" => Ok(Self::GitInspect),
            Some(value) if value == "git-edit" => Ok(Self::GitEdit(git_inspect::Backend::Command)),
            #[cfg(feature = "git2-package-trial")]
            Some(value) if value == "git-edit-embedded" => {
                Ok(Self::GitEdit(git_inspect::Backend::Embedded))
            }
            #[cfg(feature = "git2-package-trial")]
            Some(value) if value == "git-catalog-embedded" => Ok(Self::GitCatalog),
            #[cfg(feature = "git2-package-trial")]
            Some(value) if value == "git-catalog-edit-embedded" => Ok(Self::GitCatalogEdit),
            #[cfg(not(feature = "git2-package-trial"))]
            Some(value) if value == "git-edit-embedded" => {
                Err("The embedded Git edit phase requires a git2-package-trial build.".into())
            }
            #[cfg(not(feature = "git2-package-trial"))]
            Some(value) if value == "git-catalog-embedded" || value == "git-catalog-edit-embedded" => {
                Err("The embedded Git catalog phase requires a git2-package-trial build.".into())
            }
            _ => Err(format!(
                "Invalid {PHASE_ENV}. Use 'save', 'resume', 'reopen', 'manual', 'git-inspect', or 'git-edit'. Embedded builds also accept 'git-edit-embedded', 'git-catalog-embedded', and 'git-catalog-edit-embedded'."
            )
            .into()),
        }
    }
}

#[derive(Clone)]
enum TrialMode {
    Save(Arc<Trial>),
    Resume(Arc<ResumeTrial>),
    Reopen(PathBuf),
    Manual(manual::Session),
    GitInspect(git_inspect::Session),
    GitEdit(git_inspect::Session),
    #[cfg(feature = "git2-package-trial")]
    GitCatalog(git_inspect::catalog::Session),
}

impl TrialMode {
    fn start(phase: Phase, directory: Option<PathBuf>) -> TrialResult<Self> {
        match phase {
            Phase::Save => {
                let directory = require_trial_directory(directory.as_deref())?;
                Ok(Self::Save(Arc::new(Trial::initialize(directory)?)))
            }
            Phase::Resume => Ok(Self::Resume(Arc::new(ResumeTrial {
                directory,
                loaded: OnceLock::new(),
            }))),
            Phase::Reopen => Ok(Self::Reopen(directory.ok_or(MISSING_DIRECTORY)?)),
            Phase::Manual => Ok(Self::Manual(manual::Session::default())),
            Phase::GitInspect => Ok(Self::GitInspect(git_inspect::Session::default())),
            Phase::GitEdit(backend) => Ok(Self::GitEdit(git_inspect::Session::new(backend))),
            #[cfg(feature = "git2-package-trial")]
            Phase::GitCatalog => Ok(Self::GitCatalog(git_inspect::catalog::Session::default())),
            #[cfg(feature = "git2-package-trial")]
            Phase::GitCatalogEdit => Ok(Self::GitCatalog(
                git_inspect::catalog::Session::with_editing(),
            )),
        }
    }

    fn writer(&self) -> Result<&Arc<Trial>, String> {
        match self {
            Self::Save(trial) => Ok(trial),
            Self::Resume(resume) => {
                let loaded = resume
                    .loaded
                    .get()
                    .ok_or("project save trial must load the resume baseline first")?;
                let loaded = loaded
                    .as_ref()
                    .map_err(|error| resume_refusal(error.as_ref()))?;
                Ok(&loaded.trial)
            }
            Self::Reopen(_) => Err("project save trial is read-only in the reopen phase".into()),
            Self::Manual(_) => Err("scripted writes are unavailable in the manual phase".into()),
            Self::GitInspect(_) => Err("SQLite is unavailable in the Git inspect phase".into()),
            Self::GitEdit(_) => Err("SQLite is unavailable in the Git edit phase".into()),
            #[cfg(feature = "git2-package-trial")]
            Self::GitCatalog(_) => Err("SQLite is unavailable in the Git catalog phase".into()),
        }
    }

    fn load(&self) -> Result<SavedProject, String> {
        match self {
            Self::Save(_) => {
                Err("project save trial load requires the resume or reopen phase".into())
            }
            Self::Resume(resume) => resume.load(),
            Self::Reopen(directory) => load_saved_project(directory, RESUMED_REVISION)
                .map_err(|error| format!("project save trial reopen refused: {error}")),
            Self::Manual(_) => Err("scripted load is unavailable in the manual phase".into()),
            Self::GitInspect(_) => Err("SQLite is unavailable in the Git inspect phase".into()),
            Self::GitEdit(_) => Err("SQLite is unavailable in the Git edit phase".into()),
            #[cfg(feature = "git2-package-trial")]
            Self::GitCatalog(_) => Err("SQLite is unavailable in the Git catalog phase".into()),
        }
    }

    fn manual(&self) -> Result<&manual::Session, String> {
        match self {
            Self::Manual(session) => Ok(session),
            _ => Err("this project save trial command requires the manual phase".into()),
        }
    }

    fn git_inspect(&self) -> Result<&git_inspect::Session, String> {
        match self {
            Self::GitInspect(session) => Ok(session),
            _ => Err("this project save trial command requires the Git inspect phase".into()),
        }
    }

    fn writer_busy_line(&self) -> Result<&'static str, String> {
        if let Self::Resume(resume) = self {
            if matches!(resume.loaded.get(), Some(Err(error)) if error.is::<WriterBusy>()) {
                return Ok("project-save-trial:writer-busy");
            }
        }
        Err("project save trial checkpoint requires a busy resume refusal".into())
    }

    fn reopen(&self) -> Result<&Path, String> {
        match self {
            Self::Reopen(directory) => Ok(directory),
            _ => Err("this project save trial command requires the reopen phase".into()),
        }
    }
}

const MISSING_DIRECTORY: &str =
    "project save trial requires a folder in WIDE_PROJECT_SAVE_TRIAL_DIR";

fn require_trial_directory(directory: Option<&Path>) -> TrialResult<&Path> {
    directory.ok_or_else(|| MISSING_DIRECTORY.into())
}

struct ResumeTrial {
    directory: Option<PathBuf>,
    // A launch has one baseline or one refusal, even if load is requested more than once.
    loaded: OnceLock<TrialResult<LoadedResume>>,
}

struct LoadedResume {
    trial: Arc<Trial>,
    project: SavedProject,
}

impl ResumeTrial {
    fn load(&self) -> Result<SavedProject, String> {
        let loaded = self.loaded.get_or_init(|| {
            require_trial_directory(self.directory.as_deref()).and_then(Trial::resume)
        });
        let loaded = loaded
            .as_ref()
            .map_err(|error| resume_refusal(error.as_ref()))?;
        Ok(loaded.project.clone())
    }
}

fn resume_refusal(error: &(dyn Error + 'static)) -> String {
    if error.is::<WriterBusy>() {
        return WRITER_BUSY_MESSAGE.into();
    }
    format!("project save trial resume refused: {error}")
}

pub(super) fn run(context: Context<Wry>) {
    check_config(&context).expect("invalid project save trial mode");
    #[cfg(feature = "git2-package-trial")]
    if let Some(phase) = std::env::var_os("WIDE_GIT2_PACKAGE_TRIAL_PHASE") {
        super::git2_package_trial::run(context, phase);
        return;
    }
    let phase_env = std::env::var_os(PHASE_ENV);
    let phase = Phase::parse(phase_env.as_deref()).expect("invalid project save trial phase");
    let uses_picker = match phase {
        Phase::Save | Phase::Resume | Phase::Reopen => false,
        Phase::Manual | Phase::GitInspect | Phase::GitEdit(_) => true,
        #[cfg(feature = "git2-package-trial")]
        Phase::GitCatalog | Phase::GitCatalogEdit => true,
    };
    let directory = if uses_picker {
        None
    } else {
        std::env::var_os(DIRECTORY_ENV).map(PathBuf::from)
    };
    let mode = TrialMode::start(phase, directory).expect("initialize project save trial");
    let script = match phase {
        Phase::Save => SAVE_TRIAL_FLAG.to_owned(),
        Phase::Resume => format!("{SAVE_TRIAL_FLAG}\n{RESUME_TRIAL_FLAG}"),
        Phase::Reopen => format!("{SAVE_TRIAL_FLAG}\n{REOPEN_TRIAL_FLAG}"),
        Phase::Manual => format!("{SAVE_TRIAL_FLAG}\n{}", manual::FLAG),
        Phase::GitInspect => format!("{SAVE_TRIAL_FLAG}\n{}", git_inspect::FLAG),
        Phase::GitEdit(_) => format!("{SAVE_TRIAL_FLAG}\n{}", git_inspect::EDIT_FLAG),
        #[cfg(feature = "git2-package-trial")]
        Phase::GitCatalog => format!("{SAVE_TRIAL_FLAG}\n{}", git_inspect::catalog::FLAG),
        #[cfg(feature = "git2-package-trial")]
        Phase::GitCatalogEdit => format!(
            "{SAVE_TRIAL_FLAG}\n{}\n{}",
            git_inspect::catalog::FLAG,
            git_inspect::catalog::EDIT_FLAG
        ),
    };

    let mut builder = tauri::Builder::default();
    if uses_picker {
        builder = builder.plugin(tauri_plugin_dialog::init());
    }
    builder = match phase {
        Phase::GitInspect => builder.invoke_handler(tauri::generate_handler![
            git_inspect::project_save_trial_git_open,
            git_inspect::project_save_trial_git_copy
        ]),
        Phase::GitEdit(_) => builder.invoke_handler(git_inspect::edit_handler()),
        #[cfg(feature = "git2-package-trial")]
        Phase::GitCatalog => builder.invoke_handler(tauri::generate_handler![
            git_inspect::catalog::project_save_trial_git_catalog_open,
            git_inspect::catalog::project_save_trial_git_catalog_chapter,
            git_inspect::catalog::project_save_trial_git_catalog_verify,
        ]),
        #[cfg(feature = "git2-package-trial")]
        Phase::GitCatalogEdit => builder.invoke_handler(git_inspect::catalog_edit_handler()),
        Phase::Save | Phase::Resume | Phase::Reopen | Phase::Manual => {
            builder.invoke_handler(tauri::generate_handler![
                project_save_trial_write,
                project_save_trial_paused,
                project_save_trial_load,
                project_save_trial_checkpoint,
                manual::project_save_trial_create,
                manual::project_save_trial_open,
                manual::project_save_trial_manual_save,
                manual::project_save_trial_manual_check_save
            ])
        }
    };
    builder
        .manage(mode)
        .setup(move |app| {
            WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
                .title("Writer's IDE — Project Save Trial")
                .inner_size(1200.0, 800.0)
                .devtools(false)
                .initialization_script(script)
                .on_navigation(|url| {
                    matches!(
                        url.as_str(),
                        "tauri://localhost"
                            | "tauri://localhost/"
                            | "tauri://localhost/index.html"
                            | "http://tauri.localhost/"
                            | "http://tauri.localhost/index.html"
                    )
                })
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .build()?;
            Ok(())
        })
        .run(context)
        .expect("run project save trial");
}

fn check_config(context: &Context<Wry>) -> TrialResult<()> {
    let config = context.config();
    let opt_in: Value = serde_json::from_str(OPT_IN)?;
    let approved_app: AppConfig = serde_json::from_value(opt_in["app"].clone())?;
    let approved_dist = matches!(
        &config.build.frontend_dist,
        Some(FrontendDist::Directory(path)) if path == Path::new("../build")
    );
    if tauri::is_dev()
        || config.build.dev_url.is_some()
        || config.build.before_dev_command.is_some()
        || !approved_dist
        || serde_json::to_value(&config.app)? != serde_json::to_value(approved_app)?
        || context.assets().get(&"index.html".into()).is_none()
    {
        return Err("project-save-trial requires the packaged frontend and its exact window and security config".into());
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum WriteSequence {
    Save,
    Resume,
}

struct Trial {
    sequence: WriteSequence,
    directory: PathBuf,
    writer: Arc<Mutex<Writer>>,
    paused: AtomicU32,
    committed: AtomicU32,
}

impl Trial {
    fn initialize(directory: &Path) -> TrialResult<Self> {
        let directory = checked_directory(directory)?;
        if let Some(entry) = directory.read_dir()?.next() {
            entry?;
            return Err("project save trial folder must be empty".into());
        }
        let lock_file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(directory.join(WRITER_LOCK))?;
        let lock = WriterLock::acquire(lock_file)?;
        let path = directory.join(DATABASE);
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        let writer = Writer::open(&path, lock)?;
        configure_writer(&writer.connection)?;
        writer.connection.execute_batch(PROJECT_SCHEMA)?;
        Ok(Self::with_writer(WriteSequence::Save, directory, writer, 0))
    }

    fn resume(directory: &Path) -> TrialResult<LoadedResume> {
        let directory = checked_directory(directory)?;
        // A live writer can have a journal. Report contention before inspecting SQLite storage.
        let lock = WriterLock::open_existing(&directory)?;
        let path = checked_existing_database(&directory)?;
        manual::refuse_scripted_database(&path)?;
        let mut writer = Writer::open(&path, lock)?;
        if writer.connection.is_readonly("main")? {
            return Err("trial.sqlite3 is not writable in the resume phase".into());
        }
        configure_writer(&writer.connection)?;
        let snapshot = writer.connection.transaction()?;
        check_project_schema(&snapshot)?;
        let project = read_saved_project(&snapshot, Some(SAVED_REVISION))?;
        snapshot.commit()?;
        let trial = Self::with_writer(WriteSequence::Resume, directory, writer, project.revision);
        Ok(LoadedResume {
            trial: Arc::new(trial),
            project,
        })
    }

    fn with_writer(
        sequence: WriteSequence,
        directory: PathBuf,
        writer: Writer,
        committed: u32,
    ) -> Self {
        Self {
            sequence,
            directory,
            writer: Arc::new(Mutex::new(writer)),
            paused: AtomicU32::new(0),
            committed: AtomicU32::new(committed),
        }
    }

    fn write(
        &self,
        writer: &mut Writer,
        project: &SavedProject,
        timeout: Duration,
    ) -> TrialResult<u32> {
        let revision = project.revision;
        validate_project(
            &project.outline,
            &project.chapter_five,
            &project.chapter_six,
        )?;
        let transaction = writer
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if matches!(self.sequence, WriteSequence::Resume) {
            check_project_schema(&transaction)?;
        }
        let previous: Option<u32> = transaction
            .query_row("SELECT revision FROM project WHERE id = 1", [], |row| {
                row.get(0)
            })
            .optional()?;
        let (paused, release) = match (self.sequence, previous, revision) {
            (WriteSequence::Save, None, SAVED_REVISION) => ("paused-2", "release-2"),
            (WriteSequence::Resume, Some(SAVED_REVISION), RESUMED_REVISION) => {
                ("paused-3", "release-3")
            }
            (WriteSequence::Resume, _, _) => return Err(
                "project save trial resume accepts only revision 3 based on committed revision 2"
                    .into(),
            ),
            (WriteSequence::Save, _, _) => {
                return Err(
                    "project save trial accepts only revision 2 with no committed row".into(),
                )
            }
        };
        transaction.execute(
            "INSERT INTO project (id, revision, outline, chapter_five, chapter_six)
             VALUES (1, ?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET revision = excluded.revision, outline = excluded.outline,
                 chapter_five = excluded.chapter_five, chapter_six = excluded.chapter_six",
            rusqlite::params![
                revision,
                project.outline,
                project.chapter_five,
                project.chapter_six
            ],
        )?;
        self.paused.store(revision, Ordering::Release);
        let pause = Pause(&self.paused);
        create_marker(&self.directory, paused)?;
        wait_for_marker(&self.directory, release, timeout)?;
        drop(pause);
        transaction.commit()?;
        self.committed.store(revision, Ordering::Release);
        Ok(revision)
    }

    fn checkpoint(&self, stage: Stage) -> TrialResult<()> {
        if matches!(self.sequence, WriteSequence::Resume) {
            let line = match (stage, self.committed.load(Ordering::Acquire)) {
                (Stage::Resumed, SAVED_REVISION) => "project-save-trial:resumed",
                (Stage::ResumedFinished, RESUMED_REVISION) => "project-save-trial:resumed-finished",
                _ => {
                    return Err(
                        "project save trial checkpoint does not match the current resume state"
                            .into(),
                    )
                }
            };
            println!("{line}");
            return Ok(());
        }
        let marker = match stage {
            Stage::EditedWhilePaused if self.paused.load(Ordering::Acquire) == SAVED_REVISION => {
                "edited-while-paused"
            }
            Stage::Finished if self.committed.load(Ordering::Acquire) == SAVED_REVISION => {
                "finished"
            }
            _ => {
                return Err(
                    "project save trial checkpoint does not match the current save state".into(),
                )
            }
        };
        create_marker(&self.directory, marker)
    }
}

struct Writer {
    // Fields drop in declaration order, so SQLite closes before the OS lock is released.
    connection: Connection,
    _lock: WriterLock,
}

impl Writer {
    fn open(path: &Path, lock: WriterLock) -> TrialResult<Self> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let connection = Connection::open_with_flags(path, flags)?;
        Ok(Self {
            connection,
            _lock: lock,
        })
    }
}

struct WriterLock(File);

impl WriterLock {
    fn open_existing(directory: &Path) -> TrialResult<Self> {
        let path = directory.join(WRITER_LOCK);
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("cannot inspect existing {WRITER_LOCK}: {error}"))?;
        check_writer_lock_file(&metadata)?;

        let mut options = OpenOptions::new();
        options.read(true).write(true);
        // Don't follow a link or block on a FIFO substituted after the initial check.
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
            options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        let file = options
            .open(path)
            .map_err(|error| format!("cannot open {WRITER_LOCK}: {error}"))?;
        check_writer_lock_file(&file.metadata()?)?;
        Self::acquire(file)
    }

    fn acquire(file: File) -> TrialResult<Self> {
        match file.try_lock() {
            Ok(()) => Ok(Self(file)),
            Err(TryLockError::WouldBlock) => Err(WriterBusy.into()),
            Err(TryLockError::Error(error)) => {
                Err(format!("cannot lock {WRITER_LOCK}: {error}").into())
            }
        }
    }
}

impl Drop for WriterLock {
    fn drop(&mut self) {
        // Release even if a child inherited a descriptor before exec.
        let _ = self.0.unlock();
    }
}

fn check_writer_lock_file(metadata: &fs::Metadata) -> TrialResult<()> {
    if !metadata.is_file() || is_link(metadata) {
        return Err(format!("{WRITER_LOCK} must be a regular file, not a link").into());
    }
    Ok(())
}

#[derive(Debug)]
struct WriterBusy;

impl fmt::Display for WriterBusy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(WRITER_BUSY_MESSAGE)
    }
}

impl Error for WriterBusy {}

fn configure_writer(writer: &Connection) -> TrialResult<()> {
    writer.busy_timeout(Duration::from_secs(2))?;
    writer.set_limit(Limit::SQLITE_LIMIT_LENGTH, SQL_LENGTH_LIMIT)?;
    // Keep uncommitted pages in memory so the harness can read the previous state from disk.
    writer.execute_batch("PRAGMA cache_spill = OFF; PRAGMA synchronous = FULL;")?;
    Ok(())
}

fn check_project_schema(connection: &Connection) -> TrialResult<()> {
    // Only the trial's table is allowed, with no triggers or other objects.
    let matches: bool = connection.query_row(
        "SELECT count(*) = 1 AND count(CASE WHEN type = 'table' AND name = 'project'
                 AND tbl_name = 'project' AND rootpage > 0 AND sql = ?1 THEN 1 END) = 1
         FROM main.sqlite_schema",
        [PROJECT_SCHEMA],
        |row| row.get(0),
    )?;
    if !matches {
        return Err("trial.sqlite3 does not have the expected save trial schema".into());
    }
    Ok(())
}

struct Pause<'a>(&'a AtomicU32);

impl Drop for Pause<'_> {
    fn drop(&mut self) {
        self.0.store(0, Ordering::Release);
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Stage {
    EditedWhilePaused,
    Finished,
    Resumed,
    ResumedFinished,
    WriterBusy,
    Reopened,
    ReopenRefused,
}

impl Stage {
    fn reopen_line(&self) -> Option<&'static str> {
        match self {
            Self::Reopened => Some("project-save-trial:reopened"),
            Self::ReopenRefused => Some("project-save-trial:reopen-refused"),
            _ => None,
        }
    }
}

#[tauri::command(rename_all = "camelCase")]
async fn project_save_trial_write(
    state: State<'_, TrialMode>,
    revision: u32,
    outline: String,
    chapter_five: String,
    chapter_six: String,
) -> Result<u32, String> {
    let trial = Arc::clone(state.writer()?);
    let mut writer = Arc::clone(&trial.writer)
        .try_lock_owned()
        .map_err(|_| "project save trial already has a write in progress".to_string())?;
    let project = SavedProject {
        revision,
        outline,
        chapter_five,
        chapter_six,
    };
    tauri::async_runtime::spawn_blocking(move || trial.write(&mut writer, &project, WAIT_LIMIT))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn project_save_trial_paused(state: State<'_, TrialMode>) -> Result<Option<u32>, String> {
    let trial = state.writer()?;
    let revision = trial.paused.load(Ordering::Acquire);
    Ok((revision != 0).then_some(revision))
}

#[tauri::command]
async fn project_save_trial_load(state: State<'_, TrialMode>) -> Result<SavedProject, String> {
    let mode = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || mode.load())
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn project_save_trial_checkpoint(
    state: State<'_, TrialMode>,
    stage: Stage,
) -> Result<(), String> {
    if let Some(line) = stage.reopen_line() {
        state.reopen()?;
        println!("{line}");
        return Ok(());
    }
    if matches!(stage, Stage::WriterBusy) {
        let line = state.writer_busy_line()?;
        println!("{line}");
        return Ok(());
    }
    let trial = Arc::clone(state.writer()?);
    tauri::async_runtime::spawn_blocking(move || trial.checkpoint(stage))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct SavedProject {
    revision: u32,
    outline: String,
    chapter_five: String,
    chapter_six: String,
}

fn load_saved_project(directory: &Path, expected_revision: u32) -> TrialResult<SavedProject> {
    let directory = checked_directory(directory)?;
    let path = checked_existing_database(&directory)?;
    manual::refuse_scripted_database(&path)?;
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let reader = Connection::open_with_flags(&path, flags)?;
    reader.set_limit(Limit::SQLITE_LIMIT_LENGTH, SQL_LENGTH_LIMIT)?;
    read_saved_project(&reader, Some(expected_revision))
}

fn read_saved_project(
    reader: &Connection,
    expected_revision: Option<u32>,
) -> TrialResult<SavedProject> {
    let project_is_table: bool = reader.query_row(
        "SELECT EXISTS (SELECT 1 FROM main.sqlite_schema
                        WHERE name = 'project' AND type = 'table' AND rootpage > 0)",
        [],
        |row| row.get(0),
    )?;
    if !project_is_table {
        return Err("trial.sqlite3 is missing the saved project table".into());
    }

    let mut statement = reader.prepare(
        "SELECT id, revision, outline, chapter_five, chapter_six FROM main.project LIMIT 2",
    )?;
    let mut rows = statement.query([])?;
    let row = rows.next()?.ok_or("trial.sqlite3 has no saved project")?;
    if row.get::<_, i64>(0)? != 1 {
        return Err("trial.sqlite3 must contain saved project id 1".into());
    }
    let revision = row.get::<_, u32>(1)?;
    if let Some(expected_revision) = expected_revision {
        if revision != expected_revision {
            return Err(format!(
                "trial.sqlite3 must contain saved revision {expected_revision}, found {revision}"
            )
            .into());
        }
    }
    let outline = row.get_ref(2)?.as_str()?;
    let chapter_five = row.get_ref(3)?.as_str()?;
    let chapter_six = row.get_ref(4)?.as_str()?;
    validate_project(outline, chapter_five, chapter_six)?;
    let project = SavedProject {
        revision,
        outline: outline.to_owned(),
        chapter_five: chapter_five.to_owned(),
        chapter_six: chapter_six.to_owned(),
    };
    if rows.next()?.is_some() {
        return Err("trial.sqlite3 must contain exactly one saved project".into());
    }
    Ok(project)
}

fn checked_directory(directory: &Path) -> TrialResult<PathBuf> {
    if !directory.is_absolute()
        || directory
            .components()
            .any(|part| part == Component::ParentDir)
    {
        return Err("project save trial folder must be an absolute path without '..'".into());
    }
    // Strip trailing separators and '.' before checking the folder itself for links.
    let directory: PathBuf = directory.components().collect();
    let metadata = fs::symlink_metadata(&directory)
        .map_err(|error| format!("cannot inspect project save trial folder: {error}"))?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err("project save trial path must be a directory, not a link".into());
    }
    Ok(directory.canonicalize()?)
}

fn checked_existing_database(directory: &Path) -> TrialResult<PathBuf> {
    let path = directory.join(DATABASE);
    let metadata = fs::symlink_metadata(&path)
        .map_err(|error| format!("cannot inspect existing {DATABASE}: {error}"))?;
    if !metadata.is_file() || is_link(&metadata) {
        return Err(format!("{DATABASE} must be a regular file, not a link").into());
    }
    check_no_sidecars(directory)?;

    // Reject WAL mode even if its sidecars are absent: SQLite can create them on
    // a read-only WAL open.
    let mut header = [0; 20];
    File::open(&path)?
        .read_exact(&mut header)
        .map_err(|error| format!("cannot read the {DATABASE} SQLite header: {error}"))?;
    if &header[..16] != b"SQLite format 3\0" {
        return Err(format!("{DATABASE} is not a SQLite database").into());
    }
    if header[18..20] != [1, 1] {
        return Err(format!("{DATABASE} must use rollback journal format, not WAL").into());
    }
    Ok(path)
}

fn check_no_sidecars(directory: &Path) -> TrialResult<()> {
    for sidecar in SIDECARS {
        match fs::symlink_metadata(directory.join(sidecar)) {
            Ok(_) => return Err(format!("refusing SQLite sidecar {sidecar}").into()),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!("cannot inspect SQLite sidecar {sidecar}: {error}").into())
            }
        }
    }
    Ok(())
}

fn create_marker(directory: &Path, marker: &str) -> TrialResult<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join(marker))?;
    Ok(())
}

fn wait_for_marker(directory: &Path, marker: &str, timeout: Duration) -> TrialResult<()> {
    let path = directory.join(marker);
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(format!("project save trial timed out waiting for {marker}").into());
        }
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() && !is_link(&metadata) => return Ok(()),
            Ok(_) => {
                return Err(
                    format!("project save trial marker {marker} is not a regular file").into(),
                )
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        thread::sleep(remaining.min(POLL_INTERVAL));
    }
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn validate_project(outline: &str, chapter_five: &str, chapter_six: &str) -> TrialResult<()> {
    validate_outline(outline)?;
    validate_document(chapter_five)?;
    validate_document(chapter_six)
}

fn validate_outline(outline: &str) -> TrialResult<()> {
    let order = serde_json::from_str::<[String; 2]>(outline);
    if !order.is_ok_and(|[first, second]| {
        matches!(
            (first.as_str(), second.as_str()),
            ("chapter-five", "chapter-six") | ("chapter-six", "chapter-five")
        )
    }) {
        return Err(
            "project save trial outline must be a permutation of chapter-five and chapter-six"
                .into(),
        );
    }
    Ok(())
}

fn validate_document(document: &str) -> TrialResult<()> {
    if document.len() > DOCUMENT_LIMIT {
        return Err("project save trial document exceeds 1 MiB".into());
    }
    let root: Value = serde_json::from_str(document)?;
    let valid = fields(&root, &["type", "content"]).is_some_and(|doc| {
        kind(doc) == Some("doc")
            && doc
                .get("content")
                .and_then(Value::as_array)
                .is_some_and(|blocks| !blocks.is_empty() && blocks.iter().all(is_authored_block))
    });
    if !valid {
        return Err("project save trial needs authored chapter JSON without page layout".into());
    }
    Ok(())
}

fn fields<'a>(value: &'a Value, allowed: &[&str]) -> Option<&'a Map<String, Value>> {
    let object = value.as_object()?;
    object
        .keys()
        .all(|key| allowed.contains(&key.as_str()))
        .then_some(object)
}

fn kind(object: &Map<String, Value>) -> Option<&str> {
    object.get("type").and_then(Value::as_str)
}

fn is_authored_block(value: &Value) -> bool {
    let Some(block) = fields(value, &["type", "content", "attrs"]) else {
        return false;
    };
    match kind(block) {
        Some("pageEnd") => return block.len() == 1,
        Some("paragraph") if !block.contains_key("attrs") => {}
        Some("heading") if block.get("attrs").is_none_or(is_heading_attrs) => {}
        _ => return false,
    }
    block.get("content").is_none_or(|value| {
        value
            .as_array()
            .is_some_and(|content| content.iter().all(is_authored_text))
    })
}

fn is_heading_attrs(value: &Value) -> bool {
    fields(value, &["level"])
        .is_some_and(|attrs| matches!(attrs.get("level").and_then(Value::as_u64), Some(1..=6)))
}

fn is_authored_text(value: &Value) -> bool {
    let Some(text) = fields(value, &["type", "text", "marks"]) else {
        return false;
    };
    kind(text) == Some("text")
        && text
            .get("text")
            .and_then(Value::as_str)
            .is_some_and(|text| !text.is_empty())
        && text.get("marks").is_none_or(|value| {
            value.as_array().is_some_and(|marks| {
                marks.iter().all(|mark| {
                    fields(mark, &["type"])
                        .is_some_and(|mark| matches!(kind(mark), Some("bold" | "italic")))
                })
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &str = r#"{ "type": "doc", "content": [{"type":"heading","attrs":{"level":2},"content":[{"type":"text","text":"First","marks":[{"type":"bold"}]}]},{"type":"pageEnd"},{"type":"paragraph"}] }"#;
    const SECOND: &str = r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Second"}]}]}"#;
    const RESUMED: &str = r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Resumed"}]}]}"#;
    const SIX: &str = r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Chapter Six"}]}]}"#;
    const FIVE_FIRST: &str = r#"["chapter-five","chapter-six"]"#;
    const SIX_FIRST: &str = r#"["chapter-six","chapter-five"]"#;
    const INVALID_CHAPTER: &str = r#"{"type":"doc","content":[{"type":"page"}]}"#;
    const INVALID_OUTLINE: &str = r#"["chapter-five","chapter-five"]"#;

    fn saved_project() -> SavedProject {
        SavedProject {
            revision: SAVED_REVISION,
            outline: SIX_FIRST.into(),
            chapter_five: SECOND.into(),
            chapter_six: SIX.into(),
        }
    }

    fn resumed_project() -> SavedProject {
        SavedProject {
            revision: RESUMED_REVISION,
            chapter_five: RESUMED.into(),
            ..saved_project()
        }
    }

    fn start_mode(phase: Phase, directory: &Path) -> TrialMode {
        TrialMode::start(phase, Some(directory.to_owned())).unwrap()
    }

    fn read_from_disk(path: &Path) -> Option<SavedProject> {
        let connection =
            Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        connection
            .query_row(
                "SELECT revision, outline, chapter_five, chapter_six FROM project WHERE id = 1",
                [],
                |row| {
                    Ok(SavedProject {
                        revision: row.get(0)?,
                        outline: row.get(1)?,
                        chapter_five: row.get(2)?,
                        chapter_six: row.get(3)?,
                    })
                },
            )
            .optional()
            .unwrap()
    }

    pub(super) fn folder_snapshot(path: &Path) -> Vec<(std::ffi::OsString, Vec<u8>)> {
        let mut entries: Vec<_> = fs::read_dir(path)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let name = entry.file_name();
                // Windows can deny reads from another handle while the lock is held.
                let bytes = if name == WRITER_LOCK && fs::metadata(entry.path()).unwrap().len() == 0
                {
                    Vec::new()
                } else {
                    fs::read(entry.path()).unwrap()
                };
                (name, bytes)
            })
            .collect();
        entries.sort_unstable();
        entries
    }

    fn expect_reopen_refusal(directory: &Path, message: &str) {
        let before = folder_snapshot(directory);
        let error = start_mode(Phase::Reopen, directory).load().unwrap_err();
        assert!(error.contains(message), "unexpected error: {error}");
        assert_eq!(folder_snapshot(directory), before);
    }

    #[test]
    fn requires_the_opt_in_packaged_config() {
        let mut context = crate::startup_context();
        assert!(check_config(&context).is_ok());
        context.config_mut().app.security.capabilities.clear();
        assert!(check_config(&context).is_err());
    }

    #[test]
    fn initial_save_commits_all_fields_together_only_after_release() {
        let directory = tempfile::tempdir().unwrap();
        let trial = Trial::initialize(directory.path()).unwrap();
        let database = directory.path().join(DATABASE);
        let captured = saved_project();
        assert!(trial.checkpoint(Stage::Finished).is_err());
        assert!(trial.checkpoint(Stage::EditedWhilePaused).is_err());
        {
            let mut writer = trial.writer.try_lock().unwrap();
            for revision in [1, RESUMED_REVISION] {
                let wrong_revision = SavedProject {
                    revision,
                    ..captured.clone()
                };
                let error = trial
                    .write(&mut writer, &wrong_revision, Duration::ZERO)
                    .unwrap_err();
                assert!(error
                    .to_string()
                    .contains("only revision 2 with no committed row"));
            }
        }
        assert_eq!(read_from_disk(&database), None);

        thread::scope(|scope| {
            let worker = scope.spawn(|| {
                let mut writer = trial.writer.try_lock().unwrap();
                trial.write(&mut writer, &captured, Duration::from_secs(5))
            });
            wait_for_marker(directory.path(), "paused-2", Duration::from_secs(3)).unwrap();
            assert_eq!(trial.paused.load(Ordering::Acquire), SAVED_REVISION);
            assert!(trial.writer.try_lock().is_err());
            let before = folder_snapshot(directory.path());
            let contender = start_mode(Phase::Resume, directory.path());
            assert_eq!(
                contender.load().unwrap_err(),
                "Project is already open for editing."
            );
            assert_eq!(folder_snapshot(directory.path()), before);
            assert_eq!(read_from_disk(&database), None);
            assert!(trial.checkpoint(Stage::Finished).is_err());
            trial.checkpoint(Stage::EditedWhilePaused).unwrap();
            assert!(directory.path().join("edited-while-paused").is_file());
            create_marker(directory.path(), "release-2").unwrap();
            assert_eq!(worker.join().unwrap().unwrap(), SAVED_REVISION);
        });
        assert_eq!(trial.paused.load(Ordering::Acquire), 0);
        assert_eq!(read_from_disk(&database).as_ref(), Some(&captured));
        let error = trial.checkpoint(Stage::EditedWhilePaused).unwrap_err();
        assert!(error
            .to_string()
            .contains("does not match the current save state"));
        trial.checkpoint(Stage::Finished).unwrap();
        assert!(directory.path().join("finished").is_file());
        let mut writer = trial.writer.try_lock().unwrap();
        let error = trial
            .write(&mut writer, &captured, Duration::ZERO)
            .unwrap_err();
        assert!(error
            .to_string()
            .contains("only revision 2 with no committed row"));
        assert_eq!(read_from_disk(&database).as_ref(), Some(&captured));
        drop(writer);
        drop(trial);

        let before = folder_snapshot(directory.path());
        assert_eq!(
            load_saved_project(directory.path(), SAVED_REVISION).unwrap(),
            captured
        );
        assert_eq!(folder_snapshot(directory.path()), before);
    }

    fn seed_project(directory: &Path, project: &SavedProject) {
        let trial = Trial::initialize(directory).unwrap();
        let writer = trial.writer.try_lock().unwrap();
        writer
            .connection
            .execute(
                "INSERT INTO project VALUES (1, ?1, ?2, ?3, ?4)",
                rusqlite::params![
                    project.revision,
                    project.outline,
                    project.chapter_five,
                    project.chapter_six
                ],
            )
            .unwrap();
    }

    #[test]
    fn resume_loads_without_writing_and_commits_only_after_release() {
        let directory = tempfile::tempdir().unwrap();
        let baseline = saved_project();
        let resumed = resumed_project();
        seed_project(directory.path(), &baseline);
        let database = directory.path().join(DATABASE);
        let committed_bytes = fs::read(&database).unwrap();
        let before = folder_snapshot(directory.path());
        let mode = start_mode(Phase::Resume, directory.path());
        assert!(mode.writer().is_err());
        assert!(mode.reopen().is_err());
        expect_reopen_refusal(directory.path(), "must contain saved revision 3, found 2");

        assert_eq!(mode.load().unwrap(), baseline);
        let trial = mode.writer().unwrap();
        let other = mode.clone();
        assert_eq!(other.load().unwrap(), baseline);
        assert!(Arc::ptr_eq(trial, other.writer().unwrap()));
        trial.checkpoint(Stage::Resumed).unwrap();
        assert!(trial.checkpoint(Stage::ResumedFinished).is_err());
        assert!(trial.checkpoint(Stage::Finished).is_err());
        assert_eq!(folder_snapshot(directory.path()), before);

        thread::scope(|scope| {
            let worker = scope.spawn(|| {
                let mut writer = trial.writer.try_lock().unwrap();
                trial.write(&mut writer, &resumed, Duration::from_secs(5))
            });
            wait_for_marker(directory.path(), "paused-3", Duration::from_secs(3)).unwrap();
            assert_eq!(trial.paused.load(Ordering::Acquire), RESUMED_REVISION);
            assert!(trial.writer.try_lock().is_err());
            assert!(trial.checkpoint(Stage::ResumedFinished).is_err());
            assert!(trial.checkpoint(Stage::EditedWhilePaused).is_err());
            assert_eq!(read_from_disk(&database).as_ref(), Some(&baseline));
            assert_eq!(fs::read(&database).unwrap(), committed_bytes);
            create_marker(directory.path(), "release-3").unwrap();
            assert_eq!(worker.join().unwrap().unwrap(), RESUMED_REVISION);
        });
        assert_eq!(trial.paused.load(Ordering::Acquire), 0);
        assert!(trial.checkpoint(Stage::Resumed).is_err());
        trial.checkpoint(Stage::ResumedFinished).unwrap();
        let mut writer = trial.writer.try_lock().unwrap();
        assert!(trial.write(&mut writer, &resumed, Duration::ZERO).is_err());
        drop(writer);

        // The explicit read-only phase does not participate in writer admission.
        let before_reopen = folder_snapshot(directory.path());
        let reopen = start_mode(Phase::Reopen, directory.path());
        assert_eq!(reopen.load().unwrap(), resumed);
        assert_eq!(
            reopen.writer().err().unwrap(),
            "project save trial is read-only in the reopen phase"
        );
        assert_eq!(folder_snapshot(directory.path()), before_reopen);
    }

    #[test]
    fn writer_admission_hands_off_only_after_the_owned_guard_drops() {
        let directory = tempfile::tempdir().unwrap();
        let baseline = saved_project();
        seed_project(directory.path(), &baseline);
        let before = folder_snapshot(directory.path());

        let first = start_mode(Phase::Resume, directory.path());
        assert_eq!(first.load().unwrap(), baseline);
        assert!(first.writer_busy_line().is_err());
        let guard = Arc::clone(&first.writer().unwrap().writer)
            .try_lock_owned()
            .unwrap();
        drop(first);

        let refused = start_mode(Phase::Resume, directory.path());
        assert!(refused.writer_busy_line().is_err());
        assert_eq!(
            refused.load().unwrap_err(),
            "Project is already open for editing."
        );
        assert!(refused.writer().is_err());
        assert_eq!(
            refused.writer_busy_line().unwrap(),
            "project-save-trial:writer-busy"
        );
        assert_eq!(folder_snapshot(directory.path()), before);

        drop(guard);
        assert_eq!(
            refused.load().unwrap_err(),
            "Project is already open for editing."
        );
        let next_launch = start_mode(Phase::Resume, directory.path());
        assert_eq!(next_launch.load().unwrap(), baseline);
        assert!(next_launch.writer_busy_line().is_err());
        assert_eq!(folder_snapshot(directory.path()), before);
    }

    #[test]
    fn resume_refuses_a_missing_writer_lock_without_creating_it() {
        let directory = tempfile::tempdir().unwrap();
        seed_project(directory.path(), &saved_project());
        fs::remove_file(directory.path().join(WRITER_LOCK)).unwrap();
        expect_resume_refusal(directory.path(), "cannot inspect existing writer.lock");
    }

    #[cfg(unix)]
    #[test]
    fn resume_refuses_a_writer_lock_symlink_without_following_it() {
        let directory = tempfile::tempdir().unwrap();
        seed_project(directory.path(), &saved_project());
        let path = directory.path().join(WRITER_LOCK);
        let target = directory.path().join("other-file");
        fs::rename(&path, &target).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        expect_resume_refusal(
            directory.path(),
            "writer.lock must be a regular file, not a link",
        );
        assert_eq!(fs::read_link(&path).unwrap(), target);
    }

    #[test]
    fn resume_rechecks_the_base_inside_the_write_transaction() {
        let directory = tempfile::tempdir().unwrap();
        let baseline = saved_project();
        seed_project(directory.path(), &baseline);
        let mode = start_mode(Phase::Resume, directory.path());
        mode.load().unwrap();
        let trial = mode.writer().unwrap();
        let mut writer = trial.writer.try_lock().unwrap();
        assert!(trial.write(&mut writer, &baseline, Duration::ZERO).is_err());

        let database = directory.path().join(DATABASE);
        let external = Connection::open(&database).unwrap();
        external
            .execute("UPDATE project SET revision = 1", [])
            .unwrap();
        drop(external);
        let before = folder_snapshot(directory.path());
        let error = trial
            .write(&mut writer, &resumed_project(), Duration::ZERO)
            .unwrap_err();
        assert!(error.to_string().contains("based on committed revision 2"));
        assert_eq!(trial.paused.load(Ordering::Acquire), 0);
        assert_eq!(folder_snapshot(directory.path()), before);
    }

    #[test]
    fn resume_refuses_missing_or_invalid_storage_without_reseeding() {
        let missing = TrialMode::start(Phase::Resume, None).unwrap();
        assert!(missing.load().unwrap_err().contains(DIRECTORY_ENV));

        let directory = tempfile::tempdir().unwrap();
        drop(Trial::initialize(directory.path()).unwrap());
        let database = directory.path().join(DATABASE);
        fs::remove_file(&database).unwrap();
        expect_resume_refusal(directory.path(), "cannot inspect existing trial.sqlite3");

        for (project, message) in [
            (resumed_project(), "must contain saved revision 2"),
            (
                SavedProject {
                    chapter_five: INVALID_CHAPTER.into(),
                    ..saved_project()
                },
                "needs authored chapter JSON",
            ),
            (
                SavedProject {
                    chapter_six: INVALID_CHAPTER.into(),
                    ..saved_project()
                },
                "needs authored chapter JSON",
            ),
            (
                SavedProject {
                    outline: INVALID_OUTLINE.into(),
                    ..saved_project()
                },
                "outline must be a permutation",
            ),
        ] {
            let directory = tempfile::tempdir().unwrap();
            seed_project(directory.path(), &project);
            expect_resume_refusal(directory.path(), message);
        }

        let writer = Connection::open(&database).unwrap();
        writer
            .execute_batch("CREATE TABLE chapter (id, revision, document)")
            .unwrap();
        writer
            .execute("INSERT INTO chapter VALUES (1, 2, ?1)", [SECOND])
            .unwrap();
        drop(writer);
        expect_resume_refusal(
            directory.path(),
            "does not have the expected save trial schema",
        );
    }

    fn expect_resume_refusal(directory: &Path, message: &str) {
        let before = folder_snapshot(directory);
        let resume = start_mode(Phase::Resume, directory);
        let error = resume.load().unwrap_err();
        assert!(error.contains(message), "unexpected error: {error}");
        assert!(resume.writer().is_err());
        assert!(resume.writer_busy_line().is_err());
        assert_eq!(folder_snapshot(directory), before);
    }

    #[test]
    fn phase_defaults_to_save_and_only_accepts_exact_values() {
        assert_eq!(Phase::parse(None).unwrap(), Phase::Save);
        assert_eq!(Phase::parse(Some(OsStr::new("save"))).unwrap(), Phase::Save);
        assert_eq!(
            Phase::parse(Some(OsStr::new("resume"))).unwrap(),
            Phase::Resume
        );
        assert_eq!(
            Phase::parse(Some(OsStr::new("reopen"))).unwrap(),
            Phase::Reopen
        );
        assert_eq!(
            Phase::parse(Some(OsStr::new("manual"))).unwrap(),
            Phase::Manual
        );
        assert_eq!(
            Phase::parse(Some(OsStr::new("git-edit"))).unwrap(),
            Phase::GitEdit(git_inspect::Backend::Command)
        );
        let embedded = Phase::parse(Some(OsStr::new("git-edit-embedded")));
        #[cfg(feature = "git2-package-trial")]
        assert_eq!(
            embedded.unwrap(),
            Phase::GitEdit(git_inspect::Backend::Embedded)
        );
        #[cfg(not(feature = "git2-package-trial"))]
        assert!(embedded.is_err());
        let catalog = Phase::parse(Some(OsStr::new("git-catalog-embedded")));
        #[cfg(feature = "git2-package-trial")]
        assert_eq!(catalog.unwrap(), Phase::GitCatalog);
        #[cfg(not(feature = "git2-package-trial"))]
        assert!(catalog.is_err());
        let catalog_edit = Phase::parse(Some(OsStr::new("git-catalog-edit-embedded")));
        #[cfg(feature = "git2-package-trial")]
        assert_eq!(catalog_edit.unwrap(), Phase::GitCatalogEdit);
        #[cfg(not(feature = "git2-package-trial"))]
        assert!(catalog_edit.is_err());
        for invalid in ["", "Save", "reopen ", "load", "git-edit "] {
            assert!(Phase::parse(Some(OsStr::new(invalid))).is_err());
        }
    }

    #[cfg(feature = "git2-package-trial")]
    #[test]
    fn git_catalog_starts_without_creating_storage_or_allowing_other_trial_modes() {
        let directory = tempfile::tempdir().unwrap();
        let mode = start_mode(Phase::GitCatalog, directory.path());
        assert!(matches!(mode, TrialMode::GitCatalog(_)));
        assert!(mode.git_inspect().is_err());
        assert!(mode.writer().is_err());
        assert!(mode.load().is_err());
        assert!(mode.manual().is_err());
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
    }

    #[test]
    fn git_edit_starts_without_creating_storage_or_allowing_sqlite_access() {
        let directory = tempfile::tempdir().unwrap();
        let mode = start_mode(
            Phase::GitEdit(git_inspect::Backend::Command),
            directory.path(),
        );
        assert!(matches!(mode, TrialMode::GitEdit(_)));
        assert!(mode.git_inspect().is_err());
        assert!(mode.writer().is_err());
        assert!(mode.load().is_err());
        assert!(mode.manual().is_err());
        assert!(mode.reopen().is_err());
        assert!(mode.writer_busy_line().is_err());
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
    }

    #[test]
    fn reopen_starts_without_storage_and_refuses_save_access() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("missing");
        let mode = start_mode(Phase::Reopen, &folder);
        assert!(mode.writer().is_err());
        let error = mode.load().unwrap_err();
        assert!(error.contains("cannot inspect project save trial folder"));
        assert!(!folder.exists());
        expect_reopen_refusal(directory.path(), "cannot inspect existing trial.sqlite3");

        let save = start_mode(Phase::Save, directory.path());
        assert!(save.reopen().is_err());
        let trial = save.writer().unwrap();
        assert!(trial.checkpoint(Stage::Resumed).is_err());
        assert!(trial.checkpoint(Stage::ResumedFinished).is_err());
        assert!(trial.checkpoint(Stage::Reopened).is_err());
        assert!(trial.checkpoint(Stage::ReopenRefused).is_err());
        assert_eq!(
            Stage::Reopened.reopen_line(),
            Some("project-save-trial:reopened")
        );
        assert_eq!(
            Stage::ReopenRefused.reopen_line(),
            Some("project-save-trial:reopen-refused")
        );
        assert_eq!(Stage::Finished.reopen_line(), None);
    }

    #[test]
    fn reopen_refuses_corrupt_and_non_file_databases_without_replacing_them() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join(DATABASE);
        fs::write(&database, b"not a SQLite database at all").unwrap();
        expect_reopen_refusal(directory.path(), "is not a SQLite database");

        fs::remove_file(&database).unwrap();
        fs::create_dir(&database).unwrap();
        let error = start_mode(Phase::Reopen, directory.path())
            .load()
            .unwrap_err();
        assert!(error.contains("must be a regular file"));
        assert!(database.is_dir());
        assert_eq!(fs::read_dir(&database).unwrap().count(), 0);
    }

    #[test]
    fn reopen_requires_the_expected_table_row_revision_and_project_payload() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join(DATABASE);
        let writer = Connection::open(&database).unwrap();
        writer
            .execute_batch("CREATE TABLE chapter (id, revision, document)")
            .unwrap();
        drop(writer);
        expect_reopen_refusal(directory.path(), "missing the saved project table");
        fs::remove_file(&database).unwrap();

        let fixture_schema =
            "CREATE TABLE project (id, revision, outline, chapter_five, chapter_six)";
        let resumed = resumed_project();
        let fixtures = [
            (vec![], "has no saved project"),
            (vec![(9, &resumed)], "must contain saved project id 1"),
            (
                vec![(1, &resumed), (1, &resumed)],
                "exactly one saved project",
            ),
        ];
        for (rows, message) in fixtures {
            let writer = Connection::open(&database).unwrap();
            writer.execute_batch(fixture_schema).unwrap();
            for (id, project) in rows {
                writer
                    .execute(
                        "INSERT INTO project VALUES (?1, ?2, ?3, ?4, ?5)",
                        rusqlite::params![
                            id,
                            project.revision,
                            project.outline,
                            project.chapter_five,
                            project.chapter_six
                        ],
                    )
                    .unwrap();
            }
            drop(writer);
            expect_reopen_refusal(directory.path(), message);
            fs::remove_file(&database).unwrap();
        }

        for (project, message) in [
            (saved_project(), "must contain saved revision 3"),
            (
                SavedProject {
                    chapter_five: INVALID_CHAPTER.into(),
                    ..resumed_project()
                },
                "needs authored chapter JSON",
            ),
            (
                SavedProject {
                    chapter_six: INVALID_CHAPTER.into(),
                    ..resumed_project()
                },
                "needs authored chapter JSON",
            ),
            (
                SavedProject {
                    outline: INVALID_OUTLINE.into(),
                    ..resumed_project()
                },
                "outline must be a permutation",
            ),
        ] {
            let directory = tempfile::tempdir().unwrap();
            seed_project(directory.path(), &project);
            expect_reopen_refusal(directory.path(), message);
        }
    }

    #[test]
    fn reopen_refuses_oversized_text_in_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let document = "é".repeat(DOCUMENT_LIMIT / 2) + "X";
        let project = SavedProject {
            chapter_six: document,
            ..resumed_project()
        };
        seed_project(directory.path(), &project);
        expect_reopen_refusal(directory.path(), "document exceeds 1 MiB");
    }

    #[test]
    fn reopen_refuses_sqlite_sidecars_and_wal_mode_without_mutating_them() {
        let directory = tempfile::tempdir().unwrap();
        let trial = Trial::initialize(directory.path()).unwrap();
        drop(trial);
        for sidecar in SIDECARS {
            let path = directory.path().join(sidecar);
            fs::write(&path, b"existing sidecar").unwrap();
            expect_reopen_refusal(directory.path(), sidecar);
            fs::remove_file(path).unwrap();
        }
        let database = directory.path().join(DATABASE);
        let writer = Connection::open(&database).unwrap();
        let mode: String = writer
            .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        drop(writer);
        for sidecar in SIDECARS {
            assert!(!directory.path().join(sidecar).exists());
        }
        expect_reopen_refusal(directory.path(), "must use rollback journal format");
    }

    #[cfg(unix)]
    #[test]
    fn reopen_refuses_a_database_symlink_and_a_dangling_sidecar_symlink() {
        let directory = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let trial = Trial::initialize(target.path()).unwrap();
        drop(trial);
        let database = directory.path().join(DATABASE);
        std::os::unix::fs::symlink(target.path().join(DATABASE), &database).unwrap();
        let error = start_mode(Phase::Reopen, directory.path())
            .load()
            .unwrap_err();
        assert!(error.contains("must be a regular file, not a link"));
        assert!(fs::symlink_metadata(&database).unwrap().is_symlink());

        fs::remove_file(&database).unwrap();
        fs::copy(target.path().join(DATABASE), &database).unwrap();
        let sidecar = directory.path().join("trial.sqlite3-wal");
        std::os::unix::fs::symlink(directory.path().join("absent"), &sidecar).unwrap();
        let error = start_mode(Phase::Reopen, directory.path())
            .load()
            .unwrap_err();
        assert!(error.contains("refusing SQLite sidecar"));
        assert!(fs::symlink_metadata(&sidecar).unwrap().is_symlink());
        assert!(!directory.path().join("absent").exists());
    }

    #[test]
    fn missing_release_rolls_back_and_clears_pause() {
        let directory = tempfile::tempdir().unwrap();
        let trial = Trial::initialize(directory.path()).unwrap();
        let mut writer = trial.writer.try_lock().unwrap();
        let failure = trial
            .write(&mut writer, &saved_project(), Duration::from_millis(25))
            .unwrap_err();
        assert!(failure
            .to_string()
            .contains("timed out waiting for release-2"));
        assert!(directory.path().join("paused-2").is_file());
        assert!(trial.checkpoint(Stage::Finished).is_err());
        assert!(trial.checkpoint(Stage::EditedWhilePaused).is_err());
        assert_eq!(trial.committed.load(Ordering::Acquire), 0);
        assert_eq!(trial.paused.load(Ordering::Acquire), 0);
        assert_eq!(read_from_disk(&directory.path().join(DATABASE)), None);
    }

    #[test]
    fn rejects_missing_nonempty_and_relative_folders() {
        let directory = tempfile::tempdir().unwrap();
        assert!(Trial::initialize(Path::new("relative")).is_err());
        assert!(Trial::initialize(&directory.path().join("missing")).is_err());
        create_marker(directory.path(), "existing").unwrap();
        assert!(Trial::initialize(directory.path()).is_err());
        assert!(!directory.path().join(DATABASE).exists());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_even_with_trailing_dot() {
        let directory = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let link = directory.path().join("link");
        std::os::unix::fs::symlink(target.path(), &link).unwrap();
        assert!(Trial::initialize(&link.join(".")).is_err());
        assert!(!target.path().join(DATABASE).exists());
    }

    #[test]
    fn rejects_invalid_outlines() {
        for valid in [
            FIVE_FIRST,
            SIX_FIRST,
            r#" ["chapter-six", "chapter-five"] "#,
        ] {
            validate_outline(valid).unwrap();
        }
        for invalid in [
            "not JSON",
            "null",
            r#"{"0":"chapter-five","1":"chapter-six"}"#,
            "[]",
            r#"["chapter-five"]"#,
            r#"["chapter-five", "chapter-six", "chapter-six"]"#,
            INVALID_OUTLINE,
            r#"["chapter-five", "chapter-seven"]"#,
            r#"["chapter-five", 6]"#,
            r#"["chapter-five", "chapter-six"] []"#,
        ] {
            assert!(validate_outline(invalid).is_err(), "accepted {invalid}");
        }
    }

    #[test]
    fn accepts_both_chapters_at_the_byte_limit_and_returns_camel_case() {
        let directory = tempfile::tempdir().unwrap();
        let trial = Trial::initialize(directory.path()).unwrap();
        let padded =
            |authored: &str| authored.to_owned() + &" ".repeat(DOCUMENT_LIMIT - authored.len());
        let project = SavedProject {
            chapter_five: padded(FIRST),
            chapter_six: padded(SIX),
            ..saved_project()
        };
        create_marker(directory.path(), "release-2").unwrap();
        let mut writer = trial.writer.try_lock().unwrap();
        assert_eq!(
            trial
                .write(&mut writer, &project, Duration::from_secs(3))
                .unwrap(),
            SAVED_REVISION
        );
        drop(writer);
        drop(trial);
        let loaded = start_mode(Phase::Resume, directory.path()).load().unwrap();
        assert_eq!(loaded, project);
        let response = serde_json::to_value(loaded).unwrap();
        assert_eq!(
            response,
            serde_json::json!({
                "revision": SAVED_REVISION,
                "outline": SIX_FIRST,
                "chapterFive": project.chapter_five,
                "chapterSix": project.chapter_six,
            })
        );
    }

    #[test]
    fn resume_invalid_payloads_and_unreleased_write_preserve_all_committed_fields() {
        let directory = tempfile::tempdir().unwrap();
        let baseline = saved_project();
        seed_project(directory.path(), &baseline);
        let mode = start_mode(Phase::Resume, directory.path());
        assert_eq!(mode.load().unwrap(), baseline);
        let trial = mode.writer().unwrap();
        let mut writer = trial.writer.try_lock().unwrap();
        let changed = SavedProject {
            revision: RESUMED_REVISION,
            outline: FIVE_FIRST.into(),
            chapter_five: RESUMED.into(),
            chapter_six: FIRST.into(),
        };
        let before = folder_snapshot(directory.path());
        for (invalid, message) in [
            (
                SavedProject {
                    outline: INVALID_OUTLINE.into(),
                    ..changed.clone()
                },
                "outline must be a permutation",
            ),
            (
                SavedProject {
                    chapter_five: INVALID_CHAPTER.into(),
                    ..changed.clone()
                },
                "needs authored chapter JSON",
            ),
            (
                SavedProject {
                    chapter_six: INVALID_CHAPTER.into(),
                    ..changed.clone()
                },
                "needs authored chapter JSON",
            ),
        ] {
            let error = trial
                .write(&mut writer, &invalid, Duration::ZERO)
                .unwrap_err();
            assert!(error.to_string().contains(message));
            assert_eq!(folder_snapshot(directory.path()), before);
        }
        let error = trial
            .write(&mut writer, &changed, Duration::from_millis(25))
            .unwrap_err();
        assert!(error
            .to_string()
            .contains("timed out waiting for release-3"));
        assert!(directory.path().join("paused-3").is_file());
        assert_eq!(trial.paused.load(Ordering::Acquire), 0);
        assert_eq!(trial.committed.load(Ordering::Acquire), SAVED_REVISION);
        assert_eq!(
            read_from_disk(&directory.path().join(DATABASE)),
            Some(baseline)
        );
    }

    #[test]
    fn rejects_layout_and_oversized_documents() {
        assert!(validate_document(FIRST).is_ok());
        let page = r#"{"type":"doc","content":[{"type":"page","content":[{"type":"paragraph"}]}]}"#;
        assert!(validate_document(page).is_err());
        let layout_attrs =
            r#"{"type":"doc","content":[{"type":"paragraph","attrs":{"continuation":true}}]}"#;
        assert!(validate_document(layout_attrs).is_err());
        assert!(validate_document(&" ".repeat(DOCUMENT_LIMIT + 1)).is_err());
    }
}
