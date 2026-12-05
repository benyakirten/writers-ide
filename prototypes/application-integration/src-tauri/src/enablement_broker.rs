//! Exclusive native enablement admission owner for the isolated fixture.
use crate::plugin_registry::command_resource_settings::SettingsWriteAuthority;
use crate::plugin_registry::{EnablementStamp, RegistryHandle};
use crate::{
    enablement_catalog::{self, CapturedCatalog},
    enablement_wire::{self as protocol, *},
    owned::random_marker,
    policy::{Host, Role},
    wire::Reply,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tauri::ipc::Channel;
use tokio::sync::Notify;

#[path = "enablement_broker_faults.rs"]
pub(crate) mod faults;
#[path = "enablement_broker_operations.rs"]
mod operations;
#[path = "enablement_broker_participants.rs"]
mod participants;
#[cfg(test)]
#[path = "enablement_broker_tests.rs"]
mod tests;

const REVIEW_TTL: Duration = Duration::from_secs(60);
const PREPARE_TTL: Duration = Duration::from_secs(5);
const REPORT_TTL: Duration = Duration::from_secs(10);
const RECEIPT_TTL: Duration = Duration::from_secs(600);
const ESSENTIAL_RESERVE: usize = 320 * 1024;
const NORMAL_CAP: usize = TOTAL_CAP - ESSENTIAL_RESERVE;
const EXECUTION_SCRATCH: usize = 6 * 1024 * 1024;

pub(crate) struct EnablementBroker {
    registry: RegistryHandle,
    runtime: tokio::runtime::Handle,
    pub(crate) authority: Arc<Host>,
    writer: SettingsWriteAuthority,
    service: String,
    state: Mutex<BrokerState>,
    changed: Arc<Notify>,
    controls: tokio::sync::Semaphore,
    establishments: tokio::sync::Semaphore,
    essentials: tokio::sync::Semaphore,
    faults: Option<faults::Faults>,
}
struct BrokerState {
    stopping: bool,
    invalid: bool,
    generation: i64,
    revision: String,
    catalog: Arc<CapturedCatalog>,
    members: BTreeMap<String, Member>,
    manager_highwater: BTreeMap<String, i64>,
    review: Option<Arc<Review>>,
    lane: Option<String>,
    receipts: VecDeque<Receipt>,
    tasks: usize,
    watcher: bool,
    scheduler: bool,
    cleanup_failed: bool,
    dirty: bool,
    reserved: Arc<std::sync::atomic::AtomicUsize>,
    transport_reserved: usize,
    waiters: std::collections::BTreeSet<(String, String)>,
    automatic_sequence: i64,
}
struct Member {
    session: String,
    attachment: Option<String>,
    attachment_retired: bool,
    events: Option<Arc<Channel<String>>>,
    lease: Instant,
    initial_deadline: Instant,
    observation: Option<Arc<Observation>>,
    observed_attachment: Option<String>,
    refresh_required: bool,
    retirement_generation: Option<i64>,
    observation_fault: bool,
    status_sequence: i64,
    status_acked: i64,
    status_deadline: Instant,
    generation: i64,
    issued: i64,
    retired: i64,
    synchronized: i64,
    sync_challenge: Option<String>,
    sync_expected: i64,
    retire_acked: Option<(String, i64)>,
    structural: i64,
    tickets: BTreeMap<String, Ticket>,
    prepared: Option<Prepared>,
    last_action: Option<String>,
    available: bool,
}
struct Ticket {
    sequence: i64,
    project: String,
    opening: Option<String>,
    state: OpeningState,
    deadline: Instant,
}
struct Prepared {
    action: String,
    attachment: String,
    sequence: i64,
    generation: i64,
    accepted: Option<bool>,
    deadline: Instant,
    targets: Value,
    applied: Option<ApplicationReport>,
    dispatched: bool,
    report_deadline: Option<Instant>,
}
struct Review {
    id: String,
    manager: String,
    request: Value,
    plan: Value,
    capture: Arc<CapturedCatalog>,
    members: BTreeMap<String, (String, String, i64)>,
    generation: i64,
    expires: Instant,
    policy: Option<RetryPolicy>,
}
struct Receipt {
    manager: String,
    sequence: i64,
    payload: String,
    action: String,
    admission: &'static str,
    operation: Value,
    durable: Value,
    runtime: Value,
    completed: Option<Instant>,
}
struct BackgroundExit {
    broker: std::sync::Weak<EnablementBroker>,
    watcher: bool,
    observer: Option<crate::plugin_registry::ServiceValidityObserver>,
    normal: bool,
}
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum WatcherPhase {
    BeforeNotification,
    BeforeNotificationPoll,
}

async fn watch_validity(
    mut watcher_exit: BackgroundExit,
    wake: Arc<Notify>,
    #[cfg(test)] mut phase: impl FnMut(WatcherPhase),
) {
    enum WaitResult {
        Finished,
        Woken,
    }
    {
        let invalidated = watcher_exit
            .observer
            .as_mut()
            .expect("watcher observer")
            .invalidated();
        tokio::pin!(invalidated);
        loop {
            #[cfg(test)]
            phase(WatcherPhase::BeforeNotification);
            // Arm before inspecting state so broadcasts cannot fall between a
            // stale condition check and creation of the next notification.
            let notified = wake.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let result = std::future::poll_fn(|cx| {
                use std::{future::Future, task::Poll};
                let Some(broker) = watcher_exit.broker.upgrade() else {
                    return Poll::Ready(WaitResult::Finished);
                };
                let stopping = broker.lock().stopping;
                if stopping {
                    return Poll::Ready(WaitResult::Finished);
                }
                if invalidated.as_mut().poll(cx).is_ready() {
                    broker.invalidate("service-retired");
                    return Poll::Ready(WaitResult::Finished);
                }
                #[cfg(test)]
                phase(WatcherPhase::BeforeNotificationPoll);
                notified.as_mut().poll(cx).map(|()| WaitResult::Woken)
            })
            .await;
            match result {
                WaitResult::Finished => break,
                WaitResult::Woken => continue,
            }
        }
    }
    watcher_exit.normal = true;
    drop(watcher_exit);
}

impl BackgroundExit {
    fn new(
        broker: &Arc<EnablementBroker>,
        watcher: bool,
        observer: Option<crate::plugin_registry::ServiceValidityObserver>,
    ) -> Self {
        Self {
            broker: Arc::downgrade(broker),
            watcher,
            observer,
            normal: false,
        }
    }
}
impl Drop for BackgroundExit {
    fn drop(&mut self) {
        // Release the admitted reader before publishing watcher completion.
        drop(self.observer.take());
        if let Some(broker) = self.broker.upgrade() {
            let mut state = broker.lock();
            if self.watcher {
                state.watcher = false;
            } else {
                state.scheduler = false;
            }
            if !self.normal {
                state.cleanup_failed = true;
                state.invalid = true;
                state.review = None;
                for member in state.members.values_mut() {
                    member.available = false;
                    if let Some(prepared) = &mut member.prepared {
                        prepared.accepted = Some(false);
                    }
                }
            }
            drop(state);
            broker.changed.notify_waiters();
        }
    }
}
impl Drop for EnablementBroker {
    fn drop(&mut self) {
        // Background tasks hold only Weak references while idle. Owner loss must
        // wake the validity task so its charged reader does not leak indefinitely.
        self.changed.notify_waiters();
    }
}
impl Receipt {
    fn value(&self) -> Value {
        json!({"action":self.action,"sequence":self.sequence.to_string(),"admission":self.admission,"operation":self.operation,"durable":self.durable,"runtime":self.runtime,"terminal":self.completed.is_some()})
    }
}
impl EnablementBroker {
    pub(crate) async fn start(
        registry: RegistryHandle,
        authority: Arc<Host>,
        writer: SettingsWriteAuthority,
    ) -> Reply<Arc<Self>> {
        Self::start_inner(registry, authority, writer, false).await
    }
    pub(crate) async fn start_faults(
        registry: RegistryHandle,
        authority: Arc<Host>,
        writer: SettingsWriteAuthority,
    ) -> Reply<Arc<Self>> {
        Self::start_inner(registry, authority, writer, true).await
    }
    async fn start_inner(
        registry: RegistryHandle,
        authority: Arc<Host>,
        writer: SettingsWriteAuthority,
        campaign_faults: bool,
    ) -> Reply<Arc<Self>> {
        if !authority.operations.guarded_by(&writer) {
            return Err(fail("guarded-settings-required"));
        }
        let observer = registry
            .observe_validity()
            .map_err(|_| fail("unavailable"))?;
        let catalog = enablement_catalog::capture(&registry)
            .await
            .map_err(|_| fail("catalog-unavailable"))?;
        let settings_stamp = authority
            .operations
            .guarded_registry_stamp(&writer)
            .await
            .map_err(|_| fail("guarded-settings-unavailable"))?;
        if !registry.is_service_valid() || !catalog.durable.stamp.same_provenance(&settings_stamp) {
            return Err(fail("guarded-settings-service-mismatch"));
        }
        protocol::encode(&catalog.planning["catalog"], 2 * 1024 * 1024)?;
        protocol::encode(&catalog.planning, 4 * 1024 * 1024)?;
        let revision = catalog.durable.stamp.revision().value().to_string();
        let broker = Arc::new(Self {
            registry,
            runtime: tokio::runtime::Handle::current(),
            authority,
            writer,
            service: random_marker(),
            state: Mutex::new(BrokerState {
                stopping: false,
                invalid: false,
                generation: 0,
                revision,
                catalog: Arc::new(catalog),
                members: BTreeMap::new(),
                manager_highwater: BTreeMap::new(),
                review: None,
                lane: None,
                receipts: VecDeque::new(),
                tasks: 0,
                watcher: true,
                scheduler: true,
                cleanup_failed: false,
                dirty: false,
                reserved: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
                transport_reserved: 0,
                waiters: std::collections::BTreeSet::new(),
                automatic_sequence: 0,
            }),
            changed: Arc::new(Notify::new()),
            controls: tokio::sync::Semaphore::new(16),
            establishments: tokio::sync::Semaphore::new(4),
            essentials: tokio::sync::Semaphore::new(16),
            faults: campaign_faults.then(faults::Faults::default),
        });
        let mut scheduler_exit = BackgroundExit::new(&broker, false, None);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(100));
                let Some(broker) = scheduler_exit.broker.upgrade() else {
                    break;
                };
                broker.tick(Instant::now());
                broker.maybe_automatic();
                let stopping = broker.lock().stopping;
                if stopping {
                    break;
                }
            }
            scheduler_exit.normal = true;
            drop(scheduler_exit);
        });
        let watcher_exit = BackgroundExit::new(&broker, true, Some(observer));
        let wake = broker.changed.clone();
        tokio::spawn(watch_validity(
            watcher_exit,
            wake,
            #[cfg(test)]
            |_| {},
        ));
        Ok(broker)
    }
    fn lock(&self) -> MutexGuard<'_, BrokerState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn invalidate(&self, reason: &str) {
        let (source, channels) = {
            let mut state = self.lock();
            state.invalid = true;
            state.generation = state.generation.saturating_add(1);
            state.review = None;
            let channels = state
                .members
                .values_mut()
                .filter_map(|member| {
                    member.available = false;
                    if let Some(prepared) = &mut member.prepared {
                        prepared.accepted = Some(false);
                    }
                    member.events.clone()
                })
                .collect::<Vec<_>>();
            (state.generation.to_string(), channels)
        };
        self.changed.notify_waiters();
        for channel in channels {
            let _ = self.send(&channel, json!({"version":1,"kind":"invalidate","service":self.service,"source":source,"reason":reason}));
        }
    }
    pub(crate) fn cleanup_succeeded(&self) -> bool {
        let state = self.lock();
        state.stopping
            && state.tasks == 0
            && !state.watcher
            && !state.scheduler
            && !state.cleanup_failed
    }
    fn usable(&self, state: &BrokerState) -> Reply<()> {
        if state.stopping || state.invalid || !self.registry.is_service_valid() {
            return Err(fail("unavailable"));
        }
        Ok(())
    }
    /// Register after Host::register and before exposing the workspace document.
    pub(crate) fn register(&self, label: &str) -> Reply<()> {
        if label.is_empty() || label.len() > 256 {
            return Err(fail("invalid-document-label"));
        }
        let (session, role) = {
            let host = self.authority.lock();
            let lifetime = host.windows.get(label).ok_or_else(|| fail("denied"))?;
            (lifetime.session.clone(), lifetime.role)
        };
        let mut state = self.lock();
        self.usable(&state)?;
        if role == Role::Manager {
            if state.manager_highwater.keys().any(|s| s != &session) {
                return Err(fail("manager-capacity"));
            }
            state.manager_highwater.entry(session).or_insert(0);
            return Ok(());
        }
        if role != Role::Workspace
            || state.lane.is_some()
            || state.members.len() >= 2
            || state.members.contains_key(label)
        {
            return Err(fail("membership-refused"));
        }
        if Self::retained(&state)?.saturating_add(CONTROL_CAP * 4) > NORMAL_CAP {
            return Err(fail("encoded-budget"));
        }
        let now = Instant::now();
        state.review = None;
        state.members.insert(
            label.into(),
            Member {
                session,
                attachment: None,
                attachment_retired: false,
                events: None,
                lease: now,
                initial_deadline: now + REPORT_TTL,
                observation: None,
                observed_attachment: None,
                refresh_required: true,
                retirement_generation: None,
                observation_fault: false,
                status_sequence: 0,
                status_acked: 0,
                status_deadline: now + REPORT_TTL,
                generation: 0,
                issued: 0,
                retired: 0,
                synchronized: 0,
                sync_challenge: None,
                sync_expected: 0,
                retire_acked: None,
                structural: 0,
                tickets: BTreeMap::new(),
                prepared: None,
                last_action: None,
                available: false,
            },
        );
        Ok(())
    }
    /// Only call after native-confirmed document termination, not transport loss.
    pub(crate) fn terminated(&self, label: &str, session: &str) {
        let removed = {
            let mut state = self.lock();
            state.review = None;
            if state
                .members
                .get(label)
                .is_some_and(|m| m.session == session)
            {
                state.members.remove(label)
            } else {
                None
            }
        };
        let _ = self.dispose_foreign(removed);
        {
            self.lock().manager_highwater.remove(session);
        }
        self.changed.notify_waiters();
    }
    pub(crate) fn stop_admission(&self) {
        let deliveries = {
            let mut state = self.lock();
            if state.stopping {
                return;
            }
            state.stopping = true;
            state.review = None;
            state.generation = state.generation.saturating_add(1);
            let generation = state.generation.to_string();
            state.members.values_mut().filter_map(|m| { m.available=false; m.events.clone().map(|channel| (channel, json!({"version":1,"kind":"stop","service":self.service,"source":generation}))) }).collect::<Vec<_>>()
        };
        for (channel, value) in deliveries {
            let _ = self.send(&channel, value);
        }
        self.changed.notify_waiters();
    }
    pub(crate) async fn shutdown(&self) {
        self.stop_admission();
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let done = {
                let state = self.lock();
                state.tasks == 0 && !state.watcher && !state.scheduler
            };
            if done {
                return;
            }
            notified.await;
        }
    }
    fn dispose_foreign<T>(&self, value: T) -> Reply<()> {
        if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(value)))
        {
            if let Err(nested) =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(payload)))
            {
                std::mem::forget(nested);
            }
            let mut state = self.lock();
            state.cleanup_failed = true;
            state.invalid = true;
            state.generation = state.generation.saturating_add(1);
            state.review = None;
            for member in state.members.values_mut() {
                member.available = false;
                if let Some(prepared) = &mut member.prepared {
                    prepared.accepted = Some(false);
                }
            }
            drop(state);
            self.changed.notify_waiters();
            return Err(fail("transport-cleanup-failed"));
        }
        Ok(())
    }
    fn send(&self, channel: &Channel<String>, value: Value) -> Reply<()> {
        let essential = matches!(
            value["kind"].as_str(),
            Some("stop" | "release" | "invalidate")
        );
        let cap = if essential { CONTROL_CAP } else { 1024 * 1024 };
        let _budget = if essential {
            self.reserve_emergency(2 * cap, true)?
        } else {
            self.reserve_response(2 * cap, None)?
        };
        let raw = protocol::encode(&value, cap)?;
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| channel.send(raw))) {
            Ok(result) => result.map_err(|_| fail("transport-unavailable")),
            Err(payload) => {
                if let Err(nested) =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(payload)))
                {
                    std::mem::forget(nested);
                }
                Err(fail("transport-unavailable"))
            }
        }
    }
    fn tick(&self, now: Instant) {
        let mut state = self.lock();
        state.receipts.retain(|r| {
            r.completed
                .is_none_or(|at| now.saturating_duration_since(at) < RECEIPT_TTL)
        });
        if state
            .review
            .as_ref()
            .is_some_and(|r| now >= r.expires + RECEIPT_TTL)
        {
            state.review = None;
        }
        let mut invalidated = false;
        for member in state.members.values_mut() {
            if now >= member.lease
                || (member.observed_attachment != member.attachment
                    && now >= member.initial_deadline)
                || (member.status_acked != member.status_sequence && now >= member.status_deadline)
            {
                if member.available {
                    invalidated = true;
                }
                member.available = false;
                member.attachment_retired = true;
                if let Some(p) = &mut member.prepared {
                    p.accepted = Some(false);
                }
            }
            for ticket in member.tickets.values_mut() {
                if ticket.state == OpeningState::Initializing && now >= ticket.deadline {
                    ticket.state = OpeningState::CleanupFailed;
                    member.available = false;
                    invalidated = true;
                }
            }
        }
        if invalidated {
            state.review = None;
            state.dirty = true;
        }
        drop(state);
        self.changed.notify_waiters();
    }
    pub(crate) async fn request(
        self: &Arc<Self>,
        actual_label: &str,
        payload: &str,
        events: Option<Channel<String>>,
    ) -> Reply<String> {
        let essential = protocol::essential(payload)?;
        let _essential_waiter = if essential {
            Some(
                self.essentials
                    .try_acquire()
                    .map_err(|_| fail("essential-capacity"))?,
            )
        } else {
            None
        };
        let _input_budget = if essential {
            self.reserve_emergency(4 * CONTROL_CAP, false)?
        } else {
            self.reserve_response(payload.len().saturating_mul(4) + 2 * CONTROL_CAP, None)?
        };
        let request = protocol::parse(payload)?;
        let _waiter = if matches!(
            request.operation,
            Operation::Status
                | Operation::Result { .. }
                | Operation::Confirm { .. }
                | Operation::ResourceSave { .. }
        ) {
            Some(
                self.controls
                    .try_acquire()
                    .map_err(|_| fail("control-capacity"))?,
            )
        } else {
            None
        };
        let _establish = if matches!(
            request.operation,
            Operation::Attach
                | Operation::Synchronize { .. }
                | Operation::Review { .. }
                | Operation::PolicyReview { .. }
        ) {
            Some(
                self.establishments
                    .try_acquire()
                    .map_err(|_| fail("establishment-capacity"))?,
            )
        } else {
            None
        };
        let manager = matches!(
            request.operation,
            Operation::Review { .. }
                | Operation::Confirm { .. }
                | Operation::Result { .. }
                | Operation::ResourceSave { .. }
                | Operation::PolicyReview { .. }
        );
        self.authority.authorize(
            actual_label,
            &request.session,
            request.version,
            if manager { Some(Role::Manager) } else { None },
        )?;
        if !matches!(request.operation, Operation::Attach)
            && request.service.as_deref() != Some(&self.service)
        {
            return Err(fail("stale-service"));
        }
        let role = {
            let host = self.authority.lock();
            host.windows
                .get(actual_label)
                .ok_or_else(|| fail("denied"))?
                .role
        };
        if role == Role::Probe {
            return Err(fail("denied"));
        }
        let response_reservation = match request.operation {
            Operation::Attach | Operation::Synchronize { .. } => 8 * 1024 * 1024,
            Operation::Status | Operation::Review { .. } | Operation::PolicyReview { .. } => {
                2 * 1024 * 1024
            }
            Operation::Result { .. }
            | Operation::Confirm { .. }
            | Operation::ResourceSave { .. } => 2 * RESULT_CAP,
            _ => 0,
        };
        let endpoint = match request.operation {
            Operation::Attach => Some("attach"),
            Operation::Synchronize { .. } => Some("synchronize"),
            Operation::Confirm { .. } => Some("confirm"),
            Operation::ResourceSave { .. } => Some("resourceSave"),
            Operation::Review { .. } | Operation::PolicyReview { .. } => Some("capture"),
            Operation::Status => Some("status"),
            Operation::Result { .. } => Some("result"),
            _ => None,
        };
        let key = endpoint.map(|endpoint| (actual_label.to_owned(), endpoint.to_owned()));
        let _response_budget = self.reserve_response(response_reservation, key)?;
        let response_cap = match request.operation {
            Operation::Confirm { .. }
            | Operation::ResourceSave { .. }
            | Operation::Result { .. } => RESULT_CAP,
            Operation::Status => 2 * 1024 * 1024,
            Operation::Attach | Operation::Synchronize { .. } => 4 * 1024 * 1024,
            _ => CONTROL_CAP,
        };
        let value = match request.operation {
            Operation::Attach => self.attach(actual_label, &request.session, role, events)?,
            Operation::Status => self.status(role),
            Operation::Review { request: semantic } => {
                return self
                    .begin_review(actual_label, &request.session, semantic, None)
                    .await
            }
            Operation::PolicyReview { policy } => {
                return self
                    .begin_review(
                        actual_label,
                        &request.session,
                        json!({"kind":"recheck"}),
                        Some(policy),
                    )
                    .await
            }
            Operation::Confirm {
                review,
                sequence,
                consent,
            } => self.confirm(
                actual_label,
                &request.session,
                &review,
                &sequence,
                consent,
                payload,
            )?,
            Operation::Result { sequence } => self.result(&request.session, &sequence)?,
            Operation::ResourceSave {
                sequence,
                expected_revision,
                settings,
            } => self.resource_save(
                actual_label,
                &request.session,
                &sequence,
                expected_revision,
                settings,
                payload,
            )?,
            operation => {
                if role != Role::Workspace {
                    return Err(fail("denied"));
                }
                self.participant(actual_label, &request.session, operation)?
            }
        };
        protocol::encode(&value, response_cap)
    }
    fn status(&self, role: Role) -> Value {
        let state = self.lock();
        json!({"version":1,"service":self.service,"source":state.generation.to_string(),"revision":state.revision,"stopping":state.stopping,"invalid":state.invalid,"cleanupFailed":state.cleanup_failed,"dirty":state.dirty,
            "members":state.members.iter().map(|(label,m)|json!({"document":label,"session":m.session,"attachment":m.attachment,"available":m.available,"issued":m.issued.to_string(),"retiredThrough":m.retired.to_string(),"openings":m.tickets.iter().map(|(id,t)|json!({"ticket":id,"project":t.project,"opening":t.opening,"state":t.state})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
            "review":if role==Role::Manager {state.review.as_ref().map(|r|json!({"review":r.id,"plan":r.plan,"expired":Instant::now()>=r.expires}))}else{None},
            "operations":if role==Role::Manager {state.receipts.iter().map(|r|json!({"action":r.action,"sequence":r.sequence.to_string(),"admission":r.admission,"durable":r.durable["kind"],"runtime":r.runtime["kind"],"terminal":r.completed.is_some()})).collect::<Vec<_>>()}else{vec![]}})
    }
    fn result(&self, session: &str, sequence: &str) -> Reply<Value> {
        let sequence = counter(sequence)?;
        let mut state = self.lock();
        let now = Instant::now();
        state.receipts.retain(|r| {
            r.completed
                .is_none_or(|at| now.saturating_duration_since(at) < RECEIPT_TTL)
        });
        state
            .receipts
            .iter()
            .find(|r| r.manager == session && r.sequence == sequence)
            .map(Receipt::value)
            .ok_or_else(|| fail("result-expired"))
    }
}
