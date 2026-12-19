use super::*;
use std::sync::Arc;
use tokio::{sync::oneshot, task::JoinHandle};

type DrainOutput = (Option<driver::Completion>, Result<(), RegistryError>);

pub(super) struct PendingDrain {
    tag: lifecycle::CloseTag,
    receiver: oneshot::Receiver<DrainOutput>,
    _task: JoinHandle<()>,
}

#[cfg(test)]
pub(super) struct DrainBarrier {
    pub entered: oneshot::Sender<()>,
    pub release: oneshot::Receiver<()>,
}

impl<C: Clock + Clone, I: IdSource> Owner<C, I> {
    /// Call after external host cleanup. This proves only the registry drain, not
    /// transport/settings/window cleanup. The owner retains the task and result;
    /// cancelling a waiter neither cancels shutdown nor discards its evidence.
    /// Errors are shared so every waiter observes the same original native error.
    pub(crate) async fn shutdown_registry(&mut self) -> Result<(), Arc<RegistryError>> {
        self.poll_registry_drain();
        if !self.service_retirement_ready() {
            return Err(Arc::new(RegistryError::Unavailable(
                "invalidated service cleanup is not complete".into(),
            )));
        }
        if let Some(result) = &self.drain_result {
            return result.clone();
        }
        if self.drain.is_none() {
            if self.reading.is_some() || self.writing.is_some() {
                return Err(Arc::new(RegistryError::Unavailable(
                    "management tasks must finish before registry drain".into(),
                )));
            }
            let tag = self
                .drain_requested
                .as_ref()
                .or(self.service_cleanup.as_ref())
                .cloned()
                .ok_or_else(|| {
                    Arc::new(RegistryError::Unavailable(
                        "registry drain was not requested".into(),
                    ))
                })?;
            let driver = self.driver.take().ok_or_else(|| {
                Arc::new(RegistryError::Unavailable(
                    "registry drain owner is unavailable".into(),
                ))
            })?;
            let (sender, receiver) = oneshot::channel();
            #[cfg(test)]
            let barrier = self.drain_barrier.take();
            let task = self.runtime.spawn(async move {
                #[cfg(test)]
                if let Some(barrier) = barrier {
                    let _ = barrier.entered.send(());
                    barrier.release.await.expect("drain test barrier released");
                }
                let output = driver.shutdown().await;
                let _ = sender.send(output);
            });
            self.drain = Some(PendingDrain {
                tag,
                receiver,
                _task: task,
            });
        }
        // Borrow the receiver in owner state. Dropping this future leaves both the
        // receiver and owned task available to poll() or a subsequent waiter.
        let output = (&mut self.drain.as_mut().expect("owned registry drain").receiver).await;
        self.retain_registry_drain(output.ok());
        self.drain_result
            .as_ref()
            .expect("retained registry drain result")
            .clone()
    }

    pub(super) fn poll_registry_drain(&mut self) {
        let Some(drain) = &mut self.drain else {
            return;
        };
        let output = match drain.receiver.try_recv() {
            Ok(output) => Some(output),
            Err(oneshot::error::TryRecvError::Empty) => return,
            Err(oneshot::error::TryRecvError::Closed) => None,
        };
        self.retain_registry_drain(output);
    }

    fn retain_registry_drain(&mut self, output: Option<DrainOutput>) {
        let drain = self.drain.take().expect("owned registry drain completion");
        let matches_request = self.drain_requested.as_ref() == Some(&drain.tag)
            || self.service_cleanup.as_ref() == Some(&drain.tag);
        let result = if !matches_request || drain.tag.owner != self.native_owner() {
            Err(RegistryError::Unavailable(
                "stale registry drain completion".into(),
            ))
        } else if let Some((completion, result)) = output {
            // Retain a confirmed save before publishing terminal shutdown evidence.
            let retained = completion.map(|completion| self.completed(completion));
            if matches!(retained, Some(Err(_))) {
                Err(RegistryError::Unavailable(
                    "management completion could not be retained".into(),
                ))
            } else {
                result
            }
        } else {
            Err(RegistryError::Unavailable(
                "registry drain task completion lost".into(),
            ))
        };
        self.registry_drained = result.is_ok();
        self.drain_result = Some(result.map_err(Arc::new));
    }
}
