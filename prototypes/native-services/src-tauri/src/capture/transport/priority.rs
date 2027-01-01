//! Only the count lane can pause. Its single read slot bounds the wait without
//! holding a snapshot, reserving chapter capacity or starting a blocking worker.
use super::*;
use tokio::sync::oneshot;

pub(super) struct Paused {
    lease: Lease,
    snapshot: String,
    request: String,
    chapter: String,
    until: Instant,
    reply: oneshot::Sender<Result<Read>>,
}

impl State {
    pub(super) fn chapter(
        &mut self,
        lease: Lease,
        snapshot: String,
        request: String,
        chapter: String,
        now: Instant,
    ) -> Result<Dispatch> {
        if let Some(runtime) = &mut self.count {
            if self.paused.is_some() {
                return Err(Code::LimitExceeded);
            }
            let mutating = runtime.writer()?.mutating();
            runtime.reading(&snapshot, &request, now)?;
            if mutating {
                let until = match self.owner.read_deadline(&lease, &request, &snapshot, now) {
                    Ok(until) => until,
                    Err(code) => {
                        let _ = runtime.finished(&snapshot, &request, &chapter, Err(code), now);
                        return Err(code);
                    }
                };
                if let Some(benchmark) = &mut runtime.measure {
                    if let Err(code) = benchmark.pause(now) {
                        runtime.failed = true;
                        let _ = runtime.finished(&snapshot, &request, &chapter, Err(code), now);
                        return Err(code);
                    }
                }
                let (reply, receiver) = oneshot::channel();
                self.paused = Some(Paused {
                    lease,
                    snapshot: snapshot.clone(),
                    request: request.clone(),
                    chapter,
                    until,
                    reply,
                });
                return Ok(Dispatch::Paused(receiver, snapshot, request));
            }
        }
        let read = self.owner.read(
            &lease,
            request.clone(),
            snapshot.clone(),
            chapter.clone(),
            now,
        );
        if let (Err(code), Some(runtime)) = (&read, &mut self.count) {
            let _ = runtime.finished(&snapshot, &request, &chapter, Err(*code), now);
        }
        Ok(Dispatch::Read(read?, snapshot, request))
    }

    pub(super) fn control(&mut self, msg: wire::Consumer, now: Instant) -> Result<()> {
        let reader = self.reader.as_mut().ok_or(Code::Revoked)?;
        let Some(runtime) = &mut self.count else {
            return self.owner.control(reader, msg, now);
        };
        let cancel = matches!(msg.operation, Operation::Cancel)
            && self
                .paused
                .as_ref()
                .is_some_and(|wait| wait.request == msg.request_id);
        let target = matches!(msg.operation, Operation::Cancel)
            && runtime.cancellation_target(&msg.request_id);
        let disposal = matches!(msg.operation, Operation::Dispose { .. })
            && runtime
                .measure
                .as_ref()
                .is_some_and(|m| m.cancellation_wait() && !m.cancellation_disposed());
        let result = runtime.control(&mut self.owner, reader, msg, now);
        if let Some(trace) = &mut self.diagnostic {
            if target && result.is_ok() {
                trace.cancelling = true;
            }
            // Only verified removal of the interrupted snapshot can make a rejected
            // disposal expected. A foreign or duplicate disposal must still fail.
            if disposal
                && result == Err(Code::InvalidInput)
                && runtime
                    .measure
                    .as_ref()
                    .is_some_and(|m| m.cancellation_disposed())
            {
                trace.interrupted_disposal = true;
            }
        }
        // Only an authenticated control call may cancel a waiting request.
        if cancel && result.is_ok() {
            let authenticated = runtime.measure.as_ref().map(|_| Instant::now());
            self.release_wait(Code::Cancelled, now, authenticated);
        }
        self.progress(now);
        result
    }

    pub(super) fn stop_wait(&mut self, code: Code, now: Instant) {
        self.release_wait(code, now, None);
    }

    fn release_wait(&mut self, code: Code, now: Instant, authenticated: Option<Instant>) {
        if let Some(wait) = self.paused.take() {
            self.owner.release_storage(&wait.snapshot);
            if let Some(runtime) = &mut self.count {
                if let (Some(benchmark), Some(authenticated)) =
                    (&mut runtime.measure, authenticated)
                {
                    runtime.failed |= benchmark
                        .resume(Instant::now(), Some(authenticated))
                        .is_err();
                }
                let _ =
                    runtime.finished(&wait.snapshot, &wait.request, &wait.chapter, Err(code), now);
            }
            let _ = wait.reply.send(Err(code));
        }
    }

    pub(super) fn progress(&mut self, now: Instant) {
        let Some(wait) = &self.paused else { return };
        let Some(runtime) = &mut self.count else {
            return self.stop_wait(Code::Revoked, now);
        };
        if now >= wait.until {
            self.freeze(Some(Failure::OperationDeadline));
            return self.stop_wait(Code::DeadlineExceeded, now);
        }
        if runtime.closing() || runtime.failed || wait.lease.gate(now) != Ok(Gate::Confirmed) {
            return self.stop_wait(Code::Revoked, now);
        }
        if wait.reply.is_closed() || !runtime.expects_read(&wait.snapshot, &wait.request) {
            return self.stop_wait(Code::Cancelled, now);
        }
        if runtime
            .writer
            .as_ref()
            .is_some_and(count::writer::ProjectWriter::mutating)
        {
            return;
        }
        // Recheck the slot and reserve under the same lock as writer admission.
        let wait = self.paused.take().unwrap();
        let read = self.owner.read(
            &wait.lease,
            wait.request.clone(),
            wait.snapshot.clone(),
            wait.chapter.clone(),
            now,
        );
        match read {
            Ok(mut ticket) => {
                ticket.until = wait.until;
                if let Some(benchmark) = &mut runtime.measure {
                    if let Err(code) = benchmark.resume(now, None) {
                        runtime.failed = true;
                        let _ =
                            self.finish_read(ticket, &wait.snapshot, &wait.request, Err(code), now);
                        let _ = wait.reply.send(Err(code));
                        return;
                    }
                }
                if let Err(Ok(ticket)) = wait.reply.send(Ok(ticket)) {
                    let _ = self.finish_read(
                        ticket,
                        &wait.snapshot,
                        &wait.request,
                        Err(Code::Cancelled),
                        now,
                    );
                }
            }
            Err(code) => {
                let _ =
                    runtime.finished(&wait.snapshot, &wait.request, &wait.chapter, Err(code), now);
                let _ = wait.reply.send(Err(code));
            }
        }
    }

    pub(super) fn settle_writer(
        &mut self,
        done: count::writer::Completion,
        now: Instant,
    ) -> Result<Vec<u8>> {
        self.check_deadlines(now);
        let result = self.count.as_mut().ok_or(Code::Revoked)?.settle(done, now);
        if result.is_err() {
            self.freeze(Some(Failure::Transport));
            self.stop_wait(Code::Unavailable, now);
        } else {
            self.progress(now);
        }
        result
    }
}
