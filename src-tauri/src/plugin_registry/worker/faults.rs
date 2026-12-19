//! Native-only fault controls for the isolated application-integration fixture.
use std::sync::{atomic::AtomicBool, Arc, Weak};

use super::{RegistryHandle, Shared};
use crate::plugin_registry::{EnablementStamp, RegistryError, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EnablementWriteKind {
    Batch,
    BundledBatch,
    BlockedActivationPolicy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RegistryWorkerFault {
    DeferredConstraintCommitFailure,
    DropWriteCompletion,
}

pub(super) struct ArmedFault {
    pub kind: EnablementWriteKind,
    pub stamp: EnablementStamp,
    pub fault: RegistryWorkerFault,
    pub admitted: AtomicBool,
}

/// Drop cancels an unadmitted arm. Once admitted, the worker owns the one-shot fault.
#[must_use]
pub(crate) struct RegistryWorkerFaultGuard {
    shared: Weak<Shared>,
    arm: Arc<ArmedFault>,
}

impl RegistryWorkerFaultGuard {
    pub(crate) fn is_admitted(&self) -> bool {
        self.arm.admitted.load(super::Ordering::SeqCst)
    }
}

impl Drop for RegistryWorkerFaultGuard {
    fn drop(&mut self) {
        let Some(shared) = self.shared.upgrade() else {
            return;
        };
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if state
            .fault
            .as_ref()
            .is_some_and(|arm| Arc::ptr_eq(arm, &self.arm))
        {
            state.fault = None;
        }
    }
}

impl RegistryHandle {
    /// Call only after reserving the broker's exclusive action lane. Only the next
    /// admitted write of this kind and exact stamp can consume the arm. Reads,
    /// other writes, and broker passes that perform no write leave it armed.
    pub(crate) fn arm_worker_fault(
        &self,
        kind: EnablementWriteKind,
        stamp: EnablementStamp,
        fault: RegistryWorkerFault,
    ) -> Result<RegistryWorkerFaultGuard> {
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if !state.accepting || state.lifecycle.service != self.service || !self.is_service_valid() {
            return Err(RegistryError::Unavailable(
                "registry admission closed".into(),
            ));
        }
        if state.fault.is_some() {
            return Err(RegistryError::Conflict("worker fault already armed".into()));
        }
        let arm = Arc::new(ArmedFault {
            kind,
            stamp,
            fault,
            admitted: AtomicBool::new(false),
        });
        state.fault = Some(arm.clone());
        Ok(RegistryWorkerFaultGuard {
            shared: Arc::downgrade(&self.shared),
            arm,
        })
    }
}
