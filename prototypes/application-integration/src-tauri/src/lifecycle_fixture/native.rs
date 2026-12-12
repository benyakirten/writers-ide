use super::{
    driver::{Driver, Input},
    report::{Evidence, Recorder},
    wire, Arguments,
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, SyncSender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{
    ipc::Channel, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    Workspace,
    Status,
}
impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::Status => "status",
        }
    }
    pub fn entry(self) -> &'static str {
        match self {
            Self::Workspace => "lifecycle-workspace.html",
            Self::Status => "lifecycle-status.html",
        }
    }
}
pub(super) struct Registration {
    pub document: String,
    pub role: Role,
    pub navigated: bool,
    pub attached: bool,
    pub revoked: bool,
    pub destroyed: bool,
}
pub(super) struct Bridge {
    pub sender: SyncSender<Input>,
    pub evidence: Evidence,
    pub owned: crate::owned::OwnedParent,
    pub registrations: Mutex<BTreeMap<String, Registration>>,
    pub generation: AtomicU64,
    pub attempt: Mutex<Option<String>>,
    pub exit: Mutex<Option<i32>>,
    pub deadline: Mutex<Instant>,
    pub stopped: AtomicBool,
}
impl Bridge {
    pub fn send(&self, input: Input) {
        if self.sender.try_send(input).is_err() {
            self.emergency("native input queue unavailable");
        }
    }
    pub fn emergency(&self, reason: &str) -> ! {
        // A blocked report write or poisoned worker must not disable containment.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(1));
            std::process::exit(1);
        });
        if let Ok(mut recorder) = self.evidence.try_lock() {
            let _ = recorder.finish(&self.owned, "failed", Some(reason.into()));
        }
        std::process::exit(1)
    }
    pub fn note(
        &self,
        origin: &'static str,
        kind: &str,
        document: &str,
        detail: &str,
    ) -> Result<String, String> {
        let attempt = self.attempt.lock().unwrap().clone();
        let generation = self.generation.load(Ordering::SeqCst);
        self.evidence
            .lock()
            .unwrap()
            .trace(origin, kind, document, attempt, generation, detail)
    }
    pub fn arm(&self) {
        *self.deadline.lock().unwrap() = Instant::now() + Duration::from_secs(120);
    }
}
fn fixed_url(url: &tauri::Url, role: Role) -> bool {
    ((url.scheme() == "tauri" && url.host_str() == Some("localhost"))
        || (matches!(url.scheme(), "http" | "https") && url.host_str() == Some("tauri.localhost")))
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.path() == format!("/{}", role.entry())
        && url.query().is_none()
        && url.fragment().is_none()
}
pub(super) fn create(
    bridge: &Arc<Bridge>,
    app: &tauri::AppHandle,
    role: Role,
    document: &str,
    variant: &str,
) -> Result<WebviewWindow, String> {
    let started = Instant::now();
    let label = format!("lifecycle-{}-{document}", role.name());
    {
        let mut registrations = bridge.registrations.lock().unwrap();
        if registrations.contains_key(&label) {
            return Err("native label reuse refused".into());
        }
        registrations.insert(
            label.clone(),
            Registration {
                document: document.into(),
                role,
                navigated: false,
                attached: false,
                revoked: false,
                destroyed: false,
            },
        );
    }
    bridge.note(
        "native-observation",
        "creation-reserved",
        document,
        role.name(),
    )?;
    let nav = bridge.clone();
    let nav_label = label.clone();
    let script = format!("Object.defineProperty(globalThis,'__LIFECYCLE_FIXTURE__',{{value:Object.freeze({}),writable:false,configurable:false}});", json!({"document":document,"variant":variant,"role":role.name(),"automatic": !super::manual(variant)}));
    let built = WebviewWindowBuilder::new(app, &label, WebviewUrl::App(role.entry().into()))
        .title(format!("Lifecycle smoke: {}", role.name()))
        .visible(false)
        .initialization_script(&script)
        .on_navigation(move |url| {
            let allowed = {
                let mut registrations = nav.registrations.lock().unwrap();
                let registration = registrations
                    .get_mut(&nav_label)
                    .expect("reserved before creation");
                let allowed = !registration.navigated
                    && !registration.revoked
                    && !registration.destroyed
                    && fixed_url(url, role);
                if allowed {
                    registration.navigated = true;
                } else {
                    registration.revoked = true;
                }
                allowed
            };
            if !allowed {
                nav.send(Input::Fatal(
                    "navigation refused; document preservation unverified".into(),
                ));
            }
            allowed
        })
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .build()
        .map_err(|_| "native creation failed or uncertain; registration retained")?;
    if bridge
        .registrations
        .lock()
        .unwrap()
        .get(&label)
        .is_none_or(|registration| registration.destroyed || registration.revoked)
    {
        return Err("document lost during creation; ownership retained".into());
    }
    bridge.note(
        "native-observation",
        "creation-returned",
        document,
        role.name(),
    )?;
    built
        .show()
        .map_err(|_| "native show failed or uncertain")?;
    if !built
        .is_visible()
        .map_err(|_| "native visibility unavailable")?
    {
        return Err("native show not observed".into());
    }
    if role == Role::Status && started.elapsed() > Duration::from_secs(5) {
        return Err("status native visibility exceeded five-second lab bound".into());
    }
    bridge.note("native-observation", "visible", document, role.name())?;
    Ok(built)
}
fn window_event(window: &tauri::Window, event: &WindowEvent) {
    let bridge = window.state::<Arc<Bridge>>();
    let registration = {
        let mut registrations = bridge.registrations.lock().unwrap();
        let Some(registration) = registrations.get_mut(window.label()) else {
            return;
        };
        if matches!(event, WindowEvent::Destroyed) {
            registration.destroyed = true;
            registration.revoked = true;
        }
        (registration.document.clone(), registration.role)
    };
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            let evidence = bridge.note(
                "native-hook",
                "close-veto",
                &registration.0,
                "prevent_close called synchronously",
            );
            match evidence {
                Ok(ordinal) => bridge.send(Input::Close(registration.1, ordinal)),
                Err(error) => bridge.send(Input::Fatal(error)),
            }
        }
        WindowEvent::Focused(focused) => {
            if let Err(error) = bridge.note(
                "native-hook",
                "focus-changed",
                &registration.0,
                if *focused { "focused" } else { "unfocused" },
            ) {
                bridge.send(Input::Fatal(error));
            }
        }
        WindowEvent::Destroyed => {
            let evidence = bridge.note(
                "native-hook",
                "destroyed",
                &registration.0,
                "exact pre-registered native label",
            );
            match evidence {
                Ok(ordinal) => bridge.send(Input::Destroyed(registration.1, ordinal)),
                Err(error) => bridge.send(Input::Fatal(error)),
            }
        }
        _ => {}
    }
}
async fn command(
    webview: WebviewWindow,
    raw: String,
    events: Channel<String>,
    role: Role,
) -> Result<String, String> {
    let request = wire::parse(&raw)?;
    // url() can synchronously dispatch to the UI thread. No state lock spans it.
    let url = webview.url().map_err(|_| "actual caller URL unavailable")?;
    let bridge = webview.state::<Arc<Bridge>>().inner().clone();
    {
        let mut registrations = bridge.registrations.lock().unwrap();
        let registration = registrations
            .get_mut(webview.label())
            .ok_or("unknown actual caller")?;
        if registration.role != role
            || !fixed_url(&url, role)
            || !registration.navigated
            || registration.revoked
            || registration.destroyed
            || registration.document != request.document
        {
            return Err("actual caller/document mismatch".into());
        }
        if matches!(request.operation, wire::Operation::Attach {}) {
            if registration.attached {
                return Err("document already attached".into());
            }
            registration.attached = true;
        } else if !registration.attached {
            return Err("attach required".into());
        }
    }
    let (reply, receiver) = mpsc::sync_channel(1);
    bridge.send(Input::Request {
        role,
        request,
        events,
        reply,
    });
    let waited =
        tauri::async_runtime::spawn_blocking(move || receiver.recv_timeout(Duration::from_secs(5)))
            .await
            .map_err(|_| "IPC waiter failed")?;
    match waited {
        Ok(result) => result,
        Err(_) => {
            bridge.send(Input::Fatal("bounded IPC wait expired".into()));
            Err("bounded IPC wait expired".into())
        }
    }
}
#[tauri::command]
pub async fn lifecycle_workspace(
    webview: WebviewWindow,
    raw: String,
    events: Channel<String>,
) -> Result<String, String> {
    command(webview, raw, events, Role::Workspace).await
}
#[tauri::command]
pub async fn lifecycle_status(
    webview: WebviewWindow,
    raw: String,
    events: Channel<String>,
) -> Result<String, String> {
    command(webview, raw, events, Role::Status).await
}
pub(super) fn run(arguments: Arguments) -> Result<(), String> {
    let (sender, receiver) = mpsc::sync_channel(128);
    let evidence = Arc::new(Mutex::new(Recorder::new(
        &arguments.owned,
        &arguments.variant,
    )));
    let bridge = Arc::new(Bridge {
        sender,
        evidence,
        owned: arguments.owned.clone(),
        registrations: Mutex::new(BTreeMap::new()),
        generation: AtomicU64::new(0),
        attempt: Mutex::new(None),
        exit: Mutex::new(None),
        deadline: Mutex::new(Instant::now() + Duration::from_secs(30)),
        stopped: AtomicBool::new(false),
    });
    let worker_bridge = bridge.clone();
    let worker =
        std::thread::spawn(move || Driver::new(worker_bridge, arguments.variant).run(receiver));
    let watchdog_bridge = bridge.clone();
    let watchdog = std::thread::spawn(move || {
        while !watchdog_bridge.stopped.load(Ordering::SeqCst) {
            if Instant::now() >= *watchdog_bridge.deadline.lock().unwrap() {
                watchdog_bridge
                    .emergency("native setup/case watchdog expired; test containment, not Force");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    let setup_bridge = bridge.clone();
    let application = tauri::Builder::default()
        .manage(bridge.clone())
        .invoke_handler(tauri::generate_handler![
            lifecycle_workspace,
            lifecycle_status
        ])
        .on_window_event(window_event)
        .on_menu_event(|app, event| {
            if event.id().as_ref() == "lifecycle-explicit-quit" {
                app.state::<Arc<Bridge>>().send(Input::Quit);
            }
        })
        .setup(move |app| {
            let quit = tauri::menu::MenuItem::with_id(
                app,
                "lifecycle-explicit-quit",
                "Quit lifecycle fixture",
                true,
                Some("CmdOrCtrl+Q"),
            )?;
            let submenu =
                tauri::menu::Submenu::with_items(app, "Lifecycle fixture", true, &[&quit])?;
            let menu = tauri::menu::Menu::with_items(app, &[&submenu])?;
            app.set_menu(menu)?;
            setup_bridge.send(Input::Start(app.handle().clone()));
            Ok(())
        })
        .build(crate::campaign::context())
        .map_err(|_| "lifecycle app construction failed".to_owned());
    let application = match application {
        Ok(application) => application,
        Err(error) => {
            bridge.send(Input::Fatal(error.clone()));
            bridge.stopped.store(true, Ordering::SeqCst);
            return Err(error);
        }
    };
    let event_bridge = bridge.clone();
    application.run(move |_, event| {
        if let RunEvent::ExitRequested { api, code, .. } = event {
            let permitted = {
                let mut permit = event_bridge.exit.lock().unwrap();
                if permit.is_some() && *permit == code {
                    permit.take();
                    true
                } else {
                    false
                }
            };
            if !permitted {
                api.prevent_exit();
                // An unspecified exit source is not proof of explicit Quit.
                let document = event_bridge.registrations.lock().unwrap().values()
                    .find(|registration| registration.role == Role::Workspace)
                    .map(|registration| registration.document.clone());
                let attempt = event_bridge.attempt.lock().unwrap().clone();
                let generation = event_bridge.generation.load(Ordering::SeqCst);
                {
                    let mut recorder = event_bridge.evidence.lock().unwrap();
                    // The lab evidence interval ends atomically with its terminal marker.
                    // Later exits are still vetoed; they cannot amend a closed case.
                    if recorder.is_closed() {
                        return;
                    }
                    if let Some(document) = document {
                        let recorded = recorder.trace("native-hook", "exit-veto", &document, attempt, generation, if code.is_none() { "prevent_exit called synchronously; source unclassified, not explicit Quit" } else { "prevent_exit called synchronously; no matching one-shot permit" });
                        if recorded.is_err() {
                            drop(recorder);
                            event_bridge.emergency("cannot record native exit veto");
                        }
                    }
                    if !recorder.report.gates.iter().any(|gate| gate == "unclassified-native-exit-source") {
                        recorder.report.gates.push("unclassified-native-exit-source".into());
                    }
                }
                event_bridge.send(Input::ExitVeto(code));
            }
        }
    });
    bridge.send(Input::Stop);
    let join_deadline = Instant::now() + Duration::from_secs(5);
    while !worker.is_finished() {
        if Instant::now() >= join_deadline {
            bridge.emergency("native driver did not stop within bounded join grace");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    worker.join().map_err(|_| "lifecycle worker panicked")?;
    bridge.stopped.store(true, Ordering::SeqCst);
    let watchdog_deadline = Instant::now() + Duration::from_secs(1);
    while !watchdog.is_finished() {
        if Instant::now() >= watchdog_deadline {
            bridge.emergency("native watchdog did not stop within bounded join grace");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    watchdog.join().map_err(|_| "lifecycle watchdog panicked")?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_entries_are_role_specific() {
        for role in [Role::Workspace, Role::Status] {
            assert!(fixed_url(
                &format!("tauri://localhost/{}", role.entry())
                    .parse()
                    .unwrap(),
                role
            ));
            for suffix in ["?query", "#fragment"] {
                assert!(!fixed_url(
                    &format!("tauri://localhost/{}{suffix}", role.entry())
                        .parse()
                        .unwrap(),
                    role
                ));
            }
            assert!(!fixed_url(
                &format!("https://evil.test/{}", role.entry())
                    .parse()
                    .unwrap(),
                role
            ));
        }
    }
}
