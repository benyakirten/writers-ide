//! Blocking work for one generated opening. The caller admits and settles tickets separately.
use super::*;
use crate::local_project::{Opening, Sample};
use crate::plugin_native::capture::data::Baseline;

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
        if matches!(request.operation, Operation::Open {}) {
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

    fn close(&mut self, writer: &Writer, request: &Request) -> Result<Vec<u8>> {
        let reply = writer.close_reply(request)?;
        self.opening = None;
        Ok(reply)
    }
}

#[cfg(test)]
mod tests;
