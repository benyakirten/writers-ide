//! Deterministic polling of the actual watcher with real validity-reader ownership.
use super::*;
use std::{
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    task::{Context, Wake, Waker},
};

#[derive(Default)]
struct WakeCount(AtomicUsize);
impl Wake for WakeCount {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

async fn final_broadcasts_at(target: WatcherPhase) {
    let f = Fixture::start().await;
    // Retire the independently scheduled tasks before manually driving another
    // lifetime through the same watcher implementation. No timer can rescue it.
    f.broker.shutdown().await;
    assert!(f.broker.cleanup_succeeded());
    let observer = f.session.handle.observe_validity().unwrap();
    {
        let mut state = f.broker.lock();
        state.stopping = false;
        state.watcher = true;
        state.scheduler = true;
    }
    {
        let watcher_exit = BackgroundExit::new(&f.broker, true, Some(observer));
        let mut scheduler_exit = Some(BackgroundExit::new(&f.broker, false, None));
        let armed = Arc::new(AtomicBool::new(false));
        let hook_armed = armed.clone();
        let broker = f.broker.clone();
        let phase = move |at| {
            if at == target && hook_armed.swap(false, Ordering::SeqCst) {
                broker.stop_admission();
                broker.tick(Instant::now());
                let mut exit = scheduler_exit.take().expect("one final scheduler exit");
                exit.normal = true;
                drop(exit);
            }
        };
        let watcher = watch_validity(watcher_exit, f.broker.changed.clone(), phase);
        tokio::pin!(watcher);
        let wakes = Arc::new(WakeCount::default());
        let waker = Waker::from(wakes.clone());
        let mut cx = Context::from_waker(&waker);
        assert!(watcher.as_mut().poll(&mut cx).is_pending());
        assert!(f.broker.lock().watcher);

        // Service exactly one ordinary wake. Final broadcasts occur after its
        // old notification completes, with no queued wake left to hide the race.
        f.broker.changed.notify_waiters();
        assert_eq!(wakes.0.swap(0, Ordering::SeqCst), 1);
        armed.store(true, Ordering::SeqCst);
        let result = watcher.as_mut().poll(&mut cx);
        assert!(!armed.load(Ordering::SeqCst), "phase hook must run");
        assert_eq!(wakes.0.load(Ordering::SeqCst), 0);
        assert!(
            result.is_ready(),
            "final broadcasts must complete the watcher without an unsolicited repoll"
        );
    }
    assert!(f.broker.cleanup_succeeded());
    // The settings watcher still holds one of the eight reader slots.
    let mut readers = Vec::new();
    for _ in 0..7 {
        readers.push(f.session.handle.observe_validity().unwrap());
    }
    assert!(f.session.handle.observe_validity().is_err());
    drop(readers);
    f.stop().await;
}

#[test]
fn final_stop_broadcasts_before_notification_creation_cannot_strand_watcher() {
    run(final_broadcasts_at(WatcherPhase::BeforeNotification));
}

#[test]
fn final_stop_broadcasts_before_notification_poll_cannot_strand_watcher() {
    run(final_broadcasts_at(WatcherPhase::BeforeNotificationPoll));
}

#[test]
fn awaited_shutdown_releases_validity_reader_before_watcher_completion() {
    run(async {
        let f = Fixture::start().await;
        let mut readers = Vec::new();
        // Settings and broker each own one admitted validity reader.
        for _ in 0..6 {
            readers.push(f.session.handle.observe_validity().unwrap());
        }
        assert!(f.session.handle.observe_validity().is_err());
        f.broker.shutdown().await;
        assert!(f.broker.cleanup_succeeded());
        readers.push(f.session.handle.observe_validity().unwrap());
        assert!(f.session.handle.observe_validity().is_err());
        f.settings.shutdown().await;
        readers.push(f.session.handle.observe_validity().unwrap());
        assert!(f.session.handle.observe_validity().is_err());
        drop(readers);
        f.session.owner.shutdown().await.unwrap();
    });
}
