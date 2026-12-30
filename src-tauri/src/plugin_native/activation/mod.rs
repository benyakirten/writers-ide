//! One isolated native start. The Rust owner must serialize lifecycle events and checks.
//! Neither the document nor the authorization comes from a wire message.
use super::wire::{reply, request::Request, Code};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

const REDEEM: Duration = Duration::from_secs(10);
const CONFIRM: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct Document(Arc<()>);

// A stand-in for one exact Rust authorization, not a permission evaluator. The owner
// drops it when the snapshot, opening, dependencies or grants cease to be valid.
pub(super) struct Authorization(Arc<Binding>);

struct Binding {
    document: Weak<()>,
    project_files: bool,
    external_links: bool,
}

impl Authorization {
    pub(super) fn new(document: &Document, project_files: bool, external_links: bool) -> Self {
        Self(Arc::new(Binding {
            document: Arc::downgrade(&document.0),
            project_files,
            external_links,
        }))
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
        Self::offer(&authorization.0, now)
    }

    fn offer(authorization: &Arc<Binding>, now: Instant) -> Result<(Self, Vec<u8>), Code> {
        if authorization.document.upgrade().is_none() {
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
                    project_files: auth.project_files,
                    external_links: auth.external_links,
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

    // Confirmation alone never authorizes a service operation.
    pub(super) fn gate(
        &mut self,
        caller: &Document,
        credential: &str,
        now: Instant,
    ) -> Result<Gate, Code> {
        self.check(caller, now)?;
        self.credential_gate(credential)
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
