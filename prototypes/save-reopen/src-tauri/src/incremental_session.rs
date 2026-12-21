mod benchmark;
mod bulk_undo;
#[cfg(any(test, feature = "desktop-sample-project"))]
mod sample_project;
mod store;
mod transfer_benchmark;

use std::path::Path;
#[cfg(any(
    test,
    feature = "desktop-restart-trial",
    feature = "desktop-sample-project"
))]
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tempfile::TempDir;
use tokio::sync::{oneshot, OwnedSemaphorePermit, Semaphore};

use crate::project_session::CHAPTER_ID;
pub use benchmark::{BenchmarkSize, BenchmarkStats, LoadBenchmarkProfile};
use store::Store;
pub use store::{Body, Catalog};
pub use transfer_benchmark::{TransferBenchmark, TransferControl, TransferSize};

const PAUSE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_READERS: usize = 4;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveRequest {
    expected_revision: i64,
    expected_point: i64,
    action: Action,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    Append {
        chapter: Option<String>,
        note: Option<String>,
        move_to: Option<String>,
    },
    Select {
        point: i64,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveReceipt {
    pub revision: i64,
    pub point: i64,
    pub parent: Option<i64>,
    pub write_ms: f64,
    pub commit_ms: f64,
    pub pause_ms: f64,
    pub native_ms: f64,
    pub body_writes: usize,
    pub placement_writes: usize,
}

struct Job {
    request: SaveRequest,
    pause: bool,
    fail: bool,
    submitted: Instant,
    reply: oneshot::Sender<Result<SaveReceipt, String>>,
}

#[derive(Default)]
struct GateState {
    active: bool,
    paused: bool,
    closing: bool,
}

#[derive(Default)]
struct Gate {
    state: Mutex<GateState>,
    changed: Condvar,
}

impl Gate {
    fn lock(&self) -> MutexGuard<'_, GateState> {
        self.state
            .lock()
            .expect("incremental session gate poisoned")
    }

    fn before_commit(
        &self,
        pause: bool,
        fail: bool,
        timeout: Duration,
        pause_time: &mut Duration,
    ) -> Result<MutexGuard<'_, GateState>, String> {
        let mut state = self.lock();
        if pause && !state.closing {
            let started = Instant::now();
            state.paused = true;
            let (next, _) = self
                .changed
                .wait_timeout_while(state, timeout, |state| state.paused && !state.closing)
                .expect("incremental session gate poisoned");
            state = next;
            *pause_time = started.elapsed();
            if state.paused && !state.closing {
                state.paused = false;
                return Err("incremental session pause timed out".into());
            }
            state.paused = false;
        }
        if state.closing {
            return Err("incremental session closed before commit".into());
        }
        if fail {
            return Err("injected pre-commit failure".into());
        }
        // Keep closure and commit ordered even if the fixture closes just after release.
        Ok(state)
    }
}

#[derive(Clone, Copy)]
enum Seed {
    Small,
    WritingPreview,
    Save(BenchmarkSize),
    Load(LoadBenchmarkProfile),
    BulkUndo(LoadBenchmarkProfile),
}

enum ProjectRoot {
    Temporary(TempDir),
    #[cfg(any(
        test,
        feature = "desktop-restart-trial",
        feature = "desktop-sample-project"
    ))]
    Persistent(PathBuf),
}

impl ProjectRoot {
    fn path(&self) -> &Path {
        match self {
            Self::Temporary(root) => root.path(),
            #[cfg(any(
                test,
                feature = "desktop-restart-trial",
                feature = "desktop-sample-project"
            ))]
            Self::Persistent(path) => path,
        }
    }
}

pub struct IncrementalFixture {
    jobs: Option<mpsc::SyncSender<Job>>,
    worker: Option<JoinHandle<()>>,
    gate: Arc<Gate>,
    root: Arc<ProjectRoot>,
    readers: Arc<Semaphore>,
    seed: Seed,
}

impl IncrementalFixture {
    pub fn start() -> Result<Self, String> {
        Self::start_seeded(Seed::Small, PAUSE_TIMEOUT)
    }

    pub fn start_writing_preview() -> Result<Self, String> {
        Self::start_seeded(Seed::WritingPreview, PAUSE_TIMEOUT)
    }

    pub fn start_benchmark(size: BenchmarkSize) -> Result<Self, String> {
        Self::start_seeded(Seed::Save(size), PAUSE_TIMEOUT)
    }

    pub fn start_load_benchmark(profile: LoadBenchmarkProfile) -> Result<Self, String> {
        Self::start_seeded(Seed::Load(profile), PAUSE_TIMEOUT)
    }

    pub fn start_bulk_undo(profile: LoadBenchmarkProfile) -> Result<Self, String> {
        Self::start_seeded(Seed::BulkUndo(profile), PAUSE_TIMEOUT)
    }

    fn start_seeded(seed: Seed, timeout: Duration) -> Result<Self, String> {
        let root = tempfile::Builder::new()
            .prefix("wide-incremental-session-")
            .tempdir()
            .map_err(message)?;
        Self::start_worker(ProjectRoot::Temporary(root), seed, timeout, move |path| {
            Store::seed(path, seed)
        })
    }

    #[cfg(test)]
    fn create_restart_fixture(root: &Path) -> Result<Self, String> {
        Self::start_restart(root, Seed::Small, Store::create_restart_fixture)
    }

    #[cfg(test)]
    fn reopen_restart_fixture(root: &Path) -> Result<Self, String> {
        Self::start_restart(root, Seed::Small, Store::reopen_restart_fixture)
    }

    #[cfg(feature = "desktop-restart-trial")]
    pub fn create_desktop_restart(root: &Path) -> Result<Self, String> {
        Self::start_restart(root, Seed::WritingPreview, Store::create_restart_fixture)
    }

    #[cfg(feature = "desktop-restart-trial")]
    pub fn reopen_desktop_restart(root: &Path) -> Result<Self, String> {
        Self::start_restart(root, Seed::WritingPreview, Store::reopen_restart_fixture)
    }

    #[cfg(any(test, feature = "desktop-restart-trial"))]
    fn start_restart(
        root: &Path,
        seed: Seed,
        open_store: fn(&Path, Seed) -> Result<Store, String>,
    ) -> Result<Self, String> {
        Self::start_worker(
            ProjectRoot::Persistent(root.to_path_buf()),
            seed,
            PAUSE_TIMEOUT,
            move |path| open_store(path, seed),
        )
    }

    fn start_worker(
        root: ProjectRoot,
        seed: Seed,
        timeout: Duration,
        open_store: impl FnOnce(&Path) -> Result<Store, String> + Send + 'static,
    ) -> Result<Self, String> {
        let root = Arc::new(root);
        let worker_root = Arc::clone(&root);
        let gate = Arc::new(Gate::default());
        let worker_gate = Arc::clone(&gate);
        let (jobs, receiver) = mpsc::sync_channel(1);
        let (ready, startup) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("incremental-session-sqlite".into())
            .spawn(move || match open_store(worker_root.path()) {
                Ok(store) if matches!(seed, Seed::BulkUndo(_)) => {
                    drop(store);
                    let _ = ready.send(Ok(()));
                }
                Ok(mut store) => {
                    if ready.send(Ok(())).is_ok() {
                        write_jobs(&mut store, receiver, &worker_gate, timeout);
                    }
                }
                Err(cause) => {
                    let _ = ready.send(Err(cause));
                }
            })
            .map_err(message)?;
        let fixture = Self {
            jobs: Some(jobs),
            worker: Some(worker),
            gate,
            root,
            readers: Arc::new(Semaphore::new(MAX_READERS)),
            seed,
        };
        startup.recv().map_err(message)??;
        Ok(fixture)
    }

    pub fn reader(&self) -> Result<Reader, String> {
        let permit = Arc::clone(&self.readers)
            .try_acquire_owned()
            .map_err(|_| "incremental session read limit reached")?;
        Ok(Reader {
            root: Arc::clone(&self.root),
            seed: self.seed,
            _permit: permit,
        })
    }

    pub fn submit(
        &self,
        request: SaveRequest,
        pause: bool,
        fail: bool,
    ) -> Result<oneshot::Receiver<Result<SaveReceipt, String>>, String> {
        match self.seed {
            Seed::Load(_) => return Err("incremental load benchmark is read-only".into()),
            Seed::BulkUndo(_) => return Err("incremental bulk undo fixture is read-only".into()),
            _ => {}
        }
        let submitted = Instant::now();
        let mut state = self.gate.lock();
        if state.active || state.closing {
            return Err("incremental session save lane is busy or closing".into());
        }
        let (reply, receipt) = oneshot::channel();
        let job = Job {
            request,
            pause,
            fail,
            submitted,
            reply,
        };
        let jobs = self
            .jobs
            .as_ref()
            .ok_or("incremental session save lane is closed")?;
        jobs.try_send(job).map_err(message)?;
        state.active = true;
        Ok(receipt)
    }

    pub fn paused(&self) -> bool {
        self.gate.lock().paused
    }

    pub fn release(&self) -> Result<(), String> {
        let mut state = self.gate.lock();
        if !state.paused {
            return Err("no incremental session write is paused".into());
        }
        state.paused = false;
        self.gate.changed.notify_all();
        Ok(())
    }
}

impl Drop for IncrementalFixture {
    fn drop(&mut self) {
        {
            let mut state = self.gate.lock();
            state.closing = true;
            self.gate.changed.notify_all();
        }
        drop(self.jobs.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub struct Reader {
    root: Arc<ProjectRoot>,
    seed: Seed,
    _permit: OwnedSemaphorePermit,
}

impl Reader {
    pub fn catalog(&self, point: Option<i64>) -> Result<Catalog, String> {
        store::read_catalog(self.root.path(), point, store::item_count(self.seed))
    }

    pub fn body(&self, point: i64, item_id: &str) -> Result<Body, String> {
        if matches!(self.seed, Seed::Small | Seed::WritingPreview)
            && !matches!(
                item_id,
                crate::project_session::CHAPTER_ID
                    | crate::project_session::CHAPTER_SIX_ID
                    | crate::project_session::NOTE_ID
            )
        {
            return Err("item has no incremental fixture body".into());
        }
        store::read_body(self.root.path(), point, item_id)
    }

    pub fn load_body_raw(&self, point: i64, item_id: &str) -> Result<Vec<u8>, String> {
        if !matches!(self.seed, Seed::Load(_)) {
            return Err("raw body requires a load benchmark project".into());
        }
        if point <= 0 || item_id != CHAPTER_ID {
            return Err("raw load requires a positive point and the Chapter Five item".into());
        }
        let body = self.body(point, item_id)?;
        encode_load_body_raw(point, body)
    }

    pub fn benchmark_stats(&self) -> Result<BenchmarkStats, String> {
        if !matches!(self.seed, Seed::Save(_)) {
            return Err("incremental session benchmark mode is not enabled".into());
        }
        benchmark::stats(self.root.path())
    }

    pub fn verify_smoke(&self) -> Result<(), String> {
        let seeded_point = match self.seed {
            Seed::Small => 2,
            Seed::WritingPreview => return self.verify_writing_preview_smoke(),
            Seed::Save(size) => size.points(),
            Seed::Load(profile) => return self.verify_load_smoke(profile),
            Seed::BulkUndo(profile) => return bulk_undo::verify(self.root.path(), profile),
        };
        let previous = self.catalog(Some(seeded_point))?;
        let committed = self.catalog(Some(seeded_point + 1))?;
        if previous.parent != Some(seeded_point - 1)
            || committed.parent != Some(seeded_point)
            || committed.revision <= seeded_point
        {
            return Err("incremental session is missing committed history".into());
        }
        if matches!(self.seed, Seed::Save(_)) {
            let older = self.catalog(Some(1))?;
            let body = self.body(older.point, CHAPTER_ID)?;
            if older.parent.is_some()
                || body.version != 1
                || !body.text.contains(store::OLDER_DRAFT)
            {
                return Err("incremental benchmark is missing its older Chapter Five".into());
            }
        }
        Ok(())
    }

    fn verify_writing_preview_smoke(&self) -> Result<(), String> {
        let current = self.catalog(None)?;
        if (
            current.revision,
            current.saved_point,
            current.point,
            current.parent,
        ) != (4, 4, 4, Some(3))
        {
            return Err(
                "writing preview smoke expected saved edit B at revision and point 4".into(),
            );
        }
        let edit_a = self.catalog(Some(3))?;
        let seed = self.catalog(Some(2))?;
        if edit_a.parent != Some(2) || seed.parent != Some(1) {
            return Err(
                "writing preview smoke expected edit B to descend from edit A and the seed".into(),
            );
        }

        let mut expected_items = seed.items.clone();
        let chapter_index = expected_items
            .iter()
            .position(|item| item.id == CHAPTER_ID)
            .ok_or("writing preview seed has no Chapter Five catalog entry")?;
        for (catalog, prefix) in [(&seed, ""), (&edit_a, "A"), (&current, "BA")] {
            let point = catalog.point;
            expected_items[chapter_index].body_version = Some(point);
            if catalog.items != expected_items {
                return Err(format!(
                    "unexpected writing preview catalog at point {point}"
                ));
            }
            let body = self.body(point, CHAPTER_ID)?;
            verify_writing_preview_chapter(point, body.version, &body.text, prefix)?;
        }
        Ok(())
    }

    #[cfg(feature = "desktop-restart-trial")]
    pub fn verify_desktop_restart_smoke(&self) -> Result<(), String> {
        let mut connection = store::reader(self.root.path())?;
        let tx = connection.transaction().map_err(message)?;
        let head = store::head(&tx)?;
        if head != (3, 3) || store::parent(&tx, 3)? != Some(2) || store::parent(&tx, 2)? != Some(1)
        {
            return Err("desktop restart expected revision and point 3 with saved parent 2".into());
        }

        let (seed_version, seed_text) = store::body_at(&tx, 2, CHAPTER_ID)?;
        let expected_seed = store::writing_preview_blocks()?.to_string();
        if seed_version != 2 || seed_text != expected_seed {
            return Err("desktop restart seed Chapter Five at point 2 changed".into());
        }
        let (saved_version, saved_text) = store::body_at(&tx, 3, CHAPTER_ID)?;
        verify_writing_preview_chapter(3, saved_version, &saved_text, "A")?;
        store::verify_desktop_restart_refs(&tx)?;
        tx.commit().map_err(message)
    }

    fn verify_load_smoke(&self, profile: LoadBenchmarkProfile) -> Result<(), String> {
        let points = BenchmarkSize::Points61.points();
        let items = profile.item_count() as i64;
        let current = self.catalog(None)?;
        let older = self.catalog(Some(1))?;
        let stats = benchmark::stats(self.root.path())?;
        if (current.revision, current.point, current.parent) != (points, points, Some(points - 1))
            || (older.revision, older.saved_point, older.point, older.parent)
                != (points, points, 1, None)
            || (stats.points, stats.items, stats.references) != (points, items, points * items)
        {
            return Err("unexpected incremental load benchmark history or item count".into());
        }

        for (catalog, version, ending, other_ending) in [
            (
                &current,
                benchmark::ACTIVE_CHAPTER_VERSION,
                benchmark::CURRENT_ENDING,
                store::OLDER_DRAFT,
            ),
            (&older, 1, store::OLDER_DRAFT, benchmark::CURRENT_ENDING),
        ] {
            let chapter = catalog.items.iter().find(|item| item.id == CHAPTER_ID);
            let reference = chapter.and_then(|item| item.body_version);
            let body = self.body(catalog.point, CHAPTER_ID)?;
            if reference != Some(version)
                || body.version != version
                || !profile.chapter_byte_range().contains(&body.text.len())
                || !body.text.contains(ending)
                || body.text.contains(other_ending)
                || !body.text.contains("#research-1")
            {
                return Err(format!(
                    "unexpected Chapter Five body at incremental load benchmark point {} (version {}, {} bytes)",
                    catalog.point,
                    body.version,
                    body.text.len()
                ));
            }
        }
        Ok(())
    }
}

fn expected_writing_preview_chapter(prefix: &str) -> Result<Value, String> {
    let mut expected = store::writing_preview_blocks()?;
    if !prefix.is_empty() {
        let text = expected
            .pointer_mut("/0/content/0/text")
            .ok_or("writing preview sample has no opening heading text")?;
        let heading = text.as_str().ok_or("writing preview heading is not text")?;
        *text = Value::from(format!("{prefix}{heading}"));

        // The marker codec keeps the default peer attribute on the nested paragraph.
        let attrs = expected
            .pointer_mut("/1/content/0/attrs")
            .and_then(Value::as_object_mut)
            .ok_or("writing preview sample has no blockquote paragraph attributes")?;
        attrs.insert("peer".into(), Value::Bool(false));
    }
    Ok(expected)
}

fn verify_writing_preview_chapter(
    point: i64,
    version: i64,
    text: &str,
    prefix: &str,
) -> Result<(), String> {
    let expected = expected_writing_preview_chapter(prefix)?;
    let blocks: Value = serde_json::from_str(text).map_err(|cause| {
        format!("invalid writing preview Chapter Five JSON at point {point}: {cause}")
    })?;
    if version != point || blocks != expected {
        return Err(format!(
            "unexpected writing preview Chapter Five at point {point}"
        ));
    }
    Ok(())
}

fn encode_load_body_raw(point: i64, body: Body) -> Result<Vec<u8>, String> {
    if body.version <= 0 || body.text.len() > crate::store::MAX_PAYLOAD_BYTES {
        return Err("invalid raw load body version or byte length".into());
    }
    let mut bytes = Vec::with_capacity(24 + body.text.len());
    bytes.extend_from_slice(&(point as u64).to_le_bytes());
    bytes.extend_from_slice(&(body.version as u64).to_le_bytes());
    bytes.extend_from_slice(&body.read_ms.to_le_bytes());
    bytes.extend_from_slice(body.text.as_bytes());
    Ok(bytes)
}

fn write_jobs(store: &mut Store, jobs: mpsc::Receiver<Job>, gate: &Gate, timeout: Duration) {
    for job in jobs {
        let started = Instant::now();
        let mut pause_time = Duration::ZERO;
        let result = (|| {
            let (transaction, changes) = store.stage(job.request)?;
            let commit_guard = gate.before_commit(job.pause, job.fail, timeout, &mut pause_time)?;
            let commit_started = Instant::now();
            let committed = transaction.commit().map_err(message);
            let commit_ms = ms(commit_started.elapsed());
            drop(commit_guard);
            committed?;
            Ok(SaveReceipt {
                revision: changes.revision,
                point: changes.point,
                parent: changes.parent,
                write_ms: ms(started.elapsed().saturating_sub(pause_time)),
                commit_ms,
                pause_ms: ms(pause_time),
                native_ms: ms(job.submitted.elapsed()),
                body_writes: changes.body_writes,
                placement_writes: changes.placement_writes,
            })
        })();
        gate.lock().active = false;
        let _ = job.reply.send(result);
    }
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}

fn message(cause: impl std::fmt::Display) -> String {
    cause.to_string()
}

#[cfg(all(test, feature = "desktop-restart-trial"))]
#[test]
fn desktop_restart_verifies_the_saved_edit_and_rejects_a_saved_undo() {
    let folder = tempfile::tempdir().unwrap();
    let created = IncrementalFixture::create_desktop_restart(folder.path()).unwrap();
    let reader = created.reader().unwrap();
    assert!(reader.verify_desktop_restart_smoke().is_err());

    let edited = expected_writing_preview_chapter("A").unwrap().to_string();
    let save = SaveRequest {
        expected_revision: 2,
        expected_point: 2,
        action: Action::Append {
            chapter: Some(edited),
            note: None,
            move_to: None,
        },
    };
    created
        .submit(save, false, false)
        .unwrap()
        .blocking_recv()
        .unwrap()
        .unwrap();
    reader.verify_desktop_restart_smoke().unwrap();
    drop(reader);
    drop(created);

    let reopened = IncrementalFixture::reopen_desktop_restart(folder.path()).unwrap();
    let reader = reopened.reader().unwrap();
    reader.verify_desktop_restart_smoke().unwrap();
    let save_undo = SaveRequest {
        expected_revision: 3,
        expected_point: 3,
        action: Action::Select { point: 2 },
    };
    reopened
        .submit(save_undo, false, false)
        .unwrap()
        .blocking_recv()
        .unwrap()
        .unwrap();
    assert!(reader.verify_desktop_restart_smoke().is_err());
}

#[cfg(test)]
mod restart_tests;
#[cfg(test)]
mod tests;
