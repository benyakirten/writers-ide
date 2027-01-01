//! Connect the two role-specific control channels to trusted capture-owner transitions.
use super::*;
use crate::local_project::Sample;
use crate::plugin_native::capture::{data::authored, owner::Owner, wire::Operation};
use std::{collections::HashSet, sync::Arc};
use tauri::ipc::{Channel, InvokeBody};

type Notice = (Channel<Value>, Value);

struct Checkpoint {
    mode: Mode,
    sequence: Option<u64>,
    mutations: usize,
    total: u64,
    git_reads: usize,
}

impl Checkpoint {
    const fn live(sequence: u64, mutations: usize, total: u64, git_reads: usize) -> Self {
        Self {
            mode: Mode::Live,
            sequence: Some(sequence),
            mutations,
            total,
            git_reads,
        }
    }

    const fn recorded(mutations: usize, total: u64, git_reads: usize) -> Self {
        Self {
            mode: Mode::Recorded,
            sequence: None,
            mutations,
            total,
            git_reads,
        }
    }

    fn matches_pin(&self, sequence: Option<u64>, mutations: usize) -> bool {
        self.sequence == sequence && self.mutations == mutations
    }

    fn cold(&self) -> bool {
        self.mutations == 0 && matches!(self.sequence, None | Some(0))
    }

    fn matches_read(&self, number: usize, body: &[u8]) -> bool {
        match self.mutations {
            7 | 9 => number == 101 && body == authored::blank(),
            5 | 6 | 8 => false,
            _ => (self.cold() || number == 42) && body == authored::generated(self.text(number)),
        }
    }

    fn matches_display(
        &self,
        mode: Mode,
        total: Option<u64>,
        reads: usize,
        git_reads: usize,
    ) -> bool {
        let expected_reads = match self.mutations {
            5 | 6 | 8 => 0,
            _ if self.cold() => 100,
            _ => 1,
        };
        self.mode == mode
            && total == Some(self.total)
            && self.recount() == self.total
            && reads == expected_reads
            && git_reads == self.git_reads
    }

    fn text(&self, number: usize) -> String {
        if number == 42 {
            return match (self.sequence, self.mutations) {
                (Some(0) | None, 0) => "Chapter 42",
                (Some(1), 0) | (None, 1) | (_, 3) => "Chapter 42 extra",
                (Some(2), 1) | (_, 2 | 4..=9) => "Chapter 42 extra again",
                _ => unreachable!("unexpected scripted checkpoint"),
            }
            .into();
        }
        if number == 101 {
            return String::new();
        }
        format!("Chapter {number}")
    }

    // Each generated body is one paragraph. Never count a cached or delivered body here.
    fn recount(&self) -> u64 {
        let chapters = if matches!(self.mutations, 7 | 9) {
            101
        } else {
            100
        };
        (1..=chapters)
            .map(|number| self.text(number).split_whitespace().count() as u64)
            .sum()
    }
}

const CHECKPOINTS: [Checkpoint; 20] = [
    Checkpoint::live(0, 0, 200, 100),
    Checkpoint::recorded(0, 200, 200),
    Checkpoint::live(1, 0, 201, 200),
    Checkpoint::live(2, 1, 202, 200),
    Checkpoint::recorded(1, 201, 201),
    Checkpoint::recorded(2, 202, 202),
    Checkpoint::live(3, 3, 201, 203),
    Checkpoint::recorded(3, 201, 204),
    Checkpoint::live(4, 4, 202, 205),
    Checkpoint::recorded(4, 202, 206),
    Checkpoint::live(5, 5, 202, 206),
    Checkpoint::recorded(5, 202, 206),
    Checkpoint::live(6, 6, 202, 206),
    Checkpoint::recorded(6, 202, 206),
    Checkpoint::live(7, 7, 202, 207),
    Checkpoint::recorded(7, 202, 208),
    Checkpoint::live(8, 8, 202, 208),
    Checkpoint::recorded(8, 202, 208),
    Checkpoint::live(9, 9, 202, 209),
    Checkpoint::recorded(9, 202, 210),
];

pub(in crate::plugin_native::capture) struct Delivery {
    pub reply: Value,
    pub notice: Option<Notice>,
    pub receipt: Option<oneshot::Receiver<Result<()>>>,
}

impl Delivery {
    fn ack() -> Self {
        Self {
            reply: json!({"v":1,"result":null}),
            notice: None,
            receipt: None,
        }
    }
}

pub(in crate::plugin_native::capture) struct Runtime {
    pub sample: Arc<Sample>,
    pub measure: Option<Benchmark>,
    pub writer: Option<writer::ProjectWriter>,
    pub ended: bool,
    pub denied: bool,
    pub failed: bool,
    closed: bool,
    lane: Lane,
    display: Option<Channel<Value>>,
    hints: Option<Channel<Value>>,
    mutations: usize,
    history: writer::History,
    consumer_reads: usize,
    loads: usize,
    reads: HashSet<String>,
    shown: usize,
    total: Option<u64>,
    git_reads: usize,
}

impl Runtime {
    pub fn new(sample: Sample) -> Self {
        Self {
            sample: Arc::new(sample),
            measure: None,
            writer: None,
            ended: false,
            denied: false,
            failed: false,
            closed: false,
            lane: Lane::default(),
            display: None,
            hints: None,
            mutations: 0,
            history: writer::History::default(),
            consumer_reads: 0,
            loads: 0,
            reads: HashSet::new(),
            shown: 0,
            total: None,
            git_reads: 0,
        }
    }

    pub fn measured(sample: Sample, trial: Trial, manuscript: bool) -> Result<Self> {
        let measure = Benchmark::new(&sample, trial, manuscript)?;
        let mut runtime = Self::new(sample);
        runtime.measure = Some(measure);
        Ok(runtime)
    }

    pub fn terminal(&self) -> bool {
        self.ready()
            && self.lane.lease.is_some()
            && self.lane.stopped.is_none()
            && self.lane.pass.is_none()
            && self.lane.outstanding.is_none()
            && self.lane.pending.is_empty()
    }

    pub fn signal(&mut self) -> Option<(Channel<Value>, Value)> {
        let notice = self.measure.as_mut()?.signal.take()?;
        let channel = match notice["measure"].as_str() {
            Some("cancel") => &self.hints,
            Some("start" | "drained") => &self.display,
            _ => {
                self.failed = true;
                return None;
            }
        };
        self.failed |= channel.is_none();
        Some((channel.clone()?, notice))
    }

    pub fn ready(&self) -> bool {
        self.display.is_some()
            && self
                .writer
                .as_ref()
                .is_some_and(writer::ProjectWriter::loaded_initial)
            && !self.failed
            && !self.closing()
    }

    pub fn closing(&self) -> bool {
        self.writer
            .as_ref()
            .is_some_and(writer::ProjectWriter::is_closed)
    }

    pub fn passed(&self, claims: usize) -> bool {
        if !self.closed || self.failed || !self.denied || !self.ended || self.loads != 1 {
            return false;
        }
        if let Some(measure) = &self.measure {
            return self.mutations == measure.records()
                && measure.counts(claims, self.consumer_reads, self.git_reads);
        }
        self.mutations == 9
            && self.history.complete()
            && claims == CHECKPOINTS.len()
            && self.shown == CHECKPOINTS.len()
            && self.consumer_reads == 212
            && self.git_reads == 210
    }

    pub fn poll(&mut self, now: Instant) {
        if let Some(writer) = &mut self.writer {
            writer.expire(now);
        }
        if !self.closing() {
            // Expiry before delivery discards the pass, not the writer. A lost
            // acknowledgement still stops the lane and fails the scenario.
            let _ = self.lane.poll(now);
            self.failed |= self.lane.stopped.is_some();
        }
    }

    pub fn retire(&mut self) -> [Option<Channel<Value>>; 2] {
        self.lane.stop(Code::Revoked);
        [self.display.take(), self.hints.take()]
    }

    pub fn writer(&mut self) -> Result<&mut writer::ProjectWriter> {
        self.writer.as_mut().ok_or(Code::Revoked)
    }

    pub fn admit(&mut self, body: &InvokeBody, now: Instant) -> Result<writer::Request> {
        let request = wire::writer(body)?;
        if let Some(measure) = &self.measure {
            measure.validate_writer(&request, &self.sample.initial, self.loads)?;
        }
        let request = self.writer()?.admit(request, now)?;
        if let Some(id) = request.chapter_id() {
            self.loads += 1;
            self.failed |= id != self.sample.initial;
        }
        if request.is_mutation() {
            self.mutations += 1;
            // A pass may still be reading its old pin. Check the accumulated
            // mutations at the next pin instead of rejecting this writer.
            if let Some(measure) = &mut self.measure {
                measure.record(now);
            } else if self.lane.pass.is_none() {
                self.failed |= CHECKPOINTS
                    .get(self.shown)
                    .is_none_or(|next| next.mutations != self.mutations);
            }
        }
        if request.is_close() {
            self.git_reads = self.writer()?.reads().unwrap_or_default();
            self.failed |= self.lane.pass.is_some()
                || self.lane.outstanding.is_some()
                || !self.lane.pending.is_empty();
        }
        Ok(request)
    }

    pub fn settle(&mut self, done: writer::Completion, now: Instant) -> Result<Vec<u8>> {
        let close = done.is_close();
        self.failed |= !done.verify_history(&self.sample, &mut self.history, self.mutations);
        let reply = self.writer()?.settle(done, now)?;
        if let Some(measure) = &mut self.measure {
            measure.settled(now)?;
        }
        self.closed = close;
        Ok(reply)
    }

    fn hint(&mut self, now: Instant) -> Result<Delivery> {
        let mut delivery = Delivery::ack();
        if let Some(message) = self.lane.hint(now)? {
            delivery.notice = Some((self.hints.clone().ok_or(Code::Revoked)?, message));
        }
        Ok(delivery)
    }

    pub fn display(
        &mut self,
        session: &str,
        body: &InvokeBody,
        channel: Option<&Channel<Value>>,
        now: Instant,
    ) -> Result<Delivery> {
        let op = wire::display(body, session)?;
        let shown = match &op {
            Display::Received {
                outcome: Outcome::Shown,
                ..
            } if self.measure.is_none() => Some(self.lane.current(now)?.mode),
            _ => None,
        };
        self.lane
            .handle_display(op, now, self.measure.as_mut(), self.mutations)?;
        if let Some(channel) = channel {
            self.display = Some(channel.clone());
        }
        if let Some(mode) = shown {
            let git_reads = self.writer()?.reads()?;
            let total = self.total.take();
            self.failed |= CHECKPOINTS.get(self.shown).is_none_or(|expected| {
                !expected.matches_display(mode, total, self.reads.len(), git_reads)
            });
            self.shown += 1;
        }
        self.hint(now)
    }

    pub fn counter(
        &mut self,
        reader: &mut Reader,
        session: &str,
        body: &InvokeBody,
        channel: Option<&Channel<Value>>,
        now: Instant,
    ) -> Result<Delivery> {
        let (credential, op) = wire::counter(body, session)?;
        let bind = matches!(op, Counter::Bind {});
        let total = match op {
            Counter::Complete { total, .. } => Some(total),
            _ => None,
        };
        let result = self
            .lane
            .handle_counter(reader, &credential, op, now, self.measure.as_mut());
        let effect = match result {
            Err(Code::PermissionDenied) if bind && !reader.content_granted => {
                self.denied = true;
                return Err(Code::PermissionDenied);
            }
            result => result?,
        };
        if let Some(channel) = channel {
            self.hints = Some(channel.clone());
        }
        match effect {
            Effect::Ack => self.hint(now),
            Effect::Begun(reply) => {
                self.reads.clear();
                Ok(Delivery {
                    reply,
                    ..Delivery::ack()
                })
            }
            Effect::Deliver(message, receipt) => {
                if self.measure.is_none() {
                    self.total = total;
                }
                let display = self.display.clone().ok_or(Code::Revoked)?;
                Ok(Delivery {
                    notice: Some((display, message)),
                    receipt: Some(receipt),
                    ..Delivery::ack()
                })
            }
        }
    }

    pub fn admitted(
        &mut self,
        request: &str,
        live: bool,
        attempt: &str,
        now: Instant,
    ) -> Result<()> {
        let mode = if live { Mode::Live } else { Mode::Recorded };
        self.lane.current(now)?.admitted(request, mode, attempt)
    }

    pub fn pin(
        &mut self,
        owner: &mut Owner,
        session: &str,
        attempt: &str,
        position: &str,
        sequence: Option<u64>,
        now: Instant,
    ) -> Result<()> {
        let result = owner.pin_source(attempt, sequence, now, |_, _| {
            self.lane
                .current(now)?
                .pinned(attempt, position, sequence)?;
            self.writer()?.baseline(session, position)
        });
        if let Some(measure) = &mut self.measure {
            result?;
            return measure.pin(sequence, self.mutations);
        }
        if result.is_ok() {
            self.failed |= CHECKPOINTS
                .get(self.shown)
                .is_none_or(|expected| !expected.matches_pin(sequence, self.mutations));
        }
        result
    }

    pub fn control(
        &mut self,
        owner: &mut Owner,
        reader: &mut Reader,
        msg: super::super::wire::Consumer,
        now: Instant,
    ) -> Result<()> {
        let snapshot = match &msg.operation {
            Operation::Claim { snapshot_id } | Operation::Dispose { snapshot_id } => {
                snapshot_id.clone()
            }
            _ => return owner.control(reader, msg, now),
        };
        let claim = matches!(msg.operation, Operation::Claim { .. });
        let request = msg.request_id.clone();
        // A failed pass loses its snapshot ID. Verify the pair before disposal
        // removes the owner's slot, then check removal before recording it.
        let interrupted =
            !claim
                && self
                    .measure
                    .as_ref()
                    .is_some_and(|m| m.trial == Trial::Cancel)
                && self.lane.pass.as_ref().is_some_and(|pass| {
                    pass.request == request && matches!(pass.phase, Phase::Failed)
                })
                && owner.claimed(&request, &snapshot).is_ok();
        owner.control(reader, msg, now)?;
        if !claim
            && self
                .lane
                .pass
                .as_ref()
                .is_none_or(|pass| pass.request != request)
        {
            return Ok(());
        }
        let pass = self.lane.current(now)?;
        if pass.request != request {
            return Err(Code::InvalidInput);
        }
        if claim {
            let (attempt, expires, claimed) = owner.claimed(&request, &snapshot)?;
            let outline = claimed.git_outline().ok_or(Code::Unavailable)?;
            if let Some(measure) = &mut self.measure {
                self.failed |= !self.history.matches_outline(&self.sample, 0, outline);
                pass.claimed(attempt, &snapshot, outline.len() as u64, expires)?;
                claimed.enable_pass(self.sample.clone())?;
                return measure.claim(claimed, &self.sample.initial);
            }
            self.failed |= CHECKPOINTS.get(self.shown).is_none_or(|expected| {
                let pending = matches!(expected.sequence, Some(1 | 2))
                    .then_some(self.sample.initial.as_str());
                !claimed.matches_overlay(pending)
                    || !self
                        .history
                        .matches_outline(&self.sample, expected.mutations, outline)
            });
            pass.claimed(attempt, &snapshot, outline.len() as u64, expires)?;
            claimed.enable_pass(self.sample.clone())
        } else {
            let result = pass.disposed(&snapshot, now, Ok(()));
            if let Some(measure) = &mut self.measure {
                if owner.idle() && (result.is_ok() || interrupted) {
                    measure.disposed(now)?;
                }
            }
            result
        }
    }

    pub fn cancellation_target(&self, request: &str) -> bool {
        self.measure.as_ref().is_some_and(|m| m.cancellation_wait())
            && self.lane.pass.as_ref().is_some_and(|pass| {
                matches!(&pass.phase,
                Phase::Claimed { reading: Some(reading), .. } if reading == request)
            })
    }

    pub fn expects_read(&self, id: &str, request: &str) -> bool {
        self.lane.pass.as_ref().is_some_and(|pass| matches!(&pass.phase,
            Phase::Claimed { snapshot, reading: Some(reading) } if snapshot == id && reading == request))
    }

    pub fn reading(&mut self, snapshot: &str, request: &str, now: Instant) -> Result<()> {
        self.lane.current(now)?.reading(snapshot, request)
    }

    pub fn finished(
        &mut self,
        snapshot: &str,
        request: &str,
        chapter: &str,
        outcome: Result<&[u8]>,
        now: Instant,
    ) -> Result<()> {
        self.lane
            .current(now)?
            .read_finished(snapshot, request, outcome.map(|_| ()))?;
        self.consumer_reads += 1;
        let fresh = self.reads.insert(chapter.to_owned());
        let index = self
            .sample
            .chapter_ids
            .iter()
            .map(String::as_str)
            .chain(self.history.added())
            .position(|id| id == chapter);
        let body = outcome?;
        if let Some(measure) = &mut self.measure {
            let index = index.filter(|_| fresh).ok_or(Code::InvalidInput)?;
            return measure.read(index + 1, body);
        }
        let expected = CHECKPOINTS.get(self.shown).zip(index);
        self.failed |= !fresh
            || expected.is_none_or(|(checkpoint, index)| !checkpoint.matches_read(index + 1, body));
        Ok(())
    }
}

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::plugin_native::capture) struct DiagnosticState {
    phase: &'static str,
    pass: Option<usize>,
    mode: Option<Mode>,
    ordinal: Option<usize>,
    writer: &'static str,
    hint_pending: bool,
}

// Inspect without polling: expiry and retirement can erase the active pass.
impl Runtime {
    pub fn operation_expired(&self, now: Instant) -> bool {
        self.lane.pass.as_ref().is_some_and(|p| now >= p.until)
            || self
                .lane
                .outstanding
                .as_ref()
                .is_some_and(|(_, until)| now >= *until)
            || self
                .writer
                .as_ref()
                .is_some_and(|w| w.deadline_reached(now))
    }

    pub(in crate::plugin_native::capture) fn diagnostic_state(
        &self,
        paused: bool,
    ) -> DiagnosticState {
        let pass = self.lane.pass.as_ref();
        let phase = match pass.map(|p| &p.phase) {
            None => "idle",
            Some(Phase::Reserved) => "reserved",
            Some(Phase::Offered) => "offered",
            Some(Phase::Pinned) => "pinned",
            Some(Phase::Claimed { reading: None, .. }) => "claimed",
            Some(Phase::Claimed { .. }) if paused => "paused",
            Some(Phase::Claimed { .. }) => "reading",
            Some(Phase::Disposed { .. }) => "disposed",
            Some(Phase::Sent { .. }) => "receipt",
            Some(Phase::Failed) => "failed",
        };
        let writer = match self.writer.as_ref() {
            None => "absent",
            Some(_) if self.closed => "closed",
            Some(w) if w.is_closed() => "closing",
            Some(w) if w.mutating() => "recording",
            Some(w) if w.is_busy() => "loading",
            Some(_) => "idle",
        };
        let ordinal = matches!(phase, "paused" | "reading")
            .then_some(self.reads.len() + 1)
            .filter(|n| *n <= 100);
        let number = self
            .measure
            .as_ref()
            .and_then(|m| m.diagnostic_pass(pass.is_some()));
        DiagnosticState {
            phase,
            pass: number,
            mode: pass.map(|p| p.mode),
            ordinal,
            writer,
            hint_pending: self.lane.outstanding.is_some(),
        }
    }

    #[cfg(test)]
    pub(in crate::plugin_native::capture) fn diagnostic(&self, paused: bool) -> Value {
        json!(self.diagnostic_state(paused))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_pass_requires_the_unrecorded_edit_not_just_three_words() {
        let pending = &CHECKPOINTS[2];
        assert!(!pending.matches_pin(Some(0), 0));
        assert!(!pending.matches_pin(Some(1), 1));
        assert!(!pending.matches_read(42, &authored::generated("Chapter 42 other".into())));
        assert!(!pending.matches_read(41, &authored::generated("Chapter 41".into())));
        assert!(!pending.matches_display(Mode::Live, Some(201), 1, 201));
        assert!(!pending.matches_display(Mode::Live, Some(201), 2, 200));
        assert!(!pending.matches_display(Mode::Recorded, Some(201), 1, 200));
        assert!(!pending.matches_display(Mode::Live, Some(200), 1, 200));
    }

    #[test]
    fn second_draft_requires_first_record_and_must_not_leak_into_recorded() {
        let pending = &CHECKPOINTS[3];
        let recorded = &CHECKPOINTS[4];
        let a = authored::generated("Chapter 42 extra".into());
        let b = authored::generated("Chapter 42 extra again".into());
        assert!(!pending.matches_pin(Some(2), 0));
        assert!(!pending.matches_pin(Some(2), 2));
        assert!(!pending.matches_pin(Some(1), 1));
        assert!(!pending.matches_read(42, &a));
        assert!(!pending.matches_read(42, &authored::generated("Chapter 42 extra extra".into())));
        assert!(!pending.matches_display(Mode::Live, Some(202), 1, 201));
        assert!(!recorded.matches_read(42, &b));
        assert!(!recorded.matches_display(Mode::Recorded, Some(201), 0, 200));
        assert!(!CHECKPOINTS[5].matches_read(42, &a));
    }

    #[test]
    fn structural_passes_require_exact_sequences_and_blank_git_reads_only_on_add_and_redo() {
        for step in 5..=9 {
            let live = &CHECKPOINTS[step * 2];
            assert!(!live.matches_pin(Some(step as u64 - 1), step));
            assert!(!live.matches_pin(Some(step as u64), step - 1));
            for pass in &CHECKPOINTS[step * 2..step * 2 + 2] {
                let reads = usize::from(matches!(step, 7 | 9));
                assert!(pass.matches_display(pass.mode, Some(202), reads, pass.git_reads));
                assert!(!pass.matches_display(pass.mode, Some(202), 1 - reads, pass.git_reads));
                assert!(!pass.matches_display(pass.mode, Some(202), reads, pass.git_reads + 1));
                assert!(!pass.matches_read(42, &authored::blank()));
                assert!(!pass.matches_read(101, &authored::generated(" ".into())));
                assert_eq!(pass.matches_read(101, &authored::blank()), reads == 1);
            }
        }
    }

    #[test]
    fn returning_to_identical_text_does_not_reuse_an_old_sequence() {
        let undo = &CHECKPOINTS[6];
        let redo = &CHECKPOINTS[8];
        assert!(!undo.matches_pin(Some(1), 3));
        assert!(!redo.matches_pin(Some(2), 4));
        assert!(!undo.matches_read(42, &authored::generated("Chapter 42".into())));
        assert!(!redo.matches_read(42, &authored::generated("Chapter 42 extra".into())));
    }
}
