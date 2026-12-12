use super::{
    native::{self, Bridge, Role},
    wire::{self, Event, Operation, Request},
};
use crate::plugin_management::{
    lifecycle::*, CleanupAttemptId, Clock, CloseRequestId, Counter, DocumentId, FenceId, ServiceId,
};

use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    sync::{
        atomic::Ordering,
        mpsc::{Receiver, RecvTimeoutError, SyncSender},
        Arc,
    },
    time::{Duration, Instant},
};
use tauri::{ipc::Channel, WebviewWindow};

pub(super) enum Input {
    Start(tauri::AppHandle),
    Request {
        role: Role,
        request: Request,
        events: Channel<String>,
        reply: SyncSender<Result<String, String>>,
    },
    Close(Role, String),
    Destroyed(Role, String),
    NativeDone(CloseTag),
    Quit,
    ExitVeto(Option<i32>),
    Fatal(String),
    Stop,
}
struct NativeClock(Instant);
impl Clock for NativeClock {
    fn now_ms(&self) -> u64 {
        self.0.elapsed().as_millis() as u64
    }
}
fn id<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .expect("native scalar serialization")
        .as_str()
        .expect("native ID is a string")
        .into()
}
fn protocol<T>(result: Result<T, crate::plugin_management::ProtocolError>) -> Result<T, String> {
    result.map_err(|error| format!("lifecycle transition refused: {error:?}"))
}
fn counter(value: u64) -> Result<Counter, String> {
    protocol(Counter::new(value))
}
fn fresh_owner() -> Owner {
    Owner {
        service: ServiceId::parse(&crate::owned::random_marker()).unwrap(),
        document: DocumentId::parse(&crate::owned::random_marker()).unwrap(),
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GateKind {
    Frontend,
    Native,
    Destroyed,
}
struct Gate {
    kind: GateKind,
    armed: Instant,
    ordinal: String,
    completion: GateCompletion,
}
fn held_barrier(
    kind: GateKind,
    status: &CloseStatus,
    same_owner: bool,
    destroy_requested: bool,
    destruction_observed: bool,
) -> bool {
    same_owner
        && !status.destroyed
        && match kind {
            GateKind::Frontend => {
                status.host == Barrier::Pending
                    && status.drain == Barrier::NotRequested
                    && !destroy_requested
            }
            GateKind::Native => {
                status.host == Barrier::Complete
                    && status.drain == Barrier::Pending
                    && !destroy_requested
            }
            GateKind::Destroyed => {
                status.host == Barrier::Complete
                    && status.drain == Barrier::Complete
                    && destroy_requested
                    && destruction_observed
            }
        }
}
#[cfg(test)]
#[path = "gate_tests.rs"]
mod gate_tests;

enum GateCompletion {
    Frontend(CloseTag),
    Native(CloseTag),
    Destroyed(String),
}
pub(super) struct Driver {
    bridge: Arc<Bridge>,
    variant: String,
    app: Option<tauri::AppHandle>,
    model: Lifecycle<NativeClock>,
    owner: Owner,
    tag: Option<CloseTag>,
    generation: u64,
    workspace: Option<WebviewWindow>,
    status: Option<WebviewWindow>,
    status_document: Option<String>,
    workspace_sink: Option<Channel<String>>,
    status_sink: Option<Channel<String>>,
    ready: bool,
    status_ready: bool,
    status_destroy_requested: bool,
    status_destroyed: bool,
    hash: Option<String>,
    cancelled_hash: Option<String>,
    hash_ordinal: Option<String>,
    cancel_ordinal: Option<String>,
    changed_after_decision: Option<String>,
    hidden: Option<String>,
    consumer: Option<String>,
    provider: Option<String>,
    drain: Option<String>,
    native_started: Option<String>,
    native_joined: Option<String>,
    destroy_requested: Option<String>,
    destroy_request: Option<String>,
    destroyed_delivered: Option<String>,
    gate_evidence: Option<[String; 3]>,
    actual_destroyed: Option<String>,
    accepted: Option<Instant>,
    accepted_ordinal: Option<String>,
    gate: Option<Gate>,
    gate_used: bool,
    failure: Option<String>,
    status_request: Option<String>,
    stall_started: Option<(Instant, String)>,
    stall_keep_waiting: Option<String>,
    keep_waiting_ordinal: Option<String>,
    keep_waiting_ack: Option<String>,
    finished: bool,
}
impl Driver {
    pub fn new(bridge: Arc<Bridge>, variant: String) -> Self {
        let owner = fresh_owner();
        let platform = if cfg!(target_os = "macos") {
            Platform::MacOs
        } else if cfg!(target_os = "windows") {
            Platform::Windows
        } else {
            Platform::Linux
        };
        let model = Lifecycle::new(
            NativeClock(Instant::now()),
            platform,
            owner.clone(),
            Counter::ZERO,
        );
        Self {
            bridge,
            variant,
            app: None,
            model,
            owner,
            tag: None,
            generation: 0,
            workspace: None,
            status: None,
            status_document: None,
            workspace_sink: None,
            status_sink: None,
            ready: false,
            status_ready: false,
            status_destroy_requested: false,
            status_destroyed: false,
            hash: None,
            cancelled_hash: None,
            hash_ordinal: None,
            cancel_ordinal: None,
            changed_after_decision: None,
            hidden: None,
            consumer: None,
            provider: None,
            drain: None,
            native_started: None,
            native_joined: None,
            destroy_requested: None,
            destroy_request: None,
            destroyed_delivered: None,
            gate_evidence: None,
            actual_destroyed: None,
            accepted: None,
            accepted_ordinal: None,
            gate: None,
            gate_used: false,
            failure: None,
            status_request: None,
            stall_started: None,
            stall_keep_waiting: None,
            keep_waiting_ordinal: None,
            keep_waiting_ack: None,
            finished: false,
        }
    }
    pub fn run(mut self, receiver: Receiver<Input>) {
        let mut next_tick = Instant::now() + Duration::from_millis(100);
        loop {
            let wait = next_tick.saturating_duration_since(Instant::now());
            let input = receiver.recv_timeout(wait);
            let result = match input {
                Ok(Input::Stop) => break,
                Ok(input) if !self.finished => self.input(input),
                Ok(_) => Ok(()),
                Err(RecvTimeoutError::Timeout) => Ok(()),
                Err(RecvTimeoutError::Disconnected) => break,
            };
            if let Err(error) = result {
                self.fail(&error);
            }
            if Instant::now() >= next_tick {
                next_tick = Instant::now() + Duration::from_millis(100);
                if !self.finished {
                    if let Err(error) = self.tick() {
                        self.fail(&error);
                    }
                }
            }
        }
    }
    fn input(&mut self, input: Input) -> Result<(), String> {
        match input {
            Input::Start(app) => {
                self.app = Some(app.clone());
                self.workspace = Some(native::create(
                    &self.bridge,
                    &app,
                    Role::Workspace,
                    &id(&self.owner.document),
                    &self.variant,
                )?);
            }
            Input::Request {
                role,
                request,
                events,
                reply,
            } => {
                let result = self.request(role, request, events);
                // Send the acceptance/result before processing the next native input.
                let _ = reply.send(result);
            }
            Input::Close(Role::Workspace, ordinal) => self.close(ordinal, false)?,
            Input::Close(Role::Status, _) => { /* Status close is synchronously vetoed, never cleanup evidence. */
            }
            Input::Destroyed(Role::Workspace, ordinal) => {
                self.actual_destroyed = Some(ordinal.clone());
                if self.variant == "l06-destroy" && !self.gate_used {
                    self.arm_gate(GateKind::Destroyed, GateCompletion::Destroyed(ordinal))?;
                } else {
                    self.destroyed(ordinal)?;
                }
            }
            Input::Destroyed(Role::Status, _) => {
                if !self.status_destroy_requested {
                    return Err("status unexpectedly destroyed".into());
                }
                self.status_destroyed = true;
                self.graceful(None)?;
            }
            Input::NativeDone(tag) => {
                self.native_joined = Some(self.note("native-observation", "native-sentinel-joined", "owned asynchronous sentinel task joined; completion delivery may still be held")?);
                if self.variant == "l06-native" && !self.gate_used {
                    self.arm_gate(GateKind::Native, GateCompletion::Native(tag))?;
                } else {
                    self.native_done(tag)?;
                }
            }
            Input::Quit => {
                let ordinal = self.note(
                    "operator-action",
                    "fixture-native-quit-menu",
                    "explicit menu intent, not inferred from ExitRequested",
                )?;
                self.close(ordinal, true)?;
            }
            Input::ExitVeto(code) => {
                self.note(
                    "native-observation",
                    "exit-source-gate-retained",
                    if code.is_none() {
                        "source unclassified; code=None is not explicit Quit"
                    } else {
                        "unpermitted programmatic exit; not explicit Quit"
                    },
                )?;
                let mut recorder = self.bridge.evidence.lock().unwrap();
                if !recorder
                    .report
                    .gates
                    .iter()
                    .any(|gate| gate == "unclassified-native-exit-source")
                {
                    recorder
                        .report
                        .gates
                        .push("unclassified-native-exit-source".into());
                }
            }
            Input::Fatal(error) => return Err(error),
            Input::Stop => {}
        }
        Ok(())
    }
    fn note(&self, origin: &'static str, kind: &str, detail: &str) -> Result<String, String> {
        self.bridge
            .note(origin, kind, &id(&self.owner.document), detail)
    }
    fn assertion(&self, name: &str, evidence: Vec<String>) -> Result<(), String> {
        self.bridge.evidence.lock().unwrap().assert(name, evidence)
    }
    fn has(&self, name: &str) -> bool {
        self.bridge.evidence.lock().unwrap().has(name)
    }
    fn event(&self, role: Role, kind: &str) -> Event {
        Event {
            kind: kind.into(),
            document: if role == Role::Workspace {
                id(&self.owner.document)
            } else {
                self.status_document.clone().unwrap_or_default()
            },
            attempt: self.tag.as_ref().map(|tag| id(&tag.attempt)),
            generation: self.generation.to_string(),
        }
    }
    fn emit(&self, role: Role, kind: &str) -> Result<(), String> {
        let sink = if role == Role::Workspace {
            &self.workspace_sink
        } else {
            &self.status_sink
        };
        let message =
            serde_json::to_string(&self.event(role, kind)).map_err(|_| "event encoding failed")?;
        sink.as_ref()
            .ok_or("document sink missing")?
            .send(message)
            .map_err(|_| "document event delivery failed".into())
    }
    fn visible(&self) -> Result<bool, String> {
        self.workspace
            .as_ref()
            .ok_or("workspace missing")?
            .is_visible()
            .map_err(|_| "native visibility unavailable".into())
    }
    fn close(&mut self, ordinal: String, quit: bool) -> Result<(), String> {
        if !self.ready {
            return Err("close before fixture readiness".into());
        }
        let tag = CloseTag {
            owner: self.owner.clone(),
            request: CloseRequestId::parse(&crate::owned::random_marker()).unwrap(),
            attempt: CleanupAttemptId::parse(&crate::owned::random_marker()).unwrap(),
            fence: FenceId::parse(&crate::owned::random_marker()).unwrap(),
            generation: counter(self.generation)?,
        };
        let effects = if quit {
            protocol(self.model.native_quit(Some(tag.clone())))?
        } else {
            protocol(self.model.native_close(tag.clone()))?
        };
        if effects.is_empty() {
            return Ok(());
        }
        self.tag = Some(tag.clone());
        *self.bridge.attempt.lock().unwrap() = Some(id(&tag.attempt));
        if !quit && !self.has("synchronous-close-veto") {
            self.assertion("synchronous-close-veto", vec![ordinal])?;
        }
        if !self.visible()?
            || self.hidden.is_some()
            || self.consumer.is_some()
            || self.destroy_request.is_some()
        {
            return Err("document decision not visible and untouched".into());
        }
        let evidence = self.note(
            "native-observation",
            "visible-decision",
            "same registered workspace visible; no cleanup or destruction requested",
        )?;
        if !self.has("visible-decision") {
            self.assertion("visible-decision", vec![evidence])?;
        }
        self.effects(effects)
    }
    fn request(
        &mut self,
        role: Role,
        request: Request,
        events: Channel<String>,
    ) -> Result<String, String> {
        let result = self.application_request(role, &request, events);
        match result {
            Ok(kind) => serde_json::to_string(&self.event(role, kind))
                .map_err(|_| "reply encoding failed".into()),
            Err(error) => {
                // Expected stale acceptance is a refusal, not a failed campaign.
                if !(matches!(request.operation, Operation::Accept { .. })
                    && self.variant == "l01-stale"
                    && wire::decimal(&request.generation)
                        .is_ok_and(|generation| generation < self.generation))
                {
                    self.bridge.send(Input::Fatal(error.clone()));
                }
                Err(error)
            }
        }
    }
    fn application_request(
        &mut self,
        role: Role,
        request: &Request,
        events: Channel<String>,
    ) -> Result<&'static str, String> {
        let generation = wire::decimal(&request.generation)?;
        if let Operation::Attach {} = request.operation {
            if request.attempt.is_some() || generation != 0 && role == Role::Workspace {
                return Err("invalid initial attachment tuple".into());
            }
            if role == Role::Workspace {
                self.workspace_sink = Some(events);
            } else {
                self.status_sink = Some(events);
            }
            return Ok("attached");
        }
        if role == Role::Status {
            return self.status_request(request);
        }
        if !matches!(request.operation, Operation::Changed { .. }) && generation != self.generation
        {
            if matches!(request.operation, Operation::Accept { fenced: true })
                && self.variant == "l01-stale"
                && generation < self.generation
                && self.changed_after_decision.is_some()
            {
                let mut stale = self.tag.clone().ok_or("decision missing")?;
                if request.attempt.as_deref() != Some(id(&stale.attempt).as_str()) {
                    return Err("foreign stale attempt".into());
                }
                stale.generation = counter(generation)?;
                if self.model.accept(&stale).is_ok() {
                    return Err("stale generation incorrectly accepted".into());
                }
                if !self.visible()? {
                    return Err("stale acceptance hid workspace".into());
                }
                let refused = self.note(
                    "native-observation",
                    "stale-acceptance-rejected",
                    "shared model refused old generation; workspace remains visible",
                )?;
                self.assertion(
                    "stale-acceptance-rejected",
                    vec![self.changed_after_decision.clone().unwrap(), refused],
                )?;
            }
            return Err("generation mismatch".into());
        }
        if !matches!(
            request.operation,
            Operation::Changed { .. } | Operation::Ready {} | Operation::Close {}
        ) && request.attempt != self.tag.as_ref().map(|tag| id(&tag.attempt))
        {
            return Err("attempt mismatch".into());
        }
        match &request.operation {
            Operation::Ready {} => {
                if self.ready || self.hash.is_none() {
                    return Err("readiness requires generated text and is one-shot".into());
                }
                self.ready = true;
                self.bridge.arm();
                self.note(
                    "application-report",
                    "workspace-ready",
                    "generated textarea ready; case armed",
                )?;
                Ok("ready")
            }
            Operation::Changed { hash, .. } => {
                let effects = protocol(
                    self.model
                        .document_changed(&self.owner, counter(generation)?),
                )?;
                self.generation = generation;
                self.bridge.generation.store(generation, Ordering::SeqCst);
                let ordinal = self.note("application-report", "generated-text-hash", hash)?;
                if self.model.phase() == Phase::AwaitingDocumentDecision {
                    self.tag.as_mut().ok_or("decision missing")?.generation = counter(generation)?;
                    self.changed_after_decision = Some(ordinal.clone());
                }
                self.hash = Some(hash.clone());
                if let Some(original) = self.cancelled_hash.take() {
                    if &original != hash || !self.visible()? {
                        return Err("Cancel did not preserve generated text and visibility".into());
                    }
                    let observed = self.note(
                        "native-observation",
                        "cancelled-document-still-visible",
                        "same authenticated native document after Cancel",
                    )?;
                    self.assertion(
                        "cancel-preserves-document",
                        vec![
                            self.hash_ordinal
                                .clone()
                                .ok_or("original hash evidence missing")?,
                            self.cancel_ordinal
                                .clone()
                                .ok_or("Cancel evidence missing")?,
                            ordinal.clone(),
                            observed,
                        ],
                    )?;
                    let tag = self.tag.clone().ok_or("cancelled tag missing")?;
                    let capture = protocol(self.model.complete(Completion::FreshCapture {
                        tag,
                        generation: counter(generation)?,
                    }))?;
                    self.effects(capture)?;
                }
                self.hash_ordinal = Some(ordinal);
                self.effects(effects)?;
                Ok("changed")
            }
            Operation::Close {} => {
                if !self.ready {
                    return Err("close requires readiness".into());
                }
                if self.variant == "l01-window-control" && !self.has("synchronous-close-veto") {
                    return Err(
                        "physical window close control required before programmatic close".into(),
                    );
                }
                self.note(
                    "application-report",
                    "programmatic-close-request",
                    "request only; not a native close hook",
                )?;
                self.workspace
                    .as_ref()
                    .ok_or("workspace missing")?
                    .close()
                    .map_err(|_| "native close request failed")?;
                Ok("close-requested")
            }
            Operation::Accept { fenced } => {
                if !fenced || !self.visible()? {
                    return Err("exact visible mutation fence required".into());
                }
                if matches!(self.variant.as_str(), "l01-cancel" | "l01-window-control")
                    && !self.has("cancel-preserves-document")
                {
                    return Err("Cancel preservation substep required".into());
                }
                if self.variant == "l01-stale" && !self.has("stale-acceptance-rejected") {
                    return Err("stale refusal substep required".into());
                }
                let tag = self.tag.clone().ok_or("decision missing")?;
                let accepted = Instant::now();
                let effects = protocol(self.model.accept(&tag))?;
                self.accepted = Some(accepted);
                self.accepted_ordinal = Some(self.note(
                    "application-report",
                    "accepted-fenced-generation",
                    "application reports closed textarea mutation gate; exact tuple accepted by shared model",
                )?);
                self.effects(effects)?;
                Ok("accepted")
            }
            Operation::Cancel {} => {
                let tag = self.tag.clone().ok_or("decision missing")?;
                let effects = protocol(self.model.cancel(&tag))?;
                self.cancelled_hash = self.hash.clone();
                self.cancel_ordinal = Some(self.note(
                    "application-report",
                    "cancel",
                    "visible decision cancelled",
                )?);
                self.effects(effects)?;
                Ok("cancelled")
            }
            Operation::ConsumerComplete {} => {
                if self.hidden.is_none() || self.consumer.is_some() || self.accepted.is_none() {
                    return Err("consumer completion out of order".into());
                }
                self.consumer = Some(self.note(
                    "application-report",
                    "consumer-complete",
                    "awaited synthetic consumer callback",
                )?);
                Ok("consumer-complete")
            }
            Operation::ProviderComplete {} => {
                if self.consumer.is_none() || self.provider.is_some() {
                    return Err("provider must follow consumer exactly once".into());
                }
                self.provider = Some(self.note(
                    "application-report",
                    "provider-complete",
                    "awaited synthetic provider callback",
                )?);
                if self.variant == "l03-fast" {
                    self.assertion(
                        "hidden-consumer-before-provider",
                        vec![
                            self.hidden.clone().unwrap(),
                            self.consumer.clone().unwrap(),
                            self.provider.clone().unwrap(),
                        ],
                    )?;
                }
                let tag = self.tag.clone().ok_or("accepted tag missing")?;
                if self.variant == "l06-front" && !self.gate_used {
                    self.arm_gate(GateKind::Frontend, GateCompletion::Frontend(tag))?;
                } else {
                    let effects = protocol(
                        self.model
                            .complete(Completion::HostCleanup { tag, success: true }),
                    )?;
                    self.effects(effects)?;
                }
                Ok("provider-complete")
            }
            Operation::CleanupFailed {} => {
                if self.variant != "l05-failure"
                    || self.accepted.is_none()
                    || self.failure.is_some()
                {
                    return Err("unexpected frontend failure report".into());
                }
                self.failure = Some(self.note(
                    "application-report",
                    "consumer-cleanup-failed",
                    "synthetic awaited callback failure; not real host cleanup",
                )?);
                let tag = self.tag.clone().ok_or("accepted tag missing")?;
                let effects = protocol(self.model.complete(Completion::HostCleanup {
                    tag,
                    success: false,
                }))?;
                self.effects(effects)?;
                Ok("cleanup-failed")
            }
            Operation::StallStarted {} => {
                if self.variant != "l05-stall"
                    || self.accepted.is_none()
                    || self.stall_started.is_some()
                {
                    return Err("unexpected or repeated stall report".into());
                }
                let ordinal = self.note(
                    "application-report",
                    "workspace-stall-started",
                    "frontend will execute one real CPU loop, at most 15 seconds",
                )?;
                self.stall_started = Some((Instant::now(), ordinal));
                Ok("stall-started")
            }
            Operation::StallFinished {} => {
                let (start, ordinal) = self.stall_started.as_ref().ok_or("stall not started")?;
                if start.elapsed() > Duration::from_secs(17) {
                    return Err(
                        "workspace stall exceeded bounded interval plus transport tolerance".into(),
                    );
                }
                let keep = self
                    .stall_keep_waiting
                    .clone()
                    .ok_or("manual Keep waiting was not received during stall interval")?;
                let ended = self.note(
                    "application-report",
                    "workspace-stall-finished",
                    "frontend reports bounded CPU loop returned; not native CPU measurement",
                )?;
                self.assertion(
                    "keep-waiting-during-workspace-stall",
                    vec![
                        ordinal.clone(),
                        keep,
                        self.keep_waiting_ack.clone().ok_or(
                            "status did not acknowledge Keep waiting response during stall",
                        )?,
                        ended,
                    ],
                )?;
                self.expected_incomplete()?;
                Ok("stall-finished")
            }
            _ => Err("operation not permitted for workspace".into()),
        }
    }
    fn status_request(&mut self, request: &Request) -> Result<&'static str, String> {
        let tag = self.tag.clone().ok_or("accepted tag missing")?;
        if request.attempt.as_deref() != Some(id(&tag.attempt).as_str())
            || wire::decimal(&request.generation)? != self.generation
        {
            return Err("status tuple mismatch".into());
        }
        let document =
            DocumentId::parse(self.status_document.as_ref().ok_or("status missing")?).unwrap();
        match request.operation {
            Operation::Ready {} => {
                if self.status_ready {
                    return Err("status readiness repeated".into());
                }
                let visible = self
                    .status
                    .as_ref()
                    .ok_or("status missing")?
                    .is_visible()
                    .map_err(|_| "status visibility unavailable")?;
                if !visible {
                    return Err("status ready but not natively visible".into());
                }
                self.status_ready = true;
                self.bridge.note(
                    "application-report",
                    "status-ready",
                    &id(&document),
                    "independent document ready",
                )?;
                Ok("ready")
            }
            Operation::KeepWaiting {} => {
                if !self.status_ready || self.keep_waiting_ordinal.is_some() {
                    return Err("status not ready or Keep waiting already submitted".into());
                }
                protocol(self.model.keep_waiting(&document, &tag))?;
                let status = protocol(self.model.shutdown_status(&document))?;
                if status.tag != tag {
                    return Err("Keep waiting changed cleanup attempt".into());
                }
                let ordinal = self.bridge.note(
                    "application-report",
                    "keep-waiting",
                    &id(&document),
                    "actual status caller reached native model; same accepted attempt",
                )?;
                if self.variant == "l05-stall" {
                    let (start, _) = self
                        .stall_started
                        .as_ref()
                        .ok_or("manual action must occur after stall starts")?;
                    if start.elapsed() >= Duration::from_secs(15) {
                        return Err("Keep waiting did not arrive within stall interval".into());
                    }
                    self.stall_keep_waiting = Some(ordinal.clone());
                }
                self.keep_waiting_ordinal = Some(ordinal);
                Ok("keep-waiting")
            }
            Operation::KeepWaitingObserved {} => {
                let keep = self
                    .keep_waiting_ordinal
                    .clone()
                    .ok_or("Keep waiting response not issued")?;
                if self.keep_waiting_ack.is_some() {
                    return Err("Keep waiting response already acknowledged".into());
                }
                let ordinal = self.bridge.note(
                    "application-report",
                    "keep-waiting-observed",
                    &id(&document),
                    "status reports it received native reply with the same attempt",
                )?;
                self.keep_waiting_ack = Some(ordinal.clone());
                if self.variant == "l05-stall" {
                    let (start, _) = self.stall_started.as_ref().ok_or("stall not started")?;
                    if start.elapsed() >= Duration::from_secs(15) {
                        return Err(
                            "status reply not observed during bounded stall interval".into()
                        );
                    }
                } else {
                    self.assertion(
                        "independent-status-keep-waiting",
                        vec![
                            self.status_request
                                .clone()
                                .ok_or("status request missing")?,
                            keep,
                            ordinal,
                        ],
                    )?;
                    self.expected_incomplete()?;
                }
                Ok("keep-waiting-observed")
            }
            _ => Err("status cannot report workspace or native cleanup".into()),
        }
    }
    fn effects(&mut self, effects: Vec<Effect>) -> Result<(), String> {
        let mut queue: VecDeque<Effect> = effects.into();
        while let Some(effect) = queue.pop_front() {
            match effect {
                Effect::RetireReviewsAndPause { .. } => {}
                Effect::RequestDocumentDecision { tag } => {
                    self.tag = Some(tag);
                    self.emit(Role::Workspace, "decision")?;
                }
                Effect::ReleaseDocumentFence { .. } => {
                    self.emit(Role::Workspace, "cancelled")?;
                }
                Effect::CaptureBeforeResume { .. } => {}
                Effect::Hide { tag } => {
                    self.workspace
                        .as_ref()
                        .ok_or("workspace missing")?
                        .hide()
                        .map_err(|_| "native hide failed")?;
                    if self.visible()? {
                        return Err("native hiding not observed".into());
                    }
                    let ordinal = self.note(
                        "native-observation",
                        "hidden",
                        "native is_visible false after hide",
                    )?;
                    self.hidden = Some(ordinal);
                    queue.extend(protocol(
                        self.model
                            .complete(Completion::Hidden { tag, success: true }),
                    )?);
                }
                Effect::CleanupHost { .. } => {
                    if self.hidden.is_none() {
                        return Err("cleanup dispatched before native hide observation".into());
                    }
                    self.emit(Role::Workspace, "cleanup")?;
                }
                Effect::DrainNative { tag } => {
                    self.native_started = Some(self.note(
                        "native-observation",
                        "native-sentinel-started",
                        "separate owned asynchronous task; no registry involved",
                    )?);
                    let bridge = self.bridge.clone();
                    tauri::async_runtime::spawn(async move {
                        let work = tauri::async_runtime::spawn_blocking(|| {
                            let mut digest = Sha256::new();
                            for index in 0u64..1024 {
                                digest.update(index.to_le_bytes());
                            }
                            digest.finalize()
                        })
                        .await;
                        if work.is_ok() {
                            bridge.send(Input::NativeDone(tag));
                        } else {
                            bridge.send(Input::Fatal("native sentinel task failed".into()));
                        }
                    });
                }
                Effect::Destroy { tag } => {
                    self.destroy_requested = Some(self.note(
                        "native-observation",
                        "destroy-requested",
                        "request only; completion is not destruction",
                    )?);
                    let success = self
                        .workspace
                        .as_ref()
                        .ok_or("workspace missing")?
                        .destroy()
                        .is_ok();
                    self.destroy_request = Some(self.note(
                        "native-observation",
                        "destroy-request-returned",
                        if success {
                            super::assertions::DESTROY_REQUEST_SUCCEEDED
                        } else {
                            "destroy request failed"
                        },
                    )?);
                    queue.extend(protocol(
                        self.model
                            .complete(Completion::DestroyRequested { tag, success }),
                    )?);
                    if !success {
                        return Err("native destruction request failed".into());
                    }
                }
                Effect::ShowStatus { .. } => {
                    if self.status_document.is_some() {
                        return Err("duplicate status creation".into());
                    }
                    let ordinal = self.note(
                        "native-observation",
                        "status-requested",
                        "shared model effect; native scheduler or failure transition",
                    )?;
                    self.status_request = Some(ordinal.clone());
                    if self.failure.is_some() {
                        self.assertion(
                            "failure-requests-status-immediately",
                            vec![self.failure.clone().unwrap(), ordinal.clone()],
                        )?;
                    } else if matches!(self.variant.as_str(), "l05-pending" | "l05-stall") {
                        if self.accepted.ok_or("acceptance missing")?.elapsed()
                            < Duration::from_secs(5)
                        {
                            return Err("status requested before five native seconds".into());
                        }
                        self.assertion(
                            "native-five-second-status",
                            vec![
                                self.accepted_ordinal
                                    .clone()
                                    .ok_or("acceptance evidence missing")?,
                                ordinal,
                            ],
                        )?;
                    }
                    let document = crate::owned::random_marker();
                    protocol(
                        self.model
                            .register_status(DocumentId::parse(&document).unwrap()),
                    )?;
                    self.status_document = Some(document.clone());
                    let app = self.app.as_ref().ok_or("app missing")?;
                    self.status = Some(native::create(
                        &self.bridge,
                        app,
                        Role::Status,
                        &document,
                        &self.variant,
                    )?);
                }
                Effect::EnterIdle { .. } => self.graceful(None)?,
                Effect::Exit { permit } => {
                    if !self.model.consume_exit_permit(&permit) {
                        return Err("model exit permit refused".into());
                    }
                    self.graceful(Some(permit))?;
                }
                _ => return Err("effect outside implemented smoke subset; retained owner".into()),
            }
        }
        Ok(())
    }
    fn native_done(&mut self, tag: CloseTag) -> Result<(), String> {
        self.drain = Some(self.note(
            "native-observation",
            "native-sentinel-complete",
            "owned asynchronous task joined; not registry drain",
        )?);
        let effects = protocol(
            self.model
                .complete(Completion::NativeDrain { tag, success: true }),
        )?;
        self.effects(effects)
    }
    fn destroyed(&mut self, ordinal: String) -> Result<(), String> {
        if self.actual_destroyed.as_ref() != Some(&ordinal) {
            return Err("destruction delivery lacks exact recorded native callback".into());
        }
        self.destroyed_delivered = Some(self.note(
            "native-observation",
            "destroyed-delivered",
            "exact native Destroyed observation delivered to shared model",
        )?);
        let effects = protocol(self.model.native_evidence(NativeEvidence::Destroyed {
            owner: self.owner.clone(),
        }))?;
        self.effects(effects)
    }
    fn arm_gate(&mut self, kind: GateKind, completion: GateCompletion) -> Result<(), String> {
        if self.gate.is_some() || self.gate_used {
            return Err("fault gate reused".into());
        }
        let ordinal = self.note(
            "fixture-failpoint",
            "gate-held",
            match kind {
                GateKind::Frontend => "hold frontend completion delivery",
                GateKind::Native => "hold joined native sentinel delivery",
                GateKind::Destroyed => "hold actual native Destroyed delivery to model",
            },
        )?;
        self.gate = Some(Gate {
            kind,
            armed: Instant::now(),
            ordinal,
            completion,
        });
        self.gate_used = true;
        Ok(())
    }
    fn tick(&mut self) -> Result<(), String> {
        if self.app.is_none() {
            return Ok(());
        }
        let effects = self.model.tick();
        self.effects(effects)?;
        if let Some(gate) = self.gate.take() {
            if gate.armed.elapsed() > Duration::from_secs(5) {
                return Err("native fault gate expired".into());
            }
            let tag = self.tag.as_ref().ok_or("held tag missing")?;
            let status = protocol(self.model.close_status(&self.owner, &tag.request))?;
            let held = held_barrier(
                gate.kind,
                &status,
                self.model.owner() == Some(&self.owner),
                self.destroy_request.is_some(),
                self.actual_destroyed.is_some(),
            );
            if !held {
                return Err("held barrier failed to block next stage".into());
            }
            let observed = self.note(
                "native-observation",
                "held-barrier-owner-retained",
                "shared model retains exact owner and missing barrier; next stage blocked",
            )?;
            let released = self.note(
                "fixture-failpoint",
                "gate-released",
                "explicit release only after retained-owner observation",
            )?;
            self.gate_evidence = Some([gate.ordinal, observed, released]);
            match gate.completion {
                GateCompletion::Frontend(tag) => {
                    let effects = protocol(
                        self.model
                            .complete(Completion::HostCleanup { tag, success: true }),
                    )?;
                    self.effects(effects)?;
                }
                GateCompletion::Native(tag) => self.native_done(tag)?,
                GateCompletion::Destroyed(ordinal) => self.destroyed(ordinal)?,
            }
        }
        Ok(())
    }
    fn expected_incomplete(&mut self) -> Result<(), String> {
        if super::implemented_disposition(&self.variant) != Some("expected-incomplete") {
            return Err("expected-incomplete not permitted for this variant".into());
        }
        let tag = self.tag.as_ref().ok_or("accepted tag missing")?;
        let status = protocol(self.model.close_status(&self.owner, &tag.request))?;
        if self.model.owner() != Some(&self.owner)
            || status.host == Barrier::Complete
            || status.drain != Barrier::NotRequested
            || status.destroyed
            || self.destroy_request.is_some()
        {
            return Err("missing frontend obligation was not retained".into());
        }
        let ordinal = self.note("native-observation", "missing-barrier-owner-retained", "failed or pending synthetic frontend cleanup retains native owner; no drain or destruction")?;
        self.assertion("missing-barrier-retains-owner", vec![ordinal])?;
        self.finish("expected-incomplete", 2)
    }
    fn graceful(&mut self, _permit: Option<ExitPermit>) -> Result<(), String> {
        if self.model.owner().is_some() {
            return Err("model still owns workspace".into());
        }
        if let (Some(status), false) = (&self.status, self.status_destroyed) {
            if self.status_destroy_requested {
                return Ok(());
            }
            self.status_destroy_requested = true;
            let document = self
                .status_document
                .as_ref()
                .ok_or("status identity missing")?;
            self.bridge.note(
                "native-observation",
                "status-destroy-requested",
                document,
                "workspace released; await separate status Destroyed callback",
            )?;
            status
                .destroy()
                .map_err(|_| "status destruction request failed")?;
            self.bridge.note(
                "native-observation",
                "status-destroy-request-returned",
                document,
                "request result only; not actual status destruction",
            )?;
            return Ok(());
        }
        if matches!(
            self.variant.as_str(),
            "l06-front" | "l06-native" | "l06-destroy"
        ) {
            let [held, observed, released] = self
                .gate_evidence
                .take()
                .ok_or("missing complete gate hold/observation/release proof")?;
            let (precursor, successor) = match self.variant.as_str() {
                "l06-front" => (self.provider.clone(), self.native_started.clone()),
                "l06-native" => (self.native_joined.clone(), self.drain.clone()),
                "l06-destroy" => (
                    self.actual_destroyed.clone(),
                    self.destroyed_delivered.clone(),
                ),
                _ => unreachable!("checked smoke gate variant"),
            };
            self.assertion(
                "held-barrier-blocks-next-stage",
                vec![
                    precursor.ok_or("gate precursor missing")?,
                    held,
                    observed,
                    released,
                    successor.ok_or("gate successor missing")?,
                ],
            )?;
        }
        let evidence = [
            self.hidden.clone(),
            self.consumer.clone(),
            self.provider.clone(),
            self.drain.clone(),
            self.destroy_requested.clone(),
            self.destroy_request.clone(),
            self.actual_destroyed.clone(),
        ];
        let evidence: Option<Vec<String>> = evidence.into_iter().collect();
        self.assertion(
            "separate-graceful-barriers",
            evidence.ok_or("missing direct barrier evidence")?,
        )?;
        if self.variant == "l03-fast" {
            if self.status_document.is_some()
                || self.accepted.ok_or("acceptance missing")?.elapsed() >= Duration::from_secs(5)
            {
                return Err("fast case did not complete before status threshold".into());
            }
            let ordinal = self.note(
                "native-observation",
                "fast-complete-without-status",
                "all barriers complete before five seconds; no status registration",
            )?;
            self.assertion("no-status-before-fast-completion", vec![ordinal])?;
        }
        self.finish("graceful", 0)
    }
    fn finish(&mut self, disposition: &'static str, code: i32) -> Result<(), String> {
        self.note("fixture-failpoint", "test-termination-permit", if code == 2 { "fixed expected-incomplete lab termination; not production Force" } else { "fixture ends after graceful workspace release; not last-window platform qualification" })?;
        self.bridge
            .evidence
            .lock()
            .unwrap()
            .finish(&self.bridge.owned, disposition, None)?;
        self.finished = true;
        *self.bridge.exit.lock().unwrap() = Some(code);
        self.app.as_ref().ok_or("app missing")?.exit(code);
        Ok(())
    }
    fn fail(&mut self, error: &str) {
        if self.finished {
            return;
        }
        if self
            .bridge
            .evidence
            .lock()
            .unwrap()
            .finish(&self.bridge.owned, "failed", Some(error.into()))
            .is_err()
        {
            self.bridge
                .emergency("failed to close bounded native report");
        }
        self.finished = true;
        *self.bridge.exit.lock().unwrap() = Some(1);
        if let Some(app) = &self.app {
            app.exit(1);
        } else {
            self.bridge.emergency("fixture failed before app setup");
        }
    }
}
