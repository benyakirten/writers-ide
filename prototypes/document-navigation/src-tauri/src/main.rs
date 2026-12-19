mod enrollment;
mod evidence;
mod linux_policy;

use evidence::{ContinuityAction, Event, Evidence};
use std::{
    process,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tauri::{
    webview::NewWindowResponse, Manager, RunEvent, Webview, WebviewUrl, WebviewWindowBuilder,
};

const CHILD_FRAME: &str = "child-frame";
const CHILD_ENTRY: &str = "probe-child-frame.html";
const CHILD_DESTINATION: &str = "probe-child-frame-destination.html";
const CHILD_FRAME_CSP: &str = "child-frame-csp";
const CSP_ENTRY: &str = "probe-child-frame-csp.html";
const CSP_DESTINATION: &str = "probe-child-frame-csp-destination.html";
const POPUP_DENIAL: &str = "popup-denial";
const POPUP_DENIAL_CLICK: &str = "popup-denial-click";
const POPUP_CLICK_ENTRY: &str = "probe-popup-denial-click.html";
const POPUP_CLICK_TITLE: &str = "Document Navigation Trusted Popup Probe";
const POPUP_ENTRY: &str = "probe-popup-denial.html";
const POPUP_DESTINATION: &str = "probe-popup-destination.html";
const CONTINUITY_ORIGINAL: &str = "continuity-original";
const CONTINUITY_REPLACEMENT: &str = "continuity-replacement";
const CONTINUITY_ENTRY: &str = "probe-continuity.html";
const CONTINUITY_DESTINATION: &str = "probe-continuity-destination.html";
const LABEL: &str = "document-navigation-probe";
const TIMEOUT: Duration = Duration::from_secs(10);
const OBSERVATION: Duration = Duration::from_secs(1);
const ORIGIN: &str = if cfg!(target_os = "windows") {
    "http://tauri.localhost"
} else {
    "tauri://localhost"
};

#[derive(Clone, Copy)]
struct Case {
    name: &'static str,
    entry: &'static str,
    destination: Option<&'static str>,
}

impl Case {
    fn select(mut args: impl Iterator<Item = impl AsRef<std::ffi::OsStr>>) -> Option<Self> {
        let selector = args.next()?;
        if args.next().is_some() {
            return None;
        }
        match selector.as_ref().to_str()? {
            "--case=same-url-reload" => Some(Self {
                name: "same-url-reload",
                entry: "probe.html",
                destination: None,
            }),
            "--case=same-url-replace" => Some(Self {
                name: "same-url-replace",
                entry: "probe-replace.html",
                destination: None,
            }),
            "--case=initial-redirect" => Some(Self {
                name: "initial-redirect",
                entry: "probe-redirect.html",
                destination: Some("probe-redirect-destination.html"),
            }),
            "--case=child-frame" => Some(Self {
                name: CHILD_FRAME,
                entry: CHILD_ENTRY,
                destination: Some(CHILD_DESTINATION),
            }),
            "--case=child-frame-csp" => Some(Self {
                name: CHILD_FRAME_CSP,
                entry: CSP_ENTRY,
                destination: Some(CSP_DESTINATION),
            }),
            "--case=popup-denial" => Some(Self {
                name: POPUP_DENIAL,
                entry: POPUP_ENTRY,
                destination: Some(POPUP_DESTINATION),
            }),
            "--case=popup-denial-click" => Some(Self {
                name: POPUP_DENIAL_CLICK,
                entry: POPUP_CLICK_ENTRY,
                destination: Some(POPUP_DESTINATION),
            }),
            "--case=continuity-original" => Some(Self {
                name: CONTINUITY_ORIGINAL,
                entry: CONTINUITY_ENTRY,
                destination: None,
            }),
            "--case=continuity-replacement" => Some(Self {
                name: CONTINUITY_REPLACEMENT,
                entry: CONTINUITY_ENTRY,
                destination: Some(CONTINUITY_DESTINATION),
            }),
            selector => enrollment::Mode::select(selector),
        }
    }

    fn is_continuity(self) -> bool {
        matches!(self.name, CONTINUITY_ORIGINAL | CONTINUITY_REPLACEMENT)
    }

    fn is_popup(self) -> bool {
        matches!(self.name, POPUP_DENIAL | POPUP_DENIAL_CLICK)
    }

    fn destination_url(self) -> Option<String> {
        self.destination.map(|path| format!("{ORIGIN}/{path}"))
    }

    fn url(self) -> String {
        format!("{ORIGIN}/{}", self.entry)
    }
}

type Observations = Arc<Mutex<Evidence>>;

struct Probe {
    case: Case,
    url: String,
    evidence: Observations,
    deadline: Instant,
}

fn report(case: &str, evidence: &Evidence, failure: Option<&str>) -> ! {
    let trace = evidence.trace();
    let (load_starts, load_finishes) = evidence.load_counts();
    if matches!(case, CONTINUITY_ORIGINAL | CONTINUITY_REPLACEMENT) {
        let verdict = failure.map_or_else(|| evidence.verdict(), Err);
        let accepted = trace.contains(&Event::ChallengeAccepted);
        let refused = trace.contains(&Event::ChallengeRefused);
        println!("case={case} challenge_accepted={accepted} challenge_refused={refused} load_starts={load_starts} load_finishes={load_finishes} order={trace:?} verdict={verdict:?}");
        process::exit(if verdict.is_ok() { 0 } else { 1 });
    }
    let blocker = if case == POPUP_DENIAL_CLICK {
        format!(
            "popup_denial_observed={} trusted_click_reported={}",
            trace.contains(&Event::PopupDenied),
            trace.contains(&Event::TrustedClickReported)
        )
    } else if case == POPUP_DENIAL {
        format!(
            "popup_denial_observed={}",
            trace.contains(&Event::PopupDenied)
        )
    } else if case == CHILD_FRAME_CSP {
        format!(
            "frame_src_enforcement_observed={}",
            trace.contains(&Event::FrameSrcEnforced)
        )
    } else if case == CHILD_FRAME {
        format!(
            "child_frame_veto_observed={}",
            trace.contains(&Event::ChildFrameVeto)
        )
    } else if case == "initial-redirect" {
        format!(
            "redirect_veto_observed={}",
            trace.contains(&Event::RedirectVeto)
        )
    } else {
        format!(
            "same_url_veto_observed={}",
            trace.contains(&Event::SameUrlVeto)
        )
    };
    let verdict = failure.map_or_else(|| evidence.verdict(), Err);
    let survived = verdict.is_ok();
    println!(
        "case={case} {blocker} original_ephemeral_memory_survived={survived} load_starts={load_starts} load_finishes={load_finishes} order={trace:?} verdict={verdict:?}"
    );
    process::exit(if survived { 0 } else { 1 });
}

#[tauri::command]
fn observe_document(webview: Webview, stage: &str, marker: String) -> Result<(), &'static str> {
    #[cfg(target_os = "linux")]
    if let Some(probe) = webview.try_state::<linux_policy::StatusProbe>() {
        return probe.observe(&webview, stage, &marker);
    }
    if let Some(probe) = webview.try_state::<Arc<enrollment::Probe>>() {
        return probe.observe(&webview, stage, marker);
    }
    let probe = webview.state::<Probe>();
    if probe.case.is_continuity() {
        return observe_continuity(webview.clone(), &probe, stage, marker);
    }
    let exact_caller =
        webview.label() == LABEL && webview.url().is_ok_and(|url| url.as_str() == probe.url);
    let accepted = {
        let mut evidence = probe.evidence.lock().expect("evidence lock");
        if !exact_caller {
            evidence.fail("unexpected caller");
            return Err("unexpected caller");
        }
        match stage {
            "destination-ready" => evidence.fail("unexpected destination readiness report"),
            "destination-loaded" => evidence.fail("unexpected child destination load report"),
            "frame-src-enforced" => {
                let exact_candidate = probe.case.destination_url().as_deref() == Some(&marker);
                evidence.frame_src_enforced(exact_candidate)
            }
            "arm" => evidence.arm(marker),
            "click-ready" => evidence.click_ready(&marker),
            "trusted-click" => evidence.trusted_click(&marker),
            "survived" => evidence.survive(&marker),
            "pagehide" => evidence.fail("original document reported pagehide"),
            _ => evidence.fail("unexpected document report"),
        }
    };
    if !accepted {
        return Err("document evidence rejected");
    }
    if stage == "click-ready" {
        println!("popup-denial-click: ready for X11 click");
    }
    if stage == "survived" {
        observe_until_verdict(&webview, &probe);
    }
    Ok(())
}

fn observe_until_verdict(webview: &Webview, probe: &Probe) {
    let app = webview.app_handle().clone();
    let evidence = Arc::clone(&probe.evidence);
    let deadline = probe.deadline;
    let case = probe.case.name;
    thread::spawn(move || {
        thread::sleep(OBSERVATION);
        // Keep collecting evidence until the event loop delivers the verdict.
        let _ = app.run_on_main_thread(move || {
            let state = evidence.lock().expect("evidence lock");
            let expired = (Instant::now() >= deadline).then_some("native deadline exceeded");
            report(case, &state, expired);
        });
    });
}

fn issue_challenge() -> Option<String> {
    use std::fmt::Write;

    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    let mut challenge = String::with_capacity(32);
    for byte in bytes {
        write!(&mut challenge, "{byte:02x}").ok()?;
    }
    Some(challenge)
}

fn observe_continuity(
    webview: Webview,
    probe: &Probe,
    stage: &str,
    marker: String,
) -> Result<(), &'static str> {
    let current_url = webview.url().ok();
    let current_url = current_url.as_ref().map(tauri::Url::as_str);
    let destination = probe.case.destination_url();
    let replacement_caller = current_url.is_some() && current_url == destination.as_deref();
    let action = {
        let mut state = probe.evidence.lock().expect("evidence lock");
        // Log only fixed labels: neither the report payload nor a raw URL belongs in CI logs.
        let stage_label = match stage {
            "continuity-enroll"
            | "continuity-ready"
            | "continuity-accepted"
            | "continuity-refused"
            | "pagehide" => stage,
            _ => "unknown",
        };
        let url_class = if replacement_caller {
            "replacement"
        } else if current_url == Some(&probe.url) {
            "original"
        } else if current_url.is_none() {
            "unavailable"
        } else {
            "other"
        };
        let (starts, finishes) = state.load_counts();
        eprintln!(
            "continuity report: stage={stage_label} url_class={url_class} last_event={:?} load_starts={starts} load_finishes={finishes}",
            state.trace().last()
        );
        if webview.label() != LABEL || (current_url != Some(&probe.url) && !replacement_caller) {
            state.fail("unexpected continuity caller");
            return Err("unexpected continuity caller");
        }
        state.continuity_report(stage, marker, replacement_caller, issue_challenge)?
    };
    let result = match action {
        ContinuityAction::AcknowledgeEnrollment => Ok(()),
        ContinuityAction::Deliver(script) => webview.eval(script),
        ContinuityAction::Observe => {
            observe_until_verdict(&webview, probe);
            Ok(())
        }
    };
    if result.is_err() {
        probe
            .evidence
            .lock()
            .expect("evidence lock")
            .fail("continuity action failed");
        return Err("continuity action failed");
    }
    Ok(())
}

fn inspect_child_asset(
    case: Case,
    uri: &tauri::http::Uri,
    headers: &mut tauri::http::HeaderMap,
) -> Result<(), &'static str> {
    use tauri::http::header::{HeaderValue, CONTENT_SECURITY_POLICY};

    // Wry reverses Windows' HTTP origin mapping before calling the asset handler.
    if !matches!(case.name, CHILD_FRAME | CHILD_FRAME_CSP)
        || uri.scheme_str() != Some("tauri")
        || uri.authority().map(|authority| authority.as_str()) != Some("localhost")
    {
        return Ok(());
    }
    let path = uri.path_and_query().map(|path| path.as_str());
    let destination = case.destination.map(|path| format!("/{path}"));
    if path == destination.as_deref() {
        return Err("unexpected child destination asset response");
    }
    let entry = format!("/{}", case.entry);
    if path != Some(entry.as_str()) {
        return Ok(());
    }

    let mut policies = headers.get_all(CONTENT_SECURITY_POLICY).iter();
    let policy = policies.next().ok_or("missing child entry CSP")?;
    if policies.next().is_some() {
        return Err("multiple child entry CSP headers");
    }
    let policy = policy.to_str().map_err(|_| "invalid child entry CSP")?;
    let mut frame_sources = policy
        .split(';')
        .filter(|directive| directive.split_ascii_whitespace().next() == Some("frame-src"));
    let frame_source = frame_sources
        .next()
        .ok_or("missing child entry frame-src")?;
    if frame_source.trim() != "frame-src 'none'" || frame_sources.next().is_some() {
        return Err("unexpected child entry frame-src");
    }
    if case.name == CHILD_FRAME_CSP {
        return Ok(());
    }
    let directives: Vec<_> = policy
        .split(';')
        .map(|directive| {
            if directive == frame_source {
                " frame-src 'self'"
            } else {
                directive
            }
        })
        .collect();
    let adjusted = directives.join(";");
    let adjusted = HeaderValue::from_str(adjusted.trim()).map_err(|_| "invalid child entry CSP")?;
    headers.insert(CONTENT_SECURITY_POLICY, adjusted);
    Ok(())
}

fn inspect_popup_asset(case: Case, uri: &tauri::http::Uri) -> Result<(), &'static str> {
    // The asset hook sees the custom protocol URI on Windows as well.
    if case.is_popup()
        && uri.scheme_str() == Some("tauri")
        && uri.authority().map(|authority| authority.as_str()) == Some("localhost")
        && uri.path() == format!("/{POPUP_DESTINATION}")
    {
        return Err("unexpected popup destination asset response");
    }
    Ok(())
}

fn build_window(app: &mut tauri::App, case: Case, evidence: Observations) -> tauri::Result<()> {
    let navigation = Arc::clone(&evidence);
    let load = Arc::clone(&evidence);
    let asset = Arc::clone(&evidence);
    let load_url = case.url();
    let navigation_url = load_url.clone();
    let destination_url = case.destination_url();
    let load_destination = destination_url.clone();
    let popup_url = if case.is_popup() {
        destination_url.clone()
    } else {
        None
    };
    let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(case.entry.into()))
        .visible(case.name == POPUP_DENIAL_CLICK);
    let builder = if case.name == POPUP_DENIAL_CLICK {
        builder
            .title(POPUP_CLICK_TITLE)
            .decorations(false)
            .resizable(false)
            .inner_size(360.0, 160.0)
    } else {
        builder
    };
    builder
        .devtools(false)
        .incognito(true)
        .on_web_resource_request(move |request, response| {
            let inspected = inspect_popup_asset(case, request.uri())
                .and_then(|()| inspect_child_asset(case, request.uri(), response.headers_mut()));
            if let Err(reason) = inspected {
                asset.lock().expect("evidence lock").fail(reason);
            }
        })
        .on_navigation(move |url| {
            let mut state = navigation.lock().expect("evidence lock");
            if Some(url.as_str()) == destination_url.as_deref() {
                return match case.name {
                    CHILD_FRAME | CHILD_FRAME_CSP => state.child_destination(),
                    POPUP_DENIAL | POPUP_DENIAL_CLICK => {
                        state.fail("unexpected popup destination navigation")
                    }
                    CONTINUITY_REPLACEMENT => state.replacement_navigation(),
                    _ => state.redirect_destination(),
                };
            }
            state.navigation(url.as_str() == navigation_url)
        })
        .on_page_load(move |webview, payload| {
            let started = matches!(payload.event(), tauri::webview::PageLoadEvent::Started);
            let url = payload.url().as_str();
            let accepted = {
                let mut state = load.lock().expect("evidence lock");
                if case.name == CONTINUITY_REPLACEMENT && Some(url) == load_destination.as_deref() {
                    state.replacement_load(started)
                } else {
                    state.load(url == load_url, started)
                }
            };
            if case.is_continuity() && accepted && !started {
                let role = if url == load_url {
                    "original"
                } else {
                    "replacement"
                };
                let replace_after_enrollment =
                    role == "original" && case.name == CONTINUITY_REPLACEMENT;
                let script = format!(
                    "window.continuityProbe.announce('{role}', {replace_after_enrollment})"
                );
                if webview.eval(script).is_err() {
                    load.lock()
                        .expect("evidence lock")
                        .fail("continuity readiness dispatch failed");
                }
            }
        })
        .on_new_window(move |url, _| {
            let exact_candidate = Some(url.as_str()) == popup_url.as_deref();
            evidence
                .lock()
                .expect("evidence lock")
                .popup_requested(exact_candidate);
            NewWindowResponse::Deny
        })
        .build()?;
    Ok(())
}

fn main() {
    if let Some(case) = linux_policy::selected(std::env::args_os().skip(1)) {
        linux_policy::run(case);
    }
    let Some(case) = Case::select(std::env::args_os().skip(1)) else {
        eprintln!(
            "usage: document-navigation-probe --case=same-url-reload|--case=same-url-replace|--case=initial-redirect|--case=child-frame|--case=child-frame-csp|--case=popup-denial|--case=popup-denial-click|--case=continuity-original|--case=continuity-replacement|--case=enrollment-startup|--case=enrollment-early|--case=enrollment-duplicate|--case=enrollment-replacement|--case=linux-policy-installation|--case=linux-policy-installation-denial|--case=linux-status-readiness"
        );
        process::exit(2);
    };
    if let Some(mode) = enrollment::Mode::for_case(case) {
        enrollment::run(case, mode);
    }
    let name = case.name;

    let state = match name {
        CHILD_FRAME => Evidence::child_frame(),
        CHILD_FRAME_CSP => Evidence::child_frame_csp(),
        POPUP_DENIAL => Evidence::popup_denial(),
        POPUP_DENIAL_CLICK => Evidence::popup_denial_click(),
        CONTINUITY_ORIGINAL | CONTINUITY_REPLACEMENT => {
            Evidence::continuity(name == CONTINUITY_REPLACEMENT)
        }
        "initial-redirect" => Evidence::initial_redirect(cfg!(target_os = "windows")),
        _ => Evidence::new(cfg!(target_os = "windows")),
    };
    let evidence = Arc::new(Mutex::new(state));
    let deadline = Instant::now() + TIMEOUT;
    let watchdog = Arc::clone(&evidence);
    thread::spawn(move || {
        thread::sleep(deadline.saturating_duration_since(Instant::now()));
        if let Ok(state) = watchdog.try_lock() {
            let failure = state
                .verdict()
                .err()
                .filter(|reason| *reason != "incomplete evidence");
            report(name, &state, failure.or(Some("native deadline exceeded")));
        }
        eprintln!("case={name} FAIL: native deadline exceeded; evidence unavailable");
        process::exit(1);
    });

    let setup = Arc::clone(&evidence);
    let app = tauri::Builder::default()
        .manage(Probe {
            case,
            url: case.url(),
            evidence: Arc::clone(&evidence),
            deadline,
        })
        .invoke_handler(tauri::generate_handler![observe_document])
        .setup(move |app| Ok(build_window(app, case, setup)?))
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(error) => {
            eprintln!("case={name} FAIL: native setup: {error}");
            process::exit(1);
        }
    };
    let exit = Arc::clone(&evidence);
    app.run(move |_, event| {
        let unexpected_exit = match event {
            RunEvent::ExitRequested { .. } | RunEvent::Exit => true,
            RunEvent::WindowEvent { label, event, .. } if label == LABEL => matches!(
                event,
                tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
            ),
            _ => false,
        };
        if unexpected_exit {
            report(
                name,
                &exit.lock().expect("evidence lock"),
                Some("unexpected native exit"),
            );
        }
    });
    process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuity_selectors_bind_only_the_fixed_embedded_documents() {
        let original = Case::select(["--case=continuity-original"].into_iter()).unwrap();
        let replacement = Case::select(["--case=continuity-replacement"].into_iter()).unwrap();
        assert!(original.is_continuity() && replacement.is_continuity());
        assert_eq!(original.url(), format!("{ORIGIN}/probe-continuity.html"));
        assert_eq!(replacement.url(), original.url());
        assert_eq!(original.destination_url(), None);
        assert_eq!(
            replacement.destination_url(),
            Some(format!("{ORIGIN}/probe-continuity-destination.html"))
        );
        assert!(Case::select(["--case=continuity-replacement?other"].into_iter()).is_none());
        assert!(Case::select(["--case=continuity-original", "extra"].into_iter()).is_none());
    }

    #[test]
    fn popup_selector_binds_fixed_source_and_destination() {
        let case = Case::select(["--case=popup-denial"].into_iter()).unwrap();
        assert_eq!(case.name, "popup-denial");
        assert_eq!(case.url(), format!("{ORIGIN}/probe-popup-denial.html"));
        assert_eq!(
            case.destination_url(),
            Some(format!("{ORIGIN}/probe-popup-destination.html"))
        );
        assert!(Case::select(["--case=popup-denial?other"].into_iter()).is_none());
        assert!(Case::select(["--case=popup-denial", "extra"].into_iter()).is_none());
    }

    #[test]
    fn popup_destination_asset_is_negative_only_in_popup_case() {
        let popup = Case::select(["--case=popup-denial"].into_iter()).unwrap();
        let click = Case::select(["--case=popup-denial-click"].into_iter()).unwrap();
        assert_eq!(click.destination_url(), popup.destination_url());
        let child = Case::select(["--case=child-frame"].into_iter()).unwrap();
        for target in [
            "tauri://localhost/probe-popup-destination.html",
            "tauri://localhost/probe-popup-destination.html?other",
        ] {
            let uri = target.parse().unwrap();
            assert_eq!(
                inspect_popup_asset(popup, &uri),
                Err("unexpected popup destination asset response")
            );
            assert_eq!(
                inspect_popup_asset(click, &uri),
                inspect_popup_asset(popup, &uri)
            );
            assert_eq!(inspect_popup_asset(child, &uri), Ok(()));
        }
        for target in [
            "tauri://localhost/probe-popup-denial.html",
            "tauri://other/probe-popup-destination.html",
        ] {
            let uri = target.parse().unwrap();
            assert_eq!(inspect_popup_asset(popup, &uri), Ok(()));
        }
    }

    #[test]
    fn selectors_bind_distinct_fixed_entries() {
        for (selector, name, path) in [
            ("--case=same-url-reload", "same-url-reload", "probe.html"),
            (
                "--case=popup-denial-click",
                POPUP_DENIAL_CLICK,
                POPUP_CLICK_ENTRY,
            ),
            (
                "--case=same-url-replace",
                "same-url-replace",
                "probe-replace.html",
            ),
        ] {
            let case = Case::select([selector].into_iter()).unwrap();
            assert_eq!(case.name, name);
            assert_eq!(case.entry, path);
            assert_eq!(case.url(), format!("{ORIGIN}/{path}"));
        }
    }

    #[test]
    fn redirect_selector_binds_fixed_source_and_destination() {
        let case = Case::select(["--case=initial-redirect"].into_iter()).unwrap();
        assert_eq!(case.name, "initial-redirect");
        assert_eq!(case.url(), format!("{ORIGIN}/probe-redirect.html"));
        assert_eq!(
            case.destination_url(),
            Some(format!("{ORIGIN}/probe-redirect-destination.html"))
        );
    }

    #[test]
    fn child_selector_binds_fixed_source_and_destination() {
        let case = Case::select(["--case=child-frame"].into_iter()).unwrap();
        assert_eq!(case.name, CHILD_FRAME);
        assert_eq!(case.url(), format!("{ORIGIN}/probe-child-frame.html"));
        assert_eq!(
            case.destination_url(),
            Some(format!("{ORIGIN}/probe-child-frame-destination.html"))
        );
    }

    #[test]
    fn only_exact_child_entry_in_child_mode_gets_same_origin_frames() {
        use tauri::http::header::CONTENT_SECURITY_POLICY;
        let config: tauri::Context<tauri::Wry> = tauri::generate_context!();
        let Some(tauri::utils::config::Csp::Policy(policy)) = &config.config().app.security.csp
        else {
            panic!("expected probe CSP");
        };
        assert!(policy.contains("frame-src 'none'"));
        for (selector, uri, expected) in [
            (
                "--case=child-frame",
                "tauri://localhost/probe-child-frame.html",
                Ok(true),
            ),
            (
                "--case=child-frame",
                "tauri://localhost/probe-child-frame.html?other",
                Ok(false),
            ),
            (
                "--case=child-frame",
                "tauri://localhost:80/probe-child-frame.html",
                Ok(false),
            ),
            (
                "--case=child-frame",
                "tauri://localhost/probe.html",
                Ok(false),
            ),
            (
                "--case=child-frame",
                "tauri://localhost/probe-child-frame-destination.html",
                Err("unexpected child destination asset response"),
            ),
            (
                "--case=same-url-reload",
                "tauri://localhost/probe-child-frame.html",
                Ok(false),
            ),
            (
                "--case=same-url-replace",
                "tauri://localhost/probe-child-frame.html",
                Ok(false),
            ),
            (
                "--case=initial-redirect",
                "tauri://localhost/probe-child-frame.html",
                Ok(false),
            ),
        ] {
            let case = Case::select([selector].into_iter()).unwrap();
            let mut headers = tauri::http::HeaderMap::new();
            headers.insert(CONTENT_SECURITY_POLICY, policy.parse().unwrap());
            let result = inspect_child_asset(case, &uri.parse().unwrap(), &mut headers);
            assert_eq!(result, expected.map(|_| ()));
            let expected_policy = if expected == Ok(true) {
                policy.replace("frame-src 'none'", "frame-src 'self'")
            } else {
                policy.clone()
            };
            assert_eq!(headers[CONTENT_SECURITY_POLICY], expected_policy);
        }
    }

    #[test]
    fn csp_case_checks_its_exact_assets_without_replacing_the_policy() {
        use tauri::http::header::CONTENT_SECURITY_POLICY;
        let case = Case::select(["--case=child-frame-csp"].into_iter()).unwrap();
        assert_eq!(case.name, CHILD_FRAME_CSP);
        assert_eq!(case.url(), format!("{ORIGIN}/probe-child-frame-csp.html"));
        assert_eq!(
            case.destination_url(),
            Some(format!("{ORIGIN}/probe-child-frame-csp-destination.html"))
        );
        let config: tauri::Context<tauri::Wry> = tauri::generate_context!();
        let Some(tauri::utils::config::Csp::Policy(policy)) = &config.config().app.security.csp
        else {
            panic!("expected probe CSP");
        };
        for (asset, expected) in [
            (CSP_ENTRY, Ok(())),
            (CHILD_ENTRY, Ok(())),
            (
                CSP_DESTINATION,
                Err("unexpected child destination asset response"),
            ),
        ] {
            let uri = format!("tauri://localhost/{asset}").parse().unwrap();
            let mut headers = tauri::http::HeaderMap::new();
            headers.insert(CONTENT_SECURITY_POLICY, policy.parse().unwrap());
            let original = headers.clone();
            assert_eq!(inspect_child_asset(case, &uri, &mut headers), expected);
            assert_eq!(headers, original);
        }
        let uri = "tauri://localhost/probe-child-frame-csp.html"
            .parse()
            .unwrap();
        for policy in [
            None,
            Some("frame-src 'self'"),
            Some("frame-src 'none'; frame-src 'self'"),
        ] {
            let mut headers = tauri::http::HeaderMap::new();
            if let Some(policy) = policy {
                headers.insert(CONTENT_SECURITY_POLICY, policy.parse().unwrap());
            }
            assert!(inspect_child_asset(case, &uri, &mut headers).is_err());
        }
    }

    #[test]
    fn malformed_child_csp_is_not_replaced() {
        use tauri::http::header::CONTENT_SECURITY_POLICY;
        let case = Case::select(["--case=child-frame"].into_iter()).unwrap();
        let uri = "tauri://localhost/probe-child-frame.html".parse().unwrap();
        for policies in [
            vec![],
            vec!["default-src 'none'"],
            vec!["frame-src 'none'; frame-src 'self'"],
            vec!["frame-src 'none'", "frame-src 'none'"],
        ] {
            let mut headers = tauri::http::HeaderMap::new();
            for policy in policies {
                headers.append(CONTENT_SECURITY_POLICY, policy.parse().unwrap());
            }
            let original = headers.clone();
            assert!(inspect_child_asset(case, &uri, &mut headers).is_err());
            assert_eq!(headers, original);
        }
    }

    #[test]
    fn missing_unknown_or_extra_selectors_are_rejected() {
        let invalid: &[&[&str]] = &[
            &[],
            &["--case=unknown"],
            &["--case", "same-url-replace"],
            &["--case=same-url-replace", "--case=same-url-reload"],
            &["--case=same-url-reload", "extra"],
            &["--case=initial-redirect", "probe-redirect-destination.html"],
            &["--case=initial-redirect?target=other"],
            &["--case=child-frame?target=other"],
            &["--case=child-frame-csp?target=other"],
            &[
                "--case=child-frame-csp",
                "probe-child-frame-csp-destination.html",
            ],
            &["--case=child-frame", "probe-child-frame-destination.html"],
        ];
        for args in invalid {
            assert!(Case::select(args.iter().copied()).is_none());
        }
    }
}
