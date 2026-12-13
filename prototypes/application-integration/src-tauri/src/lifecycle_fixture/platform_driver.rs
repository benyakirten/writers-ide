//! Private L10 native scripts. No transport operation can select a Quit source.
use super::*;
use tauri::Manager;

pub(in crate::lifecycle_fixture) fn selected(variant: &str) -> bool {
    matches!(variant, "l10-last-window" | "l10-fixture-quit")
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::lifecycle_fixture) enum QuitSource {
    MenuCallback,
    FixtureScript,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::lifecycle_fixture) enum IdleProbe {
    Start,
    Complete,
}
#[derive(Default)]
pub(super) struct IdleWatch {
    pending: Option<(IdleProbe, u64)>,
    started: Option<u64>,
    complete: bool,
}
impl IdleWatch {
    fn schedule(&mut self, probe: IdleProbe, now: u64) -> Result<(), String> {
        if self.pending.is_some()
            || self.complete
            || match probe {
                IdleProbe::Start => self.started.is_some(),
                IdleProbe::Complete => !self
                    .started
                    .is_some_and(|start| now.saturating_sub(start) >= 5000),
            }
        {
            return Err("Idle probe scheduling out of order".into());
        }
        self.pending = Some((probe, now));
        Ok(())
    }
    fn check_timeout(&self, now: u64) -> Result<(), String> {
        if self
            .pending
            .is_some_and(|(_, sent)| now.saturating_sub(sent) >= 5000)
        {
            return Err("Idle UI acknowledgement missing within five seconds".into());
        }
        Ok(())
    }
    fn acknowledge(&mut self, probe: IdleProbe, empty: bool, now: u64) -> Result<(), String> {
        self.check_timeout(now)?;
        if !empty || self.pending.map(|(expected, _)| expected) != Some(probe) {
            return Err("foreign, duplicate or nonempty Idle UI acknowledgement".into());
        }
        self.pending = None;
        match probe {
            IdleProbe::Start => self.started = Some(now),
            IdleProbe::Complete => self.complete = true,
        }
        Ok(())
    }
}
#[derive(Default)]
pub(super) struct State {
    pub(super) quit_queued: bool,
    scripted: bool,
    released: Option<CloseTag>,
    permit: Option<ExitPermit>,
    consumed: bool,
    idle: IdleWatch,
}
#[derive(Debug, PartialEq, Eq)]
enum StatusAction {
    Wait,
    Destroy,
    Complete,
}
fn status_action(live: bool, ready: bool, requested: bool) -> StatusAction {
    if !live {
        StatusAction::Complete
    } else if !ready || requested {
        StatusAction::Wait
    } else {
        StatusAction::Destroy
    }
}
impl Driver {
    pub(super) fn platform_released(&self) -> bool {
        self.platform.released.is_some() || self.platform.permit.is_some()
    }
    fn platform_now(&self) -> u64 {
        self.platform_clock.elapsed().as_millis() as u64
    }
    pub(super) fn dispatch_quit(&mut self, source: QuitSource) -> Result<(), String> {
        if source == QuitSource::MenuCallback {
            let ordinal = self.note(
                "operator-action",
                "fixture-native-quit-menu",
                "explicit menu intent, not inferred from ExitRequested",
            )?;
            if selected(&self.variant) {
                return Err("operator menu interference during automatic L10 case".into());
            }
            return self.close(ordinal, true);
        }
        if !selected(&self.variant) || self.platform.scripted {
            return Err("foreign or repeated fixed Quit script".into());
        }
        let idle = self.variant == "l10-last-window";
        if idle {
            self.check_idle()?;
            if !self.platform.idle.complete {
                return Err("fixture Quit before completed Idle observation".into());
            }
        } else if !self.platform.quit_queued
            || !self.ready
            || self.generation != 1
            || self.tag.is_some()
            || self.accepted.is_some()
            || self.model.owner() != Some(&self.owner)
            || self.model.phase() != Phase::Open
            || self.workspace_sink.is_none()
            || !self.visible()?
        {
            return Err("fixed Quit requires untouched ready visible initial workspace".into());
        }
        if !idle {
            let registrations = self.bridge.registrations.lock().unwrap();
            let authenticated = registrations.values().any(|registration| {
                registration.role == Role::Workspace
                    && registration.binding.owner == self.owner
                    && registration.attached
                    && !registration.revoked
                    && !registration.destroyed
                    && registration.binding.generation == 1
                    && registration.binding.attempt.is_none()
            });
            if !authenticated {
                return Err("fixed Quit workspace attachment unavailable".into());
            }
        }
        self.platform.scripted = true;
        self.platform.quit_queued = false;
        self.note(
            "fixture-failpoint",
            "fixture-quit-scripted",
            "fixed native Quit through shared dispatcher; no menu callback claimed",
        )?;
        let ordinal = self.note(
            "native-observation",
            "fixture-quit-dispatched",
            "shared native Quit dispatcher accepted fixed fixture source",
        )?;
        if idle {
            let effects = protocol(self.model.native_quit(None))?;
            if !matches!(effects.as_slice(), [Effect::Exit { .. }]) {
                return Err("Idle Quit did not issue exactly one Exit".into());
            }
            self.effects(effects)
        } else {
            self.close(ordinal, true)
        }
    }
    pub(super) fn platform_idle(&mut self, tag: CloseTag) -> Result<(), String> {
        if self.variant != "l10-last-window"
            || !cfg!(target_os = "macos")
            || self.tag.as_ref() != Some(&tag)
            || self.platform.released.is_some()
            || self.platform.permit.is_some()
        {
            return Err("unexpected L10 Idle effect".into());
        }
        self.platform.released = Some(tag);
        self.note(
            "native-observation",
            "platform-idle-entered",
            "shared model entered Idle after final workspace cleanup",
        )?;
        self.platform_finalize()
    }
    pub(super) fn platform_exit(&mut self, permit: ExitPermit) -> Result<(), String> {
        if permit.unfinished_cleanup
            || self.tag.as_ref() != Some(&permit.tag)
            || self.platform.permit.is_some()
            || self.platform.consumed
            || self.model.owner().is_some()
            || self.model.replacement().is_some()
            || self.model.phase() != Phase::Exiting
            || self.accepted.is_none()
            || (self.variant == "l10-fixture-quit" && !self.platform.scripted)
            || (self.variant == "l10-last-window"
                && cfg!(target_os = "macos")
                && !self.platform.idle.complete)
        {
            return Err("invalid or duplicate exact L10 exit permit".into());
        }
        self.platform.permit = Some(permit);
        self.note(
            "native-observation",
            "platform-exit-permit-issued",
            "exact graceful model exit permit retained for finalization",
        )?;
        self.platform_finalize()
    }
    fn released_ledger(&self) -> Result<(), String> {
        if self.model.owner().is_some()
            || self.model.replacement().is_some()
            || self.model.starts_allowed()
            || self.gate.is_some()
            || self.recovery.held.is_some()
            || self.actual_destroyed.is_none()
            || self.destroyed_delivered.is_none()
            || self.native_joined.is_none()
            || self.consumer.is_none()
            || self.provider.is_none()
            || self.drain.is_none()
        {
            return Err("L10 release retains owner or pending cleanup".into());
        }
        let registrations = self.bridge.registrations.lock().unwrap();
        if registrations
            .values()
            .any(|registration| !registration.destroyed || !registration.revoked)
        {
            return Err("L10 release retains live registration".into());
        }
        Ok(())
    }
    fn check_idle(&self) -> Result<(), String> {
        if !cfg!(target_os = "macos")
            || self.variant != "l10-last-window"
            || self.model.phase() != Phase::Idle
            || self.platform.released.as_ref() != self.tag.as_ref()
            || self.platform.released.is_none()
            || self.platform.permit.is_some()
            || self.platform.consumed
            || self.bridge.exit.lock().unwrap().is_some()
        {
            return Err("Idle ownership or permission changed".into());
        }
        self.released_ledger()
    }
    fn schedule_idle(&mut self, probe: IdleProbe) -> Result<(), String> {
        self.check_idle()?;
        self.platform.idle.schedule(probe, self.platform_now())?;
        let tag = self
            .platform
            .released
            .clone()
            .ok_or("released tag missing")?;
        let app = self.app.as_ref().ok_or("app missing")?.clone();
        let observation_app = app.clone();
        let bridge = self.bridge.clone();
        app.run_on_main_thread(move || {
            let empty = observation_app.webview_windows().is_empty();
            bridge.send(Input::IdleObserved { tag, probe, empty });
        })
        .map_err(|_| "cannot schedule Idle UI observation".into())
    }
    pub(super) fn idle_observed(
        &mut self,
        tag: CloseTag,
        probe: IdleProbe,
        empty: bool,
    ) -> Result<(), String> {
        self.check_idle()?;
        if self.platform.released.as_ref() != Some(&tag) {
            return Err("foreign Idle observation tag".into());
        }
        self.platform
            .idle
            .acknowledge(probe, empty, self.platform_now())?;
        let (kind, detail) = match probe {
            IdleProbe::Start => (
                "platform-idle-observation-start",
                "native UI acknowledgement: no live windows; released owner remains Idle",
            ),
            IdleProbe::Complete => (
                "platform-idle-observation-complete",
                "native UI acknowledgement: no live windows; Idle retained for at least 5000 ms",
            ),
        };
        self.note("native-observation", kind, detail)?;
        if probe == IdleProbe::Start {
            // Start conservatively after the trace timestamp as well as the UI acknowledgement.
            self.platform.idle.started = Some(self.platform_now());
        }
        if probe == IdleProbe::Complete {
            self.dispatch_quit(QuitSource::FixtureScript)?;
        }
        Ok(())
    }
    pub(super) fn platform_tick(&mut self) -> Result<(), String> {
        if !selected(&self.variant) {
            return Ok(());
        }

        if self.platform.released.is_some() && !self.platform.scripted {
            // Status may still be waiting for its first Ready or destruction callback.
            if self.status.is_some() && !self.status_destroyed {
                return Ok(());
            }
            self.check_idle()?;
            let now = self.platform_now();
            self.platform.idle.check_timeout(now)?;
            if self.platform.idle.pending.is_none()
                && self
                    .platform
                    .idle
                    .started
                    .is_some_and(|start| now.saturating_sub(start) >= 5000)
            {
                self.schedule_idle(IdleProbe::Complete)?;
            }
        }
        Ok(())
    }
    pub(super) fn platform_finalize(&mut self) -> Result<(), String> {
        if self.model.owner().is_some() || self.model.replacement().is_some() {
            return Err("L10 finalization retains owner".into());
        }
        match status_action(
            self.status.is_some() && !self.status_destroyed,
            self.status_ready,
            self.status_destroy_requested,
        ) {
            StatusAction::Wait => return Ok(()),
            StatusAction::Destroy => return self.retire_status(),
            StatusAction::Complete => {}
        }
        self.released_ledger()?;
        if let Some(permit) = self.platform.permit.take() {
            if !self.model.consume_exit_permit(&permit) {
                return Err("exact L10 model permit refused".into());
            }
            self.platform.consumed = true;
            self.note(
                "native-observation",
                "platform-exit-permit-consumed",
                "exact graceful model exit permit consumed once after all native destruction",
            )?;
            self.bridge.evidence.lock().unwrap().prove_case()?;
            return self.finish("graceful", 0);
        }
        self.check_idle()?;
        if self.platform.idle.started.is_none() && self.platform.idle.pending.is_none() {
            self.schedule_idle(IdleProbe::Start)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "platform_driver_tests.rs"]
mod tests;
