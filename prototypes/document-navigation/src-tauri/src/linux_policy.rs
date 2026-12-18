const CASE: &str = "linux-policy-installation";

pub fn selected(mut args: impl Iterator<Item = impl AsRef<std::ffi::OsStr>>) -> bool {
    args.next()
        .is_some_and(|arg| arg.as_ref() == "--case=linux-policy-installation")
        && args.next().is_none()
}

#[cfg(not(target_os = "linux"))]
pub fn run() -> ! {
    eprintln!("case={CASE} FAIL: Linux with WebKitGTK is required");
    std::process::exit(2);
}

#[cfg(target_os = "linux")]
pub use native::run;

#[cfg(any(target_os = "linux", test))]
mod proof {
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

    #[derive(Default)]
    pub struct Proof {
        next: usize,
        started: bool,
        failure: Option<&'static str>,
    }

    impl Proof {
        pub fn fail(&mut self, reason: &'static str) -> bool {
            self.failure.get_or_insert(reason);
            false
        }

        pub fn record(&mut self, event: Event, exact: bool) -> bool {
            if self.failure.is_some() {
                return false;
            }
            if !exact
                || EXPECTED.get(self.next) != Some(&event)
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
            &EXPECTED[..self.next]
        }

        pub fn verdict(&self) -> Result<(), &'static str> {
            if let Some(reason) = self.failure {
                Err(reason)
            } else if self.next != EXPECTED.len() {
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
                let mut proof = Proof::default();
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
        fn missing_mismatched_early_or_duplicate_evidence_latches_failure() {
            for index in 0..EXPECTED.len() {
                for invalid in [
                    None,
                    Some((EXPECTED[index], false)),
                    Some((EXPECTED[(index + 1) % EXPECTED.len()], true)),
                ] {
                    let mut proof = Proof::default();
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
                let mut proof = Proof::default();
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
    assert!(selected(["--case=linux-policy-installation"].into_iter()));
    assert!(!selected(
        ["--case=linux-policy-installation", "extra"].into_iter()
    ));
    assert!(!selected(["--case=enrollment-startup"].into_iter()));
    assert!(!selected(["--case=linux-policy"].into_iter()));
}

#[cfg(target_os = "linux")]
mod native;
