//! Controlled native diagnostics, not a desktop latency or throughput test.
use super::{
    priority::{Priority, Scan},
    *,
};
use std::sync::mpsc;

const WAIT: Duration = Duration::from_secs(30);

#[test]
#[ignore = "opt-in paired Git recording and held-read cleanup timings; run serially"]
fn paired_record_and_cancel() {
    for pair in 1..=4 {
        let first = pair % 2 == 0;
        for analysis in [first, !first] {
            let mode = if analysis { Mode::Original } else { Mode::Off };
            let (elapsed, during, reads, _) = trial(mode);
            println!(
                "pair={pair} analysis={analysis} record_us={} reads_completed_during_record={during} git_body_reads={reads}",
                elapsed.as_micros()
            );
        }
    }
    let elapsed = held_read_cleanup();
    println!("cancel_to_idle_us={} git_body_reads=1", elapsed.as_micros());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Off,
    Original,
    Current,
    Scheduling,
    StorageOnly,
    Combined,
}

#[test]
#[ignore = "opt-in recording and full scan comparison; run serially"]
fn compare_passes() {
    use Mode::*;
    let mut modes = [Off, Current, Scheduling, StorageOnly, Combined];
    for round in 1..=5 {
        for mode in modes {
            let (record, during, reads, scan) = trial(mode);
            println!("round={round} mode={mode:?} record_us={} scan_us={} reads_during={during} git_body_reads={reads}", record.as_micros(), scan.as_micros());
        }
        modes.rotate_left(2);
    }
}

fn trial(mode: Mode) -> (Duration, usize, usize, Duration) {
    let analysis = mode != Mode::Off;
    let scheduled = matches!(mode, Mode::Scheduling | Mode::Combined);
    let reuse = matches!(mode, Mode::StorageOnly | Mode::Combined);
    let priority = Priority::default();
    let gate = scheduled.then_some(&priority);
    let sample = Sample::create().unwrap();
    let mut run = Run::open(&sample);
    let loaded = run
        .invoke(json!({"op":"chapter","positionId":run.position().id,"chapterId":sample.initial}));
    let body = loaded["document"].as_str().unwrap();
    assert!(authored::body(body.as_bytes()).unwrap() == authored::generated("Chapter 42".into()));
    let before = sample.publication();
    let position = run.position().id.clone();
    let snapshot = analysis.then(|| run.capture("1", None, &[], None));
    assert_eq!(run.reads(), 0);

    // Prepare the same one-edit group outside the timer. Split the owner borrows so
    // only the reader thread touches the capture harness during the record.
    let mut fields = run.record_fields(EDIT_A);
    run.next += 1;
    fields["v"] = json!(1);
    fields["session"] = json!(run.writer.session);
    fields["operationId"] = json!(run.next.to_string());
    let raw = fields.to_string();
    let consumer = &mut run.consumer;
    let writer = &mut run.writer;
    let storage = &mut run.storage;
    let (elapsed, during, bytes, duration) = thread::scope(|scope| {
        let (ready, waiting) = mpsc::channel();
        let (start, go) = mpsc::channel();
        let (settled, finish) = mpsc::channel();
        let scan = snapshot.as_ref().map(|snapshot| {
            let ids = &sample.chapter_ids;
            scope.spawn(move || {
                let chapters = snapshot["chapters"].as_array().unwrap();
                assert_eq!(chapters.len(), 100);
                let mut completions = Vec::with_capacity(100);
                let start_time = Instant::now();
                let mut pass = Scan::new(snapshot, gate, reuse);
                // The original benchmark forces chapter 42 past settlement. New
                // trials let the scan finish naturally, even before the writer.
                for index in (0..100).filter(|&i| i != 41).chain([41]) {
                    if mode == Mode::Original && index == 41 {
                        finish.recv_timeout(WAIT).unwrap();
                    }
                    let id = chapters[index]["id"].as_str().unwrap();
                    assert!(id == ids[index]);
                    let request = (completions.len() + 2).to_string();
                    consumer.now = Instant::now();
                    let ticket = match pass.admit(consumer, &request, id).unwrap() {
                        Some(ticket) => ticket,
                        None => {
                            assert!(scheduled && index == 2);
                            finish.recv_timeout(WAIT).unwrap();
                            consumer.now = Instant::now();
                            pass.admit(consumer, &request, id).unwrap().unwrap()
                        }
                    };
                    if mode != Mode::Original && index == 1 {
                        ready.send(()).unwrap();
                        go.recv_timeout(WAIT).unwrap();
                    }
                    let result = pass.read(&ticket);
                    consumer.now = Instant::now();
                    let bytes = consumer
                        .owner
                        .deliver(ticket, result, consumer.now)
                        .unwrap();
                    let reply = fixture::parse(bytes);
                    assert!(
                        reply["result"][0]["runs"][0]["text"] == format!("Chapter {}", index + 1)
                    );
                    completions.push(Instant::now());
                    if mode == Mode::Original && index == 0 {
                        ready.send(()).unwrap();
                        go.recv_timeout(WAIT).unwrap();
                    }
                }
                pass.finish(consumer);
                (completions, start_time.elapsed())
            })
        });
        if scan.is_some() {
            waiting.recv_timeout(WAIT).unwrap();
        }
        let pending = gate.map(Priority::pending);
        if scan.is_some() {
            start.send(()).unwrap();
        }
        let begin = Instant::now();
        let request = decode(&raw).unwrap();
        let ticket = writer.admit(request, Instant::now()).unwrap();
        let outcome = thread::scope(|s| {
            s.spawn(|| storage.execute(&sample, &ticket))
                .join()
                .unwrap()
        });
        let bytes = writer.settle(ticket, outcome, Instant::now()).unwrap();
        let end = Instant::now();
        // No reader join or progress check on the writer's timed path.
        drop(pending);
        let mut during = 0;
        let mut duration = Duration::ZERO;
        if let Some(scan) = scan {
            // Unscheduled scans may have already returned and dropped the receiver.
            let _ = settled.send(());
            let (times, elapsed) = scan.join().unwrap();
            duration = elapsed;
            assert_eq!(times.len(), 100);
            assert!(times[0] <= begin);
            if scheduled || mode == Mode::Original {
                assert!(times[99] >= end);
            }
            during = times.iter().filter(|&&t| begin <= t && t < end).count();
            if scheduled {
                assert!(during <= 1);
            }
        }
        (end - begin, during, bytes, duration)
    });
    let reply = fixture::parse(bytes);
    let result = &reply["result"];
    assert!(result["positionId"] == run.position().id && position != run.position().id);
    assert!(result["revision"]["parent"] == sample.seed);
    assert!(result["revision"]["commit"] == run.position().commit);
    let opening = run.storage.opening.as_ref().unwrap();
    let active: Summary = opening.summary().unwrap();
    assert!(active.commit == run.position().commit && active.commit != sample.seed);
    assert!(active.published_commit.as_ref() == Some(&sample.seed));
    assert!(json!(active.chapters) == fields["chapters"]);
    let edited = opening.chapter(&sample.initial).unwrap();
    assert!(authored::body(edited.as_bytes()).unwrap() == authored::generated(EDIT_A.into()));
    let reads = run.reads();
    assert_eq!(reads, if analysis { 100 } else { 0 });
    assert!(run.consumer.owner.idle() && run.writer.busy.is_none());
    assert!(before == sample.publication());
    run.close();
    sample.cleanup().unwrap();
    (elapsed, during, reads, duration)
}

fn held_read_cleanup() -> Duration {
    let sample = Sample::create().unwrap();
    let mut run = Run::open(&sample);
    let before = sample.contents().unwrap();
    let snapshot = run.capture("1", None, &[], None);
    let consumer = &mut run.consumer;
    let read = consumer
        .read_chapter("2", handle(&snapshot), &sample.initial)
        .unwrap();
    let elapsed = thread::scope(|scope| {
        let (ready, waiting) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let pin = read.snapshot.clone();
        let id = &sample.initial;
        let worker = scope.spawn(move || {
            let result = pin.read(id);
            assert!(result.is_ok());
            ready.send(()).unwrap();
            held.recv_timeout(WAIT).unwrap();
            result
        });
        waiting.recv_timeout(WAIT).unwrap();
        let begin = Instant::now();
        consumer.now = begin;
        consumer.control("2", Control::Cancel).unwrap();
        consumer.dispose("1", handle(&snapshot));
        assert!(!consumer.owner.idle());
        release.send(()).unwrap();
        let result = worker.join().unwrap();
        let delivery = consumer.owner.deliver(read, result, Instant::now());
        assert!(matches!(delivery, Err(Code::Cancelled)));
        assert!(consumer.owner.idle());
        begin.elapsed()
    });
    assert_eq!(run.reads(), 1);
    assert!(before == sample.contents().unwrap());
    run.close();
    sample.cleanup().unwrap();
    elapsed
}
