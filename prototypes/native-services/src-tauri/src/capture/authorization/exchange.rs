use super::super::{
    owner::{Job, Outcome, Read},
    wire::{Consumer, Operation},
};
use super::*;

impl Host {
    fn confirmed(&mut self, credential: &str) -> Result<Lease> {
        self.check()?;
        self.live
            .primary
            .access()?
            .confirmed(credential, self.live.now)
    }

    pub(super) fn capture(
        &mut self,
        credential: &str,
        request: &str,
        live: bool,
    ) -> Result<Option<Setup>> {
        self.check()?;
        let access = self.live.primary.access()?;
        let lease = access.activation.content(
            access.document,
            access.opening,
            credential,
            self.live.now,
        )?;
        let reader = self.live.primary.reader.as_mut().ok_or(Code::Revoked)?;
        if reader.waiting.is_some() {
            return Err(Code::LimitExceeded);
        }
        if lease.gate(self.live.now)? == Gate::WaitForSetup {
            let work = self.live.primary.owner.wait_capture(
                lease.clone(),
                request.into(),
                self.live.now,
            )?;
            reader.waiting = Some(Waiting {
                work,
                lease,
                request: request.into(),
                live,
            });
            return Ok(None);
        }
        let setup = self
            .live
            .primary
            .owner
            .start(lease, request.into(), live, self.live.now)?;
        self.live.evidence.notices += 1;
        Ok(Some(setup))
    }

    pub(super) fn release(&mut self, credential: &str) -> Result<Option<Setup>> {
        let lease = self.confirmed(credential)?;
        let reader = self.live.primary.reader.as_mut().ok_or(Code::Revoked)?;
        let Some(wait) = reader.waiting.take() else {
            return Ok(None);
        };
        if !wait.lease.same_activation(&lease) {
            return Err(Code::Revoked);
        }
        let setup = self.live.primary.owner.release_capture(
            lease,
            wait.request,
            wait.live,
            self.live.now,
            wait.work,
        )?;
        self.live.evidence.notices += 1;
        Ok(Some(setup))
    }

    pub(super) fn pin(&mut self, setup: &Setup) -> Result<()> {
        self.check()?;
        let position = self.live.primary.owner.position.clone();
        let sequence = (setup.notice["freshness"] == "live").then_some(1);
        self.live
            .primary
            .owner
            .pin(&setup.id, &position, sequence, self.live.now)
    }

    pub(super) fn job(&mut self, setup: &Setup) -> Result<Job> {
        self.check()?;
        let job = self.live.primary.owner.begin(&setup.id, self.live.now)?;
        self.live.evidence.workers += 1;
        Ok(job)
    }

    pub(super) fn complete(&mut self, outcome: Result<Outcome>) -> Result<Value> {
        // Settle even after invalidation: the job still owned a staging buffer.
        let valid = self.check();
        let delivery = self.live.primary.owner.complete(outcome, self.live.now);
        if delivery.is_err() {
            self.live.evidence.discarded += 1;
        }
        valid.and(delivery)
    }

    pub(super) fn outline(&mut self, credential: &str, setup: &Setup) -> Result<String> {
        self.confirmed(credential)?;
        let bytes = self
            .live
            .primary
            .owner
            .description(&setup.id, self.live.now)?;
        self.live.evidence.outlines += 1;
        let result = fixture::parse(bytes);
        assert_eq!(result["result"]["freshness"], setup.notice["freshness"]);
        Ok(result["result"]["snapshotId"].as_str().unwrap().to_owned())
    }

    pub(super) fn control(
        &mut self,
        credential: &str,
        request: &str,
        operation: Operation,
    ) -> Result<()> {
        self.check()?;
        let session = &mut self.live.primary;
        let reader = session.reader.as_mut().ok_or(Code::Revoked)?;
        let mut access = Access {
            activation: &mut reader.activation,
            document: &session.document,
            opening: &session.opening,
        };
        let msg = Consumer {
            credential: credential.into(),
            request_id: request.into(),
            operation,
        };
        session.owner.control(&mut access, msg, self.live.now)
    }

    pub(super) fn read(&mut self, credential: &str, snapshot: &str, chapter: &str) -> Result<Read> {
        let lease = self.confirmed(credential)?;
        self.live.primary.owner.read(
            &lease,
            "read".into(),
            snapshot.into(),
            chapter.into(),
            self.live.now,
        )
    }

    pub(super) fn dispatch<'a>(
        &mut self,
        read: &'a Read,
    ) -> Result<impl FnOnce() -> Result<Vec<u8>> + 'a> {
        self.check()?;
        self.live.primary.owner.check_read(read, self.live.now)?;
        self.live.evidence.workers += 1;
        Ok(move || read.snapshot.read(&read.chapter))
    }

    pub(super) fn resume(&mut self, read: &Read) -> Result<Vec<u8>> {
        let worker = self.dispatch(read)?;
        worker()
    }

    pub(super) fn deliver(&mut self, read: Read, result: Result<Vec<u8>>) -> Result<Value> {
        let valid = self.check();
        let delivery = self.live.primary.owner.deliver(read, result, self.live.now);
        match valid.and(delivery) {
            Ok(bytes) => {
                self.live.evidence.bodies += 1;
                Ok(fixture::parse(bytes))
            }
            Err(code) => {
                self.live.evidence.discarded += 1;
                Err(code)
            }
        }
    }
}
