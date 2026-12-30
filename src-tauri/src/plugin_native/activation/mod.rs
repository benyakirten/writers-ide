//! One isolated native start. The Rust owner must serialize lifecycle events and checks.
//! Neither the document nor the authorization comes from a wire message.
mod permissions;

use super::wire::{reply, request::Request, Code};
use crate::plugin_registry::{EnablementComponent, PermissionDecision, PermissionMode};
use permissions::Grants;
pub(super) use permissions::Opening;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

const REDEEM: Duration = Duration::from_secs(10);
const CONFIRM: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct Document(Arc<()>);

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
        let binding = Binding {
            document: Arc::downgrade(&document.0),
            grants,
        };
        Ok(Self(Some(Arc::new(binding))))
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

enum Phase {
    Offered { ticket: String, until: Instant },
    Pending { credential: String, until: Instant },
    Active { credential: String, repeated: bool },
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
        let expired = match self.phase {
            Phase::Offered { until, .. } | Phase::Pending { until, .. } => now >= until,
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
        if !auth.document.ptr_eq(&Arc::downgrade(&caller.0)) {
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
                self.phase = Phase::Pending {
                    credential,
                    until: now + CONFIRM,
                };
                Ok(response)
            }
            Request::Confirm {
                attempt_id,
                credential,
            } if attempt_id == self.attempt_id => {
                match &mut self.phase {
                    Phase::Pending {
                        credential: expected,
                        ..
                    } if *expected == credential => {
                        self.phase = Phase::Active {
                            credential,
                            repeated: false,
                        };
                    }
                    Phase::Active {
                        credential: expected,
                        repeated,
                    } if *expected == credential => {
                        if *repeated {
                            return Err(Code::LimitExceeded);
                        }
                        *repeated = true;
                    }
                    _ => return Err(Code::Revoked),
                }
                reply::ack()
            }
            Request::Abandon { attempt_id }
                if attempt_id == self.attempt_id
                    && matches!(self.phase, Phase::Offered { .. } | Phase::Pending { .. }) =>
            {
                self.phase = Phase::Abandoned;
                reply::ack()
            }
            Request::End { credential } => {
                self.credential_gate(&credential)?;
                self.revoke();
                reply::ack()
            }
            Request::Service { .. } | Request::Control { .. } => Err(Code::InvalidInput),
            _ => Err(Code::Revoked),
        }
    }

    // The target is resolved by Rust, never selected by a request field.
    pub(super) fn authorize(
        &mut self,
        caller: &Document,
        target: Option<&Opening>,
        request: &Request,
        now: Instant,
    ) -> Result<Gate, Code> {
        let Request::Service {
            credential,
            operation,
            ..
        } = request
        else {
            return Err(Code::InvalidInput);
        };
        let binding = self.check(caller, now)?;
        let gate = self.credential_gate(credential)?;
        binding.grants.check_service(operation, target)?;
        Ok(gate)
    }

    fn credential_gate(&self, credential: &str) -> Result<Gate, Code> {
        match &self.phase {
            Phase::Pending {
                credential: expected,
                ..
            } if expected == credential => Ok(Gate::WaitForSetup),
            Phase::Active {
                credential: expected,
                ..
            } if expected == credential => Ok(Gate::Confirmed),
            _ => Err(Code::Revoked),
        }
    }
}
