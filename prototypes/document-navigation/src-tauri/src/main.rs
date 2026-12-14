mod evidence;

use evidence::{Event, Evidence};
use std::{
    process,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tauri::{
    webview::NewWindowResponse, Manager, RunEvent, Webview, WebviewUrl, WebviewWindowBuilder,
};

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
            _ => None,
        }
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
    let veto = if case == "initial-redirect" {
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
        "case={case} {veto} original_ephemeral_memory_survived={survived} load_starts={load_starts} load_finishes={load_finishes} order={trace:?} verdict={verdict:?}"
    );
    process::exit(if survived { 0 } else { 1 });
}

#[tauri::command]
fn observe_document(
    webview: Webview,
    probe: tauri::State<'_, Probe>,
    stage: &str,
    marker: String,
) -> Result<(), &'static str> {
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
            "arm" => evidence.arm(marker),
            "survived" => evidence.survive(&marker),
            "pagehide" => evidence.fail("original document reported pagehide"),
            _ => evidence.fail("unexpected document report"),
        }
    };
    if !accepted {
        return Err("document evidence rejected");
    }
    if stage == "survived" {
        let app = webview.app_handle().clone();
        let evidence = Arc::clone(&probe.evidence);
        let deadline = probe.deadline;
        let case = probe.case.name;
        thread::spawn(move || {
            thread::sleep(OBSERVATION);
            // Keep collecting evidence until the event loop delivers the verdict,
            // no sooner than OBSERVATION after the matching marker report.
            let _ = app.run_on_main_thread(move || {
                let state = evidence.lock().expect("evidence lock");
                let expired = (Instant::now() >= deadline).then_some("native deadline exceeded");
                report(case, &state, expired);
            });
        });
    }
    Ok(())
}

fn build_window(app: &mut tauri::App, case: Case, evidence: Observations) -> tauri::Result<()> {
    let navigation = Arc::clone(&evidence);
    let load = Arc::clone(&evidence);
    let load_url = case.url();
    let navigation_url = load_url.clone();
    let destination_url = case.destination_url();
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(case.entry.into()))
        .visible(false)
        .devtools(false)
        .incognito(true)
        .on_navigation(move |url| {
            let mut state = navigation.lock().expect("evidence lock");
            if Some(url.as_str()) == destination_url.as_deref() {
                return state.redirect_destination();
            }
            state.navigation(url.as_str() == navigation_url)
        })
        .on_page_load(move |_, payload| {
            let mut state = load.lock().expect("evidence lock");
            let started = matches!(payload.event(), tauri::webview::PageLoadEvent::Started);
            state.load(payload.url().as_str() == load_url, started);
        })
        .on_new_window(move |_, _| {
            evidence
                .lock()
                .expect("evidence lock")
                .fail("unexpected popup");
            NewWindowResponse::Deny
        })
        .build()?;
    Ok(())
}

fn main() {
    let Some(case) = Case::select(std::env::args_os().skip(1)) else {
        eprintln!(
            "usage: document-navigation-probe --case=same-url-reload|--case=same-url-replace|--case=initial-redirect"
        );
        process::exit(2);
    };
    let name = case.name;

    let state = if case.destination.is_some() {
        Evidence::initial_redirect(cfg!(target_os = "windows"))
    } else {
        Evidence::new(cfg!(target_os = "windows"))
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
    fn selectors_bind_distinct_fixed_entries() {
        for (selector, name, path) in [
            ("--case=same-url-reload", "same-url-reload", "probe.html"),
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
    fn missing_unknown_or_extra_selectors_are_rejected() {
        let invalid: &[&[&str]] = &[
            &[],
            &["--case=unknown"],
            &["--case", "same-url-replace"],
            &["--case=same-url-replace", "--case=same-url-reload"],
            &["--case=same-url-reload", "extra"],
            &["--case=initial-redirect", "probe-redirect-destination.html"],
            &["--case=initial-redirect?target=other"],
        ];
        for args in invalid {
            assert!(Case::select(args.iter().copied()).is_none());
        }
    }
}
