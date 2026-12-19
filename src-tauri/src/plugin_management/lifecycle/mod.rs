//! Pure W6–W8 close/cleanup/reopen model. No Tauri hooks, database work or
//! frontend mutation fences are installed here. See README.md for driver duties.
mod types;
pub(crate) use types::*;

use super::{
    Clock, CloseRequestId, Counter, DocumentId, ForceToken, ProtocolError, FORCE_MS, STATUS_MS,
};

type Result<T> = std::result::Result<T, ProtocolError>;

pub(crate) struct Lifecycle<C> {
    clock: C,
    platform: Platform,
    owner: Option<Owner>,
    generation: Counter,
    phase: Phase,
    close: Option<CloseRecord>,
    retired_close: Option<CloseTag>,
    quit: bool,
    reopen: bool,
    starts_allowed: bool,
    invalidated: bool,
    native_destroyed: bool,
    service_retirement_pending: bool,
    pending_failure: Option<Failure>,
    replacement_ready: bool,
    replacement: Option<Replacement>,
    status_document: Option<DocumentId>,
    warning: Option<ForceWarning>,
    warning_version: Counter,
    exit_permit: Option<ExitPermit>,
    unfinished_termination: bool,
}

impl<C: Clock> Lifecycle<C> {
    // The native assembly has already registered this exact initial incarnation.
    pub(crate) fn new(clock: C, platform: Platform, owner: Owner, generation: Counter) -> Self {
        Self {
            clock,
            platform,
            owner: Some(owner),
            generation,
            phase: Phase::Open,
            close: None,
            retired_close: None,
            quit: false,
            reopen: false,
            starts_allowed: true,
            invalidated: false,
            native_destroyed: false,
            service_retirement_pending: false,
            pending_failure: None,
            replacement_ready: false,
            replacement: None,
            status_document: None,
            warning: None,
            warning_version: Counter::ZERO,
            exit_permit: None,
            unfinished_termination: false,
        }
    }

    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    pub(crate) fn owner(&self) -> Option<&Owner> {
        self.owner.as_ref()
    }

    pub(crate) fn starts_allowed(&self) -> bool {
        self.starts_allowed && !self.invalidated && self.phase == Phase::Open
    }

    pub(crate) fn replacement(&self) -> Option<(&ReplacementTag, ReplacementStage)> {
        self.replacement
            .as_ref()
            .map(|value| (&value.tag, value.stage))
    }

    // A native close/exit callback MUST veto synchronously before calling this.
    // `tag` contains freshly native-issued request/attempt/fence identities.
    pub(crate) fn native_close(&mut self, tag: CloseTag) -> Result<Vec<Effect>> {
        if let Some(record) = &self.close {
            if record.outcome != CloseOutcome::Cancelled
                && self.owner.as_ref() == Some(&record.tag.owner)
            {
                return Ok(Vec::new());
            }
            if record.tag.request == tag.request
                || record.tag.attempt == tag.attempt
                || record.tag.fence == tag.fence
            {
                return Err(ProtocolError::Stale);
            }
        }
        if let Some(retired) = &self.retired_close {
            if retired.request == tag.request
                || retired.attempt == tag.attempt
                || retired.fence == tag.fence
            {
                return Err(ProtocolError::Stale);
            }
        }
        if self.phase != Phase::Open || self.owner.as_ref() != Some(&tag.owner) {
            return Err(ProtocolError::Unavailable);
        }
        if tag.generation != self.generation {
            return Err(ProtocolError::Stale);
        }
        self.starts_allowed = false;
        self.phase = Phase::AwaitingDocumentDecision;
        self.warning = None;
        self.close = Some(CloseRecord {
            tag: tag.clone(),
            outcome: CloseOutcome::Awaiting,
            accepted_at_ms: None,
            host: Barrier::NotRequested,
            drain: Barrier::NotRequested,
            hide: Barrier::NotRequested,
            destroy: Barrier::NotRequested,
            destroyed: self.native_destroyed,
            status_requested: false,
            failure: self.pending_failure,
        });
        Ok(vec![
            Effect::RetireReviewsAndPause { tag: tag.clone() },
            Effect::RequestDocumentDecision { tag },
        ])
    }

    // Explicit Quit is native intent, never inferred from an exit code or count.
    // A shown document always needs its own native-issued close tag.
    pub(crate) fn native_quit(&mut self, tag: Option<CloseTag>) -> Result<Vec<Effect>> {
        if self.phase == Phase::Exiting {
            return Ok(Vec::new());
        }
        if self.phase == Phase::Open {
            let tag = tag.ok_or(ProtocolError::InvalidInput)?;
            let effects = self.native_close(tag)?;
            self.quit = true;
            self.reopen = false;
            return Ok(effects);
        }
        self.quit = true;
        self.reopen = false;
        self.replacement_ready = false;
        if let Some(replacement) = &self.replacement {
            // Once Show is in flight it may already have exposed new writing.
            // Wait for its exact outcome; never destroy it using old consent.
            if matches!(
                replacement.stage,
                ReplacementStage::Creating | ReplacementStage::Showing
            ) {
                return Ok(Vec::new());
            }
            return Ok(self.abort_replacement());
        }
        if self.owner.is_none() {
            return self.issue_exit(false);
        }
        Ok(Vec::new())
    }

    pub(crate) fn native_reopen(&mut self) -> Result<Vec<Effect>> {
        if self.quit || self.phase == Phase::Exiting {
            return Ok(Vec::new());
        }
        if self.phase == Phase::Open {
            return Ok(Vec::new());
        }
        self.reopen = true;
        let mut effects = self.show_status();
        if self.owner.is_none() && self.replacement.is_none() && !self.replacement_ready {
            self.replacement_ready = true;
            effects.push(Effect::ReplacementReady {
                predecessor: self
                    .close
                    .as_ref()
                    .ok_or(ProtocolError::Unavailable)?
                    .tag
                    .clone(),
            });
        }
        Ok(effects)
    }

    // Application-owned editing reports planning-relevant changes while visible.
    // Accepted shutdown holds a mutation fence and cannot advance this generation.
    pub(crate) fn document_changed(
        &mut self,
        owner: &Owner,
        generation: Counter,
    ) -> Result<Vec<Effect>> {
        self.check_owner(owner)?;
        if generation <= self.generation {
            return Err(ProtocolError::Stale);
        }
        if !matches!(self.phase, Phase::Open | Phase::AwaitingDocumentDecision) {
            return Err(ProtocolError::Unavailable);
        }
        self.generation = generation;
        if self.phase == Phase::AwaitingDocumentDecision {
            let record = self.close.as_mut().ok_or(ProtocolError::Unavailable)?;
            record.tag.generation = generation;
            return Ok(vec![Effect::RequestDocumentDecision {
                tag: record.tag.clone(),
            }]);
        }
        Ok(Vec::new())
    }

    // The authenticated app adapter must already hold the exact local mutation
    // fence and have revalidated generation before calling accept. No timeout
    // path in this model releases a fence whose acceptance response was lost.
    pub(crate) fn accept(&mut self, tag: &CloseTag) -> Result<Vec<Effect>> {
        self.check_close(tag)?;
        let record = self.close.as_ref().unwrap();
        if record.outcome == CloseOutcome::Accepted {
            return Ok(Vec::new());
        }
        if record.outcome != CloseOutcome::Awaiting || self.phase != Phase::AwaitingDocumentDecision
        {
            return Err(ProtocolError::Stale);
        }
        if record.destroyed {
            return Err(ProtocolError::Unavailable);
        }
        let now = self.clock.now_ms();
        let record = self.close.as_mut().unwrap();
        record.outcome = CloseOutcome::Accepted;
        record.accepted_at_ms = Some(now);
        record.host = Barrier::Pending;
        record.hide = Barrier::Pending;
        self.phase = Phase::Closing;
        let mut effects = vec![
            Effect::Hide { tag: tag.clone() },
            Effect::CleanupHost { tag: tag.clone() },
        ];
        if self.reopen || record.failure.is_some() {
            effects.extend(self.show_status());
        }
        Ok(effects)
    }

    pub(crate) fn cancel(&mut self, tag: &CloseTag) -> Result<Vec<Effect>> {
        self.check_close(tag)?;
        let record = self.close.as_ref().unwrap();
        if record.outcome == CloseOutcome::Cancelled {
            return Ok(Vec::new());
        }
        if record.outcome != CloseOutcome::Awaiting {
            return Err(ProtocolError::Busy);
        }
        let record = self.close.as_mut().unwrap();
        record.outcome = CloseOutcome::Cancelled;
        self.phase = Phase::Open;
        self.quit = false;
        self.reopen = false;
        self.warning = None;
        // Admission remains paused until an authenticated fresh capture arrives.
        let mut effects = vec![Effect::CaptureBeforeResume { tag: tag.clone() }];
        if !self.invalidated && !record.destroyed {
            effects.insert(0, Effect::ReleaseDocumentFence { tag: tag.clone() });
        }
        Ok(effects)
    }

    // This query is the recovery path for a lost accept reply. It never performs
    // acceptance, releases a fence or treats absence as a terminal cancellation.
    pub(crate) fn close_status(
        &self,
        owner: &Owner,
        request: &CloseRequestId,
    ) -> Result<CloseStatus> {
        let record = self.close.as_ref().ok_or(ProtocolError::NotReserved)?;
        if &record.tag.owner != owner || &record.tag.request != request {
            return Err(ProtocolError::Stale);
        }
        let accepted = record.outcome == CloseOutcome::Accepted;
        Ok(CloseStatus {
            tag: record.tag.clone(),
            outcome: record.outcome,
            phase: self.phase,
            accepted_generation: accepted.then_some(record.tag.generation),
            attempt: accepted.then(|| record.tag.attempt.clone()),
            quit: self.quit,
            reopen: self.reopen,
            host: record.host,
            drain: record.drain,
            destroyed: record.destroyed,
            failure: record.failure,
            unfinished_termination: self.unfinished_termination,
        })
    }

    pub(crate) fn tick(&mut self) -> Vec<Effect> {
        if let Some(record) = &self.close {
            if let Some(start) = record.accepted_at_ms {
                if self.owner.is_some() && self.clock.now_ms().saturating_sub(start) >= STATUS_MS {
                    return self.show_status();
                }
            }
        }
        Vec::new()
    }

    pub(crate) fn complete(&mut self, completion: Completion) -> Result<Vec<Effect>> {
        match completion {
            Completion::Hidden { tag, success } => {
                self.check_accepted(&tag)?;
                let record = self.close.as_mut().unwrap();
                Self::finish_barrier(&mut record.hide, success)?;
                if !success {
                    return Ok(self.fail(Failure::Hide));
                }
                Ok(Vec::new())
            }
            Completion::HostCleanup { tag, success } => {
                self.check_accepted(&tag)?;
                let record = self.close.as_mut().unwrap();
                Self::finish_barrier(&mut record.host, success)?;
                if !success {
                    return Ok(self.fail(Failure::HostCleanup));
                }
                if record.drain == Barrier::NotRequested {
                    record.drain = Barrier::Pending;
                    self.phase = Phase::Finalizing;
                    return Ok(vec![Effect::DrainNative { tag }]);
                }
                Ok(Vec::new())
            }
            Completion::NativeDrain { tag, success } => {
                self.check_accepted(&tag)?;
                let record = self.close.as_mut().unwrap();
                Self::finish_barrier(&mut record.drain, success)?;
                if !success {
                    return Ok(self.fail(Failure::NativeDrain));
                }
                self.advance_finalization()
            }
            Completion::DestroyRequested { tag, success } => {
                self.check_accepted(&tag)?;
                let record = self.close.as_mut().unwrap();
                Self::finish_barrier(&mut record.destroy, success)?;
                if !success {
                    return Ok(self.fail(Failure::Destroy));
                }
                // Success is only a request result, NOT native destruction.
                Ok(Vec::new())
            }
            Completion::FreshCapture { tag, generation } => {
                self.check_close(&tag)?;
                let record = self.close.as_ref().unwrap();
                if record.outcome != CloseOutcome::Cancelled
                    || self.phase != Phase::Open
                    || generation != self.generation
                    || self.invalidated
                    || record.destroyed
                {
                    return Err(ProtocolError::Stale);
                }
                self.starts_allowed = true;
                Ok(Vec::new())
            }
            Completion::Created { tag, result } => self.created(tag, result),
            Completion::Admitted { tag, success } => self.admitted(tag, success),
            Completion::Shown { tag, success } => self.shown(tag, success),
            Completion::ReplacementDestroyRequested { tag, success } => {
                self.check_replacement(&tag, ReplacementStage::Destroying)?;
                if !success {
                    self.replacement.as_mut().unwrap().stage = ReplacementStage::Uncertain;
                    return Ok(self.fail(Failure::Destroy));
                }
                Ok(Vec::new())
            }
        }
    }

    pub(crate) fn native_evidence(&mut self, evidence: NativeEvidence) -> Result<Vec<Effect>> {
        match evidence {
            NativeEvidence::Destroyed { owner } => {
                if let Some(replacement) = &self.replacement {
                    if replacement.tag.owner == owner {
                        if replacement.stage != ReplacementStage::Destroying {
                            self.replacement.as_mut().unwrap().stage = ReplacementStage::Uncertain;
                            return Ok(self.fail(Failure::UnexpectedDestruction));
                        }
                        self.replacement = None;
                        return self.after_release();
                    }
                }
                self.check_owner(&owner)?;
                self.native_destroyed = true;
                // Without host evidence, unexpected death retains the service
                // and all drain obligations. It cannot certify a rollback.
                if let Some(record) = &mut self.close {
                    record.destroyed = true;
                    if record.outcome == CloseOutcome::Accepted {
                        let expected =
                            record.host == Barrier::Complete && record.drain == Barrier::Complete;
                        if expected {
                            return self.advance_finalization();
                        }
                    }
                }
                self.invalidated = true;
                self.starts_allowed = false;
                Ok(self.fail(Failure::UnexpectedDestruction))
            }
            NativeEvidence::RegistryInvalidated { owner, generation } => {
                self.invalidate(owner, generation, Failure::RegistryInvalidated)
            }
            NativeEvidence::DocumentUncertain { owner, generation } => {
                self.invalidate(owner, generation, Failure::DocumentUncertain)
            }
        }
    }

    fn invalidate(
        &mut self,
        owner: Owner,
        generation: Counter,
        failure: Failure,
    ) -> Result<Vec<Effect>> {
        if let Some(replacement) = &mut self.replacement {
            if replacement.tag.owner == owner {
                if generation != replacement.tag.generation {
                    return Err(ProtocolError::Stale);
                }
                replacement.stage = ReplacementStage::Uncertain;
                let mut effects = vec![Effect::SuspendStarts { owner, generation }];
                effects.extend(self.fail(failure));
                return Ok(effects);
            }
        }
        self.check_owner(&owner)?;
        if generation != self.generation {
            return Err(ProtocolError::Stale);
        }
        self.invalidated = true;
        self.starts_allowed = false;
        let mut effects = vec![Effect::SuspendStarts { owner, generation }];
        effects.extend(self.fail(failure));
        Ok(effects)
    }

    // Reserve a new native incarnation before any creation. The native issuer
    // supplies fresh service/document IDs and installs lifetime tracking first.
    pub(crate) fn register_replacement(&mut self, owner: Owner) -> Result<Vec<Effect>> {
        if !self.replacement_ready
            || self.quit
            || !self.reopen
            || self.owner.is_some()
            || self.replacement.is_some()
        {
            return Err(ProtocolError::Unavailable);
        }
        let predecessor = self
            .close
            .as_ref()
            .ok_or(ProtocolError::Unavailable)?
            .tag
            .clone();
        if owner.service == predecessor.owner.service
            || owner.document == predecessor.owner.document
        {
            return Err(ProtocolError::Stale);
        }
        let tag = ReplacementTag {
            predecessor,
            owner,
            generation: Counter::ZERO,
        };
        self.replacement_ready = false;
        self.replacement = Some(Replacement {
            tag: tag.clone(),
            stage: ReplacementStage::Creating,
            destroy_requested: false,
            may_have_writing: false,
        });
        Ok(vec![Effect::CreateReplacement { tag }])
    }

    fn created(&mut self, tag: ReplacementTag, result: CreationResult) -> Result<Vec<Effect>> {
        self.check_replacement(&tag, ReplacementStage::Creating)?;
        if result == CreationResult::FailedOrUncertain {
            self.replacement.as_mut().unwrap().stage = ReplacementStage::Uncertain;
            return Ok(self.fail(Failure::CreationUncertain));
        }
        if self.quit || !self.reopen {
            return Ok(self.abort_replacement());
        }
        self.replacement.as_mut().unwrap().stage = ReplacementStage::Admitting;
        Ok(vec![Effect::AdmitReplacement { tag }])
    }

    fn admitted(&mut self, tag: ReplacementTag, success: bool) -> Result<Vec<Effect>> {
        self.check_replacement(&tag, ReplacementStage::Admitting)?;
        if !success {
            let mut effects = self.fail(Failure::Admission);
            effects.extend(self.abort_replacement());
            return Ok(effects);
        }
        if self.quit || !self.reopen {
            return Ok(self.abort_replacement());
        }
        let replacement = self.replacement.as_mut().unwrap();
        replacement.stage = ReplacementStage::ReadyToShow;
        self.warning = None;
        Ok(vec![Effect::ShowReplacement { tag }])
    }

    // Native-only dispatch boundary. The driver must call the real Show API in
    // the same serialized turn, without yielding after this succeeds.
    pub(crate) fn begin_show(&mut self, tag: &ReplacementTag) -> Result<()> {
        self.check_replacement(tag, ReplacementStage::ReadyToShow)?;
        if self.quit || !self.reopen {
            return Err(ProtocolError::Unavailable);
        }
        let replacement = self.replacement.as_mut().unwrap();
        replacement.stage = ReplacementStage::Showing;
        replacement.may_have_writing = true;
        self.warning = None;
        Ok(())
    }

    fn shown(&mut self, tag: ReplacementTag, success: bool) -> Result<Vec<Effect>> {
        self.check_replacement(&tag, ReplacementStage::Showing)?;
        if !success {
            // A failed show may have exposed a document. Never assume it is safe
            // to destroy, or that the native incarnation no longer exists.
            self.replacement.as_mut().unwrap().stage = ReplacementStage::Uncertain;
            return Ok(self.fail(Failure::Show));
        }
        self.owner = Some(tag.owner.clone());
        self.retired_close = self.close.take().map(|record| record.tag);
        self.replacement = None;
        self.phase = Phase::Open;
        self.generation = tag.generation;
        self.invalidated = false;
        self.native_destroyed = false;
        self.pending_failure = None;
        self.starts_allowed = !self.quit;
        self.reopen = false;
        self.warning = None;
        self.status_document = None;
        // Old acceptance cannot cover a newly visible editor, even if Quit raced
        // Show. Ask the native issuer for a new request and document-loss decision.
        if self.quit {
            return Ok(vec![Effect::RequestCloseForShownReplacement {
                tag,
                generation: self.generation,
            }]);
        }
        Ok(Vec::new())
    }

    fn abort_replacement(&mut self) -> Vec<Effect> {
        let Some(replacement) = &mut self.replacement else {
            return Vec::new();
        };
        if replacement.destroy_requested || replacement.stage == ReplacementStage::Uncertain {
            return Vec::new();
        }
        replacement.stage = ReplacementStage::Destroying;
        replacement.destroy_requested = true;
        vec![Effect::DestroyReplacement {
            tag: replacement.tag.clone(),
        }]
    }

    pub(crate) fn hold_service_retirement(&mut self) {
        self.service_retirement_pending = true;
    }

    pub(crate) fn complete_service_retirement(&mut self) -> Result<Vec<Effect>> {
        self.service_retirement_pending = false;
        if self.owner.is_some()
            && self.phase != Phase::Exiting
            && self
                .close
                .as_ref()
                .is_some_and(|record| record.outcome == CloseOutcome::Accepted)
        {
            return self.advance_finalization();
        }
        Ok(Vec::new())
    }

    fn advance_finalization(&mut self) -> Result<Vec<Effect>> {
        if self.service_retirement_pending {
            return Ok(Vec::new());
        }
        let record = self.close.as_mut().ok_or(ProtocolError::Unavailable)?;
        if record.host != Barrier::Complete || record.drain != Barrier::Complete {
            return Ok(Vec::new());
        }
        if record.destroyed {
            self.owner = None;
            self.starts_allowed = false;
            self.warning = None;
            self.status_document = None;
            return self.after_release();
        }
        if record.destroy == Barrier::NotRequested {
            record.destroy = Barrier::Pending;
            self.phase = Phase::Finalizing;
            return Ok(vec![Effect::Destroy {
                tag: record.tag.clone(),
            }]);
        }
        Ok(Vec::new())
    }

    fn after_release(&mut self) -> Result<Vec<Effect>> {
        if self.quit {
            return self.issue_exit(false);
        }
        self.phase = Phase::Idle;
        if self.reopen {
            if !self.replacement_ready {
                self.replacement_ready = true;
                return Ok(vec![Effect::ReplacementReady {
                    predecessor: self
                        .close
                        .as_ref()
                        .ok_or(ProtocolError::Unavailable)?
                        .tag
                        .clone(),
                }]);
            }
            return Ok(Vec::new());
        }
        if self.platform == Platform::MacOs {
            return Ok(vec![Effect::EnterIdle {
                tag: self
                    .close
                    .as_ref()
                    .ok_or(ProtocolError::Unavailable)?
                    .tag
                    .clone(),
            }]);
        }
        self.issue_exit(false)
    }

    fn fail(&mut self, failure: Failure) -> Vec<Effect> {
        self.pending_failure = Some(failure);
        if let Some(record) = &mut self.close {
            record.failure = Some(failure);
            if record.outcome == CloseOutcome::Accepted {
                self.phase = Phase::CleanupFailed;
            }
        }
        self.show_status()
    }

    fn show_status(&mut self) -> Vec<Effect> {
        let Some(record) = &mut self.close else {
            return match (&self.owner, self.pending_failure) {
                (Some(owner), Some(failure)) => vec![Effect::ShowUnavailable {
                    owner: owner.clone(),
                    generation: self.generation,
                    failure,
                }],
                _ => Vec::new(),
            };
        };
        if record.status_requested {
            return Vec::new();
        }
        record.status_requested = true;
        vec![Effect::ShowStatus {
            tag: record.tag.clone(),
        }]
    }

    // Registration is a native-only call for the independent, plugin-free status
    // document. Merely knowing this ID through JSON does not confer this role.
    pub(crate) fn register_status(&mut self, document: DocumentId) -> Result<()> {
        let record = self.close.as_ref().ok_or(ProtocolError::Unavailable)?;
        if !record.status_requested || self.phase == Phase::Exiting {
            return Err(ProtocolError::Unavailable);
        }
        if document == record.tag.owner.document {
            return Err(ProtocolError::InvalidInput);
        }
        if let Some(current) = &self.status_document {
            if current != &document {
                return Err(ProtocolError::Busy);
            }
        }
        self.status_document = Some(document);
        Ok(())
    }

    pub(crate) fn shutdown_status(&self, caller: &DocumentId) -> Result<CloseStatus> {
        if self.status_document.as_ref() != Some(caller) {
            return Err(ProtocolError::Unavailable);
        }
        let record = self.close.as_ref().ok_or(ProtocolError::Unavailable)?;
        self.close_status(&record.tag.owner, &record.tag.request)
    }

    fn check_status(&self, caller: &DocumentId, tag: &CloseTag) -> Result<()> {
        let record = self.close.as_ref().ok_or(ProtocolError::Unavailable)?;
        if &record.tag != tag || record.outcome != CloseOutcome::Accepted {
            return Err(ProtocolError::Stale);
        }
        if self.owner.as_ref().is_some_and(|owner| owner != &tag.owner) {
            return Err(ProtocolError::Stale);
        }
        if self
            .replacement
            .as_ref()
            .is_some_and(|replacement| replacement.may_have_writing)
        {
            return Err(ProtocolError::Unavailable);
        }
        if self.status_document.as_ref() != Some(caller) || self.phase == Phase::Exiting {
            return Err(ProtocolError::Unavailable);
        }
        Ok(())
    }

    pub(crate) fn prepare_force(
        &mut self,
        caller: &DocumentId,
        tag: &CloseTag,
        token: ForceToken,
    ) -> Result<ForceWarning> {
        self.check_status(caller, tag)?;
        if self.owner.is_none() && self.replacement.is_none() {
            return Err(ProtocolError::Unavailable);
        }
        let version = self.warning_version.next()?;
        let expires_at_ms = self
            .clock
            .now_ms()
            .checked_add(FORCE_MS)
            .ok_or(ProtocolError::LimitExceeded)?;
        let warning = ForceWarning {
            tag: tag.clone(),
            status_document: caller.clone(),
            token,
            version,
            expires_at_ms,
            unfinished_cleanup: true,
        };
        self.warning_version = version;
        self.warning = Some(warning.clone());
        Ok(warning)
    }

    pub(crate) fn keep_waiting(&mut self, caller: &DocumentId, tag: &CloseTag) -> Result<()> {
        self.check_status(caller, tag)?;
        self.warning = None;
        Ok(())
    }

    pub(crate) fn cancel_force(&mut self, caller: &DocumentId, tag: &CloseTag) -> Result<()> {
        self.keep_waiting(caller, tag)
    }

    pub(crate) fn confirm_force(
        &mut self,
        caller: &DocumentId,
        warning: &ForceWarning,
    ) -> Result<Vec<Effect>> {
        self.check_status(caller, &warning.tag)?;
        let live = self.warning.as_ref().ok_or(ProtocolError::Stale)?;
        if live != warning || &live.status_document != caller {
            return Err(ProtocolError::Stale);
        }
        if self.clock.now_ms() >= live.expires_at_ms {
            self.warning = None;
            return Err(ProtocolError::Expired);
        }
        self.warning = None;
        self.quit = true;
        self.reopen = false;
        self.issue_exit(true)
    }

    fn issue_exit(&mut self, unfinished_cleanup: bool) -> Result<Vec<Effect>> {
        if self.exit_permit.is_some() || self.phase == Phase::Exiting {
            return Ok(Vec::new());
        }
        let tag = self
            .close
            .as_ref()
            .ok_or(ProtocolError::Unavailable)?
            .tag
            .clone();
        let permit = ExitPermit {
            tag,
            unfinished_cleanup,
        };
        self.unfinished_termination = unfinished_cleanup;
        self.starts_allowed = false;
        self.phase = Phase::Exiting;
        self.exit_permit = Some(permit.clone());
        Ok(vec![Effect::Exit { permit }])
    }

    // A native programmatic-exit callback consumes this one-shot permit instead
    // of treating it as fresh Quit. False means the callback must veto normally.
    pub(crate) fn consume_exit_permit(&mut self, permit: &ExitPermit) -> bool {
        if self.exit_permit.as_ref() != Some(permit) {
            return false;
        }
        self.exit_permit = None;
        true
    }

    fn check_owner(&self, owner: &Owner) -> Result<()> {
        if self.owner.as_ref() != Some(owner) {
            return Err(ProtocolError::Stale);
        }
        Ok(())
    }

    fn check_close(&self, tag: &CloseTag) -> Result<()> {
        let record = self.close.as_ref().ok_or(ProtocolError::Stale)?;
        if &record.tag != tag || self.owner.as_ref() != Some(&tag.owner) {
            return Err(ProtocolError::Stale);
        }
        Ok(())
    }

    fn check_accepted(&self, tag: &CloseTag) -> Result<()> {
        self.check_close(tag)?;
        if self.close.as_ref().unwrap().outcome != CloseOutcome::Accepted
            || self.phase == Phase::Exiting
        {
            return Err(ProtocolError::Stale);
        }
        Ok(())
    }

    fn check_replacement(&self, tag: &ReplacementTag, stage: ReplacementStage) -> Result<()> {
        let replacement = self.replacement.as_ref().ok_or(ProtocolError::Stale)?;
        if &replacement.tag != tag || replacement.stage != stage {
            return Err(ProtocolError::Stale);
        }
        Ok(())
    }

    fn finish_barrier(barrier: &mut Barrier, success: bool) -> Result<()> {
        let result = if success {
            Barrier::Complete
        } else {
            Barrier::Failed
        };
        if *barrier == result {
            return Ok(());
        }
        if *barrier != Barrier::Pending {
            return Err(ProtocolError::Stale);
        }
        *barrier = result;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
