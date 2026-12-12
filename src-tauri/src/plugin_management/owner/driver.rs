use tokio::{runtime::Handle, sync::oneshot, task::JoinHandle};

use crate::plugin_management::{planner, wire, Counter, DocumentId, ProtocolError, ServiceId};
use crate::plugin_registry::{
    BundledManagementRead, EnablementStamp, OutcomeUncertainty, RegistryError, RegistrySession,
    ServiceValidityObserver,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Tag {
    pub service: ServiceId,
    pub document: DocumentId,
    pub attempt: Counter,
}

pub(super) enum Operation {
    Read,
    Write {
        stamp: EnablementStamp,
        intent: planner::WriteIntent,
    },
}

pub(super) enum Output {
    Read(Result<Option<BundledManagementRead>, RegistryError>),
    Write {
        durable: wire::Durable,
        invalidated: bool,
    },
}

pub(super) struct Completion {
    pub tag: Tag,
    pub output: Output,
}

struct Pending {
    tag: Tag,
    write: bool,
    receiver: oneshot::Receiver<Output>,
    task: JoinHandle<()>,
}

pub(super) struct Driver {
    session: RegistrySession,
    observer: ServiceValidityObserver,
    runtime: Handle,
    pending: Option<Pending>,
    invalidated: bool,
}

impl Driver {
    pub(super) fn new(session: RegistrySession, runtime: Handle) -> Result<Self, RegistryError> {
        let observer = session.handle.observe_validity()?;
        Ok(Self {
            session,
            observer,
            runtime,
            pending: None,
            invalidated: false,
        })
    }

    pub(super) fn start(&mut self, tag: Tag, operation: Operation) -> Result<(), ProtocolError> {
        if self.pending.is_some() {
            return Err(ProtocolError::Busy);
        }
        let write = matches!(&operation, Operation::Write { .. });
        let handle = self.session.handle.clone();
        let (sender, receiver) = oneshot::channel();
        let task = self.runtime.spawn(async move {
            let output = match operation {
                Operation::Read => Output::Read(handle.read_bundled_management().await),
                Operation::Write { stamp, intent } => {
                    let result = match intent {
                        planner::WriteIntent::None => Ok(None),
                        planner::WriteIntent::Choices(edits) => handle
                            .apply_bundled_choice_batch(stamp, edits)
                            .await
                            .map(|saved| Some(saved.stamp)),
                        planner::WriteIntent::Policy { expected, policy } => handle
                            .set_blocked_activation_policy(stamp, expected, policy)
                            .await
                            .map(|saved| Some(saved.stamp)),
                    };
                    map_write(result, !handle.is_service_valid())
                }
            };
            // Losing presentation or the requesting future never aborts this task.
            let _ = sender.send(output);
        });
        self.pending = Some(Pending {
            tag,
            write,
            receiver,
            task,
        });
        Ok(())
    }

    pub(super) fn poll(&mut self) -> Option<Completion> {
        let pending = self.pending.as_mut()?;
        let mut output = match pending.receiver.try_recv() {
            Ok(output) => output,
            Err(oneshot::error::TryRecvError::Empty) => return None,
            Err(oneshot::error::TryRecvError::Closed) => lost_completion(pending.write),
        };
        let pending = self.pending.take().expect("pending completion");
        if let Output::Write { invalidated, .. } = &mut output {
            *invalidated |= !self.is_valid();
            self.invalidated |= *invalidated;
        }
        Some(Completion {
            tag: pending.tag,
            output,
        })
    }

    pub(super) fn pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn is_valid(&self) -> bool {
        !self.invalidated && self.observer.is_valid() && self.session.handle.is_service_valid()
    }

    pub(super) async fn shutdown(mut self) -> (Option<Completion>, Result<(), RegistryError>) {
        if let Some(pending) = self.pending.as_mut() {
            // Keep the task and registry owner in self across this await. Cancellation
            // drops ownership and initiates cleanup, but cannot certify a drain.
            // A panic/cancellation closes the channel and is classified by poll.
            let _ = (&mut pending.task).await;
        }
        let completion = self.poll();
        let result = self.session.owner.shutdown().await;
        (completion, result)
    }
}

fn lost_completion(write: bool) -> Output {
    if write {
        Output::Write {
            durable: wire::Durable::Unknown {
                kind: wire::Uncertainty::Completion,
            },
            invalidated: false,
        }
    } else {
        Output::Read(Err(RegistryError::Unavailable(
            "bundled management read task completion lost".into(),
        )))
    }
}

fn map_write(
    result: Result<Option<EnablementStamp>, RegistryError>,
    mut invalidated: bool,
) -> Output {
    let durable = match result {
        Ok(Some(stamp)) => {
            // Registry revisions are nonnegative i64 values, exactly Counter's domain.
            let revision = Counter::new(stamp.revision().value() as u64)
                .expect("registry revision fits protocol counter");
            wire::Durable::Saved { revision }
        }
        Ok(None) => wire::Durable::NotNeeded {},
        Err(RegistryError::Conflict(_) | RegistryError::VersionConflict(_)) => {
            wire::Durable::Conflict {}
        }
        Err(RegistryError::OutcomeUnknown(outcome)) => {
            let kind = match outcome.kind {
                OutcomeUncertainty::Transaction => {
                    invalidated = true;
                    wire::Uncertainty::Transaction
                }
                // Bundled writes never publish generations. An impossible publication
                // result cannot be called Saved or KnownFailed; retain uncertainty.
                OutcomeUncertainty::Completion | OutcomeUncertainty::Publication => {
                    wire::Uncertainty::Completion
                }
            };
            wire::Durable::Unknown { kind }
        }
        Err(RegistryError::RecoveryRequired(_)) => {
            invalidated = true;
            wire::Durable::KnownFailed {}
        }
        Err(_) => wire::Durable::KnownFailed {},
    };
    Output::Write {
        durable,
        invalidated,
    }
}

#[cfg(test)]
#[path = "driver_tests.rs"]
mod tests;
