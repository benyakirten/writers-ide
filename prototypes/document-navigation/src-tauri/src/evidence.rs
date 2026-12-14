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
    PostVetoLoadFinished,
    Survived,
}

#[derive(Default, PartialEq, Eq)]
enum Mode {
    #[default]
    SameUrl,
    InitialRedirect,
    ChildFrame,
    ChildFrameCsp,
    PopupDenial,
}

#[derive(Default)]
pub struct Evidence {
    allow_post_veto_finish: bool,
    mode: Mode,
    trace: Vec<Event>,
    marker: Option<String>,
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

    pub fn popup_requested(&mut self, exact_candidate: bool) {
        if self.mode != Mode::PopupDenial || !exact_candidate {
            self.fail("unexpected popup");
            return;
        }
        self.advance(Some(Event::Armed), Event::PopupDenied);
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
                Event::PopupDenied => "unexpected popup order or duplicate popup",
                Event::Survived if self.mode == Mode::PopupDenial => {
                    "survival report without exactly one preceding native popup denial"
                }
                Event::Survived if self.mode == Mode::ChildFrameCsp => {
                    "survival report without exactly one preceding frame-src enforcement report"
                }
                Event::Survived => "survival report without exactly one preceding veto",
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
        let previous = if self.mode == Mode::InitialRedirect {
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
        if !self.trace.contains(&Event::Survived) {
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

#[cfg(test)]
#[path = "evidence_tests.rs"]
mod tests;
