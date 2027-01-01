//! The only application that registers the three private plugin routes.
#[allow(dead_code)]
#[path = "../../../../src-tauri/src/plugin_native/activation/mod.rs"]
mod activation;
#[path = "capture/mod.rs"]
mod capture;
#[path = "../../../../src-tauri/src/plugin_native/fixture/mod.rs"]
mod fixture;
#[path = "host.rs"]
mod host;
#[path = "index.rs"]
mod index;
#[allow(dead_code)]
#[path = "../../../../src-tauri/src/plugin_native/requests/mod.rs"]
mod requests;
#[allow(dead_code)]
#[path = "../../../../src-tauri/src/plugin_native/wire/mod.rs"]
mod wire;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use host::{Host, Role, State};
use serde_json::{json, Value};
use std::{
    sync::{Arc, MutexGuard},
    time::{Duration, Instant},
};
use tauri::{
    ipc::{Channel, InvokeBody, JavaScriptChannelId, Request as IpcRequest, Response},
    webview::{NewWindowResponse, PageLoadEvent},
    Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use wire::{
    request::{decode, Request, Route, Service},
    Code,
};

type Owner<'a> = tauri::State<'a, Arc<Host>>;
type Reply<T> = Result<T, Value>;

fn failure(code: Code) -> Value {
    json!({"v":1,"code":code})
}

fn structured(bytes: Vec<u8>) -> Reply<Value> {
    serde_json::from_slice(&bytes).map_err(|_| failure(Code::Unavailable))
}

fn message(route: Route, body: &InvokeBody) -> Result<Request, Code> {
    let InvokeBody::Json(Value::Object(frame)) = body else {
        return Err(Code::InvalidInput);
    };
    let channel = frame.contains_key("channel");
    if frame.len() != 1 + usize::from(channel) {
        return Err(Code::InvalidInput);
    }
    let raw = frame
        .get("raw")
        .and_then(Value::as_str)
        .ok_or(Code::InvalidInput)?;
    decode(route, raw, channel)
}

fn caller<'a>(
    window: &WebviewWindow,
    host: &'a Host,
    workspace_only: bool,
) -> Reply<(Role, MutexGuard<'a, State>)> {
    let role = match window.label() {
        "workspace" => Role::Workspace,
        "probe" if !workspace_only => Role::Probe,
        _ => return Err(failure(Code::Revoked)),
    };
    // URL lookup may synchronously call the UI thread. Do not hold the owner lock.
    let captured = host.lock().peer(role).generation;
    let url = window.url().map_err(|_| failure(Code::Revoked))?;
    let mut state = host.lock();
    if !role.accepts(&url) || state.peer(role).generation != captured {
        return Err(failure(Code::Revoked));
    }
    if workspace_only && (state.workspace.session.is_none() || state.workspace.passed) {
        return Err(failure(Code::Revoked));
    }
    Ok((role, state))
}

#[tauri::command]
fn fixture_session(window: WebviewWindow, host: Owner<'_>) -> Reply<Value> {
    let (role, mut state) = caller(&window, &host, false)?;
    let peer = state.peer(role);
    let session = peer.handshake(role).map_err(failure)?;
    Ok(json!({"session":session,"round":peer.round}))
}

fn deliver(host: &Host, session: &str, offers: Channel<Value>, offer: Vec<u8>) -> Reply<()> {
    let value = structured(offer)?;
    if offers.send(value).is_err() {
        host.reset(Role::Workspace, Some(session), false);
        return Err(failure(Code::Unavailable));
    }
    Ok(())
}

#[tauri::command]
fn fixture_enroll(
    window: WebviewWindow,
    host: Owner<'_>,
    session: String,
    offers: Channel<Value>,
) -> Reply<()> {
    let offer = {
        let (_, mut state) = caller(&window, &host, true)?;
        state.enroll(&session, offers.clone()).map_err(failure)?
    };
    deliver(&host, &session, offers, offer)
}

#[tauri::command]
fn fixture_recover(window: WebviewWindow, host: Owner<'_>, session: String) -> Reply<()> {
    let (offers, offer) = {
        let (_, mut state) = caller(&window, &host, true)?;
        state.workspace.verify(&session).map_err(failure)?;
        let reader = state.reader().map_err(failure)?;
        let offer = reader
            .activation
            .recover(&reader.document, Instant::now())
            .map_err(failure)?;
        (reader.offers.clone(), offer)
    };
    deliver(&host, &session, offers, offer)
}

#[tauri::command]
fn fixture_status(window: WebviewWindow, host: Owner<'_>, session: String) -> Reply<Value> {
    let (_, state) = caller(&window, &host, true)?;
    state.workspace.verify(&session).map_err(failure)?;
    Ok(
        json!({"pending":state.pending,"cancelled":state.cancelled,"subscriptions":state.index.count(),"peak":state.index.peak}),
    )
}

#[tauri::command]
async fn fixture_advance(window: WebviewWindow, host: Owner<'_>, session: String) -> Reply<()> {
    drop(caller(&window, &host, true)?);
    host.advance(&session).await.map_err(failure)
}

#[tauri::command]
fn plugin_activation(
    window: WebviewWindow,
    host: Owner<'_>,
    request: IpcRequest<'_>,
) -> Reply<Value> {
    let request = message(Route::Activation, request.body()).map_err(failure)?;
    let bytes = {
        let (_, mut state) = caller(&window, &host, true)?;
        let result = state.lifecycle(request);
        let retired = state.retire_stopped();
        drop(state);
        drop(retired);
        result.map_err(failure)?
    };
    structured(bytes)
}

#[tauri::command]
fn plugin_control(window: WebviewWindow, host: Owner<'_>, request: IpcRequest<'_>) -> Reply<Value> {
    let request = message(Route::Control, request.body()).map_err(failure)?;
    let (_, mut state) = caller(&window, &host, true)?;
    let result = match request {
        Request::AckIndex { .. } => state.acknowledge(request),
        _ => state.control(request).map(|()| None),
    };
    let retired = state.retire_stopped();
    drop(state);
    drop(retired);
    if let Some(notice) = result.map_err(failure)? {
        host.notify(notice).map_err(failure)?;
    }
    Ok(json!({"v":1,"result":null}))
}

async fn read(host: &Host, work: requests::Work) -> Result<Vec<u8>, Code> {
    // At most two small read tasks can wait here. The activation/control handlers
    // never join this wait or acquire a service slot.
    let found = loop {
        {
            let mut state = host.lock();
            match state.requests.start(&work, Instant::now()) {
                Err(code) => return state.settle(Err(code)),
                Ok(None) => {}
                Ok(Some(Service::Read { path })) => break path == "fixture.bin",
                Ok(Some(_)) => unreachable!("only reads are admitted"),
            }
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    let worker = work.clone();
    let result =
        tokio::task::spawn_blocking(move || fixture::memory::read_memory(worker, found, None))
            .await
            .unwrap_or(Err(Code::Unavailable));
    let mut state = host.lock();
    let delivery = state.requests.finish(&work, Instant::now()).and(result);
    state.settle(delivery)
}

#[tauri::command]
async fn plugin_request(
    window: WebviewWindow,
    host: Owner<'_>,
    request: IpcRequest<'_>,
) -> Reply<Response> {
    let body = request.body();
    let request = message(Route::Request, body).map_err(failure)?;
    if let Request::Service {
        request_id,
        operation: Service::SubscribeIndex,
        ..
    } = &request
    {
        let id = request_id.clone();
        let InvokeBody::Json(frame) = body else {
            return Err(failure(Code::InvalidInput));
        };
        let channel_id = frame["channel"]
            .as_str()
            .and_then(|value| value.parse::<JavaScriptChannelId>().ok())
            .ok_or_else(|| failure(Code::InvalidInput))?;
        let channel = channel_id.channel_on(window.as_ref().clone());
        let work = {
            let (_, mut state) = caller(&window, &host, true)?;
            state.subscribe(request).map_err(failure)?
        };
        host.setup_index(work, id, channel).await.map_err(failure)?;
        return json_response(wire::reply::ack().map_err(failure)?);
    }
    let work = {
        let (_, mut state) = caller(&window, &host, true)?;
        if matches!(request, Request::TakeIndex { .. }) {
            let data = state.take(request).map_err(failure)?;
            drop(state);
            return json_response(data);
        }
        state.admit(request).map_err(failure)?
    };
    let result = read(&host, work).await;
    result.map(Response::new).map_err(failure)
}

fn json_response(encoded: Vec<u8>) -> Reply<Response> {
    let json = String::from_utf8(encoded).map_err(|_| failure(Code::Unavailable))?;
    Ok(Response::new(json))
}

#[tauri::command]
fn fixture_report(
    window: WebviewWindow,
    host: Owner<'_>,
    session: String,
    passed: bool,
) -> Reply<()> {
    let (role, mut state) = caller(&window, &host, false)?;
    let peer = state.peer(role);
    peer.verify(&session).map_err(failure)?;
    peer.passed = passed;
    let done = state.passed();
    drop(state);
    println!(
        "{}: {}",
        role.label(),
        if passed { "passed" } else { "failed" }
    );
    if !passed || done {
        window.app_handle().exit(if done { 0 } else { 1 });
    }
    Ok(())
}

fn create(app: &tauri::AppHandle, host: &Arc<Host>, role: Role) -> tauri::Result<()> {
    let navigation = host.clone();
    let loading = host.clone();
    let closing = host.clone();
    let window = WebviewWindowBuilder::new(app, role.label(), WebviewUrl::App(role.entry().into()))
        .title(format!("Native services fixture: {}", role.label()))
        .on_navigation(move |url| {
            navigation.reset(role, None, false);
            role.accepts(url)
        })
        .on_page_load(move |_, payload| {
            if payload.event() == PageLoadEvent::Started {
                loading.reset(role, None, role.accepts(payload.url()));
            }
        })
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()?;
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            closing.reset(role, None, false);
        }
    });
    Ok(())
}

pub(super) fn run() {
    let context = tauri::generate_context!();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match capture::measurement::select(&args) {
        Ok(Some((trial, diagnostic))) => {
            return capture::run(context, true, Some(trial), diagnostic)
        }
        Ok(None) => {}
        Err(reason) => {
            eprintln!("{reason}");
            std::process::exit(1);
        }
    }
    if args.iter().any(|arg| arg == "--word-count") {
        if args.len() != 1 {
            eprintln!("The word-count fixture takes no other arguments");
            std::process::exit(1);
        }
        return capture::run(context, true, None, false);
    }
    if args.iter().any(|arg| arg == "--capture") {
        return capture::run(context, false, None, false);
    }
    let host = Arc::new(Host::default());
    let owner = host.clone();
    let app = tauri::Builder::default()
        .manage(host.clone())
        .invoke_handler(tauri::generate_handler![
            fixture_session,
            fixture_enroll,
            fixture_recover,
            fixture_status,
            fixture_advance,
            fixture_report,
            plugin_activation,
            plugin_request,
            plugin_control
        ])
        .setup(move |app| {
            create(app.handle(), &owner, Role::Workspace)?;
            create(app.handle(), &owner, Role::Probe)?;
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(30)).await;
                eprintln!("Native services fixture timed out");
                handle.exit(1);
            });
            Ok(())
        })
        .build(context)
        .expect("build native services fixture");
    let code = app.run_return(|_, _| {});
    if code != 0 || !host.lock().passed() {
        std::process::exit(1);
    }
    println!("Native services fixture passed");
}
