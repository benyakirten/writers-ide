//! Single-owner test host. Each synchronous call is one serialized turn. Only
//! registry jobs and detached capture/read work may run between turns.
mod decisions;
mod exchange;
mod group;
mod tests;
pub(super) use group::Group;

use super::{
    owner::{Owner, Setup},
    registry_fixture::{Client, Fixture},
    *,
};
use crate::plugin_registry::{EnablementSnapshot, ProjectId};
use decisions::{Change, Decisions};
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

type Host = Coordinator<Sessions>;

struct Coordinator<L> {
    registry: Rc<Fixture>,
    snapshot: EnablementSnapshot,
    decisions: Decisions,
    live: L,
}

trait Live {
    fn stop_all(&mut self);
    fn update(
        &mut self,
        registry: &Fixture,
        snapshot: &EnablementSnapshot,
        change: Change,
        immediate: bool,
    );
}

struct Sessions {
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

fn attach(offer: &Value) -> Request {
    Request::Attach {
        attempt_id: offer["attemptId"].as_str().unwrap().into(),
        ticket: offer["ticket"].as_str().unwrap().into(),
    }
}

fn confirm(offer: &Value, credential: &str) -> Request {
    Request::Confirm {
        attempt_id: offer["attemptId"].as_str().unwrap().into(),
        credential: credential.into(),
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

impl Live for Sessions {
    fn stop_all(&mut self) {
        self.primary.stop(self.now);
        self.other.stop(self.now);
    }

    fn update(
        &mut self,
        registry: &Fixture,
        snapshot: &EnablementSnapshot,
        change: Change,
        immediate: bool,
    ) {
        for session in [&mut self.primary, &mut self.other] {
            if change.applies(Client::Scanner, session.project, registry.project()) {
                if immediate && !matches!(change, Change::Mode(_)) {
                    session.stop(self.now);
                } else {
                    session.revalidate(registry, snapshot, self.now);
                }
            }
        }
    }
}

impl<L: Live> Coordinator<L> {
    async fn create(make_live: impl FnOnce(&Fixture) -> L) -> Self {
        let registry = Rc::new(Fixture::new().await);
        let snapshot = registry.read().await;
        Self {
            live: make_live(&registry),
            registry,
            snapshot,
            decisions: Decisions::default(),
        }
    }

    fn stop_all(&mut self) {
        self.decisions.block();
        self.live.stop_all();
    }

    fn check(&mut self) -> Result<()> {
        if !self.registry.valid() || self.decisions.blocked() {
            self.stop_all();
            return Err(Code::Revoked);
        }
        Ok(())
    }

    async fn close(self) {
        let registry = Rc::into_inner(self.registry).expect("unfinished registry job");
        registry.shutdown().await;
    }
}

impl Host {
    async fn new() -> Self {
        Self::create(|registry| Sessions {
            primary: Session::new(registry.project()),
            other: Session::new(registry.other_project()),
            now: Instant::now(),
            evidence: Evidence::default(),
        })
        .await
    }

    fn offer(&mut self, project: ProjectId) -> Result<Value> {
        self.check()?;
        self.decisions
            .allow_start(Client::Scanner, project, self.live.primary.project)?;
        let session = if project == self.live.primary.project {
            &mut self.live.primary
        } else if project == self.live.other.project {
            &mut self.live.other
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
        let (activation, bytes) = Activation::start(&authorization, self.live.now)?;
        session.reader = Some(Binding {
            authorization,
            activation,
            waiting: None,
        });
        self.live.evidence.offers += 1;
        Ok(fixture::parse(bytes))
    }

    fn lifecycle(&mut self, project: ProjectId, request: Request) -> Result<Value> {
        self.check()?;
        let session = if project == self.live.primary.project {
            &mut self.live.primary
        } else if project == self.live.other.project {
            &mut self.live.other
        } else {
            return Err(Code::Revoked);
        };
        let ending = matches!(request, Request::Abandon { .. } | Request::End { .. });
        let access = session.access()?;
        let reply = access
            .activation
            .handle(access.document, request, self.live.now);
        if ending && reply.is_ok() {
            session.stop(self.live.now);
        }
        session.owner.poll(self.live.now);
        reply.map(fixture::parse)
    }

    fn reload(&mut self) {
        self.live.primary.stop(self.live.now);
        self.live.primary.document = Window::default().document();
    }

    fn reopen(&mut self) {
        self.reload();
        self.live.primary.opening = self.registry.opening();
    }

    async fn shutdown(mut self) {
        self.stop_all();
        for session in [&self.live.primary, &self.live.other] {
            assert!(session.owner.idle());
            assert_eq!(session.owner.outstanding(), 0);
        }
        self.close().await;
    }
}
