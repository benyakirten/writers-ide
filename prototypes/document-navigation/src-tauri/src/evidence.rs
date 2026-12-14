#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Navigation,
    LoadStarted,
    LoadFinished,
    Armed,
    SameUrlVeto,
    RedirectVeto,
    PostVetoLoadFinished,
    Survived,
}

#[derive(Default)]
pub struct Evidence {
    allow_post_veto_finish: bool,
    initial_redirect: bool,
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
            initial_redirect: true,
            ..Self::default()
        }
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
        if self.initial_redirect {
            return self.fail("unexpected repeat navigation");
        }
        self.advance(Some(Event::Armed), Event::SameUrlVeto);
        false
    }

    pub fn redirect_destination(&mut self) -> bool {
        if !self.initial_redirect {
            return self.fail("unexpected redirect navigation");
        }
        self.advance(Some(Event::LoadFinished), Event::RedirectVeto);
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
            (self.initial_redirect, previous),
            (true, Some(Event::RedirectVeto)) | (false, Some(Event::SameUrlVeto | Event::Survived))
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
        let previous = if self.initial_redirect {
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
        let previous = if self.initial_redirect {
            Event::Armed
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
