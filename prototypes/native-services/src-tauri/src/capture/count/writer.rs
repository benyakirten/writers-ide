//! Test-only writer ordering. Workers own their tickets, never a borrow of the owner.
use super::super::{data::authored, token, Code, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

mod codec;
mod project;
use authored::Chapter;
mod tests;
use codec::{check, Direction, Operation, CONTROL, LARGE};

pub(super) struct Request {
    session: String,
    id: u64,
    operation: Operation,
}

pub(super) fn decode(raw: &str) -> Result<Request> {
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

enum Outcome {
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
        if self.closing || request.session != self.session {
            return Err(Code::Revoked);
        }
        check(request.id > self.last)?;
        // Close is a stop signal, not a second project worker. Acknowledge only after drain.
        if matches!(request.operation, Operation::Close {}) {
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
                mutation: matches!(
                    request.operation,
                    Operation::Record { .. } | Operation::Move { .. }
                ),
            });
        }
        self.pin = None;
        self.last = request.id;
        Ok(request)
    }

    fn close_reply(&self, request: &Request) -> Result<Vec<u8>> {
        if !self.closing
            || self.busy.is_some()
            || self.last != request.id
            || self.session != request.session
            || !matches!(request.operation, Operation::Close {})
        {
            return Err(Code::Unavailable);
        }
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
