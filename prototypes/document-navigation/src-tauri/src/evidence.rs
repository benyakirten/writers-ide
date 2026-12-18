#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Navigation,
    LoadStarted,
    LoadFinished,
    Armed,
    SameUrlVeto,
    RedirectVeto,
    ChildFrameVeto,
    FrameSrcEnforced,
    PopupDenied,
    ClickReady,
    TrustedClickReported,
    PostVetoLoadFinished,
    Survived,
    ReplacementNavigation,
    ReplacementLoadStarted,
    ReplacementLoadFinished,
    ReplacementReady,
    DeliveryAttempted,
    ChallengeAccepted,
    ChallengeRefused,
}

#[derive(Default, PartialEq, Eq)]
enum Mode {
    #[default]
    SameUrl,
    InitialRedirect,
    ChildFrame,
    ChildFrameCsp,
    PopupDenial,
    PopupDenialClick,
    ContinuityOriginal,
    ContinuityReplacement,
}

pub enum ContinuityAction {
    AcknowledgeEnrollment,
    Deliver(String),
    Observe,
}

#[derive(Default)]
pub struct Evidence {
    allow_post_veto_finish: bool,
    mode: Mode,
    trace: Vec<Event>,
    marker: Option<String>,
    challenge: Option<String>,
    replacement_marker: Option<String>,
    load_starts: u32,
    load_finishes: u32,
    failure: Option<&'static str>,
}

impl Evidence {
    pub fn new(allow_post_veto_finish: bool) -> Self {
        Self {
            allow_post_veto_finish,
            ..Self::default()
        }
    }

    pub fn initial_redirect(allow_post_veto_finish: bool) -> Self {
        Self {
            allow_post_veto_finish,
            mode: Mode::InitialRedirect,
            ..Self::default()
        }
    }

    pub fn child_frame() -> Self {
        Self {
            mode: Mode::ChildFrame,
            ..Self::default()
        }
    }

    pub fn child_frame_csp() -> Self {
        Self {
            mode: Mode::ChildFrameCsp,
            ..Self::default()
        }
    }

    pub fn popup_denial() -> Self {
        Self {
            mode: Mode::PopupDenial,
            ..Self::default()
        }
    }

    pub fn popup_denial_click() -> Self {
        Self {
            mode: Mode::PopupDenialClick,
            ..Self::default()
        }
    }

    pub fn continuity(replace: bool) -> Self {
        Self {
            mode: if replace {
                Mode::ContinuityReplacement
            } else {
                Mode::ContinuityOriginal
            },
            ..Self::default()
        }
    }

    pub fn replacement_navigation(&mut self) -> bool {
        if self.mode != Mode::ContinuityReplacement {
            return self.fail("unexpected replacement navigation");
        }
        self.advance(Some(Event::Armed), Event::ReplacementNavigation)
    }

    pub fn replacement_load(&mut self, started: bool) -> bool {
        if started {
            self.load_starts = self.load_starts.saturating_add(1);
            self.advance(
                Some(Event::ReplacementNavigation),
                Event::ReplacementLoadStarted,
            )
        } else {
            self.load_finishes = self.load_finishes.saturating_add(1);
            self.advance(
                Some(Event::ReplacementLoadStarted),
                Event::ReplacementLoadFinished,
            )
        }
    }

    pub fn continuity_report(
        &mut self,
        stage: &str,
        value: String,
        replacement_caller: bool,
        issue: impl FnOnce() -> Option<String>,
    ) -> Result<ContinuityAction, &'static str> {
        let replace = self.mode == Mode::ContinuityReplacement;
        let action = match (stage, replacement_caller) {
            ("continuity-enroll", false) => {
                if !valid_continuity_value(&value) || !self.arm(value) {
                    return self.reject("original enrollment rejected");
                }
                let Some(challenge) = issue().filter(|value| valid_continuity_value(value)) else {
                    return self.reject("challenge generation failed");
                };
                self.challenge = Some(challenge);
                if replace {
                    ContinuityAction::AcknowledgeEnrollment
                } else {
                    return self.delivery(Event::Armed);
                }
            }
            ("continuity-ready", true) if replace => {
                if !valid_continuity_value(&value) || self.marker.as_deref() == Some(&value) {
                    return self.reject("replacement marker was not fresh");
                }
                if !self.advance(
                    Some(Event::ReplacementLoadFinished),
                    Event::ReplacementReady,
                ) {
                    return Err("replacement readiness rejected");
                }
                self.replacement_marker = Some(value);
                return self.delivery(Event::ReplacementReady);
            }
            ("continuity-accepted", false) if !replace => {
                let Some((marker, challenge)) = value.split_once(':') else {
                    return self.reject("invalid challenge response");
                };
                if self.marker.as_deref() != Some(marker)
                    || self.challenge.as_deref() != Some(challenge)
                {
                    return self.reject("challenge response did not match enrollment");
                }
                if !self.advance(Some(Event::DeliveryAttempted), Event::ChallengeAccepted) {
                    return Err("challenge acceptance rejected");
                }
                ContinuityAction::Observe
            }
            ("continuity-refused", true) if replace => {
                if self.replacement_marker.as_deref() != Some(&value) {
                    return self.reject("refusal did not match fresh replacement");
                }
                if !self.advance(Some(Event::DeliveryAttempted), Event::ChallengeRefused) {
                    return Err("challenge refusal rejected");
                }
                ContinuityAction::Observe
            }
            _ => return self.reject("unexpected continuity report"),
        };
        Ok(action)
    }

    fn reject<T>(&mut self, reason: &'static str) -> Result<T, &'static str> {
        self.fail(reason);
        Err(reason)
    }

    fn delivery(&mut self, previous: Event) -> Result<ContinuityAction, &'static str> {
        if !self.advance(Some(previous), Event::DeliveryAttempted) {
            return Err("challenge delivery rejected");
        }
        let (Some(marker), Some(challenge)) = (&self.marker, &self.challenge) else {
            return self.reject("missing original enrollment");
        };
        // Both values are fixed-length lowercase hex, not interpolated arbitrary JS.
        let script = format!("window.continuityProbe.deliver('{marker}')?.('{challenge}')");
        Ok(ContinuityAction::Deliver(script))
    }

    pub fn click_ready(&mut self, marker: &str) -> bool {
        if self.mode != Mode::PopupDenialClick || self.marker.as_deref() != Some(marker) {
            return self.fail("unexpected click readiness report");
        }
        self.advance(Some(Event::Armed), Event::ClickReady)
    }

    pub fn trusted_click(&mut self, marker: &str) -> bool {
        if self.mode != Mode::PopupDenialClick || self.marker.as_deref() != Some(marker) {
            return self.fail("unexpected trusted click report");
        }
        if self.trace.contains(&Event::TrustedClickReported) {
            return self.fail("duplicate trusted click report");
        }
        self.advance(
            self.click_predecessor(Event::PopupDenied),
            Event::TrustedClickReported,
        )
    }

    // Native callback delivery and frontend IPC need not arrive in trigger order.
    fn click_predecessor(&self, other: Event) -> Option<Event> {
        if self.trace.last() == Some(&other) {
            Some(other)
        } else {
            Some(Event::ClickReady)
        }
    }

    pub fn popup_requested(&mut self, exact_candidate: bool) {
        if !exact_candidate {
            self.fail("unexpected popup");
            return;
        }
        let previous = match self.mode {
            Mode::PopupDenial => Some(Event::Armed),
            Mode::PopupDenialClick => self.click_predecessor(Event::TrustedClickReported),
            _ => {
                self.fail("unexpected popup");
                return;
            }
        };
        if self.mode == Mode::PopupDenialClick && self.trace.contains(&Event::PopupDenied) {
            self.fail("duplicate popup denial");
            return;
        }
        self.advance(previous, Event::PopupDenied);
    }

    pub fn frame_src_enforced(&mut self, exact_candidate: bool) -> bool {
        if self.mode != Mode::ChildFrameCsp || !exact_candidate {
            return self.fail("unexpected frame-src enforcement report");
        }
        self.advance(Some(Event::Armed), Event::FrameSrcEnforced)
    }

    fn advance(&mut self, previous: Option<Event>, next: Event) -> bool {
        if self.failure.is_some() {
            return false;
        }
        if self.trace.last().copied() != previous {
            return self.fail(match next {
                Event::Navigation => "unexpected navigation",
                Event::LoadStarted => "unexpected load start",
                Event::LoadFinished | Event::PostVetoLoadFinished => "unexpected load finish",
                Event::Armed => "unexpected arm report",
                Event::SameUrlVeto => "unexpected repeat navigation",
                Event::RedirectVeto => "unexpected redirect navigation",
                Event::ChildFrameVeto => "unexpected child-frame navigation",
                Event::FrameSrcEnforced => "unexpected frame-src enforcement report",
                Event::ClickReady => "unexpected click readiness order or duplicate readiness",
                Event::TrustedClickReported => "unexpected trusted click order or duplicate click",
                Event::PopupDenied => "unexpected popup order or duplicate popup",
                Event::Survived if self.mode == Mode::PopupDenial => {
                    "survival report without exactly one preceding native popup denial"
                }
                Event::Survived if self.mode == Mode::ChildFrameCsp => {
                    "survival report without exactly one preceding frame-src enforcement report"
                }
                Event::Survived => "survival report without exactly one preceding veto",
                Event::ReplacementNavigation
                | Event::ReplacementLoadStarted
                | Event::ReplacementLoadFinished
                | Event::ReplacementReady
                | Event::DeliveryAttempted
                | Event::ChallengeAccepted
                | Event::ChallengeRefused => "unexpected continuity event order",
            });
        }
        self.trace.push(next);
        true
    }

    pub fn fail(&mut self, reason: &'static str) -> bool {
        self.failure.get_or_insert(reason);
        false
    }

    pub fn navigation(&mut self, exact_url: bool) -> bool {
        if !exact_url {
            return self.fail("unexpected navigation URL");
        }
        if self.trace.is_empty() {
            return self.advance(None, Event::Navigation);
        }
        if self.mode != Mode::SameUrl {
            return self.fail("unexpected repeat navigation");
        }
        self.advance(Some(Event::Armed), Event::SameUrlVeto);
        false
    }

    pub fn redirect_destination(&mut self) -> bool {
        if self.mode != Mode::InitialRedirect {
            return self.fail("unexpected redirect navigation");
        }
        self.advance(Some(Event::LoadFinished), Event::RedirectVeto);
        false
    }

    pub fn child_destination(&mut self) -> bool {
        if self.mode != Mode::ChildFrame {
            return self.fail("unexpected child-frame navigation");
        }
        self.advance(Some(Event::Armed), Event::ChildFrameVeto);
        false
    }

    pub fn load(&mut self, exact_url: bool, started: bool) -> bool {
        let count = if started {
            &mut self.load_starts
        } else {
            &mut self.load_finishes
        };
        *count = count.saturating_add(1);
        if !exact_url {
            return self.fail("unexpected load URL");
        }
        if started {
            return self.advance(Some(Event::Navigation), Event::LoadStarted);
        }
        let previous = self.trace.last().copied();
        // Wry forwards Windows NavigationCompleted regardless of status. For
        // initial redirects, accept it only between the veto and the arm report.
        let after_veto = matches!(
            (&self.mode, previous),
            (Mode::InitialRedirect, Some(Event::RedirectVeto))
                | (Mode::SameUrl, Some(Event::SameUrlVeto | Event::Survived))
        );
        if self.allow_post_veto_finish && self.load_counts() == (1, 2) && after_veto {
            return self.advance(previous, Event::PostVetoLoadFinished);
        }
        self.advance(Some(Event::LoadStarted), Event::LoadFinished)
    }

    pub fn arm(&mut self, marker: String) -> bool {
        if marker.len() != 32 || !marker.bytes().all(|b| b.is_ascii_hexdigit()) {
            return self.fail("invalid marker format");
        }
        let previous = if self.mode == Mode::InitialRedirect {
            if self.trace.last() == Some(&Event::PostVetoLoadFinished) {
                Event::PostVetoLoadFinished
            } else {
                Event::RedirectVeto
            }
        } else {
            Event::LoadFinished
        };
        if !self.advance(Some(previous), Event::Armed) {
            return false;
        }
        self.marker = Some(marker);
        true
    }

    pub fn survive(&mut self, marker: &str) -> bool {
        if self.marker.as_deref() != Some(marker) {
            return self.fail("survival marker did not match original");
        }
        let previous = if self.mode == Mode::PopupDenialClick {
            return match self.trace.as_slice() {
                [.., Event::ClickReady, Event::PopupDenied, Event::TrustedClickReported] => {
                    self.advance(Some(Event::TrustedClickReported), Event::Survived)
                }
                [.., Event::ClickReady, Event::TrustedClickReported, Event::PopupDenied] => {
                    self.advance(Some(Event::PopupDenied), Event::Survived)
                }
                _ => self.fail(
                    "survival report requires one trusted click report and one native popup denial",
                ),
            };
        } else if self.mode == Mode::InitialRedirect {
            Event::Armed
        } else if self.mode == Mode::ChildFrame {
            Event::ChildFrameVeto
        } else if self.mode == Mode::ChildFrameCsp {
            Event::FrameSrcEnforced
        } else if self.mode == Mode::PopupDenial {
            Event::PopupDenied
        } else if self.trace.last() == Some(&Event::PostVetoLoadFinished)
            && !self.trace.contains(&Event::Survived)
        {
            Event::PostVetoLoadFinished
        } else {
            Event::SameUrlVeto
        };
        self.advance(Some(previous), Event::Survived)
    }

    pub fn verdict(&self) -> Result<(), &'static str> {
        if let Some(reason) = self.failure {
            return Err(reason);
        }
        let terminal = match self.mode {
            Mode::ContinuityOriginal => Event::ChallengeAccepted,
            Mode::ContinuityReplacement => Event::ChallengeRefused,
            _ => Event::Survived,
        };
        if !self.trace.contains(&terminal) {
            return Err("incomplete evidence");
        }
        Ok(())
    }

    pub fn load_counts(&self) -> (u32, u32) {
        (self.load_starts, self.load_finishes)
    }

    pub fn trace(&self) -> &[Event] {
        &self.trace
    }
}

fn valid_continuity_value(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
#[path = "continuity_tests.rs"]
mod continuity_tests;

#[cfg(test)]
#[path = "evidence_tests.rs"]
mod tests;
