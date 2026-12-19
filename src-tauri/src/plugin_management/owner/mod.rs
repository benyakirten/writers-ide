//! Serialized, transport-independent owner. No Tauri, window, or component callbacks.
mod drain;
mod driver;
mod events;
#[cfg(test)]
mod integration_tests;
mod request;
mod shutdown;
mod types;

use super::{authority, capacity, lifecycle, planner, receipts, wire, *};
use crate::plugin_registry::{BundledManagementRead, RegistryError, RegistrySession};
use types::*;
pub(crate) use types::{Delivery, IdSource};

pub(crate) struct Owner<C: Clock + Clone, I: IdSource> {
    clock: C,
    ids: I,
    service: ServiceId,
    document: DocumentId,
    authority: authority::Authority<C>,
    lifecycle: lifecycle::Lifecycle<C>,
    driver: Option<driver::Driver>,
    runtime: tokio::runtime::Handle,
    drain: Option<drain::PendingDrain>,
    drain_result: Option<Result<(), std::sync::Arc<RegistryError>>>,
    #[cfg(test)]
    drain_barrier: Option<drain::DrainBarrier>,
    capacity: capacity::Capacity,
    _retained_capacity: Vec<capacity::Reservation>,
    binding: Option<receipts::Caller>,
    book: Option<receipts::Bookkeeping<C>>,
    catalog: wire::Catalog,
    saved: Option<wire::Saved>,
    observation: Option<wire::Observation>,
    targets: wire::InstanceTargets,
    status_effects: Option<wire::InstanceEffects>,
    epoch: Counter,
    attempt: Counter,
    delivery: Counter,
    reading: Option<Reading>,
    writing: Option<driver::Tag>,
    review: Option<Retained>,
    action: Option<ActionPlan>,
    reply: Option<Delivery>,
    // One slot per event family. Execution/control records are never status-coalesced.
    events: [Option<Delivery>; 8],
    event_sequences: [Option<Counter>; 8],
    current: bool,
    invalidated: bool,
    recheck: bool,
    explicit_recovery_required: bool,
    close_tag: Option<lifecycle::CloseTag>,
    document_generation: Counter,
    drain_requested: Option<lifecycle::CloseTag>,
    registry_drained: bool,
    challenge: Option<ChallengeId>,
    lease_deadline: Option<u64>,
    force_warning: Option<lifecycle::ForceWarning>,
    service_cleanup: Option<lifecycle::CloseTag>,
    service_cleanup_outcome: Option<wire::CleanupOutcome>,
}

impl<C: Clock + Clone, I: IdSource> Owner<C, I> {
    pub(crate) fn new(
        session: RegistrySession,
        runtime: tokio::runtime::Handle,
        clock: C,
        ids: I,
        platform: lifecycle::Platform,
        service: ServiceId,
        document: DocumentId,
    ) -> Result<Self, RegistryError> {
        let driver = driver::Driver::new(session, runtime.clone())?;
        let capacity = capacity::Capacity::default();
        // W5: eight completed receipts, pending/review, captures, status/execution,
        // execution ownership, and protected terminal progress. Calls reserve separately.
        let mut retained = Vec::new();
        for kib in [128, 32, 64, 128, 16] {
            retained.push(
                capacity
                    .reserve(
                        capacity::Lane::Ordinary,
                        capacity::Payload {
                            encoded: kib * 512,
                            decoded: kib * 512,
                        },
                    )
                    .expect("approved W5 retained table fits"),
            );
        }
        retained.push(
            capacity
                .reserve(
                    capacity::Lane::Control,
                    capacity::Payload {
                        encoded: 16 * 1024,
                        decoded: 16 * 1024,
                    },
                )
                .expect("approved W5 terminal reserve fits"),
        );
        let native_owner = lifecycle::Owner {
            service: service.clone(),
            document: document.clone(),
        };
        Ok(Self {
            authority: authority::Authority::new(clock.clone(), service.clone()),
            lifecycle: lifecycle::Lifecycle::new(
                clock.clone(),
                platform,
                native_owner,
                Counter::ZERO,
            ),
            clock,
            ids,
            service,
            document,
            driver: Some(driver),
            runtime,
            drain: None,
            drain_result: None,
            #[cfg(test)]
            drain_barrier: None,
            capacity,
            _retained_capacity: retained,
            binding: None,
            book: None,
            catalog: wire::Catalog::compiled(),
            saved: None,
            observation: None,
            targets: wire::InstanceTargets {
                editor_integration: wire::Nullable(None),
                basic_menu: wire::Nullable(None),
            },
            status_effects: None,
            epoch: Counter::ZERO,
            attempt: Counter::ZERO,
            delivery: Counter::ZERO,
            reading: None,
            writing: None,
            review: None,
            action: None,
            reply: None,
            events: std::array::from_fn(|_| None),
            event_sequences: [None; 8],
            current: false,
            invalidated: false,
            recheck: false,
            explicit_recovery_required: false,
            close_tag: None,
            document_generation: Counter::ZERO,
            drain_requested: None,
            registry_drained: false,
            challenge: None,
            lease_deadline: None,
            force_warning: None,
            service_cleanup: None,
            service_cleanup_outcome: None,
        })
    }

    pub(crate) fn register_workspace(&mut self) -> Result<authority::NativeCaller, ProtocolError> {
        self.authority.register_workspace(self.document.clone())
    }

    fn id(&mut self) -> String {
        let bytes = self.ids.next128();
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn binding(&self) -> Result<receipts::Caller, ProtocolError> {
        self.binding.clone().ok_or(ProtocolError::Unavailable)
    }

    fn book(&mut self) -> Result<&mut receipts::Bookkeeping<C>, ProtocolError> {
        self.book.as_mut().ok_or(ProtocolError::Unavailable)
    }

    fn service_available(&self) -> Result<(), ProtocolError> {
        if self.invalidated || self.driver.as_ref().is_none_or(|driver| !driver.is_valid()) {
            return Err(ProtocolError::Unavailable);
        }
        Ok(())
    }

    fn available(&self) -> Result<(), ProtocolError> {
        self.service_available()?;
        if !self.lifecycle.starts_allowed() {
            return Err(ProtocolError::Unavailable);
        }
        Ok(())
    }

    fn idle(&self) -> Result<(), ProtocolError> {
        self.available()?;
        if self.reading.is_some()
            || self.writing.is_some()
            || self.action.is_some()
            || self.reply.is_some()
            || self
                .events
                .iter()
                .enumerate()
                .any(|(i, event)| i != 0 && event.is_some())
        {
            return Err(ProtocolError::Busy);
        }
        Ok(())
    }

    fn start_read(
        &mut self,
        purpose: ReadPurpose,
        reply: Option<capacity::Reservation>,
    ) -> Result<(), ProtocolError> {
        if self.reading.is_some() || self.writing.is_some() {
            return Err(ProtocolError::Busy);
        }
        let binding = self.binding()?;
        self.attempt = self.attempt.next()?;
        let tag = driver::Tag {
            service: self.service.clone(),
            document: self.document.clone(),
            attempt: self.attempt,
        };
        self.driver
            .as_mut()
            .ok_or(ProtocolError::Unavailable)?
            .start(tag.clone(), driver::Operation::Read)?;
        self.reading = Some(Reading {
            tag,
            purpose,
            reply,
            binding,
        });
        Ok(())
    }

    /// Pump only tagged completions. This method never waits for database or transport.
    pub(crate) fn poll(&mut self) -> Result<Vec<lifecycle::Effect>, ProtocolError> {
        self.poll_registry_drain();
        if let Some(completion) = self.driver.as_mut().and_then(|driver| driver.poll()) {
            self.completed(completion)?;
        }
        if !self.invalidated
            && self
                .driver
                .as_ref()
                .is_some_and(|driver| !driver.is_valid())
        {
            self.invalidated = true;
            self.lifecycle.hold_service_retirement();
            self.suspend()?;
            self.request_service_cleanup()?;
            self.emit(wire::EventBody::ServiceUnavailable {
                diagnostic: wire::Nullable(None),
            })?;
            let effects =
                self.lifecycle
                    .native_evidence(lifecycle::NativeEvidence::RegistryInvalidated {
                        owner: self.native_owner(),
                        generation: self.document_generation,
                    })?;
            return Ok(effects);
        }
        if self
            .lease_deadline
            .is_some_and(|deadline| self.clock.now_ms() >= deadline)
        {
            self.suspend()?;
        }
        if let Some(book) = &mut self.book {
            let effects = book.tick()?;
            self.receipt_effects(effects)?;
        }
        if self
            .review
            .as_ref()
            .is_some_and(|review| self.clock.now_ms() >= review.expires)
        {
            self.review = None;
        }
        if self.recheck
            && !self.explicit_recovery_required
            && self.current
            && self.action.is_none()
            && self.reading.is_none()
            && self.writing.is_none()
            && self.reply.is_none()
            && self.lifecycle.starts_allowed()
            && self
                .events
                .iter()
                .enumerate()
                .all(|(i, event)| i == 0 || event.is_none())
        {
            self.recheck = false;
            self.start_read(ReadPurpose::System, None)?;
        }
        Ok(self.lifecycle.tick())
    }

    fn completed(&mut self, completion: driver::Completion) -> Result<(), ProtocolError> {
        match completion.output {
            driver::Output::Read(result) => {
                let reading = self.reading.take().ok_or(ProtocolError::Stale)?;
                if reading.tag != completion.tag {
                    return Err(ProtocolError::Stale);
                }
                let outcome = match result {
                    Ok(Some(read)) if !self.invalidated => {
                        self.read_completed(&reading.purpose, &read)
                    }
                    _ => {
                        self.current = false;
                        Err(ProtocolError::Unavailable)
                    }
                };
                if outcome.is_err() {
                    self.current = false;
                }
                if outcome.is_err() && matches!(reading.purpose, ReadPurpose::Admit(_)) {
                    let effects = self.book()?.invalidate()?;
                    self.receipt_effects(effects)?;
                }
                if let Some(reservation) = reading.reply {
                    let body = outcome.unwrap_or_else(refused);
                    self.reply =
                        Some(self.encode_reply(&reading.binding, body, Some(reservation))?);
                }
            }
            driver::Output::Write {
                durable,
                invalidated,
            } => {
                if self.writing.take().as_ref() != Some(&completion.tag) {
                    return Err(ProtocolError::Stale);
                }
                let action = self.action.as_ref().ok_or(ProtocolError::Stale)?;
                let execution = action.execution.clone();
                if let wire::Durable::Saved { revision } = durable {
                    if let Some(saved) = &mut self.saved {
                        saved.revision = revision;
                        match &action.write {
                            planner::WriteIntent::Choices(edits) => {
                                for edit in edits {
                                    match edit.component {
                                    crate::plugin_registry::BundledComponent::EditorIntegration => saved.editor_enabled = edit.enabled,
                                    crate::plugin_registry::BundledComponent::BasicMenu => saved.menu_enabled = edit.enabled,
                                }
                                }
                            }
                            planner::WriteIntent::Policy { policy, .. } => {
                                saved.blocked_activation_policy = match policy {
                                    crate::plugin_registry::BlockedActivationPolicy::Automatic => {
                                        Policy::Automatic
                                    }
                                    crate::plugin_registry::BlockedActivationPolicy::Manual => {
                                        Policy::Manual
                                    }
                                }
                            }
                            planner::WriteIntent::None => {}
                        }
                    }
                }
                let successful = matches!(durable, wire::Durable::Saved { .. });
                if matches!(durable, wire::Durable::Unknown { .. }) {
                    self.explicit_recovery_required = true;
                    self.recheck = false;
                } else if successful {
                    self.explicit_recovery_required = false;
                }
                if successful && matches!(action.write, planner::WriteIntent::Policy { .. }) {
                    self.recheck = true;
                }
                self.book()?.durable_completed(&execution, durable)?;
                self.current = false;
                if successful && !invalidated && self.lifecycle.starts_allowed() {
                    self.issue_execute(&execution)?;
                } else {
                    self.book()?.finalize_unfinished(&execution)?;
                }
                if let Some(saved) = &self.saved {
                    self.emit(wire::EventBody::SavedState {
                        saved: saved.clone(),
                    })?;
                }
            }
        }
        Ok(())
    }

    fn read_completed(
        &mut self,
        purpose: &ReadPurpose,
        read: &BundledManagementRead,
    ) -> Result<wire::ReplyBody, ProtocolError> {
        let saved = saved(read);
        match purpose {
            ReadPurpose::Attach => {
                self.saved = Some(saved.clone());
                Ok(wire::ReplyBody::Attached {
                    attached: wire::Attached {
                        saved,
                        instance_targets: self.targets.clone(),
                        highest_reserved_sequence: self.book()?.highest_reserved(),
                        next_sequence: wire::Nullable(self.book()?.next_sequence()),
                        renewal_challenge: self
                            .challenge
                            .clone()
                            .ok_or(ProtocolError::Unavailable)?,
                    },
                })
            }
            ReadPurpose::Observe => {
                let plan = planner::recheck(
                    &self.catalog,
                    read,
                    self.observation.as_ref().ok_or(ProtocolError::Stale)?,
                    &self.targets,
                )?;
                self.status_effects = Some(plan.instances);
                self.saved = Some(saved);
                self.current = true;
                Ok(wire::ReplyBody::Status {
                    status: self.status()?,
                })
            }
            ReadPurpose::Review(request) => {
                self.available()?;
                if !self.current {
                    return Err(ProtocolError::Stale);
                }
                let observation = self.observation.as_ref().ok_or(ProtocolError::Stale)?;
                let plan =
                    planner::preview(&self.catalog, read, observation, &self.targets, request)?;

                let capture = self.tuple(&plan.capture);
                let id = ReviewId::parse(&self.id())?;
                let binding = self.binding()?;
                self.book()?.retain_review(
                    &binding,
                    id.clone(),
                    capture.clone(),
                    request.clone(),
                    plan.plan.0.requires_consent,
                    plan.work.clone(),
                )?;
                let review = wire::Review {
                    review: id.clone(),
                    source_revision: capture.source_revision,
                    generation: capture.generation,
                    expires_in_ms: Counter::new(REVIEW_MS)?,
                    plan: plan.plan.clone(),
                };
                wire::retained_usage(&review)?;
                self.review = Some(Retained {
                    id,
                    plan,
                    capture,
                    expires: self.clock.now_ms().saturating_add(REVIEW_MS),
                });
                self.saved = Some(saved);
                Ok(wire::ReplyBody::Review { review })
            }
            ReadPurpose::Admit(execution) => {
                self.available()?;
                if self
                    .lease_deadline
                    .is_none_or(|deadline| self.clock.now_ms() >= deadline)
                {
                    return Err(ProtocolError::Expired);
                }
                self.attempt.next()?;
                let action = self.action.as_ref().ok_or(ProtocolError::Stale)?;
                action.capture.validate_current(
                    read,
                    self.observation.as_ref().ok_or(ProtocolError::Stale)?,
                    &self.targets,
                )?;
                let tuple = action.tuple.clone();
                let stamp = action.capture.stamp.clone();
                let intent = action.write.clone();
                // Driver is reserved by this read. poll removed its task before admission;
                // serialized entry points cannot interpose another task here.
                if self.driver.as_ref().is_none_or(|driver| driver.pending()) {
                    return Err(ProtocolError::Busy);
                }
                let effects = self.book()?.admit(execution, &tuple)?;
                self.receipt_effects(effects)?;
                // A successful model transition may have refused admission and released
                // ownership. Never execute a copied intent after that release.
                if !self.execution_admitted(execution)? {
                    return Err(ProtocolError::Stale);
                }
                if matches!(intent, planner::WriteIntent::None) {
                    if self
                        .action
                        .as_ref()
                        .is_some_and(|action| action.sequence.is_some())
                    {
                        self.explicit_recovery_required = false;
                    }
                    self.issue_execute(execution)?;
                } else {
                    self.attempt = self.attempt.next()?;
                    let tag = driver::Tag {
                        service: self.service.clone(),
                        document: self.document.clone(),
                        attempt: self.attempt,
                    };
                    self.driver
                        .as_mut()
                        .ok_or(ProtocolError::Unavailable)?
                        .start(tag.clone(), driver::Operation::Write { stamp, intent })?;
                    self.writing = Some(tag);
                }
                Ok(wire::ReplyBody::Acknowledged {})
            }
            ReadPurpose::System => {
                self.available()?;
                if !self.current
                    || self
                        .lease_deadline
                        .is_none_or(|deadline| self.clock.now_ms() >= deadline)
                {
                    return Err(ProtocolError::Stale);
                }
                let plan = planner::recheck(
                    &self.catalog,
                    read,
                    self.observation.as_ref().ok_or(ProtocolError::Stale)?,
                    &self.targets,
                )?;
                let tuple = self.tuple(&plan.capture);
                let action = ActionId::parse(&self.id())?;
                let fence = FenceId::parse(&self.id())?;
                self.review = None;
                let effects = self
                    .book()?
                    .start_system(tuple.clone(), action, fence, plan.work)?;
                let execution = self
                    .book()?
                    .execution()
                    .cloned()
                    .ok_or(ProtocolError::Stale)?;
                self.action = Some(ActionPlan {
                    capture: plan.capture,
                    tuple,
                    write: planner::WriteIntent::None,
                    execution,
                    sequence: None,
                });
                self.receipt_effects(effects)?;
                Ok(wire::ReplyBody::Acknowledged {})
            }
        }
    }

    fn tuple(&self, capture: &planner::Capture) -> receipts::Capture {
        receipts::Capture {
            epoch: self.epoch,
            source_revision: capture.source_revision(),
            generation: capture.observation.0.generation,
        }
    }

    fn native_owner(&self) -> lifecycle::Owner {
        lifecycle::Owner {
            service: self.service.clone(),
            document: self.document.clone(),
        }
    }

    fn suspend(&mut self) -> Result<(), ProtocolError> {
        self.current = false;
        self.lease_deadline = None;
        self.authority.suspend();
        self.review = None;
        if let Some(book) = &mut self.book {
            let effects = book.invalidate()?;
            self.receipt_effects(effects)?;
        }
        Ok(())
    }

    pub(crate) fn transport_lost(
        &mut self,
        caller: &authority::NativeCaller,
        binding: &receipts::Caller,
    ) -> Result<(), ProtocolError> {
        self.authority.authorize_workspace(caller, binding)?;
        self.suspend()
    }

    pub(crate) fn native_close(
        &mut self,
        quit: bool,
    ) -> Result<Vec<lifecycle::Effect>, ProtocolError> {
        let tag = lifecycle::CloseTag {
            owner: self.native_owner(),
            request: CloseRequestId::parse(&self.id())?,
            attempt: CleanupAttemptId::parse(&self.id())?,
            fence: FenceId::parse(&self.id())?,
            generation: self.document_generation,
        };
        let effects = if quit {
            self.lifecycle.native_quit(Some(tag.clone()))?
        } else {
            self.lifecycle.native_close(tag.clone())?
        };
        if effects
            .iter()
            .any(|effect| matches!(effect, lifecycle::Effect::RetireReviewsAndPause { .. }))
        {
            self.close_tag = Some(tag);
            self.suspend()?;
        }
        Ok(effects)
    }

    pub(crate) fn native_reopen(&mut self) -> Result<Vec<lifecycle::Effect>, ProtocolError> {
        self.lifecycle.native_reopen()
    }

    pub(crate) fn document_changed(
        &mut self,
        generation: Counter,
    ) -> Result<Vec<lifecycle::Effect>, ProtocolError> {
        let effects = self
            .lifecycle
            .document_changed(&self.native_owner(), generation)?;
        self.document_generation = generation;
        if let Some(tag) = &mut self.close_tag {
            tag.generation = generation;
        }
        Ok(effects)
    }

    /// External native effects remain obligations. A host ACK never certifies a DB drain.
    pub(crate) fn native_complete(
        &mut self,
        completion: lifecycle::Completion,
    ) -> Result<Vec<lifecycle::Effect>, ProtocolError> {
        if matches!(
            completion,
            lifecycle::Completion::NativeDrain { success: true, .. }
        ) && (!self.registry_drained || !self.service_retirement_ready())
        {
            return Err(ProtocolError::Busy);
        }
        if matches!(completion, lifecycle::Completion::FreshCapture { .. }) && !self.current {
            return Err(ProtocolError::Stale);
        }
        let effects = self.lifecycle.complete(completion)?;
        for effect in &effects {
            if let lifecycle::Effect::DrainNative { tag } = effect {
                self.drain_requested = Some(tag.clone());
            }
        }
        Ok(effects)
    }

    pub(crate) fn native_evidence(
        &mut self,
        evidence: lifecycle::NativeEvidence,
    ) -> Result<Vec<lifecycle::Effect>, ProtocolError> {
        let registry_invalidated = matches!(
            evidence,
            lifecycle::NativeEvidence::RegistryInvalidated { .. }
        );
        let effects = self.lifecycle.native_evidence(evidence)?;
        if registry_invalidated {
            self.invalidated = true;
            if !self.service_retirement_ready() {
                self.lifecycle.hold_service_retirement();
            }
        }
        self.suspend()?;
        if registry_invalidated {
            self.request_service_cleanup()?;
        }
        Ok(effects)
    }

    fn execution_admitted(
        &mut self,
        execution: &receipts::Execution,
    ) -> Result<bool, ProtocolError> {
        let Some(action) = &self.action else {
            return Ok(false);
        };
        if &action.execution != execution {
            return Ok(false);
        }
        let sequence = action.sequence;
        if self.book()?.execution() != Some(execution) {
            return Ok(false);
        }
        if let Some(sequence) = sequence {
            let binding = self.binding()?;
            let receipt = self.book()?.result(&binding, sequence)?;
            Ok(matches!(receipt.admission, wire::Admission::Admitted {}))
        } else {
            Ok(matches!(
                self.book()?.system_runtime(),
                Some(wire::Runtime::Pending {})
            ))
        }
    }
}

fn refused(reason: ProtocolError) -> wire::ReplyBody {
    wire::ReplyBody::Refused {
        refusal: wire::Refusal {
            reason: reason.into(),
            diagnostic: wire::Nullable(None),
        },
    }
}
