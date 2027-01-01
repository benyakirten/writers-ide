//! Join role-local reports to the native trial without giving the caller control of it.
use super::*;

impl State {
    pub(super) fn frame(&mut self) {
        if let Some(runtime) = &mut self.count {
            if let Some(measure) = &mut runtime.measure {
                runtime.failed |= measure.frame().is_err();
            }
        }
    }

    pub(super) fn worker_time(&mut self, elapsed: Duration) {
        if let Some(measure) = self.count.as_mut().and_then(|r| r.measure.as_mut()) {
            measure.worker = Some(elapsed);
        }
    }

    pub(super) fn submit(&mut self, role: Role, raw: &str) -> Result<bool> {
        let peer = &mut self.peers[role as usize];
        let session = peer.session.as_deref().ok_or(Code::Revoked)?;
        let runtime = self.count.as_mut().ok_or(Code::Revoked)?;
        if !peer.ready
            || peer.passed
            || runtime.failed
            || (role != Role::Editor && runtime.closing())
            || (role == Role::Consumer && peer.rounds != 2)
        {
            return Err(Code::Revoked);
        }
        let key = role.key();
        let benchmark = runtime.measure.as_ref().ok_or(Code::Revoked)?;
        let Some(metrics) =
            measurement::report(raw, session, key, benchmark.trial, benchmark.manuscript())?
        else {
            runtime.failed = true;
            return Ok(false);
        };
        match role {
            Role::Consumer
                if !runtime.terminal() || !self.owner.idle() || self.paused.is_some() =>
            {
                return Err(Code::InvalidInput)
            }
            Role::Editor if !runtime.passed(self.owner.claims) => return Err(Code::InvalidInput),
            _ => {}
        }
        let measure = runtime.measure.as_mut().ok_or(Code::Revoked)?;
        match role {
            Role::Consumer => {
                if measure.signal.is_some() {
                    return Err(Code::InvalidInput);
                }
                measure.validate_consumer(&metrics, self.owner.claims)?;
                measure.signal = Some(json!({"v":1,"measure":"drained"}));
            }
            Role::Editor => measure.validate_editor(&metrics)?,
            Role::Probe => {}
        }
        measure.roles[key] = metrics;
        peer.passed = true;
        Ok(true)
    }

    pub(super) fn take_signal(&mut self) -> Option<(Channel<Value>, Value)> {
        let (channel, value) = self.count.as_mut()?.signal()?;
        let (role, route) = if value["measure"] == "cancel" {
            (Role::Consumer, "fixture_counter")
        } else {
            (Role::Editor, "fixture_display")
        };
        self.traffic.notice(role, route, &value, true);
        Some((channel, value))
    }
}

impl Host {
    pub(super) fn send_signal(&self) -> Result<()> {
        let (signal, frontend) = {
            let mut state = self.lock();
            (
                state.take_signal(),
                state.diagnostic.as_ref().is_some_and(Diagnostic::frontend),
            )
        };
        if let Some((channel, value)) = signal {
            let name = match value["measure"].as_str() {
                Some("start") => "start",
                Some("cancel") => "cancel",
                Some("drained") => "drained",
                _ => return Err(Code::InvalidInput),
            };
            if value.to_string().len() > 128 || channel.send(value).is_err() {
                let mut state = self.lock();
                state.freeze(Some(Failure::Transport));
                if let Some(runtime) = &mut state.count {
                    runtime.failed = true;
                }
                let retired = state.retire();
                drop(state);
                drop(retired);
                return Err(Code::Unavailable);
            }
            if frontend {
                self.lock().notice_sent(name);
            }
        }
        Ok(())
    }
}
