//! Writer ordering. Workers own their tickets, never a borrow of the owner.
use super::super::{data::authored, token, Code, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

mod codec;
mod project;
use authored::Chapter;
pub(in crate::plugin_native::capture) use project::ProjectWriter;
#[cfg(test)]
mod tests;
use codec::{check, Direction, Operation, CONTROL, LARGE};

pub(in crate::plugin_native::capture) struct Request {
    session: String,
    id: u64,
    operation: Operation,
}

impl Request {
    pub(in crate::plugin_native::capture) fn session(&self) -> &str {
        &self.session
    }

    pub(in crate::plugin_native::capture) fn is_open(&self) -> bool {
        matches!(self.operation, Operation::Open {})
    }

    pub(in crate::plugin_native::capture) fn is_close(&self) -> bool {
        matches!(self.operation, Operation::Close {})
    }

    pub(in crate::plugin_native::capture) fn is_mutation(&self) -> bool {
        matches!(
            self.operation,
            Operation::Record { .. } | Operation::Move { .. }
        )
    }

    pub(in crate::plugin_native::capture) fn chapter_id(&self) -> Option<&str> {
        match &self.operation {
            Operation::Chapter { chapter_id, .. } => Some(chapter_id),
            _ => None,
        }
    }
}

pub(in crate::plugin_native::capture) fn decode(raw: &str) -> Result<Request> {
    codec::request(raw)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    chapter: String,
    block: u32,
    offset: u32,
    affinity: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Caret {
    #[serde(
        default,
        deserialize_with = "codec::present",
        skip_serializing_if = "Option::is_none"
    )]
    before: Option<Endpoint>,
    #[serde(
        default,
        deserialize_with = "codec::present",
        skip_serializing_if = "Option::is_none"
    )]
    after: Option<Endpoint>,
}

fn member(chapters: &[Chapter], id: &str) -> bool {
    chapters.iter().any(|c| c.id == id)
}

impl Caret {
    fn edge(&self, parent: &[Chapter], child: &[Chapter]) -> Result<()> {
        for (endpoint, chapters) in [(&self.before, parent), (&self.after, child)] {
            if let Some(e) = endpoint {
                check(
                    member(chapters, &e.chapter)
                        && matches!(e.affinity.as_str(), "before" | "after"),
                )?;
            }
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    commit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    published_commit: Option<String>,
    title: String,
    chapters: Vec<Chapter>,
}

#[derive(Deserialize, Serialize)]
struct Revision {
    commit: String,
    parent: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct Visit {
    current: Summary,
    changed: Vec<String>,
    bodies: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    caret: Option<Caret>,
}

pub(in crate::plugin_native::capture) struct Completion {
    request: Request,
    outcome: Result<Outcome>,
}

impl Completion {
    pub(super) fn is_close(&self) -> bool {
        self.request.is_close()
    }

    pub(super) fn verify_history(
        &self,
        sample: &crate::local_project::Sample,
        recorded: &mut Vec<String>,
        mutations: usize,
    ) -> bool {
        match (&self.request.operation, &self.outcome) {
            (Operation::Open {}, Ok(Outcome::Open(summary))) => summary.commit == sample.seed,
            (
                Operation::Record {
                    edits,
                    chapters,
                    base_commit,
                    ..
                },
                Ok(Outcome::Record(revision)),
            ) => {
                let parent = match (mutations, recorded.as_slice()) {
                    (1, []) => &sample.seed,
                    (2, [first]) => first,
                    _ => return false,
                };
                let valid = base_commit == parent
                    && edits.len() == 1
                    && edits[0].id == sample.initial
                    && chapters
                        .iter()
                        .map(|chapter| &chapter.id)
                        .eq(&sample.chapter_ids)
                    && revision.parent.as_ref() == Some(parent)
                    && revision.commit != sample.seed
                    && revision.commit != *parent;
                if valid {
                    recorded.push(revision.commit.clone());
                }
                valid
            }
            (
                Operation::Move {
                    direction,
                    loaded,
                    base_commit,
                    ..
                },
                Ok(Outcome::Move(Some(visit))),
            ) => {
                let [first, second] = recorded.as_slice() else {
                    return false;
                };
                let (base, target) = match (mutations, direction) {
                    (3, Direction::Undo {}) => (second, first),
                    (4, Direction::Redo {}) => (first, second),
                    _ => return false,
                };
                base_commit == base
                    && visit.current.commit == *target
                    && loaded == std::slice::from_ref(&sample.initial)
                    && visit.changed == *loaded
            }
            (Operation::Chapter { .. }, Ok(Outcome::Chapter(_)))
            | (Operation::Close {}, Ok(Outcome::Closed)) => true,
            _ => false,
        }
    }
}

enum Outcome {
    Closed,
    Open(Summary),
    Chapter(String),
    Record(Revision),
    Move(Option<Visit>),
}

struct Position {
    id: String,
    commit: String,
    chapters: Vec<Chapter>,
}

struct Worker {
    id: u64,
    started: Instant,
    mutation: bool,
    expired: bool,
}

struct Writer {
    session: String,
    seed: String,
    initial: String,
    last: u64,
    opened: bool,
    position: Option<Position>,
    busy: Option<Worker>,
    closing: bool,
    pin: Option<String>,
}

impl Writer {
    fn new(session: String, seed: String, initial: String) -> Self {
        Self {
            session,
            seed,
            initial,
            last: 0,
            opened: false,
            position: None,
            busy: None,
            closing: false,
            pin: None,
        }
    }

    fn begin_pin(&mut self, session: &str, position: &str) -> Result<String> {
        if self.closing
            || self.busy.is_some()
            || self.pin.is_some()
            || session != self.session
            || self.position.as_ref().is_none_or(|p| p.id != position)
        {
            return Err(Code::Unavailable);
        }
        let ticket = token()?;
        self.pin = Some(ticket.clone());
        Ok(ticket)
    }

    fn finish_pin(&mut self, ticket: String) -> Result<String> {
        if self.pin != Some(ticket) {
            return Err(Code::Revoked);
        }
        self.pin = None;
        // A reader gets a frozen revision, never the writer.
        let position = self.position.as_ref().ok_or(Code::Revoked)?;
        Ok(position.commit.clone())
    }

    fn admit(&mut self, request: Request, now: Instant) -> Result<Request> {
        if self.closing || request.session() != self.session {
            return Err(Code::Revoked);
        }
        check(request.id > self.last)?;
        // Close is a stop signal, not a second project worker. Acknowledge only after drain.
        if request.is_close() {
            self.closing = true;
            self.position = None;
        } else {
            if self.busy.is_some() {
                return Err(Code::Unavailable);
            }
            match &request.operation {
                Operation::Open {} => {
                    check(!self.opened)?;
                    self.opened = true;
                }
                op => op.validate(self.position.as_ref().ok_or(Code::Unavailable)?, &self.seed)?,
            }
            self.busy = Some(Worker {
                id: request.id,
                started: now,
                expired: false,
                mutation: request.is_mutation(),
            });
        }
        self.pin = None;
        self.last = request.id;
        Ok(request)
    }

    fn check_close(&self, request: &Request) -> Result<()> {
        if !self.closing
            || self.busy.is_some()
            || self.last != request.id
            || self.session != request.session
            || !request.is_close()
        {
            return Err(Code::Unavailable);
        }
        Ok(())
    }

    fn close_reply(&self, request: &Request) -> Result<Vec<u8>> {
        self.check_close(request)?;
        codec::reply((), CONTROL)
    }

    // A local timeout never releases the worker reservation or retries a mutation.
    fn expire(&mut self, now: Instant) {
        if let Some(worker) = &mut self.busy {
            if now.duration_since(worker.started) >= Duration::from_secs(30) {
                worker.expired = true;
                if worker.mutation {
                    self.position = None;
                }
            }
        }
    }

    fn settle(
        &mut self,
        request: Request,
        outcome: Result<Outcome>,
        now: Instant,
    ) -> Result<Vec<u8>> {
        if request.session != self.session || self.busy.as_ref().is_none_or(|w| w.id != request.id)
        {
            return Err(Code::Revoked);
        }
        self.expire(now);
        let worker = self.busy.take().ok_or(Code::Unavailable)?;
        if self.closing {
            return Err(Code::Revoked);
        }
        if worker.expired {
            return Err(Code::DeadlineExceeded);
        }
        let reply = outcome.and_then(|result| self.apply(request.operation, result));
        if worker.mutation && reply.is_err() {
            self.position = None;
        }
        reply
    }

    fn apply(&mut self, operation: Operation, outcome: Outcome) -> Result<Vec<u8>> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Open<'a> {
            position_id: &'a str,
            outline: &'a Summary,
            initial_chapter_id: &'a str,
        }
        #[derive(Serialize)]
        struct Body {
            document: String,
        }
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Record<'a> {
            position_id: &'a str,
            revision: &'a Revision,
        }
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Move<'a> {
            position_id: &'a str,
            visit: &'a Option<Visit>,
        }

        match (operation, outcome) {
            (Operation::Open {}, Outcome::Open(outline)) => {
                codec::outline(&outline.chapters)?;
                check(
                    outline.published_commit.as_deref() == Some(&self.seed)
                        && member(&outline.chapters, &self.initial),
                )?;
                let id = token()?;
                let bytes = codec::reply(
                    Open {
                        position_id: &id,
                        outline: &outline,
                        initial_chapter_id: &self.initial,
                    },
                    LARGE,
                )?;
                self.position = Some(Position {
                    id,
                    commit: outline.commit,
                    chapters: outline.chapters,
                });
                Ok(bytes)
            }
            (Operation::Chapter { .. }, Outcome::Chapter(document)) => {
                codec::reply(Body { document }, LARGE)
            }
            (Operation::Record { chapters, .. }, Outcome::Record(revision)) => {
                let id = token()?;
                let bytes = codec::reply(
                    Record {
                        position_id: &id,
                        revision: &revision,
                    },
                    CONTROL,
                )?;
                self.position = Some(Position {
                    id,
                    commit: revision.commit,
                    chapters,
                });
                Ok(bytes)
            }
            (
                Operation::Move {
                    direction, loaded, ..
                },
                Outcome::Move(visit),
            ) => {
                let current = self.position.as_ref().ok_or(Code::Unavailable)?;
                let Some(next) = &visit else {
                    return codec::reply(
                        Move {
                            position_id: &current.id,
                            visit: &visit,
                        },
                        LARGE,
                    );
                };
                let chapters = &next.current.chapters;
                codec::outline(chapters)?;
                if let Direction::Visit { commit } = &direction {
                    check(next.current.commit == *commit)?;
                }
                for id in &loaded {
                    check(
                        next.bodies.contains_key(id)
                            == (next.changed.contains(id) && member(chapters, id)),
                    )?;
                }
                check(next.bodies.keys().all(|id| loaded.contains(id)))?;
                if let Some(caret) = &next.caret {
                    match direction {
                        Direction::Undo {} => caret.edge(chapters, &current.chapters)?,
                        Direction::Redo {} => caret.edge(&current.chapters, chapters)?,
                        Direction::Visit { .. } => return Err(Code::InvalidInput),
                    }
                }
                let id = token()?;
                let bytes = codec::reply(
                    Move {
                        position_id: &id,
                        visit: &visit,
                    },
                    LARGE,
                )?;
                self.position = Some(Position {
                    id,
                    commit: next.current.commit.clone(),
                    chapters: chapters.clone(),
                });
                Ok(bytes)
            }
            _ => Err(Code::InvalidInput),
        }
    }
}
