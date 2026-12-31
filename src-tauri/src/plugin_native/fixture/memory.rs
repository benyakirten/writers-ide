//! The only worker shared by the unit harness and the opt-in packaged read fixture.
use crate::plugin_native::{
    requests::Work,
    wire::{reply, Code},
};
use std::{sync::mpsc, time::Duration};
use tokio::sync::oneshot;

pub(super) const CONTENT: &[u8] = b"WIDE\0\xff\x80\n";
type Bytes = Result<Vec<u8>, Code>;

// Pause between chunks without sleeping or blocking the async owner.
pub(in crate::plugin_native) struct Pause {
    pub(super) reached: oneshot::Sender<()>,
    pub(super) resume: mpsc::Receiver<()>,
    pub(super) observed: Option<oneshot::Sender<Result<(), Code>>>,
}

impl Pause {
    pub(super) fn checkpoint(self, work: &Work) -> Result<(), Code> {
        self.reached.send(()).map_err(|_| Code::Unavailable)?;
        self.resume
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| Code::Unavailable)?;
        let checkpoint = work.check();
        if let Some(observer) = self.observed {
            let _ = observer.send(checkpoint);
        }
        checkpoint
    }
}

pub(in crate::plugin_native) fn read_memory(
    work: Work,
    found: bool,
    pause: Option<Pause>,
) -> Bytes {
    work.check()?;
    if !found {
        return Err(Code::NotFound);
    }
    let mut bytes = CONTENT[..4].to_vec();
    if let Some(pause) = pause {
        pause.checkpoint(&work)?;
    }
    work.check()?;
    bytes.extend_from_slice(&CONTENT[4..]);
    reply::read(bytes)
}
