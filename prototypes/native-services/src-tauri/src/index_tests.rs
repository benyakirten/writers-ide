use super::*;
use crate::plugin_native::{fixture, host::Role, tests::attach, wire::request::Control};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

fn list_host() -> (Host, String) {
    let host = Host::default();
    attach(&host);
    let (_, attempt_id, credential) = attach(&host);
    host.lock()
        .lifecycle(Request::Confirm {
            attempt_id,
            credential: credential.clone(),
        })
        .unwrap();
    (host, credential)
}

fn start(host: &Host, key: &str, channel: Channel<Value>) -> Notice {
    let mut state = host.lock();
    let work = state
        .subscribe(fixture::request(key, Service::SubscribeIndex))
        .unwrap();
    state
        .start_subscription(&work, "1", &channel)
        .unwrap()
        .unwrap()
}

fn take(key: &str, id: &str) -> Request {
    Request::TakeIndex {
        credential: key.into(),
        request_id: "1".into(),
        delivery_id: id.into(),
    }
}

fn ack(key: &str, id: &str) -> Request {
    Request::AckIndex {
        credential: key.into(),
        request_id: "1".into(),
        delivery_id: id.into(),
    }
}

#[test]
fn changes_during_setup_preserve_initial_and_only_latest_without_advancing_on_stale_receipts() {
    let (host, key) = list_host();
    let first = start(&host, &key, Channel::new(|_| Ok(())));
    assert!(first.message.get("status").is_none());
    let mut state = host.lock();
    let mut queued = Vec::new();
    for revision in 1..=10_000 {
        state
            .index
            .publish(
                Snapshot {
                    revision,
                    reconciling: false,
                },
                &mut queued,
            )
            .unwrap();
    }
    assert!(queued.is_empty());
    assert_eq!(state.index.peak, 2);
    assert!(state.acknowledge(ack(&key, &first.id)).unwrap().is_none());
    assert!(!state.index.entries[0].established);
    assert_eq!(state.take(take("wrong", &first.id)), Err(Code::Revoked));
    let initial = fixture::parse(state.take(take(&key, &first.id)).unwrap());
    assert_eq!(initial["result"]["status"]["revision"], "0");
    assert_eq!(state.take(take(&key, &first.id)), Err(Code::InvalidInput));
    let next = state.acknowledge(ack(&key, &first.id)).unwrap().unwrap();
    assert!(state.index.entries[0].established);
    assert_ne!(next.id, first.id);
    let latest = fixture::parse(state.take(take(&key, &next.id)).unwrap());
    assert_eq!(latest["result"]["status"]["revision"], "10000");
    state
        .index
        .publish(
            Snapshot {
                revision: 10_000,
                reconciling: true,
            },
            &mut queued,
        )
        .unwrap();
    assert!(state.acknowledge(ack(&key, &first.id)).unwrap().is_none());
    let readiness = state.acknowledge(ack(&key, &next.id)).unwrap().unwrap();
    let status = fixture::parse(state.take(take(&key, &readiness.id)).unwrap());
    assert_eq!(status["result"]["status"]["reconciling"], true);
    assert!(state
        .acknowledge(ack(&key, &readiness.id))
        .unwrap()
        .is_none());
    assert!(state.index.entries[0].current.is_none());
}

#[test]
fn failed_notice_releases_only_its_registration_and_revocation_suppresses_a_queued_notice() {
    let (host, key) = list_host();
    let channel = Channel::new(|_| Err(tauri::Error::AssetNotFound("fixture".into())));
    let failed = start(&host, &key, channel);
    assert_eq!(host.notify(failed), Err(Code::Unavailable));
    assert_eq!(host.lock().index.count(), 0);
    let count = Arc::new(AtomicUsize::new(0));
    let observer = count.clone();
    let channel = Channel::new(move |_| {
        observer.fetch_add(1, Ordering::Relaxed);
        Ok(())
    });
    let notice = start(&host, &key, channel);
    let id = notice.id.clone();
    host.reset(Role::Workspace, None, false);
    host.notify(notice).unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 0);
    assert_eq!(host.lock().take(take(&key, &id)), Err(Code::Revoked));
    assert_eq!(host.lock().index.count(), 0);
}

#[test]
fn setup_deadline_and_disposal_release_pending_payloads() {
    for expired in [false, true] {
        let (host, key) = list_host();
        let initial = start(&host, &key, Channel::new(|_| Ok(())));
        let mut state = host.lock();
        if expired {
            state
                .requests
                .poll(Instant::now() + Duration::from_secs(11));
            assert_eq!(
                state.take(take(&key, &initial.id)),
                Err(Code::DeadlineExceeded)
            );
        } else {
            state
                .control(Request::Control {
                    credential: key.clone(),
                    request_id: "1".into(),
                    operation: Control::Dispose,
                })
                .unwrap();
            assert_eq!(state.take(take(&key, &initial.id)), Err(Code::Cancelled));
        }
        let retired = state.retire_stopped();
        assert_eq!(retired.len(), 1);
        assert_eq!(state.index.count(), 0);
        assert_eq!(state.take(take(&key, &initial.id)), Err(Code::InvalidInput));
        drop(state);
        drop(retired);
    }
}
