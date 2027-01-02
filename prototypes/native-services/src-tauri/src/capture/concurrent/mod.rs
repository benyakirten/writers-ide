//! Deterministic native service experiment. No renderer, timer or production route.
mod notices;
mod publication;
mod scheduler;
mod tests;

use super::{
    authorization::Group,
    owner::{Owner, Setup},
    pool::Pool,
    registry_fixture::Client,
    wire::{Consumer, Operation},
    *,
};
use notices::Notices;
use publication::Display;
use scheduler::{Policy, Queue};
use std::collections::HashMap;

const EDITED: &str = "00000000000000000000000000000003";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Live,
    Recorded,
}

struct Lab {
    group: Group,
    books: Vec<Book>,
    pool: Pool,
    requests: Requests,
    now: Instant,
}

struct Book {
    opening: Opening,
    owner: Owner,
    clients: HashMap<usize, Display>,
    queue: Queue,
    notices: Notices,
    generations: [u64; 2],
    draft: Option<String>,
    writer: Writer,
    closed: bool,
    chapters: usize,
}

#[derive(Default)]
enum Writer {
    #[default]
    Idle,
    Recording(Option<String>),
    Moving,
    Uncertain,
}

// The existing capture owner uses its own request table. Lend it the process
// table for exactly one synchronous turn. No worker keeps a borrow of the host.
struct Turn<'a> {
    book: &'a mut Book,
    group: &'a mut Group,
    process: &'a mut Requests,
    now: Instant,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        std::mem::swap(self.process, self.book.owner.requests());
    }
}

impl Lab {
    async fn new() -> Self {
        let group = Group::new().await;
        Self {
            group,
            books: Vec::new(),
            pool: Pool::default(),
            requests: Requests::default(),
            now: Instant::now(),
        }
    }

    fn open(&mut self, editor: &Window, chapters: usize, policy: Policy) -> usize {
        let index = self.books.len();
        let owner = Owner::shared(self.pool.clone(), editor, chapters).unwrap();
        self.books.push(Book {
            opening: self.group.opening(),
            owner,
            clients: HashMap::new(),
            queue: Queue::new(policy),
            notices: Notices::default(),
            generations: [0; 2],
            draft: None,
            writer: Writer::Idle,
            closed: false,
            chapters,
        });
        index
    }

    fn turn(&mut self, index: usize) -> Turn<'_> {
        // A paused opening may have no callbacks. Retire its stopped work before
        // admitting against the process budget elsewhere.
        for other in 0..self.books.len() {
            if other != index {
                self.enter(other).poll();
            }
        }
        let mut turn = self.enter(index);
        turn.poll();
        turn
    }

    fn enter(&mut self, index: usize) -> Turn<'_> {
        let book = &mut self.books[index];
        std::mem::swap(&mut self.requests, book.owner.requests());
        Turn {
            book,
            group: &mut self.group,
            process: &mut self.requests,
            now: self.now,
        }
    }

    async fn shutdown(mut self) {
        for index in 0..self.books.len() {
            let mut turn = self.turn(index);
            turn.close();
            assert!(turn.book.owner.idle());
            assert!(turn.book.notices.idle());
            assert!(turn.book.queue.idle());
            assert!(turn.book.clients.is_empty());
        }
        assert_eq!(self.requests.outstanding(), 0);
        assert!(self.pool.idle());
        self.group.shutdown().await;
    }
}

struct Claim {
    request: String,
    id: String,
    attempt: String,
}

impl Turn<'_> {
    fn start(&mut self, client: Client, window: &Window) -> Result<usize> {
        if self.book.closed {
            return Err(Code::Revoked);
        }
        let reader = self
            .group
            .start(client, window, &self.book.opening, self.now)?;
        self.book.clients.insert(reader, Display::default());
        Ok(reader)
    }

    fn lease(&mut self, reader: usize) -> Result<Lease> {
        if !self.book.clients.contains_key(&reader) {
            return Err(Code::Revoked);
        }
        self.group.lease(reader, self.now)
    }

    fn poll(&mut self) {
        let book = &mut self.book;
        book.clients.retain(|id, display| {
            display.expire(self.now);
            self.group.lease(*id, self.now).is_ok()
        });
        book.owner.poll(self.now);
        book.notices.poll(book.owner.requests(), self.now);
        book.queue
            .prune(&mut book.owner, &mut book.clients, self.now);
    }

    fn stop(&mut self, reader: usize) {
        if self.book.clients.contains_key(&reader) {
            self.group.stop(reader);
            self.poll();
        }
    }

    fn close(&mut self) {
        self.book.closed = true;
        for reader in self.book.clients.keys() {
            self.group.stop(*reader);
        }
        self.book.owner.close_editor(self.now);
        self.poll();
    }

    fn control(&mut self, reader: usize, request: &str, operation: Operation) -> Result<()> {
        self.lease(reader)?;
        let msg = Consumer {
            credential: self.group.credential(reader)?,
            request_id: request.into(),
            operation,
        };
        {
            let mut access = self.group.access(reader)?;
            self.book.owner.control(&mut access, msg, self.now)?;
        }
        self.poll();
        Ok(())
    }

    fn begin_capture(&mut self, reader: usize, request: &str, mode: Mode) -> Result<Setup> {
        let lease = self.lease(reader)?;
        if !matches!(self.book.writer, Writer::Idle) {
            return Err(Code::Unavailable);
        }
        self.book
            .owner
            .start(lease, request.into(), mode == Mode::Live, self.now)
    }

    fn upload(&mut self, setup: &Setup, stream: u16, body: Value) -> Result<()> {
        let bytes = serde_json::to_vec(&body).unwrap();
        let mut frame = vec![1, if stream == 0 { 1 } else { 2 }];
        frame.extend(u128::from_str_radix(&setup.id, 16).unwrap().to_be_bytes());
        frame.extend(stream.to_be_bytes());
        frame.extend(0u32.to_be_bytes());
        frame.extend((bytes.len() as u32).to_be_bytes());
        frame.extend((bytes.len() as u32).to_be_bytes());
        frame.extend(bytes);
        let job = self.book.owner.begin(&setup.id, self.now)?;
        self.book.owner.complete(job.run(Some(frame)), self.now)?;
        Ok(())
    }

    fn capture(&mut self, reader: usize, mode: Mode) -> Result<Claim> {
        let request = token()?;
        let mut setup = self.begin_capture(reader, &request, mode)?;
        let generation = self.book.generations[mode as usize];
        let sequence = (mode == Mode::Live).then_some(generation);
        let position = self.book.owner.position.clone();
        self.book
            .owner
            .pin(&setup.id, &position, sequence, self.now)?;
        if mode == Mode::Live {
            if let Some(text) = self.book.draft.clone() {
                self.upload(&setup, 0, json!({"edits":[EDITED]}))?;
                self.upload(&setup, 1, json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":text}]}]}))?;
            } else {
                self.upload(&setup, 0, json!({"edits":[]}))?;
            }
        }
        let job = self.book.owner.begin(&setup.id, self.now)?;
        self.book.owner.complete(job.run(None), self.now)?;
        assert_eq!(setup.ready.try_recv(), Ok(Ok(())));
        let lease = self.lease(reader)?;
        let bytes = self
            .book
            .owner
            .description_for(&lease, &setup.id, self.now)?;
        let description = fixture::parse(bytes);
        let id = description["result"]["snapshotId"]
            .as_str()
            .unwrap()
            .to_owned();
        self.control(
            reader,
            &request,
            Operation::Claim {
                snapshot_id: id.clone(),
            },
        )?;
        let (attempt, until, _) = self.book.owner.claimed(&request, &id)?;
        assert!(attempt == setup.id);
        let claim = Claim {
            request,
            id,
            attempt: setup.id,
        };
        let display = self.book.clients.get_mut(&reader).ok_or(Code::Revoked)?;
        display.pin(&claim, mode, generation, until, self.book.chapters);
        Ok(claim)
    }

    fn subscribe(&mut self, reader: usize, mode: Mode) -> Result<String> {
        let lease = self.lease(reader)?;
        let version = self.book.generations[mode as usize];
        self.book
            .notices
            .subscribe(self.book.owner.requests(), &lease, mode, version, self.now)
    }

    fn next(&mut self, reader: usize, key: &str) -> Result<Option<String>> {
        let lease = self.lease(reader)?;
        self.book.notices.next(&lease, key, self.now)
    }

    fn take(&mut self, reader: usize, key: &str, delivery: &str) -> Result<notices::Change> {
        let lease = self.lease(reader)?;
        self.book.notices.take(&lease, key, delivery, self.now)
    }

    fn ack(&mut self, reader: usize, key: &str, delivery: &str) -> Result<()> {
        let lease = self.lease(reader)?;
        self.book
            .notices
            .ack(self.book.owner.requests(), &lease, key, delivery, self.now)
    }
}
