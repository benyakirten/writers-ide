use super::wire;
use crate::owned::OwnedParent;
use serde::Serialize;
use std::{
    fs::OpenOptions,
    io::Write,
    sync::{Arc, Mutex},
    time::Instant,
};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trace {
    pub sequence: String,
    pub elapsed_ms: String,
    pub origin: &'static str,
    pub kind: String,
    pub document: String,
    pub attempt: Option<String>,
    pub generation: String,
    pub detail: String,
}
#[derive(Clone, Serialize)]
pub struct Assertion {
    pub name: String,
    pub passed: bool,
    pub evidence: Vec<String>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub schema: &'static str,
    pub run_id: String,
    pub variant: String,
    pub status: &'static str,
    pub graceful_cleanup_complete: bool,
    pub termination: &'static str,
    pub registry_used: bool,
    pub real_host_cleanup: bool,
    pub qualification: bool,
    pub native_source_sha256: Option<String>,
    pub frontend_source_sha256: Option<String>,
    pub assertions: Vec<Assertion>,
    pub trace: Vec<Trace>,
    pub gates: Vec<String>,
    pub error: Option<String>,
}
pub struct Recorder {
    pub report: Report,
    start: Instant,
    closed: bool,
}
pub type Evidence = Arc<Mutex<Recorder>>;
pub fn required_assertions(variant: &str) -> &'static [&'static str] {
    if super::replacement::selected(variant) {
        return super::replacement::required(variant);
    }
    match variant {
        "l10-last-window" => &[
            "last-workspace-cleanup-complete",
            "platform-idle-or-exit",
            "exact-one-shot-exit-permit",
        ],
        "l10-fixture-quit" => &[
            "fixture-native-quit-intent",
            "explicit-quit-exits",
            "exact-one-shot-exit-permit",
        ],
        "l01-cancel" | "l01-window-control" => &[
            "synchronous-close-veto",
            "visible-decision",
            "cancel-preserves-document",
            "separate-graceful-barriers",
        ],
        "l01-stale" => &[
            "synchronous-close-veto",
            "visible-decision",
            "stale-acceptance-rejected",
            "separate-graceful-barriers",
        ],
        "l02-lost-reply" => &[
            "retained-acceptance-status",
            "one-cleanup-attempt",
            "duplicate-accept-idempotent-and-late-cancel-refused",
            "mutation-fence-retained",
        ],
        "l04-hidden" => &[
            "sixty-second-hidden-interval",
            "passive-timer-progress",
            "awaited-ipc-progress",
            "native-five-second-status",
            "no-workspace-wake-probes",
        ],
        "l04-other-application" => &[
            "operator-switched-application",
            "sixty-second-hidden-interval",
            "passive-timer-progress",
            "awaited-ipc-progress",
            "native-five-second-status",
            "no-workspace-wake-probes",
        ],
        "l03-fast" => &[
            "synchronous-close-veto",
            "visible-decision",
            "hidden-consumer-before-provider",
            "separate-graceful-barriers",
            "no-status-before-fast-completion",
        ],
        "l05-failure" => &[
            "synchronous-close-veto",
            "visible-decision",
            "failure-requests-status-immediately",
            "independent-status-keep-waiting",
            "missing-barrier-retains-owner",
        ],
        "l05-pending" => &[
            "synchronous-close-veto",
            "visible-decision",
            "native-five-second-status",
            "independent-status-keep-waiting",
            "missing-barrier-retains-owner",
        ],
        "l05-stall" => &[
            "synchronous-close-veto",
            "visible-decision",
            "native-five-second-status",
            "keep-waiting-during-workspace-stall",
            "missing-barrier-retains-owner",
        ],
        "l06-front" | "l06-native" | "l06-destroy" => &[
            "synchronous-close-veto",
            "visible-decision",
            "held-barrier-blocks-next-stage",
            "separate-graceful-barriers",
        ],
        _ => &[],
    }
}
impl Recorder {
    pub fn new(owned: &OwnedParent, variant: &str) -> Self {
        let assertions = required_assertions(variant)
            .iter()
            .map(|name| Assertion {
                name: (*name).into(),
                passed: false,
                evidence: Vec::new(),
            })
            .collect();
        Self {
            start: Instant::now(),
            closed: false,
            report: Report {
                schema: "writers-ide.bundled-lifecycle/1",
                run_id: owned.run_id.clone(),
                variant: variant.into(),
                status: "failed",
                graceful_cleanup_complete: false,
                termination: "failed",
                registry_used: false,
                real_host_cleanup: false,
                qualification: false,
                native_source_sha256: option_env!("FIXTURE_NATIVE_SHA256").map(str::to_owned),
                frontend_source_sha256: option_env!("FIXTURE_FRONTEND_SHA256").map(str::to_owned),
                assertions,
                trace: Vec::new(),
                gates: vec![
                    "renderer-crash-unverified".into(),
                    "platform-native-quit-routing-unverified".into(),
                    "desktop-execution-not-qualified".into(),
                    "navigation-coverage-unverified".into(),
                ],
                error: None,
            },
        }
    }
    pub fn trace(
        &mut self,
        origin: &'static str,
        kind: &str,
        document: &str,
        attempt: Option<String>,
        generation: u64,
        detail: &str,
    ) -> Result<String, String> {
        if self.closed {
            return Err("report closed".into());
        }
        if self.report.trace.len() >= 512 {
            return Err("trace capacity exceeded".into());
        }
        if !wire::hex(document, 32) {
            return Err("invalid native document identity".into());
        }
        let sequence = (self.report.trace.len() + 1).to_string();
        let entry = Trace {
            sequence: sequence.clone(),
            elapsed_ms: self.start.elapsed().as_millis().to_string(),
            origin,
            kind: kind.into(),
            document: document.into(),
            attempt,
            generation: generation.to_string(),
            detail: detail.into(),
        };
        let encoded = serde_json::to_vec(&entry).map_err(|_| "trace encoding failed")?;
        if encoded.len() > 2048 {
            return Err("trace entry capacity exceeded".into());
        }
        let current_size = serde_json::to_vec(&self.report)
            .map_err(|_| "report encoding failed")?
            .len();
        if current_size + encoded.len() + 1 > 224 * 1024 {
            return Err("aggregate trace budget exceeded; final error space reserved".into());
        }
        self.report.trace.push(entry);
        Ok(sequence)
    }
    pub fn assert(&mut self, name: &str, evidence: Vec<String>) -> Result<(), String> {
        if self.closed || evidence.is_empty() {
            return Err("closed report or missing assertion evidence".into());
        }
        if evidence
            .iter()
            .any(|id| !self.report.trace.iter().any(|entry| &entry.sequence == id))
        {
            return Err("unknown evidence ordinal".into());
        }
        let entries: Vec<&Trace> = evidence
            .iter()
            .map(|ordinal| {
                self.report
                    .trace
                    .iter()
                    .find(|entry| &entry.sequence == ordinal)
                    .expect("checked ordinal")
            })
            .collect();
        if super::replacement::selected(&self.report.variant) {
            super::replacement_assertions::validate_assertion(
                &self.report.variant,
                name,
                &entries,
            )?;
        } else {
            super::assertions::validate(&self.report.variant, name, &entries)?;
        }
        let assertion = self
            .report
            .assertions
            .iter_mut()
            .find(|assertion| assertion.name == name)
            .ok_or("undefined assertion")?;
        if assertion.passed {
            return Err("duplicate assertion".into());
        }
        assertion.passed = true;
        assertion.evidence = evidence;
        Ok(())
    }
    pub fn prove_case(&mut self) -> Result<(), String> {
        let proofs = if super::replacement::selected(&self.report.variant) {
            super::replacement_assertions::case_proofs(&self.report.variant, &self.report.trace)?
        } else {
            super::assertions::case_proofs(&self.report.variant, &self.report.trace)?
        };
        for (name, evidence) in proofs {
            if !self.has(name) {
                self.assert(name, evidence)?;
            }
        }
        Ok(())
    }
    pub fn has(&self, name: &str) -> bool {
        self.report
            .assertions
            .iter()
            .any(|assertion| assertion.name == name && assertion.passed)
    }
    pub fn is_closed(&self) -> bool {
        self.closed
    }
    pub fn finish_terminal(
        &mut self,
        owned: &OwnedParent,
        disposition: &'static str,
        document: &str,
        attempt: Option<String>,
        generation: u64,
    ) -> Result<(), String> {
        self.trace(
            "fixture-failpoint",
            "test-termination-permit",
            document,
            attempt,
            generation,
            if disposition == "expected-incomplete" {
                "fixed expected-incomplete lab termination; not production Force"
            } else if super::driver::platform_driver::selected(&self.report.variant) {
                "fixture requests code 0 only after exact graceful model permit consumption"
            } else {
                "fixture ends after graceful workspace release; not last-window platform qualification"
            },
        )?;
        self.finish(owned, disposition, None)
    }
    pub fn finish(
        &mut self,
        owned: &OwnedParent,
        disposition: &'static str,
        error: Option<String>,
    ) -> Result<(), String> {
        if self.closed {
            return Err("report already closed".into());
        }
        if error.is_none() {
            let expected = super::implemented_disposition(&self.report.variant);
            let allowed = match disposition {
                "expected-incomplete" | "graceful" => expected == Some(disposition),
                "not-run" => expected.is_none(),
                _ => false,
            };
            if !allowed {
                return Err("termination disposition not predefined for variant".into());
            }
        }
        if error.is_none() && !super::driver::platform_driver::selected(&self.report.variant) {
            super::assertions::reject_platform_additions(&self.report.trace)?;
        }
        if error.is_none()
            && !super::replacement::selected(&self.report.variant)
            && !super::driver::platform_driver::selected(&self.report.variant)
        {
            super::replacement_assertions::reject_additions(&self.report.trace)?;
        }
        if error.is_none() && super::replacement::selected(&self.report.variant) {
            super::replacement_assertions::validate_case(&self.report.variant, &self.report.trace)?;
        }
        if error.is_none()
            && disposition == "graceful"
            && !super::replacement::selected(&self.report.variant)
        {
            super::assertions::validate_case(&self.report.variant, &self.report.trace)?;
        }
        let complete = self
            .report
            .assertions
            .iter()
            .all(|assertion| assertion.passed);
        if error.is_none()
            && disposition != "not-run"
            && (!complete || self.report.assertions.is_empty())
        {
            return Err("required assertions incomplete".into());
        }
        self.report.status = if error.is_some() {
            "failed"
        } else if disposition == "not-run" {
            "not-run"
        } else {
            "passed"
        };
        self.report.termination = if error.is_some() {
            "failed"
        } else {
            disposition
        };
        self.report.graceful_cleanup_complete = error.is_none() && disposition == "graceful";
        self.report.error = error.map(|value| value.chars().take(512).collect());
        let bytes = serde_json::to_vec(&self.report).map_err(|_| "report encoding failed")?;
        if bytes.len() > 256 * 1024 {
            return Err("report capacity exceeded".into());
        }
        // Never follow or replace a pre-existing report path in the owned parent.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(owned.parent.join("report.json"))
            .map_err(|_| "cannot create owned report")?;
        file.write_all(&bytes).map_err(|_| "report write failed")?;
        file.sync_all().map_err(|_| "report sync failed")?;
        self.closed = true;
        // Synthetic unit-test reports still exercise file output, but are not campaign evidence.
        #[cfg(not(test))]
        {
            let mut output = std::io::stdout().lock();
            output
                .write_all(b"BUNDLED_LIFECYCLE_RESULT ")
                .map_err(|_| "stdout failed")?;
            output.write_all(&bytes).map_err(|_| "stdout failed")?;
            output.write_all(b"\n").map_err(|_| "stdout failed")?;
            output.flush().map_err(|_| "stdout flush failed")?;
        }
        Ok(())
    }
}
