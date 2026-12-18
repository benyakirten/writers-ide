#[derive(Clone, Copy)]
pub enum Case {
    Installation,
    InstallationDenial,
}

impl Case {
    pub fn name(self) -> &'static str {
        match self {
            Self::Installation => "linux-policy-installation",
            Self::InstallationDenial => "linux-policy-installation-denial",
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

    pub struct Proof {
        expected: &'static [Event],
        next: usize,
        started: bool,
        failure: Option<&'static str>,
    }

    impl Proof {
        pub fn new(case: Case) -> Self {
            let expected: &'static [Event] = match case {
                Case::Installation => &EXPECTED,
                Case::InstallationDenial => &DENIAL_EXPECTED,
            };
            Self {
                expected,
                next: 0,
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
            if !exact
                || self.expected.get(self.next) != Some(&event)
                || (event == WorkspaceCommitted && !self.started)
            {
                return self.fail("unexpected or ambiguous evidence");
            }
            self.next += 1;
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
            &self.expected[..self.next]
        }

        pub fn verdict(&self) -> Result<(), &'static str> {
            if let Some(reason) = self.failure {
                Err(reason)
            } else if self.next != self.expected.len() {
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
    for args in [
        &[][..],
        &[allow, "extra"],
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
