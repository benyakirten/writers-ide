#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Navigation,
    LoadStarted,
    LoadFinished,
    Armed,
    SameUrlVeto,
    Survived,
}

#[derive(Default)]
pub struct Evidence {
    trace: Vec<Event>,
    marker: Option<String>,
    load_starts: u32,
    load_finishes: u32,
    failure: Option<&'static str>,
}

impl Evidence {
    fn advance(&mut self, previous: Option<Event>, next: Event) -> bool {
        if self.failure.is_some() {
            return false;
        }
        if self.trace.last().copied() != previous {
            return self.fail(match next {
                Event::Navigation => "unexpected navigation",
                Event::LoadStarted => "unexpected load start",
                Event::LoadFinished => "unexpected load finish",
                Event::Armed => "unexpected arm report",
                Event::SameUrlVeto => "unexpected repeat navigation",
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
        self.advance(Some(Event::Armed), Event::SameUrlVeto);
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
        self.advance(Some(Event::LoadStarted), Event::LoadFinished)
    }

    pub fn arm(&mut self, marker: String) -> bool {
        if marker.len() != 32 || !marker.bytes().all(|b| b.is_ascii_hexdigit()) {
            return self.fail("invalid marker format");
        }
        if !self.advance(Some(Event::LoadFinished), Event::Armed) {
            return false;
        }
        self.marker = Some(marker);
        true
    }

    pub fn survive(&mut self, marker: &str) -> bool {
        if self.marker.as_deref() != Some(marker) {
            return self.fail("survival marker did not match original");
        }
        self.advance(Some(Event::SameUrlVeto), Event::Survived)
    }

    pub fn verdict(&self) -> Result<(), &'static str> {
        if let Some(reason) = self.failure {
            return Err(reason);
        }
        if self.trace.last() != Some(&Event::Survived) {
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
