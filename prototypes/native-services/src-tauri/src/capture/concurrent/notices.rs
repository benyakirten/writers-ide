use super::*;
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};

#[cfg(test)]
mod tests;

const MAX_IDS: usize = 256;
const MAX_BYTES: usize = 16 * 1024;

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Change {
    pub(super) version: u64,
    pub(super) outline_changed: bool,
    pub(super) changed_chapter_ids: Option<BTreeSet<String>>,
}

#[derive(Default)]
struct Pending {
    outline: bool,
    version: u64,
    ids: BTreeSet<String>,
    // JSON strings and intervening commas, excluding the array brackets.
    id_bytes: usize,
    unknown: bool,
}

impl Pending {
    fn combine(&mut self, version: u64, outline: bool, ids: Option<&[String]>) {
        self.version = version;
        self.outline |= outline;
        if self.unknown {
            return;
        }
        let fits = ids.is_some_and(|more| self.extend(more));
        if !fits {
            self.unknown = true;
            self.ids.clear();
            self.id_bytes = 0;
        }
    }

    fn extend(&mut self, more: &[String]) -> bool {
        // The version width can change even when no IDs are added.
        let empty = Change {
            version: self.version,
            outline_changed: self.outline,
            changed_chapter_ids: Some(BTreeSet::new()),
        };
        let header = serde_json::to_vec(&empty).unwrap().len();
        let budget = MAX_BYTES - header;
        if self.id_bytes > budget {
            return false;
        }
        for id in more {
            if id.len() > budget {
                return false;
            }
            if self.ids.contains(id) {
                continue;
            }
            if self.ids.len() == MAX_IDS || self.id_bytes + id.len() > budget {
                return false;
            }
            let encoded = serde_json::to_string(id).unwrap();
            let bytes = encoded.len() + usize::from(!self.ids.is_empty());
            if self.id_bytes + bytes > budget {
                return false;
            }
            self.id_bytes += bytes;
            self.ids.insert(id.clone());
        }
        true
    }

    fn into_change(self) -> Change {
        Change {
            version: self.version,
            outline_changed: self.outline,
            changed_chapter_ids: (!self.unknown).then_some(self.ids),
        }
    }
}

struct Delivery {
    id: Option<String>,
    change: Option<Change>,
}

impl Delivery {
    fn ready(change: Change) -> Self {
        Self {
            id: None,
            change: Some(change),
        }
    }
}

struct Listener {
    lease: Lease,
    work: Work,
    mode: Mode,
    setup: bool,
    current: Option<Delivery>,
    pending: Option<Pending>,
}

#[derive(Default)]
pub(super) struct Notices {
    listeners: HashMap<String, Listener>,
}

impl Notices {
    pub(super) fn poll(&mut self, requests: &mut Requests, now: Instant) {
        requests.poll(now);
        self.listeners.retain(|_, listener| {
            if listener.work.check().is_ok() {
                return true;
            }
            let _ = requests.finish(&listener.work, now);
            false
        });
    }

    pub(super) fn idle(&self) -> bool {
        self.listeners.is_empty()
    }

    pub(super) fn subscribe(
        &mut self,
        requests: &mut Requests,
        lease: &Lease,
        mode: Mode,
        version: u64,
        now: Instant,
    ) -> Result<String> {
        let registration = token()?;
        if self.listeners.contains_key(&registration) {
            return Err(Code::Unavailable);
        }
        let work = requests.reserve_fixture(
            lease,
            registration.clone(),
            Reservation::Subscription,
            now,
        )?;
        let listener = Listener {
            lease: lease.clone(),
            work,
            mode,
            setup: true,
            current: None,
            pending: None,
        };
        self.listeners.insert(registration.clone(), listener);
        // The owner supplies the version in this same serialized opening turn.
        let listener = self.listeners.get_mut(&registration).unwrap();
        listener.current = Some(Delivery::ready(Change {
            version,
            outline_changed: true,
            changed_chapter_ids: None,
        }));
        Ok(registration)
    }

    pub(super) fn notify(
        &mut self,
        mode: Mode,
        version: u64,
        outline: bool,
        ids: Option<&[String]>,
    ) {
        for listener in self.listeners.values_mut().filter(|l| l.mode == mode) {
            let pending = listener.pending.get_or_insert_with(Pending::default);
            pending.combine(version, outline, ids);
            if listener.current.is_none() {
                let change = listener.pending.take().unwrap().into_change();
                listener.current = Some(Delivery::ready(change));
            }
        }
    }

    fn listener(
        &mut self,
        lease: &Lease,
        registration: &str,
        now: Instant,
    ) -> Result<&mut Listener> {
        lease.gate(now)?;
        let listener = self.listeners.get_mut(registration).ok_or(Code::Revoked)?;
        if !listener.lease.same_activation(lease) {
            return Err(Code::Revoked);
        }
        listener.work.check()?;
        Ok(listener)
    }

    pub(super) fn next(
        &mut self,
        lease: &Lease,
        registration: &str,
        now: Instant,
    ) -> Result<Option<String>> {
        let listener = self.listener(lease, registration, now)?;
        let Some(current) = &mut listener.current else {
            return Ok(None);
        };
        if current.id.is_some() {
            return Ok(None);
        }
        let id = token()?;
        current.id = Some(id.clone());
        Ok(Some(id))
    }

    pub(super) fn take(
        &mut self,
        lease: &Lease,
        registration: &str,
        delivery: &str,
        now: Instant,
    ) -> Result<Change> {
        let listener = self.listener(lease, registration, now)?;
        listener
            .current
            .as_mut()
            .filter(|current| current.id.as_deref() == Some(delivery))
            .and_then(|current| current.change.take())
            .ok_or(Code::InvalidInput)
    }

    pub(super) fn ack(
        &mut self,
        requests: &mut Requests,
        lease: &Lease,
        registration: &str,
        delivery: &str,
        now: Instant,
    ) -> Result<()> {
        let listener = self.listener(lease, registration, now)?;
        let Some(current) = &listener.current else {
            return Ok(());
        };
        if current.id.as_deref() != Some(delivery) || current.change.is_some() {
            return Ok(());
        }
        if listener.setup {
            requests.established(&listener.work, now)?;
            listener.setup = false;
        }
        listener.current = listener
            .pending
            .take()
            .map(|p| Delivery::ready(p.into_change()));
        Ok(())
    }

    pub(super) fn dispose(
        &mut self,
        requests: &mut Requests,
        lease: &Lease,
        registration: &str,
        now: Instant,
    ) -> Result<()> {
        self.listener(lease, registration, now)?;
        let listener = self.listeners.remove(registration).unwrap();
        requests.finish(&listener.work, now)
    }
}
