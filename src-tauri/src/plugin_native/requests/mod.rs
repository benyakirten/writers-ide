//! One process-wide fixture owner. Serialize admission, lifecycle changes and delivery.
mod budget;
#[cfg(test)]
mod tests;

use super::activation::{Activation, Document, Gate, Lease, Opening};
use super::wire::{
    request::{Control, Request, Service},
    Code,
};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

// The worker can observe the first stop reason even after a waiting call is removed.
// Allocation identity also prevents late cleanup from targeting a different request.
#[derive(Clone)]
pub(super) struct Work(Arc<OnceLock<Code>>);

impl Work {
    pub(super) fn check(&self) -> Result<(), Code> {
        match self.0.get() {
            Some(reason) => Err(*reason),
            None => Ok(()),
        }
    }

    fn stop(&self, reason: Code) {
        let _ = self.0.set(reason);
    }
}

#[derive(PartialEq, Eq)]
enum State {
    Waiting,
    Running,
    Subscribed,
}

struct Call {
    lease: Lease,
    id: String,
    operation: Service,
    deadline: Instant,
    state: State,
    work: Work,
}

impl Call {
    fn matches(&self, lease: &Lease, id: &str) -> bool {
        self.lease.same_activation(lease) && self.id == id
    }

    fn refresh(&self, now: Instant) -> bool {
        if self.state != State::Subscribed && now >= self.deadline {
            self.work.stop(Code::DeadlineExceeded);
        } else if self.lease.gate(now).is_err() {
            self.work.stop(Code::Revoked);
        }
        self.state != State::Waiting || self.work.check().is_ok()
    }
}

pub(super) enum Reservation {
    Capture,
    Chapter,
    #[cfg(test)]
    Subscription,
}

#[derive(Default)]
pub(super) struct Requests {
    live: Vec<Call>,
}

impl Requests {
    // The owner also polls on timer and revocation events, even without new requests.
    pub(super) fn poll(&mut self, now: Instant) {
        self.live.retain(|call| call.refresh(now));
    }

    #[cfg(test)]
    pub(super) fn reserve(
        &mut self,
        lease: &Lease,
        kind: Reservation,
        now: Instant,
    ) -> Result<Work, Code> {
        self.reserve_fixture(lease, String::new(), kind, now)
    }

    #[cfg(test)]
    pub(super) fn wait_capture(
        &mut self,
        lease: Lease,
        id: String,
        now: Instant,
    ) -> Result<Work, Code> {
        self.poll(now);
        if lease.gate(now)? != Gate::WaitForSetup
            || self.live.iter().any(|c| c.matches(&lease, &id))
        {
            return Err(Code::InvalidInput);
        }
        let operation = Service::QueryIndex {
            directory: String::new(),
            after: None,
        };
        self.insert(lease, id, operation, State::Waiting, now)
    }

    #[cfg(test)]
    pub(super) fn outstanding(&self) -> usize {
        self.live.len()
    }

    // Already authorized fixture operations use the same accounting as ordinary
    // calls. No wire request is dispatched. A chapter reserves a full file read.
    pub(super) fn reserve_fixture(
        &mut self,
        lease: &Lease,
        id: String,
        kind: Reservation,
        now: Instant,
    ) -> Result<Work, Code> {
        self.poll(now);
        if !id.is_empty() && self.live.iter().any(|call| call.matches(lease, &id)) {
            return Err(Code::InvalidInput);
        }
        if lease.gate(now)? != Gate::Confirmed {
            return Err(Code::Unavailable);
        }
        let operation = match kind {
            Reservation::Capture => Service::QueryIndex {
                directory: String::new(),
                after: None,
            },
            Reservation::Chapter => Service::Read {
                path: String::new(),
            },
            #[cfg(test)]
            Reservation::Subscription => Service::SubscribeIndex,
        };
        self.insert(lease.clone(), id, operation, State::Running, now)
    }

    pub(super) fn admit(
        &mut self,
        activation: &mut Activation,
        caller: &Document,
        opening: Option<&Opening>,
        request: Request,
        now: Instant,
    ) -> Result<Work, Code> {
        self.poll(now);
        let lease = activation.authorize(caller, opening, &request, now)?;
        let Request::Service {
            request_id,
            operation,
            ..
        } = request
        else {
            return Err(Code::InvalidInput);
        };
        if self
            .live
            .iter()
            .any(|call| call.matches(&lease, &request_id))
        {
            return Err(Code::InvalidInput);
        }
        self.insert(lease, request_id, operation, State::Waiting, now)
    }

    fn insert(
        &mut self,
        lease: Lease,
        request_id: String,
        operation: Service,
        state: State,
        now: Instant,
    ) -> Result<Work, Code> {
        let seconds = match operation {
            Service::Read { .. } => 30,
            Service::QueryIndex { .. } | Service::SubscribeIndex | Service::Open { .. } => 10,
        };
        let work = Work(Arc::new(OnceLock::new()));
        let call = Call {
            lease,
            id: request_id,
            operation,
            deadline: now + Duration::from_secs(seconds),
            state,
            work: work.clone(),
        };
        budget::check(&self.live, &call)?;
        self.live.push(call);
        Ok(work)
    }

    pub(super) fn control(
        &mut self,
        activation: &mut Activation,
        caller: &Document,
        request: Request,
        now: Instant,
    ) -> Result<(), Code> {
        let Request::Control {
            credential,
            request_id,
            operation,
        } = request
        else {
            return Err(Code::InvalidInput);
        };
        let lease = activation.control(caller, &credential, now)?;
        self.poll(now);
        let Some(index) = self
            .live
            .iter()
            .position(|call| call.matches(&lease, &request_id))
        else {
            return Ok(());
        };
        let call = &self.live[index];
        if matches!(operation, Control::Dispose)
            && !matches!(call.operation, Service::SubscribeIndex)
        {
            return Ok(());
        }
        call.work.stop(Code::Cancelled);
        if call.state == State::Waiting {
            self.live.swap_remove(index);
        }
        Ok(())
    }

    fn index(&self, work: &Work) -> Result<usize, Code> {
        self.live
            .iter()
            .position(|call| Arc::ptr_eq(&call.work.0, &work.0))
            .ok_or(Code::InvalidInput)
    }

    fn current(&mut self, work: &Work, now: Instant) -> Result<&mut Call, Code> {
        self.poll(now);
        work.check()?;
        let index = self.index(work)?;
        Ok(&mut self.live[index])
    }

    // None means setup still owns the gate. Never dispatch twice.
    pub(super) fn start(&mut self, work: &Work, now: Instant) -> Result<Option<&Service>, Code> {
        let call = self.current(work, now)?;
        if call.state != State::Waiting {
            return Err(Code::InvalidInput);
        }
        if call.lease.gate(now)? == Gate::WaitForSetup {
            return Ok(None);
        }
        call.state = State::Running;
        Ok(Some(&call.operation))
    }

    pub(super) fn checkpoint(&mut self, work: &Work, now: Instant) -> Result<(), Code> {
        let call = self.current(work, now)?;
        if call.state == State::Waiting {
            return Err(Code::InvalidInput);
        }
        Ok(())
    }

    // Only after successful setup and initial delivery. Retain subscription capacity.
    pub(super) fn established(&mut self, work: &Work, now: Instant) -> Result<(), Code> {
        let call = self.current(work, now)?;
        if call.state != State::Running || !matches!(call.operation, Service::SubscribeIndex) {
            return Err(Code::InvalidInput);
        }
        call.state = State::Subscribed;
        Ok(())
    }

    // Call only after underlying work and cleanup have stopped. An error suppresses success.
    pub(super) fn finish(&mut self, work: &Work, now: Instant) -> Result<(), Code> {
        self.poll(now);
        let index = self.index(work)?;
        if self.live[index].state == State::Waiting {
            return Err(Code::InvalidInput);
        }
        self.live.swap_remove(index);
        work.check()
    }
}

impl Drop for Requests {
    fn drop(&mut self) {
        for call in &self.live {
            call.work.stop(Code::Revoked);
        }
    }
}
