use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::json;
use tempfile::TempDir;
use tokio::sync::oneshot;

use crate::project_session;
use crate::store::{Catalog, Item, Payload, Reference, SaveRequest, Store};

const DOCUMENT_FORMAT: &str = "application/vnd.wide.prosemirror+json";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveReceipt {
    pub revision: u64,
    pub write_ms: f64,
}

struct Job {
    request: SaveRequest,
    pause: bool,
    fail: bool,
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
        self.state.lock().expect("fixture gate poisoned")
    }

    fn before_commit(&self, pause: bool, fail: bool) -> Result<(), String> {
        let mut state = self.lock();
        if pause && !state.closing {
            state.paused = true;
            while state.paused && !state.closing {
                state = self.changed.wait(state).expect("fixture gate poisoned");
            }
        }
        if state.closing {
            return Err("fixture closed before commit".into());
        }
        if fail {
            return Err("injected pre-commit failure".into());
        }
        Ok(())
    }
}

pub struct Fixture {
    jobs: Option<mpsc::SyncSender<Job>>,
    worker: Option<JoinHandle<()>>,
    gate: Arc<Gate>,
    root: Arc<TempDir>,
    project_session: bool,
}

impl Fixture {
    pub fn start() -> Result<Self, String> {
        Self::start_mode(None)
    }

    pub fn start_project_session() -> Result<Self, String> {
        Self::start_mode(Some(project_session::seed()))
    }

    pub fn start_project_session_paste() -> Result<Self, String> {
        Self::start_mode(Some(project_session::paste_seed()))
    }

    fn start_mode(project_seed: Option<SaveRequest>) -> Result<Self, String> {
        let project_session = project_seed.is_some();
        let root = tempfile::Builder::new()
            .prefix("wide-save-reopen-")
            .tempdir()
            .map_err(|cause| cause.to_string())?;
        let root = Arc::new(root);
        let worker_root = Arc::clone(&root);
        let gate = Arc::new(Gate::default());
        let worker_gate = Arc::clone(&gate);
        let (jobs, receiver) = mpsc::sync_channel(1);
        let (ready, startup) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("save-reopen-sqlite".into())
            .spawn(move || {
                let result = open_seeded(&worker_root, project_seed.unwrap_or_else(sample));
                let mut store = match result {
                    Ok(store) => store,
                    Err(cause) => {
                        let _ = ready.send(Err(cause));
                        return;
                    }
                };
                if ready.send(Ok(())).is_ok() {
                    write_jobs(&mut store, receiver, &worker_gate, project_session);
                }
            })
            .map_err(|cause| cause.to_string())?;
        let fixture = Self {
            jobs: Some(jobs),
            worker: Some(worker),
            gate,
            root,
            project_session,
        };
        startup.recv().map_err(|cause| cause.to_string())??;
        Ok(fixture)
    }

    pub fn project(&self) -> Arc<TempDir> {
        Arc::clone(&self.root)
    }

    pub fn project_session_root(&self) -> Result<Arc<TempDir>, String> {
        if !self.project_session {
            return Err("project session mode is not enabled".into());
        }
        Ok(self.project())
    }

    pub fn submit(
        &self,
        request: SaveRequest,
        pause: bool,
        fail: bool,
    ) -> Result<oneshot::Receiver<Result<SaveReceipt, String>>, String> {
        let mut state = self.gate.lock();
        if state.active || state.closing {
            return Err("native save lane is busy or closing".into());
        }
        let (reply, receipt) = oneshot::channel();
        let job = Job {
            request,
            pause,
            fail,
            reply,
        };
        let jobs = self.jobs.as_ref().ok_or("fixture save lane is closed")?;
        jobs.try_send(job).map_err(|cause| cause.to_string())?;
        state.active = true;
        Ok(receipt)
    }

    pub fn paused(&self) -> bool {
        self.gate.lock().paused
    }

    pub fn release(&self) -> Result<(), String> {
        let mut state = self.gate.lock();
        if !state.paused {
            return Err("no native write is paused".into());
        }
        state.paused = false;
        self.gate.changed.notify_all();
        Ok(())
    }
}

impl Drop for Fixture {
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

fn write_jobs(store: &mut Store, jobs: mpsc::Receiver<Job>, gate: &Gate, project_session: bool) {
    for job in jobs {
        let started = Instant::now();
        let mut pause_time = Duration::ZERO;
        let result = validate_save(&job.request, project_session).and_then(|()| {
            store.save_with_hook(job.request, || {
                let hook_started = Instant::now();
                let result = gate.before_commit(job.pause, job.fail);
                if job.pause {
                    pause_time = hook_started.elapsed();
                }
                result
            })
        });
        let write_time = started.elapsed().saturating_sub(pause_time);
        let result = result.map(|revision| SaveReceipt {
            revision,
            write_ms: write_time.as_secs_f64() * 1_000.0,
        });
        gate.lock().active = false;
        let _ = job.reply.send(result);
    }
}

fn validate_save(request: &SaveRequest, project_session: bool) -> Result<(), String> {
    if project_session {
        let has_note = project_session::validate_catalog(&request.catalog)?;
        project_session::validate_payloads(&request.payloads, has_note)?;
    } else if request.history.is_some() {
        return Err("history requires project session mode".into());
    }
    Ok(())
}

fn open_seeded(root: &TempDir, seed: SaveRequest) -> Result<Store, String> {
    let mut store = Store::open(root.path())?;
    store.save(seed)?;
    Ok(store)
}

fn item(id: &str, parent: Option<&str>, position: u32, title: &str, format: Option<&str>) -> Item {
    Item {
        id: id.into(),
        parent_id: parent.map(str::to_owned),
        position,
        title: title.into(),
        format: format.map(str::to_owned),
        format_version: format.map(|_| 1),
    }
}

fn reference(source: &str, target: &str) -> Reference {
    Reference {
        source_id: source.into(),
        target_id: target.into(),
    }
}

fn payload(id: &str, bytes: impl Into<Vec<u8>>) -> Payload {
    Payload {
        id: id.into(),
        bytes: bytes.into(),
    }
}

fn scene(text: &str) -> String {
    json!({"type":"doc", "content":[{
        "type":"paragraph", "content":[{"type":"text", "text":text}]
    }]})
    .to_string()
}

fn sample() -> SaveRequest {
    let chapter = json!({
        "type":"doc", "content":[
            {"type":"paragraph", "content":[
                {"type":"text", "text":"The harbor at dawn", "marks":[{"type":"strong"}]},
                {"type":"text", "text":". This chapter has an introduction and two scenes."}
            ]},
            {"type":"page_break"},
            {"type":"paragraph", "content":[{"type":"text", "text":"After the explicit page break."}]}
        ]
    });
    let map = br#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="60"><path d="M0 0L70 20L40 60Z" fill="teal"/></svg>"#;
    SaveRequest {
        expected_revision: 0,
        catalog: Catalog {
            revision: 1,
            items: vec![
                item("work-a", None, 0, "Book One", None),
                item("work-b", None, 1, "Book Two", None),
                item(
                    "chapter",
                    Some("work-a"),
                    0,
                    "Chapter One",
                    Some(DOCUMENT_FORMAT),
                ),
                item(
                    "scene-1",
                    Some("chapter"),
                    0,
                    "Scene One",
                    Some(DOCUMENT_FORMAT),
                ),
                item(
                    "scene-2",
                    Some("chapter"),
                    1,
                    "Scene Two",
                    Some(DOCUMENT_FORMAT),
                ),
                item("map", None, 2, "Shared map", Some("image/svg+xml")),
                item(
                    "unknown",
                    None,
                    3,
                    "Unknown timeline",
                    Some("application/x-fixture-timeline"),
                ),
            ],
            references: vec![reference("chapter", "map"), reference("scene-1", "map")],
        },
        payloads: vec![
            payload("chapter", chapter.to_string()),
            payload("scene-1", scene("The first scene begins at the dock.")),
            payload("scene-2", scene("The second scene follows the boat.")),
            payload("map", map.as_slice()),
            payload("unknown", [0, 255, b'T', b'L', 128]),
        ],
        history: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{read_catalog, read_payload, read_project_snapshot};

    fn snapshot(catalog: &Catalog, revision: u64) -> SaveRequest {
        let mut next = catalog.clone();
        next.revision = revision;
        SaveRequest {
            expected_revision: catalog.revision,
            catalog: next,
            payloads: vec![],
            history: None,
        }
    }

    fn wait_for_pause(fixture: &Fixture) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !fixture.paused() {
            assert!(Instant::now() < deadline, "native write never paused");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn paused_writer_allows_fresh_reads_and_refuses_overlapping_native_requests() {
        let fixture = Fixture::start().unwrap();
        let project = fixture.project();
        let initial = read_catalog(project.path()).unwrap();
        let unfamiliar = read_payload(project.path(), "unknown").unwrap();
        let mut request = snapshot(&initial, 2);
        request.catalog.items[2].title = "Captured title".into();
        let completed = fixture.submit(request, true, false).unwrap();
        wait_for_pause(&fixture);
        assert_eq!(read_catalog(project.path()).unwrap(), initial);
        assert!(fixture.submit(snapshot(&initial, 3), false, false).is_err());
        fixture.release().unwrap();
        assert_eq!(completed.blocking_recv().unwrap().unwrap().revision, 2);
        let next = read_catalog(project.path()).unwrap();
        assert_eq!(next.items[2].title, "Captured title");
        assert_eq!(read_payload(project.path(), "unknown").unwrap(), unfamiliar);
        let failed = fixture.submit(snapshot(&next, 3), false, true).unwrap();
        assert!(failed
            .blocking_recv()
            .unwrap()
            .unwrap_err()
            .contains("injected"));
        assert_eq!(read_catalog(project.path()).unwrap(), next);
    }

    #[test]
    fn regular_fixture_rejects_history() {
        let fixture = Fixture::start().unwrap();
        assert!(fixture.project_session_root().is_err());
        let root = fixture.project();
        let initial = read_catalog(root.path()).unwrap();
        let mut request = snapshot(&initial, 2);
        request.history = Some("opaque history".into());
        let receipt = fixture.submit(request, false, false).unwrap();
        assert_eq!(
            receipt.blocking_recv().unwrap().unwrap_err(),
            "history requires project session mode"
        );
        assert_eq!(read_catalog(root.path()).unwrap(), initial);
    }

    #[test]
    fn project_session_reopens_rollback_commit_and_deletion() {
        let fixture = Fixture::start_project_session().unwrap();
        let root = fixture.project_session_root().unwrap();
        let initial = read_project_snapshot(root.path()).unwrap();
        assert_eq!(initial.catalog, project_session::seed().catalog);
        assert_eq!(initial.payloads, project_session::seed().payloads);
        assert_eq!(initial.history, None);

        let mut next = project_session::with_note();
        next.history = Some("opaque history".into());
        let mut invalid = next.clone();
        invalid.catalog.references.clear();
        let rejected = fixture.submit(invalid, false, false).unwrap();
        assert!(rejected
            .blocking_recv()
            .unwrap()
            .unwrap_err()
            .contains("reference"));

        let pending = fixture.submit(next.clone(), true, true).unwrap();
        wait_for_pause(&fixture);
        assert_eq!(read_project_snapshot(root.path()).unwrap(), initial);
        fixture.release().unwrap();
        assert_eq!(
            pending.blocking_recv().unwrap().unwrap_err(),
            "injected pre-commit failure"
        );
        assert_eq!(read_project_snapshot(root.path()).unwrap(), initial);

        let pending = fixture.submit(next.clone(), true, false).unwrap();
        wait_for_pause(&fixture);
        assert_eq!(read_project_snapshot(root.path()).unwrap(), initial);
        fixture.release().unwrap();
        assert_eq!(
            pending.blocking_recv().unwrap().unwrap().revision,
            next.catalog.revision
        );
        let committed = read_project_snapshot(root.path()).unwrap();
        assert_eq!(committed.catalog, next.catalog);
        assert_eq!(committed.payloads, next.payloads);
        assert_eq!(committed.history, next.history);
        project_session::verify_smoke(root.path()).unwrap();

        let mut deletion = project_session::seed();
        deletion.expected_revision = committed.catalog.revision;
        deletion.catalog.revision = committed.catalog.revision + 1;
        let pending = fixture.submit(deletion.clone(), false, false).unwrap();
        assert!(pending
            .blocking_recv()
            .unwrap()
            .unwrap_err()
            .contains("omitted existing history"));
        assert_eq!(read_project_snapshot(root.path()).unwrap(), committed);

        deletion.history = Some("opaque history with note removal".into());
        let pending = fixture.submit(deletion.clone(), false, false).unwrap();
        assert_eq!(
            pending.blocking_recv().unwrap().unwrap().revision,
            deletion.catalog.revision
        );
        let reopened = read_project_snapshot(root.path()).unwrap();
        assert_eq!(reopened.catalog, deletion.catalog);
        assert_eq!(reopened.payloads, deletion.payloads);
        assert_eq!(reopened.history, deletion.history);
        assert!(read_payload(root.path(), project_session::NOTE_ID).is_err());
        assert!(project_session::verify_smoke(root.path()).is_err());
    }

    #[test]
    fn closing_a_paused_fixture_cancels_and_releases_its_writer() {
        let fixture = Fixture::start().unwrap();
        let project = fixture.project();
        let initial = read_catalog(project.path()).unwrap();
        let pending = fixture.submit(snapshot(&initial, 2), true, false).unwrap();
        wait_for_pause(&fixture);
        drop(fixture);
        assert!(pending.blocking_recv().unwrap().is_err());
        assert_eq!(read_catalog(project.path()).unwrap(), initial);
        assert!(Store::open(project.path()).is_ok());
    }
}
