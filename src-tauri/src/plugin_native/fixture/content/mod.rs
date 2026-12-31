//! Deterministic test owner. Only the host can edit, confirm or navigate history.
mod model;
mod notices;
mod recount;
mod tests;
mod words;

use super::{component, Start, PROJECT};
use crate::plugin_native::{
    activation::{Gate, Lease, Opening, Window},
    requests::{Requests, Reservation, Work},
    wire::Code,
};
use crate::plugin_registry::{NativePermission, PermissionMode, ProjectId};
use model::{Block, History, Revision, Summary};
use notices::{Change, Listener};
use serde::Serialize;
use std::{
    cell::Cell,
    collections::HashMap,
    rc::Rc,
    sync::Weak,
    time::{Duration, Instant},
};

const MIB: usize = 1024 * 1024;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    #[default]
    Live,
    Recorded,
}

#[derive(Clone)]
struct Access {
    lease: Lease,
    opening: Weak<ProjectId>,
    revoked: Rc<Cell<bool>>,
}

struct Session {
    start: Start,
    credential: String,
    access: Option<Access>,
}

#[derive(Clone)]
struct Snapshot(Rc<Cell<Option<Code>>>);

struct Slot {
    key: Snapshot,
    access: Access,
    revision: Rc<Revision>,
    version: String,
    positions: HashMap<String, usize>,
    expires: Instant,
    bytes: usize,
    readers: usize,
}

struct Read {
    key: Snapshot,
    work: Work,
    index: usize,
}

#[derive(Default)]
struct Metrics {
    reads: usize,
    peak_retained: usize,
    peak_body: usize,
}

struct Host {
    opening: Option<Opening>,
    history: History,
    versions: [usize; 2],
    requests: Requests,
    slots: Vec<Slot>,
    listeners: Vec<Listener>,
    now: Instant,
    setup_delay: Duration,
    metrics: Metrics,
}

impl Host {
    fn new(count: usize) -> Self {
        Self {
            opening: Some(Opening::new(PROJECT)),
            history: History::new(count),
            versions: [0; 2],
            requests: Requests::default(),
            slots: vec![],
            listeners: vec![],
            now: Instant::now(),
            setup_delay: Duration::ZERO,
            metrics: Metrics::default(),
        }
    }

    // Reuse a real confirmed project activation for lifetime and shared budgets.
    // File approval alone never supplies the separately injected content grant.
    fn session(&self, window: &Window, content_granted: bool) -> Session {
        let mut start = Start::in_opening(
            &component(&[NativePermission::ProjectFilesRead]),
            PermissionMode::Secure,
            window.document(),
            self.now,
            self.opening.clone(),
        );
        let credential = start.attach();
        start.send(start.confirm(&credential)).unwrap();
        let opening = start.opening.take().unwrap().identity();
        let access = content_granted.then(|| Access {
            lease: start
                .activation
                .control(&start.document, &credential, self.now)
                .unwrap(),
            opening,
            revoked: Rc::new(Cell::new(false)),
        });
        Session {
            start,
            credential,
            access,
        }
    }

    fn check(&self, access: &Access) -> Result<(), Code> {
        let opening = self.opening.as_ref().ok_or(Code::Revoked)?;
        if !opening.identity().ptr_eq(&access.opening)
            || access.revoked.get()
            || access.lease.gate(self.now)? != Gate::Confirmed
        {
            return Err(Code::Revoked);
        }
        Ok(())
    }

    fn version(&self, mode: Mode) -> String {
        format!("capture-{}", self.versions[mode as usize])
    }

    fn edit(&mut self, id: &str, body: Vec<Block>) -> Result<(), Code> {
        let change = self.history.edit(id, body)?;
        self.notify(Mode::Live, change);
        Ok(())
    }

    fn outline(&mut self, update: impl FnOnce(&mut Revision)) {
        let before = self.history.live.clone();
        update(Rc::make_mut(&mut self.history.live));
        let change = Change::between(&before, &self.history.live);
        self.notify(Mode::Live, change);
    }

    fn confirm(&mut self) -> Result<(), Code> {
        let before = self.history.current(Mode::Recorded).clone();
        let recovery = self.history.uncertain;
        self.history.confirm()?;
        if recovery {
            self.notify(Mode::Live, Change::full());
            self.notify(Mode::Recorded, Change::full());
        } else {
            let change = Change::between(&before, self.history.current(Mode::Recorded));
            self.notify(Mode::Recorded, change);
        }
        Ok(())
    }

    fn visit(&mut self, index: usize) -> Result<(), Code> {
        let before = self.history.live.clone();
        self.history.visit(index)?;
        let change = Change::between(&before, &self.history.live);
        self.notify(Mode::Live, change.clone());
        self.notify(Mode::Recorded, change);
        Ok(())
    }

    fn advance(&mut self, seconds: u64) {
        self.now += Duration::from_secs(seconds);
        self.poll();
    }

    fn elapse_setup(&mut self) {
        self.now += std::mem::take(&mut self.setup_delay);
    }

    fn poll(&mut self) {
        self.requests.poll(self.now);
        for slot in &self.slots {
            if slot.key.0.get().is_none() {
                if self.check(&slot.access).is_err() {
                    slot.key.0.set(Some(Code::Revoked));
                } else if self.now >= slot.expires {
                    slot.key.0.set(Some(Code::DeadlineExceeded));
                }
            }
        }
        self.slots
            .retain(|s| s.key.0.get().is_none() || s.readers > 0);
        self.listeners.retain(|l| {
            if l.access.revoked.get() || l.work.check().is_err() {
                let _ = self.requests.finish(&l.work, self.now);
                return false;
            }
            true
        });
    }

    fn capacity(&self, access: &Access, bytes: usize) -> Result<usize, Code> {
        let mut counts = [1; 3];
        let mut retained = [bytes; 3];
        for slot in &self.slots {
            let lease = &slot.access.lease;
            let scopes = [
                lease.same_activation(&access.lease),
                lease.same_window(&access.lease),
                true,
            ];
            for (i, applies) in scopes.into_iter().enumerate() {
                if applies {
                    counts[i] += 1;
                    retained[i] += slot.bytes;
                }
            }
        }
        for (i, limit) in [2, 4, 8].into_iter().enumerate() {
            if counts[i] > limit || retained[i] > limit * 8 * MIB {
                return Err(Code::LimitExceeded);
            }
        }
        Ok(retained[2])
    }

    fn capture(&mut self, access: &Access, mode: Mode) -> Result<Snapshot, Code> {
        self.poll();
        self.check(access)?;
        if self.history.uncertain {
            return Err(Code::Unavailable);
        }
        self.capacity(access, 0)?;
        let work = self
            .requests
            .reserve(&access.lease, Reservation::Capture, self.now)?;
        let revision = self.history.current(mode).clone();
        let version = self.version(mode);
        let charge = revision.charge(mode, self.history.current(Mode::Recorded), &version);
        self.elapse_setup();
        self.requests.finish(&work, self.now)?;
        self.check(access)?;
        let bytes = charge?;
        let retained = self.capacity(access, bytes)?;
        let positions: HashMap<_, _> = revision
            .chapters
            .iter()
            .enumerate()
            .map(|(i, c)| (c.summary.id.clone(), i))
            .collect();
        if positions.len() != revision.chapters.len() {
            return Err(Code::UnsupportedEntry);
        }
        self.metrics.peak_retained = self.metrics.peak_retained.max(retained);
        let key = Snapshot(Rc::new(Cell::new(None)));
        self.slots.push(Slot {
            key: key.clone(),
            access: access.clone(),
            revision,
            version,
            positions,
            expires: self.now + Duration::from_secs(60),
            bytes,
            readers: 0,
        });
        Ok(key)
    }

    fn slot(&self, access: &Access, key: &Snapshot) -> Result<&Slot, Code> {
        self.check(access)?;
        if let Some(code) = key.0.get() {
            return Err(code);
        }
        self.slots
            .iter()
            .find(|s| Rc::ptr_eq(&s.key.0, &key.0) && s.access.lease.same_activation(&access.lease))
            .ok_or(Code::Revoked)
    }

    // Fixture-only publication checkpoint. No history state is exposed to the consumer.
    fn current_at_delivery(
        &self,
        access: &Access,
        key: &Snapshot,
        mode: Mode,
    ) -> Result<bool, Code> {
        let slot = self.slot(access, key)?;
        if self.history.uncertain {
            return Err(Code::Unavailable);
        }
        Ok(slot.version == self.version(mode))
    }

    fn summaries(&self, access: &Access, key: &Snapshot) -> Result<Vec<Summary>, Code> {
        let slot = self.slot(access, key)?;
        Ok(slot
            .revision
            .chapters
            .iter()
            .map(|c| c.summary.clone())
            .collect())
    }

    fn dispose(&mut self, key: &Snapshot) {
        if key.0.get().is_none() {
            key.0.set(Some(Code::Cancelled));
        }
        self.poll();
    }

    fn begin(&mut self, access: &Access, key: &Snapshot, id: &str) -> Result<Read, Code> {
        self.poll();
        let slot = self.slot(access, key)?;
        let index = *slot.positions.get(id).ok_or(Code::NotFound)?;
        let work = self
            .requests
            .reserve(&access.lease, Reservation::Chapter, self.now)?;
        let slot = self
            .slots
            .iter_mut()
            .find(|s| Rc::ptr_eq(&s.key.0, &key.0))
            .unwrap();
        slot.readers += 1;
        Ok(Read {
            key: key.clone(),
            work,
            index,
        })
    }

    fn finish(&mut self, read: Read, abort: bool) -> Result<Vec<Block>, Code> {
        self.poll();
        let slot = self
            .slots
            .iter_mut()
            .find(|s| Rc::ptr_eq(&s.key.0, &read.key.0))
            .unwrap();
        slot.readers -= 1;
        let result = if let Some(code) = read.key.0.get() {
            Err(code)
        } else if abort {
            Err(Code::Cancelled)
        } else if let Err(code) = read.work.check() {
            Err(code)
        } else {
            self.metrics.reads += 1;
            slot.revision.chapters[read.index].load()
        };
        let delivery = self.requests.finish(&read.work, self.now);
        self.poll();
        if let Some(code) = read.key.0.get() {
            return Err(code);
        }
        delivery?;
        let body = result?;
        let bytes = model::encoded(&body);
        self.metrics.peak_body = self.metrics.peak_body.max(bytes);
        Ok(body)
    }

    fn read(&mut self, access: &Access, key: &Snapshot, id: &str) -> Result<Vec<Block>, Code> {
        let read = self.begin(access, key, id)?;
        self.finish(read, false)
    }
}
