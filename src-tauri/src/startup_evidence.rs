//! Ordered native evidence for the first managed workspace load.
use std::time::Instant;

use crate::plugin_management::session_startup::Gate;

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

pub(super) struct Evidence {
    next: usize,
    started: bool,
    failed: bool,
    deadline: Instant,
    pub(super) gate: Gate,
}

impl Evidence {
    pub(super) fn new(deadline: Instant) -> Self {
        Self {
            next: 0,
            started: false,
            failed: false,
            deadline,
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
