//! Native-only scripts and staged replacement adaptation. No script has a wire operation.
use super::*;
use crate::lifecycle_fixture::replacement::{self, CloseBinding, RegistrationDetail, ReplayDetail};

pub(super) struct Retired {
    pub owner: Owner,
    pub tag: CloseTag,
    pub window: Option<WebviewWindow>,
    pub sink: Option<Channel<String>>,
    pub evidence: Vec<String>,
}
pub(super) struct RetiredStatus {
    pub document: String,
    pub tag: CloseTag,
    pub window: WebviewWindow,
    pub _sink: Channel<String>,
    pub evidence: Vec<String>,
}
#[derive(Default)]
pub(super) struct State {
    pub barrier: Option<(GateKind, CloseTag)>,
    pub coalesced: bool,
    pub released: bool,
    pub tag: Option<ReplacementTag>,
    pub window: Option<WebviewWindow>,
    pub sink: Option<Channel<String>>,
    pub page_ready: bool,
    pub admit_pending: bool,
    pub shown: bool,
    pub started: bool,
    pub readonly: bool,
    pub retained: Option<Retired>,
    pub retired_status: Option<RetiredStatus>,
    pub permit: Option<ExitPermit>,
    pub graceful_pending: bool,
    pub negative_destroy_requested: bool,
    pub negative_destroy_returned: bool,
    pub negative_destroyed: Option<String>,
}
#[derive(Debug, PartialEq, Eq)]
enum StatusFinalization {
    WaitForReady,
    RequestDestruction,
    AwaitDestroyed,
    Complete,
}
impl State {
    fn status_finalization(
        &mut self,
        live: bool,
        ready: bool,
        destroy_requested: bool,
    ) -> StatusFinalization {
        self.graceful_pending = live && !ready;
        if !live {
            StatusFinalization::Complete
        } else if !ready {
            StatusFinalization::WaitForReady
        } else if destroy_requested {
            StatusFinalization::AwaitDestroyed
        } else {
            StatusFinalization::RequestDestruction
        }
    }
}
impl Driver {
    pub(super) fn register_workspace(
        &self,
        owner: &Owner,
        predecessor: Option<&CloseTag>,
    ) -> Result<(), String> {
        if !replacement::selected(&self.variant) {
            return Ok(());
        }
        let detail = serde_json::to_string(&RegistrationDetail::new(owner, predecessor))
            .map_err(|_| "registration encoding failed")?;
        self.bridge.evidence.lock().unwrap().trace(
            "native-observation",
            "workspace-registered",
            &id(&owner.document),
            None,
            0,
            &detail,
        )?;
        Ok(())
    }
    pub(super) fn sync_workspace_binding(&self) {
        let mut registrations = self.bridge.registrations.lock().unwrap();
        if let Some(registration) = registrations
            .values_mut()
            .find(|registration| registration.document == id(&self.owner.document))
        {
            registration.binding.generation = self.generation;
            registration.binding.attempt = self.tag.as_ref().map(|tag| id(&tag.attempt));
        }
    }
    pub(super) fn record_close_binding(&self, tag: &CloseTag) -> Result<(), String> {
        if replacement::selected(&self.variant) {
            self.note(
                "native-observation",
                "workspace-close-bound",
                &serde_json::to_string(&CloseBinding::from_tag(tag))
                    .map_err(|_| "binding encoding failed")?,
            )?;
        }
        Ok(())
    }
    pub(super) fn recheck_request(
        &self,
        binding: &Binding,
        request: &Request,
    ) -> Result<(), String> {
        let registrations = self.bridge.registrations.lock().unwrap();
        let registration = registrations
            .get(&binding.label)
            .ok_or("queued caller registration missing")?;
        if registration.revoked
            || registration.destroyed
            || !registration.attached
            || registration.binding.owner != binding.owner
            || registration.binding.document != request.document
            || registration.binding.role != binding.role
            || registration.binding.bootstrap != binding.bootstrap
        {
            return Err("queued caller revoked or foreign".into());
        }
        if binding.role == Role::Workspace {
            let reserved = self
                .replacement
                .tag
                .as_ref()
                .is_some_and(|tag| tag.owner == binding.owner)
                && !self.replacement.started;
            if reserved {
                if !matches!(
                    request.operation,
                    Operation::Attach {} | Operation::ReplacementReady {}
                ) || request.generation != "0"
                    || request.attempt.is_some()
                {
                    return Err("reserved replacement cannot start workspace actions".into());
                }
            } else if binding.owner != self.owner || request.document != id(&self.owner.document) {
                return Err("retired workspace request".into());
            }
        } else if self.status_document.as_ref() != Some(&request.document)
            || self.replacement.readonly
        {
            return Err("status controls revoked without retargeting".into());
        }
        Ok(())
    }
    fn replacement_note(&self, kind: &str, candidate: bool) -> Result<String, String> {
        let (_, origin, detail) = replacement::RECORDS
            .iter()
            .find(|(record, _, _)| *record == kind)
            .ok_or("unknown replacement record")?;
        let (document, attempt, generation) = if candidate {
            let tag = self.replacement.tag.as_ref().ok_or("candidate missing")?;
            (id(&tag.owner.document), None, 0)
        } else {
            (
                id(&self.owner.document),
                self.tag.as_ref().map(|tag| id(&tag.attempt)),
                self.generation,
            )
        };
        self.bridge
            .evidence
            .lock()
            .unwrap()
            .trace(origin, kind, &document, attempt, generation, detail)
    }
    fn replacement_gate(&self, kind: &str, name: &str, candidate: bool) -> Result<(), String> {
        let (document, attempt, generation) = if candidate {
            (
                id(&self
                    .replacement
                    .tag
                    .as_ref()
                    .ok_or("candidate missing")?
                    .owner
                    .document),
                None,
                0,
            )
        } else {
            (
                id(&self.owner.document),
                self.tag.as_ref().map(|tag| id(&tag.attempt)),
                self.generation,
            )
        };
        self.bridge.evidence.lock().unwrap().trace(
            "fixture-failpoint",
            kind,
            &document,
            attempt,
            generation,
            name,
        )?;
        Ok(())
    }
    pub(super) fn replacement_frontend_gate(&self) -> bool {
        replacement::selected(&self.variant)
            && self.variant != "l08-reopen-native"
            && !self.replacement.released
            && self.replacement.barrier.is_none()
    }
    pub(super) fn replacement_native_gate(&self) -> bool {
        self.variant == "l08-reopen-native"
            && !self.replacement.released
            && self.replacement.barrier.is_none()
    }
    pub(super) fn hold_replacement_barrier(
        &mut self,
        kind: GateKind,
        tag: CloseTag,
    ) -> Result<(), String> {
        if self.replacement.barrier.is_some()
            || self.replacement.released
            || self.tag.as_ref() != Some(&tag)
        {
            return Err("replacement barrier reused or foreign".into());
        }
        self.replacement_gate(
            "replacement-gate-held",
            if kind == GateKind::Frontend {
                "predecessor-frontend"
            } else {
                "predecessor-native"
            },
            false,
        )?;
        self.replacement.barrier = Some((kind, tag));
        let mut status_requests = 0;
        for _ in 0..3 {
            self.replacement_note("fixture-reopen-injected", false)?;
            let effects = protocol(self.model.native_reopen())?;
            status_requests += effects
                .iter()
                .filter(|effect| matches!(effect, Effect::ShowStatus { .. }))
                .count();
            if effects
                .iter()
                .any(|effect| !matches!(effect, Effect::ShowStatus { .. }))
            {
                return Err("held Reopen advanced replacement".into());
            }
            self.effects(effects)?;
        }
        let (kind, tag) = self.replacement.barrier.as_ref().unwrap();
        let status = protocol(self.model.close_status(&tag.owner, &tag.request))?;
        if status_requests != 1
            || !status.reopen
            || !held_barrier(
                *kind,
                &status,
                self.model.owner() == Some(&tag.owner),
                self.destroy_request.is_some(),
                self.actual_destroyed.is_some(),
            )
            || self.model.replacement().is_some()
        {
            return Err("Reopen did not coalesce behind held barrier".into());
        }
        self.replacement_note("reopen-coalesced", false)?;
        self.replacement.coalesced = true;
        Ok(())
    }
    pub(super) fn replacement_request(
        &mut self,
        role: Role,
        request: &Request,
        events: &Channel<String>,
    ) -> Result<Option<&'static str>, String> {
        if role != Role::Workspace
            || self.replacement.started
            || !self
                .replacement
                .tag
                .as_ref()
                .is_some_and(|tag| request.document == id(&tag.owner.document))
        {
            return Ok(None);
        }
        if request.generation != "0" || request.attempt.is_some() {
            return Err("replacement bootstrap tuple mismatch".into());
        }
        match request.operation {
            Operation::Attach {} => {
                if self.replacement.sink.is_some() {
                    return Err("replacement attachment repeated".into());
                }
                self.replacement.sink = Some(events.clone());
                Ok(Some("replacement-attached"))
            }
            Operation::ReplacementReady {} => {
                if self.replacement.sink.is_none() || self.replacement.page_ready {
                    return Err("replacement readiness missing sink or repeated".into());
                }
                self.replacement.page_ready = true;
                self.replacement_note("replacement-ready-observed", true)?;
                // Admission runs on a later driver turn, never while waiting for this reply.
                Ok(Some("replacement-ready"))
            }
            _ => Err("replacement bootstrap forbids starts".into()),
        }
    }
    fn check_candidate(&self, tag: &ReplacementTag, stage: ReplacementStage) -> Result<(), String> {
        if self.replacement.tag.as_ref() != Some(tag)
            || self.model.replacement() != Some((tag, stage))
        {
            return Err("replacement effect stage/tag no longer current".into());
        }
        Ok(())
    }
    pub(super) fn replacement_effect(&mut self, effect: Effect) -> Result<(), String> {
        if !replacement::selected(&self.variant) {
            return Err("replacement outside selected slice".into());
        }
        match effect {
            Effect::ReplacementReady { predecessor } => {
                if self.tag.as_ref() != Some(&predecessor)
                    || self.actual_destroyed.is_none()
                    || self.model.owner().is_some()
                    || !self.replacement.released
                {
                    return Err("replacement before predecessor release".into());
                }
                self.validate_current_cleanup()?;
                self.make_status_readonly()?;
                if self.variant == "l09-before-create" {
                    self.replacement_gate(
                        "replacement-gate-held",
                        "before-replacement-registration",
                        false,
                    )?;
                    self.replacement_note("fixture-quit-injected", false)?;
                    let effects = protocol(self.model.native_quit(None))?;
                    self.replacement_gate(
                        "replacement-gate-released",
                        "before-replacement-registration",
                        false,
                    )?;
                    self.effects(effects)?;
                } else {
                    let owner = fresh_owner();
                    let effects = protocol(self.model.register_replacement(owner.clone()))?;
                    self.register_workspace(&owner, Some(&predecessor))?;
                    self.effects(effects)?;
                }
            }
            Effect::CreateReplacement { tag } => {
                if self.replacement.tag.is_some()
                    || self.model.replacement() != Some((&tag, ReplacementStage::Creating))
                {
                    return Err("duplicate or stale creation".into());
                }
                self.replacement.tag = Some(tag.clone());
                let app = self.app.as_ref().ok_or("app missing")?;
                let window = native::create(
                    &self.bridge,
                    app,
                    &self.variant,
                    Binding::new(
                        Role::Workspace,
                        id(&tag.owner.document),
                        tag.owner.clone(),
                        0,
                        None,
                        "replacement-workspace",
                    ),
                )?;
                self.replacement.window = Some(window);
                self.check_candidate(&tag, ReplacementStage::Creating)?;
                self.replacement_note("replacement-build-returned-hidden", true)?;
                if replacement::incomplete(&self.variant) {
                    self.replacement_gate(
                        "replacement-gate-held",
                        "replacement-creation-delivery",
                        true,
                    )?;
                    self.replacement_note("creation-delivery-withheld", true)?;
                    self.check_uncertain(ReplacementStage::Creating)?;
                    if self.variant == "l07-completion-loss" {
                        self.bridge.evidence.lock().unwrap().trace(
                            "fixture-failpoint",
                            "fixture-reopen-injected",
                            &id(&tag.predecessor.owner.document),
                            Some(id(&tag.predecessor.attempt)),
                            tag.predecessor.generation.get(),
                            replacement::EXTRA_REOPEN,
                        )?;
                        let effects = protocol(self.model.native_reopen())?;
                        if !effects.is_empty() {
                            return Err("withheld creation Reopen produced effects".into());
                        }
                        self.check_uncertain(ReplacementStage::Creating)?;
                        self.replacement_note("replacement-ownership-retained", true)?;
                    } else {
                        self.replacement.negative_destroy_requested = true;
                        self.candidate_trace(
                            "native-observation",
                            "destroy-requested",
                            "request only; completion is not destruction",
                        )?;
                        self.replacement
                            .window
                            .as_ref()
                            .unwrap()
                            .destroy()
                            .map_err(|_| "candidate destroy request failed")?;
                        self.candidate_trace(
                            "native-observation",
                            "destroy-request-returned",
                            super::super::assertions::DESTROY_REQUEST_SUCCEEDED,
                        )?;
                        self.replacement.negative_destroy_returned = true;
                    }
                } else {
                    let effects = protocol(self.model.complete(Completion::Created {
                        tag,
                        result: CreationResult::Created,
                    }))?;
                    self.replacement_note("replacement-created-delivered", true)?;
                    self.effects(effects)?;
                }
            }
            Effect::AdmitReplacement { tag } => {
                self.check_candidate(&tag, ReplacementStage::Admitting)?;
                self.replacement.admit_pending = true;
            }
            Effect::ShowReplacement { tag } => {
                self.check_candidate(&tag, ReplacementStage::Showing)?;
                if !self.replacement.page_ready || self.replacement.sink.is_none() {
                    return Err("Show before ready".into());
                }
                self.replacement_note("replacement-show-requested", true)?;
                let window = self
                    .replacement
                    .window
                    .as_ref()
                    .ok_or("candidate window missing")?;
                window.show().map_err(|_| "replacement Show uncertain")?;
                if !window
                    .is_visible()
                    .map_err(|_| "replacement visibility uncertain")?
                {
                    return Err("replacement Show not visible".into());
                }
                self.replacement_note("replacement-visible", true)?;
                {
                    let registrations = self.bridge.registrations.lock().unwrap();
                    let registration = registrations
                        .get(&format!("lifecycle-workspace-{}", id(&tag.owner.document)))
                        .ok_or("candidate registration missing")?;
                    if registration.destroyed || registration.revoked {
                        return Err("candidate lost during Show; ownership retained".into());
                    }
                }
                self.check_candidate(&tag, ReplacementStage::Showing)?;
                let effects = protocol(self.model.complete(Completion::Shown {
                    tag: tag.clone(),
                    success: true,
                }))?;
                if !effects.is_empty()
                    || self.model.owner() != Some(&tag.owner)
                    || self.model.phase() != Phase::Open
                    || !self.model.starts_allowed()
                    || self.model.replacement().is_some()
                {
                    return Err("shown ownership transfer failed".into());
                }
                self.replacement_note("replacement-shown-delivered", true)?;
                self.replacement.shown = true;
                if self.variant == "l06-old-incarnation-replay" {
                    self.replay_predecessor(&tag)?;
                }
                self.retire_status()?;
            }
            _ => return Err("unapproved replacement effect".into()),
        }
        Ok(())
    }
    fn candidate_trace(
        &self,
        origin: &'static str,
        kind: &str,
        detail: &str,
    ) -> Result<String, String> {
        self.bridge.evidence.lock().unwrap().trace(
            origin,
            kind,
            &id(&self
                .replacement
                .tag
                .as_ref()
                .ok_or("candidate missing")?
                .owner
                .document),
            None,
            0,
            detail,
        )
    }
    fn check_uncertain(&self, stage: ReplacementStage) -> Result<(), String> {
        let tag = self.replacement.tag.as_ref().ok_or("candidate missing")?;
        self.check_candidate(tag, stage)?;
        let registrations = self.bridge.registrations.lock().unwrap();
        let registration = registrations
            .get(&format!("lifecycle-workspace-{}", id(&tag.owner.document)))
            .ok_or("candidate registration missing")?;
        if self.model.owner().is_some()
            || self.model.starts_allowed()
            || self.replacement.window.is_none()
            || registration.binding.owner != tag.owner
            || self.replacement.shown
            || self.replacement.started
            || self.replacement.admit_pending
        {
            return Err("uncertain ownership not retained".into());
        }
        if self.variant == "l07-completion-loss" && (registration.destroyed || registration.revoked)
        {
            return Err("withheld candidate lost its native registration".into());
        }
        drop(registrations);
        if self.variant == "l07-completion-loss"
            && self
                .replacement
                .window
                .as_ref()
                .unwrap()
                .is_visible()
                .map_err(|_| "withheld candidate visibility uncertain")?
        {
            return Err("withheld candidate became visible".into());
        }
        Ok(())
    }
    fn make_status_readonly(&mut self) -> Result<(), String> {
        if self.replacement.readonly || !self.status_ready {
            return Err("predecessor status not ready or already readonly".into());
        }
        self.replacement.readonly = true;
        let document = self
            .status_document
            .as_ref()
            .ok_or("predecessor status missing")?;
        {
            let mut registrations = self.bridge.registrations.lock().unwrap();
            registrations
                .get_mut(&format!("lifecycle-status-{document}"))
                .ok_or("status registration missing")?
                .revoked = true;
        }
        let (_, origin, detail) = replacement::RECORDS
            .iter()
            .find(|(kind, _, _)| *kind == "status-readonly")
            .unwrap();
        self.bridge
            .note(origin, "status-readonly", document, detail)?;
        self.emit(Role::Status, "replacement-status")
    }
    fn retire_status(&mut self) -> Result<(), String> {
        if self.status_destroy_requested {
            return Err("status retirement repeated".into());
        }
        self.status_destroy_requested = true;
        let document = self.status_document.as_ref().ok_or("status missing")?;
        self.bridge.note(
            "native-observation",
            "status-destroy-requested",
            document,
            "workspace released; await separate status Destroyed callback",
        )?;
        self.status
            .as_ref()
            .ok_or("status handle missing")?
            .destroy()
            .map_err(|_| "status destruction request failed")?;
        self.bridge.note(
            "native-observation",
            "status-destroy-request-returned",
            document,
            "request result only; not actual status destruction",
        )?;
        Ok(())
    }
    pub(super) fn replacement_exit(&mut self, permit: ExitPermit) -> Result<(), String> {
        if self.replacement.tag.is_some()
            || self.replacement.permit.is_some()
            || self.model.owner().is_some()
            || permit.unfinished_cleanup
            || self.tag.as_ref() != Some(&permit.tag)
        {
            return Err("pre-create Quit exit binding invalid".into());
        }
        self.replacement_note("model-exit-permit-issued", false)?;
        self.replacement.permit = Some(permit);
        self.retire_status()
    }
    pub(super) fn replacement_destroyed(
        &mut self,
        binding: &Binding,
        ordinal: &str,
    ) -> Result<bool, String> {
        if !replacement::selected(&self.variant) {
            return Ok(false);
        }
        if binding.role == Role::Workspace
            && self
                .replacement
                .tag
                .as_ref()
                .is_some_and(|tag| tag.owner == binding.owner)
            && !self.replacement.started
        {
            if self.variant != "l07-destroy-during-create"
                || !self.replacement.negative_destroy_requested
                || !self.replacement.negative_destroy_returned
                || self.replacement.negative_destroyed.is_some()
            {
                return Err("unexpected candidate destruction".into());
            }
            self.check_uncertain(ReplacementStage::Creating)?;
            self.replacement.negative_destroyed = Some(ordinal.into());
            let effects = protocol(self.model.native_evidence(NativeEvidence::Destroyed {
                owner: binding.owner.clone(),
            }))?;
            // The shared model may repeat its already-issued status obligation; it must not admit or clean up the candidate.
            if !effects.is_empty() {
                return Err("unexpected effect after controlled creation destruction".into());
            }
            self.check_uncertain(ReplacementStage::Uncertain)?;
            self.replacement_note("replacement-ownership-retained", true)?;
            return Ok(true);
        }
        if binding.role == Role::Status
            && self.status_document.as_ref() == Some(&binding.document)
            && self.replacement.readonly
        {
            if !self.status_destroy_requested || self.status_destroyed {
                return Err("unrequested or duplicate predecessor status destruction".into());
            }
            self.status_destroyed = true;
            if let Some(permit) = self.replacement.permit.take() {
                if !self.model.consume_exit_permit(&permit) {
                    return Err("exact Quit permit refused".into());
                }
                self.replacement_note("model-exit-permit-consumed", false)?;
                self.replacement_graceful()?;
            } else if self.replacement.shown {
                self.start_replacement()?;
            } else {
                return Err("status destroyed before shown replacement".into());
            }
            return Ok(true);
        }
        Ok(false)
    }
    fn replay_predecessor(&mut self, tag: &ReplacementTag) -> Result<(), String> {
        let ordinal = self
            .actual_destroyed
            .as_ref()
            .ok_or("predecessor callback missing")?;
        let detail = serde_json::to_string(&ReplayDetail {
            source_sequence: ordinal.clone(),
        })
        .unwrap();
        self.note("fixture-failpoint", "old-destruction-replayed", &detail)?;
        let before_owner = self.model.owner().cloned();
        let before_phase = self.model.phase();
        let before_starts = self.model.starts_allowed();
        let before_visible = self
            .replacement
            .window
            .as_ref()
            .ok_or("candidate missing")?
            .is_visible()
            .map_err(|_| "candidate visibility unavailable")?;
        let result = self.model.native_evidence(NativeEvidence::Destroyed {
            owner: tag.predecessor.owner.clone(),
        });
        if result != Err(crate::plugin_management::ProtocolError::Stale)
            || before_owner.as_ref() != Some(&tag.owner)
            || self.model.owner() != before_owner.as_ref()
            || before_phase != Phase::Open
            || self.model.phase() != before_phase
            || !before_starts
            || self.model.starts_allowed() != before_starts
            || self.model.replacement().is_some()
            || !before_visible
            || !self
                .replacement
                .window
                .as_ref()
                .unwrap()
                .is_visible()
                .map_err(|_| "candidate visibility unavailable")?
        {
            return Err("replay changed current visible workspace".into());
        }
        self.replacement_note("old-destruction-rejected", true)?;
        Ok(())
    }
    fn start_replacement(&mut self) -> Result<(), String> {
        let tag = self.replacement.tag.clone().ok_or("candidate missing")?;
        if self.replacement.started
            || !self.replacement.shown
            || !self.status_destroyed
            || self.model.owner() != Some(&tag.owner)
            || self.model.phase() != Phase::Open
            || !self.model.starts_allowed()
            || self.model.replacement().is_some()
        {
            return Err("replacement starts before exact ownership and status retirement".into());
        }
        self.replacement_note("replacement-start-granted", true)?;
        let sink = self
            .replacement
            .sink
            .as_ref()
            .ok_or("replacement sink missing")?;
        sink.send(
            serde_json::to_string(&Event {
                kind: "replacement-start".into(),
                document: id(&tag.owner.document),
                attempt: None,
                generation: "0".into(),
            })
            .unwrap(),
        )
        .map_err(|_| "replacement start delivery failed")?;
        let evidence = self.current_cleanup_evidence()?;
        self.replacement.retained = Some(Retired {
            owner: self.owner.clone(),
            tag: self.tag.clone().ok_or("predecessor tag missing")?,
            window: self.workspace.take(),
            sink: self.workspace_sink.take(),
            evidence,
        });
        self.owner = tag.owner;
        self.workspace = self.replacement.window.clone();
        self.workspace_sink = self.replacement.sink.clone();
        self.tag = None;
        self.generation = 0;
        self.ready = false;
        self.hash = None;
        self.hash_ordinal = None;
        self.hidden = None;
        self.consumer = None;
        self.provider = None;
        self.drain = None;
        self.native_started = None;
        self.native_joined = None;
        self.destroy_requested = None;
        self.destroy_request = None;
        self.destroyed_delivered = None;
        self.actual_destroyed = None;
        self.accepted = None;
        self.accepted_ordinal = None;
        self.progress = HiddenProgress::default();
        let status_document = self
            .status_document
            .take()
            .ok_or("retired status identity missing")?;
        let status_evidence = self
            .bridge
            .evidence
            .lock()
            .unwrap()
            .report
            .trace
            .iter()
            .filter(|entry| entry.document == status_document)
            .map(|entry| entry.sequence.clone())
            .collect();
        self.replacement.retired_status = Some(RetiredStatus {
            document: status_document,
            tag: tag.predecessor,
            window: self.status.take().ok_or("retired status handle missing")?,
            _sink: self
                .status_sink
                .take()
                .ok_or("retired status sink missing")?,
            evidence: status_evidence,
        });
        self.status_ready = false;
        self.status_destroy_requested = false;
        self.status_destroyed = false;
        self.status_request = None;
        self.replacement.started = true;
        self.replacement.readonly = false;
        Ok(())
    }
    fn current_cleanup_evidence(&self) -> Result<Vec<String>, String> {
        [
            self.hidden.clone(),
            self.consumer.clone(),
            self.provider.clone(),
            self.drain.clone(),
            self.destroy_requested.clone(),
            self.destroy_request.clone(),
            self.actual_destroyed.clone(),
        ]
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or("missing lifetime cleanup proof".into())
    }
    fn validate_current_cleanup(&self) -> Result<(), String> {
        let ordinals = self.current_cleanup_evidence()?;
        let recorder = self.bridge.evidence.lock().unwrap();
        let entries: Option<Vec<_>> = ordinals
            .iter()
            .map(|ordinal| {
                recorder
                    .report
                    .trace
                    .iter()
                    .find(|entry| &entry.sequence == ordinal)
            })
            .collect();
        super::super::assertions::validate(
            &self.variant,
            "separate-graceful-barriers",
            &entries.ok_or("missing lifetime evidence")?,
        )
    }
    pub(super) fn replacement_tick(&mut self) -> Result<(), String> {
        if !replacement::selected(&self.variant) {
            return Ok(());
        }
        self.resume_replacement_graceful()?;
        if self.finished {
            return Ok(());
        }
        if self.replacement.barrier.is_some() && self.replacement.coalesced && self.status_ready {
            let (kind, tag) = self.replacement.barrier.take().unwrap();
            let status = protocol(self.model.close_status(&tag.owner, &tag.request))?;
            if !status.reopen
                || !held_barrier(
                    kind,
                    &status,
                    self.model.owner() == Some(&tag.owner),
                    self.destroy_request.is_some(),
                    self.actual_destroyed.is_some(),
                )
            {
                return Err("replacement gate lost owner before release".into());
            }
            self.replacement_gate(
                "replacement-gate-released",
                if kind == GateKind::Frontend {
                    "predecessor-frontend"
                } else {
                    "predecessor-native"
                },
                false,
            )?;
            self.replacement.released = true;
            if kind == GateKind::Frontend {
                let effects = protocol(
                    self.model
                        .complete(Completion::HostCleanup { tag, success: true }),
                )?;
                self.effects(effects)?;
            } else {
                self.native_done(tag)?;
            }
        }
        if self.replacement.admit_pending && self.replacement.page_ready {
            let tag = self.replacement.tag.clone().ok_or("candidate missing")?;
            self.check_candidate(&tag, ReplacementStage::Admitting)?;
            let registrations = self.bridge.registrations.lock().unwrap();
            let registration = registrations
                .get(&format!("lifecycle-workspace-{}", id(&tag.owner.document)))
                .ok_or("candidate registration missing")?;
            if !registration.attached
                || registration.revoked
                || registration.destroyed
                || self.replacement.sink.is_none()
            {
                return Err("admission caller unavailable".into());
            }
            drop(registrations);
            if self
                .replacement
                .window
                .as_ref()
                .ok_or("candidate window missing")?
                .is_visible()
                .map_err(|_| "candidate visibility unavailable")?
            {
                return Err("admission requires hidden native window".into());
            }
            self.replacement.admit_pending = false;
            let effects = protocol(
                self.model
                    .complete(Completion::Admitted { tag, success: true }),
            )?;
            self.replacement_note("replacement-admitted", true)?;
            self.effects(effects)?;
        }
        if replacement::incomplete(&self.variant)
            && self.replacement.tag.is_some()
            && (self.variant == "l07-completion-loss"
                || self.replacement.negative_destroyed.is_some())
        {
            self.check_uncertain(if self.variant == "l07-completion-loss" {
                ReplacementStage::Creating
            } else {
                ReplacementStage::Uncertain
            })?;
            self.complete_replacement_report("expected-incomplete", 2)?;
        }
        Ok(())
    }
    pub(super) fn replacement_graceful(&mut self) -> Result<(), String> {
        if self.model.owner().is_some() || self.model.replacement().is_some() {
            return Err("graceful termination retains owner".into());
        }
        if let Some(retired_status) = &self.replacement.retired_status {
            let registrations = self.bridge.registrations.lock().unwrap();
            let registration = registrations
                .get(retired_status.window.label())
                .ok_or("retired status registration missing")?;
            if registration.document != retired_status.document
                || registration.binding.owner != retired_status.tag.owner
                || !registration.destroyed
                || !registration.revoked
                || retired_status.evidence.is_empty()
            {
                return Err("retired status evidence was not preserved".into());
            }
        }
        self.validate_current_cleanup()?;
        let live_status = self.status.is_some() && !self.status_destroyed;
        match self.replacement.status_finalization(
            live_status,
            self.status_ready,
            self.status_destroy_requested,
        ) {
            StatusFinalization::WaitForReady | StatusFinalization::AwaitDestroyed => Ok(()),
            StatusFinalization::RequestDestruction => self.retire_status(),
            StatusFinalization::Complete => self.complete_replacement_report("graceful", 0),
        }
    }
    pub(super) fn resume_replacement_graceful(&mut self) -> Result<(), String> {
        if self.replacement.graceful_pending && self.status_ready {
            self.replacement_graceful()?;
        }
        Ok(())
    }
    fn complete_replacement_report(
        &mut self,
        disposition: &'static str,
        code: i32,
    ) -> Result<(), String> {
        self.bridge.evidence.lock().unwrap().prove_case()?;
        self.finish(disposition, code)
    }
}

#[cfg(test)]
#[path = "replacement_driver_tests.rs"]
mod tests;
