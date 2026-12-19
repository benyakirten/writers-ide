//! GTK status owner for the default-off slow cleanup verifier.
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

use gtk::prelude::*;
use tauri::{
    webview::{NewWindowResponse, PageLoadEvent},
    AppHandle, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use tokio::sync::oneshot;
use webkit2gtk::{
    gio,
    glib::{self, SendWeakRef},
    LoadEvent, NavigationType, PolicyDecisionExt, PolicyDecisionType, WebView, WebViewExt,
};

use crate::{
    plugin_management::{
        session_close::{
            codec::{decode_status, StatusOperation, StatusRequest},
            core::{Core, Effect, NativeAction, NativeBinding, Presentation},
            transport::{ControlCalls, Delivery},
        },
        Clock, DocumentId, ProtocolError,
    },
    startup_evidence::{Evidence, StatusClose, StatusConnect, Step},
    startup_linux::{
        exact_action, exact_main_resource, remove_constructor_policy_handler, BOOTSTRAP_URL,
        STARTUP_TIMEOUT,
    },
    startup_mode::BOOTSTRAP,
};

pub(super) const LABEL: &str = "session-close-status";
const ENTRY: &str = "close-status.html";
const SCRIPT: &str = "close-status.js";
const URL: &str = "tauri://localhost/close-status.html";
const SIGNAL_READY: &str = "globalThis.__writersIdeCloseStatusReady?.() === true";

struct Registration {
    load: Evidence,
    view: Option<SendWeakRef<WebView>>,
    destroyed: bool,
    close: StatusClose,
    connect: StatusConnect,
    presentation: Option<Presentation>,
    wake_connect: Option<oneshot::Sender<()>>,
}

type State = Arc<Mutex<Registration>>;

fn update_load<T>(state: &State, update: impl FnOnce(&mut Registration) -> T) -> T {
    let (result, wake) = {
        let mut state = state.lock().expect("status registration");
        let result = update(&mut state);
        let wake = if state.load.failed() || state.load.status_signaled() {
            state.wake_connect.take()
        } else {
            None
        };
        (result, wake)
    };
    if let Some(wake) = wake {
        let _ = wake.send(());
    }
    result
}

fn revoke(state: &State) {
    update_load(state, |state| state.load.revoke());
}

pub(super) enum StatusRead {
    Delivered(Delivery),
    // This is a wake-up, not authorization. Settle on the serialized Core owner.
    Pending(oneshot::Receiver<()>),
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
        let allowed = update_load(&policy, |state| {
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
        });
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
        update_load(&load, |state| {
            let now = Instant::now();
            match event {
                LoadEvent::Started => state.load.start(now),
                LoadEvent::Committed => state.load.record(Step::Committed, exact, now),
                LoadEvent::Finished => state.load.record(Step::Finished, exact, now),
                _ => state.load.revoke(),
            }
        });
    });
    let uri = state.clone();
    view.connect_uri_notify(move |view| {
        let exact = view.uri().as_deref() == Some(URL);
        update_load(&uri, |state| {
            if state.load.load_finished() && !exact {
                state.load.revoke();
            }
        });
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
        let requested = state.load.record(Step::Requested, true, Instant::now());
        if requested {
            state.view = Some(view.downgrade().into());
        }
        requested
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

pub(super) enum StatusCreation {
    Ready(StatusView),
    Uncertain {
        binding: NativeBinding,
        effects: Vec<Effect>,
    },
}

impl StatusView {
    pub(super) fn create<C: Clock>(
        app: &AppHandle,
        core: &mut Core<C>,
        presentation: &Presentation,
        document: DocumentId,
        title: &str,
        inject_constructor_error: bool,
    ) -> Result<StatusCreation, ProtocolError> {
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
        let deadline = Instant::now() + STARTUP_TIMEOUT;
        let state = Arc::new(Mutex::new(Registration {
            load: Evidence::new(deadline),
            view: None,
            destroyed: false,
            close: StatusClose::default(),
            connect: StatusConnect::default(),
            presentation: None,
            wake_connect: None,
        }));
        let navigation = state.clone();
        let popup = state.clone();
        let load = state.clone();
        let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(BOOTSTRAP.into()))
            .title(title)
            .visible(false)
            .devtools(false)
            .on_navigation(move |url| {
                update_load(&navigation, |state| {
                    if url.as_str() == BOOTSTRAP_URL
                        && !state.load.requested()
                        && !state.load.failed()
                    {
                        return true;
                    }
                    state.load.revoke()
                })
            })
            .on_new_window(move |_, _| {
                revoke(&popup);
                NewWindowResponse::Deny
            })
            .on_page_load(move |window, payload| bootstrap_loaded(window, payload, &load));
        let window = if inject_constructor_error {
            Err(ProtocolError::Unavailable)
        } else {
            builder.build().map_err(|_| ProtocolError::Unavailable)
        };
        let Ok(window) = window else {
            // Wry can fail after allocating the GTK window but before storing it.
            // No Tauri handle or Destroyed event proves what happened to that window.
            revoke(&state);
            let effects = core.status_presented(presentation, &binding, false)?;
            return Ok(StatusCreation::Uncertain { binding, effects });
        };

        let native = window
            .gtk_window()
            .ok()
            .map(|window| SendWeakRef::from(window.downgrade()));
        let events = state.clone();
        let close_target = native.clone();
        let callback_app = app.clone();
        let callback_binding = binding.clone();
        window.on_window_event(move |event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if let Some(native) = close_target.as_ref().and_then(|native| native.upgrade()) {
                    if native.in_destruction() {
                        revoke(&events);
                        return;
                    }
                    native.hide();
                    let visibility = (!native.in_destruction())
                        .then(|| (native.is_visible(), native.is_mapped()));
                    let mut state = events.lock().expect("status registration");
                    if !state.load.failed() && !state.destroyed {
                        state.close.closed(visibility);
                    }
                } else {
                    revoke(&events);
                }
            }
            WindowEvent::Destroyed => {
                update_load(&events, |state| {
                    state.load.revoke();
                    state.destroyed = true;
                });
                // Settle synchronously, before Wry emits last-window ExitRequested.
                crate::startup_linux::status_destroyed(&callback_app, &callback_binding);
            }
            _ => {}
        });
        let timeout = state.clone();
        glib::timeout_add_local_once(
            deadline.saturating_duration_since(Instant::now()),
            move || {
                update_load(&timeout, |state| {
                    state.load.expire_status_signal(Instant::now());
                });
            },
        );
        Ok(StatusCreation::Ready(Self {
            window,
            native,
            state,
            binding,
            destroy_requested: false,
            destruction_reported: false,
        }))
    }

    pub(super) fn binding(&self) -> &NativeBinding {
        &self.binding
    }

    pub(super) fn exact_toplevel(&self) -> Option<gtk::ApplicationWindow> {
        let native = self.native.as_ref()?.upgrade()?;
        let current = self.window.gtk_window().ok()?;
        (native == current && !native.in_destruction()).then_some(native)
    }

    // Native load evidence permits inspection here, not IPC registration or
    // document-level authentication. Never take the caller from a payload.
    fn checked_view<C: Clock>(&self, core: &mut Core<C>) -> Result<WebView, ProtocolError> {
        let view = update_load(&self.state, |state| {
            state.load.expire_status_signal(Instant::now());
            if state.load.failed() {
                return Err(ProtocolError::Unavailable);
            }
            if !state.load.load_finished() {
                return Err(ProtocolError::Busy);
            }
            Ok(state.view.as_ref().and_then(|view| view.upgrade()))
        });
        if matches!(view, Err(ProtocolError::Unavailable)) {
            core.revoke_status(&self.binding)?;
        }
        let view = view?;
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
            state.presentation = Some(presentation.clone());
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
                update_load(&state, |state| {
                    state.load.finish_status_signal(accepted, Instant::now());
                });
            },
        );
        Ok(())
    }

    fn check_presentation<C: Clock>(&self, core: &Core<C>) -> Result<(), ProtocolError> {
        let state = self.state.lock().expect("status registration");
        let presentation = state.presentation.as_ref().ok_or(ProtocolError::Busy)?;
        core.check_status_presentation(presentation, &self.binding)
    }

    fn deliver_connect<C: Clock>(
        &self,
        calls: &ControlCalls,
        core: &mut Core<C>,
    ) -> Result<Delivery, ProtocolError> {
        let request = StatusRequest {
            document: None,
            operation: StatusOperation::Connect,
        };
        let delivery = calls.deliver_read_only_status(core, &self.binding, request)?;
        self.state
            .lock()
            .expect("status registration")
            .connect
            .connected();
        Ok(delivery)
    }

    pub(super) fn read<C: Clock>(
        &self,
        caller: &WebView,
        calls: &ControlCalls,
        core: &mut Core<C>,
        raw: &[u8],
    ) -> Result<StatusRead, ProtocolError> {
        // Refuse unrelated callers before checking (and possibly revoking) the owner.
        let registered = self
            .state
            .lock()
            .expect("status registration")
            .view
            .as_ref()
            .and_then(|view| view.upgrade());
        if registered.as_ref() != Some(caller) {
            return Err(ProtocolError::Unavailable);
        }
        self.checked_view(core)?;
        let request = decode_status(raw)?;
        match request.operation {
            StatusOperation::Connect => {
                let exact = self.check_presentation(core);
                let mut state = self.state.lock().expect("status registration");
                let Registration { load, connect, .. } = &mut *state;
                if !connect.admit(load, exact)? {
                    let (wake, receive) = oneshot::channel();
                    state.wake_connect = Some(wake);
                    return Ok(StatusRead::Pending(receive));
                }
                drop(state);
                self.deliver_connect(calls, core).map(StatusRead::Delivered)
            }
            StatusOperation::Read { .. } => {
                self.state
                    .lock()
                    .expect("status registration")
                    .connect
                    .check_read()?;
                calls
                    .deliver_read_only_status(core, &self.binding, request)
                    .map(StatusRead::Delivered)
            }
            _ => Err(ProtocolError::InvalidInput),
        }
    }

    /// Resume the retained call on the GTK/Core owner after its wake-up.
    /// The slot belongs only to the originally checked registration and presentation.
    pub(super) fn settle_connect<C: Clock>(
        &self,
        calls: &ControlCalls,
        core: &mut Core<C>,
    ) -> Option<Result<Delivery, ProtocolError>> {
        if !self
            .state
            .lock()
            .expect("status registration")
            .connect
            .pending()
        {
            return None;
        }
        let exact = self
            .checked_view(core)
            .and_then(|_| self.check_presentation(core));
        let result = {
            let mut state = self.state.lock().expect("status registration");
            let Registration { load, connect, .. } = &mut *state;
            connect.settle(load, exact)
        }?;
        Some(result.and_then(|()| self.deliver_connect(calls, core)))
    }

    pub(super) fn show<C: Clock>(
        &self,
        core: &mut Core<C>,
        presentation: &Presentation,
        inject_failure: bool,
    ) -> Result<Vec<Effect>, ProtocolError> {
        let _view = self.checked_view(core)?;
        self.state
            .lock()
            .expect("status registration")
            .connect
            .check_read()?;
        core.check_status_presentation(presentation, &self.binding)?;
        let native = self.exact_toplevel().ok_or(ProtocolError::Unavailable)?;
        if inject_failure {
            // Give the supervisor an observable native window without mapping it.
            native.realize();
            if !native.is_realized() || native.is_visible() || native.is_mapped() {
                return Err(ProtocolError::Unavailable);
            }
            let effects = core.status_presented(presentation, &self.binding, false)?;
            revoke(&self.state);
            return Ok(effects);
        }
        native.show();
        if !native.is_visible() || !native.is_mapped() {
            revoke(&self.state);
            core.revoke_status(&self.binding)?;
            return Err(ProtocolError::Unavailable);
        }
        let effects = core.status_presented(presentation, &self.binding, true)?;
        self.state
            .lock()
            .expect("status registration")
            .close
            .presented();
        Ok(effects)
    }

    pub(super) fn report_uncertain_creation<C: Clock>(
        &self,
        core: &mut Core<C>,
        presentation: &Presentation,
    ) -> Result<Vec<Effect>, ProtocolError> {
        let native = self.exact_toplevel().ok_or(ProtocolError::Unavailable)?;
        // Realize the fixture window for X11 inspection without mapping it.
        native.realize();
        let effects = core.status_presented(presentation, &self.binding, false)?;
        revoke(&self.state);
        if !self.retained_hidden_after_uncertain_creation(core) {
            return Err(ProtocolError::Unavailable);
        }
        Ok(effects)
    }

    pub(super) fn retained_hidden_after_uncertain_creation<C: Clock>(
        &self,
        core: &Core<C>,
    ) -> bool {
        let state = self.state.lock().expect("status registration");
        let Some(native) = self.exact_toplevel() else {
            return false;
        };
        state.load.failed()
            && !state.load.requested()
            && !state.destroyed
            && !self.destroy_requested
            && core.matches_live_status(Some(&self.binding))
            && native.is_realized()
            && !native.is_visible()
            && !native.is_mapped()
    }

    pub(super) fn retained_hidden_after_show_failure<C: Clock>(&self, core: &Core<C>) -> bool {
        let state = self.state.lock().expect("status registration");
        let Some(native) = self.exact_toplevel() else {
            return false;
        };
        let view = state.view.as_ref().and_then(|view| view.upgrade());
        state.load.failed()
            && !state.destroyed
            && !self.destroy_requested
            && core.matches_live_status(Some(&self.binding))
            && native.is_realized()
            && !native.is_visible()
            && !native.is_mapped()
            && view.is_some_and(|view| exact_document(&view, &native))
    }

    // Evidence only. Close never releases the workspace cleanup gate.
    pub(super) fn hidden_by_native_close<C: Clock>(
        &self,
        core: &mut Core<C>,
    ) -> Result<bool, ProtocolError> {
        self.checked_view(core)?;
        let visibility = self
            .exact_toplevel()
            .map(|native| (native.is_visible(), native.is_mapped()));
        let state = self.state.lock().expect("status registration");
        Ok(!state.load.failed() && !state.destroyed && state.close.hidden(visibility))
    }

    pub(super) fn retire<C: Clock>(
        &mut self,
        core: &mut Core<C>,
        effect: Effect,
    ) -> Result<(), ProtocolError> {
        if self.destroy_requested
            || self.state.lock().expect("status registration").destroyed
            || self.exact_toplevel().is_none()
        {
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
        callback: &NativeBinding,
    ) -> Result<Vec<Effect>, ProtocolError> {
        if !self.binding.matches(callback, callback.document())
            || !self.destroy_requested
            || self.destruction_reported
            || !self.state.lock().expect("status registration").destroyed
        {
            return Err(ProtocolError::Stale);
        }
        let effects = core.status_destroyed(&self.binding)?;
        self.destruction_reported = true;
        Ok(effects)
    }
}
