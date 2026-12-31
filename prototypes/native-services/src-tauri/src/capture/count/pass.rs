//! One pass follows trusted capture-owner events. No snapshot or chapter bytes live here.
use super::{token, Code, Mode, Result, ACK};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

pub(super) enum Phase {
    Reserved,
    Offered,
    Pinned,
    Claimed {
        snapshot: String,
        reading: Option<String>,
    },
    Disposed {
        expires: Instant,
    },
    Failed,
    Sent {
        delivery: String,
        reply: oneshot::Sender<Result<()>>,
    },
}

pub(super) struct Pass {
    pub id: String,
    pub mode: Mode,
    pub phase: Phase,
    pub until: Instant,
    pub attempt: String,
    pub(super) request: String,
    sequence: Option<u64>,
    position: String,
    chapters: u64,
}

impl Pass {
    pub fn reserve(request: String, mode: Mode, now: Instant) -> Result<Self> {
        Ok(Self {
            id: token()?,
            request,
            mode,
            phase: Phase::Reserved,
            until: now + Duration::from_secs(10),
            attempt: String::new(),
            sequence: None,
            position: String::new(),
            chapters: 0,
        })
    }

    pub fn admitted(&mut self, request: &str, mode: Mode, attempt: &str) -> Result<()> {
        if self.request != request || self.mode != mode || !matches!(self.phase, Phase::Reserved) {
            return Err(Code::InvalidInput);
        }
        self.attempt = attempt.to_owned();
        self.phase = Phase::Offered;
        Ok(())
    }

    pub fn pinned(&mut self, attempt: &str, position: &str, sequence: Option<u64>) -> Result<()> {
        if self.attempt != attempt
            || !matches!(self.phase, Phase::Offered)
            || sequence.is_some() != (self.mode == Mode::Live)
        {
            return Err(Code::InvalidInput);
        }
        self.position = position.to_owned();
        self.sequence = sequence;
        self.phase = Phase::Pinned;
        Ok(())
    }

    // Capture gives us its original expiry, not a fresh lifetime at claim.
    pub fn claimed(
        &mut self,
        attempt: &str,
        snapshot: &str,
        chapters: u64,
        expires: Instant,
    ) -> Result<()> {
        if self.attempt != attempt
            || !matches!(self.phase, Phase::Pinned)
            || !(1..=101).contains(&chapters)
        {
            return Err(Code::InvalidInput);
        }
        self.chapters = chapters;
        self.until = expires;
        self.phase = Phase::Claimed {
            snapshot: snapshot.to_owned(),
            reading: None,
        };
        Ok(())
    }

    fn read_slot(&mut self, id: &str) -> Result<&mut Option<String>> {
        match &mut self.phase {
            Phase::Claimed { snapshot, reading } if snapshot == id => Ok(reading),
            _ => Err(Code::InvalidInput),
        }
    }

    pub fn reading(&mut self, snapshot: &str, request: &str) -> Result<()> {
        let slot = self.read_slot(snapshot)?;
        if slot.is_some() {
            return Err(Code::LimitExceeded);
        }
        *slot = Some(request.to_owned());
        Ok(())
    }

    pub fn read_finished(
        &mut self,
        snapshot: &str,
        request: &str,
        outcome: Result<()>,
    ) -> Result<()> {
        let slot = self.read_slot(snapshot)?;
        if slot.as_deref() != Some(request) {
            return Err(Code::InvalidInput);
        }
        *slot = None;
        if outcome.is_err() {
            self.phase = Phase::Failed;
        }
        outcome
    }

    pub fn disposed(&mut self, snapshot: &str, now: Instant, outcome: Result<()>) -> Result<()> {
        if self.read_slot(snapshot)?.is_some() || outcome.is_err() {
            self.phase = Phase::Failed;
            return outcome.and(Err(Code::Unavailable));
        }
        self.phase = Phase::Disposed {
            expires: self.until,
        };
        self.until = self.until.min(now + ACK);
        Ok(())
    }

    pub fn send(&mut self, id: &str, total: u64, now: Instant) -> Result<super::Effect> {
        let Phase::Disposed { expires } = self.phase else {
            return Err(Code::InvalidInput);
        };
        if self.id != id {
            return Err(Code::InvalidInput);
        }
        if total > self.chapters * 8 * 1024 * 1024 {
            return Err(Code::LimitExceeded);
        }
        let delivery = token()?;
        let message = serde_json::json!({
            "v": 1,
            "deliveryId": delivery,
            "passId": self.id,
            "attemptId": self.attempt,
            "freshness": self.mode,
            "total": total,
        });
        let (reply, receipt) = oneshot::channel();
        self.phase = Phase::Sent { delivery, reply };
        self.until = expires.min(now + ACK);
        Ok(super::Effect::Deliver(message, receipt))
    }
}
