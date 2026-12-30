//! Native state for two fixed WebViews. No transport calls while the state is locked.
use super::{
    activation::{Activation, Authorization, Document, Opening, Window},
    fixture,
    index::Index,
    requests::{Requests, Work},
    wire::{
        request::{Request, Service},
        Code,
    },
};
use crate::plugin_registry::{
    NativePermission::{ProjectFilesList, ProjectFilesRead},
    PermissionMode::Secure,
};
use serde_json::Value;
use std::{
    sync::{Mutex, MutexGuard},
    time::Instant,
};
use tauri::ipc::Channel;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Role {
    Workspace,
    Probe,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::Probe => "probe",
        }
    }

    pub fn entry(self) -> &'static str {
        match self {
            Self::Workspace => "workspace.html",
            Self::Probe => "probe.html",
        }
    }

    pub fn accepts(self, url: &tauri::Url) -> bool {
        let local = matches!(
            (url.scheme(), url.host_str()),
            ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost"))
        );
        local
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == format!("/{}", self.entry())
            && url.query().is_none()
            && url.fragment().is_none()
    }
}

pub(super) struct Reader {
    pub document: Document,
    pub opening: Opening,
    _authorization: Authorization,
    pub activation: Activation,
    pub offers: Channel<Value>,
}

impl Reader {
    fn new(window: &Window, offers: Channel<Value>, round: u8) -> Result<(Self, Vec<u8>), Code> {
        let document = window.document();
        let opening = Opening::new(fixture::PROJECT);
        let permission = if round == 2 {
            ProjectFilesList
        } else {
            ProjectFilesRead
        };
        let component = fixture::component(&[permission]);
        let authorization = Authorization::new(&document, &component, Secure, Some(&opening))?;
        let (activation, offer) = Activation::start(&authorization, Instant::now())?;
        Ok((
            Self {
                document,
                opening,
                _authorization: authorization,
                activation,
                offers,
            },
            offer,
        ))
    }
}

#[derive(Default)]
pub(super) struct Peer {
    pub round: u8,
    pub session: Option<String>,
    pub passed: bool,
    ready: bool,
    pub generation: u64,
}

impl Peer {
    pub fn handshake(&mut self, role: Role) -> Result<String, Code> {
        let rounds = if role == Role::Workspace { 3 } else { 1 };
        if !self.ready || self.passed || self.session.is_some() || self.round >= rounds {
            return Err(Code::Revoked);
        }
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| Code::Unavailable)?;
        let session = format!("{:032x}", u128::from_be_bytes(bytes));
        self.round += 1;
        self.session = Some(session.clone());
        Ok(session)
    }

    pub fn verify(&self, session: &str) -> Result<(), Code> {
        if !self.passed && self.session.as_deref() == Some(session) {
            Ok(())
        } else {
            Err(Code::Revoked)
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    window: Window,
    pub workspace: Peer,
    pub probe: Peer,
    pub reader: Option<Reader>,
    pub requests: Requests,
    pub index: Index,
    pub setups: usize,
    pub pending: usize,
    pub cancelled: usize,
    pub ended_at_capacity: bool,
    pub read_delivered: bool,
    pub reloaded: bool,
}

impl State {
    pub fn peer(&mut self, role: Role) -> &mut Peer {
        match role {
            Role::Workspace => &mut self.workspace,
            Role::Probe => &mut self.probe,
        }
    }

    pub fn enroll(&mut self, session: &str, channel: Channel<Value>) -> Result<Vec<u8>, Code> {
        self.workspace.verify(session)?;
        if self.reader.is_some() {
            return Err(Code::Revoked);
        }
        let (reader, offer) = Reader::new(&self.window, channel, self.workspace.round)?;
        self.reader = Some(reader);
        Ok(offer)
    }

    pub fn reader(&mut self) -> Result<&mut Reader, Code> {
        self.reader.as_mut().ok_or(Code::Revoked)
    }

    pub fn lifecycle(&mut self, request: Request) -> Result<Vec<u8>, Code> {
        let now = Instant::now();
        let ending = matches!(request, Request::End { .. });
        let reader = self.reader()?;
        let reply = reader.activation.handle(&reader.document, request, now)?;
        if ending && self.pending == 2 {
            self.ended_at_capacity = true;
        }
        self.requests.poll(now);
        Ok(reply)
    }

    pub fn control(&mut self, request: Request) -> Result<(), Code> {
        let reader = self.reader.as_mut().ok_or(Code::Revoked)?;
        self.requests.control(
            &mut reader.activation,
            &reader.document,
            request,
            Instant::now(),
        )
    }

    pub fn admit(&mut self, request: Request) -> Result<Work, Code> {
        let reader = self.reader.as_mut().ok_or(Code::Revoked)?;
        let now = Instant::now();
        // Only reads have workers. Check authority even for direct calls bypassing the SDK.
        if !matches!(
            request,
            Request::Service {
                operation: Service::Read { .. },
                ..
            }
        ) {
            reader
                .activation
                .authorize(&reader.document, Some(&reader.opening), &request, now)?;
            return Err(Code::Unavailable);
        }
        // Cancelled setup waits can outlive their request record until the task wakes.
        if self.pending >= 8 {
            reader
                .activation
                .authorize(&reader.document, Some(&reader.opening), &request, now)?;
            return Err(Code::LimitExceeded);
        }
        let work = self.requests.admit(
            &mut reader.activation,
            &reader.document,
            Some(&reader.opening),
            request,
            now,
        )?;
        self.pending += 1;
        Ok(work)
    }

    pub fn settle(&mut self, result: Result<Vec<u8>, Code>) -> Result<Vec<u8>, Code> {
        self.pending -= 1;
        match &result {
            Ok(_) => self.read_delivered = true,
            Err(Code::Cancelled) => self.cancelled += 1,
            _ => {}
        }
        result
    }

    pub fn passed(&self) -> bool {
        self.workspace.passed
            && self.probe.passed
            && self.workspace.round == 3
            && self.index.passed()
            && self.setups == 0
            && self.reloaded
            && self.read_delivered
            && self.ended_at_capacity
            && self.cancelled == 1
            && self.pending == 0
    }
}

#[derive(Default)]
pub(super) struct Host(Mutex<State>);

impl Host {
    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().expect("native fixture owner failed")
    }

    // Dropping a channel can call into Tauri. Retire the activation under the lock,
    // but release the channel only after unlocking. Late send failures are scoped.
    pub fn reset(&self, role: Role, expected: Option<&str>, ready: bool) {
        let mut state = self.lock();
        let peer = state.peer(role);
        if expected.is_some() && peer.session.as_deref() != expected {
            return;
        }
        peer.generation += 1;
        peer.session = None;
        peer.ready = ready;
        if role == Role::Workspace {
            let mut old = state.reader.take();
            if let Some(reader) = old.as_mut() {
                reader.activation.revoke();
                state.requests.poll(Instant::now());
                if state.workspace.round == 1 {
                    state.reloaded = state.read_delivered;
                } else if state.workspace.round == 2 {
                    state.index.record_reload();
                }
            }
            let retired = state.retire_stopped();
            drop(state);
            drop(retired);
            drop(old);
        }
    }
}
