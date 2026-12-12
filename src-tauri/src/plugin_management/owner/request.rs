use super::*;

impl<C: Clock + Clone, I: IdSource> Owner<C, I> {
    pub(super) fn reserve_call(
        &self,
        control: bool,
    ) -> Result<capacity::Reservation, ProtocolError> {
        let (lane, bytes) = if control {
            (capacity::Lane::Control, 8 * 1024)
        } else {
            (capacity::Lane::Ordinary, 48 * 1024)
        };
        self.capacity.reserve_call(
            lane,
            capacity::Payload {
                encoded: bytes,
                decoded: bytes,
            },
        )
    }

    /// A deferred response is read with take_reply after poll. The call token is
    /// retained throughout acquisition and follows the encoded response to transport.
    pub(crate) fn attach(
        &mut self,
        native: &authority::NativeCaller,
        raw: &[u8],
    ) -> Result<(), ProtocolError> {
        let reservation = self.reserve_call(false)?;
        let request = wire::parse_attach(raw)?;
        self.available()?;
        if self.reading.is_some() || self.writing.is_some() || self.reply.is_some() {
            return Err(ProtocolError::Busy);
        }
        let wire::AttachOperation::Attach { catalog } = request.operation;
        let attachment = AttachmentId::parse(&self.id())?;
        let challenge = ChallengeId::parse(&self.id())?;
        let binding = self
            .authority
            .attach(native, attachment, challenge.clone())?;
        self.challenge = Some(challenge);
        self.lease_deadline = None;
        if let Some(book) = &mut self.book {
            let effects = book.reattach(binding.clone())?;
            self.receipt_effects(effects)?;
        } else {
            self.book = Some(receipts::Bookkeeping::new(
                self.clock.clone(),
                binding.clone(),
            ));
        }
        self.binding = Some(binding);
        self.catalog = catalog;
        self.start_read(ReadPurpose::Attach, Some(reservation))
    }

    pub(crate) fn reattach(
        &mut self,
        native: &authority::NativeCaller,
        raw: &[u8],
    ) -> Result<(), ProtocolError> {
        let reservation = self.reserve_call(true)?;
        let request = wire::parse_reattach(raw)?;
        self.available()?;
        if self.reading.is_some() || self.writing.is_some() || self.reply.is_some() {
            return Err(ProtocolError::Busy);
        }
        let attachment = AttachmentId::parse(&self.id())?;
        let challenge = ChallengeId::parse(&self.id())?;
        let binding = self.authority.reattach(
            native,
            &request.service,
            &request.document,
            attachment,
            challenge.clone(),
        )?;
        self.challenge = Some(challenge);
        self.lease_deadline = None;
        self.events = std::array::from_fn(|_| None);
        self.event_sequences = [None; 8];
        self.binding = Some(binding.clone());
        self.current = false;
        self.review = None;
        let effects = self.book()?.reattach(binding)?;
        self.receipt_effects(effects)?;
        self.start_read(ReadPurpose::Attach, Some(reservation))
    }

    /// The returned effects are obligations for the injected native lifecycle driver.
    /// No returned effect is executed or acknowledged by this owner.
    pub(crate) fn request(
        &mut self,
        native: &authority::NativeCaller,
        raw: &[u8],
    ) -> Result<(Option<Delivery>, Vec<lifecycle::Effect>), ProtocolError> {
        // Reserve before constructing the decoded frame. Preflight bounds raw input.
        wire::preflight(raw, wire::OBSERVATION_CAP)?;
        let kind = classify_call(raw)?;
        if !matches!(kind, CallKind::Ordinary) && raw.len() > wire::CONTROL_CAP {
            return Err(ProtocolError::LimitExceeded);
        }
        let reservation = match kind {
            CallKind::Ordinary => self.reserve_call(false)?,
            CallKind::Control => self.reserve_call(true)?,
            CallKind::FullRead => self.capacity.reserve_full_read_call()?,
        };
        let request = wire::parse(raw)?;
        let binding = receipts::Caller {
            service: request.service,
            document: request.document,
            attachment: request.attachment,
        };
        self.authority.authorize_workspace(native, &binding)?;
        let mut effects = Vec::new();
        let body = match request.operation {
            wire::Operation::CloseDecision(decision) => {
                let mut tag = self.close_tag.clone().ok_or(ProtocolError::NotReserved)?;
                match decision {
                    wire::CloseDecision::Accept {
                        request,
                        document_generation,
                    } => {
                        if tag.request != request {
                            return Err(ProtocolError::Stale);
                        }
                        tag.generation = document_generation;
                        effects = self.lifecycle.accept(&tag)?;
                    }
                    wire::CloseDecision::Cancel { request } => {
                        if tag.request != request {
                            return Err(ProtocolError::Stale);
                        }
                        effects = self.lifecycle.cancel(&tag)?;
                    }
                }
                wire::ReplyBody::Close {
                    close: close(self.lifecycle.close_status(&tag.owner, &tag.request)?),
                }
            }
            wire::Operation::CloseStatus { request } => wire::ReplyBody::Close {
                close: close(
                    self.lifecycle
                        .close_status(&self.native_owner(), &request)?,
                ),
            },
            wire::Operation::CleanupAck {
                attempt,
                fence,
                document_generation,
                outcome,
                ..
            } => {
                if let Some(tag) = self
                    .service_cleanup
                    .as_ref()
                    .filter(|tag| tag.attempt == attempt)
                {
                    if tag.fence != fence || tag.generation != document_generation {
                        return Err(ProtocolError::Stale);
                    }
                    self.service_cleanup_complete = outcome == wire::CleanupOutcome::Complete;
                } else {
                    let tag = self.close_tag.clone().ok_or(ProtocolError::Stale)?;
                    if tag.attempt != attempt
                        || tag.fence != fence
                        || tag.generation != document_generation
                    {
                        return Err(ProtocolError::Stale);
                    }
                    effects = self.native_complete(lifecycle::Completion::HostCleanup {
                        tag,
                        success: outcome == wire::CleanupOutcome::Complete,
                    })?;
                }
                wire::ReplyBody::Acknowledged {}
            }
            operation => match self.dispatch(native, &binding, operation, reservation)? {
                Dispatch::Deferred => return Ok((None, effects)),
                Dispatch::Reply(delivery) => return Ok((Some(delivery), effects)),
            },
        };
        Ok((
            Some(self.encode_reply(&binding, body, Some(reservation))?),
            effects,
        ))
    }

    fn dispatch(
        &mut self,
        native: &authority::NativeCaller,
        binding: &receipts::Caller,
        operation: wire::Operation,
        reservation: capacity::Reservation,
    ) -> Result<Dispatch, ProtocolError> {
        let body = match operation {
            wire::Operation::Status {} => wire::ReplyBody::Status {
                status: self.status()?,
            },
            wire::Operation::Result { sequence } => match self.book()?.result(binding, sequence) {
                Ok(receipt) => wire::ReplyBody::Receipt { receipt },
                Err(ProtocolError::Expired) => wire::ReplyBody::Expired { sequence },
                Err(ProtocolError::NotReserved) => wire::ReplyBody::NotReserved { sequence },
                Err(error) => return Err(error),
            },
            wire::Operation::ResultAck {
                sequence,
                result_version,
            } => {
                self.book()?.result_ack(binding, sequence, result_version)?;
                wire::ReplyBody::Acknowledged {}
            }
            wire::Operation::StatusAck { delivery_sequence } => {
                if delivery_sequence > self.delivery {
                    return Err(ProtocolError::Stale);
                }
                if self.event_sequences[0] == Some(delivery_sequence) {
                    self.events[0] = None;
                    self.event_sequences[0] = None;
                }
                wire::ReplyBody::Acknowledged {}
            }
            wire::Operation::Renew {
                challenge,
                request_sequence,
            } => {
                self.available()?;
                let next = ChallengeId::parse(&self.id())?;
                let renewal =
                    self.authority
                        .renew(native, binding, &challenge, request_sequence, next)?;
                self.challenge = Some(renewal.next_challenge.clone());
                self.lease_deadline = self.clock.now_ms().checked_add(renewal.remaining_ms);
                wire::ReplyBody::Renewed {
                    request_sequence,
                    challenge: renewal.next_challenge,
                    remaining_lease_ms: Counter::new(renewal.remaining_ms)?,
                }
            }
            wire::Operation::Observe { observation } => {
                self.service_available()?;
                let changed_execution = self
                    .action
                    .as_ref()
                    .is_some_and(|action| action.capture.observation != observation);
                self.observe(observation)?;
                if changed_execution {
                    let effects = self.book()?.invalidate()?;
                    self.receipt_effects(effects)?;
                }
                if self.reading.is_some()
                    || self.writing.is_some()
                    || self.reply.is_some()
                    || self.action.is_some()
                {
                    wire::ReplyBody::Acknowledged {}
                } else {
                    self.start_read(ReadPurpose::Observe, Some(reservation))?;
                    return Ok(Dispatch::Deferred);
                }
            }
            wire::Operation::Review { request } => {
                self.idle()?;
                if !self.current || !self.authority.may_start(native, binding) {
                    return Err(ProtocolError::Stale);
                }
                self.start_read(ReadPurpose::Review(request), Some(reservation))?;
                return Ok(Dispatch::Deferred);
            }
            wire::Operation::Confirm {
                review,
                sequence,
                consent,
            } => {
                let payload = receipts::Confirm {
                    review: review.clone(),
                    sequence,
                    consent,
                };
                // Duplicate lookup stays available even while the lane or service is closed.
                if sequence <= self.book()?.highest_reserved() {
                    let capture = self
                        .action
                        .as_ref()
                        .map(|action| action.tuple.clone())
                        .unwrap_or(receipts::Capture {
                            epoch: self.epoch,
                            source_revision: Counter::ZERO,
                            generation: Counter::ZERO,
                        });
                    let action = ActionId::parse(&self.id())?;
                    let fence = FenceId::parse(&self.id())?;
                    let (receipt, effects) = self
                        .book()?
                        .confirm(binding, payload, &capture, action, fence)?;
                    self.receipt_effects(effects)?;
                    wire::ReplyBody::Receipt { receipt }
                } else {
                    self.idle()?;
                    if !self.current || !self.authority.may_start(native, binding) {
                        return Err(ProtocolError::Stale);
                    }
                    let retained = self.review.as_ref().ok_or(ProtocolError::Stale)?;
                    if retained.id != review {
                        return Err(ProtocolError::Stale);
                    }
                    if self.clock.now_ms() >= retained.expires {
                        return Err(ProtocolError::Expired);
                    }
                    let plan = retained.plan.clone();
                    let capture = retained.capture.clone();
                    let action = ActionId::parse(&self.id())?;
                    let fence = FenceId::parse(&self.id())?;
                    // Check counter capacity before any receipt can become admitted.
                    self.attempt.next()?.next()?;
                    let (receipt, effects) = self
                        .book()?
                        .confirm(binding, payload, &capture, action, fence)?;
                    let execution = self
                        .book()?
                        .execution()
                        .cloned()
                        .ok_or(ProtocolError::Stale)?;
                    self.action = Some(ActionPlan {
                        capture: plan.capture,
                        tuple: capture,
                        write: plan.write,
                        execution,
                        sequence: Some(sequence),
                    });
                    self.review = None;
                    self.receipt_effects(effects)?;
                    wire::ReplyBody::Receipt { receipt }
                }
            }
            wire::Operation::CancelReview { review } => {
                let effects = self.book()?.cancel_review(binding, &review)?;
                if self
                    .review
                    .as_ref()
                    .is_some_and(|retained| retained.id == review)
                {
                    self.review = None;
                }
                self.receipt_effects(effects)?;
                wire::ReplyBody::Acknowledged {}
            }
            wire::Operation::PrepareAck {
                action,
                execution_sequence,
                fence,
                generation,
                accepted,
            } => {
                let execution = self.exact_execution(&action, execution_sequence, Some(&fence))?;
                self.available()?;
                if self.reading.is_some() || self.writing.is_some() {
                    return Err(ProtocolError::Busy);
                }
                let effects = self
                    .book()?
                    .prepare_ack(binding, &execution, generation, accepted)?;
                self.receipt_effects(effects)?;
                if accepted && self.book()?.execution() == Some(&execution) {
                    self.start_read(ReadPurpose::Admit(execution), Some(reservation))?;
                    return Ok(Dispatch::Deferred);
                }
                wire::ReplyBody::Acknowledged {}
            }
            wire::Operation::Applied {
                action,
                execution_sequence,
                delivery_sequence,
                fence,
                source_revision,
                report,
            } => {
                let execution = self.exact_execution(&action, execution_sequence, Some(&fence))?;
                let effects = self.book()?.applied(
                    binding,
                    &execution,
                    delivery_sequence,
                    source_revision,
                    report,
                )?;
                self.receipt_effects(effects)?;
                self.current = false;
                wire::ReplyBody::Acknowledged {}
            }
            wire::Operation::ReconcileAction {
                action,
                execution_sequence,
                consumed,
                observation,
            } => {
                let execution = self.exact_execution(&action, execution_sequence, None)?;
                let effects =
                    self.book()?
                        .reconcile(binding, &execution, consumed.0, observation.clone())?;
                self.receipt_effects(effects)?;
                self.observe(observation)?;
                self.start_read(ReadPurpose::Observe, Some(reservation))?;
                return Ok(Dispatch::Deferred);
            }
            _ => return Err(ProtocolError::InvalidInput),
        };
        Ok(Dispatch::Reply(self.encode_reply(
            binding,
            body,
            Some(reservation),
        )?))
    }

    fn exact_execution(
        &mut self,
        action: &ActionId,
        sequence: Counter,
        fence: Option<&FenceId>,
    ) -> Result<receipts::Execution, ProtocolError> {
        let execution = self
            .book()?
            .execution()
            .cloned()
            .ok_or(ProtocolError::Stale)?;
        if &execution.binding.action != action
            || execution.binding.execution_sequence != sequence
            || fence.is_some_and(|fence| fence != &execution.binding.fence)
        {
            return Err(ProtocolError::Stale);
        }
        Ok(execution)
    }

    fn observe(&mut self, observation: wire::Observation) -> Result<(), ProtocolError> {
        if let Some(previous) = &self.observation {
            if observation.0.generation < previous.0.generation {
                return Err(ProtocolError::Stale);
            }
            if observation.0.generation == previous.0.generation && observation != *previous {
                return Err(ProtocolError::Stale);
            }
        }
        if self.observation.as_ref() != Some(&observation) {
            self.epoch = self.epoch.next()?;
            if let Some(review) = self.review.take() {
                let binding = self.binding()?;
                let effects = self.book()?.cancel_review(&binding, &review.id)?;
                self.receipt_effects(effects)?;
            }
            self.targets = wire::InstanceTargets {
                editor_integration: wire::Nullable(Some(InstanceId::parse(&self.id())?)),
                basic_menu: wire::Nullable(Some(InstanceId::parse(&self.id())?)),
            };
        }
        self.observation = Some(observation);
        self.current = false;
        Ok(())
    }

    /// Native assembly calls after a deferred complete observation response.
    /// Renewal still must succeed before explicit review/start admission.
    pub(crate) fn synchronize(
        &mut self,
        native: &authority::NativeCaller,
        binding: &receipts::Caller,
    ) -> Result<(), ProtocolError> {
        if !self.current || self.action.is_some() {
            return Err(ProtocolError::Stale);
        }
        self.authority.synchronized(native, binding)
    }

    /// Startup/recheck is native-only, coalesced and never acquires a user receipt.
    pub(crate) fn request_recheck(&mut self) -> Result<(), ProtocolError> {
        self.available()?;
        if self.explicit_recovery_required {
            return Err(ProtocolError::Stale);
        }
        self.recheck = true;
        Ok(())
    }
}

enum Dispatch {
    Deferred,
    Reply(Delivery),
}

enum CallKind {
    Ordinary,
    Control,
    FullRead,
}

fn classify_call(raw: &[u8]) -> Result<CallKind, ProtocolError> {
    #[derive(serde::Deserialize)]
    struct Classification<'a> {
        #[serde(borrow)]
        operation: Kind<'a>,
    }
    #[derive(serde::Deserialize)]
    struct Kind<'a> {
        #[serde(borrow)]
        kind: std::borrow::Cow<'a, str>,
    }
    let class: Classification<'_> =
        serde_json::from_slice(raw).map_err(|_| ProtocolError::InvalidInput)?;
    Ok(match class.operation.kind.as_ref() {
        "review" | "confirm" | "observe" | "applied" | "reconcileAction" => CallKind::Ordinary,
        "status" | "result" => CallKind::FullRead,
        _ => CallKind::Control,
    })
}
