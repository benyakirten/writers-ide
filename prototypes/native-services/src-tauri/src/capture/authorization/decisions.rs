use super::*;
use crate::plugin_registry::{
    self as registry, ApprovalSource, Coverage, PermissionEffect, PermissionMode, RegistryError,
};
use std::future::Future;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Change {
    Review(Client, Coverage, PermissionEffect),
    Mode(PermissionMode),
    DisableProvider,
    ReplaceReader,
}

impl Change {
    pub(super) fn applies(self, client: Client, project: ProjectId, primary: ProjectId) -> bool {
        match self {
            Self::Review(target, coverage, _) => {
                target == client
                    && match coverage {
                        Coverage::Project(id) => id == project,
                        Coverage::Application => true,
                    }
            }
            Self::DisableProvider => client == Client::Scanner && project == primary,
            Self::ReplaceReader => client == Client::Scanner,
            _ => true,
        }
    }

    fn restrictive(self) -> bool {
        matches!(
            self,
            Self::Review(
                _,
                _,
                PermissionEffect::Deny | PermissionEffect::ClearApproval
            ) | Self::Mode(PermissionMode::Secure)
                | Self::DisableProvider
                | Self::ReplaceReader
        )
    }

    async fn save(self, registry: &Fixture, before: &EnablementSnapshot) -> registry::Result<()> {
        match self {
            Self::Review(client, coverage, effect) => {
                registry
                    .review_client(before, client, coverage, effect)
                    .await
            }
            Self::Mode(mode) => registry.set_mode(before, mode).await,
            Self::DisableProvider => registry.disable_provider(before).await,
            Self::ReplaceReader => registry.replace_reader().await,
        }
    }

    fn verified(self, registry: &Fixture, after: &EnablementSnapshot) -> bool {
        let selected = || registry.component(after);
        match self {
            Self::Review(client, coverage, effect) => {
                let Some(component) = registry.selected(after, registry.project(), client) else {
                    return false;
                };
                let Some(decision) = component.decisions.iter().find(|d| {
                    d.key.coverage == coverage
                        && d.key.component == component.id
                        && d.key.permission == registry::NativePermission::ProjectContentRead
                }) else {
                    return false;
                };
                match effect {
                    PermissionEffect::Deny => decision.denied,
                    PermissionEffect::ClearDenial => !decision.denied,
                    PermissionEffect::ClearApproval => decision.approval.is_none(),
                    PermissionEffect::ApproveExplicit => {
                        decision.approval == Some(ApprovalSource::Explicit)
                    }
                    PermissionEffect::ApproveAutomatic => {
                        decision.approval.is_some()
                            && after.permission_mode == PermissionMode::Trust
                    }
                    PermissionEffect::ApproveExplicitAndClearDenial => {
                        decision.approval == Some(ApprovalSource::Explicit) && !decision.denied
                    }
                }
            }
            Self::Mode(mode) => after.permission_mode == mode && selected().is_some(),
            Self::DisableProvider => {
                selected().is_none()
                    && registry
                        .component_for(after, registry.other_project())
                        .is_some()
            }
            Self::ReplaceReader => {
                selected().is_none()
                    && registry
                        .component_for(after, registry.other_project())
                        .is_none()
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Failure {
    Busy,
    RetrySave,
    RetryRead,
    Stale,
    Recovery,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Operation {
    id: u64,
    change: Change,
}

#[derive(Default)]
pub(super) struct Decisions {
    next: u64,
    writing: Option<Operation>,
    committed: Option<Operation>,
    stale: Option<Operation>,
    // Each client pins one verified component and its sole content permission.
    restrictions: Vec<Operation>,
    recovery: bool,
}

impl Decisions {
    pub(super) fn block(&mut self) {
        self.recovery = true;
        self.writing = None;
        self.committed = None;
        self.stale = None;
    }

    pub(super) fn blocked(&self) -> bool {
        self.recovery
    }

    pub(super) fn allow_start(
        &self,
        client: Client,
        project: ProjectId,
        primary: ProjectId,
    ) -> Result<()> {
        let applies = |op: &Operation| op.change.applies(client, project, primary);
        if self.restrictions.iter().any(applies) {
            return Err(Code::PermissionDenied);
        }
        if self
            .writing
            .iter()
            .chain(&self.committed)
            .chain(&self.stale)
            .any(applies)
        {
            return Err(Code::Unavailable);
        }
        Ok(())
    }
}

pub(super) struct Completion(Operation, pub(super) registry::Result<()>);
pub(super) struct Observation(Operation, pub(super) registry::Result<EnablementSnapshot>);
type Outcome<T> = std::result::Result<T, Failure>;

impl<L: Live> Coordinator<L> {
    fn prepare(&mut self, change: Change) -> Outcome<Operation> {
        self.check().map_err(|_| Failure::Recovery)?;
        let primary = self.registry.project();
        if let Change::Review(_, Coverage::Project(id), _) = change {
            if id != primary && id != self.registry.other_project() {
                return Err(Failure::Stale);
            }
        }
        self.decisions.next += 1;
        let operation = Operation {
            id: self.decisions.next,
            change,
        };
        if change.restrictive() {
            self.decisions
                .restrictions
                .retain(|old| old.change != change);
            self.decisions.restrictions.push(operation);
            if let Change::Mode(mode) = change {
                let mut restricted = self.snapshot.clone();
                restricted.permission_mode = mode;
                self.live.update(&self.registry, &restricted, change, true);
            } else {
                self.live
                    .update(&self.registry, &self.snapshot, change, true);
            }
        }
        if self.decisions.writing.is_some() || self.decisions.committed.is_some() {
            return Err(Failure::Busy);
        }
        if self.decisions.stale.is_some() {
            return Err(Failure::Stale);
        }
        self.decisions.writing = Some(operation);
        Ok(operation)
    }

    pub(super) fn fail_before_write(
        &mut self,
        change: Change,
        error: RegistryError,
    ) -> Outcome<()> {
        let operation = self.prepare(change)?;
        self.saved(Completion(operation, Err(error)))
    }

    // Return an owned job, not a borrow of the coordinator or a writable handle.
    pub(super) fn begin(
        &mut self,
        change: Change,
    ) -> Outcome<impl Future<Output = Completion> + use<L>> {
        let operation = self.prepare(change)?;
        let registry = self.registry.clone();
        let before = self.snapshot.clone();
        Ok(async move { Completion(operation, change.save(&registry, &before).await) })
    }

    fn recovery(&mut self) -> Failure {
        self.stop_all();
        Failure::Recovery
    }

    pub(super) fn saved(&mut self, Completion(operation, result): Completion) -> Outcome<()> {
        self.check().map_err(|_| Failure::Recovery)?;
        if self.decisions.writing != Some(operation) {
            return Err(Failure::Stale);
        }
        self.decisions.writing = None;
        match result {
            Ok(()) => {
                self.decisions.committed = Some(operation);
                Ok(())
            }
            Err(RegistryError::OutcomeUnknown(_) | RegistryError::RecoveryRequired(_)) => {
                Err(self.recovery())
            }
            Err(RegistryError::Conflict(_)) => {
                self.decisions.stale = Some(operation);
                Err(Failure::Stale)
            }
            Err(_) => Err(Failure::RetrySave),
        }
    }

    pub(super) fn reread(&mut self) -> Outcome<impl Future<Output = Observation> + use<L>> {
        self.check().map_err(|_| Failure::Recovery)?;
        let operation = self
            .decisions
            .committed
            .or(self.decisions.stale)
            .ok_or(Failure::Stale)?;
        let registry = self.registry.clone();
        Ok(async move { Observation(operation, registry.try_read().await) })
    }

    pub(super) fn refreshed(&mut self, Observation(operation, result): Observation) -> Outcome<()> {
        self.check().map_err(|_| Failure::Recovery)?;
        if self.decisions.committed.or(self.decisions.stale) != Some(operation) {
            return Err(Failure::Stale);
        }
        let after = match result {
            Ok(snapshot) => snapshot,
            Err(RegistryError::Unavailable(_)) => return Err(Failure::RetryRead),
            Err(_) => return Err(self.recovery()),
        };
        if self.decisions.stale.is_some() {
            // Exclusive ownership means a rejected write cannot advance this revision.
            if !after.stamp.same_provenance(&self.snapshot.stamp) {
                return Err(self.recovery());
            }
            self.decisions.stale = None;
            self.snapshot = after;
            return Ok(());
        }
        let next = self
            .snapshot
            .stamp
            .revision()
            .next()
            .map_err(|_| self.recovery())?;
        if after.namespace != self.snapshot.namespace
            || after.stamp.revision() != next
            || !operation.change.verified(&self.registry, &after)
        {
            return Err(self.recovery());
        }
        self.decisions.committed = None;
        self.decisions
            .restrictions
            .retain(|pending| *pending != operation);
        self.snapshot = after;
        self.live
            .update(&self.registry, &self.snapshot, operation.change, false);
        Ok(())
    }

    pub(super) async fn refresh(&mut self) -> Outcome<()> {
        let observation = self.reread()?.await;
        self.refreshed(observation)
    }

    pub(super) async fn change(&mut self, change: Change) -> Outcome<()> {
        let completion = self.begin(change)?.await;
        self.saved(completion)?;
        self.refresh().await
    }
}
