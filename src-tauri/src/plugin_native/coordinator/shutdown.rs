use super::{Attempt, Coordinator};

#[derive(Debug, PartialEq)]
pub(super) enum Startup {
    Ready,
    InitializationBlocked,
    SettingsUnavailable,
    RecoveryRequired,
}

#[derive(Default, Debug, PartialEq)]
pub(super) enum Exit {
    #[default]
    Running,
    Draining,
    Cleaning(Attempt),
    Failed,
    Stopped,
}

pub(super) struct Services {
    pub(super) opening: Attempt,
    pub(super) startup: Option<Startup>,
    settings: Option<Attempt>,
    pub(super) exit: Exit,
    pub(super) location: Option<Attempt>,
}

impl Default for Services {
    fn default() -> Self {
        Self {
            opening: Attempt::default(),
            startup: None,
            settings: None,
            exit: Exit::Running,
            location: Some(Attempt::default()),
        }
    }
}

impl Services {
    pub(super) fn quitting(&self) -> bool {
        self.exit != Exit::Running
    }

    pub(super) fn ready(&self) -> bool {
        !self.quitting() && self.startup == Some(Startup::Ready)
    }
}

impl Coordinator {
    pub(super) fn startup_finished(&mut self, attempt: &Attempt, outcome: Startup) {
        if self.services.opening != *attempt || self.services.startup.is_some() {
            return;
        }
        // A late success still owns a session to drain, never permission to restart.
        self.services.startup = Some(outcome);
        self.advance_shutdown();
    }

    pub(super) fn registry_lost(&mut self) {
        if self.services.ready() {
            self.services.startup = Some(Startup::RecoveryRequired);
            self.invalidate();
        }
    }

    pub(super) fn recovered(&mut self) {
        if !self.services.quitting() && self.services.startup == Some(Startup::RecoveryRequired) {
            self.services.startup = Some(Startup::Ready);
        }
    }

    pub(super) fn begin_settings(&mut self) -> Option<Attempt> {
        if !self.services.ready() || self.services.settings.is_some() {
            return None;
        }
        let attempt = Attempt::default();
        self.services.settings = Some(attempt.clone());
        Some(attempt)
    }

    pub(super) fn settings_finished(&mut self, attempt: &Attempt) {
        if self.services.settings.as_ref() == Some(attempt) {
            self.services.settings = None;
            self.advance_shutdown();
        }
    }

    pub(super) fn quit(&mut self) {
        if self.project.is_some() || self.services.quitting() {
            return;
        }
        self.services.exit = Exit::Draining;
        self.invalidate();
        self.advance_shutdown();
    }

    pub(super) fn advance_shutdown(&mut self) {
        if self.services.exit == Exit::Draining
            && self.requests.outstanding() == 0
            && self.services.settings.is_none()
            && self.services.startup.is_some()
        {
            self.services.exit = Exit::Cleaning(Attempt::default());
        }
    }

    pub(super) fn cleanup_finished(&mut self, attempt: &Attempt, success: bool) {
        if self.services.exit != Exit::Cleaning(attempt.clone()) {
            return;
        }
        if !success {
            self.services.exit = Exit::Failed;
            return;
        }
        self.services.location = None;
        self.services.exit = Exit::Stopped;
    }
}
