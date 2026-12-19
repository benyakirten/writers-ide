use super::enablement_model::{BlockedActivationPolicy, EnablementStamp};
use super::error::{RegistryError, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum BundledComponent {
    EditorIntegration,
    BasicMenu,
}
impl BundledComponent {
    pub(super) fn package_name(self) -> &'static str {
        match self {
            Self::EditorIntegration => "word-processing",
            Self::BasicMenu => "basic-menu",
        }
    }
    pub(super) fn local_id(self) -> &'static str {
        match self {
            Self::EditorIntegration => "editor",
            Self::BasicMenu => "toolbar",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BundledCatalogId {
    V1,
}
impl BundledCatalogId {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::V1 => "writers-ide.bundled/1",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct BundledChoicesSnapshot {
    pub namespace: [u8; 16],
    pub catalog: BundledCatalogId,
    pub stamp: EnablementStamp,
    pub editor_enabled: bool,
    pub menu_enabled: bool,
}
#[derive(Clone, Debug)]
pub(crate) struct BundledManagementRead {
    pub choices: BundledChoicesSnapshot,
    pub blocked_activation_policy: BlockedActivationPolicy,
}

#[derive(Clone, Debug)]
pub(crate) struct BundledConfigurationResult {
    pub initialized: bool,
    pub snapshot: BundledChoicesSnapshot,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BundledChoiceEdit {
    pub component: BundledComponent,
    pub expected: bool,
    pub enabled: bool,
}
#[derive(Clone, Debug)]
pub(crate) struct BundledChoiceBatchResult {
    pub stamp: EnablementStamp,
    pub edits: Vec<BundledChoiceEdit>,
}

pub(crate) fn validate_bundled_choice_batch(edits: &[BundledChoiceEdit]) -> Result<()> {
    if edits.is_empty() || edits.len() > 2 {
        return Err(RegistryError::InvalidInput(
            "bundled choice batch must contain one or two edits".into(),
        ));
    }
    if edits.len() == 2 && edits[0].component == edits[1].component {
        return Err(RegistryError::InvalidInput(
            "duplicate bundled component".into(),
        ));
    }
    Ok(())
}
