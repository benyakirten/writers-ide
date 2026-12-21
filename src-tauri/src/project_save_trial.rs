use std::{
    error::Error,
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read},
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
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

const LABEL: &str = "project-save-trial";
const DIRECTORY_ENV: &str = "WIDE_PROJECT_SAVE_TRIAL_DIR";
const PHASE_ENV: &str = "WIDE_PROJECT_SAVE_TRIAL_PHASE";
const DATABASE: &str = "trial.sqlite3";
const SIDECARS: [&str; 3] = [
    "trial.sqlite3-journal",
    "trial.sqlite3-wal",
    "trial.sqlite3-shm",
];
const SAVED_REVISION: u32 = 2;
const SAVE_TRIAL_FLAG: &str =
    "Object.defineProperty(window, '__writersIdeProjectSaveTrial', { value: true });";
const REOPEN_TRIAL_FLAG: &str =
    "Object.defineProperty(window, '__writersIdeProjectReopenTrial', { value: true });";
const WAIT_LIMIT: Duration = Duration::from_secs(15);
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const DOCUMENT_LIMIT: usize = 1024 * 1024;
const OPT_IN: &str = include_str!("../tauri.project-save-trial.conf.json");

type TrialResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Save,
    Reopen,
}

impl Phase {
    fn parse(value: Option<&OsStr>) -> TrialResult<Self> {
        match value {
            None => Ok(Self::Save),
            Some(value) if value == "save" => Ok(Self::Save),
            Some(value) if value == "reopen" => Ok(Self::Reopen),
            _ => Err(format!("{PHASE_ENV} must be 'save' or 'reopen'").into()),
        }
    }
}

enum TrialMode {
    Save(Arc<Trial>),
    Reopen(PathBuf),
}

impl TrialMode {
    fn start(phase: Phase, directory: PathBuf) -> TrialResult<Self> {
        match phase {
            Phase::Save => Ok(Self::Save(Arc::new(Trial::initialize(&directory)?))),
            Phase::Reopen => Ok(Self::Reopen(directory)),
        }
    }

    fn save(&self) -> Result<&Arc<Trial>, String> {
        match self {
            Self::Save(trial) => Ok(trial),
            Self::Reopen(_) => Err("project save trial is read-only in the reopen phase".into()),
        }
    }

    fn reopen(&self) -> Result<&Path, String> {
        match self {
            Self::Reopen(directory) => Ok(directory),
            Self::Save(_) => {
                Err("this project save trial command requires the reopen phase".into())
            }
        }
    }
}

pub(super) fn run(context: Context<Wry>) {
    check_config(&context).expect("invalid project save trial mode");
    let phase_env = std::env::var_os(PHASE_ENV);
    let phase = Phase::parse(phase_env.as_deref()).expect("invalid project save trial phase");
    let directory = std::env::var_os(DIRECTORY_ENV)
        .expect("project save trial requires a folder in WIDE_PROJECT_SAVE_TRIAL_DIR");
    let mode = TrialMode::start(phase, directory.into()).expect("initialize project save trial");
    let script = match phase {
        Phase::Save => SAVE_TRIAL_FLAG.to_owned(),
        Phase::Reopen => format!("{SAVE_TRIAL_FLAG}\n{REOPEN_TRIAL_FLAG}"),
    };

    tauri::Builder::default()
        .manage(mode)
        .invoke_handler(tauri::generate_handler![
            project_save_trial_write,
            project_save_trial_paused,
            project_save_trial_load,
            project_save_trial_checkpoint
        ])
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

struct Trial {
    directory: PathBuf,
    writer: Arc<Mutex<Connection>>,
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
        let path = directory.join(DATABASE);
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        let writer = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        writer.busy_timeout(Duration::from_secs(2))?;
        // Keep uncommitted pages in memory so the harness can read the previous state from disk.
        writer.execute_batch(
            "PRAGMA cache_spill = OFF;
             PRAGMA synchronous = FULL;
             CREATE TABLE chapter (
                 id INTEGER PRIMARY KEY CHECK (id=1),
                 revision INTEGER NOT NULL,
                 document TEXT NOT NULL
             );",
        )?;
        Ok(Self {
            directory,
            writer: Arc::new(Mutex::new(writer)),
            paused: AtomicU32::new(0),
            committed: AtomicU32::new(0),
        })
    }

    fn write(
        &self,
        writer: &mut Connection,
        revision: u32,
        document: &str,
        timeout: Duration,
    ) -> TrialResult<u32> {
        validate_document(document)?;
        let transaction = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous: Option<u32> = transaction
            .query_row("SELECT revision FROM chapter WHERE id = 1", [], |row| {
                row.get(0)
            })
            .optional()?;
        let (paused, release) = match (previous, revision) {
            (None, 1) => ("paused-1", "release-1"),
            (Some(1), SAVED_REVISION) => ("paused-2", "release-2"),
            _ => {
                return Err(
                    "project save trial accepts only revision 1 followed by revision 2".into(),
                )
            }
        };
        transaction.execute(
            "INSERT INTO chapter (id, revision, document) VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET revision = excluded.revision, document = excluded.document",
            rusqlite::params![revision, document],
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
        let marker = match stage {
            Stage::EditedWhilePaused if self.paused.load(Ordering::Acquire) == 1 => {
                "edited-while-paused"
            }
            Stage::ObservedFirstCommit if self.committed.load(Ordering::Acquire) == 1 => {
                "observed-first-commit"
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
        create_marker(&self.directory, marker)?;
        if matches!(stage, Stage::ObservedFirstCommit) {
            wait_for_marker(&self.directory, "checked-first", WAIT_LIMIT)?;
        }
        Ok(())
    }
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
    ObservedFirstCommit,
    Finished,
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

#[tauri::command]
async fn project_save_trial_write(
    state: State<'_, TrialMode>,
    revision: u32,
    document: String,
) -> Result<u32, String> {
    let trial = Arc::clone(state.save()?);
    let mut writer = Arc::clone(&trial.writer)
        .try_lock_owned()
        .map_err(|_| "project save trial already has a write in progress".to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        trial.write(&mut writer, revision, &document, WAIT_LIMIT)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
fn project_save_trial_paused(state: State<'_, TrialMode>) -> Result<Option<u32>, String> {
    let trial = state.save()?;
    let revision = trial.paused.load(Ordering::Acquire);
    Ok((revision != 0).then_some(revision))
}

#[tauri::command]
async fn project_save_trial_load(state: State<'_, TrialMode>) -> Result<SavedChapter, String> {
    let directory = state.reopen()?.to_owned();
    tauri::async_runtime::spawn_blocking(move || load_saved_chapter(&directory))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| format!("project save trial reopen refused: {error}"))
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
    let trial = Arc::clone(state.save()?);
    tauri::async_runtime::spawn_blocking(move || trial.checkpoint(stage))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[derive(Debug, Serialize)]
struct SavedChapter {
    revision: u32,
    document: String,
}

fn load_saved_chapter(directory: &Path) -> TrialResult<SavedChapter> {
    let path = checked_reopen_database(directory)?;
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let reader = Connection::open_with_flags(&path, flags)?;
    // Allow room for the row header, id and revision in addition to the document limit.
    reader.set_limit(Limit::SQLITE_LIMIT_LENGTH, DOCUMENT_LIMIT as i32 + 64)?;
    let chapter_is_table: bool = reader.query_row(
        "SELECT EXISTS (SELECT 1 FROM main.sqlite_schema
                        WHERE name = 'chapter' AND type = 'table' AND rootpage > 0)",
        [],
        |row| row.get(0),
    )?;
    if !chapter_is_table {
        return Err("trial.sqlite3 is missing the saved chapter table".into());
    }

    let mut statement =
        reader.prepare("SELECT id, revision, document FROM main.chapter LIMIT 2")?;
    let mut rows = statement.query([])?;
    let row = rows.next()?.ok_or("trial.sqlite3 has no saved chapter")?;
    if row.get::<_, i64>(0)? != 1 {
        return Err("trial.sqlite3 must contain saved chapter id 1".into());
    }
    let revision = row.get::<_, u32>(1)?;
    if revision != SAVED_REVISION {
        return Err(format!(
            "trial.sqlite3 must contain saved revision {SAVED_REVISION}, found {revision}"
        )
        .into());
    }
    let document = row.get_ref(2)?.as_str()?;
    validate_document(document)?;
    let document = document.to_owned();
    if rows.next()?.is_some() {
        return Err("trial.sqlite3 must contain exactly one saved chapter".into());
    }
    Ok(SavedChapter { revision, document })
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

fn checked_reopen_database(directory: &Path) -> TrialResult<PathBuf> {
    let directory = checked_directory(directory)?;
    let path = directory.join(DATABASE);
    let metadata = fs::symlink_metadata(&path)
        .map_err(|error| format!("cannot inspect existing {DATABASE}: {error}"))?;
    if !metadata.is_file() || is_link(&metadata) {
        return Err(format!("{DATABASE} must be a regular file, not a link").into());
    }
    for sidecar in SIDECARS {
        match fs::symlink_metadata(directory.join(sidecar)) {
            Ok(_) => return Err(format!("refusing SQLite sidecar {sidecar}").into()),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!("cannot inspect SQLite sidecar {sidecar}: {error}").into())
            }
        }
    }

    // The harness hands off a stopped writer's database. Reject WAL mode even if
    // its sidecars are absent: SQLite can create them on a read-only WAL open.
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

    fn read_from_disk(path: &Path) -> Option<(u32, String)> {
        let connection =
            Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        connection
            .query_row(
                "SELECT revision, document FROM chapter WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .unwrap()
    }

    fn folder_snapshot(path: &Path) -> Vec<(std::ffi::OsString, Vec<u8>)> {
        let mut entries: Vec<_> = fs::read_dir(path)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                (entry.file_name(), fs::read(entry.path()).unwrap())
            })
            .collect();
        entries.sort_unstable();
        entries
    }

    fn expect_reopen_refusal(directory: &Path, message: &str) {
        let before = folder_snapshot(directory);
        let error = load_saved_chapter(directory).unwrap_err().to_string();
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
    fn independent_reader_only_sees_committed_revisions() {
        let directory = tempfile::tempdir().unwrap();
        let trial = Trial::initialize(directory.path()).unwrap();
        let database = directory.path().join(DATABASE);
        assert!(trial.checkpoint(Stage::Finished).is_err());
        for (revision, document, before) in
            [(1, FIRST, None), (2, SECOND, Some((1, FIRST.to_owned())))]
        {
            thread::scope(|scope| {
                let worker = scope.spawn(|| {
                    let mut writer = trial.writer.try_lock().unwrap();
                    trial.write(&mut writer, revision, document, Duration::from_secs(5))
                });
                let pause_marker = format!("paused-{revision}");
                wait_for_marker(directory.path(), &pause_marker, Duration::from_secs(3)).unwrap();
                assert_eq!(trial.paused.load(Ordering::Acquire), revision);
                assert!(trial.writer.try_lock().is_err());
                assert_eq!(read_from_disk(&database), before);
                if revision == 1 {
                    trial.checkpoint(Stage::EditedWhilePaused).unwrap();
                    assert!(directory.path().join("edited-while-paused").is_file());
                }
                create_marker(directory.path(), &format!("release-{revision}")).unwrap();
                assert_eq!(worker.join().unwrap().unwrap(), revision);
            });
            assert_eq!(trial.paused.load(Ordering::Acquire), 0);
            assert_eq!(read_from_disk(&database), Some((revision, document.into())));
            if revision == 1 {
                thread::scope(|scope| {
                    let observer = scope.spawn(|| trial.checkpoint(Stage::ObservedFirstCommit));
                    wait_for_marker(
                        directory.path(),
                        "observed-first-commit",
                        Duration::from_secs(3),
                    )
                    .unwrap();
                    assert!(!observer.is_finished());
                    create_marker(directory.path(), "checked-first").unwrap();
                    observer.join().unwrap().unwrap();
                });
            }
        }
        trial.checkpoint(Stage::Finished).unwrap();
        assert!(directory.path().join("finished").is_file());
        let mut writer = trial.writer.try_lock().unwrap();
        assert!(trial.write(&mut writer, 1, FIRST, Duration::ZERO).is_err());
        assert_eq!(read_from_disk(&database), Some((2, SECOND.into())));
        drop(writer);
        drop(trial);

        let before = folder_snapshot(directory.path());
        let mode = TrialMode::start(Phase::Reopen, directory.path().to_owned()).unwrap();
        let chapter = load_saved_chapter(mode.reopen().unwrap()).unwrap();
        assert_eq!(chapter.revision, 2);
        assert_eq!(chapter.document, SECOND);
        assert_eq!(folder_snapshot(directory.path()), before);
    }

    #[test]
    fn phase_defaults_to_save_and_only_accepts_exact_values() {
        assert_eq!(Phase::parse(None).unwrap(), Phase::Save);
        assert_eq!(Phase::parse(Some(OsStr::new("save"))).unwrap(), Phase::Save);
        assert_eq!(
            Phase::parse(Some(OsStr::new("reopen"))).unwrap(),
            Phase::Reopen
        );
        for invalid in ["", "Save", "reopen ", "load"] {
            assert!(Phase::parse(Some(OsStr::new(invalid))).is_err());
        }
    }

    #[test]
    fn reopen_starts_without_storage_and_refuses_save_access() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("missing");
        let mode = TrialMode::start(Phase::Reopen, folder.clone()).unwrap();
        assert!(mode.save().is_err());
        let error = load_saved_chapter(mode.reopen().unwrap()).unwrap_err();
        assert!(error
            .to_string()
            .contains("cannot inspect project save trial folder"));
        assert!(!folder.exists());
        expect_reopen_refusal(directory.path(), "cannot inspect existing trial.sqlite3");

        let save = TrialMode::start(Phase::Save, directory.path().to_owned()).unwrap();
        assert!(save.reopen().is_err());
        let trial = save.save().unwrap();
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
        let error = load_saved_chapter(directory.path()).unwrap_err();
        assert!(error.to_string().contains("must be a regular file"));
        assert!(database.is_dir());
        assert_eq!(fs::read_dir(&database).unwrap().count(), 0);
    }

    #[test]
    fn reopen_requires_the_expected_table_row_revision_and_authored_payload() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join(DATABASE);
        let fixtures = [
            (
                "CREATE TABLE other (id)",
                vec![],
                "missing the saved chapter table",
            ),
            (
                "CREATE TABLE chapter (id, revision, document)",
                vec![],
                "has no saved chapter",
            ),
            (
                "CREATE TABLE chapter (id, revision, document)",
                vec![(9, 2, SECOND)],
                "must contain saved chapter id 1",
            ),
            (
                "CREATE TABLE chapter (id, revision, document)",
                vec![(1, 1, FIRST)],
                "must contain saved revision 2",
            ),
            (
                "CREATE TABLE chapter (id, revision, document)",
                vec![(1, 2, SECOND), (1, 2, SECOND)],
                "exactly one saved chapter",
            ),
            (
                "CREATE TABLE chapter (id, revision, document)",
                vec![(1, 2, r#"{"type":"doc","content":[{"type":"page"}]}"#)],
                "needs authored chapter JSON",
            ),
        ];
        for (schema, chapters, message) in fixtures {
            let writer = Connection::open(&database).unwrap();
            writer.execute_batch(schema).unwrap();
            for (id, revision, document) in chapters {
                writer
                    .execute(
                        "INSERT INTO chapter VALUES (?1, ?2, ?3)",
                        rusqlite::params![id, revision, document],
                    )
                    .unwrap();
            }
            drop(writer);
            expect_reopen_refusal(directory.path(), message);
            fs::remove_file(&database).unwrap();
        }
    }

    #[test]
    fn reopen_refuses_oversized_text_in_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let trial = Trial::initialize(directory.path()).unwrap();
        let document = "é".repeat(DOCUMENT_LIMIT / 2) + "X";
        let writer = trial.writer.try_lock().unwrap();
        writer
            .execute("INSERT INTO chapter VALUES (1, 2, ?1)", [&document])
            .unwrap();
        drop(writer);
        drop(trial);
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
        let error = load_saved_chapter(directory.path()).unwrap_err();
        assert!(error
            .to_string()
            .contains("must be a regular file, not a link"));
        assert!(fs::symlink_metadata(&database).unwrap().is_symlink());

        fs::remove_file(&database).unwrap();
        fs::copy(target.path().join(DATABASE), &database).unwrap();
        let sidecar = directory.path().join("trial.sqlite3-wal");
        std::os::unix::fs::symlink(directory.path().join("absent"), &sidecar).unwrap();
        let error = load_saved_chapter(directory.path()).unwrap_err();
        assert!(error.to_string().contains("refusing SQLite sidecar"));
        assert!(fs::symlink_metadata(&sidecar).unwrap().is_symlink());
        assert!(!directory.path().join("absent").exists());
    }

    #[test]
    fn missing_release_rolls_back_and_clears_pause() {
        let directory = tempfile::tempdir().unwrap();
        let trial = Trial::initialize(directory.path()).unwrap();
        let mut writer = trial.writer.try_lock().unwrap();
        let failure = trial
            .write(&mut writer, 1, FIRST, Duration::from_millis(25))
            .unwrap_err();
        assert!(failure
            .to_string()
            .contains("timed out waiting for release-1"));
        assert!(directory.path().join("paused-1").is_file());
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
