//! Internal real-registry settings coordination. No IPC or plugin authority.
//!
//! Await settings shutdown before registry/runtime shutdown. Drop only closes
//! admission; it cannot keep an executor alive. One service-validity reader closes
//! idle associations after registry invalidation. Atomic checks also gate settings
//! actions independently of watcher progress. Lower-level successful writes do not
//! generate settings notifications.
//!
//! Close prevents reconciliation and discards pending deliveries. Callback selection
//! is ordered with close under the state mutex, but invocation is outside it. An
//! already-selected callback may start or finish after close returns. Awaited
//! shutdown also waits for that callback and its cleanup; close is not synchronous
//! callback revocation.
use super::{
    CommandResourceRevision, CommandResourceSettings, CommandResourceSettingsSnapshot,
    RegistryError, RegistryHandle, Result, ServiceValidityObserver,
};
use std::{
    collections::BTreeMap,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{Arc, Mutex, MutexGuard},
};
use std::{
    future::Future,
    pin::Pin,
    sync::atomic::{AtomicBool, Ordering},
};
use tokio::sync::{oneshot, Notify};

pub(crate) type SettingsWriteFuture =
    Pin<Box<dyn Future<Output = Result<CommandResourceSettingsSnapshot>> + Send>>;
pub(crate) type SettingsWriteExecutor = Arc<
    dyn Fn(CommandResourceRevision, CommandResourceSettings) -> SettingsWriteFuture + Send + Sync,
>;

/// Keep this minting capability inside the exclusive native write owner.
#[derive(Clone)]
pub(crate) struct SettingsWriteAuthority(Arc<()>);
impl SettingsWriteAuthority {
    pub(crate) fn new() -> Self {
        Self(Arc::new(()))
    }
    pub(crate) fn permit(&self) -> SettingsWritePermit {
        SettingsWritePermit {
            authority: self.0.clone(),
            used: AtomicBool::new(false),
        }
    }
}
/// Non-cloneable, association-bound and consumed before asynchronous execution.
pub(crate) struct SettingsWritePermit {
    authority: Arc<()>,
    used: AtomicBool,
}
struct GuardedWriter {
    authority: SettingsWriteAuthority,
    execute: SettingsWriteExecutor,
}

/// Identity is compared by allocation, not persisted revision or settings values.
#[derive(Clone, Debug)]
pub(crate) struct SettingsEpoch(Arc<()>);
impl PartialEq for SettingsEpoch {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for SettingsEpoch {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SettingsSnapshot {
    pub epoch: SettingsEpoch,
    pub saved: CommandResourceSettingsSnapshot,
}

/// A confirmed conflict remains a conflict even if its subsequent observation fails.
#[derive(Debug)]
pub(crate) enum SaveOutcome {
    Saved(Arc<SettingsSnapshot>),
    Conflict {
        error: RegistryError,
        current: Option<Arc<SettingsSnapshot>>,
        read_error: Option<RegistryError>,
    },
}

pub(crate) struct SettingsOwner {
    shared: Arc<Shared>,
}
#[derive(Clone)]
pub(crate) struct SettingsOperations {
    shared: Arc<Shared>,
}
/// Read/subscription access only. It cannot produce a write-capable handle.
#[derive(Clone)]
pub(crate) struct SettingsAssociation {
    shared: Arc<Shared>,
}
pub(crate) struct SettingsSubscription {
    shared: Arc<Shared>,
    id: u64,
}

type Observer = Arc<dyn Fn(Arc<SettingsSnapshot>) + Send + Sync>;
struct Subscriber {
    observer: Observer,
    in_progress: Option<Arc<SettingsSnapshot>>,
    latest: Option<Arc<SettingsSnapshot>>,
}
struct State {
    closed: bool,
    snapshot: Arc<SettingsSnapshot>,
    operations: usize,
    delivery_running: bool,
    watcher_running: bool,
    next_subscription: u64,
    subscribers: BTreeMap<u64, Subscriber>,
}
struct Shared {
    registry: RegistryHandle,
    writer: Option<GuardedWriter>,
    max_operations: usize,
    max_subscribers: usize,
    state: Mutex<State>,
    delivery: Notify,
    closed: Notify,
    drained: Notify,
    #[cfg(test)]
    fail_delivery_turn: std::sync::atomic::AtomicBool,
}
impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn close(&self) {
        let removed = {
            let mut state = self.lock();
            state.closed = true;
            std::mem::take(&mut state.subscribers)
        };
        // Wake before foreign cleanup. Destructors may reenter or panic. Drop
        // each subscriber separately so one panic cannot unwind through another.
        self.delivery.notify_one();
        self.closed.notify_waiters();
        for (_, subscriber) in removed {
            let _ = caught_panic(catch_unwind(AssertUnwindSafe(|| drop(subscriber))));
        }
    }
    // This includes the final callback Arc and rejected registration callbacks.
    // Never call it with a state guard held: captured destructors are foreign code.
    fn dispose_observer<T>(&self, value: T) {
        if caught_panic(catch_unwind(AssertUnwindSafe(|| drop(value)))) {
            self.close();
        }
    }
    // The atomic load is the ordering point. Never acquire registry locks here.
    fn is_open(&self, state: &State) -> bool {
        !state.closed && self.registry.is_service_valid()
    }
    fn select_read(&self, snapshot: Arc<SettingsSnapshot>) -> Result<Arc<SettingsSnapshot>> {
        let state = self.lock();
        if self.is_open(&state) {
            Ok(snapshot)
        } else {
            Err(closed())
        }
    }
    fn snapshot(&self, saved: CommandResourceSettingsSnapshot) -> Arc<SettingsSnapshot> {
        Arc::new(SettingsSnapshot {
            epoch: self.lock().snapshot.epoch.clone(),
            saved,
        })
    }
    fn reconcile(&self, snapshot: Arc<SettingsSnapshot>) {
        let inconsistent = {
            let mut state = self.lock();
            if !self.is_open(&state) || snapshot.saved.revision < state.snapshot.saved.revision {
                return;
            }
            if snapshot.saved.revision == state.snapshot.saved.revision {
                snapshot.saved.settings != state.snapshot.saved.settings
            } else {
                state.snapshot = snapshot.clone();
                for subscriber in state.subscribers.values_mut() {
                    subscriber.latest = Some(snapshot.clone());
                }
                self.delivery.notify_one();
                false
            }
        };
        if inconsistent {
            self.close();
        }
    }
    fn read_failure(&self, error: &RegistryError) {
        if matches!(
            error,
            RegistryError::Unavailable(_)
                | RegistryError::RecoveryRequired(_)
                | RegistryError::OutcomeUnknown(_)
        ) {
            self.close();
        }
    }
    fn reserve(self: &Arc<Self>) -> Result<OperationSlot> {
        let mut state = self.lock();
        if !self.is_open(&state) {
            return Err(closed());
        }
        if state.operations >= self.max_operations {
            return Err(RegistryError::LimitExceeded(
                "settings operation capacity".into(),
            ));
        }
        state.operations += 1;
        Ok(OperationSlot(self.clone()))
    }
    async fn drain(&self) {
        loop {
            let notified = self.drained.notified();
            // Register before checking, including on multithreaded runtimes.
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let state = self.lock();
                if state.operations == 0 && !state.delivery_running && !state.watcher_running {
                    return;
                }
            }
            notified.await;
        }
    }
}
// Even a panic in callback cleanup must not leave a live association with a
// dead delivery task. Construct this before spawn so unpolled task drop is safe.
struct DeliveryExit(Arc<Shared>);
impl Drop for DeliveryExit {
    fn drop(&mut self) {
        // Finish last, including if close itself unexpectedly unwinds.
        struct Finished<'a>(&'a Shared);
        impl Drop for Finished<'_> {
            fn drop(&mut self) {
                self.0.lock().delivery_running = false;
                self.0.drained.notify_waiters();
            }
        }
        let _finished = Finished(&self.0);
        self.0.close();
    }
}

// Own the reader before spawning, including when the future is never polled.
struct ValidityExit {
    shared: Arc<Shared>,
    observer: Option<ServiceValidityObserver>,
}
impl Drop for ValidityExit {
    fn drop(&mut self) {
        struct Finished<'a>(&'a Shared);
        impl Drop for Finished<'_> {
            fn drop(&mut self) {
                self.0.lock().watcher_running = false;
                self.0.drained.notify_waiters();
            }
        }
        let _finished = Finished(&self.shared);
        drop(self.observer.take());
        self.shared.close();
    }
}
async fn watch_validity(mut exit: ValidityExit) {
    let notified = exit.shared.closed.notified();
    tokio::pin!(notified);
    notified.as_mut().enable();
    if exit.shared.lock().closed {
        return;
    }
    let invalidated = exit.observer.as_mut().unwrap().invalidated();
    tokio::pin!(invalidated);
    std::future::poll_fn(|cx| {
        use std::{future::Future, task::Poll};
        if notified.as_mut().poll(cx).is_ready() || invalidated.as_mut().poll(cx).is_ready() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
}

// A custom panic payload can itself have a panicking destructor. Isolate that
// too. Only a second panicking payload must be leaked to stop recursive unwinding.
fn caught_panic(result: std::thread::Result<()>) -> bool {
    match result {
        Ok(()) => false,
        Err(payload) => {
            if let Err(nested) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
                std::mem::forget(nested);
            }
            true
        }
    }
}

struct OperationSlot(Arc<Shared>);
impl Drop for OperationSlot {
    fn drop(&mut self) {
        self.0.lock().operations -= 1;
        self.0.drained.notify_waiters();
    }
}
fn closed() -> RegistryError {
    RegistryError::Unavailable("settings association closed; explicit reattachment required".into())
}

impl SettingsOwner {
    /// Requires a running supplied Tokio runtime. No guessed settings are exposed.
    pub(crate) async fn start(
        registry: RegistryHandle,
        max_operations: usize,
        max_subscribers: usize,
    ) -> Result<Self> {
        Self::start_inner(registry, max_operations, max_subscribers, None).await
    }
    pub(crate) async fn start_guarded(
        registry: RegistryHandle,
        max_operations: usize,
        max_subscribers: usize,
        authority: SettingsWriteAuthority,
        execute: SettingsWriteExecutor,
    ) -> Result<Self> {
        Self::start_inner(
            registry,
            max_operations,
            max_subscribers,
            Some(GuardedWriter { authority, execute }),
        )
        .await
    }
    async fn start_inner(
        registry: RegistryHandle,
        max_operations: usize,
        max_subscribers: usize,
        writer: Option<GuardedWriter>,
    ) -> Result<Self> {
        if max_operations == 0 || max_subscribers == 0 {
            return Err(RegistryError::InvalidInput(
                "settings capacities must be positive".into(),
            ));
        }
        let observer = registry.observe_validity()?;
        let saved = registry.read_command_resource_settings().await?;
        let shared = Arc::new(Shared {
            registry,
            writer,
            max_operations,
            max_subscribers,
            state: Mutex::new(State {
                closed: false,
                snapshot: Arc::new(SettingsSnapshot {
                    epoch: SettingsEpoch(Arc::new(())),
                    saved,
                }),
                operations: 0,
                delivery_running: true,
                watcher_running: true,
                next_subscription: 0,
                subscribers: BTreeMap::new(),
            }),
            delivery: Notify::new(),
            closed: Notify::new(),
            drained: Notify::new(),
            #[cfg(test)]
            fail_delivery_turn: std::sync::atomic::AtomicBool::new(false),
        });
        {
            let state = shared.lock();
            if !shared.is_open(&state) {
                return Err(closed());
            }
        }
        tokio::spawn(watch_validity(ValidityExit {
            shared: shared.clone(),
            observer: Some(observer),
        }));
        tokio::spawn(deliver(DeliveryExit(shared.clone())));
        Ok(Self { shared })
    }
    pub(crate) fn operations(&self) -> SettingsOperations {
        SettingsOperations {
            shared: self.shared.clone(),
        }
    }
    pub(crate) fn association(&self) -> SettingsAssociation {
        SettingsAssociation {
            shared: self.shared.clone(),
        }
    }
    pub(crate) fn close(&self) {
        self.shared.close();
    }
    pub(crate) async fn shutdown(self) {
        self.close();
        self.shared.drain().await;
    }
}
impl Drop for SettingsOwner {
    fn drop(&mut self) {
        self.shared.close();
    }
}
impl SettingsOperations {
    pub(crate) fn guarded_by(&self, authority: &SettingsWriteAuthority) -> bool {
        self.shared
            .writer
            .as_ref()
            .is_some_and(|writer| Arc::ptr_eq(&writer.authority.0, &authority.0))
    }
    /// Construction-time proof binding the settings reader to an exact registry
    /// service. Equal persisted revisions do not establish that association.
    pub(crate) async fn guarded_registry_stamp(
        &self,
        authority: &SettingsWriteAuthority,
    ) -> Result<super::EnablementStamp> {
        if !self.guarded_by(authority) {
            return Err(RegistryError::InvalidInput(
                "broker write authority mismatch".into(),
            ));
        }
        let slot = self.shared.reserve()?;
        let shared = self.shared.clone();
        let (send, receive) = oneshot::channel();
        tokio::spawn(async move {
            let _slot = slot;
            let result = shared.registry.read_enablement().await;
            if let Err(error) = &result {
                shared.read_failure(error);
            }
            let _ = send.send(result.map(|snapshot| snapshot.stamp));
        });
        receive.await.unwrap_or_else(|_| Err(closed()))
    }
    pub(crate) async fn read(&self) -> Result<Arc<SettingsSnapshot>> {
        let slot = self.shared.reserve()?;
        let shared = self.shared.clone();
        let (send, receive) = oneshot::channel();
        tokio::spawn(async move {
            let _slot = slot;
            let result = shared.registry.read_command_resource_settings().await;
            let result = match result {
                Ok(saved) => {
                    let snapshot = shared.snapshot(saved);
                    shared.reconcile(snapshot.clone());
                    shared.select_read(snapshot)
                }
                Err(error) => {
                    shared.read_failure(&error);
                    Err(error)
                }
            };
            let _ = send.send(result);
        });
        receive.await.unwrap_or_else(|_| Err(closed()))
    }
    pub(crate) async fn save(
        &self,
        expected_revision: CommandResourceRevision,
        settings: CommandResourceSettings,
    ) -> Result<SaveOutcome> {
        self.save_inner(expected_revision, settings, None).await
    }
    pub(crate) async fn save_permitted(
        &self,
        expected_revision: CommandResourceRevision,
        settings: CommandResourceSettings,
        permit: SettingsWritePermit,
    ) -> Result<SaveOutcome> {
        self.save_inner(expected_revision, settings, Some(permit))
            .await
    }
    async fn save_inner(
        &self,
        expected_revision: CommandResourceRevision,
        settings: CommandResourceSettings,
        permit: Option<SettingsWritePermit>,
    ) -> Result<SaveOutcome> {
        match (&self.shared.writer, permit) {
            (Some(writer), Some(permit))
                if Arc::ptr_eq(&writer.authority.0, &permit.authority)
                    && !permit.used.swap(true, Ordering::AcqRel) => {}
            (None, None) => {}
            _ => {
                return Err(RegistryError::InvalidInput(
                    "broker write permit required".into(),
                ))
            }
        }
        let slot = self.shared.reserve()?;
        let shared = self.shared.clone();
        let (send, receive) = oneshot::channel();
        tokio::spawn(async move {
            let _slot = slot;
            let result = if let Some(writer) = &shared.writer {
                (writer.execute)(expected_revision, settings).await
            } else {
                shared
                    .registry
                    .set_command_resource_settings(expected_revision, settings)
                    .await
            };
            let outcome = match result {
                Ok(saved) => {
                    let snapshot = shared.snapshot(saved);
                    shared.reconcile(snapshot.clone());
                    Ok(SaveOutcome::Saved(snapshot))
                }
                Err(error @ RegistryError::Conflict(_)) => {
                    // This read is a later observation, not the conflicting transaction.
                    let can_read = {
                        let state = shared.lock();
                        shared.is_open(&state)
                    };
                    let observation = if can_read {
                        shared.registry.read_command_resource_settings().await
                    } else {
                        Err(closed())
                    };
                    match observation {
                        Ok(saved) => {
                            let snapshot = shared.snapshot(saved);
                            shared.reconcile(snapshot.clone());
                            let (current, read_error) = match shared.select_read(snapshot) {
                                Ok(snapshot) => (Some(snapshot), None),
                                Err(error) => (None, Some(error)),
                            };
                            Ok(SaveOutcome::Conflict {
                                error,
                                current,
                                read_error,
                            })
                        }
                        Err(read_error) => {
                            shared.close();
                            Ok(SaveOutcome::Conflict {
                                error,
                                current: None,
                                read_error: Some(read_error),
                            })
                        }
                    }
                }
                Err(error) => {
                    // In particular, never reread a store poisoned by OutcomeUnknown.
                    shared.read_failure(&error);
                    Err(error)
                }
            };
            let _ = send.send(outcome);
        });
        receive.await.unwrap_or_else(|_| {
            Err(RegistryError::completion_unknown(
                "settings completion lost; controlled recovery required".into(),
            ))
        })
    }
}
impl SettingsAssociation {
    /// Resolves for this exact settings-service lifetime, including settings-only
    /// closure while the registry remains healthy. It does not await draining.
    pub(crate) async fn closed(&self) {
        let notified = self.shared.closed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if self.shared.lock().closed {
            return;
        }
        notified.await;
    }

    pub(crate) fn is_closed(&self) -> bool {
        let state = self.shared.lock();
        !self.shared.is_open(&state)
    }
    pub(crate) async fn read(&self) -> Result<Arc<SettingsSnapshot>> {
        SettingsOperations {
            shared: self.shared.clone(),
        }
        .read()
        .await
    }
    pub(crate) fn subscribe(
        &self,
        observer: impl Fn(Arc<SettingsSnapshot>) + Send + Sync + 'static,
    ) -> Result<SettingsSubscription> {
        let observer: Observer = Arc::new(observer);
        let result = (|| {
            let mut state = self.shared.lock();
            if !self.shared.is_open(&state) {
                return Err(closed());
            }
            if state.subscribers.len() >= self.shared.max_subscribers {
                return Err(RegistryError::LimitExceeded(
                    "settings subscriber capacity".into(),
                ));
            }
            let id = state.next_subscription;
            state.next_subscription = id.checked_add(1).ok_or_else(|| {
                RegistryError::LimitExceeded("settings subscriber identity exhausted".into())
            })?;
            let latest = Some(state.snapshot.clone());
            state.subscribers.insert(
                id,
                Subscriber {
                    observer: observer.clone(),
                    in_progress: None,
                    latest,
                },
            );
            self.shared.delivery.notify_one();
            Ok(SettingsSubscription {
                shared: self.shared.clone(),
                id,
            })
        })();
        self.shared.dispose_observer(observer);
        result
    }
}
impl SettingsSubscription {
    /// Only the exact in-progress epoch/revision can release delivery capacity.
    pub(crate) fn acknowledge(
        &self,
        epoch: &SettingsEpoch,
        revision: CommandResourceRevision,
    ) -> bool {
        let mut state = self.shared.lock();
        let Some(subscriber) = state.subscribers.get_mut(&self.id) else {
            return false;
        };
        if !subscriber
            .in_progress
            .as_ref()
            .is_some_and(|s| &s.epoch == epoch && s.saved.revision == revision)
        {
            return false;
        }
        subscriber.in_progress = None;
        self.shared.delivery.notify_one();
        true
    }
}
impl Drop for SettingsSubscription {
    fn drop(&mut self) {
        let removed = self.shared.lock().subscribers.remove(&self.id);
        self.shared.dispose_observer(removed);
    }
}

/// One service task, not a task/closure per notification or subscription. A turn
/// visits only identities present at its start. Reentrant churn waits for a yield.
async fn deliver(exit: DeliveryExit) {
    let shared = &exit.0;
    loop {
        shared.delivery.notified().await;
        #[cfg(test)]
        assert!(
            !shared
                .fail_delivery_turn
                .swap(false, std::sync::atomic::Ordering::SeqCst),
            "injected delivery turn panic"
        );
        let ids = {
            let state = shared.lock();
            if !shared.is_open(&state) {
                break;
            }
            state.subscribers.keys().copied().collect::<Vec<_>>()
        };
        for id in ids {
            let next = {
                let mut state = shared.lock();
                if !shared.is_open(&state) {
                    break;
                }
                state.subscribers.get_mut(&id).and_then(|subscriber| {
                    if subscriber.in_progress.is_some() {
                        return None;
                    }
                    subscriber.latest.take().map(|snapshot| {
                        subscriber.in_progress = Some(snapshot.clone());
                        (subscriber.observer.clone(), snapshot)
                    })
                })
            };
            if let Some((observer, snapshot)) = next {
                if caught_panic(catch_unwind(AssertUnwindSafe(|| observer(snapshot)))) {
                    let removed = shared.lock().subscribers.remove(&id);
                    shared.dispose_observer(removed);
                }
                shared.dispose_observer(observer);
            }
        }
        tokio::task::yield_now().await;
    }
}

#[cfg(test)]
#[path = "command_resource_settings_tests.rs"]
mod tests;
