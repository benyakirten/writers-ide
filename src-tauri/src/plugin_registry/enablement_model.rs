use std::sync::Arc;

use super::error::{RegistryError, Result};
use super::model::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct EnablementRevision(i64);
impl EnablementRevision {
    pub(crate) fn new(value: i64) -> Result<Self> {
        if value < 0 {
            return Err(RegistryError::InvalidInput(
                "enablement revision must be nonnegative".into(),
            ));
        }
        Ok(Self(value))
    }
    pub(crate) fn value(self) -> i64 {
        self.0
    }
    pub(crate) fn next(self) -> Result<Self> {
        self.0
            .checked_add(1)
            .map(Self)
            .ok_or_else(|| RegistryError::LimitExceeded("enablement revision exhausted".into()))
    }
}
impl serde::Serialize for EnablementRevision {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0.to_string())
    }
}
impl<'de> serde::Deserialize<'de> for EnablementRevision {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let text = <String as serde::Deserialize>::deserialize(deserializer)?;
        if text.is_empty()
            || (text.len() > 1 && text.starts_with('0'))
            || !text.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(serde::de::Error::custom(
                "expected canonical nonnegative decimal revision",
            ));
        }
        let value = text.parse::<i64>().map_err(serde::de::Error::custom)?;
        Self::new(value).map_err(serde::de::Error::custom)
    }
}

/// Native-owned provenance. This is deliberately not a serializable credential.
#[derive(Clone, Debug)]
pub(crate) struct EnablementStamp {
    association: Arc<()>,
    revision: EnablementRevision,
}
impl EnablementStamp {
    pub(super) fn new(association: &Arc<()>, revision: EnablementRevision) -> Self {
        Self {
            association: Arc::clone(association),
            revision,
        }
    }
    pub(super) fn check(&self, association: &Arc<()>, revision: EnablementRevision) -> Result<()> {
        if !Arc::ptr_eq(&self.association, association) || self.revision != revision {
            return Err(RegistryError::Conflict(
                "enablement review is stale or belongs to another service".into(),
            ));
        }
        Ok(())
    }
    pub(crate) fn same_provenance(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.association, &other.association) && self.revision == other.revision
    }
    pub(crate) fn revision(&self) -> EnablementRevision {
        self.revision
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlockedActivationPolicy {
    Automatic,
    Manual,
}
impl BlockedActivationPolicy {
    pub(super) fn sql(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Manual => "manual",
        }
    }
    pub(super) fn parse(value: &str) -> Result<Self> {
        match value {
            "automatic" => Ok(Self::Automatic),
            "manual" => Ok(Self::Manual),
            _ => Err(RegistryError::RecoveryRequired(
                "invalid blocked activation policy".into(),
            )),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct EnablementSnapshot {
    pub namespace: [u8; 16],
    pub stamp: EnablementStamp,
    pub packages: Vec<EnablementPackage>,
    pub projects: Vec<EnablementProject>,
    pub permission_mode: PermissionMode,
    pub blocked_activation_policy: BlockedActivationPolicy,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EnablementPackage {
    pub canonical_id: String,
    pub artifact: ArtifactFacts,
    pub components: Vec<EnablementComponent>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EnablementComponent {
    pub id: ComponentId,
    pub local_id: String,
    pub scope: ActivationScope,
    pub requirements: Vec<NativePermission>,
    /// None is Unconfigured, never an implicit Disabled choice.
    pub application_choice: Option<bool>,
    /// Only project-scoped declarations have expanded overrides.
    pub project_overrides: Vec<EnablementOverride>,
    pub baseline: Option<ScopeBaseline>,
    pub blocker: Option<ScopeBlocker>,
    pub acknowledgement: Option<ScopeAcknowledgement>,
    /// Includes explicit empty records for every applicable coverage key.
    pub decisions: Vec<PermissionDecision>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EnablementProject {
    pub id: ProjectId,
    pub public_id: PublicProjectId,
    pub display_name: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EnablementOverride {
    pub project: ProjectId,
    /// None is Inherit; application Unconfigured is a different scope.
    pub enabled: Option<bool>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EnablementEdit {
    pub package: PackageId,
    pub target: ArtifactId,
    pub component: ComponentId,
    pub project: Option<ProjectId>,
    pub expected: Option<bool>,
    /// None deletes a project override. It is invalid for application choices.
    pub enabled: Option<bool>,
}
#[derive(Clone, Debug)]
pub(crate) struct EnablementBatchResult {
    pub stamp: EnablementStamp,
    pub edits: Vec<EnablementEdit>,
}
#[derive(Clone, Debug)]
pub(crate) struct BlockedActivationPolicyResult {
    pub stamp: EnablementStamp,
    pub policy: BlockedActivationPolicy,
}
