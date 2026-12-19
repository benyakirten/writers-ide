use super::*;

impl<C: Clock + Clone, I: IdSource> Owner<C, I> {
    pub(crate) fn register_shutdown(
        &mut self,
        document: DocumentId,
    ) -> Result<authority::NativeCaller, ProtocolError> {
        self.lifecycle.register_status(document.clone())?;
        self.authority.register_shutdown(document)
    }

    pub(crate) fn shutdown_request(
        &mut self,
        native: &authority::NativeCaller,
        document: &DocumentId,
        raw: &[u8],
    ) -> Result<(Delivery, Vec<lifecycle::Effect>), ProtocolError> {
        let reservation = self.capacity.reserve_call(
            capacity::Lane::Control,
            capacity::Payload {
                encoded: 8 * 1024,
                decoded: 8 * 1024,
            },
        )?;
        self.authority
            .authorize_shutdown(native, &self.service, document)?;
        let request = wire::parse_shutdown(raw)?;
        let status = self.lifecycle.shutdown_status(document)?;
        let tag = status.tag.clone();
        let mut effects = Vec::new();
        let body = match request.operation {
            wire::ShutdownOperation::Connect {} => wire::ShutdownReplyBody::Status {
                close: close(status),
            },
            wire::ShutdownOperation::Status { attempt } => {
                if attempt != tag.attempt {
                    return Err(ProtocolError::Stale);
                }
                wire::ShutdownReplyBody::Status {
                    close: close(status),
                }
            }
            wire::ShutdownOperation::KeepWaiting { attempt }
            | wire::ShutdownOperation::CancelForce { attempt } => {
                if attempt != tag.attempt {
                    return Err(ProtocolError::Stale);
                }
                self.lifecycle.keep_waiting(document, &tag)?;
                self.force_warning = None;
                wire::ShutdownReplyBody::Acknowledged {}
            }
            wire::ShutdownOperation::PrepareForce { attempt } => {
                if attempt != tag.attempt {
                    return Err(ProtocolError::Stale);
                }
                let token = ForceToken::parse(&self.id())?;
                let warning = self.lifecycle.prepare_force(document, &tag, token)?;
                let body = wire::ShutdownReplyBody::ForcePrepared {
                    attempt: tag.attempt,
                    token: warning.token.clone(),
                    warning_version: warning.version,
                    expires_in_ms: Counter::new(FORCE_MS)?,
                    diagnostic: wire::Nullable(Some(wire::Diagnostic::new(
                        "Force quit leaves cleanup unfinished and may lose unsaved writing.",
                    )?)),
                };
                self.force_warning = Some(warning);
                body
            }
            wire::ShutdownOperation::ConfirmForce {
                attempt,
                token,
                warning_version,
            } => {
                let warning = self.force_warning.as_ref().ok_or(ProtocolError::Stale)?;
                if attempt != warning.tag.attempt
                    || token != warning.token
                    || warning_version != warning.version
                {
                    return Err(ProtocolError::Stale);
                }
                effects = self.lifecycle.confirm_force(document, warning)?;
                self.force_warning = None;
                wire::ShutdownReplyBody::Acknowledged {}
            }
        };
        let bytes = wire::encode_shutdown_reply(&wire::ShutdownReply {
            version: wire::ProtocolVersion,
            body,
        })?;
        Ok((
            Delivery {
                bytes,
                _reservation: Some(reservation),
            },
            effects,
        ))
    }

    pub(super) fn service_retirement_ready(&self) -> bool {
        !self.invalidated || self.service_cleanup_outcome == Some(wire::CleanupOutcome::Complete)
    }

    pub(super) fn acknowledge_service_cleanup(
        &mut self,
        outcome: wire::CleanupOutcome,
    ) -> Result<Vec<lifecycle::Effect>, ProtocolError> {
        if let Some(retained) = &self.service_cleanup_outcome {
            return if retained == &outcome {
                Ok(Vec::new())
            } else {
                Err(ProtocolError::Stale)
            };
        }
        let complete = outcome == wire::CleanupOutcome::Complete;
        self.service_cleanup_outcome = Some(outcome);
        if complete {
            return self.lifecycle.complete_service_retirement();
        }
        Ok(Vec::new())
    }

    pub(super) fn request_service_cleanup(&mut self) -> Result<(), ProtocolError> {
        if self.service_cleanup.is_some() {
            return Ok(());
        }
        let tag = lifecycle::CloseTag {
            owner: self.native_owner(),
            request: CloseRequestId::parse(&self.id())?,
            attempt: CleanupAttemptId::parse(&self.id())?,
            fence: FenceId::parse(&self.id())?,
            generation: self.document_generation,
        };
        if self.binding.is_some() {
            self.emit(wire::EventBody::Retire {
                attempt: tag.attempt.clone(),
                fence: tag.fence.clone(),
                document_generation: tag.generation,
            })?;
        }
        self.service_cleanup = Some(tag);
        Ok(())
    }
}
