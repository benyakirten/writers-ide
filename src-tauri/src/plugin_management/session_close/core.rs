//! Serialized, single-workspace close owner. The native driver owns actual
//! window identity, calls this owner under serialization, and dispatches effects
//! outside that turn. No decoded request can construct a native registration.
use std::sync::Arc;

use super::super::{
    lifecycle::{
        Barrier, CloseOutcome, CloseStatus, CloseTag, Completion as ModelCompletion,
        Effect as ModelEffect, ExitPermit, ForceWarning, Lifecycle, NativeEvidence, Owner, Phase,
        Platform,
    },
    Clock, Counter, DocumentId, ForceToken, ProtocolError,
};
use super::codec::{
    Reply, State, StatusOperation, StatusRequest, WorkspaceOperation, WorkspaceRequest,
};

type Result<T> = std::result::Result<T, ProtocolError>;

#[derive(Clone, Debug)]
pub(crate) struct NativeBinding(Arc<DocumentId>);

impl NativeBinding {
    fn issue(document: DocumentId) -> Self {
        Self(Arc::new(document))
    }

    pub(crate) fn document(&self) -> &DocumentId {
        &self.0
    }

    pub(crate) fn matches(&self, caller: &Self, document: &DocumentId) -> bool {
        Arc::ptr_eq(&self.0, &caller.0) && self.document() == document
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Presentation(Arc<()>);

#[derive(Debug)]
pub(crate) struct Effect {
    issuer: NativeBinding,
    action: NativeAction,
}

#[derive(Debug)]
pub(crate) enum NativeAction {
    Lifecycle(ModelEffect),
    ShowStatus {
        tag: CloseTag,
        presentation: Presentation,
        binding: Option<NativeBinding>,
    },
    DestroyStatus {
        binding: NativeBinding,
    },
    ShowReadOnlyFallback {
        tag: CloseTag,
    },
}

struct StatusRegistration {
    binding: NativeBinding,
    authorized: bool,
    destroyed: bool,
    destroy_result: Option<bool>,
}

pub(crate) struct Core<C> {
    model: Lifecycle<C>,
    owner: Owner,
    workspace: NativeBinding,
    workspace_authorized: bool,
    workspace_destroyed: bool,
    invalidated: bool,
    generation: Counter,
    current: Option<CloseTag>,
    fenced: Option<(CloseTag, CloseTag)>,
    release: Option<CloseTag>,
    hidden: Option<bool>,
    destroy_result: Option<bool>,
    status: Option<StatusRegistration>,
    presentation: Option<Presentation>,
    deferred_status: bool,
    status_presentation_failed: bool,
    warning: Option<ForceWarning>,
    terminal: Option<ModelEffect>,
    exit_ready: Option<ExitPermit>,
}

impl<C: Clock> Core<C> {
    pub(crate) fn new(
        clock: C,
        platform: Platform,
        owner: Owner,
        generation: Counter,
    ) -> (Self, NativeBinding) {
        let workspace = NativeBinding::issue(owner.document.clone());
        let core = Self {
            model: Lifecycle::new(clock, platform, owner.clone(), generation),
            owner,
            workspace: workspace.clone(),
            workspace_authorized: true,
            workspace_destroyed: false,
            invalidated: false,
            generation,
            current: None,
            fenced: None,
            release: None,
            hidden: None,
            destroy_result: None,
            status: None,
            presentation: None,
            deferred_status: false,
            status_presentation_failed: false,
            warning: None,
            terminal: None,
            exit_ready: None,
        };
        (core, workspace)
    }

    pub(crate) fn state(&self) -> State {
        let pending = self.terminal.is_some();
        let mut close = self.close();
        if let Some(close) = &mut close {
            if pending {
                close.phase = Phase::Finalizing;
            }
        }
        State {
            owner: self.model.owner().cloned(),
            generation: self.generation,
            close,
            fenced: self.fenced.is_some(),
            release: self.release.clone(),
            managed_starts_allowed: self.model.starts_allowed(),
            native_finalization_pending: pending,
        }
    }

    fn close(&self) -> Option<CloseStatus> {
        let tag = self.current.as_ref()?;
        self.model.close_status(&self.owner, &tag.request).ok()
    }

    fn check_workspace(&self, binding: &NativeBinding, caller: &DocumentId) -> Result<()> {
        if !self.workspace_authorized || !self.workspace.matches(binding, caller) {
            return Err(ProtocolError::Unavailable);
        }
        Ok(())
    }

    fn check_tag(&self, tag: &CloseTag) -> Result<()> {
        if self.current.as_ref() != Some(tag) {
            return Err(ProtocolError::Stale);
        }
        Ok(())
    }

    pub(crate) fn workspace(
        &mut self,
        binding: &NativeBinding,
        caller: &DocumentId,
        request: WorkspaceRequest,
    ) -> Result<(Reply, Vec<Effect>)> {
        self.check_workspace(binding, caller)?;
        if matches!(request.operation, WorkspaceOperation::Attach) {
            if request.owner.is_some() {
                return Err(ProtocolError::InvalidInput);
            }
            return Ok((Reply::Attached(self.state()), Vec::new()));
        }
        if request.owner.as_ref() != Some(&self.owner) {
            return Err(ProtocolError::Stale);
        }
        let model_effects = match request.operation {
            WorkspaceOperation::Attach | WorkspaceOperation::Read => Vec::new(),
            WorkspaceOperation::Fenced { tag, generation } => self.fenced(tag, generation)?,
            WorkspaceOperation::Cancel { tag } => {
                self.check_tag(&tag)?;
                if self.fenced.is_some() {
                    return Err(ProtocolError::Busy);
                }
                self.model.cancel(&tag)?
            }
            WorkspaceOperation::Accept { tag } => {
                self.check_tag(&tag)?;
                if !self
                    .fenced
                    .as_ref()
                    .is_some_and(|(_, captured)| captured == &tag)
                {
                    return Err(ProtocolError::Unavailable);
                }
                self.model.accept(&tag)?
            }
            WorkspaceOperation::HostComplete { tag, success } => {
                let effects = self.complete(ModelCompletion::HostCleanup { tag, success })?;
                return Ok((Reply::State(self.state()), effects));
            }
            WorkspaceOperation::ResumeReady { tag, generation } => {
                self.resume_ready(tag, generation)?
            }
        };
        let effects = self.effects(model_effects);
        Ok((Reply::State(self.state()), effects))
    }

    fn fenced(&mut self, tag: CloseTag, generation: Counter) -> Result<Vec<ModelEffect>> {
        if let Some((input, captured)) = &self.fenced {
            return if captured.generation == generation && (&tag == input || &tag == captured) {
                Ok(Vec::new())
            } else {
                Err(ProtocolError::Stale)
            };
        }
        self.check_tag(&tag)?;
        if self
            .close()
            .is_none_or(|close| close.outcome != CloseOutcome::Awaiting)
            || generation < self.generation
        {
            return Err(ProtocolError::Stale);
        }
        let mut captured = tag.clone();
        captured.generation = generation;
        let mut effects = self.sync_generation(generation)?;
        // The updated tag acknowledges a capture, not a new consent prompt.
        effects.retain(|effect| !matches!(effect, ModelEffect::RequestDocumentDecision { .. }));
        self.current = Some(captured.clone());
        self.fenced = Some((tag, captured));
        Ok(effects)
    }

    fn resume_ready(&mut self, tag: CloseTag, generation: Counter) -> Result<Vec<ModelEffect>> {
        self.check_tag(&tag)?;
        if self.release.as_ref() != Some(&tag) || self.invalidated || generation < self.generation {
            return Err(ProtocolError::Stale);
        }
        if generation == self.generation && self.model.starts_allowed() {
            return Ok(Vec::new());
        }
        let mut effects = self.sync_generation(generation)?;
        effects.extend(
            self.model
                .complete(ModelCompletion::FreshCapture { tag, generation })?,
        );
        Ok(effects)
    }

    fn sync_generation(&mut self, generation: Counter) -> Result<Vec<ModelEffect>> {
        if generation == self.generation {
            return Ok(Vec::new());
        }
        let effects = self.model.document_changed(&self.owner, generation)?;
        self.generation = generation;
        Ok(effects)
    }

    // Veto the native close first. Supply fresh request/attempt/fence IDs for a
    // new attempt; a repeated notification cannot supersede an outstanding one.
    pub(crate) fn native_close(
        &mut self,
        binding: &NativeBinding,
        tag: CloseTag,
    ) -> Result<Vec<Effect>> {
        self.check_workspace(binding, &tag.owner.document)?;
        if tag.owner != self.owner {
            return Err(ProtocolError::Stale);
        }
        if self.model.phase() == Phase::Exiting {
            return Ok(Vec::new());
        }
        let effects = self.model.native_close(tag.clone())?;
        if effects.is_empty() {
            return Ok(self.represent_status());
        }
        self.current = Some(tag);
        self.release = None;
        self.fenced = None;
        self.deferred_status = false;
        Ok(self.effects(effects))
    }

    pub(crate) fn tick(&mut self) -> Vec<Effect> {
        if self.model.phase() == Phase::Exiting {
            return Vec::new();
        }
        let effects = self.model.tick();
        self.effects(effects)
    }

    // Model barriers are reserved at effect emission. Suppress duplicate
    // completions before calling the model: a repeated failure must not replace
    // a later diagnostic, and an ACK is never destruction evidence.
    pub(crate) fn complete(&mut self, completion: ModelCompletion) -> Result<Vec<Effect>> {
        let (tag, success, prior) = match &completion {
            ModelCompletion::Hidden { tag, success } => (tag, *success, self.hidden),
            ModelCompletion::HostCleanup { tag, success } => {
                let prior = self.close().and_then(|close| barrier_result(close.host));
                (tag, *success, prior)
            }
            ModelCompletion::NativeDrain { tag, success } => {
                let prior = self.close().and_then(|close| barrier_result(close.drain));
                (tag, *success, prior)
            }
            ModelCompletion::DestroyRequested { tag, success } => {
                (tag, *success, self.destroy_result)
            }
            _ => return Err(ProtocolError::InvalidInput),
        };
        self.check_tag(tag)?;
        if let Some(prior) = prior {
            return if success == prior {
                Ok(Vec::new())
            } else {
                Err(ProtocolError::Stale)
            };
        }
        let previous_failure = self.close().and_then(|close| close.failure);
        let effects = self.model.complete(completion.clone())?;
        match completion {
            ModelCompletion::Hidden { .. } => self.hidden = Some(success),
            ModelCompletion::DestroyRequested { .. } => self.destroy_result = Some(success),
            _ => {}
        }
        let mut effects = self.effects(effects);
        if self.close().and_then(|close| close.failure) != previous_failure {
            effects.extend(self.represent_status());
        }
        Ok(effects)
    }

    pub(crate) fn native_evidence(
        &mut self,
        binding: &NativeBinding,
        evidence: NativeEvidence,
    ) -> Result<Vec<Effect>> {
        let owner = match &evidence {
            NativeEvidence::Destroyed { owner }
            | NativeEvidence::RegistryInvalidated { owner, .. }
            | NativeEvidence::DocumentUncertain { owner, .. } => owner,
        };
        if owner != &self.owner || !self.workspace.matches(binding, &owner.document) {
            return Err(ProtocolError::Stale);
        }
        let destroyed = matches!(&evidence, NativeEvidence::Destroyed { .. });
        if self.workspace_destroyed {
            return if destroyed {
                Ok(Vec::new())
            } else {
                Err(ProtocolError::Stale)
            };
        }
        if self.model.phase() == Phase::Exiting {
            // Unfinished Force cannot be converted into graceful completion.
            if destroyed {
                self.workspace_destroyed = true;
                self.workspace_authorized = false;
                return Ok(Vec::new());
            }
            return Err(ProtocolError::Stale);
        }
        let uncertain = matches!(&evidence, NativeEvidence::DocumentUncertain { .. });
        let previous_failure = self.close().and_then(|close| close.failure);
        // The model checks generation-bearing evidence against its current
        // generation, not the historical cancelled close tag.
        let effects = self.model.native_evidence(evidence)?;
        self.release = None;
        self.invalidated = true;
        if destroyed || uncertain {
            self.workspace_authorized = false;
        }
        self.workspace_destroyed = destroyed;
        let mut effects = self.effects(effects);
        if self.close().and_then(|close| close.failure) != previous_failure {
            effects.extend(self.represent_status());
        }
        Ok(effects)
    }

    // Reserve before a creation call that might leave a native status window
    // alive, even on failure. No new registration may replace this obligation.
    pub(crate) fn register_status(
        &mut self,
        presentation: &Presentation,
        document: DocumentId,
    ) -> Result<NativeBinding> {
        self.check_presentation(presentation)?;
        if self.status.is_some() {
            return Err(ProtocolError::Busy);
        }
        if self.model.owner().is_none()
            || self
                .close()
                .is_none_or(|close| close.outcome != CloseOutcome::Accepted)
        {
            return Err(ProtocolError::Unavailable);
        }
        self.model.register_status(document.clone())?;
        let binding = NativeBinding::issue(document);
        self.status = Some(StatusRegistration {
            binding: binding.clone(),
            authorized: true,
            destroyed: false,
            destroy_result: None,
        });
        Ok(binding)
    }

    pub(crate) fn matches_live_status(&self, binding: Option<&NativeBinding>) -> bool {
        match (&self.status, binding) {
            (None, None) => true,
            (Some(status), Some(binding)) => {
                !status.destroyed && status.binding.matches(binding, binding.document())
            }
            _ => false,
        }
    }

    fn registered_status(&mut self, binding: &NativeBinding) -> Result<&mut StatusRegistration> {
        self.status
            .as_mut()
            .filter(|status| status.binding.matches(binding, binding.document()))
            .ok_or(ProtocolError::Stale)
    }

    pub(crate) fn revoke_status(&mut self, binding: &NativeBinding) -> Result<()> {
        let status = self.registered_status(binding)?;
        status.authorized = false;
        self.presentation = None;
        if let Some(warning) = self.warning.take() {
            let _ = self.model.cancel_force(binding.document(), &warning.tag);
        }
        Ok(())
    }

    fn check_presentation(&self, presentation: &Presentation) -> Result<()> {
        if !self
            .presentation
            .as_ref()
            .is_some_and(|live| Arc::ptr_eq(&live.0, &presentation.0))
        {
            return Err(ProtocolError::Stale);
        }
        Ok(())
    }

    pub(crate) fn check_status_presentation(
        &self,
        presentation: &Presentation,
        binding: &NativeBinding,
    ) -> Result<()> {
        self.check_presentation(presentation)?;
        let authorized = self.status.as_ref().is_some_and(|status| {
            status.authorized && status.binding.matches(binding, binding.document())
        });
        if !authorized {
            return Err(ProtocolError::Stale);
        }
        Ok(())
    }

    pub(crate) fn status_presented(
        &mut self,
        presentation: &Presentation,
        binding: &NativeBinding,
        success: bool,
    ) -> Result<Vec<Effect>> {
        self.check_presentation(presentation)?;
        self.registered_status(binding)?;
        self.presentation = None;
        if success {
            return Ok(Vec::new());
        }
        self.revoke_status(binding)?;
        self.status_fallback()
    }

    // Report a preflight failure only if no native creation call has begun.
    // Once reserved, report failure with status_presented and retain the binding.
    pub(crate) fn status_not_created(
        &mut self,
        presentation: &Presentation,
    ) -> Result<Vec<Effect>> {
        self.check_presentation(presentation)?;
        if self.status.is_some() {
            return Err(ProtocolError::Busy);
        }
        self.presentation = None;
        self.status_fallback()
    }

    fn status_fallback(&mut self) -> Result<Vec<Effect>> {
        let tag = self.current.clone().ok_or(ProtocolError::Stale)?;
        self.status_presentation_failed = true;
        Ok(vec![self.effect(NativeAction::ShowReadOnlyFallback { tag })])
    }

    pub(crate) fn status_destroy_requested(
        &mut self,
        binding: &NativeBinding,
        success: bool,
    ) -> Result<()> {
        if self.terminal.is_none() {
            return Err(ProtocolError::Stale);
        }
        let status = self.registered_status(binding)?;
        if status.destroy_result.is_some_and(|prior| prior != success) {
            return Err(ProtocolError::Stale);
        }
        status.destroy_result = Some(success);
        Ok(())
    }

    // Only an actual destruction callback can satisfy retirement. A failed
    // destroy request (or uncertain creation) cannot synthesize this callback.
    pub(crate) fn status_destroyed(&mut self, binding: &NativeBinding) -> Result<Vec<Effect>> {
        self.revoke_status(binding)?;
        self.registered_status(binding)?.destroyed = true;
        let Some(terminal) = self.terminal.take() else {
            return Ok(Vec::new());
        };
        Ok(vec![self.effect(NativeAction::Lifecycle(terminal))])
    }

    pub(crate) fn status(
        &mut self,
        binding: &NativeBinding,
        caller: &DocumentId,
        request: StatusRequest,
        force_token: Option<ForceToken>,
    ) -> Result<(Reply, Vec<Effect>)> {
        if !self
            .status
            .as_ref()
            .is_some_and(|status| status.authorized && status.binding.matches(binding, caller))
        {
            return Err(ProtocolError::Unavailable);
        }
        let close = self.model.shutdown_status(caller)?;
        if matches!(request.operation, StatusOperation::Connect) {
            if request.document.is_some() {
                return Err(ProtocolError::InvalidInput);
            }
            return Ok((
                Reply::Connected {
                    document: caller.clone(),
                    state: self.state(),
                },
                Vec::new(),
            ));
        }
        if request.document.as_ref() != Some(caller) || close.outcome != CloseOutcome::Accepted {
            return Err(ProtocolError::Stale);
        }
        let effects = match request.operation {
            StatusOperation::Connect => unreachable!(),
            StatusOperation::Read { tag } => {
                self.check_tag(&tag)?;
                Vec::new()
            }
            StatusOperation::KeepWaiting { tag } | StatusOperation::CancelForce { tag } => {
                self.model.keep_waiting(caller, &tag)?;
                self.warning = None;
                Vec::new()
            }
            StatusOperation::PrepareForce { tag } => {
                let token = force_token.ok_or(ProtocolError::Unavailable)?;
                let warning = self.model.prepare_force(caller, &tag, token)?;
                self.warning = Some(warning.clone());
                return Ok((Reply::ForceWarning(warning), Vec::new()));
            }
            StatusOperation::ConfirmForce {
                tag,
                token,
                warning_version,
            } => {
                let warning = self.warning.as_ref().ok_or(ProtocolError::Stale)?;
                if warning.tag != tag
                    || warning.token != token
                    || warning.version != warning_version
                {
                    return Err(ProtocolError::Stale);
                }
                let result = self.model.confirm_force(caller, warning);
                if matches!(result, Ok(_) | Err(ProtocolError::Expired)) {
                    self.warning = None;
                }
                self.effects(result?)
            }
        };
        Ok((Reply::State(self.state()), effects))
    }

    pub(crate) fn consume_exit_permit(&mut self, permit: &ExitPermit) -> bool {
        if self.exit_ready.as_ref() != Some(permit) || !self.model.consume_exit_permit(permit) {
            return false;
        }
        self.exit_ready = None;
        true
    }

    // Consume the issued effect under serialization. Execute the returned action
    // once, outside the lock. This does not make the later platform call atomic
    // with this check: the driver must still use the exact native incarnation.
    // Dropping an action does not settle its barrier or authorize a retry.
    pub(crate) fn dispatch(&mut self, effect: Effect) -> Result<NativeAction> {
        if !self.effect_is_current(&effect) {
            return Err(ProtocolError::Stale);
        }
        if let NativeAction::Lifecycle(ModelEffect::Exit { permit }) = &effect.action {
            self.exit_ready = Some(permit.clone());
        }
        Ok(effect.action)
    }

    fn effect(&self, action: NativeAction) -> Effect {
        Effect {
            issuer: self.workspace.clone(),
            action,
        }
    }

    fn effect_is_current(&self, effect: &Effect) -> bool {
        if !self.workspace.matches(&effect.issuer, &self.owner.document) {
            return false;
        }
        let close = self.close();
        let accepted = |tag: &CloseTag| {
            close.as_ref().is_some_and(|close| {
                close.tag == *tag
                    && close.outcome == CloseOutcome::Accepted
                    && !matches!(close.phase, Phase::Idle | Phase::Exiting)
            })
        };
        match &effect.action {
            NativeAction::ShowStatus { presentation, .. } => {
                self.check_presentation(presentation).is_ok()
            }
            NativeAction::DestroyStatus { binding } => {
                self.terminal.is_some()
                    && self.status.as_ref().is_some_and(|status| {
                        !status.destroyed
                            && status.destroy_result.is_none()
                            && status.binding.matches(binding, binding.document())
                    })
            }
            NativeAction::ShowReadOnlyFallback { tag } => {
                accepted(tag) && !self.workspace_destroyed && self.status_presentation_failed
            }
            NativeAction::Lifecycle(effect) => match effect {
                ModelEffect::Hide { tag } => {
                    accepted(tag) && !self.workspace_destroyed && self.hidden.is_none()
                }
                ModelEffect::CleanupHost { tag } => {
                    accepted(tag)
                        && !self.workspace_destroyed
                        && close.is_some_and(|close| close.host == Barrier::Pending)
                }
                ModelEffect::DrainNative { tag } => {
                    accepted(tag) && close.is_some_and(|close| close.drain == Barrier::Pending)
                }
                ModelEffect::Destroy { tag } => {
                    accepted(tag) && !self.workspace_destroyed && self.destroy_result.is_none()
                }
                ModelEffect::EnterIdle { tag } => {
                    self.terminal.is_none()
                        && self.model.phase() == Phase::Idle
                        && self.check_tag(tag).is_ok()
                }
                ModelEffect::Exit { permit } => {
                    self.terminal.is_none()
                        && self.exit_ready.is_none()
                        && self.model.phase() == Phase::Exiting
                        && close.is_some_and(|close| {
                            close.tag == permit.tag
                                && close.unfinished_termination == permit.unfinished_cleanup
                        })
                }
                ModelEffect::RetireReviewsAndPause { tag }
                | ModelEffect::RequestDocumentDecision { tag } => {
                    self.check_tag(tag).is_ok()
                        && close.is_some_and(|close| close.outcome == CloseOutcome::Awaiting)
                        && self.workspace_authorized
                }
                ModelEffect::ReleaseDocumentFence { tag }
                | ModelEffect::CaptureBeforeResume { tag } => {
                    self.release.as_ref() == Some(tag) && !self.model.starts_allowed()
                }
                ModelEffect::SuspendStarts { owner, generation }
                | ModelEffect::ShowUnavailable {
                    owner, generation, ..
                } => {
                    self.model.owner() == Some(owner)
                        && self.generation == *generation
                        && !self.workspace_destroyed
                        && self.model.phase() != Phase::Exiting
                }
                _ => false,
            },
        }
    }

    fn represent_status(&mut self) -> Vec<Effect> {
        if !self.status.as_ref().is_some_and(|status| status.authorized) {
            return Vec::new();
        }
        self.present_status()
    }

    fn present_status(&mut self) -> Vec<Effect> {
        if self.presentation.is_some() {
            return Vec::new();
        }
        let Some(tag) = &self.current else {
            return Vec::new();
        };
        let presentation = Presentation(Arc::new(()));
        self.presentation = Some(presentation.clone());
        vec![self.effect(NativeAction::ShowStatus {
            tag: tag.clone(),
            presentation,
            binding: self.status.as_ref().map(|status| status.binding.clone()),
        })]
    }

    fn effects(&mut self, model_effects: Vec<ModelEffect>) -> Vec<Effect> {
        let mut effects = Vec::new();
        for effect in model_effects {
            match &effect {
                ModelEffect::ReleaseDocumentFence { tag } => self.release = Some(tag.clone()),
                ModelEffect::EnterIdle { .. } | ModelEffect::Exit { .. } => {
                    self.warning = None;
                    self.presentation = None;
                    if let Some(status) = &mut self.status {
                        status.authorized = false;
                        if !status.destroyed {
                            if self.terminal.is_none() {
                                self.terminal = Some(effect);
                                let binding = status.binding.clone();
                                effects.push(self.effect(NativeAction::DestroyStatus { binding }));
                            }
                            continue;
                        }
                    }
                    effects.push(self.effect(NativeAction::Lifecycle(effect)));
                    continue;
                }
                ModelEffect::ShowStatus { .. } => {
                    // The model may ask to show status on predecision failure.
                    // Do not open an accepted-cleanup status lifetime yet.
                    self.deferred_status = true;
                    continue;
                }
                _ => {}
            }
            effects.push(self.effect(NativeAction::Lifecycle(effect)));
        }
        if self.deferred_status
            && self.model.owner().is_some()
            && self.model.phase() != Phase::Exiting
            && self
                .close()
                .is_some_and(|close| close.outcome == CloseOutcome::Accepted)
        {
            self.deferred_status = false;
            effects.extend(self.present_status());
        }
        effects
    }
}

fn barrier_result(barrier: Barrier) -> Option<bool> {
    match barrier {
        Barrier::Complete => Some(true),
        Barrier::Failed => Some(false),
        Barrier::Pending | Barrier::NotRequested => None,
    }
}

#[cfg(test)]
#[path = "core_tests.rs"]
mod tests;
