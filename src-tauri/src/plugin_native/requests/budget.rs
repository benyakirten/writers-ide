use super::{Call, State};
use crate::plugin_native::wire::{request::Service, Code, READ_BYTES};

#[derive(Default)]
struct Usage {
    calls: usize,
    subscriptions: usize,
    links: usize,
    reads: usize,
    bytes: usize,
}

const MIB: usize = 1024 * 1024;
const ACTIVATION: Usage = Usage {
    calls: 8,
    subscriptions: 4,
    links: 2,
    reads: 2,
    bytes: 32 * MIB,
};
const WINDOW: Usage = Usage {
    calls: 32,
    subscriptions: 16,
    links: 8,
    reads: 4,
    bytes: 32 * MIB,
};
const PROCESS: Usage = Usage {
    calls: 64,
    subscriptions: 32,
    links: 16,
    reads: 8,
    bytes: 64 * MIB,
};

impl Usage {
    fn count(&mut self, call: &Call) {
        if call.state != State::Subscribed {
            self.calls += 1;
        }
        match call.operation {
            Service::Read { .. } => {
                self.reads += 1;
                // No file has been probed. Reserve the entire possible reply.
                self.bytes += READ_BYTES;
            }
            Service::Open { .. } => self.links += 1,
            Service::SubscribeIndex => self.subscriptions += 1,
            Service::QueryIndex { .. } => {}
        }
    }

    fn fits(&self, limit: &Self) -> bool {
        self.calls <= limit.calls
            && self.subscriptions <= limit.subscriptions
            && self.links <= limit.links
            && self.reads <= limit.reads
            && self.bytes <= limit.bytes
    }
}

// Recount at most 64 calls and 32 established subscriptions. No per-window maps
// or independent counters to roll back on refusal, cancellation or cleanup.
pub(super) fn check(live: &[Call], candidate: &Call) -> Result<(), Code> {
    let mut activation = Usage::default();
    let mut window = Usage::default();
    let mut process = Usage::default();
    for call in live.iter().chain([candidate]) {
        process.count(call);
        if candidate.lease.same_window(&call.lease) {
            window.count(call);
        }
        if candidate.lease.same_activation(&call.lease) {
            activation.count(call);
        }
    }
    if activation.fits(&ACTIVATION) && window.fits(&WINDOW) && process.fits(&PROCESS) {
        Ok(())
    } else {
        Err(Code::LimitExceeded)
    }
}
