//! Internal persistent plugin records. No Tauri commands, installation or native authority.
mod bootstrap;
mod bundled_catalog;
mod bundled_model;
pub(crate) mod command_resource_settings;
mod enablement_model;
mod error;
mod generation;
mod location;
mod migrations;
mod model;
mod preparation;
mod publication_platform;
#[cfg(test)]
mod publication_probe;
#[cfg(test)]
mod qualification_evidence;
mod recovery;
pub(crate) mod schema;
pub(crate) mod selector;
mod store;
mod transitions;
mod upgrade_backup;
mod worker;

#[cfg(any(test, feature = "registry-worker-faults"))]
#[allow(unused_imports)]
pub(crate) use worker::{EnablementWriteKind, RegistryWorkerFault, RegistryWorkerFaultGuard};

// Internal host adapters remain disconnected from normal application startup.
#[allow(unused_imports)]
pub(crate) use self::{
    bootstrap::{BootstrapFailure, SelectedRegistry, SelectedRegistryOpening},
    bundled_model::*,
    error::{OutcomeUncertainty, RegistryError, Result},
    location::{LocationAcquireError, LocationLease},
    model::*,
    preparation::*,
    store::ArtifactTarget,
    transitions::{InstallationAction, InstallationExpectation},
    upgrade_backup::UpgradeBackupPolicy,
    worker::{
        lifecycle::{
            LifecycleObserver, LifecyclePhase, LifecycleRevision, LifecycleSnapshot,
            MaintenanceOutcome, MaintenanceRequest, RecoveryCause, RecoveryKind, RegistryControl,
            ServiceValidityObserver, StopReason,
        },
        OpeningCleanup, OpeningFailure, Registry, RegistryCapacity, RegistryHandle,
        RegistryOpening, RegistryOwner, RegistrySession,
    },
};
