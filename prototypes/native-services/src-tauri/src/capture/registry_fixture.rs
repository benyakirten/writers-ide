//! Closed, single-writer registry for capture authorization tests.
mod setup;
mod tests;

use super::Opening;
use crate::plugin_registry::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Client {
    Scanner,
    Short,
    Listener,
}

impl Client {
    pub(super) const ALL: [Self; 3] = [Self::Scanner, Self::Short, Self::Listener];
}

pub(super) struct Fixture {
    session: RegistrySession,
    observer: ServiceValidityObserver,
    namespace: [u8; 16],
    project: ProjectId,
    other: ProjectId,
    provider: Selected,
    reader: Selected,
    short: Selected,
    listener: Selected,
    settings: HostSettings,
    root: tempfile::TempDir,
}

struct Selected {
    canonical_id: String,
    artifact: ArtifactFacts,
    installation: InstallationSnapshot,
    component: ComponentId,
    local_id: String,
    requirements: Vec<NativePermission>,
}

impl Selected {
    fn enabled<'a>(
        &self,
        snapshot: &'a EnablementSnapshot,
        project: ProjectId,
    ) -> Option<&'a EnablementComponent> {
        let package = snapshot
            .packages
            .iter()
            .find(|p| p.canonical_id == self.canonical_id)?;
        let [component] = package.components.as_slice() else {
            return None;
        };
        if package.artifact != self.artifact
            || component.id != self.component
            || component.local_id != self.local_id
            || component.scope != ActivationScope::Project
            || component.blocker.is_some()
            || scope_blocker(component.scope, component.baseline.as_ref()).is_some()
            || component.requirements.len() != self.requirements.len()
            || !self
                .requirements
                .iter()
                .all(|p| component.requirements.contains(p))
        {
            return None;
        }
        let choice = component
            .project_overrides
            .iter()
            .find(|o| o.project == project)?;
        (choice.enabled.or(component.application_choice) == Some(true)).then_some(component)
    }
}

impl Fixture {
    pub(super) async fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let capacity = RegistryCapacity::with_observers(8, 1, 1).unwrap();
        let session = Registry::create(
            root.path().join("registry.sqlite"),
            setup::limits(),
            capacity,
        )
        .await
        .unwrap();
        let handle = &session.handle;
        let observer = handle
            .observe_validity()
            .expect("registry validity observer required");
        let (provider, reader, short, listener) = setup::catalog(handle, root.path()).await;
        let project = setup::register(handle, "First").await;
        let other = setup::register(handle, "Second").await;
        let settings = handle.read_settings().await.unwrap();
        let initial = handle.read_enablement().await.unwrap();
        let fixture = Self {
            session,
            observer,
            namespace: initial.namespace,
            project,
            other,
            provider,
            reader,
            short,
            listener,
            settings,
            root,
        };
        for client in Client::ALL {
            assert!(fixture.selected(&initial, project, client).is_some());
        }
        fixture
    }

    pub(super) fn valid(&self) -> bool {
        self.session.handle.is_service_valid() && self.observer.is_valid()
    }

    pub(super) fn opening(&self) -> Opening {
        Opening::new(self.project)
    }

    pub(super) fn project(&self) -> ProjectId {
        self.project
    }

    pub(super) fn other_project(&self) -> ProjectId {
        self.other
    }

    pub(super) async fn read(&self) -> EnablementSnapshot {
        self.try_read().await.unwrap()
    }

    pub(super) async fn try_read(&self) -> Result<EnablementSnapshot> {
        let snapshot = self.session.handle.read_enablement().await?;
        if !self.valid() || snapshot.namespace != self.namespace {
            return Err(RegistryError::Unavailable(
                "registry association lost".into(),
            ));
        }
        Ok(snapshot)
    }

    pub(super) fn component(&self, snapshot: &EnablementSnapshot) -> Option<EnablementComponent> {
        self.component_for(snapshot, self.project)
    }

    pub(super) fn component_for(
        &self,
        snapshot: &EnablementSnapshot,
        project: ProjectId,
    ) -> Option<EnablementComponent> {
        self.selected(snapshot, project, Client::Scanner)
    }

    fn package(&self, client: Client) -> &Selected {
        match client {
            Client::Scanner => &self.reader,
            Client::Short => &self.short,
            Client::Listener => &self.listener,
        }
    }

    pub(super) fn selected(
        &self,
        snapshot: &EnablementSnapshot,
        project: ProjectId,
        client: Client,
    ) -> Option<EnablementComponent> {
        if !self.valid()
            || snapshot.namespace != self.namespace
            || snapshot.packages.len() != 4
            || snapshot.projects.len() != 2
            || ![self.project, self.other]
                .iter()
                .all(|id| snapshot.projects.iter().any(|p| p.id == *id))
        {
            return None;
        }
        if client == Client::Scanner {
            self.provider.enabled(snapshot, project)?;
        }
        self.package(client).enabled(snapshot, project).cloned()
    }

    pub(super) async fn approve(&self, snapshot: &EnablementSnapshot) -> Result<()> {
        self.review(
            snapshot,
            Coverage::Project(self.project),
            PermissionEffect::ApproveExplicit,
        )
        .await
    }

    pub(super) async fn deny(&self, snapshot: &EnablementSnapshot) -> Result<()> {
        self.review(
            snapshot,
            Coverage::Project(self.project),
            PermissionEffect::Deny,
        )
        .await
    }

    pub(super) async fn revoke(&self, snapshot: &EnablementSnapshot) -> Result<()> {
        self.review(
            snapshot,
            Coverage::Project(self.project),
            PermissionEffect::ClearApproval,
        )
        .await
    }

    pub(super) async fn review(
        &self,
        snapshot: &EnablementSnapshot,
        coverage: Coverage,
        effect: PermissionEffect,
    ) -> Result<()> {
        self.review_client(snapshot, Client::Scanner, coverage, effect)
            .await
    }

    pub(super) async fn review_client(
        &self,
        snapshot: &EnablementSnapshot,
        client: Client,
        coverage: Coverage,
        effect: PermissionEffect,
    ) -> Result<()> {
        let component = self
            .selected(snapshot, self.project, client)
            .ok_or_else(|| RegistryError::Conflict("selection changed".into()))?;
        let key = DecisionKey {
            component: component.id,
            permission: NativePermission::ProjectContentRead,
            coverage,
        };
        let expected = component
            .decisions
            .into_iter()
            .find(|d| d.key == key)
            .ok_or_else(|| RegistryError::Conflict("missing reviewed decision".into()))?;
        self.session
            .handle
            .save_permission_review(PermissionReview {
                installation: self.package(client).installation.clone(),
                target: Some(self.package(client).artifact.id),
                expected_settings: HostSettings {
                    permission_mode: snapshot.permission_mode,
                    ..self.settings
                },
                items: vec![PermissionReviewItem {
                    key,
                    expected,
                    effect,
                    consume_recovered: false,
                }],
            })
            .await
    }

    pub(super) async fn disable_provider(&self, snapshot: &EnablementSnapshot) -> Result<()> {
        let edit = EnablementEdit {
            package: self.provider.artifact.package,
            target: self.provider.artifact.id,
            component: self.provider.component,
            project: Some(self.project),
            expected: None,
            enabled: Some(false),
        };
        self.session
            .handle
            .apply_enablement_batch(snapshot.stamp.clone(), vec![edit])
            .await?;
        Ok(())
    }

    pub(super) async fn set_mode(
        &self,
        snapshot: &EnablementSnapshot,
        mode: PermissionMode,
    ) -> Result<()> {
        if snapshot.namespace != self.namespace {
            return Err(RegistryError::Conflict("foreign registry".into()));
        }
        let expected = HostSettings {
            permission_mode: snapshot.permission_mode,
            ..self.settings
        };
        let updated = HostSettings {
            permission_mode: mode,
            ..expected
        };
        self.session
            .handle
            .set_host_settings(expected, updated)
            .await?;
        Ok(())
    }

    pub(super) async fn replace_reader(&self) -> Result<()> {
        let installation = &self.reader.installation;
        let staged = installation
            .pointers
            .as_ref()
            .and_then(|p| p.staged)
            .unwrap();
        self.session
            .handle
            .change_installation(
                InstallationExpectation::Existing(installation.clone()),
                InstallationAction::PromoteStage,
                None,
                Some(InstallationPrerequisites::for_test([staged], true)),
            )
            .await?;
        Ok(())
    }

    pub(super) async fn invalidate(&self) -> Result<()> {
        let control = self.session.owner.control();
        control
            .test_replace_service(
                control.snapshot().revision,
                self.root.path().join("registry.sqlite"),
                setup::limits(),
            )
            .await
    }

    pub(super) async fn shutdown(mut self) {
        let result = self.session.owner.shutdown().await;
        self.observer.invalidated().await;
        assert!(!self.session.handle.is_service_valid());
        result.unwrap();
    }
}
