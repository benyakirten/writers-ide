//! Controlled native prototype. The owner polls at chapter boundaries, not inside Git.
use super::*;
use crate::local_project::ReadPass;
use crate::plugin_native::capture::owner::Read;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
pub(super) struct Priority(AtomicUsize);

pub(super) struct Pending<'a>(&'a AtomicUsize);

impl Priority {
    pub(super) fn pending(&self) -> Pending<'_> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Pending(&self.0)
    }
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(super) struct Scan<'a> {
    handle: &'a str,
    priority: Option<&'a Priority>,
    pass: Option<ReadPass>,
}

impl<'a> Scan<'a> {
    pub(super) fn new(snapshot: &'a Value, priority: Option<&'a Priority>, reuse: bool) -> Self {
        Self {
            handle: handle(snapshot),
            priority,
            pass: reuse.then(ReadPass::default),
        }
    }

    // Returning None schedules no work and reserves no request. The caller retries
    // on settlement or polls again on a lifecycle event, including expiry.
    pub(super) fn admit(
        &mut self,
        consumer: &mut Harness,
        request: &str,
        id: &str,
    ) -> Result<Option<Read>> {
        consumer.owner.poll(consumer.now);
        if let Err(code) = consumer.owner.claimed("1", self.handle) {
            self.pass = None;
            return Err(code);
        }
        if self
            .priority
            .is_some_and(|p| p.0.load(Ordering::SeqCst) != 0)
        {
            return Ok(None);
        }
        consumer.read_chapter(request, self.handle, id).map(Some)
    }

    pub(super) fn read(&mut self, ticket: &Read) -> Result<Vec<u8>> {
        match &mut self.pass {
            Some(pass) => ticket
                .snapshot
                .read_with(&ticket.chapter, |pin, id| pass.read(pin, id)),
            None => ticket.snapshot.read(&ticket.chapter),
        }
    }

    pub(super) fn finish(self, consumer: &mut Harness) {
        consumer.dispose("1", self.handle);
    }

    fn path(&self) -> &std::path::Path {
        self.pass.as_ref().unwrap().path().unwrap()
    }
}

fn complete(scan: &mut Scan, consumer: &mut Harness, request: &str, id: &str) -> Value {
    let ticket = scan.admit(consumer, request, id).unwrap().unwrap();
    let result = scan.read(&ticket);
    let bytes = consumer
        .owner
        .deliver(ticket, result, consumer.now)
        .unwrap();
    fixture::parse(bytes)["result"][0]["runs"][0]["text"].clone()
}

#[test]
fn pending_records_drain_one_admitted_read_then_resume_the_same_live_snapshot() {
    let sample = Sample::create().unwrap();
    let mut run = Run::open(&sample);
    let before = sample.publication();
    let overlay = &sample.chapter_ids[1];
    let snapshot = run.capture("1", Some(1), &[(overlay, document("Pending"))], None);
    let priority = Priority::default();
    let mut scan = Scan::new(&snapshot, Some(&priority), true);
    let first = scan
        .admit(&mut run.consumer, "2", &sample.chapter_ids[0])
        .unwrap()
        .unwrap();
    let writing = priority.pending();
    run.record(EDIT_A);
    let result = scan.read(&first);
    let now = run.consumer.now;
    let reply = run.consumer.owner.deliver(first, result, now).unwrap();
    assert_eq!(
        fixture::parse(reply)["result"][0]["runs"][0]["text"],
        "Chapter 1"
    );
    let path = scan.path().to_owned();
    let queued = priority.pending();
    drop(writing);
    assert!(scan
        .admit(&mut run.consumer, "3", overlay)
        .unwrap()
        .is_none());
    run.record("Chapter 42 newer");
    assert_eq!(run.reads(), 1);
    drop(queued);
    assert_eq!(
        complete(&mut scan, &mut run.consumer, "3", overlay),
        "Pending"
    );
    assert_eq!(run.reads(), 1);
    assert_eq!(
        complete(&mut scan, &mut run.consumer, "4", &sample.initial),
        "Chapter 42"
    );
    assert_eq!(scan.path(), path);
    assert_eq!(run.reads(), 2);
    scan.finish(&mut run.consumer);
    assert!(!path.try_exists().unwrap());
    assert!(run.consumer.owner.idle());
    assert!(sample.publication() == before);
    run.close();
    sample.cleanup().unwrap();
}

#[test]
fn scan_progresses_between_recordings_and_after_rejected_admission() {
    let sample = Sample::create().unwrap();
    let mut run = Run::open(&sample);
    let snapshot = run.capture("1", None, &[], None);
    let priority = Priority::default();
    let mut scan = Scan::new(&snapshot, Some(&priority), true);
    let original = run.position().id.clone();
    for index in 0..4 {
        let request = (index + 2).to_string();
        let id = &sample.chapter_ids[index];
        {
            let _pending = priority.pending();
            assert!(scan
                .admit(&mut run.consumer, &request, id)
                .unwrap()
                .is_none());
            run.record(&format!("Chapter 42 edit {index}"));
        }
        let expected = format!("Chapter {}", index + 1);
        assert_eq!(
            complete(&mut scan, &mut run.consumer, &request, id),
            expected
        );
    }
    {
        let _pending = priority.pending();
        let mut stale = run.record_fields(EDIT_A);
        stale["v"] = json!(1);
        stale["session"] = json!(run.writer.session);
        stale["operationId"] = json!((run.next + 1).to_string());
        stale["positionId"] = json!(original);
        let ticket = decode(&stale.to_string()).unwrap();
        assert!(run.writer.admit(ticket, Instant::now()).is_err());
    }
    assert_eq!(
        complete(&mut scan, &mut run.consumer, "6", &sample.initial),
        "Chapter 42"
    );
    assert_eq!(run.reads(), 5);
    scan.finish(&mut run.consumer);
    run.close();
    sample.cleanup().unwrap();
}

#[test]
fn paused_scan_releases_scratch_on_disposal_expiry_revocation_or_close() {
    enum Stop {
        Dispose,
        Expire,
        Revoke,
        Close,
    }
    let sample = Sample::create().unwrap();
    for stop in [Stop::Dispose, Stop::Expire, Stop::Revoke, Stop::Close] {
        let mut run = Run::open(&sample);
        let snapshot = run.capture("1", None, &[], None);
        let priority = Priority::default();
        let mut scan = Scan::new(&snapshot, Some(&priority), true);
        complete(&mut scan, &mut run.consumer, "2", &sample.initial);
        let path = scan.path().to_owned();
        let pending = priority.pending();
        assert!(scan
            .admit(&mut run.consumer, "3", &sample.initial)
            .unwrap()
            .is_none());
        match stop {
            Stop::Dispose => run.consumer.dispose("1", handle(&snapshot)),
            Stop::Expire => run.consumer.now += Duration::from_secs(60),
            Stop::Revoke => run.consumer.revoke(),
            Stop::Close => run.close(),
        }
        assert_eq!(
            scan.admit(&mut run.consumer, "3", &sample.initial).err(),
            Some(Code::Revoked)
        );
        assert!(!path.try_exists().unwrap());
        drop(pending);
        assert!(scan.admit(&mut run.consumer, "3", &sample.initial).is_err());
        assert!(run.consumer.owner.idle());
        if !matches!(stop, Stop::Close) {
            assert_eq!(run.reads(), 1);
            run.close();
        }
    }
    sample.cleanup().unwrap();
}

#[test]
fn cancelled_in_flight_result_is_not_delivered_or_reused() {
    let sample = Sample::create().unwrap();
    let mut run = Run::open(&sample);
    let snapshot = run.capture("1", None, &[], None);
    let priority = Priority::default();
    let mut scan = Scan::new(&snapshot, Some(&priority), true);
    let ticket = scan
        .admit(&mut run.consumer, "2", &sample.initial)
        .unwrap()
        .unwrap();
    let result = scan.read(&ticket);
    assert!(result.is_ok());
    let path = scan.path().to_owned();
    run.consumer.control("2", Control::Cancel).unwrap();
    scan.finish(&mut run.consumer);
    assert!(!path.try_exists().unwrap());
    assert!(!run.consumer.owner.idle());
    let now = run.consumer.now;
    assert_eq!(
        run.consumer.owner.deliver(ticket, result, now),
        Err(Code::Cancelled)
    );
    assert!(run.consumer.owner.idle());
    run.close();
    sample.cleanup().unwrap();
}
