mod benchmark;
mod store;

use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tempfile::TempDir;
use tokio::sync::{oneshot, OwnedSemaphorePermit, Semaphore};

pub use benchmark::{BenchmarkSize, BenchmarkStats};
use store::Store;
pub use store::{Body, Catalog};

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

pub struct IncrementalFixture {
    jobs: Option<mpsc::SyncSender<Job>>,
    worker: Option<JoinHandle<()>>,
    gate: Arc<Gate>,
    root: Arc<TempDir>,
    readers: Arc<Semaphore>,
    benchmark: Option<BenchmarkSize>,
}

impl IncrementalFixture {
    pub fn start() -> Result<Self, String> {
        Self::start_seeded(None, PAUSE_TIMEOUT)
    }

    pub fn start_benchmark(size: BenchmarkSize) -> Result<Self, String> {
        Self::start_seeded(Some(size), PAUSE_TIMEOUT)
    }

    fn start_seeded(benchmark: Option<BenchmarkSize>, timeout: Duration) -> Result<Self, String> {
        let root = tempfile::Builder::new()
            .prefix("wide-incremental-session-")
            .tempdir()
            .map_err(message)?;
        let root = Arc::new(root);
        let worker_root = Arc::clone(&root);
        let gate = Arc::new(Gate::default());
        let worker_gate = Arc::clone(&gate);
        let (jobs, receiver) = mpsc::sync_channel(1);
        let (ready, startup) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("incremental-session-sqlite".into())
            .spawn(move || match Store::seed(worker_root.path(), benchmark) {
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
            benchmark,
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
            benchmark: self.benchmark,
            _permit: permit,
        })
    }

    pub fn submit(
        &self,
        request: SaveRequest,
        pause: bool,
        fail: bool,
    ) -> Result<oneshot::Receiver<Result<SaveReceipt, String>>, String> {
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
    root: Arc<TempDir>,
    benchmark: Option<BenchmarkSize>,
    _permit: OwnedSemaphorePermit,
}

impl Reader {
    pub fn catalog(&self, point: Option<i64>) -> Result<Catalog, String> {
        store::read_catalog(self.root.path(), point, store::item_count(self.benchmark))
    }

    pub fn body(&self, point: i64, item_id: &str) -> Result<Body, String> {
        if self.benchmark.is_none()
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

    pub fn benchmark_stats(&self) -> Result<BenchmarkStats, String> {
        if self.benchmark.is_none() {
            return Err("incremental session benchmark mode is not enabled".into());
        }
        benchmark::stats(self.root.path())
    }

    pub fn verify_smoke(&self) -> Result<(), String> {
        let seeded_point = self.benchmark.map_or(2, BenchmarkSize::points);
        let previous = self.catalog(Some(seeded_point))?;
        let committed = self.catalog(Some(seeded_point + 1))?;
        if previous.parent != Some(seeded_point - 1)
            || committed.parent != Some(seeded_point)
            || committed.revision <= seeded_point
        {
            return Err("incremental session is missing committed history".into());
        }
        if self.benchmark.is_some() {
            let older = self.catalog(Some(1))?;
            let body = self.body(older.point, crate::project_session::CHAPTER_ID)?;
            if older.parent.is_some()
                || body.version != 1
                || !body.text.contains(store::OLDER_DRAFT)
            {
                return Err("incremental benchmark is missing its older Chapter Five".into());
            }
        }
        Ok(())
    }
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

#[cfg(test)]
mod tests;
