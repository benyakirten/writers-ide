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
}

#[derive(Default)]
pub(super) struct Diagnostic {
    pub(super) consumer: Option<Lease>,
    markers: [Value; 3],
    last_step: Option<&'static str>,
    last_notice: Option<&'static str>,
    frozen: Option<Value>,
    failure: Option<Failure>,
}

impl Diagnostic {
    pub(super) fn line(
        &self,
        passed: bool,
        drained: bool,
        cleaned: Option<bool>,
    ) -> Result<String> {
        let native = self.frozen.as_ref().ok_or(Code::Unavailable)?;
        let failure = self
            .failure
            .or_else(|| (!passed).then_some(Failure::Transport));
        let [editor, consumer, probe] = &self.markers;
        let report = json!({"v":1,"trial":"active","failure":failure,"native":native,
            "roles":{"editor":editor,"consumer":consumer,"probe":probe},"drained":drained,"cleaned":cleaned});
        let payload = report.to_string();
        if payload.len() > 4096 {
            return Err(Code::LimitExceeded);
        }
        Ok(format!("WIDE_DIAGNOSTIC_V1 {payload}"))
    }
}

impl State {
    pub(super) fn snapshot(&self) -> Option<Value> {
        let trace = self.diagnostic.as_ref()?;
        if trace.frozen.is_some() {
            return None;
        }
        let runtime = self.count.as_ref()?;
        let mut snapshot = runtime.diagnostic(self.paused.is_some());
        let [editor, consumer, probe] = &self.peers;
        snapshot["reported"] =
            json!({"editor":editor.passed,"consumer":consumer.passed,"probe":probe.passed});
        snapshot["ownerIdle"] = json!(self.owner.idle());
        snapshot["settled"] = json!(runtime.measure.as_ref().map_or(0, |m| m.settled_records()));
        snapshot["lastStep"] = json!(trace.last_step);
        snapshot["lastNotice"] = json!(trace.last_notice);
        Some(snapshot)
    }

    pub(super) fn freeze(&mut self, failure: Option<Failure>) {
        self.freeze_snapshot(failure, self.snapshot());
    }

    pub(super) fn freeze_snapshot(&mut self, failure: Option<Failure>, snapshot: Option<Value>) {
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
        if let Some(trace) = &mut self.diagnostic {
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
        if let Some(trace) = &mut self.diagnostic {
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
