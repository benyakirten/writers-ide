//! Controlled, single-process lifecycle tests. No desktop commands or project I/O.
mod shutdown;
mod tests;

use super::activation::{Activation, Authorization, Document, Opening, Window};
use super::fixture::{parse, PROJECT};
use super::requests::{Requests, Reservation, Work};
use super::wire::{request::Request, Code};
use crate::plugin_registry::{EnablementComponent, PermissionMode::Secure, ProjectId};
use std::rc::Rc;
use std::sync::Weak;
use std::time::Instant;

#[derive(Clone, Default, Debug)]
struct Attempt(Rc<()>);

impl PartialEq for Attempt {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Debug, PartialEq)]
enum Writer {
    Editing,
    Prompt(Attempt),
    Closing(Attempt),
    Recorded,
    Reconcile,
}

struct Project {
    opening: Opening,
    writer: Writer,
    dependent: usize,
}

struct Reader {
    activation: Activation,
    // The activation and work leases only hold weak references to this binding.
    _authorization: Authorization,
}

struct Task {
    work: Work,
    dependency: Option<Weak<ProjectId>>,
}

struct Coordinator {
    now: Instant,
    window: Window,
    document: Option<Document>,
    project: Option<Project>,
    reader: Option<Reader>,
    requests: Requests,
    services: shutdown::Services,
}

impl Coordinator {
    fn new() -> Self {
        Self {
            now: Instant::now(),
            window: Window::default(),
            document: None,
            project: None,
            reader: None,
            requests: Requests::default(),
            services: shutdown::Services::default(),
        }
    }

    fn open(&mut self) -> bool {
        if self.project.is_some() || self.services.quitting() {
            return false;
        }
        self.project = Some(Project {
            opening: Opening::new(PROJECT),
            writer: Writer::Editing,
            dependent: 0,
        });
        true
    }

    fn enroll(&mut self) {
        self.invalidate();
        self.document = Some(self.window.document());
    }

    fn invalidate(&mut self) {
        self.reader = None;
        self.requests.poll(self.now);
    }

    fn lose_document(&mut self) {
        self.document = None;
        self.invalidate();
    }

    fn available(&self) -> Result<(), Code> {
        let project = self.project.as_ref().ok_or(Code::Unavailable)?;
        if !self.services.ready() || !matches!(project.writer, Writer::Editing | Writer::Prompt(_))
        {
            return Err(Code::Unavailable);
        }
        Ok(())
    }

    fn attach(&mut self, selected: &EnablementComponent) -> Result<String, Code> {
        self.available()?;
        self.invalidate();
        let document = self.document.as_ref().ok_or(Code::Revoked)?;
        let opening = &self.project.as_ref().unwrap().opening;
        let authorization = Authorization::for_content(document, selected, Secure, opening)?;
        let (mut activation, offer) = Activation::start(&authorization, self.now)?;
        let offer = parse(offer);
        let attempt_id = offer["attemptId"].as_str().unwrap().to_owned();
        let attach = Request::Attach {
            attempt_id: attempt_id.clone(),
            ticket: offer["ticket"].as_str().unwrap().into(),
        };
        let reply = activation.handle(document, attach, self.now)?;
        let reply = parse(reply);
        let credential = reply["result"]["credential"].as_str().unwrap().to_owned();
        let confirm = Request::Confirm {
            attempt_id,
            credential: credential.clone(),
        };
        activation.handle(document, confirm, self.now)?;
        self.reader = Some(Reader {
            activation,
            _authorization: authorization,
        });
        Ok(credential)
    }

    fn admit(&mut self, token: &str, kind: Reservation) -> Result<Task, Code> {
        self.available()?;
        let document = self.document.as_ref().ok_or(Code::Revoked)?;
        let project = self.project.as_mut().unwrap();
        let reader = self.reader.as_mut().ok_or(Code::Revoked)?;
        let lease = reader
            .activation
            .content(document, &project.opening, token, self.now)?;
        let work = self.requests.reserve(&lease, kind, self.now)?;
        project.dependent += 1;
        Ok(Task {
            work,
            dependency: Some(project.opening.identity()),
        })
    }

    fn dispatch(&mut self, task: &Task) -> Result<(), Code> {
        self.requests.checkpoint(&task.work, self.now)
    }

    // The worker can release the opening before its private storage is removed.
    // Keep the actual request charged until cleanup and final delivery.
    fn release_dependency(&mut self, task: &mut Task) {
        let (Some(project), Some(owner)) = (&mut self.project, &task.dependency) else {
            return;
        };
        if !owner.ptr_eq(&project.opening.identity()) {
            return;
        }
        task.dependency = None;
        project.dependent -= 1;
        self.release_project();
    }

    fn finish(&mut self, task: &mut Task) -> Result<(), Code> {
        let result = self.requests.finish(&task.work, self.now);
        self.release_dependency(task);
        self.advance_shutdown();
        result
    }

    fn prompt(&mut self) -> Option<Attempt> {
        let project = self.project.as_mut()?;
        if !matches!(project.writer, Writer::Editing) {
            return None;
        }
        let attempt = Attempt::default();
        project.writer = Writer::Prompt(attempt.clone());
        Some(attempt)
    }

    fn decide_close(&mut self, attempt: &Attempt, commit: bool) {
        let Some(project) = &mut self.project else {
            return;
        };
        if project.writer != Writer::Prompt(attempt.clone()) {
            return;
        }
        if commit {
            project.writer = Writer::Closing(attempt.clone());
            self.invalidate();
        } else {
            project.writer = Writer::Editing;
        }
    }

    fn writer_finished(&mut self, attempt: &Attempt, success: bool) {
        let Some(project) = &mut self.project else {
            return;
        };
        if project.writer != Writer::Closing(attempt.clone()) {
            return;
        }
        project.writer = if success {
            Writer::Recorded
        } else {
            Writer::Reconcile
        };
        self.release_project();
    }

    fn reconcile(&mut self) {
        if let Some(project) = &mut self.project {
            if project.writer == Writer::Reconcile {
                project.writer = Writer::Editing;
            }
        }
    }

    fn release_project(&mut self) {
        if self
            .project
            .as_ref()
            .is_some_and(|p| p.writer == Writer::Recorded && p.dependent == 0)
        {
            self.project = None;
        }
    }
}
