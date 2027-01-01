//! Exercise real admission, workers and settlement without constructing a WebView.
use super::*;
use std::{path::PathBuf, thread};
use tauri::async_runtime::block_on;

struct Trial {
    host: Host,
    consumer: Consumer,
    editor: String,
    snapshot: String,
    pass: Value,
    record: InvokeBody,
}

impl Trial {
    fn new() -> Self {
        let (host, consumer, editor, open, first) = connected();
        let mut state = host.lock();
        let mut pass = consumer.request_pass(&mut state, true);
        let position = open["positionId"].as_str().unwrap();
        let data = consumer.claim(&mut state, &editor, &mut pass, position, (Some(0), None));
        let snapshot = data["snapshotId"].as_str().unwrap().to_owned();
        let sample = &state.count.as_ref().unwrap().sample;
        let document = first["document"]
            .as_str()
            .unwrap()
            .replace("Chapter 42", "Chapter 42 extra");
        let record = envelope(
            &editor,
            json!({"op":"record","operationId":"3","positionId":position,
            "baseCommit":sample.seed,"chapters":open["outline"]["chapters"],"retiredChapterIds":[],
            "edits":[{"id":sample.initial,"document":document}]}),
        );
        drop(state);
        Self {
            host,
            consumer,
            editor,
            snapshot,
            pass: pass.pass,
            record,
        }
    }

    fn dispatch(&self, index: usize, now: Instant) -> Result<Dispatch> {
        let mut state = self.host.lock();
        let sample = &state.count.as_ref().unwrap().sample;
        let op = Operation::Read {
            snapshot_id: self.snapshot.clone(),
            chapter_id: sample.chapter_ids[index].clone(),
        };
        state.dispatch(self.consumer.message(index + 2, op), now)
    }

    fn read(&self, index: usize, dispatch: Dispatch) {
        let (ticket, key, request) = match dispatch {
            Dispatch::Read(read, key, request) => (read, key, request),
            Dispatch::Paused(wait, key, request) => {
                (block_on(wait).unwrap().unwrap(), key, request)
            }
            Dispatch::Setup(..) => unreachable!(),
        };
        let bytes = block_on(run_read(&self.host, ticket, key, request)).unwrap();
        let body = fixture::parse(bytes);
        assert_eq!(
            body["result"][0]["runs"][0]["text"],
            format!("Chapter {}", index + 1)
        );
    }

    fn path(&self) -> PathBuf {
        let state = self.host.lock();
        let (_, _, snapshot) = state.owner.claimed("1", &self.snapshot).unwrap();
        snapshot.scratch_path().unwrap()
    }

    fn admit(&self) -> impl FnOnce() -> count::writer::Completion + Send + 'static {
        let mut state = self.host.lock();
        let runtime = state.count.as_mut().unwrap();
        let ticket = runtime.admit(&self.record, Instant::now()).unwrap();
        let sample = runtime.sample.clone();
        runtime.writer().unwrap().worker(sample, ticket)
    }

    fn dispose(&self) {
        let mut state = self.host.lock();
        self.consumer.control(
            &mut state,
            1,
            Operation::Dispose {
                snapshot_id: self.snapshot.clone(),
            },
        );
        assert!(state.owner.idle());
    }
}

fn removed(path: PathBuf) {
    let until = Instant::now() + Duration::from_secs(10);
    while path.try_exists().unwrap() {
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn writer_does_not_wait_for_admitted_read_and_resume_keeps_original_deadline() {
    let trial = Trial::new();
    let first = trial.dispatch(0, Instant::now()).unwrap();
    let worker = trial.admit();
    let done = thread::spawn(worker).join().unwrap();
    trial.read(0, first);
    let path = trial.path();
    let start = Instant::now();
    let Dispatch::Paused(mut wait, key, request) = trial.dispatch(41, start).unwrap() else {
        panic!()
    };
    assert_eq!(trial.dispatch(1, start).err(), Some(Code::LimitExceeded));
    assert!(matches!(
        wait.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    ));
    let mut state = trial.host.lock();
    assert_eq!(
        state
            .count
            .as_mut()
            .unwrap()
            .writer()
            .unwrap()
            .reads()
            .unwrap(),
        1
    );
    state
        .settle_writer(done, start + Duration::from_secs(29))
        .unwrap();
    let ticket = wait.try_recv().unwrap().unwrap();
    assert_eq!(ticket.until, start + Duration::from_secs(30));
    let result = ticket.snapshot.read(&ticket.chapter);
    let body = fixture::parse(result.as_ref().unwrap().clone());
    assert_eq!(body["result"][0]["runs"][0]["text"], "Chapter 42");
    assert_eq!(ticket.snapshot.scratch_path(), Some(path.clone()));
    assert_eq!(
        state.finish_read(
            ticket,
            &key,
            &request,
            result,
            start + Duration::from_secs(30)
        ),
        Err(Code::DeadlineExceeded)
    );
    assert!(!state.count.as_ref().unwrap().failed);
    drop(state);
    removed(path);
}

#[test]
fn cancellation_after_wake_prevents_io_and_releases_the_pass() {
    let trial = Trial::new();
    trial.read(0, trial.dispatch(0, Instant::now()).unwrap());
    let path = trial.path();
    let worker = trial.admit();
    let Dispatch::Paused(mut wait, key, request) = trial.dispatch(1, Instant::now()).unwrap()
    else {
        panic!()
    };
    let done = thread::spawn(worker).join().unwrap();
    let mut state = trial.host.lock();
    state.settle_writer(done, Instant::now()).unwrap();
    state
        .control(trial.consumer.message(3, Operation::Cancel), Instant::now())
        .unwrap();
    let ticket = wait.try_recv().unwrap().unwrap();
    drop(state);
    assert_eq!(
        block_on(run_read(&trial.host, ticket, key, request)),
        Err(Code::Cancelled)
    );
    removed(path);
    let mut state = trial.host.lock();
    assert_eq!(
        state
            .count
            .as_mut()
            .unwrap()
            .writer()
            .unwrap()
            .reads()
            .unwrap(),
        1
    );
    assert_eq!(
        trial
            .consumer
            .counter(
                &mut state,
                json!({"op":"complete","passId":trial.pass,"total":200})
            )
            .err(),
        Some(Code::InvalidInput)
    );
}

#[test]
fn disposal_during_an_outstanding_read_waits_for_worker_cleanup_not_delivery() {
    let trial = Trial::new();
    let Dispatch::Read(ticket, key, request) = trial.dispatch(0, Instant::now()).unwrap() else {
        panic!()
    };
    let body = ticket.snapshot.read(&ticket.chapter);
    assert!(body.is_ok());
    let path = trial.path();
    let mut state = trial.host.lock();
    let dispose = trial.consumer.message(
        1,
        Operation::Dispose {
            snapshot_id: trial.snapshot.clone(),
        },
    );
    assert_eq!(
        state.control(dispose, Instant::now()),
        Err(Code::Unavailable)
    );
    assert!(path.is_dir());
    assert!(!state.owner.idle());
    assert_eq!(
        state.finish_read(ticket, &key, &request, body, Instant::now()),
        Err(Code::Cancelled)
    );
    assert!(state.owner.idle());
    drop(state);
    removed(path);
}

#[test]
fn waiting_read_stops_without_running_or_delaying_the_writer() {
    use Code::*;
    enum Stop {
        Cancel,
        Expire,
        Dispose,
        Revoke,
        Close,
    }
    for stop in [
        Stop::Cancel,
        Stop::Expire,
        Stop::Dispose,
        Stop::Revoke,
        Stop::Close,
    ] {
        let trial = Trial::new();
        trial.read(0, trial.dispatch(0, Instant::now()).unwrap());
        let path = trial.path();
        let worker = trial.admit();
        let mut now = Instant::now();
        if matches!(stop, Stop::Expire) {
            now += Duration::from_secs(45);
        }
        let Dispatch::Paused(mut wait, ..) = trial.dispatch(1, now).unwrap() else {
            panic!()
        };
        let mut state = trial.host.lock();
        let expected = match stop {
            Stop::Cancel => {
                let mut wrong = trial.consumer.message(3, Operation::Cancel);
                wrong.credential = token().unwrap();
                assert!(state.control(wrong, now).is_err());
                assert!(state.paused.is_some());
                state
                    .control(trial.consumer.message(3, Operation::Cancel), now)
                    .unwrap();
                Cancelled
            }
            Stop::Expire => {
                let end = now + Duration::from_secs(16);
                state.owner.poll(end);
                state.progress(end);
                DeadlineExceeded
            }
            Stop::Dispose => {
                let dispose = trial.consumer.message(
                    1,
                    Operation::Dispose {
                        snapshot_id: trial.snapshot.clone(),
                    },
                );
                assert_eq!(state.control(dispose, now), Err(Unavailable));
                Cancelled
            }
            Stop::Revoke => {
                state.reader().unwrap().activation.revoke();
                state.owner.poll(now);
                state.progress(now);
                Revoked
            }
            Stop::Close => {
                let close = envelope(&trial.editor, json!({"op":"close","operationId":"4"}));
                state.count.as_mut().unwrap().admit(&close, now).unwrap();
                drop(state.retire());
                Revoked
            }
        };
        assert_eq!(wait.try_recv().unwrap().err(), Some(expected));
        assert!(state.paused.is_none());
        drop(state);
        removed(path);
        let done = thread::spawn(worker).join().unwrap();
        let mut state = trial.host.lock();
        let result = state.settle_writer(done, Instant::now());
        if matches!(stop, Stop::Close) {
            assert_eq!(result, Err(Revoked));
        } else {
            result.unwrap();
        }
        let runtime = state.count.as_mut().unwrap();
        assert_eq!(runtime.writer().unwrap().reads().unwrap(), 1);
        assert!(!runtime.writer().unwrap().is_busy());
        drop(state.retire());
        assert!(state.owner.idle());
    }
}

#[test]
#[ignore = "opt-in native admission and scan timings; run serially"]
fn compare_integrated_scans() {
    for pair in 1..=5 {
        let first = pair % 2 == 0;
        for scan in [first, !first] {
            let trial = Trial::new();
            let sample = trial.host.lock().count.as_ref().unwrap().sample.clone();
            let before = sample.publication();
            let start = Instant::now();
            let mut path = None;
            let admitted = scan.then(|| {
                trial.read(0, trial.dispatch(0, Instant::now()).unwrap());
                path = Some(trial.path());
                trial.dispatch(1, Instant::now()).unwrap()
            });
            let begin = Instant::now();
            let worker = trial.admit();
            let (record, elapsed, paused) = thread::scope(|scope| {
                let host = &trial.host;
                let writer = scope.spawn(move || {
                    let done = worker();
                    let bytes = host.lock().settle_writer(done, Instant::now()).unwrap();
                    (begin.elapsed(), bytes)
                });
                let mut paused = 0;
                if let Some(ticket) = admitted {
                    trial.read(1, ticket);
                    for index in 2..100 {
                        let next = trial.dispatch(index, Instant::now()).unwrap();
                        if matches!(next, Dispatch::Paused(..)) {
                            paused += 1;
                        }
                        trial.read(index, next);
                    }
                    assert_eq!(trial.path(), *path.as_ref().unwrap());
                    trial.dispose();
                }
                let elapsed = start.elapsed();
                let (record, bytes) = writer.join().unwrap();
                if !scan {
                    trial.dispose();
                }
                let reply = fixture::parse(bytes);
                assert_eq!(reply["result"]["revision"]["parent"], sample.seed);
                assert_ne!(reply["result"]["revision"]["commit"], sample.seed);
                (record, elapsed, paused)
            });
            let mut state = trial.host.lock();
            let runtime = state.count.as_mut().unwrap();
            assert!(!runtime.failed);
            let reads = runtime.writer().unwrap().reads().unwrap();
            assert_eq!(reads, if scan { 100 } else { 0 });
            drop(state);
            if let Some(path) = path {
                removed(path);
            }
            drop(trial);
            let reopened = sample.open().unwrap();
            assert!(reopened
                .chapter(&sample.initial)
                .unwrap()
                .contains("Chapter 42 extra"));
            drop(reopened);
            assert!(sample.publication() == before);
            let deadline = Instant::now() + Duration::from_secs(10);
            while Arc::strong_count(&sample) > 1 {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(5));
            }
            Arc::into_inner(sample).unwrap().cleanup().unwrap();
            let scan_us = if scan { elapsed.as_micros() } else { 0 };
            println!("pair={pair} scan={scan} record_us={} scan_us={scan_us} paused={paused} reads={reads}",record.as_micros());
        }
    }
}
