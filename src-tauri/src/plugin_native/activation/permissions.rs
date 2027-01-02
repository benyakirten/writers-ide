use super::super::wire::{request::Service, Code};
use crate::plugin_registry::{
    permission_covered, ActivationScope, ComponentId, EnablementComponent, NativePermission,
    PermissionDecision, PermissionMode, ProjectId,
};
use std::sync::{Arc, Weak};

// A registration can have several simultaneous openings. None of them owns another's lifetime.
#[cfg_attr(test, derive(Clone))]
pub(in crate::plugin_native) struct Opening(Arc<ProjectId>);

impl Opening {
    pub(in crate::plugin_native) fn new(project: ProjectId) -> Self {
        Self(Arc::new(project))
    }

    #[cfg(test)]
    pub(in crate::plugin_native) fn identity(&self) -> Weak<ProjectId> {
        Arc::downgrade(&self.0)
    }
}

pub(super) struct Grants {
    component: ComponentId,
    opening: Option<Weak<ProjectId>>,
    permissions: Vec<NativePermission>,
}

impl Grants {
    // Registry snapshots already contain the union of package and component requirements.
    pub(super) fn evaluate(
        component: &EnablementComponent,
        mode: PermissionMode,
        opening: Option<&Opening>,
    ) -> Result<Self, Code> {
        let grants = Self::covered(component, mode, opening)?;
        // Requirements are mandatory. Stored coverage cannot substitute for a missing service.
        if grants
            .permissions
            .contains(&NativePermission::ProjectContentRead)
        {
            return Err(Code::Unavailable);
        }
        Ok(grants)
    }

    fn covered(
        component: &EnablementComponent,
        mode: PermissionMode,
        opening: Option<&Opening>,
    ) -> Result<Self, Code> {
        let permissions = &component.requirements;
        if permissions.is_empty() {
            return Err(Code::PermissionDenied);
        }
        match (component.scope, opening) {
            (ActivationScope::Project, Some(_)) => {}
            (ActivationScope::Application, None)
                if permissions
                    .iter()
                    .all(|p| *p == NativePermission::ExternalOpen) => {}
            _ => return Err(Code::PermissionDenied),
        }
        let grants = Self {
            component: component.id,
            opening: opening.map(|opening| Arc::downgrade(&opening.0)),
            permissions: permissions.clone(),
        };
        grants.check_coverage(mode, &component.decisions)?;
        Ok(grants)
    }

    #[cfg(test)]
    pub(super) fn content_only(
        component: &EnablementComponent,
        mode: PermissionMode,
        opening: &Opening,
    ) -> Result<Self, Code> {
        let grants = Self::covered(component, mode, Some(opening))?;
        if !grants
            .permissions
            .contains(&NativePermission::ProjectContentRead)
        {
            return Err(Code::PermissionDenied);
        }
        if grants.permissions.len() != 1 {
            return Err(Code::Unavailable);
        }
        Ok(grants)
    }

    #[cfg(test)]
    pub(super) fn check_content(&self, target: &Opening) -> Result<(), Code> {
        let bound = self.opening.as_ref().ok_or(Code::PermissionDenied)?;
        if !bound.ptr_eq(&target.identity())
            || self.permissions != [NativePermission::ProjectContentRead]
        {
            return Err(Code::PermissionDenied);
        }
        Ok(())
    }

    pub(super) fn check_coverage(
        &self,
        mode: PermissionMode,
        decisions: &[PermissionDecision],
    ) -> Result<(), Code> {
        let project = match &self.opening {
            Some(opening) => Some(*opening.upgrade().ok_or(Code::Revoked)?),
            None => None,
        };
        for permission in &self.permissions {
            if !permission_covered(mode, self.component, *permission, project, decisions) {
                return Err(Code::PermissionDenied);
            }
        }
        Ok(())
    }

    pub(super) fn live(&self) -> bool {
        self.opening
            .as_ref()
            .is_none_or(|opening| opening.upgrade().is_some())
    }

    pub(super) fn project_files(&self) -> bool {
        self.permissions
            .contains(&NativePermission::ProjectFilesList)
            || self
                .permissions
                .contains(&NativePermission::ProjectFilesRead)
    }

    pub(super) fn external_links(&self) -> bool {
        self.permissions.contains(&NativePermission::ExternalOpen)
    }

    pub(super) fn check_service(
        &self,
        operation: &Service,
        target: Option<&Opening>,
    ) -> Result<(), Code> {
        match (&self.opening, target) {
            (None, None) => {}
            (Some(bound), Some(actual)) if bound.ptr_eq(&Arc::downgrade(&actual.0)) => {}
            _ => return Err(Code::PermissionDenied),
        }
        let required = match operation {
            Service::Read { .. } => NativePermission::ProjectFilesRead,
            Service::QueryIndex { .. } | Service::SubscribeIndex => {
                NativePermission::ProjectFilesList
            }
            Service::Open { .. } => NativePermission::ExternalOpen,
        };
        if !self.permissions.contains(&required) {
            return Err(Code::PermissionDenied);
        }
        Ok(())
    }
}
