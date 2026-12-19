//! Ordered native evidence for a fixed packaged page load.
use std::time::Instant;

#[cfg(any(test, target_os = "linux"))]
use crate::plugin_management::ProtocolError;

use crate::plugin_management::{
    lifecycle::{Barrier, CloseOutcome, CloseTag},
    session_close::codec::Reply as WorkspaceReply,
    session_startup::Gate,
};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum HideObservation {
    Pending,
    Hidden,
    TargetUnavailable,
    TimedOut,
}

pub(super) fn hide_observation(
    deadline: Instant,
    now: Instant,
    visibility: Option<(bool, bool)>,
) -> HideObservation {
    match visibility {
        None => HideObservation::TargetUnavailable,
        Some(_) if now >= deadline => HideObservation::TimedOut,
        Some((false, false)) => HideObservation::Hidden,
        Some(_) => HideObservation::Pending,
    }
}

#[cfg(any(test, target_os = "linux"))]
#[derive(Debug, PartialEq, Eq)]
pub(super) enum FallbackMap {
    Pending,
    Visible,
    Lost,
}

#[cfg(any(test, target_os = "linux"))]
pub(super) fn fallback_map(confirmed: bool, visible: bool, mapped: bool) -> FallbackMap {
    if visible && mapped {
        FallbackMap::Visible
    } else if confirmed {
        FallbackMap::Lost
    } else {
        FallbackMap::Pending
    }
}

#[cfg(test)]
#[test]
fn fallback_waits_for_both_native_flags_but_fails_on_loss_after_confirmation() {
    for (visible, mapped) in [(false, false), (true, false), (false, true)] {
        assert_eq!(fallback_map(false, visible, mapped), FallbackMap::Pending);
        assert_eq!(fallback_map(true, visible, mapped), FallbackMap::Lost);
    }
    assert_eq!(fallback_map(false, true, true), FallbackMap::Visible);
    assert_eq!(fallback_map(true, true, true), FallbackMap::Visible);
}

#[cfg(any(test, target_os = "linux"))]
#[derive(Default)]
pub(super) enum StatusClose {
    #[default]
    NotPresented,
    Presented,
    HiddenByClose,
}

#[cfg(any(test, target_os = "linux"))]
impl StatusClose {
    pub(super) fn presented(&mut self) {
        if matches!(self, Self::NotPresented) {
            *self = Self::Presented;
        }
    }

    pub(super) fn closed(&mut self, visibility: Option<(bool, bool)>) {
        if matches!(self, Self::Presented) && visibility == Some((false, false)) {
            *self = Self::HiddenByClose;
        }
    }

    pub(super) fn hidden(&self, visibility: Option<(bool, bool)>) -> bool {
        matches!(self, Self::HiddenByClose) && visibility == Some((false, false))
    }
}

// Core projects host Pending before the native hide barrier settles. Do not
// expose that authorization through an overlapping read or duplicate accept.
pub(crate) fn withhold_host_release(reply: &WorkspaceReply, confirmed: Option<&CloseTag>) -> bool {
    let state = match reply {
        WorkspaceReply::State(state)
        | WorkspaceReply::Attached(state)
        | WorkspaceReply::Connected { state, .. } => state,
        _ => return false,
    };
    state.close.as_ref().is_some_and(|close| {
        close.outcome == CloseOutcome::Accepted
            && close.host == Barrier::Pending
            && close.failure.is_none()
            && confirmed != Some(&close.tag)
    })
}

// Tauri serves embedded index.html at the root, where SvelteKit registers the workspace.
pub(super) const WORKSPACE_URL: &str = "tauri://localhost/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    BootstrapCommitted,
    BootstrapFinished,
    Requested,
    Navigation,
    MainResource,
    Committed,
    Finished,
}

const ORDER: &[Step] = &[
    Step::BootstrapCommitted,
    Step::BootstrapFinished,
    Step::Requested,
    Step::Navigation,
    Step::MainResource,
    Step::Committed,
    Step::Finished,
];

#[derive(PartialEq, Eq)]
enum StatusSignal {
    Waiting,
    Evaluating,
    Delivered,
}

#[cfg(any(test, target_os = "linux"))]
#[derive(Default)]
pub(super) struct StatusConnect {
    pending: bool,
    connected: bool,
}

#[cfg(any(test, target_os = "linux"))]
impl StatusConnect {
    // Ok(false) retains one decoded Connect, with no payload or model access.
    pub(super) fn admit(
        &mut self,
        evidence: &Evidence,
        exact: Result<(), ProtocolError>,
    ) -> Result<bool, ProtocolError> {
        exact?;
        if evidence.failed() {
            return Err(ProtocolError::Unavailable);
        }
        if self.pending || self.connected {
            return Err(ProtocolError::Busy);
        }
        match evidence.status_signal {
            StatusSignal::Waiting => Err(ProtocolError::Busy),
            StatusSignal::Evaluating => {
                self.pending = true;
                Ok(false)
            }
            StatusSignal::Delivered => Ok(true),
        }
    }

    pub(super) fn settle(
        &mut self,
        evidence: &Evidence,
        exact: Result<(), ProtocolError>,
    ) -> Option<Result<(), ProtocolError>> {
        if !self.pending {
            return None;
        }
        let result = if evidence.failed() {
            Err(ProtocolError::Unavailable)
        } else {
            exact
        };
        if result.is_ok() && !evidence.status_signaled() {
            return None;
        }
        self.pending = false;
        Some(result)
    }

    pub(super) fn pending(&self) -> bool {
        self.pending
    }

    pub(super) fn connected(&mut self) {
        self.connected = true;
    }

    pub(super) fn check_read(&self) -> Result<(), ProtocolError> {
        if !self.connected {
            return Err(ProtocolError::Busy);
        }
        Ok(())
    }
}

pub(super) struct Evidence {
    next: usize,
    started: bool,
    failed: bool,
    deadline: Instant,
    status_signal: StatusSignal,
    pub(super) gate: Gate,
}

impl Evidence {
    pub(super) fn new(deadline: Instant) -> Self {
        Self {
            next: 0,
            started: false,
            failed: false,
            deadline,
            status_signal: StatusSignal::Waiting,
            gate: Gate::new(deadline),
        }
    }

    pub(super) fn revoke(&mut self) -> bool {
        self.failed = true;
        self.gate.revoke();
        false
    }

    pub(super) fn failed(&self) -> bool {
        self.failed
    }

    pub(super) fn requested(&self) -> bool {
        self.next > 2
    }

    // Load evidence is not proof of the identity of an invoking document.
    pub(super) fn load_finished(&self) -> bool {
        !self.failed && self.next == ORDER.len()
    }

    pub(super) fn expire_unfinished(&mut self, now: Instant) {
        if !self.load_finished() && now >= self.deadline {
            self.revoke();
        }
    }

    #[cfg(any(test, target_os = "linux"))]
    pub(super) fn begin_status_signal(&mut self, now: Instant) -> bool {
        if !self.load_finished() || self.status_signal != StatusSignal::Waiting {
            return false;
        }
        if now >= self.deadline {
            return self.revoke();
        }
        self.status_signal = StatusSignal::Evaluating;
        true
    }

    #[cfg(any(test, target_os = "linux"))]
    pub(super) fn finish_status_signal(&mut self, exact: bool, now: Instant) -> bool {
        if !self.load_finished()
            || self.status_signal != StatusSignal::Evaluating
            || !exact
            || now >= self.deadline
        {
            return self.revoke();
        }
        self.status_signal = StatusSignal::Delivered;
        true
    }

    #[cfg(any(test, target_os = "linux"))]
    pub(super) fn status_signaled(&self) -> bool {
        self.load_finished() && self.status_signal == StatusSignal::Delivered
    }

    #[cfg(any(test, target_os = "linux"))]
    pub(super) fn expire_status_signal(&mut self, now: Instant) {
        if now >= self.deadline && !self.status_signaled() {
            self.revoke();
        }
    }

    pub(super) fn start(&mut self, now: Instant) -> bool {
        if self.failed || self.started || now >= self.deadline || !(3..=5).contains(&self.next) {
            return self.revoke();
        }
        self.started = true;
        true
    }

    pub(super) fn record(&mut self, step: Step, exact: bool, now: Instant) -> bool {
        if self.failed()
            || !exact
            || now >= self.deadline
            || ORDER.get(self.next) != Some(&step)
            || (step == Step::Committed && !self.started)
        {
            return self.revoke();
        }
        self.next += 1;
        if step == Step::Finished {
            self.gate.initial_load_finished(now);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_management::session_startup::{Code, Reply};
    use std::time::Duration;

    const ENROLL: &[u8] = br#"{"version":1,"operation":{"kind":"enroll","marker":"00000000000000000000000000000001"}}"#;

    #[test]
    fn status_close_requires_presentation_callback_and_live_hidden_observation() {
        let hidden = Some((false, false));
        let mut close = StatusClose::default();
        close.closed(hidden);
        close.presented();
        assert!(!close.hidden(hidden));

        for visibility in [
            None,
            Some((true, true)),
            Some((true, false)),
            Some((false, true)),
        ] {
            close.closed(visibility);
            assert!(!close.hidden(hidden));
        }

        close.closed(hidden);
        assert!(close.hidden(hidden));
        assert!(!close.hidden(None));
        assert!(!close.hidden(Some((true, true))));
        assert!(!close.hidden(Some((false, true))));
        assert!(!close.hidden(Some((true, false))));
    }

    #[test]
    fn queued_hide_needs_live_invisible_and_unmapped_observation_before_deadline() {
        let now = Instant::now();
        let deadline = now + Duration::from_millis(750);
        for flags in [(true, true), (false, true), (true, false)] {
            assert_eq!(
                hide_observation(deadline, now, Some(flags)),
                HideObservation::Pending
            );
        }
        assert_eq!(
            hide_observation(deadline, now, None),
            HideObservation::TargetUnavailable
        );
        let later = now + Duration::from_millis(10);
        assert_eq!(
            hide_observation(deadline, later, Some((false, false))),
            HideObservation::Hidden
        );
        for flags in [(true, true), (false, false)] {
            assert_eq!(
                hide_observation(deadline, deadline, Some(flags)),
                HideObservation::TimedOut
            );
        }
    }

    #[test]
    fn packaged_workspace_requests_the_root_route_not_the_asset_filename() {
        assert_eq!(WORKSPACE_URL, "tauri://localhost/");
        assert_eq!(tauri::Url::parse(WORKSPACE_URL).unwrap().path(), "/");
    }

    #[test]
    fn requires_exact_order_and_finish_before_enrollment() {
        let now = Instant::now();
        for start_at in 3..=5 {
            let mut evidence = Evidence::new(now + Duration::from_secs(1));
            for (index, step) in ORDER.iter().copied().enumerate() {
                assert_eq!(
                    evidence.gate.request(ENROLL, now),
                    Reply::Refused { code: Code::Busy }
                );
                if index == start_at {
                    assert!(evidence.start(now));
                }
                assert_eq!(evidence.requested(), index > 2);
                assert!(evidence.record(step, true, now));
            }
            assert_eq!(evidence.gate.request(ENROLL, now), Reply::Enrolled);
            assert!(!evidence.record(Step::Navigation, true, now));
            assert!(evidence.gate.take_delivery(now).is_none());
        }
    }

    #[test]
    fn status_load_requires_all_native_checkpoints_and_loses_evidence_on_reload() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(1);
        let mut evidence = Evidence::new(deadline);
        for step in ORDER.iter().copied() {
            assert!(!evidence.load_finished());
            if step == Step::Navigation {
                assert!(evidence.start(now));
            }
            assert!(evidence.record(step, true, now));
        }
        evidence.expire_unfinished(deadline);
        assert!(evidence.load_finished());
        assert!(!evidence.record(Step::Navigation, true, deadline));
        assert!(!evidence.load_finished());
    }

    #[test]
    fn status_handoff_waits_for_exact_load_and_is_one_shot() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(1);
        let mut evidence = Evidence::new(deadline);
        for step in ORDER.iter().copied() {
            assert!(!evidence.begin_status_signal(now));
            if step == Step::Navigation {
                assert!(evidence.start(now));
            }
            assert!(evidence.record(step, true, now));
        }
        assert!(!evidence.status_signaled());
        assert!(evidence.begin_status_signal(now));
        assert!(!evidence.status_signaled());
        assert!(!evidence.begin_status_signal(now));
        assert!(evidence.finish_status_signal(true, now));
        evidence.expire_status_signal(deadline);
        assert!(evidence.status_signaled());
        assert!(!evidence.begin_status_signal(now));
        assert!(!evidence.record(Step::Navigation, true, now));
        assert!(!evidence.status_signaled());
    }

    #[test]
    fn status_handoff_failure_revocation_and_timeout_never_reopen_the_gate() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(1);
        let loaded = || {
            let mut evidence = Evidence::new(deadline);
            for step in ORDER.iter().copied() {
                if step == Step::Navigation {
                    assert!(evidence.start(now));
                }
                assert!(evidence.record(step, true, now));
            }
            evidence
        };
        let mut unsignaled = loaded();
        assert!(!unsignaled.begin_status_signal(deadline));
        assert!(unsignaled.failed());
        for (exact, revoked, timed_out) in [
            (false, false, false),
            (true, true, false),
            (true, false, true),
        ] {
            let mut evidence = loaded();
            assert!(evidence.begin_status_signal(now));
            if revoked {
                evidence.revoke();
            }
            if timed_out {
                evidence.expire_status_signal(deadline);
            }
            let completed_at = if timed_out { deadline } else { now };
            assert!(!evidence.finish_status_signal(exact, completed_at));
            assert!(evidence.failed());
            assert!(!evidence.status_signaled());
            assert!(!evidence.begin_status_signal(now));
        }
    }

    fn loaded_status(now: Instant, deadline: Instant) -> Evidence {
        let mut evidence = Evidence::new(deadline);
        for step in ORDER.iter().copied() {
            if step == Step::Navigation {
                assert!(evidence.start(now));
            }
            assert!(evidence.record(step, true, now));
        }
        evidence
    }

    #[test]
    fn status_connect_admits_both_arrival_orders_without_early_reads() {
        for connect_first in [true, false] {
            let now = Instant::now();
            let mut evidence = loaded_status(now, now + Duration::from_secs(1));
            let mut connect = StatusConnect::default();
            assert!(matches!(
                connect.admit(&evidence, Ok(())),
                Err(ProtocolError::Busy)
            ));
            assert!(evidence.begin_status_signal(now));
            assert!(matches!(connect.check_read(), Err(ProtocolError::Busy)));
            assert!(matches!(
                connect.admit(&evidence, Err(ProtocolError::Unavailable)),
                Err(ProtocolError::Unavailable)
            ));
            assert!(!connect.pending());
            if connect_first {
                assert!(!connect.admit(&evidence, Ok(())).unwrap());
                assert!(connect.pending());
                assert!(connect.settle(&evidence, Ok(())).is_none());
                assert!(matches!(
                    connect.admit(&evidence, Ok(())),
                    Err(ProtocolError::Busy)
                ));
            }
            assert!(evidence.finish_status_signal(true, now));
            assert!(matches!(connect.check_read(), Err(ProtocolError::Busy)));
            if connect_first {
                assert!(matches!(
                    connect.admit(&evidence, Ok(())),
                    Err(ProtocolError::Busy)
                ));
                assert!(matches!(connect.settle(&evidence, Ok(())), Some(Ok(()))));
                assert!(connect.settle(&evidence, Ok(())).is_none());
            } else {
                assert!(connect.admit(&evidence, Ok(())).unwrap());
            }
            connect.connected();
            assert!(connect.check_read().is_ok());
            assert!(matches!(
                connect.admit(&evidence, Ok(())),
                Err(ProtocolError::Busy)
            ));
        }
    }

    #[test]
    fn status_pending_connect_refuses_failure_timeout_revocation_and_changed_identity() {
        for failure in ["evaluation", "timeout", "revoke", "caller", "presentation"] {
            let now = Instant::now();
            let deadline = now + Duration::from_secs(1);
            let mut evidence = loaded_status(now, deadline);
            let mut connect = StatusConnect::default();
            assert!(evidence.begin_status_signal(now));
            assert!(!connect.admit(&evidence, Ok(())).unwrap());
            let exact = match failure {
                "evaluation" => {
                    assert!(!evidence.finish_status_signal(false, now));
                    Ok(())
                }
                "timeout" => {
                    evidence.expire_status_signal(deadline);
                    assert!(!evidence.finish_status_signal(true, deadline));
                    Ok(())
                }
                "revoke" => {
                    assert!(evidence.finish_status_signal(true, now));
                    evidence.revoke();
                    Ok(())
                }
                "caller" => {
                    assert!(evidence.finish_status_signal(true, now));
                    Err(ProtocolError::Unavailable)
                }
                "presentation" => {
                    assert!(evidence.finish_status_signal(true, now));
                    Err(ProtocolError::Stale)
                }
                _ => unreachable!(),
            };
            let result = connect.settle(&evidence, exact);
            if failure == "presentation" {
                assert!(matches!(result, Some(Err(ProtocolError::Stale))));
            } else {
                assert!(matches!(result, Some(Err(ProtocolError::Unavailable))));
            }
            assert!(!connect.pending());
            assert!(connect.settle(&evidence, Ok(())).is_none());
            assert!(matches!(connect.check_read(), Err(ProtocolError::Busy)));
        }
    }

    #[test]
    fn status_load_timeout_and_wrong_response_cannot_be_repaired_by_exact_finish() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(1);
        for wrong_response in [false, true] {
            let mut evidence = Evidence::new(deadline);
            for step in ORDER[..4].iter().copied() {
                assert!(evidence.record(step, true, now));
            }
            assert!(evidence.start(now));
            if wrong_response {
                assert!(!evidence.record(Step::MainResource, false, now));
            } else {
                evidence.expire_unfinished(deadline);
            }
            assert!(evidence.failed());
            assert!(!evidence.record(Step::Finished, true, deadline));
            assert!(!evidence.load_finished());
        }
    }

    #[test]
    fn mismatch_missing_start_duplicate_and_expiry_permanently_refuse() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(1);
        for (position, event, exact, event_time) in [
            (0, Step::BootstrapCommitted, false, now),
            (1, Step::BootstrapCommitted, true, now),
            (3, Step::MainResource, true, now),
            (5, Step::Committed, true, now),
            (0, Step::BootstrapCommitted, true, deadline),
        ] {
            let mut evidence = Evidence::new(deadline);
            for step in ORDER[..position].iter().copied() {
                assert!(evidence.record(step, true, now));
            }
            assert!(!evidence.record(event, exact, event_time));
            assert!(!evidence.record(ORDER[position], true, now));
            assert_eq!(
                evidence.gate.request(ENROLL, now),
                Reply::Refused {
                    code: Code::Unavailable
                }
            );
        }
    }
}
