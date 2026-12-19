//! Pure bundled planning. Callers supply native-owned acquisition and issued handles.
//! This module neither acquires registry state nor authorizes execution.
mod bundled;
mod semantic;

use super::{wire, Counter, ProtocolError};
use crate::plugin_registry::{
    BlockedActivationPolicy, BundledChoiceEdit, BundledManagementRead, EnablementStamp,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WriteIntent {
    None,
    Choices(Vec<BundledChoiceEdit>),
    Policy {
        expected: BlockedActivationPolicy,
        policy: BlockedActivationPolicy,
    },
}

/// Retains the acquisition tuple, not a reconstructed or serialized stamp.
#[derive(Clone, Debug)]
pub(crate) struct Capture {
    pub(crate) stamp: EnablementStamp,
    pub(crate) observation: wire::Observation,
    pub(crate) targets: wire::InstanceTargets,
    editor_enabled: bool,
    menu_enabled: bool,
    policy: BlockedActivationPolicy,
}
impl Capture {
    pub(crate) fn validate_current(
        &self,
        read: &BundledManagementRead,
        observation: &wire::Observation,
        targets: &wire::InstanceTargets,
    ) -> Result<(), ProtocolError> {
        let current = bundled::capture(read, observation, targets)?;
        if !self.stamp.same_provenance(&current.stamp)
            || self.observation != current.observation
            || self.targets != current.targets
            || self.editor_enabled != current.editor_enabled
            || self.menu_enabled != current.menu_enabled
            || self.policy != current.policy
        {
            return Err(ProtocolError::Stale);
        }
        Ok(())
    }

    pub(crate) fn source_revision(&self) -> Counter {
        self.observation.0.source_revision
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ReviewPlan {
    pub(crate) capture: Capture,
    pub(crate) plan: wire::Plan,
    pub(crate) work: wire::Work,
    pub(crate) write: WriteIntent,
}

/// Startup and prerequisite rechecks have no user request, write or Retry grant.
#[derive(Clone, Debug)]
pub(crate) struct SystemPlan {
    pub(crate) capture: Capture,
    pub(crate) contexts: wire::ContextEffects,
    pub(crate) instances: wire::InstanceEffects,
    pub(crate) starts: wire::List<super::Component, 2>,
    pub(crate) stops: wire::List<super::Component, 2>,
    pub(crate) work: wire::Work,
}

pub(crate) fn preview(
    catalog: &wire::Catalog,
    read: &BundledManagementRead,
    observation: &wire::Observation,
    targets: &wire::InstanceTargets,
    request: &wire::ReviewRequest,
) -> Result<ReviewPlan, ProtocolError> {
    bundled::preview(catalog, read, observation, targets, request)
}

pub(crate) fn recheck(
    catalog: &wire::Catalog,
    read: &BundledManagementRead,
    observation: &wire::Observation,
    targets: &wire::InstanceTargets,
) -> Result<SystemPlan, ProtocolError> {
    bundled::recheck(catalog, read, observation, targets)
}

#[cfg(test)]
mod parity_tests;
#[cfg(test)]
mod tests;
