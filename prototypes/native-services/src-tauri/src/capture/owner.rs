#[cfg(test)]
use super::pool::{Charge, Pool};
#[cfg(test)]
mod tests;

use super::{
    data::{Baseline, Snapshot, Upload},
    wire::{Consumer, Operation},
    *,
};
use std::{sync::Arc, time::Duration};
use tokio::sync::oneshot;

use super::data::RETAINED_LIMIT as RETAINED;

pub(super) struct Setup {
    pub id: String,
    pub notice: Value,
    pub ready: oneshot::Receiver<Result<()>>,
}

struct Slot {
    attempt: String,
    id: String,
    request: String,
    lease: Lease,
    expires: Instant,
    snapshot: Arc<Snapshot>,
    stopped: Option<Code>,
}

impl Slot {
    fn deadline(&self, now: Instant) -> Instant {
        self.expires.min(now + Duration::from_secs(30))
    }

    fn matches(&self, lease: &Lease, id: &str) -> bool {
        self.id == id && self.lease.same_activation(lease)
    }
}

enum Phase {
    Offered,
    Pinned(Box<Upload>),
    Processing,
    Ready {
        slot: Slot,
        description: Option<Vec<u8>>,
    },
}

struct Pending {
    attempt: [u8; 16],
    id: String,
    request: String,
    lease: Lease,
    live: bool,
    work: Work,
    phase: Phase,
    notify: Option<oneshot::Sender<Result<()>>>,
    #[cfg(test)]
    charge: Option<Arc<Charge>>,
    stopped: Option<Code>,
}

pub(super) struct Job {
    attempt: [u8; 16],
    upload: Box<Upload>,
}

pub(super) enum Outcome {
    Continue(Box<Upload>, u16, usize),
    Complete(String, Arc<Snapshot>, Vec<u8>),
}

impl Job {
    // Run decoding, validation and encoding away from the owner lock and UI thread.
    pub fn run(mut self, frame: Option<Vec<u8>>) -> Result<Outcome> {
        match frame {
            Some(bytes) => {
                let (stream, next) = self.upload.frame(&self.attempt, &bytes)?;
                Ok(Outcome::Continue(self.upload, stream, next))
            }
            None => {
                let id = token()?;
                let (snapshot, bytes) = self.upload.finish(&id)?;
                Ok(Outcome::Complete(id, Arc::new(snapshot), bytes))
            }
        }
    }
}

pub(super) struct Read {
    work: Work,
    id: String,
    pub snapshot: Arc<Snapshot>,
    pub chapter: String,
    pub until: Instant,
}

pub(super) struct Owner {
    pub position: String,
    baseline: Baseline,
    last_sequence: Option<u64>,
    // Remains occupied even after timeout if the renderer never took the notice.
    unanswered: Option<String>,
    pending: Option<Pending>,
    slots: Vec<Slot>,
    requests: Requests,
    #[cfg(test)]
    shared: Option<(Pool, std::sync::Weak<()>)>,
    #[cfg(test)]
    waiting: Option<Waiting>,
    pub claims: usize,
    pub peak_staged: usize,
    pub peak_retained: usize,
}

#[cfg(test)]
struct Waiting {
    work: Work,
    lease: Lease,
    request: String,
    charge: Arc<Charge>,
}

impl Owner {
    #[cfg(test)]
    pub(super) fn shared(pool: Pool, editor: &Window, chapters: usize) -> Result<Self> {
        if chapters == 0 {
            return Err(Code::InvalidInput);
        }
        if chapters > crate::local_project::validation::MAX_CHAPTERS {
            return Err(Code::LimitExceeded);
        }
        let mut owner = Self::with_baseline(Baseline::generated(chapters))?;
        owner.shared = Some((pool, editor.identity()));
        Ok(owner)
    }

    pub fn new() -> Result<Self> {
        Self::with_baseline(Baseline::default())
    }

    fn with_baseline(baseline: Baseline) -> Result<Self> {
        Ok(Self {
            position: token()?,
            baseline,
            #[cfg(test)]
            shared: None,
            #[cfg(test)]
            waiting: None,
            last_sequence: None,
            unanswered: None,
            pending: None,
            slots: vec![],
            requests: Requests::default(),
            claims: 0,
            peak_staged: 0,
            peak_retained: 0,
        })
    }

    #[cfg(test)]
    pub(super) fn record_generated(&mut self, text: &str) {
        self.position = token().unwrap();
        self.baseline.record_generated(text);
    }

    #[cfg(test)]
    pub fn advance(&mut self) {
        self.position = token().unwrap();
        self.baseline.advance();
    }

    pub fn idle(&self) -> bool {
        #[cfg(test)]
        if self.waiting.is_some() {
            return false;
        }
        self.pending.is_none() && self.slots.is_empty() && self.unanswered.is_none()
    }

    pub fn poll(&mut self, now: Instant) {
        self.requests.poll(now);
        #[cfg(test)]
        if self
            .waiting
            .as_ref()
            .is_some_and(|wait| wait.work.check().is_err())
        {
            self.waiting = None;
        }
        if let Some(p) = &self.pending {
            if let Err(code) = p.work.check() {
                self.stop(code, now);
            }
        }
        self.slots.retain_mut(|slot| {
            if slot.stopped.is_none() {
                if slot.lease.gate(now).is_err() {
                    slot.stopped = Some(Code::Revoked);
                } else if now >= slot.expires {
                    slot.stopped = Some(Code::DeadlineExceeded);
                }
            }
            slot.stopped.is_none() || Arc::strong_count(&slot.snapshot) > 1
        });
    }

    pub fn close_editor(&mut self, now: Instant) {
        self.unanswered = None;
        self.stop(Code::Revoked, now);
        for slot in &mut self.slots {
            slot.stopped = Some(Code::Revoked);
        }
        self.poll(now);
    }

    fn stop(&mut self, code: Code, now: Instant) {
        let Some(p) = &mut self.pending else {
            return;
        };
        let reason = *p.stopped.get_or_insert(code);
        if let Some(tx) = p.notify.take() {
            let _ = tx.send(Err(reason));
        }
        // A cancelled worker still owns the staging buffer and reservation.
        if !matches!(p.phase, Phase::Processing) {
            let _ = self.requests.finish(&p.work, now);
            self.pending = None;
        }
    }

    pub fn start(
        &mut self,
        lease: Lease,
        request: String,
        live: bool,
        now: Instant,
    ) -> Result<Setup> {
        #[cfg(test)]
        let charge = self.reserve_shared(&lease, now)?;
        self.start_with(
            lease,
            request,
            live,
            now,
            #[cfg(test)]
            charge,
            |requests, lease, id| requests.reserve_fixture(lease, id, Reservation::Capture, now),
        )
    }

    #[cfg(test)]
    fn reserve_shared(&mut self, lease: &Lease, now: Instant) -> Result<Option<Arc<Charge>>> {
        if self.shared.is_none() {
            return Ok(None);
        }
        self.poll(now);
        let (pool, editor) = self.shared.as_ref().unwrap();
        if self.waiting.is_some() || self.pending.is_some() || self.unanswered.is_some() {
            return Err(Code::LimitExceeded);
        }
        pool.reserve(lease, editor).map(Some)
    }

    #[cfg(test)]
    pub(super) fn wait_capture(
        &mut self,
        lease: Lease,
        request: String,
        now: Instant,
    ) -> Result<Work> {
        let Some(charge) = self.reserve_shared(&lease, now)? else {
            return self.requests.wait_capture(lease, request, now);
        };
        let work = self
            .requests
            .wait_capture(lease.clone(), request.clone(), now)?;
        self.waiting = Some(Waiting {
            work: work.clone(),
            lease,
            request,
            charge,
        });
        Ok(work)
    }

    #[cfg(test)]
    pub(super) fn requests(&mut self) -> &mut Requests {
        &mut self.requests
    }

    #[cfg(test)]
    pub(super) fn outstanding(&self) -> usize {
        self.requests.outstanding()
    }

    #[cfg(test)]
    pub(super) fn release_capture(
        &mut self,
        lease: Lease,
        request: String,
        live: bool,
        now: Instant,
        work: Work,
    ) -> Result<Setup> {
        let (charge, work) = if self.shared.is_some() {
            self.poll(now);
            work.check()?;
            let wait = self.waiting.as_ref().ok_or(Code::Revoked)?;
            if !wait.lease.same_activation(&lease) || wait.request != request {
                return Err(Code::Revoked);
            }
            if wait.lease.gate(now)? != Gate::Confirmed {
                return Err(Code::Unavailable);
            }
            let waiting = self.waiting.take().unwrap();
            (Some(waiting.charge), waiting.work)
        } else {
            (None, work)
        };
        self.start_with(lease, request, live, now, charge, |requests, _, _| {
            requests.start(&work, now)?.ok_or(Code::Unavailable)?;
            Ok(work)
        })
    }

    fn start_with(
        &mut self,
        lease: Lease,
        request: String,
        live: bool,
        now: Instant,
        #[cfg(test)] charge: Option<Arc<Charge>>,
        reserve: impl FnOnce(&mut Requests, &Lease, String) -> Result<Work>,
    ) -> Result<Setup> {
        self.poll(now);
        #[cfg(test)]
        let single = charge.is_none();
        #[cfg(not(test))]
        let single = true;
        if self.unanswered.is_some() || self.pending.is_some() || (single && self.slots.len() >= 2)
        {
            return Err(Code::LimitExceeded);
        }
        if self
            .slots
            .iter()
            .any(|s| s.request == request && s.lease.same_activation(&lease))
        {
            return Err(Code::InvalidInput);
        }
        let attempt = random()?;
        let id = format!("{:032x}", u128::from_be_bytes(attempt));
        let work = reserve(&mut self.requests, &lease, request.clone())?;
        let (tx, ready) = oneshot::channel();
        let freshness = if live { "live" } else { "recorded" };
        let notice = json!({"v":1,"attemptId":id,"freshness":freshness});
        self.unanswered = Some(id.clone());
        self.pending = Some(Pending {
            attempt,
            id: id.clone(),
            request,
            lease,
            live,
            work,
            phase: Phase::Offered,
            #[cfg(test)]
            charge,
            notify: Some(tx),
            stopped: None,
        });
        Ok(Setup { id, notice, ready })
    }

    pub fn abort(&mut self, id: &str, now: Instant) {
        if self.unanswered.as_deref() == Some(id) {
            self.unanswered = None;
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.id == id && !matches!(p.phase, Phase::Ready { .. }))
        {
            self.stop(Code::Unavailable, now);
        }
    }

    pub fn pin(
        &mut self,
        id: &str,
        position: &str,
        sequence: Option<u64>,
        now: Instant,
    ) -> Result<()> {
        self.pin_source(id, sequence, now, |current, baseline| {
            if current != position {
                return Err(Code::Unavailable);
            }
            Ok(baseline.clone())
        })
    }

    pub(super) fn pin_source(
        &mut self,
        id: &str,
        sequence: Option<u64>,
        now: Instant,
        source: impl FnOnce(&str, &Baseline) -> Result<Baseline>,
    ) -> Result<()> {
        self.poll(now);
        if self.unanswered.as_deref() != Some(id) {
            return Err(Code::InvalidInput);
        }
        self.unanswered = None;
        let p = self
            .pending
            .as_mut()
            .filter(|p| p.id == id)
            .ok_or(Code::Unavailable)?;
        if p.live != sequence.is_some()
            || sequence
                .zip(self.last_sequence)
                .is_some_and(|(current, last)| current < last)
        {
            self.stop(Code::Unavailable, now);
            return Err(Code::Unavailable);
        }
        let baseline = match source(&self.position, &self.baseline) {
            Ok(pin) => pin,
            Err(code) => {
                self.stop(code, now);
                return Err(code);
            }
        };
        if sequence.is_some() {
            self.last_sequence = sequence;
        }
        #[cfg(test)]
        if let Some(charge) = &p.charge {
            let upload = Upload::new(baseline, p.live, RETAINED);
            match upload.charged(charge.clone()) {
                Ok(upload) => p.phase = Phase::Pinned(Box::new(upload)),
                Err(code) => {
                    self.stop(code, now);
                    return Err(code);
                }
            }
            return Ok(());
        }
        let retained: usize = self.slots.iter().map(|s| s.snapshot.bytes()).sum();
        let upload = Upload::new(baseline, p.live, RETAINED - retained);
        p.phase = Phase::Pinned(Box::new(upload));
        Ok(())
    }

    pub fn begin(&mut self, id: &str, now: Instant) -> Result<Job> {
        self.poll(now);
        let p = self
            .pending
            .as_mut()
            .filter(|p| p.id == id)
            .ok_or(Code::InvalidInput)?;
        if !matches!(p.phase, Phase::Pinned(_)) {
            if !matches!(p.phase, Phase::Ready { .. }) {
                self.unanswered = None;
                self.stop(Code::InvalidInput, now);
            }
            return Err(Code::InvalidInput);
        }
        let Phase::Pinned(upload) = std::mem::replace(&mut p.phase, Phase::Processing) else {
            unreachable!()
        };
        Ok(Job {
            attempt: p.attempt,
            upload,
        })
    }

    pub fn complete(&mut self, outcome: Result<Outcome>, now: Instant) -> Result<Value> {
        self.poll(now);
        let p = self.pending.as_mut().ok_or(Code::Revoked)?;
        if !matches!(p.phase, Phase::Processing) {
            return Err(Code::InvalidInput);
        }
        p.phase = Phase::Offered;
        let outcome = match p.stopped.map_or(outcome, Err) {
            Ok(result) => result,
            Err(code) => {
                self.stop(code, now);
                return Err(code);
            }
        };
        match outcome {
            Outcome::Continue(upload, stream, offset) => {
                self.peak_staged = self.peak_staged.max(upload.staged_bytes());
                p.phase = Phase::Pinned(upload);
                Ok(json!({"attemptId":p.id,"stream":stream,"nextOffset":offset}))
            }
            Outcome::Complete(id, snapshot, description) => {
                let retained: usize = self.slots.iter().map(|s| s.snapshot.bytes()).sum();
                self.peak_retained = self.peak_retained.max(retained + snapshot.bytes());
                let slot = Slot {
                    attempt: p.id.clone(),
                    id,
                    request: p.request.clone(),
                    lease: p.lease.clone(),
                    expires: now + Duration::from_secs(60),
                    snapshot,
                    stopped: None,
                };
                p.phase = Phase::Ready {
                    slot,
                    description: Some(description),
                };
                if p.notify
                    .take()
                    .ok_or(Code::Unavailable)?
                    .send(Ok(()))
                    .is_err()
                {
                    self.stop(Code::Unavailable, now);
                    return Err(Code::Unavailable);
                }
                Ok(Value::Null)
            }
        }
    }

    #[cfg(test)]
    pub(super) fn description_for(
        &mut self,
        lease: &Lease,
        id: &str,
        now: Instant,
    ) -> Result<Vec<u8>> {
        self.poll(now);
        if !self
            .pending
            .as_ref()
            .is_some_and(|p| p.id == id && p.lease.same_activation(lease))
        {
            return Err(Code::Revoked);
        }
        self.description(id, now)
    }

    pub fn description(&mut self, id: &str, now: Instant) -> Result<Vec<u8>> {
        self.poll(now);
        let p = self
            .pending
            .as_mut()
            .filter(|p| p.id == id)
            .ok_or(Code::Revoked)?;
        let Phase::Ready { description, .. } = &mut p.phase else {
            return Err(Code::InvalidInput);
        };
        description.take().ok_or(Code::InvalidInput)
    }

    // Only a successful claim can supply these facts to the counter. Keep the
    // original expiry instead of extending the snapshot's life at claim time.
    pub fn claimed(&self, request: &str, id: &str) -> Result<(&str, Instant, &Snapshot)> {
        let slot = self
            .slots
            .iter()
            .find(|s| s.request == request && s.id == id && s.stopped.is_none())
            .ok_or(Code::Revoked)?;
        Ok((&slot.attempt, slot.expires, &slot.snapshot))
    }

    pub fn control(
        &mut self,
        reader: &mut impl ConsumerAccess,
        msg: Consumer,
        now: Instant,
    ) -> Result<()> {
        self.poll(now);
        let Consumer {
            credential,
            request_id,
            operation,
        } = msg;
        let lease = reader.confirmed(&credential, now)?;
        let (id, claim) = match operation {
            Operation::Cancel => {
                let cancel = Request::Control {
                    credential,
                    request_id,
                    operation: Control::Cancel,
                };
                let (activation, document) = reader.session();
                self.requests.control(activation, document, cancel, now)?;
                self.poll(now);
                return Ok(());
            }
            Operation::Claim { snapshot_id } => (snapshot_id, true),
            Operation::Dispose { snapshot_id } => (snapshot_id, false),
            _ => return Err(Code::InvalidInput),
        };
        let matches = |s: &Slot| s.request == request_id && s.matches(&lease, &id);
        if !claim {
            if let Some(slot) = self.slots.iter_mut().find(|s| matches(s)) {
                slot.stopped = Some(Code::Cancelled);
            }
            if self
                .pending
                .as_ref()
                .is_some_and(|p| matches!(&p.phase,Phase::Ready{slot,..} if matches(slot)))
            {
                self.stop(Code::Cancelled, now);
            }
            self.poll(now);
            return Ok(());
        }
        if !self.pending.as_ref().is_some_and(
            |p| matches!(&p.phase,Phase::Ready{slot,description:None} if matches(slot)),
        ) {
            return Err(Code::InvalidInput);
        }
        let p = self.pending.take().unwrap();
        let Phase::Ready { slot, .. } = p.phase else {
            unreachable!()
        };
        self.requests.finish(&p.work, now)?;
        self.slots.push(slot);
        self.claims += 1;
        Ok(())
    }

    fn readable(&mut self, lease: &Lease, request: &str, id: &str, now: Instant) -> Result<&Slot> {
        self.poll(now);
        if self
            .slots
            .iter()
            .any(|s| s.request == request && s.lease.same_activation(lease))
        {
            return Err(Code::InvalidInput);
        }
        let slot = self
            .slots
            .iter()
            .find(|s| s.matches(lease, id) && s.stopped.is_none())
            .ok_or(Code::Revoked)?;
        Ok(slot)
    }

    pub fn read_deadline(
        &mut self,
        lease: &Lease,
        request: &str,
        id: &str,
        now: Instant,
    ) -> Result<Instant> {
        let slot = self.readable(lease, request, id, now)?;
        Ok(slot.deadline(now))
    }

    pub fn release_storage(&self, id: &str) {
        if let Some(slot) = self.slots.iter().find(|slot| slot.id == id) {
            slot.snapshot.release_storage();
        }
    }

    pub fn read(
        &mut self,
        lease: &Lease,
        request: String,
        id: String,
        chapter: String,
        now: Instant,
    ) -> Result<Read> {
        #[cfg(test)]
        let shared = self.shared.is_some();
        let slot = self.readable(lease, &request, &id, now)?;
        #[cfg(test)]
        if shared && !slot.snapshot.contains(&chapter) {
            return Err(Code::NotFound);
        }
        let until = slot.deadline(now);
        let snapshot = slot.snapshot.clone();
        let work = self
            .requests
            .reserve_fixture(lease, request, Reservation::Chapter, now)?;
        Ok(Read {
            until,
            work,
            id,
            chapter,
            snapshot,
        })
    }

    // The writer may have settled before the waiting invoke is polled again.
    // Recheck authority and the original budget before starting filesystem work.
    pub fn check_read(&mut self, read: &Read, now: Instant) -> Result<()> {
        self.poll(now);
        let slot = self
            .slots
            .iter()
            .find(|slot| Arc::ptr_eq(&read.snapshot, &slot.snapshot))
            .ok_or(Code::Revoked)?;
        if let Some(code) = slot.stopped {
            return Err(code);
        }
        self.requests.checkpoint(&read.work, now)?;
        if now >= read.until {
            return Err(Code::DeadlineExceeded);
        }
        Ok(())
    }

    pub fn deliver(
        &mut self,
        read: Read,
        result: Result<Vec<u8>>,
        now: Instant,
    ) -> Result<Vec<u8>> {
        self.poll(now);
        let slot = self
            .slots
            .iter()
            .find(|s| s.id == read.id && Arc::ptr_eq(&read.snapshot, &s.snapshot));
        let stopped = slot.map_or(Some(Code::Revoked), |s| s.stopped);
        let expired = now >= read.until;
        let delivery = self.requests.finish(&read.work, now);
        drop(read);
        self.poll(now);
        if let Some(code) = stopped {
            return Err(code);
        }
        delivery?;
        if expired {
            return Err(Code::DeadlineExceeded);
        }
        result
    }
}
