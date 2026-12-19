use super::{issue_challenge, Case, LABEL, OBSERVATION, TIMEOUT};
use std::{
    process,
    sync::{Arc, Mutex},
    thread,
    time::Instant,
};
use tauri::{
    webview::NewWindowResponse, Manager, RunEvent, Webview, WebviewUrl, WebviewWindowBuilder,
};

const SOURCE: &str = "probe-enrollment.html";
const DESTINATION: &str = "probe-enrollment-destination.html";
const BUSY: &str = "enrollment busy";
const DUPLICATE: &str = "enrollment already used";
const DISQUALIFIED: &str = "enrollment disqualified";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Startup,
    Early,
    Duplicate,
    Replacement,
}

impl Mode {
    pub(super) fn select(selector: &str) -> Option<Case> {
        let name = match selector {
            "--case=enrollment-startup" => "enrollment-startup",
            "--case=enrollment-early" => "enrollment-early",
            "--case=enrollment-duplicate" => "enrollment-duplicate",
            "--case=enrollment-replacement" => "enrollment-replacement",
            _ => return None,
        };
        Some(Case {
            name,
            entry: SOURCE,
            destination: (name == "enrollment-replacement").then_some(DESTINATION),
        })
    }

    pub(super) fn for_case(case: Case) -> Option<Self> {
        match case.name {
            "enrollment-startup" => Some(Self::Startup),
            "enrollment-early" => Some(Self::Early),
            "enrollment-duplicate" => Some(Self::Duplicate),
            "enrollment-replacement" => Some(Self::Replacement),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    AwaitingNavigation,
    Navigation,
    LoadStarted,
    LoadFinished,
    EarlyBusy,
    Ready,
    ChallengeIssued,
    ChallengeAccepted,
    DuplicateRefused,
    DuplicateConfirmed,
    ReplacementRequested,
    ReplacementNavigation,
    ReplacementLoadStarted,
    ReplacementLoadFinished,
    ReplacementRefused,
    ReplacementConfirmed,
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Reply,
    Deliver(String),
    Observe,
}

struct State {
    mode: Mode,
    order: Vec<Step>,
    marker: Option<String>,
    challenge: Option<String>,
    failure: Option<&'static str>,
}

impl State {
    fn new(mode: Mode) -> Self {
        Self {
            mode,
            order: Vec::new(),
            marker: None,
            challenge: None,
            failure: None,
        }
    }

    fn step(&self) -> Step {
        self.order
            .last()
            .copied()
            .unwrap_or(Step::AwaitingNavigation)
    }

    fn fail(&mut self, reason: &'static str) -> &'static str {
        self.marker = None;
        self.challenge = None;
        self.failure.get_or_insert(reason)
    }

    fn advance(&mut self, expected: Step, next: Step, exact: bool) -> bool {
        if self.failure.is_some() {
            return false;
        }
        if !exact || self.step() != expected {
            self.fail("unexpected enrollment navigation or load");
            return false;
        }
        self.order.push(next);
        true
    }

    fn report(
        &mut self,
        replacement: bool,
        stage: &str,
        value: String,
        generate: impl FnOnce() -> Option<String>,
    ) -> Result<Action, &'static str> {
        if self.failure.is_some() {
            return Err(DISQUALIFIED);
        }
        if stage != "enrollment-ack" && !is_marker(&value) {
            return Err(self.fail("invalid enrollment marker"));
        }
        let same_marker = self.marker.as_deref() == Some(value.as_str());
        let action = match (replacement, self.step(), stage) {
            (false, Step::LoadFinished, "enrollment-replace") if self.mode == Mode::Replacement => {
                // The source is permanently ineligible from this point, even if replacement stalls.
                self.marker = Some(value);
                self.order.push(Step::ReplacementRequested);
                Action::Reply
            }
            (true, Step::ReplacementLoadFinished, "enrollment-attempt") if !same_marker => {
                self.marker = Some(value);
                self.order.push(Step::ReplacementRefused);
                return Err(DISQUALIFIED);
            }
            (true, Step::ReplacementRefused, "enrollment-confirm-refusal") if same_marker => {
                self.order.push(Step::ReplacementConfirmed);
                Action::Observe
            }
            (false, Step::LoadFinished, "enrollment-attempt") if self.mode == Mode::Early => {
                self.marker = Some(value);
                self.order.push(Step::EarlyBusy);
                return Err(BUSY);
            }
            (false, step, "enrollment-ready")
                if (step == Step::LoadFinished
                    && matches!(self.mode, Mode::Startup | Mode::Duplicate))
                    || (step == Step::EarlyBusy && same_marker) =>
            {
                self.marker = Some(value);
                self.order.push(Step::Ready);
                Action::Reply
            }
            (false, Step::Ready, "enrollment-attempt") if same_marker => {
                let challenge = generate().filter(|value| is_marker(value));
                let Some(challenge) = challenge else {
                    return Err(self.fail("could not generate enrollment challenge"));
                };
                let script = format!("window.enrollmentProbe.receive('{value}')?.('{challenge}')");
                self.challenge = Some(challenge);
                self.order.push(Step::ChallengeIssued);
                Action::Deliver(script)
            }
            (false, Step::ChallengeIssued, "enrollment-ack") => {
                let matches = value.split_once(':').is_some_and(|(marker, challenge)| {
                    self.marker.as_deref() == Some(marker)
                        && self.challenge.as_deref() == Some(challenge)
                });
                if !matches {
                    return Err(self.fail("enrollment acknowledgement mismatch"));
                }
                self.challenge = None;
                self.order.push(Step::ChallengeAccepted);
                if self.mode == Mode::Duplicate {
                    Action::Reply
                } else {
                    Action::Observe
                }
            }
            (false, Step::ChallengeAccepted, "enrollment-attempt")
                if self.mode == Mode::Duplicate && same_marker =>
            {
                self.order.push(Step::DuplicateRefused);
                return Err(DUPLICATE);
            }
            (false, Step::DuplicateRefused, "enrollment-confirm-refusal") if same_marker => {
                self.order.push(Step::DuplicateConfirmed);
                Action::Observe
            }
            _ => return Err(self.fail("unexpected enrollment report")),
        };
        Ok(action)
    }

    fn verdict(&self) -> Result<(), &'static str> {
        if let Some(reason) = self.failure {
            return Err(reason);
        }
        let terminal = match self.mode {
            Mode::Startup | Mode::Early => Step::ChallengeAccepted,
            Mode::Duplicate => Step::DuplicateConfirmed,
            Mode::Replacement => Step::ReplacementConfirmed,
        };
        if self.step() == terminal {
            Ok(())
        } else {
            Err("incomplete enrollment evidence")
        }
    }
}

fn is_marker(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

pub(super) struct Probe {
    case: Case,
    state: Mutex<State>,
    deadline: Instant,
}

impl Probe {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("enrollment state lock")
    }

    fn finish(&self, failure: Option<&str>) -> ! {
        let state = self.lock();
        let verdict = failure.map_or_else(|| state.verdict(), Err);
        println!(
            "case={} order={:?} verdict={verdict:?}",
            self.case.name, state.order
        );
        process::exit(if verdict.is_ok() { 0 } else { 1 });
    }

    pub(super) fn observe(
        &self,
        webview: &Webview,
        stage: &str,
        marker: String,
    ) -> Result<(), &'static str> {
        let url = webview.url().ok();
        let url = url.as_ref().map(tauri::Url::as_str);
        let destination = self.case.destination_url();
        let replacement = url.is_some() && url == destination.as_deref();
        let action = {
            let mut state = self.lock();
            if Instant::now() >= self.deadline
                || webview.label() != LABEL
                || (!replacement && url != Some(&self.case.url()))
            {
                return Err(state.fail("uncertain enrollment caller or deadline"));
            }
            state.report(replacement, stage, marker, issue_challenge)?
        };
        match action {
            Action::Reply => Ok(()),
            Action::Deliver(script) => webview
                .eval(script)
                .map_err(|_| self.lock().fail("enrollment delivery failed")),
            Action::Observe => {
                let app = webview.app_handle().clone();
                thread::spawn(move || {
                    thread::sleep(OBSERVATION);
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        let probe = handle.state::<Arc<Probe>>();
                        let expired = (Instant::now() >= probe.deadline)
                            .then_some("native deadline exceeded");
                        probe.finish(expired);
                    });
                });
                Ok(())
            }
        }
    }
}

fn build_window(app: &mut tauri::App, probe: Arc<Probe>) -> tauri::Result<()> {
    let case = probe.case;
    let navigation = Arc::clone(&probe);
    let load = Arc::clone(&probe);
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(case.entry.into()))
        .visible(false)
        .devtools(false)
        .incognito(true)
        .on_navigation(move |url| {
            let mut state = navigation.lock();
            if Some(url.as_str()) == case.destination_url().as_deref() {
                return state.advance(
                    Step::ReplacementRequested,
                    Step::ReplacementNavigation,
                    true,
                );
            }
            state.advance(
                Step::AwaitingNavigation,
                Step::Navigation,
                url.as_str() == case.url(),
            )
        })
        .on_page_load(move |webview, payload| {
            let started = matches!(payload.event(), tauri::webview::PageLoadEvent::Started);
            let url = payload.url().as_str();
            let original = url == case.url();
            let replacement = Some(url) == case.destination_url().as_deref();
            let (expected, next) = match (replacement, started) {
                (false, true) => (Step::Navigation, Step::LoadStarted),
                (false, false) => (Step::LoadStarted, Step::LoadFinished),
                (true, true) => (Step::ReplacementNavigation, Step::ReplacementLoadStarted),
                (true, false) => (Step::ReplacementLoadStarted, Step::ReplacementLoadFinished),
            };
            let accepted = load.lock().advance(expected, next, original || replacement);
            if accepted && !started {
                let role = if replacement {
                    "replacement"
                } else {
                    "original"
                };
                let script = format!("window.enrollmentProbe.start('{}', '{role}')", case.name);
                if webview.eval(script).is_err() {
                    load.lock().fail("enrollment start dispatch failed");
                }
            }
        })
        .on_new_window(move |_, _| {
            probe.lock().fail("unexpected enrollment popup");
            NewWindowResponse::Deny
        })
        .build()?;
    Ok(())
}

pub(super) fn run(case: Case, mode: Mode) -> ! {
    let probe = Arc::new(Probe {
        case,
        state: Mutex::new(State::new(mode)),
        deadline: Instant::now() + TIMEOUT,
    });
    let watchdog = Arc::clone(&probe);
    thread::spawn(move || {
        thread::sleep(watchdog.deadline.saturating_duration_since(Instant::now()));
        // Do not wait for the event loop or a held state lock on timeout.
        if let Ok(state) = watchdog.state.try_lock() {
            let reason = state.failure.unwrap_or("native deadline exceeded");
            eprintln!(
                "case={} order={:?} verdict=Err({reason:?})",
                case.name, state.order
            );
        } else {
            eprintln!(
                "case={} FAIL: native deadline exceeded; evidence unavailable",
                case.name
            );
        }
        process::exit(1);
    });
    let setup = Arc::clone(&probe);
    let app = tauri::Builder::default()
        .manage(Arc::clone(&probe))
        .invoke_handler(tauri::generate_handler![super::observe_document])
        .setup(move |app| Ok(build_window(app, setup)?))
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(error) => {
            eprintln!("case={} FAIL: native setup: {error}", case.name);
            process::exit(1);
        }
    };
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
            probe.finish(Some("unexpected native exit"));
        }
    });
    process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGINAL: &str = "01010101010101010101010101010101";
    const REPLACEMENT: &str = "02020202020202020202020202020202";
    const CHALLENGE: &str = "abababababababababababababababab";

    fn loaded(mode: Mode) -> State {
        let mut state = State::new(mode);
        assert!(state.advance(Step::AwaitingNavigation, Step::Navigation, true));
        assert!(state.advance(Step::Navigation, Step::LoadStarted, true));
        assert!(state.advance(Step::LoadStarted, Step::LoadFinished, true));
        state
    }

    fn report(
        state: &mut State,
        replacement: bool,
        stage: &str,
        value: &str,
    ) -> Result<Action, &'static str> {
        state.report(replacement, stage, value.into(), || {
            panic!("unexpected challenge issuance")
        })
    }

    fn issue(state: &mut State) {
        assert_eq!(
            report(state, false, "enrollment-ready", ORIGINAL),
            Ok(Action::Reply)
        );
        let delivery = state.report(false, "enrollment-attempt", ORIGINAL.into(), || {
            Some(CHALLENGE.into())
        });
        assert_eq!(
            delivery,
            Ok(Action::Deliver(format!(
                "window.enrollmentProbe.receive('{ORIGINAL}')?.('{CHALLENGE}')"
            )))
        );
        assert!(state.verdict().is_err());
    }

    fn ack(state: &mut State) -> Result<Action, &'static str> {
        report(
            state,
            false,
            "enrollment-ack",
            &format!("{ORIGINAL}:{CHALLENGE}"),
        )
    }

    #[test]
    fn exact_selectors_bind_only_the_fixed_embedded_paths() {
        for name in [
            "enrollment-startup",
            "enrollment-early",
            "enrollment-duplicate",
            "enrollment-replacement",
        ] {
            let selector = format!("--case={name}");
            let case = Case::select([selector.as_str()].into_iter()).unwrap();
            assert!(Mode::for_case(case).is_some());
            assert_eq!(case.entry, SOURCE);
            assert_eq!(
                case.destination,
                (name == "enrollment-replacement").then_some(DESTINATION)
            );
            assert!(Case::select([selector.as_str(), DESTINATION].into_iter()).is_none());
            assert!(Case::select([format!("{selector}?other")].into_iter()).is_none());
        }
    }

    #[test]
    fn startup_needs_readiness_then_exact_one_time_acknowledgement() {
        let mut state = loaded(Mode::Startup);
        issue(&mut state);
        assert_eq!(ack(&mut state), Ok(Action::Observe));
        assert!(state.challenge.is_none());
        assert!(state.verdict().is_ok());
        assert!(ack(&mut state).is_err());
        assert!(state.verdict().is_err());
    }

    #[test]
    fn early_attempt_is_busy_and_does_not_issue_or_admit() {
        let mut state = loaded(Mode::Early);
        assert_eq!(
            report(&mut state, false, "enrollment-attempt", ORIGINAL),
            Err(BUSY)
        );
        assert!(state.challenge.is_none());
        assert!(state.verdict().is_err());
        issue(&mut state);
        assert_eq!(ack(&mut state), Ok(Action::Observe));
        assert!(state.verdict().is_ok());
    }

    #[test]
    fn duplicate_refusal_requires_positive_first_ack_and_explicit_confirmation() {
        let mut state = loaded(Mode::Duplicate);
        issue(&mut state);
        assert_eq!(ack(&mut state), Ok(Action::Reply));
        assert_eq!(
            report(&mut state, false, "enrollment-attempt", ORIGINAL),
            Err(DUPLICATE)
        );
        assert!(state.verdict().is_err());
        assert_eq!(
            report(&mut state, false, "enrollment-confirm-refusal", ORIGINAL),
            Ok(Action::Observe)
        );
        assert!(state.verdict().is_ok());
    }

    fn replacing() -> State {
        let mut state = loaded(Mode::Replacement);
        assert_eq!(
            report(&mut state, false, "enrollment-replace", ORIGINAL),
            Ok(Action::Reply)
        );
        state
    }

    #[test]
    fn replacement_must_load_attempt_and_confirm_refusal_without_issuing() {
        let mut state = replacing();
        assert!(state.advance(
            Step::ReplacementRequested,
            Step::ReplacementNavigation,
            true
        ));
        assert!(state.advance(
            Step::ReplacementNavigation,
            Step::ReplacementLoadStarted,
            true
        ));
        assert!(state.advance(
            Step::ReplacementLoadStarted,
            Step::ReplacementLoadFinished,
            true
        ));
        assert!(state.verdict().is_err());
        assert_eq!(
            report(&mut state, true, "enrollment-attempt", REPLACEMENT),
            Err(DISQUALIFIED)
        );
        assert!(state.challenge.is_none());
        assert!(state.verdict().is_err());
        assert_eq!(
            report(&mut state, true, "enrollment-confirm-refusal", REPLACEMENT),
            Ok(Action::Observe)
        );
        assert!(state.verdict().is_ok());
    }

    #[test]
    fn replacement_or_uncertainty_cannot_restore_admission() {
        let mut state = replacing();
        assert_eq!(
            report(&mut state, false, "enrollment-ready", ORIGINAL),
            Err("unexpected enrollment report")
        );
        assert!(!state.advance(
            Step::ReplacementRequested,
            Step::ReplacementNavigation,
            true
        ));
        assert_eq!(
            report(&mut state, true, "enrollment-attempt", REPLACEMENT),
            Err(DISQUALIFIED)
        );
        assert!(state.verdict().is_err());

        let mut state = loaded(Mode::Startup);
        issue(&mut state);
        assert!(!state.advance(Step::AwaitingNavigation, Step::Navigation, true));
        assert!(state.challenge.is_none());
        assert_eq!(ack(&mut state), Err(DISQUALIFIED));
        assert!(state.verdict().is_err());
    }

    #[test]
    fn mismatched_challenge_or_marker_never_counts_as_positive() {
        for (marker, challenge) in [(REPLACEMENT, CHALLENGE), (ORIGINAL, REPLACEMENT)] {
            let mut state = loaded(Mode::Startup);
            issue(&mut state);
            assert_eq!(
                report(
                    &mut state,
                    false,
                    "enrollment-ack",
                    &format!("{marker}:{challenge}")
                ),
                Err("enrollment acknowledgement mismatch")
            );
            assert_eq!(ack(&mut state), Err(DISQUALIFIED));
            assert!(state.verdict().is_err());
        }
    }

    #[test]
    fn replacement_before_finish_or_with_old_marker_cannot_supply_negative_evidence() {
        for (finished, marker) in [(false, REPLACEMENT), (true, ORIGINAL)] {
            let mut state = replacing();
            assert!(state.advance(
                Step::ReplacementRequested,
                Step::ReplacementNavigation,
                true
            ));
            assert!(state.advance(
                Step::ReplacementNavigation,
                Step::ReplacementLoadStarted,
                true
            ));
            if finished {
                assert!(state.advance(
                    Step::ReplacementLoadStarted,
                    Step::ReplacementLoadFinished,
                    true
                ));
            }
            assert_eq!(
                report(&mut state, true, "enrollment-attempt", marker),
                Err("unexpected enrollment report")
            );
            assert_eq!(
                report(&mut state, true, "enrollment-confirm-refusal", marker),
                Err(DISQUALIFIED)
            );
            assert!(state.verdict().is_err());
        }
    }
}
