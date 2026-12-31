//! Connect the two role-specific control channels to trusted capture-owner transitions.
use super::*;
use crate::local_project::Sample;
use crate::plugin_native::capture::{owner::Owner, wire::Operation};
use std::{collections::HashSet, sync::Arc};
use tauri::ipc::{Channel, InvokeBody};

type Notice = (Channel<Value>, Value);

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
    pub writer: Option<writer::ProjectWriter>,
    pub ended: bool,
    pub denied: bool,
    pub failed: bool,
    pub closed: bool,
    lane: Lane,
    display: Option<Channel<Value>>,
    hints: Option<Channel<Value>>,
    // Evidence for the initial two cold passes, independent of the WebView reports.
    modified: bool,
    loads: usize,
    reads: HashSet<String>,
    shown: Vec<Mode>,
    total: Option<u64>,
    git_reads: usize,
}

impl Runtime {
    pub fn new(sample: Sample) -> Self {
        Self {
            sample: Arc::new(sample),
            writer: None,
            ended: false,
            denied: false,
            failed: false,
            closed: false,
            lane: Lane::default(),
            display: None,
            hints: None,
            modified: false,
            loads: 0,
            reads: HashSet::new(),
            shown: vec![],
            total: None,
            git_reads: 0,
        }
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

    pub fn passed(&self) -> bool {
        self.closed
            && !self.failed
            && self.denied
            && self.ended
            && !self.modified
            && self.loads == 1
            && self.shown == [Mode::Live, Mode::Recorded]
            && self.git_reads == 200
    }

    pub fn poll(&mut self, now: Instant) {
        if let Some(writer) = &mut self.writer {
            writer.expire(now);
        }
        if !self.closing() && self.lane.poll(now).is_err() {
            self.failed = true;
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
        let request = self.writer()?.admit(request, now)?;
        if let Some(id) = request.chapter_id() {
            self.loads += 1;
            self.failed |= id != self.sample.initial;
        }
        self.modified |= request.is_mutation();
        if request.is_close() {
            self.git_reads = self.writer()?.reads().unwrap_or_default();
            self.failed |= self.lane.pass.is_some()
                || self.lane.outstanding.is_some()
                || !self.lane.pending.is_empty();
        }
        Ok(request)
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
            } => Some(self.lane.current(now)?.mode),
            _ => None,
        };
        self.lane.display(op, now)?;
        if let Some(channel) = channel {
            self.display = Some(channel.clone());
        }
        if let Some(mode) = shown {
            self.failed |= self.total.take() != Some(200) || self.reads.len() != 100;
            if self.shown.len() < 2 {
                self.shown.push(mode);
            } else {
                self.failed = true;
            }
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
        let effect = match self.lane.counter(reader, &credential, op, now) {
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
                self.total = total;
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
        if result.is_ok() {
            self.modified |= sequence.is_some_and(|value| value != 0);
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
            let (attempt, expires, chapters) = owner.claimed(&request, &snapshot)?;
            pass.claimed(attempt, &snapshot, chapters, expires)
        } else {
            pass.disposed(&snapshot, now, Ok(()))
        }
    }

    pub fn reading(&mut self, snapshot: &str, request: &str, now: Instant) -> Result<()> {
        self.lane.current(now)?.reading(snapshot, request)
    }

    pub fn finished(
        &mut self,
        snapshot: &str,
        request: &str,
        chapter: &str,
        outcome: Result<()>,
        now: Instant,
    ) -> Result<()> {
        self.lane
            .current(now)?
            .read_finished(snapshot, request, outcome)?;
        self.reads.insert(chapter.to_owned());
        Ok(())
    }
}
