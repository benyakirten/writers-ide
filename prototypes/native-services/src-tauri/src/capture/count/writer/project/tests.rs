use super::*;
use crate::plugin_native::{
    capture::{tests::Harness, wire::Operation as Control},
    fixture,
};
use serde_json::{json, Value};
use std::thread;

mod measurements;
mod priority;

#[test]
fn close_revokes_immediately_but_releases_only_after_worker_settlement() {
    let sample = Arc::new(Sample::create().unwrap());
    let session = token().unwrap();
    let mut owner = ProjectWriter::new(session.clone(), &sample);
    let request = |id: &str, op: &str| {
        let fields = json!({"v":1,"session":session,"operationId":id,"op":op});
        decode(&fields.to_string()).unwrap()
    };
    let now = Instant::now();
    let open = owner.admit(request("1", "open"), now).unwrap();
    let work = owner.worker(sample.clone(), open);
    let done = thread::spawn(work).join().unwrap();
    let reply = fixture::parse(owner.settle(done, Instant::now()).unwrap());
    let position = reply["result"]["positionId"].as_str().unwrap();
    owner.baseline(&session, position).unwrap();
    let storage = owner.storage.clone();
    let locked = storage.lock().unwrap();
    assert!(matches!(
        owner.baseline(&session, position),
        Err(Code::Unavailable)
    ));
    drop(locked);

    let fields = json!({"v":1,"session":session,"operationId":"2","op":"chapter",
        "positionId":position,"chapterId":sample.initial});
    let chapter = decode(&fields.to_string()).unwrap();
    assert_eq!(chapter.chapter_id(), Some(sample.initial.as_str()));
    let chapter = owner.admit(chapter, Instant::now()).unwrap();
    let work = owner.worker(sample.clone(), chapter);
    let close = owner.admit(request("3", "close"), Instant::now()).unwrap();
    assert!(owner.is_closed() && owner.is_busy());
    assert!(owner.baseline(&session, position).is_err());
    let done = thread::spawn(work).join().unwrap();
    assert_eq!(owner.settle(done, Instant::now()), Err(Code::Revoked));
    assert!(!owner.is_busy());
    assert!(sample.open().is_err());
    let done = thread::spawn(owner.worker(sample.clone(), close))
        .join()
        .unwrap();
    assert_eq!(
        fixture::parse(owner.settle(done, Instant::now()).unwrap())["result"],
        Value::Null
    );
    drop(sample.open().unwrap());
    Arc::into_inner(sample).unwrap().cleanup().unwrap();
}

#[test]
fn scripted_history_rejects_a_sibling_record_and_undo_to_seed() {
    let sample = Sample::create().unwrap();
    let mut run = Run::open(&sample);
    run.record("Chapter 42 extra");
    let mut recorded = History::default();
    recorded.records.push(run.position().commit.clone());
    let request = run.admit(run.record_fields("Chapter 42 extra again"));
    let outcome = run.storage.execute(&sample, &request);
    let mut done = Completion { request, outcome };
    let Ok(Outcome::Record(revision)) = &mut done.outcome else {
        panic!()
    };
    let parent = revision.parent.replace(sample.seed.clone());
    assert!(!done.verify_history(&sample, &mut recorded, 2));
    let Ok(Outcome::Record(revision)) = &mut done.outcome else {
        panic!()
    };
    revision.parent = parent;
    assert!(done.verify_history(&sample, &mut recorded, 2));
    run.writer
        .settle(done.request, done.outcome, Instant::now())
        .unwrap();

    let request = run.admit(json!({"op":"move","baseCommit":run.position().commit,
        "positionId":run.position().id,"direction":{"kind":"undo"},"loaded":[sample.initial]}));
    let outcome = run.storage.execute(&sample, &request);
    let mut done = Completion { request, outcome };
    assert!(done.verify_history(&sample, &mut recorded, 3));
    assert!(!done.verify_history(&sample, &mut recorded, 4));
    let Ok(Outcome::Move(Some(visit))) = &mut done.outcome else {
        panic!()
    };
    visit.current.commit = sample.seed.clone();
    assert!(!done.verify_history(&sample, &mut recorded, 3));
    drop(run);
    sample.cleanup().unwrap();
}

#[test]
fn zero_read_claims_check_actual_titles_order_ids_and_absence_of_overlays() {
    let sample = Sample::create().unwrap();
    let mut run = Run::open(&sample);
    let history = History::default();
    let mut chapters = run.position().chapters.clone();
    chapters[41].title = "Revised chapter".into();
    run.invoke(
        json!({"op":"record","baseCommit":sample.seed,"positionId":run.position().id,
        "chapters":chapters,"edits":[],"retiredChapterIds":[]}),
    );
    let mut wrong_title = chapters.clone();
    wrong_title[99].title = "Changed elsewhere".into();
    let mut wrong_order = chapters.clone();
    wrong_order.swap(1, 2);
    let mut wrong_id = chapters.clone();
    wrong_id[0].id = token().unwrap();
    let replacement = wrong_id[0].id.clone();
    for (request, outline, edits, matches) in [
        ("1", None, vec![], true),
        ("2", Some(json!(chapters)), vec![], true),
        ("3", Some(json!(wrong_title)), vec![], false),
        ("4", Some(json!(wrong_order)), vec![], false),
        (
            "5",
            Some(json!(wrong_id)),
            vec![(replacement.as_str(), document("Chapter 1"))],
            false,
        ),
        (
            "6",
            None,
            vec![(sample.initial.as_str(), document("Chapter 42"))],
            true,
        ),
    ] {
        let snapshot = run.capture(request, Some(5), &edits, outline);
        let (_, _, claimed) = run
            .consumer
            .owner
            .claimed(request, handle(&snapshot))
            .unwrap();
        let actual = claimed.git_outline().unwrap();
        assert_eq!(history.matches_outline(&sample, 5, actual), matches);
        assert_eq!(claimed.matches_overlay(None), request == "1");
        run.consumer.dispose(request, handle(&snapshot));
    }
    assert_eq!(run.reads(), 0);
    assert!(run.consumer.owner.idle());
    run.close();
    sample.cleanup().unwrap();
}

struct Run<'a> {
    sample: &'a Sample,
    writer: Writer,
    storage: Storage,
    consumer: Harness,
    next: u64,
}

fn document(text: &str) -> String {
    json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":text}]}]})
        .to_string()
}

impl<'a> Run<'a> {
    fn open(sample: &'a Sample) -> Self {
        let mut run = Self {
            sample,
            writer: Writer::for_sample(token().unwrap(), sample),
            storage: Storage::default(),
            consumer: Harness::new(true),
            next: 0,
        };
        let result = run.invoke(json!({"op":"open"}));
        assert_eq!(result["initialChapterId"], sample.initial);
        assert_eq!(result["outline"]["publishedCommit"], sample.seed);
        run
    }
    fn position(&self) -> &Position {
        self.writer.position.as_ref().unwrap()
    }
    fn admit(&mut self, mut fields: Value) -> Request {
        self.next += 1;
        fields["v"] = json!(1);
        fields["session"] = json!(self.writer.session);
        fields["operationId"] = json!(self.next.to_string());
        let request = decode(&fields.to_string()).unwrap();
        self.writer.admit(request, Instant::now()).unwrap()
    }
    fn invoke(&mut self, fields: Value) -> Value {
        let ticket = self.admit(fields);
        let bytes = if matches!(ticket.operation, Operation::Close {}) {
            self.consumer.owner.close_editor(self.consumer.now);
            self.storage.close(&self.writer, &ticket).unwrap()
        } else {
            let outcome = thread::scope(|scope| {
                scope
                    .spawn(|| self.storage.execute(self.sample, &ticket))
                    .join()
                    .unwrap()
            });
            self.writer.settle(ticket, outcome, Instant::now()).unwrap()
        };
        fixture::parse(bytes)["result"].clone()
    }
    fn record_fields(&self, text: &str) -> Value {
        let position = self.position();
        json!({"op":"record","baseCommit":position.commit,"positionId":position.id,"chapters":position.chapters,"edits":[{"id":self.sample.initial,"document":document(text)}],"retiredChapterIds":[]})
    }
    fn record(&mut self, text: &str) {
        let result = self.invoke(self.record_fields(text));
        assert_eq!(result["revision"]["commit"], self.position().commit);
    }
    fn navigate(&mut self, direction: Value) -> Value {
        let fields = json!({"op":"move","baseCommit":self.position().commit,"positionId":self.position().id,"direction":direction,"loaded":[self.sample.initial]});
        self.invoke(fields)["visit"].clone()
    }
    fn capture(
        &mut self,
        request: &str,
        live: Option<u64>,
        edits: &[(&str, String)],
        outline: Option<Value>,
    ) -> Value {
        let mut setup = self.consumer.start(request, live.is_some()).unwrap();
        let position = self.position().id.clone();
        let session = self.writer.session.clone();
        self.consumer
            .owner
            .pin_source(&setup.id, live, self.consumer.now, |_, _| {
                self.writer.baseline(&session, &position, &self.storage)
            })
            .unwrap();
        if live.is_some() {
            let ids: Vec<_> = edits.iter().map(|(id, _)| id).collect();
            let mut plan = json!({"edits":ids});
            if let Some(outline) = outline {
                plan["outline"] = outline;
            }
            self.consumer
                .upload(&setup, 0, plan.to_string().as_bytes())
                .unwrap();
            for (i, (_, body)) in edits.iter().enumerate() {
                self.consumer
                    .upload(&setup, (i + 1) as u16, body.as_bytes())
                    .unwrap();
            }
        }
        let result = self.consumer.description(&mut setup);
        self.consumer.claim(request, handle(&result)).unwrap();
        result
    }
    fn reads(&self) -> usize {
        self.storage.opening.as_ref().unwrap().reads()
    }
    fn read(&mut self, snapshot: &Value, id: &str, request: &str) -> Result<String> {
        let read = self.consumer.read_chapter(request, handle(snapshot), id)?;
        let result = read.snapshot.read(id);
        let bytes = self
            .consumer
            .owner
            .deliver(read, result, self.consumer.now)?;
        Ok(fixture::parse(bytes)["result"][0]["runs"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned())
    }
    fn close(&mut self) {
        assert!(self.invoke(json!({"op":"close"})).is_null());
    }
}
fn handle(snapshot: &Value) -> &str {
    snapshot["snapshotId"].as_str().unwrap()
}
fn version(snapshot: &Value) -> &Value {
    &snapshot["chapters"][41]["contentVersion"]
}

#[test]
fn count_reads_all_100_lazily_without_changing_any_persisted_byte() {
    let sample = Sample::create().unwrap();
    let mut run = Run::open(&sample);
    let loaded = run
        .invoke(json!({"op":"chapter","positionId":run.position().id,"chapterId":sample.initial}));
    assert!(loaded["document"].as_str().unwrap().contains("Chapter 42"));
    let before = sample.contents().unwrap();
    let snapshot = run.capture("1", None, &[], None);
    let entries = snapshot["chapters"].as_array().unwrap();
    assert_eq!(entries.len(), 100);
    assert_eq!(run.reads(), 0);
    let mut total = 0;
    thread::scope(|scope| {
        scope
            .spawn(|| {
                for (index, entry) in entries.iter().enumerate() {
                    let id = entry["id"].as_str().unwrap();
                    let text = run.read(&snapshot, id, &(index + 2).to_string()).unwrap();
                    assert_eq!(text, format!("Chapter {}", index + 1));
                    total += text.split_whitespace().count();
                }
            })
            .join()
            .unwrap()
    });
    assert_eq!(total, 200);
    assert_eq!(run.reads(), 100);
    run.consumer.dispose("1", handle(&snapshot));
    assert!(run.consumer.owner.idle());
    assert!(before == sample.contents().unwrap());
    run.close();
    sample.cleanup().unwrap();
}

#[test]
fn overlay_versions_survive_recording_and_lazy_reads_follow_the_original_pin() {
    let sample = Sample::create().unwrap();
    let mut run = Run::open(&sample);
    let id = &sample.initial;
    let old = run.capture("1", None, &[], None);
    let text = "Chapter 42 edited";
    let pending = run.capture("2", Some(1), &[(id, document(text))], None);
    assert_eq!(run.read(&pending, id, "3").unwrap(), text);
    assert_eq!(run.reads(), 0);
    run.consumer.dispose("2", handle(&pending));
    let seed_position = run.position().id.clone();
    run.record(text);
    let recorded = run.position().commit.clone();
    assert_ne!(recorded, sample.seed);
    let after = run.capture("4", Some(1), &[], None);
    assert_eq!(version(&pending), version(&after));
    assert_eq!(run.reads(), 0);
    assert_eq!(run.read(&old, id, "5").unwrap(), "Chapter 42");
    run.consumer.dispose("1", handle(&old));
    let undo = run.navigate(json!({"kind":"undo"}));
    assert_eq!(undo["current"]["commit"], sample.seed);
    assert_eq!(run.position().commit, sample.seed);
    assert_ne!(run.position().id, seed_position);
    let session = run.writer.session.clone();
    assert_eq!(
        run.writer
            .baseline(&session, &seed_position, &run.storage)
            .err(),
        Some(Code::Unavailable)
    );
    assert_eq!(run.read(&after, id, "6").unwrap(), text);
    run.navigate(json!({"kind":"redo"}));
    assert_eq!(run.position().commit, recorded);
    let current = run.capture("7", None, &[], None);
    assert_ne!(version(&current), version(&after));
    run.navigate(json!({"kind":"visit","commit":sample.seed}));
    assert_eq!(run.position().commit, sample.seed);
    let before = sample.contents().unwrap();
    assert_eq!(run.read(&current, id, "8").unwrap(), text);
    assert!(before == sample.contents().unwrap());
    run.close();
    sample.cleanup().unwrap();
}

const EDIT_A: &str = "Chapter 42 extra";
const EDIT_B: &str = "Chapter 42 extra again";

// The scripted command only admits Visit to the seed. Exercise retained siblings
// directly at the storage and result-application boundary, not through IPC.
fn visit_retained(run: &mut Run, target: &str, text: &str) {
    let request = Request {
        session: run.writer.session.clone(),
        id: run.next + 1,
        operation: Operation::Move {
            position_id: run.position().id.clone(),
            base_commit: run.position().commit.clone(),
            direction: Direction::Visit {
                commit: target.into(),
            },
            loaded: vec![run.sample.initial.clone()],
        },
    };
    let allowed = request.operation.validate(run.position(), &run.sample.seed);
    assert_eq!(allowed.is_ok(), target == run.sample.seed);
    let outcome = run.storage.execute(run.sample, &request).unwrap();
    let bytes = run.writer.apply(request.operation, outcome).unwrap();
    let reply = fixture::parse(bytes);
    let visit = &reply["result"]["visit"];
    assert_eq!(reply["result"]["positionId"], run.position().id);
    assert_eq!(visit["current"]["commit"], target);
    assert_eq!(run.position().commit, target);
    assert_eq!(visit["changed"], json!([run.sample.initial]));
    let body = visit["bodies"][&run.sample.initial].as_str().unwrap();
    assert_eq!(
        authored::body(body.as_bytes()).unwrap(),
        authored::generated(text.into())
    );
}

fn full_count(run: &mut Run, snapshot: &Value, text: &str, total: usize, next: &mut u64) {
    let chapters = snapshot["chapters"].as_array().unwrap();
    assert_eq!(chapters.len(), 100);
    let mut words = 0;
    for (index, chapter) in chapters.iter().enumerate() {
        let id = chapter["id"].as_str().unwrap();
        assert_eq!(id, run.sample.chapter_ids[index]);
        let body = run.read(snapshot, id, &next.to_string()).unwrap();
        *next += 1;
        if index == 41 {
            assert_eq!(body, text);
        } else {
            assert_eq!(body, format!("Chapter {}", index + 1));
        }
        words += body.split_whitespace().count();
    }
    assert_eq!(words, total);
}

#[test]
fn visits_between_siblings_rotate_positions_without_retargeting_pins() {
    for live in [false, true] {
        let sample = Sample::create().unwrap();
        let mut run = Run::open(&sample);
        let mut positions = vec![run.position().id.clone()];
        let first = run.invoke(run.record_fields(EDIT_A));
        assert_eq!(first["revision"]["parent"], sample.seed);
        let a = run.position().commit.clone();
        positions.push(run.position().id.clone());
        run.navigate(json!({"kind":"undo"}));
        assert_eq!(run.position().commit, sample.seed);
        positions.push(run.position().id.clone());
        let second = run.invoke(run.record_fields(EDIT_B));
        assert_eq!(second["revision"]["parent"], sample.seed);
        let b = run.position().commit.clone();
        assert_ne!(a, b);
        positions.push(run.position().id.clone());

        let mut previous = run.capture("1", live.then_some(3), &[], None);
        assert_eq!(run.reads(), 0);
        let mut previous_request = String::from("1");
        let mut previous_text = EDIT_B;
        let mut versions = BTreeMap::from([(&b, previous["chapters"].clone())]);
        let mut next = 2;
        for (target, text, words) in [
            (&a, EDIT_A, 201),
            (&b, EDIT_B, 202),
            (&sample.seed, "Chapter 42", 200),
            (&a, EDIT_A, 201),
        ] {
            let reads = run.reads();
            visit_retained(&mut run, target, text);
            let before = sample.contents().unwrap();
            let session = run.writer.session.clone();
            for old in &positions {
                assert_ne!(old, &run.position().id);
                assert!(matches!(
                    run.writer.baseline(&session, old, &run.storage),
                    Err(Code::Unavailable)
                ));
            }
            let request = next.to_string();
            next += 1;
            let sequence = positions.len() as u64;
            positions.push(run.position().id.clone());
            let current = run.capture(&request, live.then_some(sequence), &[], None);
            assert_eq!(run.reads(), reads);
            let mut expected = previous["chapters"].clone();
            assert_ne!(version(&previous), version(&current));
            expected[41]["contentVersion"] = version(&current).clone();
            assert_eq!(current["chapters"], expected);
            assert_eq!(
                versions.entry(target).or_insert(expected),
                &current["chapters"]
            );

            let old = run
                .read(&previous, &sample.initial, &next.to_string())
                .unwrap();
            next += 1;
            assert_eq!(old, previous_text);
            assert_eq!(run.reads(), reads + 1);
            run.consumer.dispose(&previous_request, handle(&previous));
            let changed = run
                .read(&current, &sample.initial, &next.to_string())
                .unwrap();
            next += 1;
            assert_eq!(changed, text);
            assert_eq!(run.reads(), reads + 2);
            full_count(&mut run, &current, text, words, &mut next);
            assert_eq!(run.reads(), reads + 102);
            assert!(before == sample.contents().unwrap());
            assert!(sample.publication_unchanged());
            previous = current;
            previous_request = request;
            previous_text = text;
        }
        run.consumer.dispose(&previous_request, handle(&previous));
        assert!(run.consumer.owner.idle());
        run.close();
        sample.cleanup().unwrap();
    }
}

#[test]
fn visible_chapter_conflict_preserves_recorded_and_pending_analysis() {
    let sample = Sample::create().unwrap();
    let mut run = Run::open(&sample);
    run.record(EDIT_A);
    let active = run.position().commit.clone();
    let position = run.position().id.clone();
    let external = document("External chapter");
    sample.change_visible_chapter(&external).unwrap();
    let before = sample.contents().unwrap();
    let opening = run.storage.opening.as_mut().unwrap();
    let error = opening.update_files(&sample.seed, &active).unwrap_err();
    assert_eq!(
        error.to_string(),
        format!(
            "Visible project file {}.json changed outside the app.",
            sample.initial
        )
    );
    let summary: Summary = opening.summary().unwrap();
    assert_eq!(summary.commit, active);
    assert_eq!(summary.published_commit.as_ref(), Some(&sample.seed));
    assert!(before == sample.contents().unwrap());

    let mut next = 1;
    for (live, text, total, git_reads) in [
        (Some(1), EDIT_A, 201, 100),
        (Some(2), EDIT_B, 202, 99),
        (None, EDIT_A, 201, 100),
    ] {
        let edits = if live == Some(2) {
            vec![(sample.initial.as_str(), document(EDIT_B))]
        } else {
            vec![]
        };
        let reads = run.reads();
        let request = next.to_string();
        next += 1;
        let snapshot = run.capture(&request, live, &edits, None);
        assert_eq!(run.reads(), reads);
        full_count(&mut run, &snapshot, text, total, &mut next);
        assert_eq!(run.reads(), reads + git_reads);
        run.consumer.dispose(&request, handle(&snapshot));
        assert_eq!(run.position().id, position);
        assert_eq!(sample.published_chapter().unwrap(), external);
        assert!(before == sample.contents().unwrap());
    }
    assert!(run.consumer.owner.idle());
    run.close();
    sample.cleanup().unwrap();
}

#[test]
fn removing_nonempty_chapter_restores_membership_and_versions_on_undo() {
    retirement(false);
}

#[test]
fn merging_nonempty_chapters_changes_only_survivor_and_restores_both_on_undo() {
    retirement(true);
}

// The one-chapter workspace cannot submit these edits. Drive the same Git writer directly.
fn retirement(merge: bool) {
    for live in [false, true] {
        let sample = Sample::create().unwrap();
        let mut run = Run::open(&sample);
        let initial = &sample.initial;
        let mut chapters = run.position().chapters.clone();
        let removed = chapters.remove(42).id;
        let before = sample.contents().unwrap();
        let seed = run.capture("1", live.then_some(0), &[], None);
        assert_eq!(run.reads(), 0);
        assert!(before == sample.contents().unwrap());
        let combined = "Chapter 42 Chapter 43";
        let edits = if merge {
            json!([{"id":initial,"document":document(combined)}])
        } else {
            json!([])
        };
        let record = run.invoke(json!({"op":"record","baseCommit":sample.seed,
            "positionId":run.position().id,"chapters":chapters,"edits":edits,
            "retiredChapterIds":[removed]}));
        assert_eq!(record["revision"]["parent"], sample.seed);
        let child = run.position().commit.clone();
        assert_ne!(child, sample.seed);
        let mut previous = seed.clone();
        let mut recorded = Value::Null;
        let mut next_request = 2;
        for step in 1..=3 {
            let undo = step == 2;
            if step > 1 {
                let direction = if undo { "undo" } else { "redo" };
                let visit = run.navigate(json!({"kind":direction}));
                let target = if undo { &sample.seed } else { &child };
                assert_eq!(&run.position().commit, target);
                assert_eq!(visit["current"]["commit"], *target);
                let changed = if merge {
                    json!([initial, removed])
                } else {
                    json!([removed])
                };
                assert_eq!(visit["changed"], changed);
                if merge {
                    let body = visit["bodies"][initial].as_str().unwrap();
                    let expected = if undo { "Chapter 42" } else { combined };
                    assert_eq!(
                        authored::body(body.as_bytes()).unwrap(),
                        authored::generated(expected.into())
                    );
                } else {
                    assert_eq!(visit["bodies"], json!({}));
                }
            }
            let before = sample.contents().unwrap();
            let reads = run.reads();
            let request = next_request.to_string();
            next_request += 1;
            let snapshot = run.capture(&request, live.then_some(step), &[], None);
            assert_eq!(run.reads(), reads);
            let mut expected = seed["chapters"].as_array().unwrap().clone();
            if !undo {
                expected.remove(42);
                if merge {
                    assert_ne!(version(&snapshot), version(&seed));
                    expected[41]["contentVersion"] = version(&snapshot).clone();
                }
                assert_eq!(
                    run.read(&snapshot, &removed, &next_request.to_string()),
                    Err(Code::NotFound)
                );
                next_request += 1;
                assert_eq!(run.reads(), reads);
            }
            assert_eq!(snapshot["chapters"], json!(expected));
            if step == 1 {
                recorded = snapshot.clone();
                assert_ne!(recorded["version"], seed["version"]);
            } else {
                let target = if undo { &seed } else { &recorded };
                assert_eq!(snapshot["version"], target["version"]);
                assert_eq!(snapshot["chapters"], target["chapters"]);
            }
            let mut fetched = Vec::new();
            let mut words = 0;
            for chapter in &expected {
                let id = chapter["id"].as_str().unwrap();
                let unchanged = previous["chapters"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|old| old == chapter);
                if unchanged {
                    words += 2;
                    continue;
                }
                let text = run.read(&snapshot, id, &next_request.to_string()).unwrap();
                next_request += 1;
                let expected_text = if id == removed {
                    "Chapter 43"
                } else if undo {
                    "Chapter 42"
                } else {
                    combined
                };
                assert_eq!(text, expected_text);
                words += text.split_whitespace().count();
                fetched.push(id);
            }
            let mut wanted = Vec::new();
            if merge {
                wanted.push(initial.as_str());
            }
            if undo {
                wanted.push(removed.as_str());
            }
            assert_eq!(fetched, wanted);
            assert_eq!(words, if undo || merge { 200 } else { 198 });
            assert_eq!(run.reads(), reads + wanted.len());
            run.consumer.dispose(&request, handle(&snapshot));
            previous = snapshot;
            assert!(before == sample.contents().unwrap());
            assert!(sample.publication_unchanged());
        }
        let before = sample.contents().unwrap();
        let reads = run.reads();
        assert_eq!(run.read(&seed, &removed, "90").unwrap(), "Chapter 43");
        assert_eq!(run.read(&seed, initial, "91").unwrap(), "Chapter 42");
        assert_eq!(run.reads(), reads + 2);
        run.consumer.dispose("1", handle(&seed));
        assert!(run.consumer.owner.idle());
        assert!(before == sample.contents().unwrap());
        run.close();
        sample.cleanup().unwrap();
    }
}

#[test]
fn late_recording_blocks_new_pins_until_reopen_without_publishing_files() {
    let sample = Sample::create().unwrap();
    let mut run = Run::open(&sample);
    let old = run.capture("1", None, &[], None);
    let old_live = run.capture("2", Some(0), &[], None);
    let position = run.position().id.clone();
    let session = run.writer.session.clone();
    let published = sample.published_chapter().unwrap();
    let ticket = run.admit(run.record_fields("Recorded but unpublished"));
    let outcome = run.storage.execute(&sample, &ticket).unwrap();
    let late = Instant::now() + Duration::from_secs(31);
    assert_eq!(
        run.writer.settle(ticket, Ok(outcome), late),
        Err(Code::DeadlineExceeded)
    );
    assert_eq!(
        run.writer.baseline(&session, &position, &run.storage).err(),
        Some(Code::Unavailable)
    );
    assert_eq!(run.read(&old, &sample.initial, "3").unwrap(), "Chapter 42");
    run.close();
    assert!(run.consumer.owner.idle());

    let mut reopened = Run::open(&sample);
    let before = sample.contents().unwrap();
    for (request, live, stale, rejected, accepted) in [
        ("1", None, &old, "3", "4"),
        ("2", Some(0), &old_live, "5", "6"),
    ] {
        let reads = reopened.reads();
        let current = reopened.capture(request, live, &[], None);
        assert_ne!(
            stale["chapters"][0]["contentVersion"],
            current["chapters"][0]["contentVersion"]
        );
        assert_eq!(
            reopened.read(stale, &sample.initial, rejected),
            Err(Code::Revoked)
        );
        assert_eq!(reopened.reads(), reads);
        assert_eq!(
            reopened.read(&current, &sample.initial, accepted).unwrap(),
            "Recorded but unpublished"
        );
        assert_eq!(reopened.reads(), reads + 1);
        reopened.consumer.dispose(request, handle(&current));
        assert!(reopened.consumer.owner.idle());
    }
    assert!(before == sample.contents().unwrap());
    assert_eq!(sample.published_chapter().unwrap(), published);
    reopened.close();
    sample.cleanup().unwrap();
}

#[test]
fn retired_git_chapters_are_not_readable_in_a_live_outline() {
    let sample = Sample::create().unwrap();
    let mut run = Run::open(&sample);
    let mut chapters = run.position().chapters.clone();
    let removed = chapters.remove(42);
    chapters.reverse();
    let new = format!("{:032x}", 101);
    chapters.push(Chapter {
        id: new.clone(),
        title: "Extra".into(),
    });
    let snapshot = run.capture(
        "1",
        Some(1),
        &[(&new, document("New chapter"))],
        Some(json!(chapters)),
    );
    assert_eq!(run.read(&snapshot, &removed.id, "2"), Err(Code::NotFound));
    assert_eq!(run.read(&snapshot, &new, "3").unwrap(), "New chapter");
    assert_eq!(run.reads(), 0);
    run.close();
    sample.cleanup().unwrap();
}

#[test]
fn cancelled_worker_keeps_capacity_and_revocation_does_not_block_record_or_close() {
    let sample = Sample::create().unwrap();
    let mut run = Run::open(&sample);
    run.record("Chapter 42 newer");
    let snapshot = run.capture("1", None, &[], None);
    let read = run
        .consumer
        .read_chapter("2", handle(&snapshot), &sample.initial)
        .unwrap();
    let frozen = read.snapshot.clone();
    let worker_snapshot = frozen.clone();
    let chapter = sample.initial.clone();
    let (ready, waiting) = std::sync::mpsc::channel();
    let (release, paused) = std::sync::mpsc::channel();
    let worker = thread::spawn(move || {
        let result = worker_snapshot.read(&chapter);
        ready.send(()).unwrap();
        paused.recv_timeout(Duration::from_secs(10)).unwrap();
        result
    });
    waiting.recv_timeout(Duration::from_secs(10)).unwrap();
    run.consumer.control("2", Control::Cancel).unwrap();
    let second = run
        .consumer
        .read_chapter("3", handle(&snapshot), &sample.initial)
        .unwrap();
    let result = second.snapshot.read(&sample.initial).unwrap();

    assert_eq!(
        run.consumer
            .read_chapter("4", handle(&snapshot), &sample.initial)
            .err(),
        Some(Code::LimitExceeded)
    );
    run.consumer.control("3", Control::Cancel).unwrap();
    assert_eq!(
        run.consumer
            .owner
            .deliver(second, Ok(result), run.consumer.now),
        Err(Code::Cancelled)
    );
    // Isolate revocation from explicit cancellation and from Close.
    let third = run
        .consumer
        .read_chapter("5", handle(&snapshot), &sample.initial)
        .unwrap();
    let result = third.snapshot.read(&sample.initial).unwrap();
    run.consumer.revoke();
    assert_eq!(
        run.consumer
            .owner
            .deliver(third, Ok(result), run.consumer.now),
        Err(Code::Revoked)
    );
    assert_eq!(run.consumer.start("6", true).err(), Some(Code::Revoked));
    assert!(!run.consumer.owner.idle());
    run.record("Chapter 42 newest");
    run.close();
    assert!(!run.consumer.owner.idle());
    assert_eq!(frozen.read(&sample.initial), Err(Code::Revoked));
    drop(frozen);
    let reopened = sample.open().unwrap();
    assert!(reopened
        .chapter(&sample.initial)
        .unwrap()
        .contains("newest"));
    release.send(()).unwrap();
    let reply = worker.join().unwrap();
    assert!(reply.is_ok());
    assert_eq!(
        run.consumer.owner.deliver(read, reply, run.consumer.now),
        Err(Code::Revoked)
    );
    assert!(run.consumer.owner.idle());
    drop(reopened);
    sample.cleanup().unwrap();
}
