use super::*;
use crate::plugin_native::{
    fixture,
    wire::request::{Control, Request},
};
use crate::plugin_registry::{NativePermission::ProjectFilesRead, PermissionMode::Secure};
use std::time::Duration;

// Start supplies activation lifetimes and budget identities only. The opening owner
// checks registry-backed content authority before entering this delivery model.
fn reader(window: &Window, now: Instant) -> (fixture::Start, Lease) {
    let component = fixture::component(&[ProjectFilesRead]);
    let mut start = fixture::Start::in_document(&component, Secure, window.document(), now);
    let credential = start.attach();
    start.send(start.confirm(&credential)).unwrap();
    let lease = start
        .activation
        .control(&start.document, &credential, now)
        .unwrap();
    (start, lease)
}

fn receive(notices: &mut Notices, lease: &Lease, key: &str, now: Instant) -> (String, Change) {
    let id = notices.next(lease, key, now).unwrap().unwrap();
    let change = notices.take(lease, key, &id, now).unwrap();
    (id, change)
}

fn establish(
    notices: &mut Notices,
    requests: &mut Requests,
    lease: &Lease,
    now: Instant,
) -> String {
    let key = notices
        .subscribe(requests, lease, Mode::Live, 0, now)
        .unwrap();
    let (id, buffered) = receive(notices, lease, &key, now);
    notices.ack(requests, lease, &key, &id, now).unwrap();
    assert!(buffered.outline_changed);
    assert_eq!(buffered.changed_chapter_ids, None);
    key
}

#[test]
fn setup_buffers_initial_before_success_and_rejects_foreign_or_replayed_controls() {
    let now = Instant::now();
    let window = Window::default();
    let (_owner, lease) = reader(&window, now);
    let (_other, foreign) = reader(&window, now);
    let mut requests = Requests::default();
    let mut notices = Notices::default();
    let key = notices
        .subscribe(&mut requests, &lease, Mode::Live, 90, now)
        .unwrap();
    notices.notify(Mode::Live, 82, false, Some(&["edited".into()]));
    assert!(notices.next(&foreign, &key, now).is_err());
    let first = notices.next(&lease, &key, now).unwrap().unwrap();
    assert!(notices.take(&foreign, &key, &first, now).is_err());
    notices
        .ack(&mut requests, &lease, &key, &first, now)
        .unwrap();
    assert!(notices.listeners[&key].setup);
    assert_eq!(notices.next(&lease, &key, now).unwrap(), None);
    let buffered = notices.take(&lease, &key, &first, now).unwrap();
    assert_eq!(
        notices.take(&lease, &key, &first, now),
        Err(Code::InvalidInput)
    );
    notices.notify(
        Mode::Live,
        7,
        true,
        Some(&["removed".into(), "edited".into()]),
    );
    notices.notify(Mode::Live, 2, false, Some(&["added".into()]));
    notices.notify(Mode::Recorded, 99, true, None);
    assert!(notices
        .ack(&mut requests, &foreign, &key, &first, now)
        .is_err());
    assert!(notices.dispose(&mut requests, &foreign, &key, now).is_err());
    assert_eq!(notices.next(&lease, &key, now).unwrap(), None);
    notices
        .ack(&mut requests, &lease, &key, &first, now)
        .unwrap();
    assert!(!notices.listeners[&key].setup);
    let second = notices.next(&lease, &key, now).unwrap().unwrap();
    assert_ne!(first, second);
    let mut callbacks = vec![buffered];
    assert_eq!(
        callbacks[0],
        Change {
            version: 90,
            outline_changed: true,
            changed_chapter_ids: None
        }
    );
    assert_eq!(
        notices.take(&lease, &key, &first, now),
        Err(Code::InvalidInput)
    );
    callbacks.push(notices.take(&lease, &key, &second, now).unwrap());
    assert_eq!(
        callbacks[1],
        Change {
            version: 2,
            outline_changed: true,
            changed_chapter_ids: Some(BTreeSet::from([
                "added".into(),
                "edited".into(),
                "removed".into()
            ])),
        }
    );
    notices.notify(Mode::Live, 1, true, Some(&[]));
    notices
        .ack(&mut requests, &lease, &key, &first, now)
        .unwrap();
    assert_eq!(notices.next(&lease, &key, now).unwrap(), None);
    notices
        .ack(&mut requests, &lease, &key, &second, now)
        .unwrap();
    let (last, rename) = receive(&mut notices, &lease, &key, now);
    assert_eq!(rename.changed_chapter_ids, Some(BTreeSet::new()));
    notices.dispose(&mut requests, &lease, &key, now).unwrap();
    assert!(notices
        .ack(&mut requests, &lease, &key, &last, now)
        .is_err());
    assert!(notices.idle());
    assert_eq!(requests.outstanding(), 0);
}

#[test]
fn listener_failure_acknowledges_after_return_without_stopping_updates() {
    let now = Instant::now();
    let (_owner, lease) = reader(&Window::default(), now);
    let mut requests = Requests::default();
    let mut notices = Notices::default();
    let key = establish(&mut notices, &mut requests, &lease, now);
    notices.notify(Mode::Live, 1, false, Some(&[]));
    let (id, change) = receive(&mut notices, &lease, &key, now);
    let mut listener = |change: Change| -> Result<()> {
        assert_eq!(change.version, 1);
        notices.notify(Mode::Live, 2, true, Some(&[]));
        assert_eq!(notices.next(&lease, &key, now)?, None);
        Err(Code::Unavailable)
    };
    let outcome = listener(change);
    notices.ack(&mut requests, &lease, &key, &id, now).unwrap();
    assert_eq!(outcome, Err(Code::Unavailable));
    let (_, next) = receive(&mut notices, &lease, &key, now);
    assert_eq!(next.version, 2);
    notices.dispose(&mut requests, &lease, &key, now).unwrap();
    assert_eq!(requests.outstanding(), 0);
}

#[test]
fn burst_keeps_one_bounded_union_while_another_recipient_advances() {
    let now = Instant::now();
    let (_owner, lease) = reader(&Window::default(), now);
    let mut requests = Requests::default();
    let mut notices = Notices::default();
    let slow = establish(&mut notices, &mut requests, &lease, now);
    let fast = establish(&mut notices, &mut requests, &lease, now);
    notices.notify(Mode::Live, 1, false, Some(&["one".into()]));
    let (held, _) = receive(&mut notices, &lease, &slow, now);
    let (first, _) = receive(&mut notices, &lease, &fast, now);
    notices
        .ack(&mut requests, &lease, &fast, &first, now)
        .unwrap();
    for n in 1..=10_000 {
        let ids = [format!("chapter-{n}")];
        notices.notify(Mode::Live, n + 1, n == 3, Some(&ids));
        let pending = notices.listeners[&slow].pending.as_ref().unwrap();
        assert!(pending.id_bytes <= MAX_BYTES);
        if n <= 256 {
            assert_eq!(pending.ids.len(), n as usize);
            assert!(pending.ids.contains(&ids[0]));
        } else {
            assert!(pending.unknown && pending.ids.is_empty());
            assert_eq!(pending.id_bytes, 0);
        }
        let (id, change) = receive(&mut notices, &lease, &fast, now);
        assert_eq!(change.version, n + 1);
        assert_eq!(change.changed_chapter_ids, Some(BTreeSet::from(ids)));
        notices.ack(&mut requests, &lease, &fast, &id, now).unwrap();
    }
    assert_eq!(requests.outstanding(), 2);
    assert_eq!(notices.next(&lease, &slow, now).unwrap(), None);
    notices
        .ack(&mut requests, &lease, &slow, &held, now)
        .unwrap();
    let (id, combined) = receive(&mut notices, &lease, &slow, now);
    assert_eq!(
        combined,
        Change {
            version: 10_001,
            outline_changed: true,
            changed_chapter_ids: None
        }
    );
    notices.ack(&mut requests, &lease, &slow, &id, now).unwrap();
    assert_eq!(notices.next(&lease, &slow, now).unwrap(), None);
    for key in [slow, fast] {
        notices.dispose(&mut requests, &lease, &key, now).unwrap();
    }
    assert_eq!(requests.outstanding(), 0);
}

#[test]
fn exact_json_limit_counts_escapes_commas_duplicates_and_version_width() {
    let mut pending = Pending::default();
    let mut ids = ["\"\n".to_owned(), "é".to_owned()];
    let sample = Change {
        version: 9,
        outline_changed: false,
        changed_chapter_ids: Some(BTreeSet::from(ids.clone())),
    };
    let padding = MAX_BYTES - serde_json::to_vec(&sample).unwrap().len();
    ids[1].push_str(&"a".repeat(padding));
    pending.combine(9, false, Some(&ids));
    pending.combine(9, false, Some(&ids));
    assert!(!pending.unknown);
    let mut exact = Pending::default();
    exact.combine(9, false, Some(&ids));
    assert_eq!(
        serde_json::to_vec(&exact.into_change()).unwrap().len(),
        MAX_BYTES
    );
    pending.combine(10, false, Some(&[]));
    pending.combine(1, true, Some(&["small".into()]));
    assert_eq!(pending.into_change().changed_chapter_ids, None);
    let mut oversized = Pending::default();
    oversized.combine(0, false, Some(&["\n".repeat(MAX_BYTES)]));
    assert!(oversized.unknown);
    let mut unknown = Pending::default();
    unknown.combine(0, false, None);
    unknown.combine(1, false, Some(&ids));
    assert!(unknown.unknown);
}

#[test]
fn setup_uses_a_call_until_receipt_but_established_delivery_never_expires_or_resends() {
    let now = Instant::now();
    let (_owner, lease) = reader(&Window::default(), now);
    let mut requests = Requests::default();
    let mut notices = Notices::default();
    let key = notices
        .subscribe(&mut requests, &lease, Mode::Recorded, 5, now)
        .unwrap();
    let mut calls = Vec::new();
    for _ in 0..7 {
        calls.push(requests.reserve(&lease, Reservation::Capture, now).unwrap());
    }
    assert!(matches!(
        requests.reserve(&lease, Reservation::Capture, now),
        Err(Code::LimitExceeded)
    ));
    let (id, _) = receive(&mut notices, &lease, &key, now);
    assert!(matches!(
        requests.reserve(&lease, Reservation::Capture, now),
        Err(Code::LimitExceeded)
    ));
    notices.ack(&mut requests, &lease, &key, &id, now).unwrap();
    calls.push(requests.reserve(&lease, Reservation::Capture, now).unwrap());
    notices.notify(Mode::Recorded, 6, false, Some(&[]));
    let (id, _) = receive(&mut notices, &lease, &key, now);
    notices.ack(&mut requests, &lease, &key, &id, now).unwrap();
    for work in calls {
        requests.finish(&work, now).unwrap();
    }
    let late = notices
        .subscribe(&mut requests, &lease, Mode::Recorded, 6, now)
        .unwrap();
    let (expired, _) = receive(&mut notices, &lease, &late, now);
    let deadline = now + Duration::from_secs(10);
    notices.poll(&mut requests, deadline);
    assert!(notices
        .ack(&mut requests, &lease, &late, &expired, deadline)
        .is_err());
    assert_eq!(requests.outstanding(), 1);
    notices.notify(Mode::Recorded, 7, false, None);
    let id = notices.next(&lease, &key, deadline).unwrap().unwrap();
    let later = deadline + Duration::from_secs(3600);
    notices.poll(&mut requests, later);
    assert_eq!(notices.next(&lease, &key, later).unwrap(), None);
    assert_eq!(notices.take(&lease, &key, &id, later).unwrap().version, 7);
    notices.dispose(&mut requests, &lease, &key, later).unwrap();
    assert_eq!(requests.outstanding(), 0);
}

#[test]
fn subscriptions_share_activation_window_and_process_limits_across_openings() {
    let now = Instant::now();
    let mut requests = Requests::default();
    let mut openings = Vec::new();
    for _ in 0..2 {
        let window = Window::default();
        for _ in 0..4 {
            let (owner, lease) = reader(&window, now);
            let mut notices = Notices::default();
            for _ in 0..4 {
                notices
                    .subscribe(&mut requests, &lease, Mode::Live, 0, now)
                    .unwrap();
            }
            assert_eq!(
                notices.subscribe(&mut requests, &lease, Mode::Recorded, 0, now),
                Err(Code::LimitExceeded)
            );
            openings.push((owner, notices));
        }
        let (_owner, lease) = reader(&window, now);
        assert_eq!(
            Notices::default().subscribe(&mut requests, &lease, Mode::Live, 0, now),
            Err(Code::LimitExceeded)
        );
    }
    let (_owner, lease) = reader(&Window::default(), now);
    assert_eq!(
        Notices::default().subscribe(&mut requests, &lease, Mode::Live, 0, now),
        Err(Code::LimitExceeded)
    );
    assert_eq!(requests.outstanding(), 32);
    for (owner, mut notices) in openings {
        drop(owner);
        notices.poll(&mut requests, now);
        assert!(notices.idle());
    }
    assert_eq!(requests.outstanding(), 0);
}

#[test]
fn abort_failed_send_and_authority_loss_stop_only_the_affected_delivery() {
    let now = Instant::now();
    let window = Window::default();
    let mut requests = Requests::default();
    let mut notices = Notices::default();
    let (_owner, lease) = reader(&window, now);
    let survivor = establish(&mut notices, &mut requests, &lease, now);
    let failed = notices
        .subscribe(&mut requests, &lease, Mode::Live, 0, now)
        .unwrap();
    let lost = notices.next(&lease, &failed, now).unwrap().unwrap();
    // A failed send is terminal: the owner disposes rather than retrying.
    notices
        .dispose(&mut requests, &lease, &failed, now)
        .unwrap();
    assert!(notices.take(&lease, &failed, &lost, now).is_err());
    let mut start = fixture::Start::new();
    let credential = start.attach();
    start.send(start.confirm(&credential)).unwrap();
    let now = start.now;
    let other = start
        .activation
        .control(&start.document, &credential, now)
        .unwrap();
    let mut separate = Notices::default();
    let aborted = separate
        .subscribe(&mut requests, &other, Mode::Live, 0, now)
        .unwrap();
    let cancel = Request::Control {
        credential,
        request_id: aborted,
        operation: Control::Cancel,
    };
    requests
        .control(&mut start.activation, &start.document, cancel, now)
        .unwrap();
    separate.poll(&mut requests, now);
    assert!(separate.idle());
    for stop in ["reload", "revoke", "close"] {
        let (mut start, other) = reader(&window, now);
        let key = establish(&mut separate, &mut requests, &other, now);
        separate.notify(Mode::Live, 1, false, None);
        let id = separate.next(&other, &key, now).unwrap().unwrap();
        separate.notify(Mode::Live, 2, true, None);
        match stop {
            "reload" => start.document = window.document(),
            "revoke" => start.activation.revoke(),
            "close" => drop(start.opening.take()),
            _ => unreachable!(),
        }
        separate.poll(&mut requests, now);
        assert!(separate.take(&other, &key, &id, now).is_err());
        assert!(separate.idle());
        assert_eq!(requests.outstanding(), 1);
    }
    notices.notify(Mode::Live, 3, false, Some(&[]));
    let (_, change) = receive(&mut notices, &lease, &survivor, now);
    assert_eq!(change.version, 3);
    notices
        .dispose(&mut requests, &lease, &survivor, now)
        .unwrap();
    assert_eq!(requests.outstanding(), 0);
}
