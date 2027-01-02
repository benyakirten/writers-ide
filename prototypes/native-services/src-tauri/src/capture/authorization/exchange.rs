use super::super::{
    owner::{Job, Outcome, Read},
    wire::{Consumer, Operation},
};
use super::*;

impl Host {
    fn confirmed(&mut self, credential: &str) -> Result<Lease> {
        self.check()?;
        self.primary.access()?.confirmed(credential, self.now)
    }

    pub(super) fn capture(
        &mut self,
        credential: &str,
        request: &str,
        live: bool,
    ) -> Result<Option<Setup>> {
        self.check()?;
        let access = self.primary.access()?;
        let lease =
            access
                .activation
                .content(access.document, access.opening, credential, self.now)?;
        let reader = self.primary.reader.as_mut().ok_or(Code::Revoked)?;
        if reader.waiting.is_some() {
            return Err(Code::LimitExceeded);
        }
        if lease.gate(self.now)? == Gate::WaitForSetup {
            let work = self
                .primary
                .owner
                .wait_capture(lease.clone(), request.into(), self.now)?;
            reader.waiting = Some(Waiting {
                work,
                lease,
                request: request.into(),
                live,
            });
            return Ok(None);
        }
        let setup = self
            .primary
            .owner
            .start(lease, request.into(), live, self.now)?;
        self.evidence.notices += 1;
        Ok(Some(setup))
    }

    pub(super) fn release(&mut self, credential: &str) -> Result<Option<Setup>> {
        let lease = self.confirmed(credential)?;
        let reader = self.primary.reader.as_mut().ok_or(Code::Revoked)?;
        let Some(wait) = reader.waiting.take() else {
            return Ok(None);
        };
        if !wait.lease.same_activation(&lease) {
            return Err(Code::Revoked);
        }
        let setup = self.primary.owner.release_capture(
            lease,
            wait.request,
            wait.live,
            self.now,
            wait.work,
        )?;
        self.evidence.notices += 1;
        Ok(Some(setup))
    }

    pub(super) fn pin(&mut self, setup: &Setup) -> Result<()> {
        self.check()?;
        let position = self.primary.owner.position.clone();
        let sequence = (setup.notice["freshness"] == "live").then_some(1);
        self.primary
            .owner
            .pin(&setup.id, &position, sequence, self.now)
    }

    pub(super) fn job(&mut self, setup: &Setup) -> Result<Job> {
        self.check()?;
        let job = self.primary.owner.begin(&setup.id, self.now)?;
        self.evidence.workers += 1;
        Ok(job)
    }

    pub(super) fn complete(&mut self, outcome: Result<Outcome>) -> Result<Value> {
        // Settle even after invalidation: the job still owned a staging buffer.
        let valid = self.check();
        let delivery = self.primary.owner.complete(outcome, self.now);
        if delivery.is_err() {
            self.evidence.discarded += 1;
        }
        valid.and(delivery)
    }

    pub(super) fn outline(&mut self, credential: &str, setup: &Setup) -> Result<String> {
        self.confirmed(credential)?;
        let bytes = self.primary.owner.description(&setup.id, self.now)?;
        self.evidence.outlines += 1;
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
        let session = &mut self.primary;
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
        session.owner.control(&mut access, msg, self.now)
    }

    pub(super) fn read(&mut self, credential: &str, snapshot: &str, chapter: &str) -> Result<Read> {
        let lease = self.confirmed(credential)?;
        self.primary.owner.read(
            &lease,
            "read".into(),
            snapshot.into(),
            chapter.into(),
            self.now,
        )
    }

    pub(super) fn dispatch<'a>(
        &mut self,
        read: &'a Read,
    ) -> Result<impl FnOnce() -> Result<Vec<u8>> + 'a> {
        self.check()?;
        self.primary.owner.check_read(read, self.now)?;
        self.evidence.workers += 1;
        Ok(move || read.snapshot.read(&read.chapter))
    }

    pub(super) fn resume(&mut self, read: &Read) -> Result<Vec<u8>> {
        let worker = self.dispatch(read)?;
        worker()
    }

    pub(super) fn deliver(&mut self, read: Read, result: Result<Vec<u8>>) -> Result<Value> {
        let valid = self.check();
        let delivery = self.primary.owner.deliver(read, result, self.now);
        match valid.and(delivery) {
            Ok(bytes) => {
                self.evidence.bodies += 1;
                Ok(fixture::parse(bytes))
            }
            Err(code) => {
                self.evidence.discarded += 1;
                Err(code)
            }
        }
    }
}
