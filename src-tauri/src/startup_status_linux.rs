//! Isolated GTK status owner. No startup path or invoke handler uses it yet.
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

use gtk::prelude::*;
use tauri::{
    webview::{NewWindowResponse, PageLoadEvent},
    AppHandle, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use webkit2gtk::{
    glib::{self, SendWeakRef},
    LoadEvent, NavigationType, PolicyDecisionExt, PolicyDecisionType, WebView, WebViewExt,
};

use crate::{
    plugin_management::{
        session_close::{
            core::{Core, Effect, NativeAction, NativeBinding, Presentation},
            transport::{ControlCalls, Delivery},
        },
        Clock, DocumentId, ProtocolError,
    },
    startup_evidence::{Evidence, Step},
    startup_linux::{
        exact_action, exact_main_resource, remove_constructor_policy_handler, BOOTSTRAP_URL,
        STARTUP_TIMEOUT,
    },
    startup_mode::BOOTSTRAP,
};

const LABEL: &str = "session-close-status";
const ENTRY: &str = "close-status.html";
const SCRIPT: &str = "close-status.js";
const URL: &str = "tauri://localhost/close-status.html";
const SIGNAL_READY: &str = "globalThis.__writersIdeCloseStatusReady?.() === true";

struct Registration {
    load: Evidence,
    view: Option<SendWeakRef<WebView>>,
    destroyed: bool,
}

type State = Arc<Mutex<Registration>>;

fn revoke(state: &State) {
    state.lock().expect("status registration").load.revoke();
}

fn belongs_to(view: &WebView, native: &gtk::ApplicationWindow) -> bool {
    !native.in_destruction() && view.toplevel().as_ref() == Some(native.upcast_ref::<gtk::Widget>())
}

fn exact_document(view: &WebView, native: &gtk::ApplicationWindow) -> bool {
    belongs_to(view, native) && view.uri().as_deref() == Some(URL) && !view.is_loading()
}

fn install_and_request(state: State, view: WebView, native: gtk::ApplicationWindow) {
    if !belongs_to(&view, &native)
        || view.is_loading()
        || view.uri().as_deref() != Some(BOOTSTRAP_URL)
        || state.lock().expect("status registration").load.failed()
        || !remove_constructor_policy_handler(&view)
    {
        revoke(&state);
        return;
    }

    let policy = state.clone();
    view.connect_decide_policy(move |_, decision, kind| {
        let allowed = {
            let mut state = policy.lock().expect("status registration");
            let now = Instant::now();
            match kind {
                PolicyDecisionType::NavigationAction => state.load.record(
                    Step::Navigation,
                    exact_action(decision, NavigationType::Other, URL),
                    now,
                ),
                PolicyDecisionType::Response => {
                    state
                        .load
                        .record(Step::MainResource, exact_main_resource(decision, URL), now)
                }
                _ => state.load.revoke(),
            }
        };
        if allowed {
            decision.use_();
        } else {
            decision.ignore();
        }
        true
    });
    let load = state.clone();
    view.connect_load_changed(move |view, event| {
        let exact = view.uri().as_deref() == Some(URL);
        let mut state = load.lock().expect("status registration");
        let now = Instant::now();
        match event {
            LoadEvent::Started => state.load.start(now),
            LoadEvent::Committed => state.load.record(Step::Committed, exact, now),
            LoadEvent::Finished => state.load.record(Step::Finished, exact, now),
            _ => state.load.revoke(),
        };
    });
    let uri = state.clone();
    view.connect_uri_notify(move |view| {
        let mut state = uri.lock().expect("status registration");
        if state.load.load_finished() && view.uri().as_deref() != Some(URL) {
            state.load.revoke();
        }
    });
    let failure = state.clone();
    view.connect_load_failed(move |_, _, _, _| {
        revoke(&failure);
        true
    });
    let renderer = state.clone();
    view.connect_web_process_terminated(move |_, _| revoke(&renderer));

    let requested = {
        let mut state = state.lock().expect("status registration");
        state.view = Some(view.downgrade().into());
        state.load.record(Step::Requested, true, Instant::now())
    };
    if requested {
        view.load_uri(URL);
    }
}

fn bootstrap_loaded(
    window: WebviewWindow,
    payload: tauri::webview::PageLoadPayload<'_>,
    state: &State,
) {
    let finished = {
        let mut state = state.lock().expect("status registration");
        if state.load.requested() {
            return;
        }
        let exact = payload.url().as_str() == BOOTSTRAP_URL;
        let now = Instant::now();
        match payload.event() {
            PageLoadEvent::Started => {
                state.load.record(Step::BootstrapCommitted, exact, now);
                false
            }
            PageLoadEvent::Finished => state.load.record(Step::BootstrapFinished, exact, now),
        }
    };
    if !finished {
        return;
    }
    let Ok(native) = window.gtk_window() else {
        revoke(state);
        return;
    };
    let load = state.clone();
    let native: SendWeakRef<gtk::ApplicationWindow> = native.downgrade().into();
    if window
        .with_webview(move |platform| {
            glib::idle_add_local_once(move || {
                if let Some(native) = native.upgrade() {
                    install_and_request(load, platform.inner(), native);
                } else {
                    revoke(&load);
                }
            });
        })
        .is_err()
    {
        revoke(state);
    }
}

/// Construct and use on the GTK thread, after opt-in packaged config validation.
/// The Core reservation survives even an uncertain builder failure.
pub(super) struct StatusView {
    window: WebviewWindow,
    native: Option<SendWeakRef<gtk::ApplicationWindow>>,
    state: State,
    binding: NativeBinding,
    destroy_requested: bool,
    destruction_reported: bool,
}

impl StatusView {
    pub(super) fn create<C: Clock>(
        app: &AppHandle,
        core: &mut Core<C>,
        presentation: &Presentation,
        document: DocumentId,
    ) -> Result<Self, ProtocolError> {
        let assets = app.asset_resolver();
        if tauri::is_dev()
            || app.config().build.dev_url.is_some()
            || ![BOOTSTRAP, ENTRY, SCRIPT].iter().all(|name| {
                assets
                    .iter()
                    .any(|(key, _)| key.trim_start_matches('/') == *name)
            })
        {
            return Err(ProtocolError::Unavailable);
        }

        let binding = core.register_status(presentation, document)?;
        let state = Arc::new(Mutex::new(Registration {
            load: Evidence::new(Instant::now() + STARTUP_TIMEOUT),
            view: None,
            destroyed: false,
        }));
        let navigation = state.clone();
        let popup = state.clone();
        let load = state.clone();
        let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(BOOTSTRAP.into()))
            .title("Cleanup status")
            .visible(false)
            .devtools(false)
            .on_navigation(move |url| {
                let mut state = navigation.lock().expect("status registration");
                if url.as_str() == BOOTSTRAP_URL && !state.load.requested() && !state.load.failed()
                {
                    return true;
                }
                state.load.revoke()
            })
            .on_new_window(move |_, _| {
                revoke(&popup);
                NewWindowResponse::Deny
            })
            .on_page_load(move |window, payload| bootstrap_loaded(window, payload, &load))
            .build();
        let Ok(window) = window else {
            revoke(&state);
            core.revoke_status(&binding)?;
            return Err(ProtocolError::Unavailable);
        };

        let native = window
            .gtk_window()
            .ok()
            .map(|window| SendWeakRef::from(window.downgrade()));
        let events = state.clone();
        let close_target = native.clone();
        window.on_window_event(move |event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if let Some(native) = close_target.as_ref().and_then(|native| native.upgrade()) {
                    native.hide();
                } else {
                    revoke(&events);
                }
            }
            WindowEvent::Destroyed => {
                let mut state = events.lock().expect("status registration");
                state.load.revoke();
                state.destroyed = true;
            }
            _ => {}
        });
        let timeout = state.clone();
        glib::timeout_add_local_once(STARTUP_TIMEOUT, move || {
            timeout
                .lock()
                .expect("status registration")
                .load
                .expire_status_signal(Instant::now());
        });
        Ok(Self {
            window,
            native,
            state,
            binding,
            destroy_requested: false,
            destruction_reported: false,
        })
    }

    fn exact_toplevel(&self) -> Option<gtk::ApplicationWindow> {
        let native = self.native.as_ref()?.upgrade()?;
        let current = self.window.gtk_window().ok()?;
        (native == current && !native.in_destruction()).then_some(native)
    }

    // Native load evidence permits inspection here, not IPC registration or
    // document-level authentication. Never take the caller from a payload.
    fn checked_view<C: Clock>(&self, core: &mut Core<C>) -> Result<WebView, ProtocolError> {
        let view = {
            let mut state = self.state.lock().expect("status registration");
            state.load.expire_status_signal(Instant::now());
            if state.load.failed() {
                core.revoke_status(&self.binding)?;
                return Err(ProtocolError::Unavailable);
            }
            if !state.load.load_finished() {
                return Err(ProtocolError::Busy);
            }
            state.view.as_ref().and_then(|view| view.upgrade())
        };
        if let (Some(view), Some(native)) = (view, self.exact_toplevel()) {
            if exact_document(&view, &native) {
                return Ok(view);
            }
        }
        revoke(&self.state);
        core.revoke_status(&self.binding)?;
        Err(ProtocolError::Unavailable)
    }

    /// Request delivery on the GTK thread. Success means queued, not delivered.
    pub(super) fn signal_ready<C: Clock>(
        &self,
        core: &mut Core<C>,
        presentation: &Presentation,
    ) -> Result<(), ProtocolError> {
        let view = self.checked_view(core)?;
        core.check_status_presentation(presentation, &self.binding)?;
        let Some(native) = self.exact_toplevel() else {
            revoke(&self.state);
            core.revoke_status(&self.binding)?;
            return Err(ProtocolError::Unavailable);
        };
        {
            let mut state = self.state.lock().expect("status registration");
            if !state.load.begin_status_signal(Instant::now()) {
                return Err(if state.load.failed() {
                    ProtocolError::Unavailable
                } else {
                    ProtocolError::Busy
                });
            }
        }

        let state = self.state.clone();
        let target = view.downgrade();
        let native = native.downgrade();
        view.evaluate_javascript(
            SIGNAL_READY,
            None,
            None,
            None::<&gio::Cancellable>,
            move |result| {
                let exact = target
                    .upgrade()
                    .zip(native.upgrade())
                    .is_some_and(|(view, native)| exact_document(&view, &native));
                let accepted = exact && result.is_ok_and(|value| value.to_string() == "true");
                state
                    .lock()
                    .expect("status registration")
                    .load
                    .finish_status_signal(accepted, Instant::now());
            },
        );
        Ok(())
    }

    // A future IPC adapter must handle a connect arriving before the evaluation
    // callback. The pending evaluation must never authorize the read itself.
    fn ready_view<C: Clock>(&self, core: &mut Core<C>) -> Result<WebView, ProtocolError> {
        let view = self.checked_view(core)?;
        if !self
            .state
            .lock()
            .expect("status registration")
            .load
            .status_signaled()
        {
            return Err(ProtocolError::Busy);
        }
        Ok(view)
    }

    pub(super) fn read<C: Clock>(
        &self,
        caller: &WebView,
        calls: &ControlCalls,
        core: &mut Core<C>,
        raw: &[u8],
    ) -> Result<Delivery, ProtocolError> {
        if self.ready_view(core)? != *caller {
            return Err(ProtocolError::Unavailable);
        }
        calls.read_only_status(core, &self.binding, raw)
    }

    pub(super) fn show<C: Clock>(
        &self,
        core: &mut Core<C>,
        presentation: &Presentation,
    ) -> Result<Vec<Effect>, ProtocolError> {
        let _view = self.ready_view(core)?;
        core.check_status_presentation(presentation, &self.binding)?;
        let native = self.exact_toplevel().ok_or(ProtocolError::Unavailable)?;
        native.show();
        if !native.is_visible() || !native.is_mapped() {
            revoke(&self.state);
            core.revoke_status(&self.binding)?;
            return Err(ProtocolError::Unavailable);
        }
        core.status_presented(presentation, &self.binding, true)
    }

    pub(super) fn retire<C: Clock>(
        &mut self,
        core: &mut Core<C>,
        effect: Effect,
    ) -> Result<(), ProtocolError> {
        if self.destroy_requested || self.exact_toplevel().is_none() {
            return Err(ProtocolError::Unavailable);
        }
        let NativeAction::DestroyStatus { binding } = core.dispatch(effect)? else {
            return Err(ProtocolError::InvalidInput);
        };
        if !self.binding.matches(&binding, binding.document()) {
            return Err(ProtocolError::Stale);
        }
        revoke(&self.state);
        core.revoke_status(&self.binding)?;
        self.destroy_requested = true;
        let success = self.window.destroy().is_ok();
        core.status_destroy_requested(&self.binding, success)?;
        if !success {
            return Err(ProtocolError::Unavailable);
        }
        Ok(())
    }

    /// Only the captured native callback supplies evidence. A queued (or
    /// failed) request cannot stand in for the exact Destroyed event.
    pub(super) fn settle_destruction<C: Clock>(
        &mut self,
        core: &mut Core<C>,
    ) -> Result<Vec<Effect>, ProtocolError> {
        if self.destruction_reported || !self.state.lock().expect("status registration").destroyed {
            return Ok(Vec::new());
        }
        let effects = core.status_destroyed(&self.binding)?;
        self.destruction_reported = true;
        Ok(effects)
    }
}
