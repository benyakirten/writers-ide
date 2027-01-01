//! Diagnostic evidence is observational. It never completes a role or grants a lease.
use super::*;

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Failure {
    OperationDeadline,
    ScenarioDeadline,
    #[serde(rename = "roleFailure")]
    Role,
    RejectedReport,
    Transport,
    Retirement,
    Finalization,
}

#[derive(Clone, Copy, serde::Serialize)]
struct Reported {
    editor: bool,
    consumer: bool,
    probe: bool,
}

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Snapshot {
    #[serde(flatten)]
    runtime: count::DiagnosticState,
    reported: Reported,
    owner_idle: bool,
    settled: usize,
    last_step: Option<&'static str>,
    last_notice: Option<&'static str>,
}

#[derive(Default)]
pub(super) struct Diagnostic {
    timing: Option<measurement::Trial>,
    manuscript: bool,
    pub(super) consumer: Option<Lease>,
    markers: [Value; 3],
    last_step: Option<&'static str>,
    last_notice: Option<&'static str>,
    frozen: Option<Snapshot>,
    failure: Option<Failure>,
    pub(super) cancelling: bool,
    pub(super) interrupted_disposal: bool,
}

impl Diagnostic {
    pub(super) fn new(trial: measurement::Trial, profile: Profile) -> Self {
        Self {
            timing: (profile != Profile::Diagnostic).then_some(trial),
            manuscript: profile == Profile::Manuscript,
            ..Self::default()
        }
    }

    pub(super) fn frontend(&self) -> bool {
        self.timing.is_none()
    }

    pub(super) fn output(
        &self,
        passed: bool,
        drained: bool,
        cleaned: Option<bool>,
    ) -> Result<Option<String>> {
        if passed && !self.frontend() {
            return Ok(None);
        }
        self.line(passed, drained, cleaned).map(Some)
    }

    pub(super) fn line(
        &self,
        passed: bool,
        drained: bool,
        cleaned: Option<bool>,
    ) -> Result<String> {
        let native = self.frozen.as_ref().ok_or(Code::Unavailable)?;
        let (prefix, report) = if let Some(trial) = self.timing {
            let failure = self.failure.unwrap_or(Failure::Finalization);
            let mut report = json!({"v":1,"trial":trial,"failure":failure,
                "native":native,"drained":drained,"cleaned":cleaned});
            if self.manuscript {
                report["v"] = json!(2);
                report["workload"] = json!("manuscript");
                ("WIDE_MEASURE_FAILURE_V2", report)
            } else {
                ("WIDE_MEASURE_FAILURE_V1", report)
            }
        } else {
            let failure = self
                .failure
                .or_else(|| (!passed).then_some(Failure::Transport));
            let [editor, consumer, probe] = &self.markers;
            (
                "WIDE_DIAGNOSTIC_V1",
                json!({"v":1,"trial":"active","failure":failure,"native":native,
                "roles":{"editor":editor,"consumer":consumer,"probe":probe},"drained":drained,"cleaned":cleaned}),
            )
        };
        let payload = report.to_string();
        if payload.len() > 4096 {
            return Err(Code::LimitExceeded);
        }
        Ok(format!("{prefix} {payload}"))
    }
}

impl State {
    pub(super) fn snapshot(&self) -> Option<Snapshot> {
        let trace = self.diagnostic.as_ref()?;
        if trace.frozen.is_some() {
            return None;
        }
        let runtime = self.count.as_ref()?;
        let [editor, consumer, probe] = &self.peers;
        Some(Snapshot {
            runtime: runtime.diagnostic_state(self.paused.is_some()),
            reported: Reported {
                editor: editor.passed,
                consumer: consumer.passed,
                probe: probe.passed,
            },
            owner_idle: self.owner.idle(),
            settled: runtime.measure.as_ref().map_or(0, |m| m.settled_records()),
            last_step: trace.last_step,
            last_notice: trace.last_notice,
        })
    }

    pub(super) fn freeze(&mut self, failure: Option<Failure>) {
        self.freeze_snapshot(failure, self.snapshot());
    }

    pub(super) fn freeze_snapshot(&mut self, failure: Option<Failure>, snapshot: Option<Snapshot>) {
        if let (Some(trace), Some(snapshot)) = (&mut self.diagnostic, snapshot) {
            if trace.frozen.is_none() {
                trace.failure = failure;
                trace.frozen = Some(snapshot);
            }
        }
    }

    pub(super) fn check_deadlines(&mut self, now: Instant) {
        if self.diagnostic.is_some()
            && self
                .count
                .as_ref()
                .is_some_and(|r| r.operation_expired(now))
        {
            self.freeze(Some(Failure::OperationDeadline));
        }
    }

    pub(super) fn notice_sent(&mut self, name: &'static str) {
        if let Some(trace) = self.diagnostic.as_mut().filter(|trace| trace.frontend()) {
            trace.last_notice = Some(name);
        }
    }

    pub(super) fn observed_reply(
        &mut self,
        role: Role,
        route: &'static str,
        error: Option<&Value>,
    ) {
        let Some(trace) = &mut self.diagnostic else {
            return;
        };
        // The single read slot can owe one cancellation reply and one disposal reply.
        if role == Role::Consumer && route == "plugin_request" && trace.cancelling {
            trace.cancelling = false;
            if error.is_some_and(|e| e["code"] == "cancelled") {
                return;
            }
        }
        if role == Role::Consumer && route == "plugin_control" && trace.interrupted_disposal {
            trace.interrupted_disposal = false;
            if error.is_some_and(|e| e["code"] == "invalid-input") {
                return;
            }
        }
        let expected_denial = role == Role::Consumer
            && self.peers[role as usize].rounds == 1
            && matches!(route, "plugin_request" | "fixture_counter")
            && error.is_some_and(|e| e["code"] == "permission-denied");
        if error.is_none() || expected_denial {
            trace.last_step = Some(route);
        } else if route != "fixture_report" {
            // Report handling distinguishes optional progress from a rejected terminal report.
            let reason = if error.is_some_and(|e| e["code"] == "deadline-exceeded") {
                Failure::OperationDeadline
            } else {
                Failure::Transport
            };
            self.freeze(Some(reason));
        }
    }

    // None acknowledges a marker only. It must not dispatch a pending start or drain signal.
    pub(super) fn receive_report(&mut self, role: Role, raw: &str) -> Result<Option<bool>> {
        if let Some(trace) = self.diagnostic.as_mut().filter(|trace| trace.frontend()) {
            let peer = &self.peers[role as usize];
            let session = peer.session.as_deref().ok_or(Code::Revoked)?;
            let last = &mut trace.markers[role as usize];
            let step = last["step"].as_u64().unwrap_or(0);
            let marker = match measurement::progress(raw, session, role.key(), step) {
                Ok(marker) => marker,
                Err(code) => {
                    // An invalid optional marker cannot replace a later workload failure.
                    let progress_only = raw.len() <= 4096
                        && serde_json::from_str::<Value>(raw).is_ok_and(|body| {
                            body.get("progress").is_some() && body.get("passed").is_none()
                        });
                    if !progress_only {
                        self.freeze(Some(Failure::RejectedReport));
                    }
                    return Err(code);
                }
            };
            if let Some(marker) = marker {
                let runtime = self.count.as_ref().ok_or(Code::Revoked)?;
                if !peer.ready
                    || peer.passed
                    || runtime.failed
                    || self.completed
                    || (runtime.closing() && role != Role::Editor)
                    || (role == Role::Consumer
                        && (peer.rounds != 2
                            || !trace.consumer.as_ref().is_some_and(|lease| {
                                lease.gate(Instant::now()) == Ok(Gate::Confirmed)
                            })))
                {
                    return Err(Code::Revoked);
                }
                *last = marker;
                return Ok(None);
            }
        }
        let result = self.submit(role, raw);
        match result {
            Ok(false) => self.freeze(Some(Failure::Role)),
            Err(_) => self.freeze(Some(Failure::RejectedReport)),
            Ok(true) => {}
        }
        result.map(Some)
    }
}
