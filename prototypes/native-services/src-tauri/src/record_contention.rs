//! Opt-in storage diagnostics. Only the fixture's test build includes this module.
use super::{
    disk, format, pinned, write_profile, ChapterEdit, Dir, ObjectType, Oid, Scratch, DOCUMENT_LIMIT,
};
use crate::local_project::Sample;
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(30);
type Phases = Vec<(&'static str, Duration)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Load {
    Parked,
    Cpu,
    Source,
    Setup,
    Fresh,
    FreshDisposable,
    Reused,
    ReusedDisposable,
    OneRead,
}

fn document(text: &str) -> String {
    serde_json::json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":text}]}]}).to_string()
}

struct Reader {
    pin: pinned::Pin,
    objects: Dir,
    expected: Vec<Vec<u8>>,
}

impl Reader {
    fn step(&self, load: Load, scratch: Option<&Scratch>, index: usize) {
        let id = &self.pin.outline[index].id;
        let oid = self.pin.chapters[id];
        let expected = &self.expected[index];
        match load {
            Load::Parked => unreachable!(),
            Load::Cpu => format::validate_document(std::hint::black_box(expected)).unwrap(),
            Load::Source => {
                // Read the generated loose object through the same guarded directory API.
                // These bytes are not decoded or used as a chapter.
                let name = oid.to_string();
                let (prefix, file) = name.split_at(2);
                let bucket = disk::directory(&self.objects, prefix).unwrap();
                let compressed = disk::read(&bucket, file, DOCUMENT_LIMIT).unwrap();
                assert!(!compressed.is_empty());
            }
            Load::Setup => drop(Scratch::new().unwrap()),
            Load::Fresh | Load::OneRead => {
                let text = self.pin.chapter(id).unwrap();
                assert!(text.as_bytes() == expected);
            }
            Load::FreshDisposable | Load::Reused | Load::ReusedDisposable => {
                let fresh;
                let scratch = match scratch {
                    Some(shared) => shared,
                    None => {
                        fresh = Scratch::new().unwrap();
                        &fresh
                    }
                };
                // Only the private read copy differs. Never change the writer or project files.
                let reader = if load == Load::Reused {
                    scratch.reader()
                } else {
                    scratch.prior_snapshot_reader()
                };
                let bytes = reader
                    .read(&self.objects, oid, ObjectType::Blob, DOCUMENT_LIMIT)
                    .unwrap();
                format::validate_document(&bytes).unwrap();
                let text = String::from_utf8(bytes).unwrap();
                assert!(text.as_bytes() == expected);
            }
        }
    }

    fn scan(
        &self,
        load: Load,
        scratch: Option<&Scratch>,
        stop: Receiver<()>,
    ) -> (usize, Duration, Phases) {
        let start = Instant::now();
        let (steps, phases) = write_profile::collect(|| {
            let _details = write_profile::PriorDetails::enter();
            let mut steps = 0;
            loop {
                // Model writer priority at chapter boundaries. OneRead allows a
                // single concurrent read, not an interrupt inside a filesystem call.
                if load == Load::Parked || (load == Load::OneRead && steps == 1) {
                    stop.recv_timeout(WAIT).unwrap();
                    break;
                }
                match stop.try_recv() {
                    Ok(()) => break,
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => panic!("writer stopped"),
                }
                assert!(start.elapsed() < WAIT);
                self.step(load, scratch, (steps + 1) % self.expected.len());
                steps += 1;
            }
            steps
        });
        (steps, start.elapsed(), phases)
    }
}

fn micros(phases: &Phases, label: &str) -> u128 {
    phases
        .iter()
        .filter(|(name, _)| *name == label)
        .map(|(_, d)| *d)
        .sum::<Duration>()
        .as_micros()
}

fn trial(round: usize, load: Load) {
    let sample = Sample::create().unwrap();
    let mut opening = sample.open().unwrap();
    let seed = Oid::from_str(&sample.seed).unwrap();
    let pin = opening.project.pin(&opening.objects, seed).unwrap();
    let expected = pin
        .outline
        .iter()
        .map(|chapter| format::encode_document(document(&chapter.title).as_bytes()).unwrap())
        .collect();
    let reader = Reader {
        pin,
        expected,
        objects: opening.project.objects.try_clone().unwrap(),
    };
    let chapters = reader.pin.outline.clone();
    let edits = vec![ChapterEdit {
        id: sample.initial.clone(),
        document: document("Chapter 42 extra"),
    }];
    let base = sample.seed.clone();
    let before = sample.publication();
    let (elapsed, phases, (steps, scan, details)) = thread::scope(|scope| {
        let (ready, waiting) = mpsc::channel();
        let (start, go) = mpsc::channel();
        let (stop, settled) = mpsc::channel();
        let worker = scope.spawn(move || {
            let scratch = matches!(load, Load::Reused | Load::ReusedDisposable)
                .then(|| Scratch::new().unwrap());
            reader.step(Load::Fresh, None, 0);
            ready.send(()).unwrap();
            go.recv_timeout(WAIT).unwrap();
            let measured = reader.scan(load, scratch.as_ref(), settled);
            // No new chapter starts in the priority case until recording is done.
            // The same pin must still return chapter 42 from the original revision.
            reader.step(Load::Fresh, None, 41);
            measured
        });
        waiting.recv_timeout(WAIT).unwrap();
        start.send(()).unwrap();
        let begin = Instant::now();
        let (record, phases) =
            write_profile::collect(|| opening.project.record_history(base, chapters, edits, &[]));
        let elapsed = begin.elapsed();
        stop.send(()).unwrap();
        let revision = serde_json::to_value(record.unwrap()).unwrap();
        let active = opening.project.history_summary();
        assert!(revision["parent"] == sample.seed && revision["commit"] == active.commit);
        assert_ne!(active.commit, sample.seed);
        assert_eq!(active.published_commit.as_ref(), Some(&sample.seed));
        (elapsed, phases, worker.join().unwrap())
    });
    assert_eq!(phases.len(), 4);
    if load == Load::Parked {
        assert_eq!(steps, 0);
    } else {
        assert!(steps > 0, "reader never started");
    }
    if load == Load::OneRead {
        assert_eq!(steps, 1);
    }
    let actual = opening.chapter(&sample.initial).unwrap();
    let bytes = format::encode_document(document("Chapter 42 extra").as_bytes()).unwrap();
    assert!(actual.as_bytes() == bytes);
    assert!(sample.publication() == before);
    drop(opening);
    sample.cleanup().unwrap();
    println!("round={round} load={load:?} record_us={} prepare_us={} layout_us={} store_us={} retain_us={} steps={steps} reader_us={} copy_sync_us={} source_us={} odb_open_us={} header_us={} object_us={}",
        elapsed.as_micros(), micros(&phases, "prepare_recorded_catalog_and_bodies"),
        micros(&phases, "open_layout_and_check_main"), micros(&phases, "store_recorded_blobs_and_commit"),
        micros(&phases, "retain_history_revision"), scan.as_micros(),
        micros(&details, "prior_detail_sync_scratch_object"), micros(&details, "prior_detail_read_source_loose_object"),
        micros(&details, "prior_detail_open_scratch_repo_and_odb"), micros(&details, "prior_detail_read_object_header"),
        micros(&details, "prior_detail_read_object"));
}

#[test]
#[ignore = "opt-in Git reader contention diagnostics; run serially"]
fn compare_reader_loads() {
    use Load::*;
    let mut loads = [
        Parked,
        Cpu,
        Source,
        Setup,
        Fresh,
        FreshDisposable,
        Reused,
        ReusedDisposable,
        OneRead,
    ];
    for round in 1..=4 {
        for load in loads {
            trial(round, load);
        }
        if round == 2 {
            loads.rotate_left(4);
        } else {
            loads.reverse();
        }
    }
}
