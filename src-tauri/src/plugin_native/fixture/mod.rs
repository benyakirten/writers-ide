#[cfg(test)]
mod content;
pub(super) mod memory;
#[cfg(test)]
mod read;

#[cfg(test)]
use super::activation::{Activation, Authorization, Document, Gate, Opening};
#[cfg(test)]
use super::wire::{request::Request, Code};
#[cfg(test)]
use crate::plugin_native::wire::request::{decode, Route, Service};
use crate::plugin_registry::{
    ActivationScope, ApprovalSource, ComponentId, Coverage, DecisionKey, NativePermission,
    ProjectId,
};
use crate::plugin_registry::{EnablementComponent, PermissionDecision};
#[cfg(test)]
use crate::plugin_registry::{NativePermission::*, PermissionMode, PermissionMode::*};
#[cfg(test)]
use serde_json::{json, Value};
#[cfg(test)]
use std::time::Instant;

pub(super) const PROJECT: ProjectId = ProjectId(7);

pub(super) fn approval(permission: NativePermission, coverage: Coverage) -> PermissionDecision {
    PermissionDecision {
        key: DecisionKey {
            component: ComponentId(1),
            permission,
            coverage,
        },
        approval: Some(ApprovalSource::Explicit),
        denied: false,
        recovered: None,
    }
}

pub(super) fn component(requirements: &[NativePermission]) -> EnablementComponent {
    let decisions = requirements
        .iter()
        .map(|p| approval(*p, Coverage::Project(PROJECT)))
        .collect();
    EnablementComponent {
        id: ComponentId(1),
        local_id: "reader".into(),
        scope: ActivationScope::Project,
        requirements: requirements.to_vec(),
        application_choice: Some(true),
        project_overrides: vec![],
        baseline: None,
        blocker: None,
        acknowledgement: None,
        decisions,
    }
}

#[cfg(test)]
pub(super) fn request(credential: &str, operation: Service) -> Request {
    Request::Service {
        credential: credential.into(),
        request_id: "1".into(),
        operation,
    }
}

#[cfg(test)]
pub(super) fn read() -> Service {
    Service::Read {
        path: "chapter.txt".into(),
    }
}

#[cfg(test)]
pub(super) struct Start {
    pub(super) opening: Option<Opening>,
    pub(super) now: Instant,
    pub(super) document: Document,
    pub(super) authorization: Authorization,
    pub(super) activation: Activation,
    pub(super) offer: Value,
}

#[cfg(test)]
pub(super) fn parse(bytes: Vec<u8>) -> Value {
    serde_json::from_slice(&bytes).unwrap()
}

#[cfg(test)]
impl Start {
    pub(super) fn new() -> Self {
        Self::with(&component(&[ProjectFilesRead]), Secure)
    }

    pub(super) fn with(component: &EnablementComponent, mode: PermissionMode) -> Self {
        Self::in_document(component, mode, Document::default(), Instant::now())
    }

    pub(super) fn in_document(
        component: &EnablementComponent,
        mode: PermissionMode,
        document: Document,
        now: Instant,
    ) -> Self {
        let opening = (component.scope == ActivationScope::Project).then(|| Opening::new(PROJECT));
        Self::in_opening(component, mode, document, now, opening)
    }

    fn in_opening(
        component: &EnablementComponent,
        mode: PermissionMode,
        document: Document,
        now: Instant,
        opening: Option<Opening>,
    ) -> Self {
        let authorization =
            Authorization::new(&document, component, mode, opening.as_ref()).unwrap();
        let (activation, offer) = Activation::start(&authorization, now).unwrap();
        Self {
            opening,
            now,
            document,
            authorization,
            activation,
            offer: parse(offer),
        }
    }

    pub(super) fn attach_request(&self) -> Request {
        let mut raw = self.offer.clone();
        raw["op"] = json!("attach");
        decode(Route::Activation, &raw.to_string(), false).unwrap()
    }

    pub(super) fn send(&mut self, request: Request) -> Result<Value, Code> {
        self.activation
            .handle(&self.document, request, self.now)
            .map(parse)
    }

    pub(super) fn attach(&mut self) -> String {
        self.attach_groups(true, false)
    }

    pub(super) fn attach_groups(&mut self, files: bool, links: bool) -> String {
        let response = self.send(self.attach_request()).unwrap();
        let result = &response["result"];
        assert_eq!(result["projectFiles"], files);
        assert_eq!(result["externalLinks"], links);
        result["credential"].as_str().unwrap().to_owned()
    }

    pub(super) fn confirm(&self, credential: &str) -> Request {
        Request::Confirm {
            attempt_id: self.id(),
            credential: credential.to_owned(),
        }
    }

    pub(super) fn id(&self) -> String {
        self.offer["attemptId"].as_str().unwrap().to_owned()
    }

    pub(super) fn abandon(&mut self) -> Result<Value, Code> {
        self.send(Request::Abandon {
            attempt_id: self.id(),
        })
    }

    pub(super) fn gate(&mut self, credential: &str) -> Result<Gate, Code> {
        self.service(credential, read())
    }

    pub(super) fn service(&mut self, credential: &str, operation: Service) -> Result<Gate, Code> {
        self.activation
            .authorize(
                &self.document,
                self.opening.as_ref(),
                &request(credential, operation),
                self.now,
            )?
            .gate(self.now)
    }
}

#[cfg(test)]
pub(super) fn link() -> Service {
    Service::Open {
        url: "https://example.org/".into(),
    }
}
