//! Shared caller checks and capture commands for two isolated fixture modes.
mod counting;
mod diagnostics;
use diagnostics::{Diagnostic, Failure};
use measurement::Profile;
#[cfg(test)]
mod integration;
mod priority;
mod traffic;
mod trials;
use super::{
    owner::{Owner, Read, Setup},
    wire::{self, Editor, Operation},
    *,
};
use crate::plugin_native::{failure, message, structured, wire::request::Route, Reply};
use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tauri::{
    ipc::{Channel, InvokeBody, JavaScriptChannelId, Request as IpcRequest, Response},
    webview::{NewWindowResponse, PageLoadEvent},
    Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use traffic::Call;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Editor,
    Consumer,
    Probe,
}
const ROLES: [Role; 3] = [Role::Editor, Role::Consumer, Role::Probe];
impl Role {
    fn key(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::Consumer => "consumer",
            Self::Probe => "probe",
        }
    }
    fn label(self, counting: bool) -> &'static str {
        if counting {
            return match self {
                Self::Editor => "count-editor",
                Self::Consumer => "count-consumer",
                Self::Probe => "count-probe",
            };
        }
        match self {
            Self::Editor => "editor",
            Self::Consumer => "consumer",
            Self::Probe => "capture-probe",
        }
    }
    fn entry(self, counting: bool) -> String {
        format!("{}.html", self.label(counting))
    }
    fn accepts(self, url: &tauri::Url, counting: bool) -> bool {
        matches!(
            (url.scheme(), url.host_str()),
            ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost"))
        ) && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == format!("/{}", self.entry(counting))
            && url.query().is_none()
            && url.fragment().is_none()
    }
}

#[derive(Default)]
struct Peer {
    generation: u64,
    ready: bool,
    session: Option<String>,
    rounds: u8,
    passed: bool,
}

struct State {
    peers: [Peer; 3],
    window: Window,
    reader: Option<Reader>,
    editor: Option<Channel<Value>>,
    owner: Owner,
    paused: Option<priority::Paused>,
    denied: bool,
    completed: bool,
    count: Option<count::Runtime>,
    traffic: traffic::Traffic,
    diagnostic: Option<Diagnostic>,
}

impl State {
    fn new() -> Result<Self> {
        Ok(Self {
            peers: Default::default(),
            window: Window::default(),
            reader: None,
            editor: None,
            owner: Owner::new()?,
            paused: None,
            denied: false,
            completed: false,
            count: None,
            traffic: Default::default(),
            diagnostic: None,
        })
    }
    fn start_count(&mut self, selection: Option<(measurement::Trial, Profile)>) -> Result<()> {
        use crate::local_project::Sample;
        let manuscript = matches!(selection, Some((_, Profile::Manuscript)));
        let sample = if manuscript {
            Sample::seeded(data::manuscript::document)
        } else {
            Sample::create()
        }
        .map_err(|_| Code::Unavailable)?;
        self.count = Some(match selection {
            Some((trial, profile)) => {
                self.diagnostic = Some(Diagnostic::new(trial, profile));
                count::Runtime::measured(sample, trial, manuscript)?
            }
            None => count::Runtime::new(sample),
        });
        Ok(())
    }
    fn reader(&mut self) -> Result<&mut Reader> {
        self.reader.as_mut().ok_or(Code::Revoked)
    }
    fn session(&mut self, role: Role) -> Result<Option<Value>> {
        if self.count.as_ref().is_some_and(|c| c.failed || c.closing()) {
            return Err(Code::Revoked);
        }
        let peer = &mut self.peers[role as usize];
        if !peer.ready
            || peer.session.is_some()
            || peer.rounds >= if role == Role::Consumer { 2 } else { 1 }
        {
            return Err(Code::Revoked);
        }
        let session = token()?;
        let mut reply = match role {
            Role::Editor if self.count.is_some() => {
                let runtime = self.count.as_mut().unwrap();
                runtime.writer = Some(count::writer::ProjectWriter::new(
                    session.clone(),
                    &runtime.sample,
                ));
                json!({"session":session})
            }
            Role::Editor => json!({"session":session,"positionId":self.owner.position}),
            Role::Probe => json!({"session":session}),
            Role::Consumer => {
                if self.editor.is_none()
                    || self.count.as_ref().is_some_and(|runtime| !runtime.ready())
                {
                    return Ok(None);
                }
                let granted = peer.rounds == 1;
                if granted
                    && (!self.denied
                        || self
                            .count
                            .as_ref()
                            .is_some_and(|runtime| !runtime.ended || !runtime.denied))
                {
                    return Err(Code::Revoked);
                }
                let (reader, offer) = Reader::new(&self.window, granted, Instant::now())?;
                self.reader = Some(reader);
                json!({"session":session,"round":peer.rounds+1,"offer":offer})
            }
        };
        if let Some(measure) = self.count.as_ref().and_then(|r| r.measure.as_ref()) {
            reply["measurement"] = if measure.manuscript() {
                json!({"v":2,"trial":measure.trial,"workload":"manuscript"})
            } else {
                json!({"v":1,"trial":measure.trial})
            };
            if self.diagnostic.as_ref().is_some_and(Diagnostic::frontend) {
                reply["measurement"]["diagnostic"] = json!(true);
            }
        }
        peer.rounds += 1;
        peer.session = Some(session);
        Ok(Some(reply))
    }
    fn poll_trial(&mut self, now: Instant, deadline: Instant) -> (bool, bool) {
        self.check_deadlines(now);
        if now >= deadline {
            self.freeze(Some(Failure::ScenarioDeadline));
        }
        self.owner.poll(now);
        if let Some(runtime) = &mut self.count {
            runtime.poll(now);
        }
        self.progress(now);
        self.completed = self.passed() && now < deadline;
        let failed = self.traffic.failed() || self.count.as_ref().is_some_and(|c| c.failed);
        if failed {
            self.freeze(Some(Failure::Transport));
        } else if self.completed {
            self.freeze(None);
        }
        (self.completed, failed || now >= deadline)
    }
    fn passed(&self) -> bool {
        self.traffic.complete()
            && self.denied
            && self.peers.iter().all(|peer| peer.passed)
            && self
                .count
                .as_ref()
                .map_or(self.owner.claims == 4, |runtime| {
                    runtime.passed(self.owner.claims)
                })
            && self.owner.idle()
    }
    fn verify(&self, role: Role, session: &str) -> Result<()> {
        if self.peers[role as usize].session.as_deref() != Some(session) {
            return Err(Code::Revoked);
        }
        Ok(())
    }
    fn activate(&mut self, request: Request, now: Instant) -> Result<Vec<u8>> {
        let reader = self.reader.as_mut().ok_or(Code::Revoked)?;
        let ended = matches!(request, Request::End { .. }) && !reader.content_granted;
        // Retain only a weak lease, never a credential, for second-document markers.
        let confirming = match &request {
            Request::Confirm { credential, .. }
                if self.diagnostic.as_ref().is_some_and(Diagnostic::frontend)
                    && reader.content_granted =>
            {
                reader
                    .activation
                    .control(&reader.document, credential, now)
                    .ok()
            }
            _ => None,
        };
        let reply = reader.activation.handle(&reader.document, request, now);
        if reply.is_ok() {
            if let (Some(trace), Some(lease)) = (&mut self.diagnostic, confirming) {
                trace.consumer = Some(lease);
            }
        }
        if ended && reply.is_ok() {
            if let Some(runtime) = &mut self.count {
                runtime.ended = true;
            }
        }
        self.owner.poll(now);
        self.progress(now);
        reply
    }
    fn finish_read(
        &mut self,
        read: Read,
        snapshot_id: &str,
        request_id: &str,
        result: Result<Vec<u8>>,
        now: Instant,
    ) -> Result<Vec<u8>> {
        self.check_deadlines(now);
        let chapter = read.chapter.clone();
        let reply = self.owner.deliver(read, result, now);
        let cancelled = reply == Err(Code::Cancelled)
            && self
                .diagnostic
                .as_ref()
                .is_some_and(|trace| trace.cancelling);
        if let Some(code) = reply.as_ref().err().filter(|_| !cancelled) {
            self.freeze(Some(if *code == Code::DeadlineExceeded {
                Failure::OperationDeadline
            } else {
                Failure::Transport
            }));
        }
        if let Some(runtime) = &mut self.count {
            if reply.is_err() {
                self.owner.release_storage(snapshot_id);
            }
            let outcome = reply.as_deref().map_err(|code| *code);
            let finished = runtime.finished(snapshot_id, request_id, &chapter, outcome, now);
            if reply.is_ok() {
                finished?;
            }
        }
        reply
    }
    fn dispatch(&mut self, msg: wire::Consumer, now: Instant) -> Result<Dispatch> {
        let lease = match self.reader()?.lease(&msg.credential, now) {
            Err(Code::PermissionDenied) if matches!(msg.operation, Operation::Snapshot { .. }) => {
                self.denied = true;
                return Err(Code::PermissionDenied);
            }
            result => result?,
        };
        match msg.operation {
            Operation::Snapshot { live } => {
                let channel = self.editor.clone().ok_or(Code::Unavailable)?;
                let setup = self.owner.start(lease, msg.request_id.clone(), live, now)?;
                if let Some(runtime) = &mut self.count {
                    if let Err(code) = runtime.admitted(&msg.request_id, live, &setup.id, now) {
                        self.owner.abort(&setup.id, now);
                        return Err(code);
                    }
                }
                Ok(Dispatch::Setup(channel, setup))
            }
            Operation::Read {
                snapshot_id,
                chapter_id,
            } => self.chapter(lease, snapshot_id, msg.request_id, chapter_id, now),
            _ => Err(Code::InvalidInput),
        }
    }
}

enum Dispatch {
    Setup(Channel<Value>, Setup),
    Read(Read, String, String),
    Paused(tokio::sync::oneshot::Receiver<Result<Read>>, String, String),
}
struct Host(Mutex<State>);
type Managed<'a> = tauri::State<'a, Arc<Host>>;
impl Host {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().expect("capture owner failed")
    }
    fn reset(&self, role: Role, ready: bool) {
        self.reset_document(role, ready, false);
    }
    fn reset_document(&self, role: Role, ready: bool, destroyed: bool) {
        let mut state = self.lock();
        let peer = &state.peers[role as usize];
        let reload = role == Role::Consumer && peer.rounds == 1 && state.denied;
        let unexpected = destroyed
            || (peer.session.is_some()
                && state
                    .count
                    .as_ref()
                    .is_some_and(|c| !reload || !c.ended || !c.denied));
        let mut retired = Vec::new();
        if !state.completed && unexpected {
            state.freeze(Some(Failure::Retirement));
            if let Some(runtime) = &mut state.count {
                runtime.failed = true;
                retired = state.retire();
            }
        }
        let peer = &mut state.peers[role as usize];
        peer.generation += 1;
        peer.ready = ready;
        peer.session = None;
        peer.passed = false;
        match role {
            Role::Consumer => {
                state.reader = None;
                state.owner.poll(Instant::now());
            }
            Role::Editor => {
                state.owner.close_editor(Instant::now());
                state.reader = None;
                retired.extend(state.editor.take());
            }
            Role::Probe => {}
        }
        drop(state);
        drop(retired);
    }
}

// The generation must survive the synchronous WebView URL lookup. No native
// state lock is held across transport, channel retirement or async work.
fn caller<'a>(
    window: &WebviewWindow,
    host: &'a Host,
    required: Option<Role>,
) -> Reply<(Role, MutexGuard<'a, State>)> {
    let counting = host.lock().count.is_some();
    let role = ROLES
        .into_iter()
        .find(|r| r.label(counting) == window.label())
        .ok_or_else(|| failure(Code::Revoked))?;
    if required.is_some_and(|expected| role != expected) {
        return Err(failure(Code::Revoked));
    }
    let generation = host.lock().peers[role as usize].generation;
    let url = window.url().map_err(|_| failure(Code::Revoked))?;
    let mut state = host.lock();
    state.check_deadlines(Instant::now());
    let peer = &state.peers[role as usize];
    if !role.accepts(&url, counting)
        || state
            .count
            .as_ref()
            .is_some_and(|c| c.failed || (required.is_some() && c.closing()))
        || !peer.ready
        || peer.generation != generation
        || (required.is_some() && peer.session.is_none())
    {
        return Err(failure(Code::Revoked));
    }
    Ok((role, state))
}

#[tauri::command]
async fn fixture_session(
    window: WebviewWindow,
    host: Managed<'_>,
    request: IpcRequest<'_>,
) -> Reply<Value> {
    let call = Call::start(&host, &window, "fixture_session", request.body());
    let reply = open_session(&window, &host).await;
    call.json(&host, reply)
}

async fn open_session(window: &WebviewWindow, host: &Host) -> Reply<Value> {
    let (role, generation) = {
        let (role, state) = caller(window, host, None)?;
        (role, state.peers[role as usize].generation)
    };
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        {
            let mut state = host.lock();
            if state.peers[role as usize].generation != generation {
                return Err(failure(Code::Revoked));
            }
            if let Some(reply) = state.session(role).map_err(failure)? {
                return Ok(reply);
            }
        }
        if Instant::now() >= until {
            return Err(failure(Code::DeadlineExceeded));
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tauri::command]
fn plugin_activation(
    window: WebviewWindow,
    host: Managed<'_>,
    request: IpcRequest<'_>,
) -> Reply<Value> {
    let call = Call::start(&host, &window, "plugin_activation", request.body());
    let reply = (|| {
        let request = message(Route::Activation, request.body()).map_err(failure)?;
        let (_, mut state) = caller(&window, &host, Some(Role::Consumer))?;
        let reply = state.activate(request, Instant::now());
        structured(reply.map_err(failure)?)
    })();
    call.json(&host, reply)
}

pub(super) fn json_body(body: &InvokeBody) -> Result<(&str, Option<&str>)> {
    let InvokeBody::Json(Value::Object(frame)) = body else {
        return Err(Code::InvalidInput);
    };
    let raw = frame
        .get("raw")
        .and_then(Value::as_str)
        .ok_or(Code::InvalidInput)?;
    let channel = frame.get("channel").and_then(Value::as_str);
    if frame.len() != 1 + usize::from(channel.is_some()) {
        return Err(Code::InvalidInput);
    }
    Ok((raw, channel))
}

fn consumer(body: &InvokeBody, control: bool) -> Result<wire::Consumer> {
    let (raw, channel) = json_body(body)?;
    if channel.is_some() {
        return Err(Code::InvalidInput);
    }
    wire::consumer(raw, control)
}

#[tauri::command]
fn plugin_control(
    window: WebviewWindow,
    host: Managed<'_>,
    request: IpcRequest<'_>,
) -> Reply<Value> {
    let call = Call::start(&host, &window, "plugin_control", request.body());
    let reply = (|| {
        let msg = consumer(request.body(), true).map_err(failure)?;
        let (_, mut state) = caller(&window, &host, Some(Role::Consumer))?;
        state.control(msg, Instant::now()).map_err(failure)?;
        Ok(json!({"v":1,"result":null}))
    })();
    call.json(&host, reply)
}

#[tauri::command]
async fn plugin_request(
    window: WebviewWindow,
    host: Managed<'_>,
    request: IpcRequest<'_>,
) -> Reply<Response> {
    let call = Call::start(&host, &window, "plugin_request", request.body());
    let reply = request_bytes(&window, &host, request.body()).await;
    call.finish(&host, reply, |bytes| Some(bytes.len()))
        .map(Response::new)
}

async fn request_bytes(window: &WebviewWindow, host: &Host, body: &InvokeBody) -> Reply<Vec<u8>> {
    let msg = consumer(body, false).map_err(failure)?;
    let dispatch = {
        let (_, mut state) = caller(window, host, Some(Role::Consumer))?;
        state.dispatch(msg, Instant::now()).map_err(failure)?
    };
    let bytes = match dispatch {
        Dispatch::Setup(channel, Setup { id, notice, ready }) => {
            let diagnostic = host
                .lock()
                .record_notice(Role::Editor, "editor_capture", &notice);
            if channel.send(notice).is_err() {
                let mut state = host.lock();
                state.freeze(Some(Failure::Transport));
                state.owner.abort(&id, Instant::now());
                return Err(failure(Code::Unavailable));
            }
            if diagnostic {
                host.lock().notice_sent("capture");
            }
            ready
                .await
                .unwrap_or(Err(Code::Unavailable))
                .map_err(failure)?;
            host.lock().owner.description(&id, Instant::now())
        }
        Dispatch::Read(read, snapshot_id, request_id) => {
            run_read(host, read, snapshot_id, request_id).await
        }
        Dispatch::Paused(wait, snapshot_id, request_id) => {
            host.send_signal().map_err(failure)?;
            let read = wait.await.unwrap_or(Err(Code::Revoked)).map_err(failure)?;
            run_read(host, read, snapshot_id, request_id).await
        }
    };
    bytes.map_err(failure)
}

async fn run_read(
    host: &Host,
    read: Read,
    snapshot_id: String,
    request_id: String,
) -> Result<Vec<u8>> {
    let ready = host.lock().owner.check_read(&read, Instant::now());
    let result = match ready {
        Ok(()) => {
            let snapshot = read.snapshot.clone();
            let chapter = read.chapter.clone();
            tauri::async_runtime::spawn_blocking(move || snapshot.read(&chapter))
                .await
                .unwrap_or(Err(Code::Unavailable))
        }
        Err(code) => Err(code),
    };
    let bytes = host
        .lock()
        .finish_read(read, &snapshot_id, &request_id, result, Instant::now())?;
    host.send_signal()?;
    Ok(bytes)
}

fn editor_step(
    window: &WebviewWindow,
    host: &Host,
    body: &InvokeBody,
) -> Reply<Option<(owner::Job, Option<Vec<u8>>)>> {
    let (_, mut state) = caller(window, host, Some(Role::Editor))?;
    let now = Instant::now();
    let (id, frame) = match body {
        InvokeBody::Raw(bytes) => {
            let attempt = bytes
                .get(2..18)
                .ok_or_else(|| failure(Code::InvalidInput))?;
            let id = format!("{:032x}", u128::from_be_bytes(attempt.try_into().unwrap()));
            if bytes.len() > 65536 {
                state.owner.abort(&id, now);
                return Err(failure(Code::LimitExceeded));
            }
            (id, Some(bytes.clone()))
        }
        InvokeBody::Json(_) => {
            let (raw, channel) = json_body(body).map_err(failure)?;
            let editor = wire::editor(raw, channel.is_some()).map_err(failure)?;
            match editor {
                Editor::Enroll { session } => {
                    state.verify(Role::Editor, &session).map_err(failure)?;
                    if state.editor.is_some() {
                        return Err(failure(Code::InvalidInput));
                    }
                    let id = channel
                        .unwrap()
                        .parse::<JavaScriptChannelId>()
                        .map_err(|_| failure(Code::InvalidInput))?;
                    state.editor = Some(id.channel_on(window.as_ref().clone()));
                    return Ok(None);
                }
                Editor::Pin {
                    session,
                    attempt_id,
                    position_id,
                    sequence,
                } => {
                    state.verify(Role::Editor, &session).map_err(failure)?;
                    let State { count, owner, .. } = &mut *state;
                    if let Some(runtime) = count {
                        runtime.pin(owner, &session, &attempt_id, &position_id, sequence, now)
                    } else {
                        owner.pin(&attempt_id, &position_id, sequence, now)
                    }
                    .map_err(failure)?;
                    return Ok(None);
                }
                Editor::Abort {
                    session,
                    attempt_id,
                } => {
                    state.verify(Role::Editor, &session).map_err(failure)?;
                    state.owner.abort(&attempt_id, now);
                    return Ok(None);
                }
                Editor::Finish {
                    session,
                    attempt_id,
                } => {
                    state.verify(Role::Editor, &session).map_err(failure)?;
                    (attempt_id, None)
                }
            }
        }
    };
    let job = state.owner.begin(&id, now).map_err(failure)?;
    if frame.is_some() {
        state.frame();
    }
    Ok(Some((job, frame)))
}

#[tauri::command]
async fn editor_capture(
    window: WebviewWindow,
    host: Managed<'_>,
    request: IpcRequest<'_>,
) -> Reply<Value> {
    let call = Call::start(&host, &window, "editor_capture", request.body());
    let reply = capture(&window, &host, request.body()).await;
    call.json(&host, reply)
}

async fn capture(window: &WebviewWindow, host: &Host, body: &InvokeBody) -> Reply<Value> {
    let Some((job, frame)) = editor_step(window, host, body)? else {
        return Ok(json!({"v":1,"result":null}));
    };
    let outcome = tauri::async_runtime::spawn_blocking(move || job.run(frame))
        .await
        .unwrap_or(Err(Code::Unavailable));
    let result = host
        .lock()
        .owner
        .complete(outcome, Instant::now())
        .map_err(failure)?;
    Ok(json!({"v":1,"result":result}))
}

#[tauri::command]
fn fixture_report(window: WebviewWindow, host: Managed<'_>, request: IpcRequest<'_>) -> Reply<()> {
    let call = Call::start(&host, &window, "fixture_report", request.body());
    let reply = report(&window, &host, request.body());
    call.finish(&host, reply, |()| Some(b"null".len()))
}

fn report(window: &WebviewWindow, host: &Host, body: &InvokeBody) -> Reply<()> {
    let (role, mut state) = caller(window, host, None)?;
    if state.count.as_ref().is_some_and(|r| r.measure.is_some()) {
        let Ok((raw, None)) = json_body(body) else {
            state.freeze(Some(Failure::RejectedReport));
            return Err(failure(Code::InvalidInput));
        };
        let Some(passed) = state.receive_report(role, raw).map_err(failure)? else {
            return Ok(());
        };
        drop(state);
        if !passed {
            window.app_handle().exit(1);
        } else {
            host.send_signal().map_err(failure)?;
        }
        return Ok(());
    }
    let InvokeBody::Json(Value::Object(frame)) = body else {
        return Err(failure(Code::InvalidInput));
    };
    if frame.len() != 2 {
        return Err(failure(Code::InvalidInput));
    }
    let session = frame
        .get("session")
        .and_then(Value::as_str)
        .ok_or_else(|| failure(Code::InvalidInput))?;
    let passed = frame
        .get("passed")
        .and_then(Value::as_bool)
        .ok_or_else(|| failure(Code::InvalidInput))?;
    state.verify(role, session).map_err(failure)?;
    let counting = state.count.is_some();
    if counting && role == Role::Consumer && state.peers[role as usize].rounds != 2 {
        return Err(failure(Code::Revoked));
    }
    state.peers[role as usize].passed = passed;
    drop(state);
    println!(
        "{}: {}",
        role.label(counting),
        if passed { "passed" } else { "failed" }
    );
    if !passed {
        window.app_handle().exit(1);
    }
    Ok(())
}

fn create(app: &tauri::AppHandle, host: &Arc<Host>, role: Role) -> tauri::Result<()> {
    let counting = host.lock().count.is_some();
    let navigation = host.clone();
    let loading = host.clone();
    let closing = host.clone();
    let window = WebviewWindowBuilder::new(
        app,
        role.label(counting),
        WebviewUrl::App(role.entry(counting).into()),
    )
    .title(format!("Capture fixture: {}", role.label(counting)))
    .on_navigation(move |url| {
        navigation.reset(role, false);
        role.accepts(url, counting)
    })
    .on_page_load(move |_, payload| {
        if payload.event() == PageLoadEvent::Started {
            loading.reset(role, role.accepts(payload.url(), counting));
        }
    })
    .on_new_window(|_, _| NewWindowResponse::Deny)
    .build()?;
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            closing.reset_document(role, false, true);
        }
    });
    Ok(())
}

pub(in crate::plugin_native) fn run(
    context: tauri::Context<tauri::Wry>,
    counting: bool,
    selection: Option<(measurement::Trial, Profile)>,
) {
    let mut state = State::new().expect("capture initialization");
    if counting && state.start_count(selection).is_err() {
        eprintln!("Unable to seed or verify temporary word-count project");
        std::process::exit(1);
    }
    let host = Arc::new(Host(Mutex::new(state)));
    let owner = host.clone();
    let builder = tauri::Builder::default().manage(host.clone());
    let builder = if counting {
        counting::register(builder)
    } else {
        builder.invoke_handler(tauri::generate_handler![
            fixture_session,
            fixture_report,
            editor_capture,
            plugin_activation,
            plugin_request,
            plugin_control
        ])
    };
    let app = builder
        .setup(move |app| {
            for role in ROLES {
                create(app.handle(), &owner, role)?;
            }
            if selection.is_some() {
                app.get_webview_window(Role::Editor.label(true))
                    .ok_or("Missing measurement editor")?
                    .set_focus()?;
            }
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let deadline = Instant::now() + Duration::from_secs(75);
                loop {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    let (done, failed) = owner.lock().poll_trial(Instant::now(), deadline);
                    if done || failed {
                        handle.exit(if done { 0 } else { 1 });
                        break;
                    }
                }
            });
            Ok(())
        })
        .build(context)
        .expect("build capture fixture");
    let code = app.run_return(|_, _| {});
    if counting {
        if !counting::finish(&host, code) {
            std::process::exit(1);
        }
        return;
    }
    let state = host.lock();
    if code != 0 || !state.completed {
        std::process::exit(1);
    }
    println!(
        "Capture fixture passed: peak staged {} bytes, peak retained {} bytes",
        state.owner.peak_staged, state.owner.peak_retained
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_exact_local_entry_belongs_to_a_role() {
        for (role, counting) in ROLES.into_iter().flat_map(|r| [(r, false), (r, true)]) {
            let entry = role.entry(counting);
            for origin in [
                "tauri://localhost",
                "http://tauri.localhost",
                "https://tauri.localhost",
            ] {
                let url = tauri::Url::parse(&format!("{origin}/{entry}")).unwrap();
                for candidate in ROLES {
                    assert_eq!(candidate.accepts(&url, counting), candidate == role);
                    assert!(!candidate.accepts(&url, !counting));
                }
            }
            for url in [
                format!("https://localhost/{entry}"),
                format!("tauri://localhost/{entry}?x"),
                format!("tauri://localhost/{entry}#x"),
                format!("http://tauri.localhost:3000/{entry}"),
                format!("tauri://user@localhost/{entry}"),
            ] {
                assert!(!role.accepts(&tauri::Url::parse(&url).unwrap(), counting));
            }
        }
    }

    #[test]
    fn sessions_require_enrollment_and_denial_before_a_granted_reload() {
        let host = Host(Mutex::new(State::new().unwrap()));
        host.reset(Role::Consumer, true);
        host.reset(Role::Editor, true);
        let previous = {
            let mut state = host.lock();
            assert_eq!(state.session(Role::Consumer), Ok(None));
            let editor = state.session(Role::Editor).unwrap().unwrap();
            state.editor = Some(Channel::new(|_| Ok(())));
            let first = state.session(Role::Consumer).unwrap().unwrap();
            assert_eq!(first["round"], 1);
            assert!(!state.reader().unwrap().content_granted);
            assert_eq!(state.session(Role::Consumer), Err(Code::Revoked));
            assert_eq!(
                state.verify(Role::Consumer, editor["session"].as_str().unwrap()),
                Err(Code::Revoked)
            );
            first["session"].as_str().unwrap().to_owned()
        };
        host.reset(Role::Consumer, true);
        {
            let mut state = host.lock();
            assert_eq!(state.verify(Role::Consumer, &previous), Err(Code::Revoked));
            assert_eq!(state.session(Role::Consumer), Err(Code::Revoked));
            state.denied = true;
            let second = state.session(Role::Consumer).unwrap().unwrap();
            assert_eq!(second["round"], 2);
            assert!(state.reader().unwrap().content_granted);
        }
        host.reset(Role::Editor, false);
        assert!(host.lock().reader.is_none());
        host.reset(Role::Consumer, true);
        assert_eq!(host.lock().session(Role::Consumer), Err(Code::Revoked));
    }

    #[test]
    fn consumer_rejects_binary_channels_and_extra_wrapper_fields() {
        for body in [
            InvokeBody::Raw(vec![]),
            InvokeBody::Json(json!({"raw":42})),
            InvokeBody::Json(json!({"raw":"{}","channel":null})),
            InvokeBody::Json(json!({"raw":"{}","extra":true})),
        ] {
            assert_eq!(json_body(&body), Err(Code::InvalidInput));
        }
        let raw =
            json!({"v":1,"op":"cancel","credential":"a".repeat(32),"requestId":"1"}).to_string();
        let body = InvokeBody::Json(json!({"raw":raw,"channel":"channel"}));
        assert_eq!(consumer(&body, true).err(), Some(Code::InvalidInput));
    }
}
