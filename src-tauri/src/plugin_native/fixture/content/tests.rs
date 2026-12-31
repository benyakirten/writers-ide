use super::{
    model::{paragraph, Chapter, Run},
    words::{count, Counter},
    *,
};
use crate::plugin_native::fixture::{read, request};
use Mode::{Live, Recorded};

fn body(text: &str) -> Vec<Block> {
    vec![paragraph(text.into())]
}

fn setup(count: usize) -> (Host, Session, Access) {
    let host = Host::new(count);
    let session = host.session(&Window::default(), true);
    let access = session.access.clone().unwrap();
    (host, session, access)
}

fn text(host: &mut Host, a: &Access, mode: Mode, expected: &str) {
    let key = host.capture(a, mode).unwrap();
    assert_eq!(host.read(a, &key, "1"), Ok(body(expected)));
    host.dispose(&key);
}

#[test]
fn accepted_in_flight_and_queued_edits_are_distinct_from_confirmations() {
    let (mut host, _session, a) = setup(1);
    host.edit("1", body("A")).unwrap();
    host.history.submit();
    host.confirm().unwrap();
    let (live, _) = host.subscribe(&a, Live).unwrap();
    let (recorded, _) = host.subscribe(&a, Recorded).unwrap();
    host.edit("1", body("AB")).unwrap();
    host.history.submit();
    host.edit("1", body("ABC")).unwrap();
    host.history.submit();
    let pinned = host.capture(&a, Mode::default()).unwrap();
    text(&mut host, &a, Recorded, "A");
    host.take(&live).unwrap().unwrap();
    host.ack(&live).unwrap();
    assert!(host.take(&recorded).unwrap().is_none());
    host.confirm().unwrap();
    assert!(host.take(&live).unwrap().is_none());
    assert!(host.take(&recorded).unwrap().is_some());
    text(&mut host, &a, Recorded, "AB");
    text(&mut host, &a, Live, "ABC");
    assert_eq!(host.visit(0), Err(Code::Unavailable));
    host.history.uncertain = true;
    for mode in [Live, Recorded] {
        assert!(matches!(host.capture(&a, mode), Err(Code::Unavailable)));
    }
    assert_eq!(host.read(&a, &pinned, "1"), Ok(body("ABC")));
    host.confirm().unwrap();
    assert!(host
        .take(&live)
        .unwrap()
        .unwrap()
        .changed_chapter_ids
        .is_none());
    host.visit(1).unwrap();
    text(&mut host, &a, Live, "A");
    assert_eq!(host.read(&a, &pinned, "1"), Ok(body("ABC")));
}

#[test]
fn scope_is_not_a_file_grant_path_or_history_selector() {
    let (mut host, session, a) = setup(3);
    let files = host.session(&Window::default(), false);
    assert!(files.access.is_none());
    let other = host.session(&Window::default(), true);
    let key = host.capture(&a, Live).unwrap();
    assert_eq!(
        host.read(other.access.as_ref().unwrap(), &key, "1"),
        Err(Code::Revoked)
    );
    for id in [
        ".git/HEAD",
        "../chapter.txt",
        "main",
        "metadata",
        "capture-0",
    ] {
        assert_eq!(host.read(&a, &key, id), Err(Code::NotFound));
    }
    let mut reopened = Host::new(3);
    assert!(matches!(reopened.capture(&a, Live), Err(Code::Revoked)));
    drop(session);
    assert_eq!(host.read(&a, &key, "1"), Err(Code::Revoked));
    assert!(host.slots.is_empty());
}

#[test]
fn slow_listener_combines_changes_without_blocking_others() {
    let (mut host, _session, a) = setup(300);
    let (slow, initial) = host.subscribe(&a, Live).unwrap();
    assert!(initial.outline_changed && initial.changed_chapter_ids.is_none());
    let (fast, _) = host.subscribe(&a, Live).unwrap();
    host.edit("1", body("first")).unwrap();
    host.take(&slow).unwrap().unwrap();
    host.advance(100);
    for id in ["2", "3", "2"] {
        host.edit(id, body("new")).unwrap();
        host.take(&fast).unwrap().unwrap();
        host.ack(&fast).unwrap();
    }
    host.outline(|r| r.title = "new title".into());
    assert!(host.take(&slow).unwrap().is_none());
    host.ack(&slow).unwrap();
    let merged = host.take(&slow).unwrap().unwrap();
    assert_eq!(merged.version, host.version(Live));
    assert!(merged.outline_changed);
    assert_eq!(
        merged.changed_chapter_ids.unwrap(),
        ["2".into(), "3".into()].into()
    );
    for n in 1..=258 {
        host.edit(&n.to_string(), body("other")).unwrap();
    }
    host.ack(&slow).unwrap();
    assert!(host
        .take(&slow)
        .unwrap()
        .unwrap()
        .changed_chapter_ids
        .is_none());
    host.ack(&slow).unwrap();
    host.notify(Live, Change::body(&"x".repeat(16 * 1024)));
    assert!(host
        .take(&slow)
        .unwrap()
        .unwrap()
        .changed_chapter_ids
        .is_none());
    host.unsubscribe(&slow);
    host.unsubscribe(&slow);
    assert!(host.take(&slow).is_err());
}

#[test]
fn setup_deadlines_release_capacity_without_delivering_handles() {
    let (mut host, _session, a) = setup(1);
    for _ in 0..8 {
        host.setup_delay = Duration::from_secs(10);
        assert!(matches!(
            host.capture(&a, Live),
            Err(Code::DeadlineExceeded)
        ));
        host.setup_delay = Duration::from_secs(10);
        assert!(matches!(
            host.subscribe(&a, Live),
            Err(Code::DeadlineExceeded)
        ));
    }
    assert!(host.listeners.is_empty() && host.slots.is_empty());
    host.capture(&a, Live).unwrap();
    host.subscribe(&a, Live).unwrap();
}

#[test]
fn lifetime_cancellation_and_cleanup_are_independent() {
    let (mut host, _session, a) = setup(1);
    let first = host.capture(&a, Live).unwrap();
    let second = host.capture(&a, Recorded).unwrap();
    let read = host.begin(&a, &first, "1").unwrap();
    assert_eq!(host.finish(read, true), Err(Code::Cancelled));
    let read = host.begin(&a, &first, "1").unwrap();
    host.dispose(&first);
    host.dispose(&first);
    assert!(matches!(host.capture(&a, Live), Err(Code::LimitExceeded)));
    assert_eq!(host.finish(read, false), Err(Code::Cancelled));
    let read = host.begin(&a, &second, "1").unwrap();
    host.advance(30);
    assert_eq!(host.finish(read, false), Err(Code::DeadlineExceeded));
    host.read(&a, &second, "1").unwrap();
    host.advance(30);
    assert_eq!(host.read(&a, &second, "1"), Err(Code::DeadlineExceeded));
    assert!(host.slots.is_empty());
    let key = host.capture(&a, Live).unwrap();
    let read = host.begin(&a, &key, "1").unwrap();
    a.revoked.set(true);
    assert_eq!(host.finish(read, false), Err(Code::Revoked));
    assert!(host.slots.is_empty());
}

#[test]
fn snapshot_and_subscription_capacity_is_shared_by_scope() {
    let mut host = Host::new(1);
    let mut sessions = vec![];
    for _ in 0..2 {
        let window = Window::default();
        for _ in 0..2 {
            let s = host.session(&window, true);
            let a = s.access.as_ref().unwrap();
            for _ in 0..2 {
                host.capture(a, Live).unwrap();
            }
            for _ in 0..4 {
                host.subscribe(a, Live).unwrap();
            }
            assert!(matches!(host.subscribe(a, Live), Err(Code::LimitExceeded)));
            sessions.push(s);
        }
        let extra = host.session(&window, true);
        assert!(matches!(
            host.capture(extra.access.as_ref().unwrap(), Live),
            Err(Code::LimitExceeded)
        ));
    }
    let extra = host.session(&Window::default(), true);
    let a = extra.access.as_ref().unwrap();
    assert!(matches!(host.capture(a, Live), Err(Code::LimitExceeded)));
    drop(sessions);
    host.capture(a, Live).unwrap();
    assert!(host.listeners.is_empty());
}

#[test]
fn file_and_chapter_reads_compete_for_the_same_slots() {
    let (mut host, mut session, a) = setup(1);
    let start = &mut session.start;
    let file = host
        .requests
        .admit(
            &mut start.activation,
            &start.document,
            host.opening.as_ref(),
            request(&session.credential, read()),
            host.now,
        )
        .unwrap();
    host.requests.start(&file, host.now).unwrap();
    let key = host.capture(&a, Live).unwrap();
    let chapter = host.begin(&a, &key, "1").unwrap();
    assert!(matches!(
        host.begin(&a, &key, "1"),
        Err(Code::LimitExceeded)
    ));
    host.requests.finish(&file, host.now).unwrap();
    host.read(&a, &key, "1").unwrap();
    host.finish(chapter, false).unwrap();
}

#[test]
fn encoded_limits_include_pending_bodies_but_not_the_recorded_store() {
    let (mut host, _session, a) = setup(10_001);
    assert!(matches!(host.capture(&a, Live), Err(Code::LimitExceeded)));
    host.outline(|r| {
        r.chapters.truncate(1);
        r.title = "\"".repeat(MIB);
    });
    assert!(matches!(host.capture(&a, Live), Err(Code::LimitExceeded)));
    host.outline(|r| r.title.clear());
    host.edit("1", body(&"x".repeat(8 * MIB))).unwrap();
    let key = host.capture(&a, Live).unwrap();
    assert_eq!(host.read(&a, &key, "1"), Err(Code::LimitExceeded));
    assert!(matches!(host.capture(&a, Live), Err(Code::LimitExceeded)));
    host.history.submit();
    host.confirm().unwrap();
    host.capture(&a, Recorded).unwrap();
    assert_eq!(host.metrics.reads, 1);
}

fn complete(host: &mut Host, counter: &mut Counter, mode: Mode, reads: usize) -> usize {
    let before = host.metrics.reads;
    for _ in 0..500 {
        if let Some(total) = counter.step(host).unwrap() {
            let full: usize = host
                .history
                .current(mode)
                .chapters
                .iter()
                .map(|c| count(&c.load().unwrap()))
                .sum();
            assert_eq!(total, full);
            assert_eq!(host.metrics.reads - before, reads);
            assert!(host.slots.is_empty());
            assert!(!counter.busy());
            return total;
        }
    }
    panic!("analysis did not complete")
}

#[test]
fn complete_outline_is_lazy_and_counts_reconcile_across_history() {
    let (mut host, _session, a) = setup(100);
    let key = host.capture(&a, Live).unwrap();
    assert_eq!(host.summaries(&a, &key).unwrap().len(), 100);
    assert_eq!(host.metrics.reads, 0);
    host.dispose(&key);
    let mut live = Counter::start(&mut host, &a, Live).unwrap();
    let mut recorded = Counter::start(&mut host, &a, Recorded).unwrap();
    assert_eq!(complete(&mut host, &mut live, Live, 100), 200);
    assert_eq!(complete(&mut host, &mut recorded, Recorded, 100), 200);
    assert!(host.metrics.peak_retained < 32 * 1024 && host.metrics.peak_body < 256);
    // Chapter 42 is the only editor input. The other 99 have no editor body.
    host.edit("42", body("one two three")).unwrap();
    assert_eq!(complete(&mut host, &mut live, Live, 1), 201);
    recorded.refresh();
    assert_eq!(complete(&mut host, &mut recorded, Recorded, 0), 200);
    host.history.submit();
    host.confirm().unwrap();
    assert_eq!(complete(&mut host, &mut recorded, Recorded, 1), 201);
    assert_eq!(live.step(&mut host), Ok(None));
    assert!(!live.busy());
    host.outline(|r| {
        r.chapters[0].summary.title = "renamed".into();
        r.chapters.reverse();
    });
    complete(&mut host, &mut live, Live, 0);
    host.outline(|r| r.chapters.push(Chapter::generated(101)));
    complete(&mut host, &mut live, Live, 1);
    let old = host.capture(&a, Live).unwrap();
    host.outline(|r| {
        r.chapters.pop();
    });
    host.edit("42", body("one two three Chapter 101")).unwrap();
    assert_eq!(host.read(&a, &old, "101"), Ok(body("Chapter 101")));
    host.dispose(&old);
    complete(&mut host, &mut live, Live, 1);
    host.history.submit();
    host.confirm().unwrap();
    host.visit(1).unwrap();
    assert_eq!(complete(&mut host, &mut live, Live, 1), 201);
    host.visit(2).unwrap();
    assert_eq!(complete(&mut host, &mut live, Live, 1), 203);
    // Explicit refresh after an omitted notification must trust summaries, not hints.
    host.history.edit("1", body("replacement")).unwrap();
    live.refresh();
    assert_eq!(complete(&mut host, &mut live, Live, 1), 202);
}

#[test]
fn formatting_breaks_and_heading_levels_are_authored_not_word_boundaries() {
    let (mut host, _session, a) = setup(1);
    let mut counter = Counter::start(&mut host, &a, Live).unwrap();
    let mut blocks = vec![
        Block::Heading {
            level: 6,
            runs: vec![
                Run {
                    text: "co".into(),
                    bold: true,
                    italic: false,
                },
                Run {
                    text: "operate".into(),
                    bold: false,
                    italic: true,
                },
            ],
        },
        Block::Paragraph { runs: vec![] },
    ];
    host.edit("1", blocks.clone()).unwrap();
    assert_eq!(complete(&mut host, &mut counter, Live, 1), 1);
    if let Block::Heading { runs, .. } = &mut blocks[0] {
        runs[0].bold = false;
    }
    host.edit("1", blocks.clone()).unwrap();
    assert_eq!(complete(&mut host, &mut counter, Live, 1), 1);
    blocks.push(Block::PageBreak);
    host.edit("1", blocks).unwrap();
    assert_eq!(complete(&mut host, &mut counter, Live, 1), 1);
    assert_eq!(
        host.edit(
            "1",
            vec![Block::Heading {
                level: 7,
                runs: vec![]
            }]
        ),
        Err(Code::UnsupportedEntry)
    );
}

#[test]
fn lost_confirmation_blocks_publication_until_recovery() {
    let (mut host, _session, a) = setup(1);
    host.edit("1", body("already visible")).unwrap();
    host.history.submit();
    let mut c = Counter::start(&mut host, &a, Live).unwrap();
    assert_eq!(c.step(&mut host), Ok(None));
    host.history.uncertain = true;
    assert_eq!(c.step(&mut host), Err(Code::Unavailable));
    assert!(host.slots.is_empty());
    host.confirm().unwrap();
    assert_eq!(complete(&mut host, &mut c, Live, 1), 2);
}

#[test]
fn stale_expired_cancelled_and_revoked_passes_never_publish() {
    let (mut host, _session, a) = setup(3);
    let mut c = Counter::start(&mut host, &a, Live).unwrap();
    assert_eq!(c.step(&mut host), Ok(None));
    host.edit("1", body("changed")).unwrap();
    host.edit("1", body("changed again now")).unwrap();
    assert_eq!(complete(&mut host, &mut c, Live, 3), 7);
    c.refresh();
    assert_eq!(c.step(&mut host), Ok(None));
    host.advance(60);
    assert_eq!(c.step(&mut host), Err(Code::DeadlineExceeded));
    assert!(!c.busy());
    c.refresh();
    complete(&mut host, &mut c, Live, 0);
    c.refresh();
    c.step(&mut host).unwrap();
    c.stop(&mut host);
    assert!(host.slots.is_empty() && host.listeners.is_empty());
    let mut c = Counter::start(&mut host, &a, Live).unwrap();
    c.step(&mut host).unwrap();
    host.opening = None;
    assert_eq!(c.step(&mut host), Err(Code::Revoked));
    assert!(host.slots.is_empty() && host.listeners.is_empty());
    host.opening = Some(Opening::new(PROJECT));
    let fresh = host.session(&Window::default(), true);
    let mut c = Counter::start(&mut host, fresh.access.as_ref().unwrap(), Live).unwrap();
    complete(&mut host, &mut c, Live, 3);
}
