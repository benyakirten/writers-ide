use super::*;

impl<C: Clock + Clone, I: IdSource> Owner<C, I> {
    pub(crate) fn take_reply(&mut self) -> Option<Delivery> {
        self.reply.take()
    }

    /// Transport owns returned encoded bytes. Dropping a delivery is not an ACK.
    /// A blocked ordinary status may be discarded for protected control progress.
    /// Never send that older status after the newer control event.
    /// Queued records have fixed W5 reservations; transferred bytes retain a separate
    /// charge until transport drops them, so repeated drains cannot grow without bound.
    pub(crate) fn take_event(&mut self) -> Option<Delivery> {
        loop {
            let index = self
                .event_sequences
                .iter()
                .enumerate()
                .filter_map(|(index, sequence)| sequence.map(|sequence| (index, sequence)))
                .min_by_key(|(_, sequence)| *sequence)
                .map(|(index, _)| index)?;
            let bytes = self.events[index].as_ref()?.bytes.len();
            let lane = if index >= 3 {
                capacity::Lane::Control
            } else {
                capacity::Lane::Ordinary
            };
            let reservation = self.capacity.reserve(
                lane,
                capacity::Payload {
                    encoded: bytes,
                    decoded: 0,
                },
            );
            let reservation = match reservation {
                Ok(reservation) => reservation,
                Err(_) => {
                    let next = self
                        .event_sequences
                        .iter()
                        .enumerate()
                        .filter(|(index, _)| *index != 0)
                        .filter_map(|(index, sequence)| sequence.map(|sequence| (index, sequence)))
                        .min_by_key(|(_, sequence)| *sequence);
                    if index == 0 && next.is_some_and(|(index, _)| index >= 3) {
                        // Ordinary status is coalescible. Pinned execution/control
                        // records are not: retain their order and ownership.
                        self.events[0] = None;
                        self.event_sequences[0] = None;
                        continue;
                    }
                    return None;
                }
            };
            self.event_sequences[index] = None;
            let mut delivery = self.events[index].take()?;
            delivery._reservation = Some(reservation);
            return Some(delivery);
        }
    }

    pub(super) fn encode_reply(
        &self,
        binding: &receipts::Caller,
        body: wire::ReplyBody,
        reservation: Option<capacity::Reservation>,
    ) -> Result<Delivery, ProtocolError> {
        let reply = wire::Reply {
            version: wire::ProtocolVersion,
            service: binding.service.clone(),
            document: binding.document.clone(),
            attachment: binding.attachment.clone(),
            body,
        };
        let bytes = wire::encode_reply(&reply)?;
        if reservation.as_ref().is_some_and(|reservation| {
            reservation.lane() == capacity::Lane::Control && !reservation.is_full_read()
        }) && bytes.len() > wire::CONTROL_CAP
        {
            return Err(ProtocolError::LimitExceeded);
        }
        Ok(Delivery {
            bytes,
            _reservation: reservation,
        })
    }

    pub(super) fn emit(&mut self, body: wire::EventBody) -> Result<(), ProtocolError> {
        let sequence = self.delivery.next()?;
        self.emit_at(body, sequence)
    }

    fn emit_at(&mut self, body: wire::EventBody, sequence: Counter) -> Result<(), ProtocolError> {
        let slot = match &body {
            wire::EventBody::Status { .. } | wire::EventBody::SavedState { .. } => 0,
            wire::EventBody::Prepare { .. } => 1,
            wire::EventBody::Execute { .. } => 2,
            wire::EventBody::ReleasePreparation { .. } => 3,
            wire::EventBody::ReconcileAction { .. } => 4,
            wire::EventBody::Retire { .. } => 5,
            wire::EventBody::ServiceUnavailable { .. } => 6,
            wire::EventBody::CloseProgress { .. } => 7,
        };
        if slot != 0 && self.events[slot].is_some() {
            return Err(ProtocolError::Busy);
        }
        let binding = self.binding()?;
        let event = wire::Event {
            version: wire::ProtocolVersion,
            service: binding.service,
            document: binding.document,
            attachment: binding.attachment,
            delivery_sequence: sequence,
            body,
        };
        let bytes = wire::encode_event(&event)?;
        self.events[slot] = Some(Delivery {
            bytes,
            _reservation: None,
        });
        self.event_sequences[slot] = Some(sequence);
        self.delivery = sequence;
        Ok(())
    }

    pub(super) fn receipt_effects(
        &mut self,
        effects: Vec<receipts::Effect>,
    ) -> Result<(), ProtocolError> {
        for effect in effects {
            match effect {
                receipts::Effect::Prepare {
                    execution,
                    source_revision,
                    ..
                } => self.emit(wire::EventBody::Prepare {
                    binding: execution.binding,
                    source_revision,
                    expires_in_ms: Counter::new(PREPARATION_MS)?,
                })?,
                receipts::Effect::ReleasePreparation { execution } => {
                    // A released execution can no longer deliver a queued Prepare/Execute.
                    for index in [1, 2] {
                        self.events[index] = None;
                        self.event_sequences[index] = None;
                    }
                    if self.events[3].is_none() {
                        self.emit(wire::EventBody::ReleasePreparation {
                            binding: execution.binding,
                        })?;
                    }
                    if self.book()?.execution().is_none() {
                        self.action = None;
                    }
                }
                receipts::Effect::Reconcile { execution, .. } => {
                    self.emit(wire::EventBody::ReconcileAction {
                        action: execution.binding.action,
                        execution_sequence: execution.binding.execution_sequence,
                    })?;
                }
                receipts::Effect::Execute { .. } => return Err(ProtocolError::InvalidInput),
                receipts::Effect::OwnOperation { .. } => {}
                receipts::Effect::Recheck => self.recheck = true,
            }
        }
        Ok(())
    }

    pub(super) fn issue_execute(
        &mut self,
        execution: &receipts::Execution,
    ) -> Result<(), ProtocolError> {
        if !self.lifecycle.starts_allowed()
            || self.invalidated
            || self
                .lease_deadline
                .is_none_or(|deadline| self.clock.now_ms() >= deadline)
        {
            self.book()?.finalize_unfinished(execution)?;
            return Ok(());
        }
        if self.events[2].is_some() {
            return Err(ProtocolError::Busy);
        }
        let delivery = self.delivery.next()?;
        let effects = match self.book()?.execute(execution, delivery) {
            Ok(effects) => effects,
            Err(_) => {
                self.book()?.finalize_unfinished(execution)?;
                return Ok(());
            }
        };
        for effect in effects {
            if let receipts::Effect::Execute {
                execution,
                source_revision,
                work,
                ..
            } = effect
            {
                self.emit_at(
                    wire::EventBody::Execute {
                        binding: execution.binding,
                        source_revision,
                        work,
                    },
                    delivery,
                )?;
            }
        }
        Ok(())
    }

    pub(super) fn status(&self) -> Result<wire::Status, ProtocolError> {
        let observation = self
            .observation
            .as_ref()
            .ok_or(ProtocolError::Unavailable)?;
        let saved = self.saved.clone().ok_or(ProtocolError::Unavailable)?;
        let execution = self
            .book
            .as_ref()
            .and_then(|book| book.execution())
            .map(|execution| wire::OwnedExecution {
                action: execution.binding.action.clone(),
                execution_sequence: execution.binding.execution_sequence,
            });
        Ok(wire::Status {
            saved,
            generation: observation.0.generation,
            planning_current: self.current && !self.invalidated,
            recorder_healthy: observation.0.recorder_healthy,
            editor_integration: wire::ComponentStatus {
                observation: observation.0.editor_integration.clone(),
                target: self.targets.editor_integration.clone(),
                blockers: self
                    .status_effects
                    .as_ref()
                    .map(|effects| effects.editor_integration.blockers.clone())
                    .unwrap_or(wire::List(vec![])),
            },
            basic_menu: wire::ComponentStatus {
                observation: observation.0.basic_menu.clone(),
                target: self.targets.basic_menu.clone(),
                blockers: self
                    .status_effects
                    .as_ref()
                    .map(|effects| effects.basic_menu.blockers.clone())
                    .unwrap_or(wire::List(vec![])),
            },
            execution: wire::Nullable(execution),
            current_sequence: wire::Nullable(
                self.action.as_ref().and_then(|action| action.sequence),
            ),
            system_runtime: wire::Nullable(
                self.book
                    .as_ref()
                    .and_then(|book| book.system_runtime())
                    .cloned(),
            ),
            diagnostics: diagnostics(),
        })
    }
}
