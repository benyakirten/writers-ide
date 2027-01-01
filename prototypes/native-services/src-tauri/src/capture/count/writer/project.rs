//! Blocking work for one generated opening. The caller admits and settles tickets separately.
use super::*;
use crate::local_project::{Opening, Sample};
use crate::plugin_native::capture::data::Baseline;
use std::sync::{Arc, Mutex};

pub(in crate::plugin_native::capture) struct ProjectWriter {
    writer: Writer,
    loaded_initial: bool,
    storage: Arc<Mutex<Storage>>,
}

impl ProjectWriter {
    pub(in crate::plugin_native::capture) fn new(session: String, sample: &Sample) -> Self {
        Self {
            writer: Writer::for_sample(session, sample),
            loaded_initial: false,
            storage: Arc::default(),
        }
    }

    pub(in crate::plugin_native::capture) fn admit(
        &mut self,
        request: Request,
        now: Instant,
    ) -> Result<Request> {
        self.writer.admit(request, now)
    }

    pub(in crate::plugin_native::capture) fn loaded_initial(&self) -> bool {
        self.loaded_initial
    }

    pub(in crate::plugin_native::capture) fn mutating(&self) -> bool {
        self.writer
            .busy
            .as_ref()
            .is_some_and(|worker| worker.mutation)
    }

    pub(in crate::plugin_native::capture) fn is_busy(&self) -> bool {
        self.writer.busy.is_some()
    }

    // Admission closes immediately, even if the previous worker still needs to settle.
    pub(in crate::plugin_native::capture) fn is_closed(&self) -> bool {
        self.writer.closing
    }

    pub(in crate::plugin_native::capture::count) fn deadline_reached(&self, now: Instant) -> bool {
        self.writer.deadline_reached(now)
    }

    pub(in crate::plugin_native::capture) fn expire(&mut self, now: Instant) {
        self.writer.expire(now);
    }

    pub(in crate::plugin_native::capture) fn reads(&self) -> Result<usize> {
        let storage = self.storage.try_lock().map_err(|_| Code::Unavailable)?;
        storage
            .opening
            .as_ref()
            .map(Opening::reads)
            .ok_or(Code::Revoked)
    }

    pub(in crate::plugin_native::capture) fn baseline(
        &mut self,
        session: &str,
        position: &str,
    ) -> Result<Baseline> {
        let storage = self.storage.try_lock().map_err(|_| Code::Unavailable)?;
        self.writer.baseline(session, position, &storage)
    }

    // Dispatch Close only after settling the outstanding ticket. The storage mutex
    // alone cannot order a worker that has been admitted but has not yet started.
    pub(in crate::plugin_native::capture) fn worker(
        &self,
        sample: Arc<Sample>,
        request: Request,
    ) -> impl FnOnce() -> Completion + Send + 'static {
        let storage = self.storage.clone();
        let ready = if request.is_close() {
            self.writer.check_close(&request)
        } else if request.session() == self.writer.session
            && self
                .writer
                .busy
                .as_ref()
                .is_some_and(|worker| worker.id == request.id)
        {
            Ok(())
        } else {
            Err(Code::Revoked)
        };
        move || {
            let outcome = ready.and_then(|()| {
                let mut storage = storage.lock().map_err(|_| Code::Unavailable)?;
                storage.execute(&sample, &request)
            });
            Completion { request, outcome }
        }
    }

    pub(in crate::plugin_native::capture) fn settle(
        &mut self,
        done: Completion,
        now: Instant,
    ) -> Result<Vec<u8>> {
        if done.request.is_close() {
            done.outcome?;
            return self.writer.close_reply(&done.request);
        }
        let initial = done.request.chapter_id() == Some(self.writer.initial.as_str());
        let reply = self.writer.settle(done.request, done.outcome, now)?;
        self.loaded_initial |= initial;
        Ok(reply)
    }
}

impl Writer {
    fn for_sample(session: String, sample: &Sample) -> Self {
        Self::new(session, sample.seed.clone(), sample.initial.clone())
    }

    fn baseline(&mut self, session: &str, position: &str, storage: &Storage) -> Result<Baseline> {
        let ticket = self.begin_pin(session, position)?;
        let expected = self.finish_pin(ticket)?;
        let project = storage.opening.as_ref().ok_or(Code::Revoked)?;
        let pin = project.pin(&expected).map_err(|_| Code::Unavailable)?;
        Baseline::pinned(pin)
    }
}

#[derive(Default)]
struct Storage {
    opening: Option<Opening>,
}

impl Storage {
    fn execute(&mut self, sample: &Sample, request: &Request) -> Result<Outcome> {
        if request.is_close() {
            self.opening = None;
            return Ok(Outcome::Closed);
        }
        if request.is_open() {
            let opening = sample.open().map_err(|_| Code::Unavailable)?;
            let summary = opening.summary().map_err(|_| Code::Unavailable)?;
            self.opening = Some(opening);
            return Ok(Outcome::Open(summary));
        }
        let opening = self.opening.as_mut().ok_or(Code::Revoked)?;
        match &request.operation {
            Operation::Chapter { chapter_id, .. } => {
                opening.chapter(chapter_id).map(Outcome::Chapter)
            }
            Operation::Record {
                base_commit,
                chapters,
                edits,
                retired_chapter_ids,
                caret,
                ..
            } => opening
                .record(
                    base_commit.clone(),
                    chapters,
                    edits,
                    retired_chapter_ids,
                    caret,
                )
                .map(Outcome::Record),
            Operation::Move {
                base_commit,
                direction,
                loaded,
                ..
            } => opening
                .navigate(base_commit, direction, loaded.clone())
                .map(Outcome::Move),
            Operation::Open {} | Operation::Close {} => return Err(Code::InvalidInput),
        }
        .map_err(|_| Code::Unavailable)
    }

    #[cfg(test)]
    fn close(&mut self, writer: &Writer, request: &Request) -> Result<Vec<u8>> {
        let reply = writer.close_reply(request)?;
        self.opening = None;
        Ok(reply)
    }
}

#[cfg(test)]
mod tests;
