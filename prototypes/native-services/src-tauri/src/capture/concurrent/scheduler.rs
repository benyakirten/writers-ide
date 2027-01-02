use super::*;
use crate::plugin_native::capture::owner::Read;
use sha2::{Digest, Sha256};
use std::{collections::VecDeque, time::Duration};
use tokio::sync::oneshot;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Policy {
    Fifo,
    Rotate,
}

pub(super) struct Ticket {
    pub request: String,
    pub reply: oneshot::Receiver<Result<Vec<u8>>>,
}

struct Pending {
    reader: usize,
    snapshot: String,
    admitted: Instant,
    read: Read,
    reply: oneshot::Sender<Result<Vec<u8>>>,
}

impl Pending {
    fn settle(
        self,
        owner: &mut Owner,
        clients: &mut HashMap<usize, Display>,
        result: Result<Vec<u8>>,
        now: Instant,
    ) {
        let delivery = owner.deliver(self.read, result, now);
        let success = delivery.is_ok();
        let received = self.reply.send(delivery).is_ok();
        if let Some(display) = clients.get_mut(&self.reader) {
            display.settle(&self.snapshot, success && received);
        }
    }
}

// Only the dispatched worker owns the reservation until settlement. There is
// no independent copy of the chapter in the queue.
pub(super) struct Worker {
    job: Pending,
    started: Instant,
}

pub(super) struct Finished(Worker, Result<Vec<u8>>, Option<[u8; 32]>);

impl Worker {
    pub fn reader(&self) -> usize {
        self.job.reader
    }

    pub fn run(self) -> Finished {
        let read = &self.job.read;
        let result = read.snapshot.read(&read.chapter);
        // Compare encoded bodies in the worker. Never keep the bytes for metrics.
        let digest = result
            .as_ref()
            .ok()
            .map(|bytes| Sha256::digest(bytes).into());
        Finished(self, result, digest)
    }
}

#[derive(Default)]
pub(super) struct Metrics {
    pub turns: Vec<usize>,
    pub wait: Duration,
    pub worker: Duration,
    pub refused: usize,
    pub reads: usize,
    pub bytes: usize,
    pub duplicates: usize,
    pub duplicate_bytes: usize,
    // One digest per generated chapter, independent of the number of requests.
    seen: HashMap<String, [u8; 32]>,
}

pub(super) struct Queue {
    policy: Policy,
    waiting: VecDeque<Pending>,
    ready: VecDeque<usize>,
    running: Option<(usize, String)>,
    pub metrics: Metrics,
}

impl Queue {
    pub fn new(policy: Policy) -> Self {
        Self {
            policy,
            waiting: VecDeque::new(),
            ready: VecDeque::new(),
            running: None,
            metrics: Metrics::default(),
        }
    }

    pub fn idle(&self) -> bool {
        self.waiting.is_empty() && self.ready.is_empty() && self.running.is_none()
    }

    pub fn busy(&self, snapshot: &str) -> bool {
        self.running.as_ref().is_some_and(|(_, id)| id == snapshot)
            || self.waiting.iter().any(|p| p.snapshot == snapshot)
    }

    fn ready(&mut self, reader: usize) {
        if self.policy == Policy::Rotate
            && !self.ready.contains(&reader)
            && !self
                .running
                .as_ref()
                .is_some_and(|(active, _)| *active == reader)
            && self.waiting.iter().any(|p| p.reader == reader)
        {
            self.ready.push_back(reader);
        }
    }

    pub fn prune(
        &mut self,
        owner: &mut Owner,
        clients: &mut HashMap<usize, Display>,
        now: Instant,
    ) {
        for _ in 0..self.waiting.len() {
            let pending = self.waiting.pop_front().unwrap();
            match owner.check_read(&pending.read, now) {
                Err(code) => pending.settle(owner, clients, Err(code), now),
                Ok(()) => self.waiting.push_back(pending),
            }
        }
        self.ready
            .retain(|id| self.waiting.iter().any(|p| p.reader == *id));
    }

    fn pop(&mut self) -> Option<Pending> {
        if self.policy == Policy::Fifo {
            return self.waiting.pop_front();
        }
        let id = self.ready.pop_front()?;
        let index = self.waiting.iter().position(|p| p.reader == id).unwrap();
        self.waiting.remove(index)
    }
}

impl Turn<'_> {
    pub(super) fn submit(
        &mut self,
        reader: usize,
        claim: &Claim,
        chapter: usize,
    ) -> Result<Ticket> {
        let lease = self.lease(reader)?;
        let request = token()?;
        let id = format!("{chapter:032x}");
        let book = &mut self.book;
        let result = book
            .owner
            .read(&lease, request.clone(), claim.id.clone(), id, self.now);
        let read = match result {
            Ok(read) => read,
            Err(code) => {
                if code == Code::LimitExceeded {
                    book.queue.metrics.refused += 1;
                }
                book.clients.get_mut(&reader).unwrap().fail(&claim.id);
                return Err(code);
            }
        };
        book.clients
            .get_mut(&reader)
            .unwrap()
            .admit(&claim.id, chapter);
        let (tx, reply) = oneshot::channel();
        book.queue.waiting.push_back(Pending {
            reader,
            snapshot: claim.id.clone(),
            admitted: self.now,
            read,
            reply: tx,
        });
        book.queue.ready(reader);
        Ok(Ticket { request, reply })
    }

    // Drive this synchronously after admission, worker completion or writer
    // settlement. The tests control the exact point at which the worker returns.
    pub(super) fn dispatch(&mut self) -> Option<Worker> {
        self.poll();
        if matches!(self.book.writer, Writer::Recording(_) | Writer::Moving)
            || self.book.queue.running.is_some()
        {
            return None;
        }
        while let Some(job) = self.book.queue.pop() {
            let check = self
                .lease(job.reader)
                .and_then(|_| self.book.owner.check_read(&job.read, self.now));
            if let Err(code) = check {
                let reader = job.reader;
                job.settle(
                    &mut self.book.owner,
                    &mut self.book.clients,
                    Err(code),
                    self.now,
                );
                self.book.queue.ready(reader);
                continue;
            }
            let queue = &mut self.book.queue;
            queue.metrics.wait += self.now - job.admitted;
            if queue.metrics.turns.len() < 32 {
                queue.metrics.turns.push(job.reader);
            }
            queue.running = Some((job.reader, job.snapshot.clone()));
            return Some(Worker {
                job,
                started: self.now,
            });
        }
        None
    }

    pub(super) fn finish(&mut self, Finished(worker, result, digest): Finished) {
        let reader = worker.reader();
        let checked = self.lease(reader).and(result);
        let book = &mut self.book;
        let queue = &mut book.queue;
        assert!(queue.running.take() == Some((reader, worker.job.snapshot.clone())));
        let metrics = &mut queue.metrics;
        metrics.worker += self.now - worker.started;
        if let (Ok(bytes), Some(digest)) = (&checked, digest) {
            metrics.reads += 1;
            metrics.bytes += bytes.len();
            let prior = metrics.seen.insert(worker.job.read.chapter.clone(), digest);
            if prior == Some(digest) {
                metrics.duplicates += 1;
                metrics.duplicate_bytes += bytes.len();
            }
        }
        worker
            .job
            .settle(&mut book.owner, &mut book.clients, checked, self.now);
        queue.ready(reader);
    }
}
