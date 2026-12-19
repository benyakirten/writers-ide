#[derive(Clone, Copy)]
pub enum Case {
    Installation,
    InstallationDenial,
    StatusReadiness,
}

impl Case {
    pub fn name(self) -> &'static str {
        match self {
            Self::Installation => "linux-policy-installation",
            Self::InstallationDenial => "linux-policy-installation-denial",
            Self::StatusReadiness => "linux-status-readiness",
        }
    }
}

pub fn selected(mut args: impl Iterator<Item = impl AsRef<std::ffi::OsStr>>) -> Option<Case> {
    let first = args.next()?;
    if args.next().is_some() {
        return None;
    }
    match first.as_ref().to_str()? {
        "--case=linux-policy-installation" => Some(Case::Installation),
        "--case=linux-policy-installation-denial" => Some(Case::InstallationDenial),
        "--case=linux-status-readiness" => Some(Case::StatusReadiness),
        _ => None,
    }
}

#[cfg(not(target_os = "linux"))]
pub fn run(case: Case) -> ! {
    eprintln!(
        "case={} FAIL: Linux with WebKitGTK is required",
        case.name()
    );
    std::process::exit(2);
}

#[cfg(target_os = "linux")]
pub use native::run;
#[cfg(target_os = "linux")]
pub(crate) use native::StatusProbe;

#[cfg(any(target_os = "linux", test))]
mod proof {
    use super::Case;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Event {
        BootstrapCommitted,
        BootstrapFinished,
        PolicyInstalled,
        WorkspaceRequested,
        DirectNavigation,
        DirectMainResource,
        WorkspaceCommitted,
        WorkspaceFinished,
        UnexpectedEntryRequested,
        DirectUnexpectedNavigation,
        DirectIgnoreApplied,
        WaitingWithZeroAttempts,
        SignalRequested,
        EvaluationCompleted,
        ConnectReceived,
        ObservationComplete,
    }
    use Event::*;

    const EXPECTED: [Event; 9] = [
        BootstrapCommitted,
        BootstrapFinished,
        PolicyInstalled,
        WorkspaceRequested,
        DirectNavigation,
        DirectMainResource,
        WorkspaceCommitted,
        WorkspaceFinished,
        ObservationComplete,
    ];

    const DENIAL_EXPECTED: [Event; 7] = [
        BootstrapCommitted,
        BootstrapFinished,
        PolicyInstalled,
        UnexpectedEntryRequested,
        DirectUnexpectedNavigation,
        DirectIgnoreApplied,
        ObservationComplete,
    ];

    const STATUS_EXPECTED: [Event; 13] = [
        BootstrapCommitted,
        BootstrapFinished,
        PolicyInstalled,
        WorkspaceRequested,
        DirectNavigation,
        DirectMainResource,
        WorkspaceCommitted,
        WorkspaceFinished,
        WaitingWithZeroAttempts,
        SignalRequested,
        EvaluationCompleted,
        ConnectReceived,
        ObservationComplete,
    ];
    const STATUS_REQUEST_FIRST: [Event; 13] = {
        let mut order = STATUS_EXPECTED;
        order[10] = ConnectReceived;
        order[11] = EvaluationCompleted;
        order
    };

    pub struct Proof {
        expected: &'static [Event],
        trace: Vec<Event>,
        started: bool,
        failure: Option<&'static str>,
    }

    impl Proof {
        pub fn new(case: Case) -> Self {
            let expected: &'static [Event] = match case {
                Case::Installation => &EXPECTED,
                Case::InstallationDenial => &DENIAL_EXPECTED,
                Case::StatusReadiness => &STATUS_EXPECTED,
            };
            Self {
                expected,
                trace: Vec::new(),
                started: false,
                failure: None,
            }
        }

        pub fn fail(&mut self, reason: &'static str) -> bool {
            self.failure.get_or_insert(reason);
            false
        }

        pub fn record(&mut self, event: Event, exact: bool) -> bool {
            if self.failure.is_some() {
                return false;
            }
            if self.expected == STATUS_EXPECTED
                && event == ConnectReceived
                && self.trace.len() == 10
            {
                self.expected = &STATUS_REQUEST_FIRST;
            }
            if !exact
                || self.expected.get(self.trace.len()) != Some(&event)
                || (event == WorkspaceCommitted && !self.started)
            {
                return self.fail("unexpected or ambiguous evidence");
            }
            self.trace.push(event);
            true
        }

        pub fn start(&mut self) {
            if self.failure.is_some()
                || self.started
                || !matches!(
                    self.trace().last(),
                    Some(WorkspaceRequested | DirectNavigation | DirectMainResource)
                )
            {
                self.fail("unexpected load start");
            } else {
                self.started = true;
            }
        }

        pub fn trace(&self) -> &[Event] {
            &self.trace
        }

        pub fn verdict(&self) -> Result<(), &'static str> {
            if let Some(reason) = self.failure {
                Err(reason)
            } else if self.trace.len() != self.expected.len() {
                Err("incomplete evidence")
            } else {
                Ok(())
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn status_requires_both_observations_in_either_order() {
            for order in [STATUS_EXPECTED, STATUS_REQUEST_FIRST] {
                let mut proof = Proof::new(Case::StatusReadiness);
                for event in order {
                    assert!(proof.verdict().is_err());
                    assert!(proof.record(event, true));
                    if event == WorkspaceRequested {
                        proof.start();
                    }
                }
                assert_eq!(proof.trace(), order);
                assert_eq!(proof.verdict(), Ok(()));
            }
        }

        #[test]
        fn status_rejects_early_missing_mismatched_and_duplicate_observations() {
            for order in [STATUS_EXPECTED, STATUS_REQUEST_FIRST] {
                for index in 8..order.len() {
                    for invalid in [
                        None,
                        Some((order[index], false)),
                        Some((order[index - 1], true)),
                    ] {
                        let mut proof = Proof::new(Case::StatusReadiness);
                        for (i, event) in order.into_iter().enumerate() {
                            if i == index {
                                if let Some((event, exact)) = invalid {
                                    assert!(!proof.record(event, exact));
                                }
                            } else {
                                proof.record(event, true);
                            }
                            if event == WorkspaceRequested {
                                proof.start();
                            }
                        }
                        assert!(proof.verdict().is_err());
                    }
                }
            }
            let mut proof = Proof::new(Case::StatusReadiness);
            assert!(!proof.record(ConnectReceived, true));
            assert!(!proof.record(BootstrapCommitted, true));
        }

        #[test]
        fn only_complete_direct_evidence_passes() {
            for start_after in 3..=5 {
                let mut proof = Proof::new(Case::Installation);
                for (index, event) in EXPECTED.into_iter().enumerate() {
                    assert!(proof.verdict().is_err());
                    assert!(proof.record(event, true));
                    if index == start_after {
                        proof.start();
                    }
                }
                assert_eq!(proof.trace(), EXPECTED);
                assert_eq!(proof.verdict(), Ok(()));
                assert!(!proof.record(DirectNavigation, true));
                assert!(proof.verdict().is_err());
            }
        }

        #[test]
        fn denial_requires_exact_action_applied_ignore_and_completed_observation() {
            let mut proof = Proof::new(Case::InstallationDenial);
            for event in DENIAL_EXPECTED {
                assert!(proof.verdict().is_err());
                assert!(proof.record(event, true));
            }
            assert_eq!(proof.verdict(), Ok(()));
        }

        #[test]
        fn denial_rejects_ambiguous_actions_and_any_destination_activity() {
            for (invalid, exact) in [
                (DirectUnexpectedNavigation, false),
                (DirectIgnoreApplied, true),
                (DirectMainResource, true),
                (WorkspaceCommitted, true),
                (WorkspaceFinished, true),
            ] {
                let mut proof = Proof::new(Case::InstallationDenial);
                for event in &DENIAL_EXPECTED[..4] {
                    assert!(proof.record(*event, true));
                }
                assert!(!proof.record(invalid, exact));
                assert!(!proof.record(DirectUnexpectedNavigation, true));
                assert!(proof.verdict().is_err());
            }
            let mut proof = Proof::new(Case::InstallationDenial);
            for event in &DENIAL_EXPECTED[..6] {
                assert!(proof.record(*event, true));
            }
            proof.start();
            assert!(!proof.record(ObservationComplete, true));
            assert!(proof.verdict().is_err());
        }

        #[test]
        fn missing_mismatched_early_or_duplicate_evidence_latches_failure() {
            for index in 0..EXPECTED.len() {
                for invalid in [
                    None,
                    Some((EXPECTED[index], false)),
                    Some((EXPECTED[(index + 1) % EXPECTED.len()], true)),
                ] {
                    let mut proof = Proof::new(Case::Installation);
                    for (i, event) in EXPECTED.into_iter().enumerate() {
                        if i == index {
                            if let Some((event, exact)) = invalid {
                                assert!(!proof.record(event, exact));
                            }
                        } else {
                            proof.record(event, true);
                        }
                        if i == 3 {
                            proof.start();
                        }
                    }
                    assert!(proof.verdict().is_err());
                }
            }
            for starts in [0, 2] {
                let mut proof = Proof::new(Case::Installation);
                for event in EXPECTED {
                    proof.record(event, true);
                    if event == WorkspaceRequested {
                        for _ in 0..starts {
                            proof.start();
                        }
                    }
                }
                assert!(proof.verdict().is_err());
            }
        }
    }
}

#[cfg(test)]
#[test]
fn linux_policy_selector_is_exact_and_exclusive() {
    let allow = "--case=linux-policy-installation";
    let deny = "--case=linux-policy-installation-denial";
    assert!(matches!(
        selected([allow].into_iter()),
        Some(Case::Installation)
    ));
    assert!(matches!(
        selected([deny].into_iter()),
        Some(Case::InstallationDenial)
    ));
    let status = "--case=linux-status-readiness";
    assert!(matches!(
        selected([status].into_iter()),
        Some(Case::StatusReadiness)
    ));
    for args in [
        &[][..],
        &[allow, "extra"],
        &[status, "extra"],
        &["linux-status-readiness"],
        &["--case=linux-status-readiness-extra"],
        &[deny, allow],
        &["--case=linux-policy-installation-denial-extra"],
        &["linux-policy-installation-denial"],
        &["--case=enrollment-startup"],
        &["--case=linux-policy"],
    ] {
        assert!(selected(args.iter()).is_none());
    }
}

#[cfg(target_os = "linux")]
mod native;
