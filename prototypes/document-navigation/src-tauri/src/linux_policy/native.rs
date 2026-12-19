use super::{
    proof::{Event, Proof},
    Case,
};
use crate::{LABEL, OBSERVATION, TIMEOUT};
use std::{
    process, ptr,
    sync::{Arc, Mutex},
    thread,
};
use tauri::{
    webview::{NewWindowResponse, PageLoadEvent},
    RunEvent, Webview, WebviewUrl, WebviewWindowBuilder,
};
use webkit2gtk::{
    gio,
    glib::{self, prelude::*, subclass::SignalId, translate::IntoGlib},
    LoadEvent, NavigationPolicyDecision, NavigationPolicyDecisionExt, NavigationType,
    PolicyDecision, PolicyDecisionExt, PolicyDecisionType, ResponsePolicyDecision,
    ResponsePolicyDecisionExt, SettingsExt, URIRequestExt, URIResponseExt, WebView, WebViewExt,
};

const BOOTSTRAP: &str = "probe-linux-policy-bootstrap.html";
const BOOTSTRAP_URL: &str = "tauri://localhost/probe-linux-policy-bootstrap.html";
const WORKSPACE_URL: &str = "tauri://localhost/probe-linux-policy-workspace.html";
const UNEXPECTED_URL: &str = "tauri://localhost/probe-linux-policy-unexpected.html";
const STATUS_URL: &str = "tauri://localhost/probe-linux-status.html";
const WAITING: &str = "globalThis.__probeStatusSnapshot?.() === 'waiting:0'";
const SIGNAL: &str = "globalThis.__writersIdeCloseStatusReady?.() === true";
const CONNECTED: &str = "globalThis.__probeStatusSnapshot?.() === 'observed:1'";
type State = Arc<Mutex<Proof>>;

pub(crate) struct StatusProbe(State);

impl StatusProbe {
    pub(crate) fn observe(
        &self,
        caller: &Webview,
        stage: &str,
        marker: &str,
    ) -> Result<(), &'static str> {
        let exact = caller.label() == LABEL
            && caller.url().is_ok_and(|url| url.as_str() == STATUS_URL)
            && stage == "status-connect"
            && marker == "fixture-only";
        // This acknowledges observation only. It never reads or returns cleanup status.
        record(&self.0, Event::ConnectReceived, exact)
            .then_some(())
            .ok_or("unexpected status connect evidence")
    }
}

fn record(state: &State, event: Event, exact: bool) -> bool {
    state
        .lock()
        .expect("policy proof lock")
        .record(event, exact)
}

fn evaluate(view: &WebView, script: &'static str, complete: impl FnOnce(bool) + 'static) {
    if !exact_status_target(view) {
        complete(false);
        return;
    }
    let target = view.downgrade();
    view.evaluate_javascript(
        script,
        None,
        None,
        None::<&gio::Cancellable>,
        move |result| {
            let exact = target.upgrade().as_ref().is_some_and(exact_status_target);
            // The fixed scripts are boolean expressions, not page-supplied source.
            complete(exact && result.is_ok_and(|value| value.to_string() == "true"));
        },
    );
}

fn exact_status_target(view: &WebView) -> bool {
    !view.is_loading() && view.uri().as_deref() == Some(STATUS_URL)
}

fn observe_status_handoff(state: State, view: WebView) {
    let target = view.clone();
    evaluate(&view, WAITING, move |waiting| {
        if !record(&state, Event::WaitingWithZeroAttempts, waiting)
            || !record(&state, Event::SignalRequested, true)
        {
            report(&state, Case::StatusReadiness);
        }
        let observed = target.clone();
        evaluate(&target, SIGNAL, move |accepted| {
            if !record(&state, Event::EvaluationCompleted, accepted) {
                report(&state, Case::StatusReadiness);
            }
            glib::timeout_add_local_once(OBSERVATION, move || {
                evaluate(&observed, CONNECTED, move |connected| {
                    record(&state, Event::ObservationComplete, connected);
                    report(&state, Case::StatusReadiness);
                });
            });
        });
    });
}

fn fail(state: &State, reason: &'static str) {
    state.lock().expect("policy proof lock").fail(reason);
}

fn report(state: &State, case: Case) -> ! {
    let proof = state.lock().expect("policy proof lock");
    let verdict = proof.verdict();
    println!(
        "case={} order={:?} verdict={verdict:?}",
        case.name(),
        proof.trace()
    );
    process::exit(i32::from(verdict.is_err()));
}

fn remove_constructor_policy_handler(view: &WebView) -> bool {
    // Locked Tauri always installs Wry's handler. On this fresh, plugin-free fixture
    // exactly one instance handler must exist; an earlier true return would swallow our signal.
    let Some(signal) = SignalId::lookup("decide-policy", WebView::static_type()) else {
        return false;
    };
    let instance = view.as_ptr().cast();
    let find = || unsafe {
        glib::gobject_ffi::g_signal_handler_find(
            instance,
            glib::gobject_ffi::G_SIGNAL_MATCH_ID,
            signal.into_glib(),
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    let handler = find();
    if handler == 0 {
        return false;
    }
    // Runs on the GTK thread outside policy emission, with no event-loop yield before install.
    unsafe { glib::gobject_ffi::g_signal_handler_disconnect(instance, handler) };
    find() == 0
}

fn exact_action(decision: &PolicyDecision, expected_uri: &str) -> bool {
    let Some(policy) = decision.dynamic_cast_ref::<NavigationPolicyDecision>() else {
        return false;
    };
    let Some(mut action) = policy.navigation_action() else {
        return false;
    };
    let uri = action.request().and_then(|request| request.uri());
    uri.as_deref() == Some(expected_uri)
        && action.navigation_type() == NavigationType::Other
        && !action.is_redirect()
        && !action.is_user_gesture()
        && action.frame_name().is_none()
}

fn exact_main_resource(decision: &PolicyDecision, expected_uri: &str) -> bool {
    let Some(policy) = decision.dynamic_cast_ref::<ResponsePolicyDecision>() else {
        return false;
    };
    let request_uri = policy.request().and_then(|request| request.uri());
    let Some(response) = policy.response() else {
        return false;
    };
    request_uri.as_deref() == Some(expected_uri)
        && response.uri().as_deref() == Some(expected_uri)
        && response.status_code() == 200
        && response.mime_type().as_deref() == Some("text/html")
        && policy.is_mime_type_supported()
        && policy.is_main_frame_main_resource()
}

fn decide(state: &State, decision: &PolicyDecision, kind: PolicyDecisionType, uri: &str) -> bool {
    let allowed = {
        let mut proof = state.lock().expect("policy proof lock");
        match kind {
            PolicyDecisionType::NavigationAction => {
                proof.record(Event::DirectNavigation, exact_action(decision, uri))
            }
            PolicyDecisionType::Response => proof.record(
                Event::DirectMainResource,
                exact_main_resource(decision, uri),
            ),
            _ => proof.fail("unexpected policy decision type"),
        }
    };
    if allowed {
        decision.use_();
    } else {
        decision.ignore();
    }
    true
}

fn observe_denial(
    state: &State,
    view: &WebView,
    decision: &PolicyDecision,
    kind: PolicyDecisionType,
) -> bool {
    let exact =
        kind == PolicyDecisionType::NavigationAction && exact_action(decision, UNEXPECTED_URL);
    let matched = state
        .lock()
        .expect("policy proof lock")
        .record(Event::DirectUnexpectedNavigation, exact);
    decision.ignore();
    if matched {
        let ignored = state
            .lock()
            .expect("policy proof lock")
            .record(Event::DirectIgnoreApplied, true);
        if ignored {
            observe_settled(state, view, Case::InstallationDenial, BOOTSTRAP_URL);
        }
    }
    true
}

fn observe_settled(state: &State, view: &WebView, case: Case, expected_uri: &'static str) {
    let state = Arc::clone(state);
    let view = view.clone();
    glib::timeout_add_local_once(OBSERVATION, move || {
        let stable = !view.is_loading() && view.uri().as_deref() == Some(expected_uri);
        state
            .lock()
            .expect("policy proof lock")
            .record(Event::ObservationComplete, stable);
        report(&state, case);
    });
}

fn observe_load(state: &State, view: &WebView, event: LoadEvent, case: Case, uri: &'static str) {
    let exact = view.uri().as_deref() == Some(uri);
    let finished = {
        let mut proof = state.lock().expect("policy proof lock");
        match event {
            LoadEvent::Started => {
                proof.start();
                false
            }
            LoadEvent::Committed => {
                proof.record(Event::WorkspaceCommitted, exact);
                false
            }
            LoadEvent::Finished => proof.record(Event::WorkspaceFinished, exact),
            _ => proof.fail("unexpected direct load event"),
        }
    };
    if finished {
        if matches!(case, Case::StatusReadiness) {
            let state = state.clone();
            let view = view.clone();
            glib::idle_add_local_once(move || observe_status_handoff(state, view));
        } else {
            observe_settled(state, view, case, uri);
        }
    }
}

fn install_and_request(view: WebView, state: State, case: Case) {
    if view.is_loading() || view.uri().as_deref() != Some(BOOTSTRAP_URL) {
        fail(&state, "bootstrap not settled at the fixed entry");
        return;
    }
    let Some(settings) = view.settings() else {
        fail(&state, "missing WebKitGTK settings");
        return;
    };
    settings.set_enable_javascript(matches!(case, Case::StatusReadiness));
    if !remove_constructor_policy_handler(&view) {
        fail(&state, "expected exactly one constructor policy handler");
        return;
    }
    let (requested, uri) = match case {
        Case::Installation => (Event::WorkspaceRequested, WORKSPACE_URL),
        Case::InstallationDenial => (Event::UnexpectedEntryRequested, UNEXPECTED_URL),
        Case::StatusReadiness => (Event::WorkspaceRequested, STATUS_URL),
    };
    let policy = Arc::clone(&state);
    view.connect_decide_policy(move |view, decision, kind| match case {
        Case::Installation | Case::StatusReadiness => decide(&policy, decision, kind, uri),
        Case::InstallationDenial => observe_denial(&policy, view, decision, kind),
    });
    let load = Arc::clone(&state);
    view.connect_load_changed(move |view, event| match case {
        Case::Installation | Case::StatusReadiness => observe_load(&load, view, event, case, uri),
        Case::InstallationDenial => fail(&load, "unexpected load event after bootstrap"),
    });
    let failed = Arc::clone(&state);
    view.connect_load_failed(move |_, _, _, _| {
        fail(&failed, "direct load failure");
        true
    });
    let terminated = Arc::clone(&state);
    view.connect_web_process_terminated(move |_, _| fail(&terminated, "web process terminated"));
    if matches!(case, Case::StatusReadiness) {
        let status = state.clone();
        view.connect_uri_notify(move |view| {
            let mut proof = status.lock().expect("policy proof lock");
            if proof.trace().contains(&Event::WorkspaceFinished)
                && view.uri().as_deref() != Some(STATUS_URL)
            {
                proof.fail("status URI changed after load");
            }
        });
    }
    let request = {
        let mut proof = state.lock().expect("policy proof lock");
        proof.record(Event::PolicyInstalled, true) && proof.record(requested, true)
    };
    if request {
        view.load_uri(uri);
    }
}

pub fn run(case: Case) -> ! {
    let state = Arc::new(Mutex::new(Proof::new(case)));
    let name = case.name();
    let watchdog = Arc::clone(&state);
    thread::spawn(move || {
        thread::sleep(TIMEOUT);
        if let Ok(mut proof) = watchdog.try_lock() {
            proof.fail("native deadline exceeded");
            println!(
                "case={name} order={:?} verdict={:?}",
                proof.trace(),
                proof.verdict()
            );
            process::exit(1);
        }
        eprintln!("case={name} FAIL: native deadline exceeded");
        process::exit(1);
    });
    let setup = Arc::clone(&state);
    let mut builder = tauri::Builder::default();
    if matches!(case, Case::StatusReadiness) {
        builder = builder
            .manage(StatusProbe(state.clone()))
            .invoke_handler(tauri::generate_handler![crate::observe_document]);
    }
    let app = builder
        .setup(move |app| {
            let load = Arc::clone(&setup);
            let bootstrap_policy = Arc::clone(&setup);
            WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(BOOTSTRAP.into()))
                .visible(false)
                .devtools(false)
                .incognito(true)
                .on_navigation(move |url| {
                    if url.as_str() == BOOTSTRAP_URL {
                        return true;
                    }
                    fail(&bootstrap_policy, "unexpected constructor navigation");
                    false
                })
                .on_new_window(move |_, _| {
                    fail(&setup, "unexpected new window");
                    NewWindowResponse::Deny
                })
                .on_page_load(move |window, payload| {
                    let exact = payload.url().as_str() == BOOTSTRAP_URL;
                    let finished = {
                        let mut proof = load.lock().expect("policy proof lock");
                        if proof.trace().contains(&Event::PolicyInstalled) && !exact {
                            // The direct GTK load handler owns the workspace evidence.
                            return;
                        }
                        match payload.event() {
                            PageLoadEvent::Started => {
                                // On GTK, Wry maps Committed to this callback.
                                proof.record(Event::BootstrapCommitted, exact);
                                false
                            }
                            PageLoadEvent::Finished => {
                                proof.record(Event::BootstrapFinished, exact)
                            }
                        }
                    };
                    if finished {
                        let state = Arc::clone(&load);
                        let result = window.with_webview(move |platform| {
                            glib::idle_add_local_once(move || {
                                install_and_request(platform.inner(), state, case)
                            });
                        });
                        if result.is_err() {
                            fail(&load, "with_webview dispatch failed");
                        }
                    }
                })
                .build()?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .unwrap_or_else(|error| {
            eprintln!("case={name} FAIL: native setup: {error}");
            process::exit(1);
        });
    app.run(move |_, event| {
        match event {
            RunEvent::ExitRequested { .. } | RunEvent::Exit => {
                fail(&state, "unexpected native exit")
            }
            RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed,
                ..
            } if label == LABEL => fail(&state, "unexpected window closure"),
            _ => return,
        }
        report(&state, case);
    });
    process::exit(1);
}
