use super::*;
use std::collections::HashSet;

// One display belongs to one confirmed activation and disappears with it.
#[derive(Default)]
pub(super) struct Display {
    analysis: Option<Analysis>,
    pending: Option<Completion>,
    shown: [Option<usize>; 2],
}

struct Analysis {
    snapshot: String,
    remaining: HashSet<usize>,
    result: Completion,
}

struct Completion {
    attempt: String,
    mode: Mode,
    generation: u64,
    expires: Instant,
}

impl Display {
    pub fn pin(
        &mut self,
        claim: &Claim,
        mode: Mode,
        generation: u64,
        expires: Instant,
        chapters: usize,
    ) {
        self.pending = None;
        self.analysis = Some(Analysis {
            snapshot: claim.id.clone(),
            remaining: (1..=chapters).collect(),
            result: Completion {
                attempt: claim.attempt.clone(),
                mode,
                generation,
                expires,
            },
        });
    }

    pub fn expire(&mut self, now: Instant) {
        if self
            .analysis
            .as_ref()
            .is_some_and(|a| now >= a.result.expires)
        {
            self.analysis = None;
        }
        if self.pending.as_ref().is_some_and(|p| now >= p.expires) {
            self.pending = None;
        }
    }

    pub fn admit(&mut self, snapshot: &str, chapter: usize) {
        if let Some(analysis) = self.analysis.as_mut().filter(|a| a.snapshot == snapshot) {
            analysis.remaining.remove(&chapter);
        }
    }

    pub fn fail(&mut self, snapshot: &str) {
        if self
            .analysis
            .as_ref()
            .is_some_and(|a| a.snapshot == snapshot)
        {
            self.analysis = None;
        }
    }

    pub fn settle(&mut self, snapshot: &str, success: bool) {
        if !success {
            self.fail(snapshot);
        }
    }
}

impl Turn<'_> {
    // Disposal always releases the handle. Only an explicit successful pass
    // leaves one small, non-readable record for the later display turn.
    pub(super) fn dispose(&mut self, reader: usize, claim: &Claim, completed: bool) -> Result<()> {
        self.lease(reader)?;
        let idle = !self.book.queue.busy(&claim.id);
        let operation = Operation::Dispose {
            snapshot_id: claim.id.clone(),
        };
        self.control(reader, &claim.request, operation)?;
        let display = self.book.clients.get_mut(&reader).ok_or(Code::Revoked)?;
        if display
            .analysis
            .as_ref()
            .is_some_and(|a| a.snapshot == claim.id && a.result.attempt == claim.attempt)
        {
            let analysis = display.analysis.take().unwrap();
            if completed && idle && analysis.remaining.is_empty() {
                display.pending = Some(analysis.result);
                return Ok(());
            }
        }
        if completed {
            return Err(Code::InvalidInput);
        }
        Ok(())
    }

    pub(super) fn publish(&mut self, reader: usize, attempt: &str, total: usize) -> Result<bool> {
        self.lease(reader)?;
        let display = self.book.clients.get_mut(&reader).ok_or(Code::Revoked)?;
        let pending = display.pending.as_ref().ok_or(Code::InvalidInput)?;
        if pending.attempt != attempt {
            return Err(Code::InvalidInput);
        }
        let result = display.pending.take().unwrap();
        let mode = result.mode;
        if !self.book.writer.visible(mode)
            || self.now >= result.expires
            || self.book.generations[mode as usize] != result.generation
        {
            return Ok(false);
        }
        display.shown[mode as usize] = Some(total);
        Ok(true)
    }

    pub(super) fn shown(&mut self, reader: usize, mode: Mode) -> Option<usize> {
        self.lease(reader).ok()?;
        if !self.book.writer.visible(mode) {
            return None;
        }
        self.book.clients[&reader].shown[mode as usize]
    }

    fn changed(&mut self, mode: Mode, outline: bool, ids: Option<&[String]>) {
        let version = &mut self.book.generations[mode as usize];
        *version += 1;
        for display in self.book.clients.values_mut() {
            display.shown[mode as usize] = None;
        }
        self.book.notices.notify(mode, *version, outline, ids);
    }

    // The generated writer edits chapter 3. Caret, layout, ordinary files and
    // provisional composition never enter this accepted-edit path.
    pub(super) fn edit(&mut self, text: &str) {
        assert!(self.book.chapters >= 3);
        self.book.draft = Some(text.into());
        self.changed(Mode::Live, false, Some(&[EDITED.into()]));
    }

    pub(super) fn record(&mut self) {
        assert!(matches!(self.book.writer, Writer::Idle));
        self.book.writer = Writer::Recording(self.book.draft.clone());
    }

    pub(super) fn confirm(&mut self) {
        let Writer::Recording(submitted) = std::mem::take(&mut self.book.writer) else {
            panic!("no recording")
        };
        if let Some(text) = submitted {
            self.book.owner.record_generated(&text);
            if self.book.draft.as_ref() == Some(&text) {
                self.book.draft = None;
            }
            self.changed(Mode::Recorded, false, Some(&[EDITED.into()]));
        }
    }

    pub(super) fn navigate(&mut self) {
        assert!(matches!(self.book.writer, Writer::Idle));
        self.book.writer = Writer::Moving;
    }

    pub(super) fn applied(&mut self, text: &str) {
        assert!(matches!(self.book.writer, Writer::Moving));
        self.book.owner.record_generated(text);
        self.book.draft = None;
        self.book.writer = Writer::Idle;
        for mode in [Mode::Live, Mode::Recorded] {
            self.changed(mode, true, None);
        }
    }

    pub(super) fn uncertain(&mut self) {
        self.book.writer = Writer::Uncertain;
    }
}

impl Writer {
    fn visible(&self, mode: Mode) -> bool {
        matches!(self, Self::Idle) || (matches!(self, Self::Recording(_)) && mode == Mode::Live)
    }
}
