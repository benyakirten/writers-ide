use super::{
    driver::{Driver, Input},
    report::{Evidence, Recorder},
    wire, Arguments,
};
use crate::plugin_management::lifecycle::Owner;
use serde_json::json;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Binding {
    pub label: String,
    pub document: String,
    pub role: Role,
    pub owner: Owner,
    pub generation: u64,
    pub attempt: Option<String>,
    pub bootstrap: &'static str,
}
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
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
impl Binding {
    pub fn new(
        role: Role,
        document: String,
        owner: Owner,
        generation: u64,
        attempt: Option<String>,
        bootstrap: &'static str,
    ) -> Self {
        Self {
            label: format!("lifecycle-{}-{document}", role.name()),
            document,
            role,
            owner,
            generation,
            attempt,
            bootstrap,
        }
    }
}
pub(super) struct Registration {
    pub binding: Binding,
    pub document: String,
    pub role: Role,
    pub navigated: bool,
    pub attached: bool,
    pub revoked: bool,
    pub destroyed: bool,
}
pub(super) fn commit_and_arm_exit(
    slot: &Mutex<Option<i32>>,
    code: i32,
    commit: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if slot.lock().unwrap().is_some() {
        return Err("bridge exit slot already armed".into());
    }
    commit()?;
    arm_exit(&mut slot.lock().unwrap(), code)
}
pub(super) fn arm_exit(slot: &mut Option<i32>, code: i32) -> Result<(), String> {
    if slot.is_some() {
        return Err("bridge exit slot already armed".into());
    }
    *slot = Some(code);
    Ok(())
}
pub(super) fn take_exit(slot: &mut Option<i32>, code: Option<i32>) -> bool {
    if slot.is_some() && *slot == code {
        slot.take();
        true
    } else {
        false
    }
}
pub(super) struct Bridge {
    pub sender: SyncSender<Input>,
    pub evidence: Evidence,
    pub owned: crate::owned::OwnedParent,
    pub registrations: Mutex<BTreeMap<String, Registration>>,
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
        let binding = self
            .registrations
            .lock()
            .unwrap()
            .values()
            .find(|registration| registration.document == document)
            .map(|registration| registration.binding.clone());
        let binding = binding.ok_or("native evidence document not registered")?;
        self.note_binding(&binding, origin, kind, detail)
    }
    pub fn note_binding(
        &self,
        binding: &Binding,
        origin: &'static str,
        kind: &str,
        detail: &str,
    ) -> Result<String, String> {
        self.evidence.lock().unwrap().trace(
            origin,
            kind,
            &binding.document,
            binding.attempt.clone(),
            binding.generation,
            detail,
        )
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
fn configuration(
    document: &str,
    variant: &str,
    role: Role,
    bootstrap: &'static str,
) -> serde_json::Value {
    let mut config = json!({"document":document,"variant":variant,"role":role.name(),"automatic": !super::manual(variant)});
    if super::replacement::selected(variant) {
        config["bootstrap"] = json!(bootstrap);
    }
    config
}
pub(super) fn create(
    bridge: &Arc<Bridge>,
    app: &tauri::AppHandle,
    variant: &str,
    binding: Binding,
) -> Result<WebviewWindow, String> {
    let started = Instant::now();
    let role = binding.role;
    let document = binding.document.as_str();
    let bootstrap = binding.bootstrap;
    if binding.label != format!("lifecycle-{}-{document}", role.name())
        || !matches!(
            (role, bootstrap),
            (
                Role::Workspace,
                "initial-workspace" | "replacement-workspace"
            ) | (Role::Status, "status")
        )
    {
        return Err("native purpose/bootstrap mismatch".into());
    }
    let label = format!("lifecycle-{}-{document}", role.name());
    {
        let mut registrations = bridge.registrations.lock().unwrap();
        let same_role: Vec<_> = registrations
            .values()
            .filter(|registration| registration.role == role)
            .collect();
        if same_role.iter().any(|registration| !registration.destroyed) || same_role.len() >= 2 {
            return Err("native live/reserved or total lifetime bound exceeded".into());
        }
        if registrations.contains_key(&label) {
            return Err("native label reuse refused".into());
        }
        registrations.insert(
            label.clone(),
            Registration {
                binding: binding.clone(),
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
    let config = configuration(document, variant, role, bootstrap);
    let script = format!("Object.defineProperty(globalThis,'__LIFECYCLE_FIXTURE__',{{value:Object.freeze({config}),writable:false,configurable:false}});");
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
    if bootstrap == "replacement-workspace" {
        if built
            .is_visible()
            .map_err(|_| "native visibility unavailable")?
        {
            return Err("replacement build unexpectedly visible".into());
        }
        return Ok(built);
    }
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
        registration.binding.clone()
    };
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            let evidence = bridge.note_binding(
                &registration,
                "native-hook",
                "close-veto",
                "prevent_close called synchronously",
            );
            match evidence {
                Ok(ordinal) => bridge.send(Input::Close(registration.clone(), ordinal)),
                Err(error) => bridge.send(Input::Fatal(error)),
            }
        }
        WindowEvent::Focused(focused) => {
            if let Err(error) = bridge.note_binding(
                &registration,
                "native-hook",
                "focus-changed",
                if *focused { "focused" } else { "unfocused" },
            ) {
                bridge.send(Input::Fatal(error));
            }
        }
        WindowEvent::Destroyed => {
            let evidence = bridge.note_binding(
                &registration,
                "native-hook",
                "destroyed",
                "exact pre-registered native label",
            );
            match evidence {
                Ok(ordinal) => bridge.send(Input::Destroyed(registration.clone(), ordinal)),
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
    let binding = {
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
        registration.binding.clone()
    };
    let (reply, receiver) = mpsc::sync_channel(1);
    bridge.send(Input::Request {
        binding,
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
                app.state::<Arc<Bridge>>().send(Input::Quit(
                    super::driver::platform_driver::QuitSource::MenuCallback,
                ));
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
                take_exit(&mut permit, code)
            };
            if !permitted {
                api.prevent_exit();
                // An unspecified exit source is not proof of explicit Quit.
                let binding = event_bridge.registrations.lock().unwrap().values()
                    .find(|registration| registration.role == Role::Workspace && !registration.destroyed)
                    .map(|registration| registration.binding.clone());
                {
                    let mut recorder = event_bridge.evidence.lock().unwrap();
                    // The lab evidence interval ends atomically with its terminal marker.
                    // Later exits are still vetoed; they cannot amend a closed case.
                    if recorder.is_closed() {
                        return;
                    }
                    if let Some(binding) = binding {
                        let recorded = recorder.trace("native-hook", "exit-veto", &binding.document, binding.attempt, binding.generation, if code.is_none() { "prevent_exit called synchronously; source unclassified, not explicit Quit" } else { "prevent_exit called synchronously; no matching one-shot permit" });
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
    fn bootstrap_field_is_exclusive_to_the_automatic_replacement_variants() {
        for variant in super::super::IMPLEMENTED {
            for (role, bootstrap) in [
                (Role::Workspace, "initial-workspace"),
                (Role::Workspace, "replacement-workspace"),
                (Role::Status, "status"),
            ] {
                let config = configuration(&"a".repeat(32), variant, role, bootstrap);
                let object = config.as_object().unwrap();
                if super::super::replacement::selected(variant) {
                    assert_eq!(object.len(), 5);
                    assert_eq!(object["bootstrap"], bootstrap);
                    assert_eq!(object["automatic"], true);
                } else {
                    assert_eq!(object.len(), 4);
                    assert!(!object.contains_key("bootstrap"));
                }
            }
        }
    }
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
