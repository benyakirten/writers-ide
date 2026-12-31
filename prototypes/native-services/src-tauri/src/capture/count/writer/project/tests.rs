use super::*;
use crate::plugin_native::{
    capture::{tests::Harness, wire::Operation as Control},
    fixture,
};
use serde_json::{json, Value};
use std::thread;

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
    let mut recorded = vec![run.position().commit.clone()];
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

#[test]
fn late_recording_blocks_new_pins_until_reopen_without_publishing_files() {
    let sample = Sample::create().unwrap();
    let mut run = Run::open(&sample);
    let old = run.capture("1", None, &[], None);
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
    assert_eq!(run.read(&old, &sample.initial, "2").unwrap(), "Chapter 42");
    run.close();

    let mut reopened = Run::open(&sample);
    let current = reopened.capture("1", None, &[], None);
    assert_ne!(
        old["chapters"][0]["contentVersion"],
        current["chapters"][0]["contentVersion"]
    );
    assert_eq!(
        reopened.read(&current, &sample.initial, "2").unwrap(),
        "Recorded but unpublished"
    );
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
fn cancelled_worker_keeps_capacity_but_not_the_writer_lease() {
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
    run.consumer.control("3", Control::Cancel).unwrap();
    assert_eq!(
        run.consumer
            .read_chapter("4", handle(&snapshot), &sample.initial)
            .err(),
        Some(Code::LimitExceeded)
    );
    assert_eq!(
        run.consumer
            .owner
            .deliver(second, Ok(result), run.consumer.now),
        Err(Code::Cancelled)
    );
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
