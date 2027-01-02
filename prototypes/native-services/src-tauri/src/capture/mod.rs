//! The executable uses one opening, editor and consumer. Concurrent clients are Rust tests only.
#[cfg(test)]
mod authorization;
#[cfg(test)]
mod concurrent;
mod count;
mod data;
pub(super) mod measurement;
mod owner;
#[cfg(test)]
mod pool;
#[cfg(test)]
mod registry_fixture;
#[cfg(test)]
mod tests;
mod transport;
mod wire;

use super::{
    activation::{Activation, Authorization, Document, Gate, Lease, Opening, Window},
    fixture,
    requests::{Requests, Reservation, Work},
    wire::{
        request::{Control, Request},
        Code,
    },
};
use crate::plugin_registry::{NativePermission::ProjectFilesRead, PermissionMode::Secure};
use serde_json::{json, Value};
use std::time::Instant;

pub(super) use transport::run;

type Result<T> = std::result::Result<T, Code>;

fn random() -> Result<[u8; 16]> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| Code::Unavailable)?;
    Ok(bytes)
}

fn token() -> Result<String> {
    Ok(format!("{:032x}", u128::from_be_bytes(random()?)))
}

trait ConsumerAccess {
    fn confirmed(&mut self, credential: &str, now: Instant) -> Result<Lease>;
    fn session(&mut self) -> (&mut Activation, &Document);
}

impl ConsumerAccess for Reader {
    fn confirmed(&mut self, credential: &str, now: Instant) -> Result<Lease> {
        self.lease(credential, now)
    }

    fn session(&mut self) -> (&mut Activation, &Document) {
        (&mut self.activation, &self.document)
    }
}

// The real activation supplies the document, opening and lifetime checks. The
// separate synthetic grant never enters the manifest or registry vocabulary.
struct Reader {
    document: Document,
    _opening: Opening,
    _authorization: Authorization,
    activation: Activation,
    content_granted: bool,
}

impl Reader {
    fn new(window: &Window, content_granted: bool, now: Instant) -> Result<(Self, Value)> {
        let document = window.document();
        let opening = Opening::new(fixture::PROJECT);
        let component = fixture::component(&[ProjectFilesRead]);
        let authorization = Authorization::new(&document, &component, Secure, Some(&opening))?;
        let (activation, offer) = Activation::start(&authorization, now)?;
        let offer = serde_json::from_slice(&offer).map_err(|_| Code::Unavailable)?;
        Ok((
            Self {
                document,
                _opening: opening,
                _authorization: authorization,
                activation,
                content_granted,
            },
            offer,
        ))
    }

    fn lease(&mut self, credential: &str, now: Instant) -> Result<Lease> {
        let lease = self.activation.control(&self.document, credential, now)?;
        if lease.gate(now)? != Gate::Confirmed {
            return Err(Code::Unavailable);
        }
        if !self.content_granted {
            return Err(Code::PermissionDenied);
        }
        Ok(lease)
    }
}
