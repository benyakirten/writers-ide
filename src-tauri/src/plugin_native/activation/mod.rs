//! One isolated native start. The Rust owner must serialize lifecycle events and checks.
//! Neither the document nor the authorization comes from a wire message.
mod permissions;

use super::wire::{reply, request::Request, Code};
use crate::plugin_registry::{EnablementComponent, PermissionDecision, PermissionMode};
use permissions::Grants;
pub(super) use permissions::Opening;
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

const REDEEM: Duration = Duration::from_secs(10);
const CONFIRM: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct Window(Arc<()>);

#[cfg_attr(test, derive(Default))]
pub(super) struct Document {
    identity: Arc<()>,
    window: Arc<()>,
}

impl Window {
    #[cfg(test)]
    pub(super) fn identity(&self) -> Weak<()> {
        Arc::downgrade(&self.0)
    }

    pub(super) fn document(&self) -> Document {
        Document {
            identity: Arc::new(()),
            window: self.0.clone(),
        }
    }
}

// The owner must drop this binding on artifact or dependency replacement.
pub(super) struct Authorization(Option<Arc<Binding>>);

struct Binding {
    document: Weak<()>,
    grants: Grants,
}

impl Authorization {
    pub(super) fn new(
        document: &Document,
        component: &EnablementComponent,
        mode: PermissionMode,
        opening: Option<&Opening>,
    ) -> Result<Self, Code> {
        let grants = Grants::evaluate(component, mode, opening)?;
        Ok(Self::bind(document, grants))
    }

    #[cfg(test)]
    pub(super) fn for_content(
        document: &Document,
        selected: &EnablementComponent,
        mode: PermissionMode,
        opening: &Opening,
    ) -> Result<Self, Code> {
        let grants = Grants::content_only(selected, mode, opening)?;
        Ok(Self::bind(document, grants))
    }

    fn bind(document: &Document, grants: Grants) -> Self {
        let binding = Binding {
            document: Arc::downgrade(&document.identity),
            grants,
        };
        Self(Some(Arc::new(binding)))
    }

    // Recheck the entire mandatory set. A later approval requires a new authorization.
    pub(super) fn revalidate(
        &mut self,
        mode: PermissionMode,
        decisions: &[PermissionDecision],
    ) -> Result<(), Code> {
        let binding = self.0.as_ref().ok_or(Code::Revoked)?;
        let result = binding.grants.check_coverage(mode, decisions);
        if result.is_err() {
            self.0 = None;
        }
        result
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Gate {
    WaitForSetup,
    Confirmed,
}

struct Setup {
    until: Instant,
    confirmed: OnceLock<()>,
}

// A pending call must observe confirmation without keeping any authority alive.
#[derive(Clone)]
pub(super) struct Lease {
    binding: Weak<Binding>,
    setup: Weak<Setup>,
    window: Weak<()>,
}

impl Lease {
    pub(super) fn same_activation(&self, other: &Self) -> bool {
        self.setup.ptr_eq(&other.setup)
    }

    pub(super) fn same_window(&self, other: &Self) -> bool {
        self.window.ptr_eq(&other.window)
    }

    pub(super) fn gate(&self, now: Instant) -> Result<Gate, Code> {
        let binding = self.binding.upgrade().ok_or(Code::Revoked)?;
        if binding.document.upgrade().is_none() || !binding.grants.live() {
            return Err(Code::Revoked);
        }
        let setup = self.setup.upgrade().ok_or(Code::Revoked)?;
        if setup.confirmed.get().is_some() {
            Ok(Gate::Confirmed)
        } else if now < setup.until {
            Ok(Gate::WaitForSetup)
        } else {
            Err(Code::Revoked)
        }
    }
}

enum Phase {
    Offered {
        ticket: String,
        until: Instant,
    },
    Attached {
        credential: String,
        setup: Arc<Setup>,
        repeated: bool,
    },
    Abandoned,
    Ended,
}

pub(super) struct Activation {
    authorization: Weak<Binding>,
    attempt_id: String,
    phase: Phase,
    recovered: bool,
}

fn opaque_id() -> Result<String, Code> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| Code::Unavailable)?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

impl Activation {
    pub(super) fn start(
        authorization: &Authorization,
        now: Instant,
    ) -> Result<(Self, Vec<u8>), Code> {
        let binding = authorization.0.as_ref().ok_or(Code::Revoked)?;
        Self::offer(binding, now)
    }

    fn offer(authorization: &Arc<Binding>, now: Instant) -> Result<(Self, Vec<u8>), Code> {
        if authorization.document.upgrade().is_none() || !authorization.grants.live() {
            return Err(Code::Revoked);
        }
        let attempt_id = opaque_id()?;
        let ticket = opaque_id()?;
        let offer = reply::offer(&attempt_id, &ticket)?;
        let activation = Self {
            authorization: Arc::downgrade(authorization),
            attempt_id,
            phase: Phase::Offered {
                ticket,
                until: now + REDEEM,
            },
            recovered: false,
        };
        Ok((activation, offer))
    }

    pub(super) fn revoke(&mut self) {
        self.phase = Phase::Ended;
    }

    // Also callable by the owner when no messages arrive. No background timer here.
    pub(super) fn expire(&mut self, now: Instant) {
        let expired = match &self.phase {
            Phase::Offered { until, .. } => now >= *until,
            Phase::Attached { setup, .. } => setup.confirmed.get().is_none() && now >= setup.until,
            _ => false,
        };
        let live = self
            .authorization
            .upgrade()
            .filter(|auth| auth.grants.live())
            .and_then(|auth| auth.document.upgrade());
        if expired || live.is_none() {
            self.revoke();
        }
    }

    fn check(&mut self, caller: &Document, now: Instant) -> Result<Arc<Binding>, Code> {
        self.expire(now);
        if matches!(self.phase, Phase::Ended) {
            return Err(Code::Revoked);
        }
        let auth = self.authorization.upgrade().ok_or(Code::Revoked)?;
        if !auth.document.ptr_eq(&Arc::downgrade(&caller.identity)) {
            return Err(Code::Revoked);
        }
        Ok(auth)
    }

    // Only the trusted coordinator can request recovery after observing abandonment.
    pub(super) fn recover(&mut self, caller: &Document, now: Instant) -> Result<Vec<u8>, Code> {
        let auth = self.check(caller, now)?;
        if !matches!(self.phase, Phase::Abandoned) {
            return Err(Code::Revoked);
        }
        self.revoke();
        if self.recovered {
            return Err(Code::LimitExceeded);
        }
        let (mut next, offer) = Self::offer(&auth, now)?;
        next.recovered = true;
        *self = next;
        Ok(offer)
    }

    pub(super) fn handle(
        &mut self,
        caller: &Document,
        request: Request,
        now: Instant,
    ) -> Result<Vec<u8>, Code> {
        let auth = self.check(caller, now)?;
        match request {
            Request::Attach { attempt_id, ticket } if attempt_id == self.attempt_id => {
                let Phase::Offered {
                    ticket: expected, ..
                } = &self.phase
                else {
                    return Err(Code::Revoked);
                };
                if ticket != *expected {
                    return Err(Code::Revoked);
                }
                // Consume before any fallible work. Never reissue a credential on replay.
                self.revoke();
                let credential = opaque_id()?;
                let response = reply::attached(reply::Attachment {
                    credential: &credential,
                    project_files: auth.grants.project_files(),
                    external_links: auth.grants.external_links(),
                })?;
                self.phase = Phase::Attached {
                    credential,
                    setup: Arc::new(Setup {
                        until: now + CONFIRM,
                        confirmed: OnceLock::new(),
                    }),
                    repeated: false,
                };
                Ok(response)
            }
            Request::Confirm {
                attempt_id,
                credential,
            } if attempt_id == self.attempt_id => {
                match &mut self.phase {
                    Phase::Attached {
                        credential: expected,
                        setup,
                        repeated,
                    } if *expected == credential => {
                        if *repeated {
                            return Err(Code::LimitExceeded);
                        }
                        // Only the first confirmation opens the gate. A lost reply
                        // permits one acknowledgement of the already-open gate.
                        *repeated = setup.confirmed.set(()).is_err();
                    }
                    _ => return Err(Code::Revoked),
                }
                reply::ack()
            }
            Request::Abandon { attempt_id }
                if attempt_id == self.attempt_id && self.can_abandon() =>
            {
                self.phase = Phase::Abandoned;
                reply::ack()
            }
            Request::End { credential } => {
                self.setup(&credential)?;
                self.revoke();
                reply::ack()
            }
            Request::Service { .. } | Request::Control { .. } => Err(Code::InvalidInput),
            _ => Err(Code::Revoked),
        }
    }

    fn can_abandon(&self) -> bool {
        match &self.phase {
            Phase::Offered { .. } => true,
            Phase::Attached { setup, .. } => setup.confirmed.get().is_none(),
            _ => false,
        }
    }

    // The target is resolved by Rust, never selected by a request field.
    pub(super) fn authorize(
        &mut self,
        caller: &Document,
        target: Option<&Opening>,
        request: &Request,
        now: Instant,
    ) -> Result<Lease, Code> {
        let (credential, operation) = match request {
            Request::Service {
                credential,
                operation,
                ..
            } => (credential, operation),
            Request::TakeIndex { credential, .. } | Request::AckIndex { credential, .. } => {
                (credential, &super::wire::request::Service::SubscribeIndex)
            }
            _ => return Err(Code::InvalidInput),
        };
        let binding = self.check(caller, now)?;
        let lease = self.lease(caller, credential)?;
        binding.grants.check_service(operation, target)?;
        Ok(lease)
    }

    #[cfg(test)]
    pub(super) fn content(
        &mut self,
        caller: &Document,
        opening: &Opening,
        credential: &str,
        now: Instant,
    ) -> Result<Lease, Code> {
        let binding = self.check(caller, now)?;
        let lease = self.lease(caller, credential)?;
        binding.grants.check_content(opening)?;
        Ok(lease)
    }

    pub(super) fn control(
        &mut self,
        caller: &Document,
        credential: &str,
        now: Instant,
    ) -> Result<Lease, Code> {
        self.check(caller, now)?;
        self.lease(caller, credential)
    }

    fn lease(&self, caller: &Document, credential: &str) -> Result<Lease, Code> {
        let setup = self.setup(credential)?;
        Ok(Lease {
            binding: self.authorization.clone(),
            setup: Arc::downgrade(setup),
            window: Arc::downgrade(&caller.window),
        })
    }

    fn setup(&self, credential: &str) -> Result<&Arc<Setup>, Code> {
        match &self.phase {
            Phase::Attached {
                credential: expected,
                setup,
                ..
            } if expected == credential => Ok(setup),
            _ => Err(Code::Revoked),
        }
    }
}
