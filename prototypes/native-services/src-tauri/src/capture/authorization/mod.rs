//! Single-owner test host. Each synchronous call is one serialized turn. Only
//! registry jobs and detached capture/read work may run between turns.
mod decisions;
mod exchange;
mod tests;

use super::{
    owner::{Owner, Setup},
    registry_fixture::Fixture,
    *,
};
use crate::plugin_registry::{EnablementSnapshot, ProjectId};
use decisions::Decisions;
use std::rc::Rc;

#[derive(Default)]
struct Evidence {
    offers: usize,
    notices: usize,
    workers: usize,
    outlines: usize,
    bodies: usize,
    discarded: usize,
}

struct Host {
    registry: Rc<Fixture>,
    snapshot: EnablementSnapshot,
    decisions: Decisions,
    primary: Session,
    other: Session,
    now: Instant,
    evidence: Evidence,
}

struct Session {
    project: ProjectId,
    opening: Opening,
    document: Document,
    reader: Option<Binding>,
    owner: Owner,
}

struct Binding {
    authorization: Authorization,
    activation: Activation,
    waiting: Option<Waiting>,
}

struct Waiting {
    work: Work,
    lease: Lease,
    request: String,
    live: bool,
}

impl Session {
    fn new(project: ProjectId) -> Self {
        Self {
            project,
            opening: Opening::new(project),
            document: Window::default().document(),
            reader: None,
            owner: Owner::new().unwrap(),
        }
    }

    fn stop(&mut self, now: Instant) {
        self.reader = None;
        self.owner.close_editor(now);
    }

    fn revalidate(&mut self, registry: &Fixture, snapshot: &EnablementSnapshot, now: Instant) {
        let Some(reader) = &mut self.reader else {
            return;
        };
        let Some(component) = registry.component_for(snapshot, self.project) else {
            self.stop(now);
            return;
        };
        if reader
            .authorization
            .revalidate(snapshot.permission_mode, &component.decisions)
            .is_err()
        {
            self.stop(now);
        }
    }

    fn access(&mut self) -> Result<Access<'_>> {
        let reader = self.reader.as_mut().ok_or(Code::Revoked)?;
        Ok(Access {
            activation: &mut reader.activation,
            document: &self.document,
            opening: &self.opening,
        })
    }
}

struct Access<'a> {
    activation: &'a mut Activation,
    document: &'a Document,
    opening: &'a Opening,
}

impl ConsumerAccess for Access<'_> {
    fn confirmed(&mut self, credential: &str, now: Instant) -> Result<Lease> {
        let lease = self
            .activation
            .content(self.document, self.opening, credential, now)?;
        if lease.gate(now)? != Gate::Confirmed {
            return Err(Code::Unavailable);
        }
        Ok(lease)
    }

    fn session(&mut self) -> (&mut Activation, &Document) {
        (self.activation, self.document)
    }
}

impl Host {
    async fn new() -> Self {
        let registry = Rc::new(Fixture::new().await);
        let snapshot = registry.read().await;
        Self {
            primary: Session::new(registry.project()),
            other: Session::new(registry.other_project()),
            registry,
            snapshot,
            decisions: Decisions::default(),
            now: Instant::now(),
            evidence: Evidence::default(),
        }
    }

    fn stop_all(&mut self) {
        self.decisions.block();
        self.primary.stop(self.now);
        self.other.stop(self.now);
    }

    fn check(&mut self) -> Result<()> {
        if !self.registry.valid() || self.decisions.blocked() {
            self.stop_all();
            return Err(Code::Revoked);
        }
        Ok(())
    }

    fn offer(&mut self, project: ProjectId) -> Result<Value> {
        self.check()?;
        self.decisions.allow_start(project, self.primary.project)?;
        let session = if project == self.primary.project {
            &mut self.primary
        } else if project == self.other.project {
            &mut self.other
        } else {
            return Err(Code::PermissionDenied);
        };
        if session.reader.is_some() {
            return Err(Code::LimitExceeded);
        }
        let component = self
            .registry
            .component_for(&self.snapshot, project)
            .ok_or(Code::PermissionDenied)?;
        let authorization = Authorization::for_content(
            &session.document,
            &component,
            self.snapshot.permission_mode,
            &session.opening,
        )?;
        let (activation, bytes) = Activation::start(&authorization, self.now)?;
        session.reader = Some(Binding {
            authorization,
            activation,
            waiting: None,
        });
        self.evidence.offers += 1;
        Ok(fixture::parse(bytes))
    }

    fn lifecycle(&mut self, project: ProjectId, request: Request) -> Result<Value> {
        self.check()?;
        let session = if project == self.primary.project {
            &mut self.primary
        } else if project == self.other.project {
            &mut self.other
        } else {
            return Err(Code::Revoked);
        };
        let ending = matches!(request, Request::Abandon { .. } | Request::End { .. });
        let access = session.access()?;
        let reply = access.activation.handle(access.document, request, self.now);
        if ending && reply.is_ok() {
            session.stop(self.now);
        }
        session.owner.poll(self.now);
        reply.map(fixture::parse)
    }

    fn reload(&mut self) {
        self.primary.stop(self.now);
        self.primary.document = Window::default().document();
    }

    fn reopen(&mut self) {
        self.reload();
        self.primary.opening = self.registry.opening();
    }

    async fn shutdown(mut self) {
        self.stop_all();
        for session in [&self.primary, &self.other] {
            assert!(session.owner.idle());
            assert_eq!(session.owner.outstanding(), 0);
        }
        let registry = Rc::into_inner(self.registry).expect("unfinished registry job");
        registry.shutdown().await;
    }
}
