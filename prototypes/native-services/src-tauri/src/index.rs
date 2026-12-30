//! Synthetic query-visible status and per-registration flow control. No filesystem watcher.
use super::{
    host::{Host, State},
    requests::Work,
    wire::{
        reply,
        request::{Request, Service},
        Code,
    },
};
#[cfg(test)]
#[path = "index_tests.rs"]
mod tests;

use serde_json::Value;
use std::time::{Duration, Instant};
use tauri::ipc::Channel;

#[derive(Clone, Copy, Default)]
struct Snapshot {
    revision: u32,
    reconciling: bool,
}

struct Delivery {
    id: String,
    // Moving the bytes out consumes the take. The ID stays until acknowledgement.
    payload: Option<Vec<u8>>,
}

pub(super) struct Registration {
    request_id: String,
    work: Work,
    channel: Channel<Value>,
    established: bool,
    current: Option<Delivery>,
    latest: Option<Snapshot>,
}

pub(super) struct Notice {
    channel: Channel<Value>,
    id: String,
    message: Value,
}

impl Registration {
    fn prepare(&mut self, snapshot: Snapshot) -> Result<Notice, Code> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| Code::Unavailable)?;
        let id = format!("{:032x}", u128::from_be_bytes(bytes));
        let status = reply::Status {
            revision: &snapshot.revision.to_string(),
            initialized: true,
            reconciling: snapshot.reconciling,
            needs_reconciliation: false,
            last_reconciled_at: None,
            last_error: None,
        };
        let payload = reply::taken(&self.request_id, &id, &status)?;
        let encoded = reply::notice(&self.request_id, &id)?;
        let message = serde_json::from_slice(&encoded).map_err(|_| Code::Unavailable)?;
        self.current = Some(Delivery {
            id: id.clone(),
            payload: Some(payload),
        });
        Ok(Notice {
            channel: self.channel.clone(),
            id,
            message,
        })
    }

    fn matches(&self, id: &str) -> bool {
        self.current
            .as_ref()
            .is_some_and(|delivery| delivery.id == id)
    }
}

#[derive(Default)]
pub(super) struct Index {
    entries: Vec<Registration>,
    snapshot: Snapshot,
    pub peak: usize,
    max_subscribers: usize,
    reloaded: bool,
    advancing: bool,
}

impl Index {
    pub fn count(&self) -> usize {
        self.entries.len()
    }

    pub fn record_reload(&mut self) {
        self.reloaded = self.entries.len() == 1 && self.entries[0].established;
    }

    pub fn passed(&self) -> bool {
        self.reloaded
            && self.entries.is_empty()
            && self.peak == 2
            && self.max_subscribers == 4
            && self.snapshot.reconciling
            && !self.advancing
    }

    fn publish(&mut self, snapshot: Snapshot, notices: &mut Vec<Notice>) -> Result<(), Code> {
        self.snapshot = snapshot;
        for entry in &mut self.entries {
            if entry.work.check().is_err() {
                continue;
            }
            if entry.current.is_some() {
                entry.latest = Some(snapshot);
                let retained =
                    usize::from(entry.current.is_some()) + usize::from(entry.latest.is_some());
                self.peak = self.peak.max(retained);
            } else {
                notices.push(entry.prepare(snapshot)?);
            }
        }
        Ok(())
    }
}

impl State {
    // Return ownership so channel destructors run outside the state lock.
    pub fn retire_stopped(&mut self) -> Vec<Registration> {
        let now = Instant::now();
        self.requests.poll(now);
        let mut retired = Vec::new();
        for i in (0..self.index.entries.len()).rev() {
            if self.index.entries[i].work.check().is_err() {
                let entry = self.index.entries.swap_remove(i);
                let _ = self.requests.finish(&entry.work, now);
                retired.push(entry);
            }
        }
        retired
    }

    pub fn subscribe(&mut self, request: Request) -> Result<Work, Code> {
        let reader = self.reader.as_mut().ok_or(Code::Revoked)?;
        // Even cancelled gate waits retain a handler until the next wakeup.
        if self.setups >= 4 {
            reader.activation.authorize(
                &reader.document,
                Some(&reader.opening),
                &request,
                Instant::now(),
            )?;
            return Err(Code::LimitExceeded);
        }
        let work = self.requests.admit(
            &mut reader.activation,
            &reader.document,
            Some(&reader.opening),
            request,
            Instant::now(),
        )?;
        self.setups += 1;
        Ok(work)
    }

    fn start_subscription(
        &mut self,
        work: &Work,
        request_id: &str,
        channel: &Channel<Value>,
    ) -> Result<Option<Notice>, Code> {
        let now = Instant::now();
        match self.requests.start(work, now)? {
            None => return Ok(None),
            Some(Service::SubscribeIndex) => {}
            Some(_) => unreachable!("only subscription requests carry a channel"),
        }
        let index = &mut self.index;
        // Installation and initial capture are serialized with every synthetic commit.
        let mut entry = Registration {
            request_id: request_id.into(),
            work: work.clone(),
            channel: channel.clone(),
            established: false,
            current: None,
            latest: None,
        };
        let notice = match entry.prepare(index.snapshot) {
            Ok(notice) => notice,
            Err(code) => {
                let _ = self.requests.finish(work, now);
                return Err(code);
            }
        };
        index.entries.push(entry);
        index.max_subscribers = index.max_subscribers.max(index.count());
        index.peak = index.peak.max(1);
        Ok(Some(notice))
    }

    fn authorize_delivery(&mut self, request: &Request, now: Instant) -> Result<(), Code> {
        let reader = self.reader()?;
        reader
            .activation
            .authorize(&reader.document, Some(&reader.opening), request, now)?;
        Ok(())
    }

    pub fn take(&mut self, request: Request) -> Result<Vec<u8>, Code> {
        let now = Instant::now();
        self.authorize_delivery(&request, now)?;
        let Request::TakeIndex {
            request_id,
            delivery_id,
            ..
        } = request
        else {
            return Err(Code::InvalidInput);
        };
        let entry = self
            .index
            .entries
            .iter_mut()
            .find(|entry| entry.request_id == request_id && entry.matches(&delivery_id))
            .ok_or(Code::InvalidInput)?;
        self.requests.checkpoint(&entry.work, now)?;
        entry
            .current
            .as_mut()
            .and_then(|delivery| delivery.payload.take())
            .ok_or(Code::InvalidInput)
    }

    pub fn acknowledge(&mut self, request: Request) -> Result<Option<Notice>, Code> {
        let now = Instant::now();
        self.authorize_delivery(&request, now)?;
        let Request::AckIndex {
            request_id,
            delivery_id,
            ..
        } = request
        else {
            return Err(Code::InvalidInput);
        };
        let Some(entry) = self
            .index
            .entries
            .iter_mut()
            .find(|entry| entry.request_id == request_id && entry.matches(&delivery_id))
        else {
            return Ok(None);
        };
        if entry
            .current
            .as_ref()
            .is_some_and(|current| current.payload.is_some())
        {
            return Ok(None);
        }
        self.requests.checkpoint(&entry.work, now)?;
        if !entry.established {
            self.requests.established(&entry.work, now)?;
            entry.established = true;
        }
        entry.current = None;
        entry
            .latest
            .take()
            .map(|latest| entry.prepare(latest))
            .transpose()
    }
}

impl Host {
    pub fn notify(&self, notice: Notice) -> Result<(), Code> {
        {
            let mut state = self.lock();
            state.requests.poll(Instant::now());
            let live = state
                .index
                .entries
                .iter()
                .any(|entry| entry.matches(&notice.id) && entry.work.check().is_ok());
            if !live {
                return Ok(());
            }
        }
        if notice.channel.send(notice.message).is_ok() {
            return Ok(());
        }
        let mut state = self.lock();
        // A delayed send failure cannot close a replacement registration.
        if let Some(i) = state
            .index
            .entries
            .iter()
            .position(|entry| entry.matches(&notice.id))
        {
            let entry = state.index.entries.swap_remove(i);
            let _ = state.requests.finish(&entry.work, Instant::now());
            drop(state);
            drop(entry);
        }
        Err(Code::Unavailable)
    }

    pub async fn setup_index(
        &self,
        work: Work,
        id: String,
        channel: Channel<Value>,
    ) -> Result<(), Code> {
        let result = self.wait_for_receipt(&work, &id, &channel).await;
        let mut state = self.lock();
        state.setups -= 1;
        let retired = state.retire_stopped();
        drop(state);
        drop(retired);
        result
    }

    async fn wait_for_receipt(
        &self,
        work: &Work,
        id: &str,
        channel: &Channel<Value>,
    ) -> Result<(), Code> {
        let mut started = false;
        loop {
            let notice = {
                let mut state = self.lock();
                if started {
                    state.requests.checkpoint(work, Instant::now())?;
                    if state
                        .index
                        .entries
                        .iter()
                        .any(|entry| entry.request_id == id && entry.established)
                    {
                        return Ok(());
                    }
                    None
                } else {
                    state.start_subscription(work, id, channel)?
                }
            };
            if let Some(notice) = notice {
                self.notify(notice)?;
                started = true;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    pub async fn advance(&self, session: &str) -> Result<(), Code> {
        let (start, end, reconciling) = {
            let mut state = self.lock();
            state.workspace.verify(session)?;
            let index = &mut state.index;
            if index.advancing || index.snapshot.reconciling || index.entries.is_empty() {
                return Err(Code::InvalidInput);
            }
            index.advancing = true;
            match index.snapshot.revision {
                0 => (1, 1, false),
                1 => (2, 10_001, false),
                _ => (10_001, 10_001, true),
            }
        };
        let mut failed = false;
        for first in (start..=end).step_by(100) {
            let mut notices = Vec::new();
            {
                let mut state = self.lock();
                if let Err(code) = state.workspace.verify(session) {
                    state.index.advancing = false;
                    return Err(code);
                }
                state.requests.poll(Instant::now());
                for revision in first..=end.min(first + 99) {
                    let snapshot = Snapshot {
                        revision,
                        reconciling,
                    };
                    if state.index.publish(snapshot, &mut notices).is_err() {
                        failed = true;
                        break;
                    }
                }
            }
            for notice in notices {
                if self.notify(notice).is_err() {
                    failed = true;
                }
            }
            tokio::task::yield_now().await;
        }
        self.lock().index.advancing = false;
        if failed {
            return Err(Code::Unavailable);
        }
        Ok(())
    }
}
