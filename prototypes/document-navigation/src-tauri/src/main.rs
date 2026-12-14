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

const CASE: &str = "same-url-reload";
const LABEL: &str = "document-navigation-probe";
const ENTRY: &str = "probe.html";
const TIMEOUT: Duration = Duration::from_secs(10);
const OBSERVATION: Duration = Duration::from_secs(1);
const URL: &str = if cfg!(target_os = "windows") {
    "http://tauri.localhost/probe.html"
} else {
    "tauri://localhost/probe.html"
};

type Observations = Arc<Mutex<Evidence>>;

struct Probe {
    evidence: Observations,
    deadline: Instant,
}

fn report(evidence: &Evidence, failure: Option<&str>) -> ! {
    let trace = evidence.trace();
    let (load_starts, load_finishes) = evidence.load_counts();
    let veto = trace.contains(&Event::SameUrlVeto);
    let verdict = failure.map_or_else(|| evidence.verdict(), Err);
    let survived = verdict.is_ok();
    println!(
        "case={CASE} same_url_veto_observed={veto} original_ephemeral_memory_survived={survived} load_starts={load_starts} load_finishes={load_finishes} order={trace:?} verdict={verdict:?}"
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
        webview.label() == LABEL && webview.url().is_ok_and(|url| url.as_str() == URL);
    let accepted = {
        let mut evidence = probe.evidence.lock().expect("evidence lock");
        if !exact_caller {
            evidence.fail("unexpected caller");
            return Err("unexpected caller");
        }
        match stage {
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
        thread::spawn(move || {
            thread::sleep(OBSERVATION);
            // Keep collecting evidence until the event loop delivers the verdict,
            // no sooner than OBSERVATION after the matching marker report.
            let _ = app.run_on_main_thread(move || {
                let state = evidence.lock().expect("evidence lock");
                let expired = (Instant::now() >= deadline).then_some("native deadline exceeded");
                report(&state, expired);
            });
        });
    }
    Ok(())
}

fn build_window(app: &mut tauri::App, evidence: Observations) -> tauri::Result<()> {
    let navigation = Arc::clone(&evidence);
    let load = Arc::clone(&evidence);
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(ENTRY.into()))
        .visible(false)
        .devtools(false)
        .incognito(true)
        .on_navigation(move |url| {
            let mut state = navigation.lock().expect("evidence lock");
            state.navigation(url.as_str() == URL)
        })
        .on_page_load(move |_, payload| {
            let mut state = load.lock().expect("evidence lock");
            let started = matches!(payload.event(), tauri::webview::PageLoadEvent::Started);
            state.load(payload.url().as_str() == URL, started);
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
    if !std::env::args_os().skip(1).eq(["--case=same-url-reload"]) {
        eprintln!("usage: document-navigation-probe --case={CASE}");
        process::exit(2);
    }

    let evidence = Arc::new(Mutex::new(Evidence::new(cfg!(target_os = "windows"))));
    let deadline = Instant::now() + TIMEOUT;
    let watchdog = Arc::clone(&evidence);
    thread::spawn(move || {
        thread::sleep(deadline.saturating_duration_since(Instant::now()));
        if let Ok(state) = watchdog.try_lock() {
            let failure = state
                .verdict()
                .err()
                .filter(|reason| *reason != "incomplete evidence");
            report(&state, failure.or(Some("native deadline exceeded")));
        }
        eprintln!("case={CASE} FAIL: native deadline exceeded; evidence unavailable");
        process::exit(1);
    });

    let setup = Arc::clone(&evidence);
    let app = tauri::Builder::default()
        .manage(Probe {
            evidence: Arc::clone(&evidence),
            deadline,
        })
        .invoke_handler(tauri::generate_handler![observe_document])
        .setup(move |app| Ok(build_window(app, setup)?))
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(error) => {
            eprintln!("case={CASE} FAIL: native setup: {error}");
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
                &exit.lock().expect("evidence lock"),
                Some("unexpected native exit"),
            );
        }
    });
    process::exit(1);
}
