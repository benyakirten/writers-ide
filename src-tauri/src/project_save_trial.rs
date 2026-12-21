use std::{
    error::Error,
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde::Deserialize;
use serde_json::{Map, Value};
use tauri::{
    utils::config::{AppConfig, FrontendDist},
    webview::NewWindowResponse,
    Context, State, WebviewUrl, WebviewWindowBuilder, Wry,
};
use tokio::sync::Mutex;

const LABEL: &str = "project-save-trial";
const DIRECTORY_ENV: &str = "WIDE_PROJECT_SAVE_TRIAL_DIR";
const DATABASE: &str = "trial.sqlite3";
const WAIT_LIMIT: Duration = Duration::from_secs(15);
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const DOCUMENT_LIMIT: usize = 1024 * 1024;
const OPT_IN: &str = include_str!("../tauri.project-save-trial.conf.json");

type TrialResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

pub(super) fn run(context: Context<Wry>) {
    check_config(&context).expect("invalid project save trial mode");
    let directory = std::env::var_os(DIRECTORY_ENV).expect(
        "project save trial needs an absolute, empty folder in WIDE_PROJECT_SAVE_TRIAL_DIR",
    );
    let trial = Trial::initialize(Path::new(&directory)).expect("initialize project save trial");

    tauri::Builder::default()
        .manage(Arc::new(trial))
        .invoke_handler(tauri::generate_handler![
            project_save_trial_write,
            project_save_trial_paused,
            project_save_trial_checkpoint
        ])
        .setup(|app| {
            WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
                .title("Writer's IDE — Project Save Trial")
                .inner_size(1200.0, 800.0)
                .devtools(false)
                .initialization_script(
                    "Object.defineProperty(window, '__writersIdeProjectSaveTrial', { value: true });",
                )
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
        if !directory.is_absolute()
            || directory
                .components()
                .any(|part| part == Component::ParentDir)
        {
            return Err("project save trial folder must be an absolute path without '..'".into());
        }
        // Strip trailing separators and '.' before checking the folder itself for links.
        let directory: PathBuf = directory.components().collect();
        let metadata = fs::symlink_metadata(&directory)?;
        if !metadata.is_dir() || is_link(&metadata) {
            return Err("project save trial path must be a directory, not a link".into());
        }
        let directory = directory.canonicalize()?;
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
            (Some(1), 2) => ("paused-2", "release-2"),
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
            Stage::Finished if self.committed.load(Ordering::Acquire) == 2 => "finished",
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
}

#[tauri::command]
async fn project_save_trial_write(
    state: State<'_, Arc<Trial>>,
    revision: u32,
    document: String,
) -> Result<u32, String> {
    let trial = Arc::clone(state.inner());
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
fn project_save_trial_paused(state: State<'_, Arc<Trial>>) -> Option<u32> {
    match state.paused.load(Ordering::Acquire) {
        0 => None,
        revision => Some(revision),
    }
}

#[tauri::command]
async fn project_save_trial_checkpoint(
    state: State<'_, Arc<Trial>>,
    stage: Stage,
) -> Result<(), String> {
    let trial = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || trial.checkpoint(stage))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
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
