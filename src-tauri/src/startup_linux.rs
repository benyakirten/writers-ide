//! Packaged Linux startup and explicitly selected Close/Cancel verification.
use std::{
    ptr,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use gtk::prelude::WidgetExt;
use tauri::{
    webview::{NewWindowResponse, PageLoadEvent},
    Context, Manager, RunEvent, Webview, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry,
};
use tokio::sync::{oneshot, Semaphore};
use webkit2gtk::{
    gio,
    glib::{self, prelude::*, subclass::SignalId, translate::IntoGlib},
    LoadEvent, NavigationPolicyDecision, NavigationPolicyDecisionExt, NavigationType,
    PolicyDecision, PolicyDecisionExt, PolicyDecisionType, ResponsePolicyDecision,
    ResponsePolicyDecisionExt, URIRequestExt, URIResponseExt, WebView, WebViewExt,
};

use crate::{
    plugin_management::{
        capacity::Capacity,
        lifecycle::{
            Barrier, CloseOutcome, CloseTag, Completion as ModelCompletion, Effect as ModelEffect,
            ExitPermit, Failure, NativeEvidence, Owner, Platform,
        },
        session_close::{
            codec::{encode_reply, Refusal, Reply as WorkspaceReply, WorkspaceOperation},
            core::{Core, Effect, NativeAction, NativeBinding, Presentation},
            transport::{ControlCalls, Delivery as StatusDelivery},
        },
        session_startup::{CloseVerification, Code, Delivery, Reply},
        CleanupAttemptId, Clock, CloseRequestId, Counter, DocumentId, FenceId, ProtocolError,
        ServiceId,
    },
    startup_evidence::{
        fallback_map, hide_observation, withhold_host_release, Evidence, FallbackMap,
        HideObservation, Step, WORKSPACE_URL,
    },
    startup_exit::{dispatch_exit, exact_inventory, one_effect},
    startup_mode::BOOTSTRAP,
    startup_status_linux::{StatusCreation, StatusRead, StatusView, LABEL as STATUS_LABEL},
    startup_work::WorkGate,
};

const LABEL: &str = "session-workspace";
pub(super) const BOOTSTRAP_URL: &str = "tauri://localhost/startup-bootstrap.html";

const WORKSPACE_NOT_AUTHORIZED: &str = "workspace startup not authorized";
const VERIFY_ATTACH: &str = r#"{"version":1,"operation":{"kind":"attach"}}"#;

pub(super) const STARTUP_TIMEOUT: Duration = Duration::from_secs(10);
const HIDE_OBSERVATION_LIMIT: Duration = Duration::from_millis(750);
const SLOW_STATUS_DELAY: Duration = Duration::from_secs(5);
const FALLBACK_OBSERVATION: Duration = Duration::from_secs(1);
const SLOW_STATUS_WINDOW: Duration = Duration::from_secs(16);
const HIDE_POLL_INTERVAL: Duration = Duration::from_millis(10);
const FRONTEND_SNAPSHOT_LEAD: Duration = Duration::from_secs(1);
const FRONTEND_CHECKPOINT_SCRIPT: &str =
    include_str!("../../tooling/session-close-safety/frontend-checkpoint.js");
// Bit order matches the script. Never write the raw evaluation result to stderr.
const FRONTEND_CHECKPOINT_LABELS: [&str; 6] = [
    "route-mounted",
    "client-loaded",
    "preflight-refused",
    "enroll-invoke-attempted",
    "enroll-invoke-rejected",
    "workspace-shell-present",
];
// Bit order matches the fixed DOM attributes in the route. Never log JS results.
const CLOSE_FRONTEND_LABELS: [&str; 12] = [
    "discard-confirm-entered",
    "capture-requested",
    "capture-completed",
    "capture-rejected",
    "fenced-requested",
    "fenced-reply-checked",
    "fenced-reply-unusable",
    "retained-fence-checked",
    "accept-requested",
    "accept-reply-unusable",
    "acceptance-checked",
    "close-unavailable",
];

#[derive(Clone, Copy, Debug)]
enum CloseDiagnostic {
    DiscardCheckRequested,
    DiscardCheckReturned,
    DiscardCheckViewUnavailable,
    FrontendSnapshotCaptured,
    FrontendSnapshotUnavailable,
    StartupRevoked,
    DiscardCheckRejected,
    StartupGateRefused,
    FencedReceived,
    FencedCoreRefused,
    FencedCoreReturned,
    FencedEffectsRefused,
    ReadCoreRefused,
    AcceptReceived,
    AcceptCoreRefused,
    AcceptCoreReturned,
    HideEffectRefused,
    HideEffectMissing,
    HideAttempted,
    HideRequestQueued,
    HideRequestRefused,
    HideTargetUnavailable,
    HideObservationTimedOut,
    HidePlatformUnconfirmed,
    HideCompletionRefused,
    HideCompletionUnconfirmed,
    HideConfirmed,
}

static CALLS: Semaphore = Semaphore::const_new(7);

struct Monotonic(Instant);
impl Clock for Monotonic {
    fn now_ms(&self) -> u64 {
        self.0.elapsed().as_millis().try_into().unwrap_or(u64::MAX)
    }
}

// Each fixed label is emitted at most once, including under repeated Busy replies.
#[derive(Clone, Copy, Debug)]
enum Diagnostic {
    CallerReceived,
    CallerLabelRejected,
    CallerSizeRejected,
    CallerBusy,
    CallerUnregistered,
    CallerEntryRejected,
    CallerDispatchFailed,
    CallerDisappeared,
    CallerAccepted,
    StartupRequestReceived,
    EnrollmentAccepted,
    AcknowledgementAccepted,
    RequestBusy,
    RequestInvalid,
    RequestStale,
    RequestUnavailable,
    DeliveryMissing,
    EvaluationRequested,
    EvaluationCompleted,
    EvaluationFailed,
    ReadinessDeadline,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReloadCheck {
    Off,
    WaitingForEditor,
    Requested,
    Denied,
    AwaitAttachRefusal,
    AwaitReadRefusal,
    AwaitFinalIdentity,
    Observed,
}

struct Startup {
    evidence: Evidence,
    verify: bool,
    reload: ReloadCheck,
    verify_revoked_binding: bool,
    original_read: Option<String>,
    diagnostics: u32,
    close_diagnostics: u32,
    close_frontend_seen: u16,
    close_frontend_samples: u8,
    view: Option<glib::SendWeakRef<WebView>>,
    core: Core<Monotonic>,
    binding: NativeBinding,
    shown: bool,
    close_verification: CloseVerification,
    close_observed: Option<(Instant, u8)>,
    close_repeated: bool,
    // Authorization to release the host, not merely evidence of hiding.
    hidden_close: Option<CloseTag>,
    status_check: Option<StatusCheck>,
    deadline: Instant,
    exit_verification: Option<ExitVerification>,
    status: Option<StatusView>,
}

#[derive(Default)]
struct ExitVerification {
    work: WorkGate,
    destroy_requested: Option<CloseTag>,
    awaiting_status: Option<CloseTag>,
    exit_permit: Option<ExitPermit>,
    exit_allowed: bool,
}

fn admit_work(app: &tauri::AppHandle) -> Result<Option<crate::startup_work::Ticket>, &'static str> {
    locked(app)
        .exit_verification
        .as_ref()
        .map(|verification| verification.work.enter().ok_or("native admission closed"))
        .transpose()
}

fn close_stage(stage: &str) {
    eprintln!("session-close-verification:v1:{stage}");
}

type State = Mutex<Startup>;

fn locked(app: &tauri::AppHandle) -> MutexGuard<'_, Startup> {
    app.state::<State>()
        .inner()
        .lock()
        .expect("startup serialization")
}

impl Startup {
    fn report(&self, stage: &str) {
        if self.verify {
            eprintln!("session-startup-verification:v1:{stage}");
        }
    }

    fn diagnose(&mut self, stage: Diagnostic) {
        let bit = 1u32 << stage as u32;
        if self.verify && self.diagnostics & bit == 0 {
            self.diagnostics |= bit;
            eprintln!("session-startup-diagnostic:v1:native:{stage:?}");
        }
    }

    fn diagnose_close(&mut self, stage: CloseDiagnostic) {
        let bit = 1u32 << stage as u32;
        if self.close_observed.is_some()
            && self.close_verification == CloseVerification::Accepted
            && self.close_diagnostics & bit == 0
        {
            self.close_diagnostics |= bit;
            eprintln!("session-close-diagnostic:v1:native:{stage:?}");
        }
    }

    fn observe_workspace_refusal(&mut self, raw: &str, error: &str) -> bool {
        if error != WORKSPACE_NOT_AUTHORIZED {
            return false;
        }
        match self.reload {
            ReloadCheck::AwaitAttachRefusal if raw == VERIFY_ATTACH => {
                self.reload = ReloadCheck::AwaitReadRefusal;
                self.report("revoked-attach-refused");
            }
            ReloadCheck::AwaitReadRefusal if self.original_read.as_deref() == Some(raw) => {
                self.reload = ReloadCheck::AwaitFinalIdentity;
                self.report("revoked-read-refused");
            }
            _ => return false,
        }
        true
    }

    fn revoke(&mut self) {
        self.diagnose_close(CloseDiagnostic::StartupRevoked);
        self.report("failed");
        self.reload = ReloadCheck::Off;
        self.evidence.revoke();
    }
}

fn revoke(app: &tauri::AppHandle) {
    locked(app).revoke();
}

pub(super) fn remove_constructor_policy_handler(view: &WebView) -> bool {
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
    // Same GTK turn as installation, outside signal emission. This app installs
    // no plugins or other policy hooks on the fresh WebView before this point.
    unsafe { glib::gobject_ffi::g_signal_handler_disconnect(instance, handler) };
    find() == 0
}

pub(super) fn exact_action(
    decision: &PolicyDecision,
    navigation_type: NavigationType,
    expected_url: &str,
) -> bool {
    let Some(policy) = decision.dynamic_cast_ref::<NavigationPolicyDecision>() else {
        return false;
    };
    let Some(mut action) = policy.navigation_action() else {
        return false;
    };
    let uri = action.request().and_then(|request| request.uri());
    uri.as_deref() == Some(expected_url)
        && action.navigation_type() == navigation_type
        && !action.is_redirect()
        && !action.is_user_gesture()
        && action.frame_name().is_none()
}

pub(super) fn exact_main_resource(decision: &PolicyDecision, expected_url: &str) -> bool {
    let Some(policy) = decision.dynamic_cast_ref::<ResponsePolicyDecision>() else {
        return false;
    };
    let request_uri = policy.request().and_then(|request| request.uri());
    let Some(response) = policy.response() else {
        return false;
    };
    request_uri.as_deref() == Some(expected_url)
        && response.uri().as_deref() == Some(expected_url)
        && response.status_code() == 200
        && response.mime_type().as_deref() == Some("text/html")
        && policy.is_mime_type_supported()
        && policy.is_main_frame_main_resource()
}

fn decide(
    app: &tauri::AppHandle,
    view: &WebView,
    decision: &PolicyDecision,
    kind: PolicyDecisionType,
) -> bool {
    let (allowed, expected_refusal) = {
        let mut state = locked(app);
        let now = Instant::now();
        let expected_refusal = state.reload == ReloadCheck::Requested
            && !state.evidence.failed()
            && kind == PolicyDecisionType::NavigationAction
            && view.uri().as_deref() == Some(WORKSPACE_URL)
            && exact_action(decision, NavigationType::Reload, WORKSPACE_URL);
        let accepted = match kind {
            PolicyDecisionType::NavigationAction => state.evidence.record(
                Step::Navigation,
                exact_action(decision, NavigationType::Other, WORKSPACE_URL),
                now,
            ),
            PolicyDecisionType::Response => state.evidence.record(
                Step::MainResource,
                exact_main_resource(decision, WORKSPACE_URL),
                now,
            ),
            _ => state.evidence.revoke(),
        };
        // The expected denial still takes the normal permanent revocation path.
        if !accepted && expected_refusal {
            state.reload = ReloadCheck::Denied;
        } else if !accepted {
            state.revoke();
        }
        (accepted, expected_refusal && !accepted)
    };
    if allowed {
        decision.use_();
    } else {
        decision.ignore();
        if expected_refusal {
            locked(app).report("exact-native-reload-denied");
            let app = app.clone();
            let view = view.downgrade();
            glib::timeout_add_local_once(Duration::from_millis(750), move || {
                if let Some(view) = view.upgrade() {
                    observe_reload_survival(app, &view);
                } else {
                    revoke(&app);
                }
            });
        }
    }
    true
}

fn observe_load(app: &tauri::AppHandle, view: &WebView, event: LoadEvent) {
    let exact = view.uri().as_deref() == Some(WORKSPACE_URL);
    let now = Instant::now();
    let mut state = locked(app);
    let accepted = match event {
        LoadEvent::Started => state.evidence.start(now),
        LoadEvent::Committed => state.evidence.record(Step::Committed, exact, now),
        LoadEvent::Finished => state.evidence.record(Step::Finished, exact, now),
        _ => state.evidence.revoke(),
    };
    if !accepted {
        state.revoke();
    } else if event == LoadEvent::Finished {
        state.report("native-load-ready");
    }
}

fn install_and_request(app: tauri::AppHandle, view: WebView) {
    if view.is_loading()
        || view.uri().as_deref() != Some(BOOTSTRAP_URL)
        || !remove_constructor_policy_handler(&view)
    {
        revoke(&app);
        return;
    }
    let policy = app.clone();
    view.connect_decide_policy(move |view, decision, kind| decide(&policy, view, decision, kind));
    if locked(&app).reload != ReloadCheck::Off {
        let destination = app.clone();
        view.connect_uri_notify(move |view| {
            let mut state = locked(&destination);
            if matches!(
                state.reload,
                ReloadCheck::Requested
                    | ReloadCheck::Denied
                    | ReloadCheck::AwaitAttachRefusal
                    | ReloadCheck::AwaitReadRefusal
                    | ReloadCheck::AwaitFinalIdentity
                    | ReloadCheck::Observed
            ) && view.uri().as_deref() != Some(WORKSPACE_URL)
            {
                state.revoke();
            }
        });
    }
    let load = app.clone();
    view.connect_load_changed(move |view, event| observe_load(&load, view, event));
    let failed = app.clone();
    view.connect_load_failed(move |_, _, _, _| {
        revoke(&failed);
        true
    });
    let terminated = app.clone();
    view.connect_web_process_terminated(move |_, _| revoke(&terminated));
    let requested = {
        let mut state = locked(&app);
        state.view = Some(view.downgrade().into());
        state.evidence.record(Step::Requested, true, Instant::now())
    };
    if requested {
        view.load_uri(WORKSPACE_URL);
    }
}

fn deliver(app: tauri::AppHandle, view: &WebView, delivery: Delivery) {
    let Ok(work) = admit_work(&app) else {
        return;
    };
    let (marker, challenge) = delivery.proof();
    // Both values are validated lowercase hex. Only the continuation from the
    // matching document receives the challenge; a missing receiver is failure.
    let script = format!(
        "(() => {{ const accept = globalThis.__writersIdeSessionStartup?.('{marker}'); \
        if (typeof accept !== 'function') throw new Error('Startup receiver mismatch'); \
        accept('{challenge}'); }})()"
    );
    locked(&app).diagnose(Diagnostic::EvaluationRequested);
    view.evaluate_javascript(
        &script,
        None,
        None,
        None::<&gio::Cancellable>,
        move |result| {
            let _work = work;
            let mut state = locked(&app);
            if result.is_err() {
                state.diagnose(Diagnostic::EvaluationFailed);
                state.revoke();
            } else {
                state.diagnose(Diagnostic::EvaluationCompleted);
            }
        },
    );
}

fn unavailable() -> Reply {
    Reply::Refused {
        code: Code::Unavailable,
    }
}

enum CallerReply {
    Immediate(String),
    AfterHide {
        encoded: String,
        tag: CloseTag,
        accepted: Instant,
    },
}

type CallerResult = Result<String, &'static str>;
type CallerOperation =
    fn(&tauri::AppHandle, &WebView, &tauri::Window, &str) -> Result<CallerReply, &'static str>;

fn finish_caller(
    app: &tauri::AppHandle,
    raw: &str,
    result: CallerResult,
    send: oneshot::Sender<CallerResult>,
) {
    if let Err(error) = &result {
        let mut state = locked(app);
        if !state.observe_workspace_refusal(raw, error) {
            state.report("failed");
        }
    }
    let _ = send.send(result);
}

async fn with_caller(
    caller: Webview,
    raw: String,
    operation: CallerOperation,
) -> Result<String, &'static str> {
    let app = caller.app_handle().clone();
    locked(&app).diagnose(Diagnostic::CallerReceived);
    if caller.label() != LABEL {
        locked(&app).diagnose(Diagnostic::CallerLabelRejected);
        return Err("invalid startup request");
    }
    if raw.len() > 4096 {
        locked(&app).diagnose(Diagnostic::CallerSizeRejected);
        return Err("invalid startup request");
    }
    let work = admit_work(&app)?;
    let _permit = CALLS.try_acquire().map_err(|_| {
        locked(&app).diagnose(Diagnostic::CallerBusy);
        "startup busy"
    })?;
    let native_work = work.clone();
    let dispatch_app = app.clone();
    let window = caller.window();
    let (send, receive) = oneshot::channel();
    caller
        .with_webview(move |platform| {
            let app = dispatch_app;
            let work = native_work;
            let view = platform.inner();
            let registered = locked(&app).view.as_ref().and_then(|view| view.upgrade());
            let result = if registered.as_ref() != Some(&view) {
                locked(&app).diagnose(Diagnostic::CallerUnregistered);
                Err("unregistered startup caller")
            } else if view.uri().as_deref() != Some(WORKSPACE_URL) {
                let mut state = locked(&app);
                state.diagnose(Diagnostic::CallerEntryRejected);
                state.revoke();
                Err("unexpected startup caller entry")
            } else {
                locked(&app).diagnose(Diagnostic::CallerAccepted);
                operation(&app, &view, &window, &raw)
            };
            match result {
                Ok(CallerReply::AfterHide {
                    encoded,
                    tag,
                    accepted,
                }) => {
                    let held_window = window.clone();
                    observe_hide(&app, &view, &window, move |app, failure| {
                        let finish =
                            move |app: &tauri::AppHandle, result: Result<(), &'static str>| {
                                let _work = work;
                                finish_caller(app, &raw, result.map(|()| encoded), send);
                            };
                        match complete_hide(app, &tag, failure) {
                            Ok(Some(check)) => drive_status_check(
                                app.clone(),
                                held_window,
                                tag,
                                accepted,
                                check,
                                finish,
                            ),
                            Ok(None) => finish(app, Ok(())),
                            Err(error) => finish(app, Err(error)),
                        }
                    });
                }
                Ok(CallerReply::Immediate(encoded)) => finish_caller(&app, &raw, Ok(encoded), send),
                Err(error) => finish_caller(&app, &raw, Err(error), send),
            }
        })
        .map_err(|_| {
            locked(&app).diagnose(Diagnostic::CallerDispatchFailed);
            "startup caller dispatch failed"
        })?;
    receive.await.map_err(|_| {
        locked(&app).diagnose(Diagnostic::CallerDisappeared);
        "startup caller disappeared"
    })?
}

#[tauri::command]
async fn session_startup_workspace(caller: Webview, raw: String) -> Result<String, &'static str> {
    with_caller(caller, raw, |app, view, _, raw| {
        let now = Instant::now();
        let (reply, delivery) = {
            let mut state = locked(app);
            state.diagnose(Diagnostic::StartupRequestReceived);
            let gate = &mut state.evidence.gate;
            let reply = gate.request(raw.as_bytes(), now);
            let delivery = if reply == Reply::Enrolled {
                gate.take_delivery(now)
            } else {
                None
            };
            let diagnostic = match reply {
                Reply::Enrolled => Diagnostic::EnrollmentAccepted,
                Reply::Ready => Diagnostic::AcknowledgementAccepted,
                Reply::Refused { code } => match code {
                    Code::Busy => Diagnostic::RequestBusy,
                    Code::Invalid => Diagnostic::RequestInvalid,
                    Code::Stale => Diagnostic::RequestStale,
                    Code::Unavailable => Diagnostic::RequestUnavailable,
                },
            };
            state.diagnose(diagnostic);
            match reply {
                Reply::Ready => state.report("matching-ack"),
                Reply::Refused { code } if code != Code::Busy => state.report("failed"),
                _ => {}
            }
            (reply, delivery)
        };
        if let Some(delivery) = delivery {
            deliver(app.clone(), view, delivery);
        } else if reply == Reply::Enrolled {
            let mut state = locked(app);
            state.diagnose(Diagnostic::DeliveryMissing);
            state.revoke();
            return Ok(CallerReply::Immediate(unavailable().encode()));
        }
        Ok(CallerReply::Immediate(reply.encode()))
    })
    .await
}

fn report_frontend_snapshot(label: &str) {
    eprintln!("session-startup-diagnostic:v1:frontend-snapshot:{label}");
}

fn snapshot_frontend(app: &tauri::AppHandle) {
    let Ok(work) = admit_work(app) else {
        return;
    };
    let (view, deadline) = {
        let state = locked(app);
        if state.evidence.failed() || Instant::now() >= state.deadline {
            return;
        }
        let view = state.view.as_ref().and_then(|view| view.upgrade());
        (view, state.deadline)
    };
    let Some(view) = view.filter(|view| view.uri().as_deref() == Some(WORKSPACE_URL)) else {
        report_frontend_snapshot("workspace-unavailable");
        return;
    };
    report_frontend_snapshot("requested");
    let observed = view.downgrade();
    view.evaluate_javascript(
        FRONTEND_CHECKPOINT_SCRIPT,
        None,
        None,
        None::<&gio::Cancellable>,
        move |result| {
            let _work = work;
            if Instant::now() >= deadline {
                return;
            }
            let exact = observed
                .upgrade()
                .is_some_and(|view| view.uri().as_deref() == Some(WORKSPACE_URL));
            let mask = result
                .ok()
                .and_then(|value| value.to_string().parse::<u8>().ok());
            let Some(mask) = mask
                .filter(|mask| exact && (*mask as usize) < (1 << FRONTEND_CHECKPOINT_LABELS.len()))
            else {
                report_frontend_snapshot("unavailable");
                return;
            };
            report_frontend_snapshot("captured");
            for (index, label) in FRONTEND_CHECKPOINT_LABELS.iter().enumerate() {
                if mask & (1 << index) != 0 {
                    report_frontend_snapshot(label);
                }
            }
        },
    );
}

// Only installed once by native verification, never by a document initialization script.
// The root descriptor distinguishes a remounted ProseMirror view even if its DOM is reused.
const CAPTURE_RELOAD_IDENTITY: &str = r#"
    (() => {
        const key = '__writersIdeVerifyReloadIdentity';
        const selector = '.editor-host > .ProseMirror[contenteditable="true"]';
        const originalDocument = document;
        const editor = originalDocument.querySelector(selector);
        const descriptor = editor?.pmViewDesc;
        if (key in globalThis || !descriptor || descriptor.dom !== editor) {
            return false;
        }
        Object.defineProperty(globalThis, key, { value: () =>
            document === originalDocument && editor.isConnected &&
            originalDocument.querySelector(selector) === editor && editor.pmViewDesc === descriptor
        });
        return true;
    })()
"#;

fn idle_workspace(view: &WebView) -> bool {
    !view.is_loading() && view.uri().as_deref() == Some(WORKSPACE_URL)
}

fn request_verification_reload(app: tauri::AppHandle, view: &WebView) {
    let observed = view.downgrade();
    view.evaluate_javascript(
        CAPTURE_RELOAD_IDENTITY,
        None,
        None,
        None::<&gio::Cancellable>,
        move |result| {
            let Some(view) = observed.upgrade().filter(idle_workspace) else {
                revoke(&app);
                return;
            };
            {
                let mut state = locked(&app);
                if state.reload != ReloadCheck::WaitingForEditor
                    || state.evidence.failed()
                    || !result.is_ok_and(|value| value.to_string() == "true")
                {
                    state.revoke();
                    return;
                }
                state.reload = ReloadCheck::Requested;
                state.report("reload-requested");
            }
            view.reload();
        },
    );
}

fn observe_reload_survival(app: tauri::AppHandle, view: &WebView) {
    if !idle_workspace(view) {
        revoke(&app);
        return;
    }
    let observed = view.downgrade();
    view.evaluate_javascript(
        "globalThis.__writersIdeVerifyReloadIdentity?.() === true",
        None,
        None,
        None::<&gio::Cancellable>,
        move |result| {
            let Some(view) = observed.upgrade().filter(idle_workspace) else {
                revoke(&app);
                return;
            };
            let read = {
                let mut state = locked(&app);
                if state.reload != ReloadCheck::Denied
                    || !result.is_ok_and(|value| value.to_string() == "true")
                {
                    state.revoke();
                    return;
                }
                state.report("same-document-and-editor");
                if !state.verify_revoked_binding {
                    state.reload = ReloadCheck::Observed;
                    return;
                }
                let Some(read) = state.original_read.clone() else {
                    state.revoke();
                    return;
                };
                state.reload = ReloadCheck::AwaitAttachRefusal;
                read
            };
            verify_revoked_workspace(app, &view, &read);
        },
    );
}

fn verify_revoked_workspace(app: tauri::AppHandle, view: &WebView, read: &str) {
    // Replay the exact successful startup read, including its original owner.
    let requests = serde_json::json!([VERIFY_ATTACH, read]);
    let refusal = serde_json::json!(WORKSPACE_NOT_AUTHORIZED);
    let script = format!(
        r#"
        for (const raw of {requests}) {{
            if (globalThis.__writersIdeVerifyReloadIdentity?.() !== true) {{
                return false;
            }}
            try {{
                await globalThis.__TAURI_INTERNALS__.invoke('session_close_workspace', {{ raw }});
                return false;
            }} catch (error) {{
                if (error !== {refusal}) {{
                    return false;
                }}
            }}
        }}
        return globalThis.__writersIdeVerifyReloadIdentity?.() === true;
        "#
    );
    let observed = view.downgrade();
    view.call_async_javascript_function(
        &script,
        None,
        None,
        None,
        None::<&gio::Cancellable>,
        move |result| {
            let mut state = locked(&app);
            if state.reload != ReloadCheck::AwaitFinalIdentity
                || !observed.upgrade().is_some_and(|view| idle_workspace(&view))
                || !result.is_ok_and(|value| value.to_string() == "true")
            {
                state.revoke();
                return;
            }
            state.reload = ReloadCheck::Observed;
            state.report("same-document-and-editor-after-refusals");
        },
    );
}

fn observe_editor_mount(app: tauri::AppHandle, view: &WebView) {
    let Ok(work) = admit_work(&app) else {
        return;
    };
    // Observe only the editable view, not the workspace shell or its empty host.
    let verify_close = locked(&app).close_verification != CloseVerification::Off;
    let script = r#"
        const deadline = performance.now() + 10000;
        while (performance.now() < deadline) {
            const editor = document.querySelector('.editor-host > .ProseMirror[contenteditable="true"]');
            if (editor) {
                /* close verification */
                return true;
            }
            await new Promise(resolve => setTimeout(resolve, 50));
        }
        throw new Error('Editor mount not observed');
    "#;
    let script = script.replace(
        "/* close verification */",
        if verify_close {
            r#"const original = document;
        Object.defineProperty(globalThis, '__writersIdeVerifyOriginalEditor', {
            value: (editable = true) => document === original && editor.isConnected &&
                editor === document.querySelector(`.editor-host > .ProseMirror[contenteditable="${editable}"]`),
        });"#
        } else {
            ""
        },
    );
    let observed = view.downgrade();
    view.call_async_javascript_function(
        &script,
        None,
        None,
        None,
        None::<&gio::Cancellable>,
        move |result| {
            let _work = work;
            let view = observed
                .upgrade()
                .filter(|view| view.uri().as_deref() == Some(WORKSPACE_URL));
            let reload = {
                let state = locked(&app);
                if result.is_err() || view.is_none() || state.evidence.failed() {
                    state.report("failed");
                    return;
                }
                state.report("editor-mounted");
                state.reload == ReloadCheck::WaitingForEditor
            };
            if let Some(view) = view.filter(|_| reload) {
                request_verification_reload(app, &view);
            }
        },
    );
}

// Sample the registered view without delaying the automation callback or IPC reply.
fn snapshot_close_frontend(app: &tauri::AppHandle, view: &WebView) {
    let Ok(work) = admit_work(app) else {
        return;
    };
    let script = format!(
        "[{}].reduce((mask, label, index) => mask | \
         (document.documentElement.hasAttribute('data-close-diagnostic-' + label) ? 1 << index : 0), 0)",
        CLOSE_FRONTEND_LABELS.map(|label| format!("'{label}'")).join(",")
    );
    let observed = view.downgrade();
    let app = app.clone();
    view.evaluate_javascript(
        &script,
        None,
        None,
        None::<&gio::Cancellable>,
        move |result| {
            let _work = work;
            if !observed
                .upgrade()
                .is_some_and(|view| view.uri().as_deref() == Some(WORKSPACE_URL))
            {
                return;
            }
            let mask = result
                .ok()
                .and_then(|value| value.to_string().parse::<u16>().ok());
            let mut state = locked(&app);
            let Some(mask) =
                mask.filter(|mask| (*mask as usize) < (1 << CLOSE_FRONTEND_LABELS.len()))
            else {
                state.diagnose_close(CloseDiagnostic::FrontendSnapshotUnavailable);
                return;
            };
            state.diagnose_close(CloseDiagnostic::FrontendSnapshotCaptured);
            let new = mask & !state.close_frontend_seen;
            state.close_frontend_seen |= mask;
            for (index, label) in CLOSE_FRONTEND_LABELS.iter().enumerate() {
                if new & (1 << index) != 0 {
                    eprintln!("session-close-diagnostic:v1:frontend-snapshot:{label}");
                }
            }
        },
    );
}

#[tauri::command]
async fn session_close_workspace(caller: Webview, raw: String) -> Result<String, &'static str> {
    with_caller(caller, raw, |app, view, window, raw| {
        let sample = {
            let mut state = locked(app);
            if state.close_frontend_samples == 0 {
                false
            } else {
                state.close_frontend_samples -= 1;
                true
            }
        };
        if sample {
            snapshot_close_frontend(app, view);
        }
        let (encoded, show, hide, accepted) = {
            let mut state = locked(app);
            if !state.shown && Instant::now() >= state.deadline {
                state.diagnose_close(CloseDiagnostic::StartupGateRefused);
                state.revoke();
                return Err("workspace startup deadline expired");
            }
            let verification = if state.shown {
                state.close_verification
            } else {
                CloseVerification::Off
            };
            let request = state
                .evidence
                .gate
                .workspace_request(raw.as_bytes(), verification)
                .map_err(|_| {
                    state.diagnose_close(CloseDiagnostic::StartupGateRefused);
                    WORKSPACE_NOT_AUTHORIZED
                })?;
            let show = matches!(request.operation, WorkspaceOperation::Read) && !state.shown;
            let read = matches!(request.operation, WorkspaceOperation::Read);
            let resume = matches!(request.operation, WorkspaceOperation::ResumeReady { .. });
            let accept = matches!(request.operation, WorkspaceOperation::Accept { .. });
            let fenced = matches!(request.operation, WorkspaceOperation::Fenced { .. });
            if fenced {
                state.diagnose_close(CloseDiagnostic::FencedReceived);
            } else if accept {
                state.diagnose_close(CloseDiagnostic::AcceptReceived);
            }
            let host = match &request.operation {
                WorkspaceOperation::HostComplete { tag, success } => {
                    if state.hidden_close.as_ref() != Some(tag) {
                        return Err("workspace hide not confirmed");
                    }
                    Some((tag.clone(), *success))
                }
                _ => None,
            };
            let binding = state.binding.clone();
            let (reply, effects) = state
                .core
                .workspace(&binding, binding.document(), request)
                .map_err(|_| {
                    if fenced {
                        state.diagnose_close(CloseDiagnostic::FencedCoreRefused);
                    } else if accept {
                        state.diagnose_close(CloseDiagnostic::AcceptCoreRefused);
                    } else if read {
                        state.diagnose_close(CloseDiagnostic::ReadCoreRefused);
                    }
                    "workspace startup attachment refused"
                })?;
            let accepted = Instant::now();
            if fenced {
                state.diagnose_close(CloseDiagnostic::FencedCoreReturned);
            } else if accept {
                state.diagnose_close(CloseDiagnostic::AcceptCoreReturned);
            }
            let hide = if accept {
                let hide = accepted_hide(&mut state.core, effects).inspect_err(|_| {
                    state.diagnose_close(CloseDiagnostic::HideEffectRefused);
                })?;
                if hide.is_none() {
                    state.diagnose_close(CloseDiagnostic::HideEffectMissing);
                }
                hide
            } else if let Some((tag, success)) = host {
                begin_drain(app, &mut state, window, tag, success, effects)?;
                None
            } else if !close_effects(&mut state.core, effects) {
                if fenced {
                    state.diagnose_close(CloseDiagnostic::FencedEffectsRefused);
                }
                state.revoke();
                return Err("unexpected workspace startup effect");
            } else {
                None
            };
            if let Some((started, reads)) = state.close_observed.as_mut().filter(|_| read) {
                if *reads < 2 {
                    *reads += 1;
                    eprintln!(
                        "session-close-verification:v1:read-{reads}-ms:{}",
                        started.elapsed().as_millis()
                    );
                }
            }
            if resume {
                eprintln!("session-close-verification:v1:resume-ready");
            }
            let reply =
                if hide.is_none() && withhold_host_release(&reply, state.hidden_close.as_ref()) {
                    WorkspaceReply::Refused(Refusal::Busy)
                } else {
                    reply
                };
            let encoded = encode_reply(&reply).map_err(|_| "invalid workspace startup reply")?;
            let encoded =
                String::from_utf8(encoded).map_err(|_| "invalid workspace startup reply")?;
            if matches!(reply, WorkspaceReply::Attached(_)) {
                state.report("attached");
            }
            if show && state.verify_revoked_binding {
                state.original_read = Some(raw.to_owned());
            }
            (encoded, show, hide, accepted)
        };
        if let Some(tag) = hide {
            return Ok(CallerReply::AfterHide {
                encoded,
                tag,
                accepted,
            });
        }
        if show {
            if window.show().is_err() {
                revoke(app);
                return Err("workspace startup show failed");
            }
            let verify = {
                let mut state = locked(app);
                state.shown = true;
                state.verify
            };
            if verify {
                observe_editor_mount(app.clone(), view);
            }
        }
        Ok(CallerReply::Immediate(encoded))
    })
    .await
}

// Runs on the GTK thread. Tao queues the hide even when Tauri dispatches inline.
fn observe_hide(
    app: &tauri::AppHandle,
    view: &WebView,
    window: &tauri::Window,
    finish: impl FnOnce(&tauri::AppHandle, Option<CloseDiagnostic>) + 'static,
) {
    let Ok(native) = window.gtk_window() else {
        finish(app, Some(CloseDiagnostic::HideTargetUnavailable));
        return;
    };
    if !is_live_toplevel(view, &native) {
        finish(app, Some(CloseDiagnostic::HideTargetUnavailable));
        return;
    }
    let deadline = Instant::now() + HIDE_OBSERVATION_LIMIT;
    locked(app).diagnose_close(CloseDiagnostic::HideAttempted);
    if window.hide().is_err() {
        finish(app, Some(CloseDiagnostic::HideRequestRefused));
        return;
    }
    locked(app).diagnose_close(CloseDiagnostic::HideRequestQueued);
    let app = app.clone();
    let view = view.downgrade();
    let native = native.downgrade();
    let mut finish = Some(finish);
    glib::timeout_add_local(HIDE_POLL_INTERVAL, move || {
        let registered = {
            let state = locked(&app);
            if state.evidence.failed() {
                None
            } else {
                state.view.as_ref().and_then(|view| view.upgrade())
            }
        };
        let flags = match (view.upgrade(), native.upgrade()) {
            (Some(view), Some(native))
                if registered.as_ref() == Some(&view)
                    && view.uri().as_deref() == Some(WORKSPACE_URL)
                    && is_live_toplevel(&view, &native) =>
            {
                Some((native.is_visible(), native.is_mapped()))
            }
            _ => None,
        };
        let failure = match hide_observation(deadline, Instant::now(), flags) {
            HideObservation::Pending => return glib::ControlFlow::Continue,
            HideObservation::Hidden => None,
            HideObservation::TargetUnavailable => Some(CloseDiagnostic::HideTargetUnavailable),
            HideObservation::TimedOut => Some(CloseDiagnostic::HideObservationTimedOut),
        };
        if let Some(finish) = finish.take() {
            finish(&app, failure);
        }
        glib::ControlFlow::Break
    });
}

fn is_live_toplevel(view: &WebView, native: &gtk::ApplicationWindow) -> bool {
    native.is_realized()
        && !native.in_destruction()
        && view.toplevel().as_ref() == Some(native.upcast_ref::<gtk::Widget>())
}

fn complete_hide(
    app: &tauri::AppHandle,
    tag: &CloseTag,
    failure: Option<CloseDiagnostic>,
) -> Result<Option<StatusCheck>, &'static str> {
    let mut state = locked(app);
    if let Some(stage) = failure {
        state.diagnose_close(stage);
    }
    let success = failure.is_none() && !state.evidence.failed();
    if !success {
        state.diagnose_close(CloseDiagnostic::HidePlatformUnconfirmed);
    }
    // Keep failure in Core without dispatching status or fallback effects.
    let effects = state
        .core
        .complete(ModelCompletion::Hidden {
            tag: tag.clone(),
            success,
        })
        .map_err(|_| {
            state.diagnose_close(CloseDiagnostic::HideCompletionRefused);
            "workspace hide completion refused"
        })?;
    if !success || !effects.is_empty() {
        state.diagnose_close(CloseDiagnostic::HideCompletionUnconfirmed);
        return Err("workspace hide not confirmed");
    }
    if state.status_check.is_none() {
        state.hidden_close = Some(tag.clone());
    }
    state.diagnose_close(CloseDiagnostic::HideConfirmed);
    close_stage("accepted-hidden");
    Ok(state.status_check)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatusCheck {
    Slow,
    InjectedFailure,
    InjectedShowFailure,
    InjectedCreationFailure,
    InjectedUncertainCreation,
    RetireUncertainCreation,
    InjectedConstructorError,
}

impl StatusCheck {
    fn uses_fallback(self) -> bool {
        matches!(
            self,
            Self::InjectedShowFailure
                | Self::InjectedCreationFailure
                | Self::InjectedUncertainCreation
                | Self::RetireUncertainCreation
                | Self::InjectedConstructorError
        )
    }
}

#[derive(Debug)]
enum StatusPhase {
    Waiting,
    Loading(Presentation),
    Connecting(Presentation),
    Presented,
    Hidden,
    Fallback {
        native: glib::WeakRef<gtk::ApplicationWindow>,
        progress: FallbackProgress,
        unresolved_status: Option<NativeBinding>,
    },
}

#[derive(Debug)]
enum FallbackProgress {
    Mapping,
    Rehiding,
    Installing(oneshot::Receiver<FallbackSample>),
    Observing {
        observation: oneshot::Receiver<FallbackSample>,
        visible_since: Instant,
        reported_at: Option<Instant>,
    },
}

#[derive(Debug)]
enum FallbackSample {
    PageHidden,
    Visible,
    Failed(&'static str),
}

fn fallback_diagnostic(reason: &str) {
    eprintln!("session-close-diagnostic:v1:status-fallback:{reason}");
}

fn drive_status_check(
    app: tauri::AppHandle,
    window: tauri::Window,
    tag: CloseTag,
    accepted: Instant,
    check: StatusCheck,
    finish: impl FnOnce(&tauri::AppHandle, Result<(), &'static str>) + 'static,
) {
    let mut phase = StatusPhase::Waiting;
    if check == StatusCheck::InjectedFailure {
        if let Err(error) = advance_status_check(&app, &window, &tag, accepted, check, &mut phase) {
            eprintln!("session-close-diagnostic:v1:status-check:{phase:?}:{error:?}");
            locked(&app).evidence.revoke();
            finish(&app, Err("injected cleanup status unconfirmed"));
            return;
        }
    }
    let mut finish = Some(finish);
    glib::timeout_add_local(HIDE_POLL_INTERVAL, move || {
        let result = advance_status_check(&app, &window, &tag, accepted, check, &mut phase);
        if matches!(result, Ok(false) | Err(ProtocolError::Busy)) {
            return glib::ControlFlow::Continue;
        }
        if let Err(error) = &result {
            if !matches!(phase, StatusPhase::Fallback { .. }) {
                eprintln!("session-close-diagnostic:v1:status-check:{phase:?}:{error:?}");
            }
            if check == StatusCheck::InjectedShowFailure {
                close_stage("status-show-fallback-verification-failed");
            }
            if check == StatusCheck::InjectedCreationFailure {
                close_stage("status-creation-fallback-verification-failed");
            }
            // The held caller reports failure. Revoke before settling its reply.
            locked(&app).evidence.revoke();
        }
        if let Some(finish) = finish.take() {
            finish(
                &app,
                result
                    .map(|_| ())
                    .map_err(|_| "cleanup status verification unconfirmed"),
            );
        }
        glib::ControlFlow::Break
    });
}

fn advance_status_check(
    app: &tauri::AppHandle,
    window: &tauri::Window,
    tag: &CloseTag,
    accepted: Instant,
    check: StatusCheck,
    phase: &mut StatusPhase,
) -> Result<bool, ProtocolError> {
    let elapsed = accepted.elapsed();
    let mut state = locked(app);
    if state.evidence.failed() {
        if matches!(phase, StatusPhase::Fallback { .. }) {
            fallback_diagnostic("evidence-revoked");
        }
        return Err(ProtocolError::Unavailable);
    }
    if elapsed >= SLOW_STATUS_WINDOW {
        if let StatusPhase::Fallback { progress, .. } = phase {
            let reason = match progress {
                FallbackProgress::Mapping => "native-map-deadline",
                FallbackProgress::Rehiding => "native-rehide-deadline",
                FallbackProgress::Installing(_) => "js-install-deadline",
                FallbackProgress::Observing { .. } => "js-observation-deadline",
            };
            fallback_diagnostic(reason);
        }
        return Err(ProtocolError::Unavailable);
    }
    let target_unavailable = || {
        if matches!(phase, StatusPhase::Fallback { .. }) {
            fallback_diagnostic("native-target-unavailable");
        }
        ProtocolError::Unavailable
    };
    let native = window.gtk_window().map_err(|_| target_unavailable())?;
    let view = state.view.as_ref().and_then(|view| view.upgrade());
    let view = view
        .filter(|view| {
            view.uri().as_deref() == Some(WORKSPACE_URL) && is_live_toplevel(view, &native)
        })
        .ok_or_else(target_unavailable)?;
    let visible = native.is_visible();
    let mapped = native.is_mapped();
    if let StatusPhase::Fallback {
        native: requested, ..
    } = phase
    {
        if requested.upgrade().as_ref() != Some(&native) {
            fallback_diagnostic("native-target-changed");
            return Err(ProtocolError::Unavailable);
        }
    } else if visible || mapped {
        return Err(ProtocolError::Unavailable);
    }
    let snapshot = state.core.state();
    if ((check.uses_fallback() || matches!(phase, StatusPhase::Fallback { .. }))
        && !snapshot.fenced)
        || !snapshot.close.is_some_and(|close| {
            &close.tag == tag
                && close.outcome == CloseOutcome::Accepted
                && close.drain == Barrier::NotRequested
                && !close.destroyed
                && if check == StatusCheck::InjectedFailure
                    && !matches!(phase, StatusPhase::Waiting)
                {
                    close.host == Barrier::Failed && close.failure == Some(Failure::HostCleanup)
                } else {
                    close.host == Barrier::Pending && close.failure.is_none()
                }
        })
    {
        if matches!(phase, StatusPhase::Fallback { .. }) {
            fallback_diagnostic("close-state-changed");
        }
        return Err(ProtocolError::Stale);
    }
    let Startup {
        core,
        status,
        hidden_close,
        ..
    } = &mut *state;
    match phase {
        StatusPhase::Waiting => {
            let effects = match check {
                StatusCheck::Slow
                | StatusCheck::InjectedShowFailure
                | StatusCheck::InjectedCreationFailure
                | StatusCheck::InjectedUncertainCreation
                | StatusCheck::RetireUncertainCreation
                | StatusCheck::InjectedConstructorError => {
                    if elapsed < SLOW_STATUS_DELAY {
                        return Ok(false);
                    }
                    core.tick()
                }
                StatusCheck::InjectedFailure => core.complete(ModelCompletion::HostCleanup {
                    tag: tag.clone(),
                    success: false,
                })?,
            };
            let effect = one_effect(effects).map_err(|_| ProtocolError::Unavailable)?;
            let NativeAction::ShowStatus {
                tag: issued,
                presentation,
                binding: None,
            } = core.dispatch(effect)?
            else {
                return Err(ProtocolError::Stale);
            };
            if &issued != tag || status.is_some() {
                return Err(ProtocolError::Stale);
            }
            let title = match check {
                StatusCheck::InjectedConstructorError => {
                    eprintln!(
                        "session-close-verification:v1:status-requested-ms:{}",
                        elapsed.as_millis()
                    );
                    "Verification: injected status constructor error"
                }
                StatusCheck::InjectedUncertainCreation | StatusCheck::RetireUncertainCreation => {
                    eprintln!(
                        "session-close-verification:v1:status-requested-ms:{}",
                        elapsed.as_millis()
                    );
                    "Verification: injected uncertain status creation"
                }
                StatusCheck::Slow | StatusCheck::InjectedShowFailure => {
                    eprintln!(
                        "session-close-verification:v1:status-requested-ms:{}",
                        elapsed.as_millis()
                    );
                    if check == StatusCheck::InjectedShowFailure {
                        "Verification: injected status show failure"
                    } else {
                        "Cleanup status"
                    }
                }
                StatusCheck::InjectedFailure => {
                    let failed = core.state().close.is_some_and(|close| {
                        &close.tag == tag
                            && close.host == Barrier::Failed
                            && close.drain == Barrier::NotRequested
                            && close.failure == Some(Failure::HostCleanup)
                    });
                    if !failed || hidden_close.is_some() {
                        return Err(ProtocolError::Stale);
                    }
                    close_stage("injected-host-cleanup-failed-status-requested");
                    "Verification: injected host cleanup failure"
                }
                StatusCheck::InjectedCreationFailure => {
                    if hidden_close.is_some() || !status_never_created(app, core) {
                        return Err(ProtocolError::Stale);
                    }
                    eprintln!(
                        "session-close-verification:v1:status-requested-ms:{}",
                        elapsed.as_millis()
                    );
                    // No registration or native constructor has been attempted on this path.
                    let effects = core.status_not_created(&presentation)?;
                    let effect = one_effect(effects).map_err(|_| ProtocolError::Unavailable)?;
                    if !matches!(core.dispatch(effect)?, NativeAction::ShowReadOnlyFallback { tag: issued } if &issued == tag)
                    {
                        return Err(ProtocolError::Stale);
                    }
                    close_stage("injected-status-creation-failed-before-registration");
                    drop(state);
                    *phase = show_fallback(&native, None);
                    return Ok(false);
                }
            };
            let id = random_id().map_err(|_| ProtocolError::Unavailable)?;
            let document = DocumentId::parse(&id).map_err(|_| ProtocolError::Unavailable)?;
            let inject_constructor_error = check == StatusCheck::InjectedConstructorError;
            match StatusView::create(
                app,
                core,
                &presentation,
                document,
                title,
                inject_constructor_error,
            )? {
                StatusCreation::Ready(created) => *status = Some(created),
                StatusCreation::Uncertain { binding, effects } => {
                    let effect = one_effect(effects).map_err(|_| ProtocolError::Unavailable)?;
                    if !matches!(core.dispatch(effect)?, NativeAction::ShowReadOnlyFallback { tag: issued } if &issued == tag)
                        || !snapshot.fenced
                        || hidden_close.is_some()
                        || status.is_some()
                        || !core.matches_live_status(Some(&binding))
                    {
                        return Err(ProtocolError::Stale);
                    }
                    fallback_diagnostic("constructor-error-retirement-unresolved");
                    if inject_constructor_error {
                        close_stage("injected-status-constructor-error-retirement-unresolved");
                    }
                    drop(state);
                    *phase = show_fallback(&native, Some(binding));
                    return Ok(false);
                }
            }
            if matches!(
                check,
                StatusCheck::InjectedUncertainCreation | StatusCheck::RetireUncertainCreation
            ) {
                let created = status.as_ref().ok_or(ProtocolError::Unavailable)?;
                let effects = created.report_uncertain_creation(core, &presentation)?;
                let effect = one_effect(effects).map_err(|_| ProtocolError::Unavailable)?;
                if !matches!(core.dispatch(effect)?, NativeAction::ShowReadOnlyFallback { tag: issued } if &issued == tag)
                    || hidden_close.is_some()
                {
                    return Err(ProtocolError::Stale);
                }
                close_stage("injected-status-creation-uncertain-before-connect");
                drop(state);
                *phase = show_fallback(&native, None);
                return Ok(false);
            }
            *phase = StatusPhase::Loading(presentation);
        }
        StatusPhase::Loading(presentation) => {
            let status = status.as_ref().ok_or(ProtocolError::Unavailable)?;
            status.signal_ready(core, presentation)?;
            *phase = StatusPhase::Connecting(presentation.clone());
        }
        StatusPhase::Connecting(presentation) => {
            let status = status.as_ref().ok_or(ProtocolError::Unavailable)?;
            let inject = check == StatusCheck::InjectedShowFailure;
            let effects = status.show(core, presentation, inject)?;
            if inject {
                let effect = one_effect(effects).map_err(|_| ProtocolError::Unavailable)?;
                if !matches!(core.dispatch(effect)?, NativeAction::ShowReadOnlyFallback { tag: issued } if &issued == tag)
                    || hidden_close.is_some()
                    || !status.retained_hidden_after_show_failure(core)
                {
                    return Err(ProtocolError::Stale);
                }
                close_stage("injected-status-show-failed-registered-reads-revoked");
                drop(state);
                *phase = show_fallback(&native, None);
                return Ok(false);
            }
            if !effects.is_empty() {
                return Err(ProtocolError::Unavailable);
            }
            close_stage("status-presented");
            *phase = StatusPhase::Presented;
        }
        StatusPhase::Presented => {
            let status = status.as_ref().ok_or(ProtocolError::Unavailable)?;
            if status.hidden_by_native_close(core)? {
                close_stage("status-native-close-hidden");
                if check == StatusCheck::Slow {
                    *hidden_close = Some(tag.clone());
                    close_stage("host-release-authorized");
                    return Ok(true);
                }
                close_stage("injected-host-cleanup-failure-retained");
                *phase = StatusPhase::Hidden;
            }
        }
        StatusPhase::Fallback {
            progress,
            unresolved_status,
            ..
        } => {
            let status_confirmed = if let Some(binding) = unresolved_status {
                status.is_none() && core.matches_live_status(Some(binding))
            } else {
                match check {
                    StatusCheck::InjectedCreationFailure => {
                        status.is_none() && status_never_created(app, core)
                    }
                    StatusCheck::InjectedUncertainCreation
                    | StatusCheck::RetireUncertainCreation => {
                        status.as_ref().is_some_and(|status| {
                            status.retained_hidden_after_uncertain_creation(core)
                        })
                    }
                    StatusCheck::InjectedShowFailure => status
                        .as_ref()
                        .is_some_and(|status| status.retained_hidden_after_show_failure(core)),
                    _ => false,
                }
            };
            if hidden_close.is_some() || !status_confirmed {
                let reason = if check == StatusCheck::InjectedCreationFailure {
                    "status-non-creation-unconfirmed"
                } else {
                    "status-retention-lost"
                };
                fallback_diagnostic(reason);
                return Err(ProtocolError::Stale);
            }
            if matches!(progress, FallbackProgress::Rehiding) {
                if unresolved_status.is_some() {
                    return Err(ProtocolError::Stale);
                }
                if visible || mapped {
                    return Ok(false);
                }
                *hidden_close = Some(tag.clone());
                close_stage("fallback-workspace-rehidden");
                close_stage("host-release-authorized");
                return Ok(true);
            }
            let confirmed = !matches!(progress, FallbackProgress::Mapping);
            match fallback_map(confirmed, visible, mapped) {
                FallbackMap::Pending => return Ok(false),
                FallbackMap::Lost => {
                    fallback_diagnostic("native-map-lost");
                    return Err(ProtocolError::Unavailable);
                }
                FallbackMap::Visible => {}
            }
            drop(state);
            match progress {
                FallbackProgress::Rehiding => unreachable!(),
                FallbackProgress::Mapping => {
                    fallback_diagnostic("native-map-confirmed");
                    *progress = FallbackProgress::Installing(observe_fallback(&view, true));
                }
                FallbackProgress::Installing(observation) => {
                    match receive_fallback_sample(observation)? {
                        Some(FallbackSample::PageHidden) => {
                            *observation = observe_fallback(&view, true);
                        }
                        Some(FallbackSample::Visible) => {
                            fallback_diagnostic("js-banner-installed");
                            *progress = FallbackProgress::Observing {
                                observation: observe_fallback(&view, false),
                                visible_since: Instant::now(),
                                reported_at: None,
                            };
                        }
                        _ => {}
                    }
                }
                FallbackProgress::Observing {
                    observation,
                    visible_since,
                    reported_at,
                } => match receive_fallback_sample(observation)? {
                    Some(FallbackSample::Visible) => {
                        if reported_at.is_none() && visible_since.elapsed() >= FALLBACK_OBSERVATION
                        {
                            close_stage("same-fenced-workspace-visible-with-failure-banner");
                            *reported_at = Some(Instant::now());
                        }
                        if check == StatusCheck::RetireUncertainCreation
                            && unresolved_status.is_none()
                            && reported_at.is_some_and(|at| at.elapsed() >= FALLBACK_OBSERVATION)
                        {
                            close_stage("fallback-workspace-rehide-requested");
                            native.hide();
                            *progress = FallbackProgress::Rehiding;
                        } else {
                            *observation = observe_fallback(&view, false);
                        }
                    }
                    None => {}
                    _ => return Err(ProtocolError::Unavailable),
                },
            }
        }
        StatusPhase::Hidden => {
            let status = status.as_ref().ok_or(ProtocolError::Unavailable)?;
            if hidden_close.is_some() || !status.hidden_by_native_close(core)? {
                return Err(ProtocolError::Stale);
            }
        }
    }
    Ok(false)
}

fn status_never_created(app: &tauri::AppHandle, core: &Core<Monotonic>) -> bool {
    let windows = app.webview_windows();
    core.matches_live_status(None)
        && exact_inventory(windows.keys().map(String::as_str), LABEL, None)
}

fn show_fallback(
    native: &gtk::ApplicationWindow,
    unresolved_status: Option<NativeBinding>,
) -> StatusPhase {
    let phase = StatusPhase::Fallback {
        native: native.downgrade(),
        progress: FallbackProgress::Mapping,
        unresolved_status,
    };
    native.show();
    fallback_diagnostic("native-show-requested");
    phase
}

fn receive_fallback_sample(
    observation: &mut oneshot::Receiver<FallbackSample>,
) -> Result<Option<FallbackSample>, ProtocolError> {
    let reason = match observation.try_recv() {
        Ok(FallbackSample::Failed(reason)) => reason,
        Ok(sample) => return Ok(Some(sample)),
        Err(oneshot::error::TryRecvError::Empty) => return Ok(None),
        Err(oneshot::error::TryRecvError::Closed) => "js-callback-closed",
    };
    fallback_diagnostic(reason);
    Err(ProtocolError::Unavailable)
}

fn observe_fallback(view: &WebView, install: bool) -> oneshot::Receiver<FallbackSample> {
    let (send, receive) = oneshot::channel();
    let check = include_str!("../../tooling/session-close-safety/verify-status-fallback.js");
    let script = format!(
        "(() => {{ {check}
return verifyStatusFallback({install}); }})()"
    );
    view.evaluate_javascript(
        &script,
        None,
        None,
        None::<&gio::Cancellable>,
        move |result| {
            let sample = match result {
                Ok(value) => match value.to_string().as_str() {
                    "page-hidden" if install => FallbackSample::PageHidden,
                    "page-hidden" => FallbackSample::Failed("js-page-hidden-after-install"),
                    "visible" => FallbackSample::Visible,
                    "workspace-invalid" => FallbackSample::Failed("js-workspace-invalid"),
                    "banner-invalid" => FallbackSample::Failed("js-banner-invalid"),
                    _ => FallbackSample::Failed("js-unexpected-result"),
                },
                Err(_) => FallbackSample::Failed("js-evaluation-failed"),
            };
            let _ = send.send(sample);
        },
    );
    receive
}

thread_local! {
    static STATUS_CALLS: ControlCalls = ControlCalls::new(Capacity::default());
}
static STATUS_IPC: Semaphore = Semaphore::const_new(2);

enum StatusDispatch {
    Encoded(String),
    Pending(oneshot::Receiver<()>),
}

type StatusResult = Result<String, &'static str>;
const STATUS_REFUSED: &str = "status request refused";

fn encode_status_delivery(delivery: StatusDelivery) -> StatusResult {
    String::from_utf8(delivery.bytes().to_vec()).map_err(|_| STATUS_REFUSED)
}

#[tauri::command]
async fn session_close_status(caller: Webview, raw: String) -> StatusResult {
    let app = caller.app_handle().clone();
    if caller.label() != STATUS_LABEL || raw.len() > 4096 || locked(&app).status_check.is_none() {
        return Err(STATUS_REFUSED);
    }
    let _permit = STATUS_IPC.try_acquire().map_err(|_| STATUS_REFUSED)?;
    let work = admit_work(&app)?;
    let native_work = work.clone();
    let native_app = app.clone();
    let (send, receive) = oneshot::channel();
    caller
        .with_webview(move |platform| {
            let _work = native_work;
            let mut state = locked(&native_app);
            let result = if state.evidence.failed() {
                Err(STATUS_REFUSED)
            } else {
                let Startup { status, core, .. } = &mut *state;
                status.as_ref().ok_or(STATUS_REFUSED).and_then(|status| {
                    STATUS_CALLS
                        .with(|calls| status.read(&platform.inner(), calls, core, raw.as_bytes()))
                        .map_err(|_| STATUS_REFUSED)
                })
            };
            let _ = send.send(match result {
                Ok(StatusRead::Delivered(delivery)) => {
                    encode_status_delivery(delivery).map(StatusDispatch::Encoded)
                }
                Ok(StatusRead::Pending(wake)) => Ok(StatusDispatch::Pending(wake)),
                Err(error) => Err(error),
            });
        })
        .map_err(|_| STATUS_REFUSED)?;
    let wake = match receive.await.map_err(|_| STATUS_REFUSED)?? {
        StatusDispatch::Encoded(encoded) => return Ok(encoded),
        StatusDispatch::Pending(wake) => wake,
    };
    wake.await.map_err(|_| STATUS_REFUSED)?;
    let native_app = app.clone();
    let (send, receive) = oneshot::channel();
    app.run_on_main_thread(move || {
        let _work = work;
        let mut state = locked(&native_app);
        let result = if state.evidence.failed() {
            Err(STATUS_REFUSED)
        } else {
            let Startup { status, core, .. } = &mut *state;
            status
                .as_ref()
                .and_then(|status| STATUS_CALLS.with(|calls| status.settle_connect(calls, core)))
                .ok_or(STATUS_REFUSED)
                .and_then(|result| {
                    result
                        .map_err(|_| STATUS_REFUSED)
                        .and_then(encode_status_delivery)
                })
        };
        let _ = send.send(result);
    })
    .map_err(|_| STATUS_REFUSED)?;
    receive.await.map_err(|_| STATUS_REFUSED)?
}

// Consume only the current model authorization for this exact authenticated window.
// The matching CleanupHost effect is delivered through the retained IPC projection.
fn accepted_hide(
    core: &mut Core<Monotonic>,
    effects: Vec<Effect>,
) -> Result<Option<CloseTag>, &'static str> {
    let mut effects = effects.into_iter();
    let Some(hide) = effects.next() else {
        return Ok(None);
    };
    let Some(cleanup) = effects.next() else {
        return Err("missing workspace host effect");
    };
    let Ok(NativeAction::Lifecycle(ModelEffect::Hide { tag })) = core.dispatch(hide) else {
        return Err("unexpected workspace hide effect");
    };
    if effects.next().is_some()
        || !matches!(core.dispatch(cleanup), Ok(NativeAction::Lifecycle(ModelEffect::CleanupHost { tag: host })) if host == tag)
    {
        return Err("unexpected workspace host effect");
    }
    Ok(Some(tag))
}

fn begin_drain(
    app: &tauri::AppHandle,
    state: &mut Startup,
    window: &tauri::Window,
    tag: CloseTag,
    success: bool,
    mut effects: Vec<Effect>,
) -> Result<(), &'static str> {
    let snapshot = state.core.state();
    let close = snapshot
        .close
        .filter(|close| {
            close.tag == tag && close.outcome == CloseOutcome::Accepted && !close.destroyed
        })
        .ok_or("missing exact accepted close")?;
    if !success
        && close.host == Barrier::Failed
        && close.drain == Barrier::NotRequested
        && close.failure == Some(Failure::HostCleanup)
    {
        // Keep the failed barrier in Core. Do not dispatch the status effect.
        eprintln!("session-close-verification:v1:host-cleanup-failed");
        return Ok(());
    }
    if !success
        || close.host != Barrier::Complete
        || close.drain != Barrier::Pending
        || close.failure.is_some()
        || snapshot.native_finalization_pending
        || effects.len() != 1
    {
        return Err("unexpected workspace host barrier");
    }
    close_stage("host-complete-drain-pending");
    let Some(verification) = &state.exit_verification else {
        return Ok(());
    };
    if !verification.work.close() {
        return Err("native admission already closed");
    }
    if !matches!(state.core.dispatch(effects.pop().unwrap()),
        Ok(NativeAction::Lifecycle(ModelEffect::DrainNative { tag: issued })) if issued == tag)
    {
        return Err("unexpected native drain effect");
    }
    close_stage("native-drain-dispatched");
    let app = app.clone();
    let window = window.clone();
    glib::timeout_add_local(HIDE_POLL_INTERVAL, move || {
        let state = locked(&app);
        if state.evidence.failed() {
            return glib::ControlFlow::Break;
        }
        if !state.exit_verification.as_ref().unwrap().work.settled() {
            return glib::ControlFlow::Continue;
        }
        drop(state);
        if drain_and_destroy(&app, &window, &tag).is_err() {
            revoke(&app);
        }
        glib::ControlFlow::Break
    });
    Ok(())
}

fn drain_and_destroy(
    app: &tauri::AppHandle,
    window: &tauri::Window,
    tag: &CloseTag,
) -> Result<(), ()> {
    let view = locked(app).view.as_ref().and_then(|view| view.upgrade());
    let native = window.gtk_window().map_err(|_| ())?;
    if !view.is_some_and(|view| {
        view.uri().as_deref() == Some(WORKSPACE_URL) && is_live_toplevel(&view, &native)
    }) || native.is_visible()
        || native.is_mapped()
    {
        return Err(());
    }
    let windows = app.webview_windows();
    let managed_workspace = windows
        .get(LABEL)
        .and_then(|window| window.gtk_window().ok());
    if managed_workspace.as_ref() != Some(&native) {
        return Err(());
    }
    drop(managed_workspace);
    drop(native);
    {
        let mut state = locked(app);
        if state.evidence.failed() || state.hidden_close.as_ref() != Some(tag) {
            return Err(());
        }
        let status = state.status.as_ref();
        let status_mismatch = status.is_some_and(|status| {
            let registered = status.exact_toplevel();
            let managed = windows
                .get(STATUS_LABEL)
                .and_then(|window| window.gtk_window().ok());
            registered.is_none() || registered != managed
        });
        if !state
            .core
            .matches_live_status(status.map(StatusView::binding))
            || status_mismatch
            || !exact_inventory(
                windows.keys().map(String::as_str),
                LABEL,
                status.map(|_| STATUS_LABEL),
            )
        {
            return Err(());
        }
        let mut effects = state
            .core
            .complete(ModelCompletion::NativeDrain {
                tag: tag.clone(),
                success: true,
            })
            .map_err(|_| ())?;
        if effects.len() != 1
            || !matches!(state.core.dispatch(effects.pop().unwrap()),
            Ok(NativeAction::Lifecycle(ModelEffect::Destroy { tag: issued })) if &issued == tag)
        {
            return Err(());
        }
        close_stage("native-obligations-settled");
    }
    // The locked Wry runtime queues Destroy; it cannot invoke Destroyed inline.
    let success = window.destroy().is_ok();
    let mut state = locked(app);
    let effects = state
        .core
        .complete(ModelCompletion::DestroyRequested {
            tag: tag.clone(),
            success,
        })
        .map_err(|_| ())?;
    if !success || !effects.is_empty() {
        return Err(());
    }
    state.exit_verification.as_mut().unwrap().destroy_requested = Some(tag.clone());
    close_stage("workspace-destroy-requested");
    Ok(())
}

fn workspace_destroyed(state: &mut Startup, binding: &NativeBinding) -> Result<(), ()> {
    if state.evidence.failed() {
        return Err(());
    }
    let verification = state.exit_verification.as_mut().ok_or(())?;
    let tag = verification.destroy_requested.take().ok_or(())?;
    let effects = state
        .core
        .native_evidence(
            binding,
            NativeEvidence::Destroyed {
                owner: tag.owner.clone(),
            },
        )
        .map_err(|_| ())?;
    close_stage("workspace-destroyed");
    if let Some(status) = &mut state.status {
        status
            .retire(&mut state.core, one_effect(effects)?)
            .map_err(|_| ())?;
        verification.awaiting_status = Some(tag);
        close_stage("status-destroy-requested");
        return Ok(());
    }
    retain_exit_permit(state, effects, &tag)
}

fn retain_exit_permit(state: &mut Startup, effects: Vec<Effect>, tag: &CloseTag) -> Result<(), ()> {
    let permit = dispatch_exit(&mut state.core, effects, tag)?;
    state.exit_verification.as_mut().ok_or(())?.exit_permit = Some(permit);
    close_stage("exit-permit-dispatched");
    Ok(())
}

// Called only by the status window's per-incarnation Destroyed listener.
pub(super) fn status_destroyed(app: &tauri::AppHandle, binding: &NativeBinding) {
    let mut state = locked(app);
    if state.evidence.failed() || state.status.is_none() {
        return;
    }
    if finish_status_destruction(&mut state, binding).is_err() {
        state.revoke();
    }
}

fn finish_status_destruction(state: &mut Startup, binding: &NativeBinding) -> Result<(), ()> {
    let verification = state.exit_verification.as_mut().ok_or(())?;
    let tag = verification.awaiting_status.take().ok_or(())?;
    let status = state.status.as_mut().ok_or(())?;
    let effects = status
        .settle_destruction(&mut state.core, binding)
        .map_err(|_| ())?;
    close_stage("status-destroyed");
    retain_exit_permit(state, effects, &tag)
}

fn observe_exit(app: &tauri::AppHandle, event: RunEvent) {
    let Some(state) = app.try_state::<State>() else {
        return;
    };
    let mut state = state.inner().lock().expect("startup serialization");
    let failed = state.evidence.failed();
    let Some(verification) = state.exit_verification.as_mut() else {
        return;
    };
    // Wry emits the code-less last-window request immediately after the
    // registered Destroyed handlers return. No later request inherits it.
    let permit = verification.exit_permit.take();
    match event {
        RunEvent::ExitRequested { code, api, .. } => {
            let allowed = !failed
                && code.is_none()
                && permit.is_some_and(|permit| state.core.consume_exit_permit(&permit));
            if allowed {
                state.exit_verification.as_mut().unwrap().exit_allowed = true;
                close_stage("exit-permit-consumed");
            } else {
                api.prevent_exit();
            }
        }
        RunEvent::Exit if verification.exit_allowed => close_stage("native-event-loop-exit"),
        _ => {}
    }
}

// These effects are represented by the retained reply and workspace reads.
// No platform action is executed, even if an unexpected effect is received.
fn close_effects(
    core: &mut Core<Monotonic>,
    effects: Vec<crate::plugin_management::session_close::core::Effect>,
) -> bool {
    effects.into_iter().all(|effect| {
        matches!(
            core.dispatch(effect),
            Ok(NativeAction::Lifecycle(
                ModelEffect::RetireReviewsAndPause { .. }
                    | ModelEffect::RequestDocumentDecision { .. }
                    | ModelEffect::ReleaseDocumentFence { .. }
                    | ModelEffect::CaptureBeforeResume { .. }
            ))
        )
    })
}

fn retain_close(state: &mut Startup, started: Instant) -> Result<bool, ()> {
    if !state.shown || state.evidence.failed() {
        return Ok(false);
    }
    let snapshot = state.core.state();
    if !snapshot.managed_starts_allowed {
        if !state.close_repeated
            && snapshot
                .close
                .is_some_and(|close| close.outcome == CloseOutcome::Awaiting)
        {
            state.close_repeated = true;
            eprintln!("session-close-verification:v1:reused");
            return Ok(true);
        }
        return Ok(false);
    }
    let tag = CloseTag {
        owner: snapshot.owner.ok_or(())?,
        request: CloseRequestId::parse(&random_id().map_err(|_| ())?).map_err(|_| ())?,
        attempt: CleanupAttemptId::parse(&random_id().map_err(|_| ())?).map_err(|_| ())?,
        fence: FenceId::parse(&random_id().map_err(|_| ())?).map_err(|_| ())?,
        generation: snapshot.generation,
    };
    let effects = state
        .core
        .native_close(&state.binding, tag)
        .map_err(|_| ())?;
    if !close_effects(&mut state.core, effects) {
        return Err(());
    }
    state.close_observed = Some((started, 0));
    state.close_repeated = false;
    eprintln!("session-close-verification:v1:retained");
    Ok(false)
}

fn verify_close_decision(app: tauri::AppHandle, discard: bool, accepted: bool) {
    let Ok(work) = admit_work(&app) else {
        return;
    };
    let view = {
        let mut state = locked(&app);
        if state.evidence.failed() {
            return;
        }
        if accepted {
            state.diagnose_close(CloseDiagnostic::DiscardCheckRequested);
        }
        state.view.as_ref().and_then(|view| view.upgrade())
    };
    let Some(view) = view.filter(|view| view.uri().as_deref() == Some(WORKSPACE_URL)) else {
        let mut state = locked(&app);
        if accepted {
            state.diagnose_close(CloseDiagnostic::DiscardCheckViewUnavailable);
        }
        state.revoke();
        return;
    };
    let script = if discard || accepted {
        include_str!("../../tooling/session-close-safety/verify-discard.js")
    } else {
        include_str!("../../tooling/session-close-safety/verify-close-cancel.js")
    };
    let observed_view = view.downgrade();
    view.call_async_javascript_function(
        script,
        None,
        None,
        None,
        None::<&gio::Cancellable>,
        move |result| {
            let _work = work;
            let mut state = locked(&app);
            let snapshot = state.core.state();
            let observed = result.is_ok() && !state.evidence.failed();
            if accepted {
                if observed {
                    state.diagnose_close(CloseDiagnostic::DiscardCheckReturned);
                } else {
                    state.diagnose_close(CloseDiagnostic::DiscardCheckRejected);
                    eprintln!("session-close-verification:v1:discard-check-failed");
                }
                state.close_frontend_samples = 4;
                drop(state);
                if let Some(view) = observed_view
                    .upgrade()
                    .filter(|view| view.uri().as_deref() == Some(WORKSPACE_URL))
                {
                    snapshot_close_frontend(&app, &view);
                }
            } else if discard {
                if observed
                    && snapshot.fenced
                    && !snapshot.managed_starts_allowed
                    && snapshot.release.is_none()
                    && !snapshot.native_finalization_pending
                    && snapshot.close.is_some_and(|close| {
                        close.outcome == CloseOutcome::Awaiting
                            && close.accepted_generation.is_none()
                            && close.tag.generation == snapshot.generation
                    })
                {
                    eprintln!("session-close-verification:v1:fenced-awaiting-same-editor");
                } else {
                    eprintln!("session-close-verification:v1:discard-check-failed");
                }
            } else if observed && snapshot.managed_starts_allowed && snapshot.release.is_some() {
                eprintln!("session-close-verification:v1:same-editor-after-cancel");
            } else {
                state.revoke();
            }
        },
    );
}

fn random_id() -> Result<String, std::io::Error> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)
        .map_err(|_| std::io::Error::other("startup identity unavailable"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let now = Instant::now();
    let owner = Owner {
        service: ServiceId::parse(&random_id()?).expect("generated service ID"),
        document: DocumentId::parse(&random_id()?).expect("generated document ID"),
    };
    let (core, binding) = Core::new(Monotonic(now), Platform::Linux, owner, Counter::ZERO);
    let deadline = now + STARTUP_TIMEOUT;
    let verify = std::env::var_os("WRITERS_IDE_VERIFY_STARTUP").as_deref() == Some("1".as_ref());
    let verify_revoked_binding = verify
        && std::env::var_os("WRITERS_IDE_VERIFY_REVOKED_BINDING").as_deref() == Some("1".as_ref());
    let verify_reload = verify_revoked_binding
        || verify
            && std::env::var_os("WRITERS_IDE_VERIFY_RELOAD_REFUSAL").as_deref()
                == Some("1".as_ref());
    let close_cancel = verify
        && !verify_reload
        && std::env::var_os("WRITERS_IDE_VERIFY_CLOSE_CANCEL").as_deref() == Some("1".as_ref());
    let auto_cancel = close_cancel
        && std::env::var_os("WRITERS_IDE_VERIFY_CLOSE_CANCEL_AUTOMATE").as_deref()
            == Some("1".as_ref());
    let discard = verify
        && !verify_reload
        && !close_cancel
        && std::env::var_os("WRITERS_IDE_VERIFY_DISCARD").as_deref() == Some("1".as_ref());
    let auto_discard = discard
        && std::env::var_os("WRITERS_IDE_VERIFY_DISCARD_AUTOMATE").as_deref() == Some("1".as_ref());
    let slow_status = verify
        && !verify_reload
        && !close_cancel
        && !discard
        && std::env::var_os("WRITERS_IDE_VERIFY_SLOW_STATUS").as_deref() == Some("1".as_ref());
    let failed_status = verify
        && !verify_reload
        && !close_cancel
        && !discard
        && !slow_status
        && std::env::var_os("WRITERS_IDE_VERIFY_FAILED_STATUS").as_deref() == Some("1".as_ref());
    let show_failure = verify
        && !verify_reload
        && !close_cancel
        && !discard
        && std::env::var_os("WRITERS_IDE_VERIFY_STATUS_SHOW_FAILURE").as_deref()
            == Some("1".as_ref());
    let creation_failure = verify
        && !verify_reload
        && !close_cancel
        && !discard
        && std::env::var_os("WRITERS_IDE_VERIFY_STATUS_CREATION_FAILURE").as_deref()
            == Some("1".as_ref());
    let uncertain_creation = verify
        && !verify_reload
        && !close_cancel
        && !discard
        && std::env::var_os("WRITERS_IDE_VERIFY_STATUS_UNCERTAIN_CREATION").as_deref()
            == Some("1".as_ref());
    let retire_uncertain_creation = verify
        && !verify_reload
        && !close_cancel
        && !discard
        && std::env::var_os("WRITERS_IDE_VERIFY_STATUS_UNCERTAIN_RETIREMENT").as_deref()
            == Some("1".as_ref());
    let constructor_error = verify
        && !verify_reload
        && !close_cancel
        && !discard
        && std::env::var_os("WRITERS_IDE_VERIFY_STATUS_CONSTRUCTOR_ERROR").as_deref()
            == Some("1".as_ref());
    let status_check = if slow_status {
        Some(StatusCheck::Slow)
    } else if failed_status {
        Some(StatusCheck::InjectedFailure)
    } else if show_failure {
        Some(StatusCheck::InjectedShowFailure)
    } else if creation_failure {
        Some(StatusCheck::InjectedCreationFailure)
    } else if uncertain_creation {
        Some(StatusCheck::InjectedUncertainCreation)
    } else if retire_uncertain_creation {
        Some(StatusCheck::RetireUncertainCreation)
    } else if constructor_error {
        Some(StatusCheck::InjectedConstructorError)
    } else {
        None
    };
    let exit = verify
        && !verify_reload
        && !close_cancel
        && !discard
        && (status_check.is_some()
            || std::env::var_os("WRITERS_IDE_VERIFY_NATIVE_EXIT").as_deref() == Some("1".as_ref()));
    let accepted = verify
        && !verify_reload
        && !close_cancel
        && !discard
        && (exit
            || std::env::var_os("WRITERS_IDE_VERIFY_ACCEPTED_CLOSE").as_deref()
                == Some("1".as_ref()));
    let auto_accepted = accepted
        && (exit
            || std::env::var_os("WRITERS_IDE_VERIFY_ACCEPTED_CLOSE_AUTOMATE").as_deref()
                == Some("1".as_ref()));
    let close_verification = if accepted {
        CloseVerification::Accepted
    } else if discard {
        CloseVerification::Discard
    } else if close_cancel {
        CloseVerification::Cancel
    } else {
        CloseVerification::Off
    };
    app.manage(Mutex::new(Startup {
        evidence: Evidence::new(deadline),
        verify,
        reload: if verify_reload {
            ReloadCheck::WaitingForEditor
        } else {
            ReloadCheck::Off
        },
        verify_revoked_binding,
        original_read: None,
        diagnostics: 0,
        close_diagnostics: 0,
        close_frontend_seen: 0,
        close_frontend_samples: 0,
        view: None,
        core,
        binding,
        shown: false,
        close_verification,
        close_observed: None,
        close_repeated: false,
        hidden_close: None,
        status_check,
        deadline,
        exit_verification: exit.then(ExitVerification::default),
        status: None,
    }));
    let timeout = app.handle().clone();
    let work = admit_work(&timeout)?;
    glib::timeout_add_local_once(STARTUP_TIMEOUT, move || {
        let _work = work;
        let mut state = locked(&timeout);
        if !state.shown {
            state.diagnose(Diagnostic::ReadinessDeadline);
            state.revoke();
            eprintln!("session-close-safety: managed workspace did not reach startup readiness");
        }
    });
    if verify {
        // Best effort only. The readiness timeout never waits for WebKit's callback.
        let snapshot = app.handle().clone();
        let delay = (deadline - FRONTEND_SNAPSHOT_LEAD).saturating_duration_since(Instant::now());
        let work = admit_work(&snapshot)?;
        glib::timeout_add_local_once(delay, move || {
            let _work = work;
            snapshot_frontend(&snapshot);
        });
    }
    let navigation = app.handle().clone();
    let popup = app.handle().clone();
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(BOOTSTRAP.into()))
        .title("writers-ide")
        .inner_size(1200.0, 800.0)
        .visible(false)
        .devtools(false)
        .initialization_script(
            "Object.defineProperty(globalThis, '__writersIdeManagedStartup', { value: true });",
        )
        .initialization_script(match close_verification {
            CloseVerification::Cancel => {
                "Object.defineProperty(globalThis, '__writersIdeVerifyCloseCancel', { value: true });"
            }
            CloseVerification::Discard => {
                "Object.defineProperty(globalThis, '__writersIdeVerifyDiscard', { value: true });"
            }
            CloseVerification::Accepted => {
                "Object.defineProperty(globalThis, '__writersIdeVerifyAcceptedClose', { value: true });"
            }
            CloseVerification::Off => "",
        })
        .on_navigation(move |url| {
            if url.as_str() == BOOTSTRAP_URL && !locked(&navigation).evidence.requested() {
                return true;
            }
            revoke(&navigation);
            false
        })
        .on_new_window(move |_, _| {
            revoke(&popup);
            NewWindowResponse::Deny
        })
        .on_page_load(move |window, payload| {
            let app = window.app_handle();
            let exact = payload.url().as_str() == BOOTSTRAP_URL;
            let finished = {
                let mut state = locked(app);
                if state.evidence.requested() {
                    // Direct GTK load signals own all evidence after bootstrap.
                    return;
                }
                let now = Instant::now();
                match payload.event() {
                    PageLoadEvent::Started => {
                        state.evidence.record(Step::BootstrapCommitted, exact, now);
                        false
                    }
                    PageLoadEvent::Finished => {
                        state.evidence.record(Step::BootstrapFinished, exact, now)
                    }
                }
            };
            if finished {
                let Ok(work) = admit_work(app) else {
                    return;
                };
                let handle = app.clone();
                if window
                    .with_webview(move |platform| {
                        glib::idle_add_local_once(move || {
                            let _work = work;
                            install_and_request(handle, platform.inner())
                        });
                    })
                    .is_err()
                {
                    revoke(app);
                }
            }
        })
        .build()?;
    if close_verification != CloseVerification::Off {
        let handle = app.handle().clone();
        let binding = locked(&handle).binding.clone();
        window.on_window_event(move |event| {
            if matches!(event, WindowEvent::Destroyed) {
                let mut state = locked(&handle);
                if workspace_destroyed(&mut state, &binding).is_err() {
                    state.revoke();
                }
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                let started = Instant::now();
                api.prevent_close();
                let Ok(work) = admit_work(&handle) else {
                    return;
                };
                let repeated = {
                    let mut state = locked(&handle);
                    retain_close(&mut state, started).unwrap_or_else(|()| {
                        state.revoke();
                        false
                    })
                };
                if repeated && (auto_cancel || auto_discard || auto_accepted) {
                    let app = handle.clone();
                    glib::idle_add_local_once(move || {
                        let _work = work;
                        verify_close_decision(app, discard, accepted)
                    });
                }
            }
        });
    }
    Ok(())
}

pub(super) fn run(context: Context<Wry>) {
    tauri::Builder::default()
        .setup(setup)
        .invoke_handler(tauri::generate_handler![
            session_startup_workspace,
            session_close_workspace,
            session_close_status
        ])
        .build(context)
        .expect("session-close-safety startup failed")
        .run(observe_exit);
}
