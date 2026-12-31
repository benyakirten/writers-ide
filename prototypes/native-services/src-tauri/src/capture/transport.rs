//! Command set and fixed document roles for --capture only.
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Editor,
    Consumer,
    Probe,
}
const ROLES: [Role; 3] = [Role::Editor, Role::Consumer, Role::Probe];
impl Role {
    fn label(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::Consumer => "consumer",
            Self::Probe => "capture-probe",
        }
    }
    fn entry(self) -> String {
        format!("{}.html", self.label())
    }
    fn accepts(self, url: &tauri::Url) -> bool {
        matches!(
            (url.scheme(), url.host_str()),
            ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost"))
        ) && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == format!("/{}", self.entry())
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
    denied: bool,
    completed: bool,
}

impl State {
    fn new() -> Result<Self> {
        Ok(Self {
            peers: Default::default(),
            window: Window::default(),
            reader: None,
            editor: None,
            owner: Owner::new()?,
            denied: false,
            completed: false,
        })
    }
    fn reader(&mut self) -> Result<&mut Reader> {
        self.reader.as_mut().ok_or(Code::Revoked)
    }
    fn session(&mut self, role: Role) -> Result<Option<Value>> {
        let peer = &mut self.peers[role as usize];
        if !peer.ready
            || peer.session.is_some()
            || peer.rounds >= if role == Role::Consumer { 2 } else { 1 }
        {
            return Err(Code::Revoked);
        }
        let session = token()?;
        let reply = match role {
            Role::Editor => json!({"session":session,"positionId":self.owner.position}),
            Role::Probe => json!({"session":session}),
            Role::Consumer => {
                if self.editor.is_none() {
                    return Ok(None);
                }
                let granted = peer.rounds == 1;
                if granted && !self.denied {
                    return Err(Code::Revoked);
                }
                let (reader, offer) = Reader::new(&self.window, granted, Instant::now())?;
                self.reader = Some(reader);
                json!({"session":session,"round":peer.rounds+1,"offer":offer})
            }
        };
        peer.rounds += 1;
        peer.session = Some(session);
        Ok(Some(reply))
    }
    fn passed(&self) -> bool {
        self.denied
            && self.peers.iter().all(|peer| peer.passed)
            && self.owner.claims == 4
            && self.owner.idle()
    }
    fn verify(&self, role: Role, session: &str) -> Result<()> {
        if self.peers[role as usize].session.as_deref() != Some(session) {
            return Err(Code::Revoked);
        }
        Ok(())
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
                let setup = self.owner.start(lease, msg.request_id, live, now)?;
                Ok(Dispatch::Setup(channel, setup))
            }
            Operation::Read {
                snapshot_id,
                chapter_id,
            } => self
                .owner
                .read(&lease, msg.request_id, snapshot_id, chapter_id, now)
                .map(Dispatch::Read),
            _ => Err(Code::InvalidInput),
        }
    }
}

enum Dispatch {
    Setup(Channel<Value>, Setup),
    Read(Read),
}
struct Host(Mutex<State>);
type Managed<'a> = tauri::State<'a, Arc<Host>>;
impl Host {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().expect("capture owner failed")
    }
    fn reset(&self, role: Role, ready: bool) {
        let mut state = self.lock();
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
                let retired = state.editor.take();
                drop(state);
                drop(retired);
            }
            Role::Probe => {}
        }
    }
}

// The generation must survive the synchronous WebView URL lookup. No native
// state lock is held across transport, channel retirement or async work.
fn caller<'a>(
    window: &WebviewWindow,
    host: &'a Host,
    required: Option<Role>,
) -> Reply<(Role, MutexGuard<'a, State>)> {
    let role = ROLES
        .into_iter()
        .find(|r| r.label() == window.label())
        .ok_or_else(|| failure(Code::Revoked))?;
    if required.is_some_and(|expected| role != expected) {
        return Err(failure(Code::Revoked));
    }
    let generation = host.lock().peers[role as usize].generation;
    let url = window.url().map_err(|_| failure(Code::Revoked))?;
    let state = host.lock();
    let peer = &state.peers[role as usize];
    if !role.accepts(&url)
        || !peer.ready
        || peer.generation != generation
        || (required.is_some() && peer.session.is_none())
    {
        return Err(failure(Code::Revoked));
    }
    Ok((role, state))
}

#[tauri::command]
async fn fixture_session(window: WebviewWindow, host: Managed<'_>) -> Reply<Value> {
    let (role, generation) = {
        let (role, state) = caller(&window, &host, None)?;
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
    let request = message(Route::Activation, request.body()).map_err(failure)?;
    let (_, mut state) = caller(&window, &host, Some(Role::Consumer))?;
    let reader = state.reader().map_err(failure)?;
    let now = Instant::now();
    let reply = reader.activation.handle(&reader.document, request, now);
    state.owner.poll(now);
    structured(reply.map_err(failure)?)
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
    let msg = consumer(request.body(), true).map_err(failure)?;
    let (_, mut state) = caller(&window, &host, Some(Role::Consumer))?;
    let State { owner, reader, .. } = &mut *state;
    let reader = reader.as_mut().ok_or_else(|| failure(Code::Revoked))?;
    owner
        .control(reader, msg, Instant::now())
        .map_err(failure)?;
    Ok(json!({"v":1,"result":null}))
}

#[tauri::command]
async fn plugin_request(
    window: WebviewWindow,
    host: Managed<'_>,
    request: IpcRequest<'_>,
) -> Reply<Response> {
    let msg = consumer(request.body(), false).map_err(failure)?;
    let dispatch = {
        let (_, mut state) = caller(&window, &host, Some(Role::Consumer))?;
        state.dispatch(msg, Instant::now()).map_err(failure)?
    };
    let bytes = match dispatch {
        Dispatch::Setup(channel, Setup { id, notice, ready }) => {
            if channel.send(notice).is_err() {
                host.lock().owner.abort(&id, Instant::now());
                return Err(failure(Code::Unavailable));
            }
            ready
                .await
                .unwrap_or(Err(Code::Unavailable))
                .map_err(failure)?;
            host.lock().owner.description(&id, Instant::now())
        }
        Dispatch::Read(read) => {
            let snapshot = read.snapshot.clone();
            let chapter = read.chapter.clone();
            let result = tauri::async_runtime::spawn_blocking(move || snapshot.read(&chapter))
                .await
                .unwrap_or(Err(Code::Unavailable));
            host.lock().owner.deliver(read, result, Instant::now())
        }
    };
    bytes.map(Response::new).map_err(failure)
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
                    state
                        .owner
                        .pin(&attempt_id, &position_id, sequence, now)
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
    Ok(Some((job, frame)))
}

#[tauri::command]
async fn editor_capture(
    window: WebviewWindow,
    host: Managed<'_>,
    request: IpcRequest<'_>,
) -> Reply<Value> {
    let Some((job, frame)) = editor_step(&window, &host, request.body())? else {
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
fn fixture_report(
    window: WebviewWindow,
    host: Managed<'_>,
    session: String,
    passed: bool,
) -> Reply<()> {
    let (role, mut state) = caller(&window, &host, None)?;
    state.verify(role, &session).map_err(failure)?;
    state.peers[role as usize].passed = passed;
    drop(state);
    println!(
        "{}: {}",
        role.label(),
        if passed { "passed" } else { "failed" }
    );
    if !passed {
        window.app_handle().exit(1);
    }
    Ok(())
}

fn create(app: &tauri::AppHandle, host: &Arc<Host>, role: Role) -> tauri::Result<()> {
    let navigation = host.clone();
    let loading = host.clone();
    let closing = host.clone();
    let window = WebviewWindowBuilder::new(app, role.label(), WebviewUrl::App(role.entry().into()))
        .title(format!("Capture fixture: {}", role.label()))
        .on_navigation(move |url| {
            navigation.reset(role, false);
            role.accepts(url)
        })
        .on_page_load(move |_, payload| {
            if payload.event() == PageLoadEvent::Started {
                loading.reset(role, role.accepts(payload.url()));
            }
        })
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()?;
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            closing.reset(role, false);
        }
    });
    Ok(())
}

pub(in crate::plugin_native) fn run(context: tauri::Context<tauri::Wry>) {
    let host = Arc::new(Host(Mutex::new(
        State::new().expect("capture initialization"),
    )));
    let owner = host.clone();
    let app = tauri::Builder::default()
        .manage(host.clone())
        .invoke_handler(tauri::generate_handler![
            fixture_session,
            fixture_report,
            editor_capture,
            plugin_activation,
            plugin_request,
            plugin_control
        ])
        .setup(move |app| {
            for role in ROLES {
                create(app.handle(), &owner, role)?;
            }
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let deadline = Instant::now() + Duration::from_secs(75);
                loop {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    let done = {
                        let mut state = owner.lock();
                        state.owner.poll(Instant::now());
                        state.completed = state.passed();
                        state.completed
                    };
                    if done || Instant::now() >= deadline {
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
        for role in ROLES {
            let entry = role.entry();
            for origin in [
                "tauri://localhost",
                "http://tauri.localhost",
                "https://tauri.localhost",
            ] {
                let url = tauri::Url::parse(&format!("{origin}/{entry}")).unwrap();
                for candidate in ROLES {
                    assert_eq!(candidate.accepts(&url), candidate == role);
                }
            }
            for url in [
                format!("https://localhost/{entry}"),
                format!("tauri://localhost/{entry}?x"),
                format!("tauri://localhost/{entry}#x"),
                format!("http://tauri.localhost:3000/{entry}"),
                format!("tauri://user@localhost/{entry}"),
            ] {
                assert!(!role.accepts(&tauri::Url::parse(&url).unwrap()));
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
