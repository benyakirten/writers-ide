//! Bounded W8 bookkeeping. The serialized owner drives returned effects; this model
//! never calls the registry, planner, event sink, or component host.
use std::collections::VecDeque;

use super::wire::*;
use super::{
    ActionId, AttachmentId, Clock, Counter, DocumentId, FenceId, ProtocolError, ReviewId,
    ServiceId, PREPARATION_MS, RECEIPT_MS, REVIEW_MS,
};

const COMPLETED_LIMIT: usize = 8;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Caller {
    pub service: ServiceId,
    pub document: DocumentId,
    pub attachment: AttachmentId,
}

/// Capture is issued by the native owner after complete acquisition. Its epoch
/// changes on any planning-relevant invalidation, including changes away and back.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Capture {
    pub epoch: Counter,
    pub source_revision: Counter,
    pub generation: Counter,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Confirm {
    pub review: ReviewId,
    pub sequence: Counter,
    pub consent: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Execution {
    pub service: ServiceId,
    pub document: DocumentId,
    pub binding: ExecutionBinding,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Effect {
    Prepare {
        execution: Execution,
        attachment: AttachmentId,
        source_revision: Counter,
    },
    ReleasePreparation {
        execution: Execution,
    },
    /// This is the native admission cutoff, not worker admission or commit.
    OwnOperation {
        execution: Execution,
        request: ReviewRequest,
    },
    Execute {
        execution: Execution,
        attachment: AttachmentId,
        source_revision: Counter,
        work: Work,
    },
    Reconcile {
        execution: Execution,
        attachment: AttachmentId,
    },
    Recheck,
}

#[derive(Clone, Debug)]
struct RetainedReview {
    id: ReviewId,
    capture: Capture,
    attachment: AttachmentId,
    request: ReviewRequest,
    requires_consent: bool,
    work: Work,
    expires: u64,
}

#[derive(Clone, Debug)]
struct Record {
    payload: Confirm,
    receipt: Receipt,
    completed_at: Option<u64>,
    acknowledged: bool,
}

#[derive(Clone, Debug)]
struct Owned {
    execution: Execution,
    capture: Capture,
    request: Option<ReviewRequest>,
    sequence: Option<Counter>,
    work: Work,
    preparation_deadline: u64,
    prepared: bool,
    preparation_released: bool,
    admitted: bool,
    durable: Durable,
    runtime: Runtime,
    diagnostics: Diagnostics,
    delivery: Option<Counter>,
    reconcile_required: bool,
}

pub(crate) struct Bookkeeping<C> {
    clock: C,
    caller: Caller,
    highest_reserved: Counter,
    execution_highwater: Counter,
    review: Option<RetainedReview>,
    records: VecDeque<Record>,
    owned: Option<Owned>,
    pending_recheck: bool,
    system_runtime: Option<Runtime>,
}

impl<C: Clock> Bookkeeping<C> {
    pub(crate) fn new(clock: C, caller: Caller) -> Self {
        Self {
            clock,
            caller,
            highest_reserved: Counter::ZERO,
            execution_highwater: Counter::ZERO,
            review: None,
            records: VecDeque::new(),
            owned: None,
            pending_recheck: false,
            system_runtime: None,
        }
    }

    pub(crate) fn highest_reserved(&self) -> Counter {
        self.highest_reserved
    }
    pub(crate) fn next_sequence(&self) -> Option<Counter> {
        self.highest_reserved.next().ok()
    }
    pub(crate) fn execution(&self) -> Option<&Execution> {
        self.owned.as_ref().map(|owned| &owned.execution)
    }
    pub(crate) fn system_runtime(&self) -> Option<&Runtime> {
        self.system_runtime.as_ref()
    }

    fn check_caller(&self, caller: &Caller) -> Result<(), ProtocolError> {
        if caller != &self.caller {
            return Err(ProtocolError::Stale);
        }
        Ok(())
    }
    fn check_execution(&self, execution: &Execution) -> Result<(), ProtocolError> {
        if self.execution() != Some(execution) {
            return Err(ProtocolError::Stale);
        }
        Ok(())
    }

    /// The owner supplies the reviewed work, not the client. Reserve both retained
    /// representations before installing it. No arbitrary planner payload is kept.
    pub(crate) fn retain_review(
        &mut self,
        caller: &Caller,
        id: ReviewId,
        capture: Capture,
        request: ReviewRequest,
        requires_consent: bool,
        work: Work,
    ) -> Result<(), ProtocolError> {
        self.check_caller(caller)?;
        if self.owned.is_some() || self.review.is_some() {
            return Err(ProtocolError::Busy);
        }
        let request_bytes = retained_usage(&request)?.total()?;
        let work_bytes = retained_usage(&work)?.total()?;
        if request_bytes + work_bytes > RETAINED_CAP {
            return Err(ProtocolError::LimitExceeded);
        }
        self.review = Some(RetainedReview {
            id,
            capture,
            attachment: caller.attachment.clone(),
            request,
            requires_consent,
            work,
            expires: self.clock.now_ms().saturating_add(REVIEW_MS),
        });
        Ok(())
    }

    pub(crate) fn confirm(
        &mut self,
        caller: &Caller,
        payload: Confirm,
        capture: &Capture,
        action: ActionId,
        fence: FenceId,
    ) -> Result<(Receipt, Vec<Effect>), ProtocolError> {
        self.check_caller(caller)?;
        self.expire_receipts();
        // Duplicates do not allocate identities, restart preparation, or refresh TTLs.
        if let Some(record) = self
            .records
            .iter()
            .find(|r| r.payload.sequence == payload.sequence)
        {
            if record.payload != payload {
                return Err(ProtocolError::InvalidInput);
            }
            return Ok((record.receipt.clone(), vec![]));
        }
        if payload.sequence <= self.highest_reserved {
            return Err(ProtocolError::Expired);
        }
        if payload.sequence != self.highest_reserved.next()? {
            return Err(ProtocolError::InvalidInput);
        }
        if self.owned.is_some() {
            return Err(ProtocolError::Busy);
        }
        let review = self.review.as_ref().ok_or(ProtocolError::Stale)?;
        if review.id != payload.review
            || review.attachment != caller.attachment
            || &review.capture != capture
        {
            return Err(ProtocolError::Stale);
        }
        if self.clock.now_ms() >= review.expires {
            return Err(ProtocolError::Expired);
        }
        if review.requires_consent && !payload.consent {
            return Err(ProtocolError::InvalidInput);
        }
        let execution_sequence = self.execution_highwater.next()?;
        self.reserve_receipt()?;
        let review = self.review.take().unwrap();
        let execution = Execution {
            service: caller.service.clone(),
            document: caller.document.clone(),
            binding: ExecutionBinding {
                action,
                execution_sequence,
                fence,
                expected_generation: capture.generation,
            },
        };
        let receipt = Receipt {
            sequence: payload.sequence,
            result_version: Counter::new(1)?,
            admission: Admission::Preparing {},
            durable: Durable::NotAttempted {},
            runtime: Runtime::NotAttempted {},
            diagnostics: empty_diagnostics(),
        };
        self.highest_reserved = payload.sequence;
        self.execution_highwater = execution_sequence;
        self.records.push_back(Record {
            payload,
            receipt: receipt.clone(),
            completed_at: None,
            acknowledged: false,
        });
        self.owned = Some(Owned {
            execution: execution.clone(),
            capture: review.capture,
            request: Some(review.request),
            sequence: Some(receipt.sequence),
            diagnostics: empty_diagnostics(),
            work: review.work,
            preparation_deadline: self
                .clock
                .now_ms()
                .saturating_add(PREPARATION_MS)
                .min(review.expires),
            preparation_released: false,
            prepared: false,
            admitted: false,
            durable: Durable::NotAttempted {},
            runtime: Runtime::NotAttempted {},
            delivery: None,
            reconcile_required: false,
        });
        Ok((
            receipt,
            vec![Effect::Prepare {
                execution,
                attachment: caller.attachment.clone(),
                source_revision: capture.source_revision,
            }],
        ))
    }

    fn reserve_receipt(&mut self) -> Result<(), ProtocolError> {
        self.expire_receipts();
        let completed = self
            .records
            .iter()
            .filter(|r| r.completed_at.is_some())
            .count();
        if completed < COMPLETED_LIMIT {
            return Ok(());
        }
        let oldest_acknowledged = self
            .records
            .iter()
            .position(|r| r.completed_at.is_some() && r.acknowledged);
        if let Some(index) = oldest_acknowledged {
            self.records.remove(index);
            return Ok(());
        }
        Err(ProtocolError::Busy)
    }

    /// Startup and automatic rechecks use no client sequence, receipt, or Retry.
    pub(crate) fn start_system(
        &mut self,
        capture: Capture,
        action: ActionId,
        fence: FenceId,
        work: Work,
    ) -> Result<Vec<Effect>, ProtocolError> {
        if self.owned.is_some() {
            return Err(ProtocolError::Busy);
        }
        if work.editor_integration.allow_retry || work.basic_menu.allow_retry {
            return Err(ProtocolError::InvalidInput);
        }
        bounded_record(&work)?;
        let execution_sequence = self.execution_highwater.next()?;
        let execution = Execution {
            service: self.caller.service.clone(),
            document: self.caller.document.clone(),
            binding: ExecutionBinding {
                action,
                execution_sequence,
                fence,
                expected_generation: capture.generation,
            },
        };
        self.execution_highwater = execution_sequence;
        self.review = None;
        self.pending_recheck = false;
        self.system_runtime = Some(Runtime::NotAttempted {});
        self.owned = Some(Owned {
            execution: execution.clone(),
            capture: capture.clone(),
            request: None,
            sequence: None,
            diagnostics: empty_diagnostics(),
            work,
            preparation_deadline: self.clock.now_ms().saturating_add(PREPARATION_MS),
            preparation_released: false,
            prepared: false,
            admitted: false,
            durable: Durable::NotAttempted {},
            runtime: Runtime::NotAttempted {},
            delivery: None,
            reconcile_required: false,
        });
        Ok(vec![Effect::Prepare {
            execution,
            attachment: self.caller.attachment.clone(),
            source_revision: capture.source_revision,
        }])
    }

    pub(crate) fn request_recheck(&mut self) -> Vec<Effect> {
        if self.pending_recheck {
            return vec![];
        }
        self.pending_recheck = true;
        if self.owned.is_none() {
            return vec![Effect::Recheck];
        }
        vec![]
    }

    pub(crate) fn prepare_ack(
        &mut self,
        caller: &Caller,
        execution: &Execution,
        generation: Counter,
        accepted: bool,
    ) -> Result<Vec<Effect>, ProtocolError> {
        self.check_caller(caller)?;
        self.check_execution(execution)?;
        let owned = self.owned.as_ref().unwrap();
        if owned.admitted {
            return Err(ProtocolError::Stale);
        }
        if self.clock.now_ms() >= owned.preparation_deadline {
            return self.refuse(ProtocolError::Expired);
        }
        if generation != owned.capture.generation {
            return self.refuse(ProtocolError::Stale);
        }
        if !accepted {
            return self.refuse(ProtocolError::Unavailable);
        }
        self.owned.as_mut().unwrap().prepared = true;
        Ok(vec![])
    }

    /// Call only after reacquiring the original service's durable state and
    /// validating its native stamp/before-values against this capture epoch.
    pub(crate) fn admit(
        &mut self,
        execution: &Execution,
        capture: &Capture,
    ) -> Result<Vec<Effect>, ProtocolError> {
        self.check_execution(execution)?;
        let owned = self.owned.as_ref().unwrap();
        if owned.admitted {
            return Err(ProtocolError::Stale);
        }
        if self.clock.now_ms() >= owned.preparation_deadline {
            return self.refuse(ProtocolError::Expired);
        }
        if &owned.capture != capture {
            return self.refuse(ProtocolError::Stale);
        }
        if !owned.prepared {
            return Err(ProtocolError::Busy);
        }
        let owned = self.owned.as_mut().unwrap();
        owned.admitted = true;
        owned.runtime = Runtime::Pending {};
        let effects = if let Some(request) = &owned.request {
            owned.durable = if matches!(request, ReviewRequest::Retry { .. }) {
                Durable::NotNeeded {}
            } else {
                Durable::Pending {}
            };
            vec![Effect::OwnOperation {
                execution: execution.clone(),
                request: request.clone(),
            }]
        } else {
            owned.durable = Durable::NotNeeded {};
            vec![]
        };
        self.publish()?;
        Ok(effects)
    }

    pub(crate) fn durable_completed(
        &mut self,
        execution: &Execution,
        durable: Durable,
    ) -> Result<(), ProtocolError> {
        self.check_execution(execution)?;
        if matches!(
            durable,
            Durable::Pending {} | Durable::NotAttempted {} | Durable::NotNeeded {}
        ) {
            return Err(ProtocolError::InvalidInput);
        }
        let owned = self.owned.as_mut().unwrap();
        if !owned.admitted || !matches!(owned.durable, Durable::Pending {}) {
            return Err(ProtocolError::Stale);
        }
        owned.durable = durable;
        self.publish()
    }

    /// Returns start authority at most once. The transport supplies its reserved
    /// delivery sequence. A reconnect uses Reconcile instead, never this path.
    pub(crate) fn execute(
        &mut self,
        execution: &Execution,
        delivery: Counter,
    ) -> Result<Vec<Effect>, ProtocolError> {
        self.check_execution(execution)?;
        let owned = self.owned.as_mut().unwrap();
        if !owned.admitted || owned.delivery.is_some() || owned.reconcile_required {
            return Err(ProtocolError::Stale);
        }
        let revision = match owned.durable {
            Durable::Saved { revision } => revision,
            Durable::NotNeeded {} => owned.capture.source_revision,
            Durable::Pending {} => return Err(ProtocolError::Busy),
            _ => return Err(ProtocolError::Unavailable),
        };
        if self.clock.now_ms() >= owned.preparation_deadline {
            return Err(ProtocolError::Expired);
        }
        if delivery == Counter::ZERO {
            return Err(ProtocolError::InvalidInput);
        }
        owned.delivery = Some(delivery);
        Ok(vec![Effect::Execute {
            execution: execution.clone(),
            attachment: self.caller.attachment.clone(),
            source_revision: revision,
            work: owned.work.clone(),
        }])
    }

    pub(crate) fn applied(
        &mut self,
        caller: &Caller,
        execution: &Execution,
        delivery: Counter,
        source_revision: Counter,
        report: Report,
    ) -> Result<Vec<Effect>, ProtocolError> {
        self.check_caller(caller)?;
        self.check_execution(execution)?;
        let owned = self.owned.as_ref().unwrap();
        let expected_revision = match owned.durable {
            Durable::Saved { revision } => revision,
            Durable::NotNeeded {} => owned.capture.source_revision,
            _ => return Err(ProtocolError::Stale),
        };
        if owned.delivery != Some(delivery)
            || owned.reconcile_required
            || source_revision != expected_revision
        {
            return Err(ProtocolError::Stale);
        }
        validate_report(&owned.work, &report)?;
        self.set_report(report)?;
        let complete = matches!(
            self.owned.as_ref().unwrap().runtime,
            Runtime::Complete { .. }
        );
        if complete {
            return Ok(self.release_owned());
        }
        Ok(vec![])
    }

    /// Honest terminal reporting does not discharge execution ownership. This
    /// remains possible after the receipt's latest complete version was ACKed.
    pub(crate) fn finalize_unfinished(
        &mut self,
        execution: &Execution,
    ) -> Result<(), ProtocolError> {
        self.check_execution(execution)?;
        let owned = self.owned.as_mut().unwrap();
        if !owned.admitted {
            return Err(ProtocolError::Stale);
        }
        owned.reconcile_required = true;
        if matches!(owned.runtime, Runtime::Pending {}) {
            owned.runtime = Runtime::Unfinished {
                outcomes: unfinished_outcomes(),
            };
            self.publish()?;
        }
        Ok(())
    }

    pub(crate) fn reattach(&mut self, caller: Caller) -> Result<Vec<Effect>, ProtocolError> {
        if caller.service != self.caller.service
            || caller.document != self.caller.document
            || caller.attachment == self.caller.attachment
        {
            return Err(ProtocolError::Stale);
        }
        self.caller = caller;
        self.review = None;
        if let Some(owned) = &mut self.owned {
            if !owned.admitted {
                return self.refuse(ProtocolError::Stale);
            }
            owned.reconcile_required = true;
            return Ok(vec![Effect::Reconcile {
                execution: owned.execution.clone(),
                attachment: self.caller.attachment.clone(),
            }]);
        }
        Ok(vec![])
    }

    pub(crate) fn reconcile(
        &mut self,
        caller: &Caller,
        execution: &Execution,
        consumed: Option<ConsumedExecution>,
        observation: Observation,
    ) -> Result<Vec<Effect>, ProtocolError> {
        self.check_caller(caller)?;
        self.check_execution(execution)?;
        let owned = self.owned.as_ref().unwrap();
        if !owned.admitted || !owned.reconcile_required {
            return Err(ProtocolError::Stale);
        }
        let fields = &observation.0;
        if !fields.planning_current
            || !fields.recorder_healthy
            || fields.entered
            || fields.execution_highwater < execution.binding.execution_sequence
            || fields.owned_execution.0.is_some()
            || fields.generation < owned.capture.generation
            || fields.source_revision
                < match owned.durable {
                    Durable::Saved { revision } => revision,
                    _ => owned.capture.source_revision,
                }
        {
            return Err(ProtocolError::Stale);
        }
        if let Some(consumed) = consumed {
            if owned.delivery.is_none()
                || !matches!(owned.durable, Durable::Saved { .. } | Durable::NotNeeded {})
            {
                return Err(ProtocolError::Stale);
            }
            if consumed.action != execution.binding.action
                || consumed.execution_sequence != execution.binding.execution_sequence
            {
                return Err(ProtocolError::Stale);
            }
            validate_report(&owned.work, &consumed.report)?;
            validate_observed_report(&consumed.report, &observation)?;
            self.set_report(consumed.report)?;
        } else {
            self.finalize_unfinished(execution)?;
        }
        // A fresh complete observation establishes safe current state even when
        // processing could not be proven. Never manufacture a replacement Execute.
        if matches!(self.owned.as_ref().unwrap().durable, Durable::Pending {}) {
            return Ok(vec![]);
        }
        Ok(self.release_owned())
    }

    pub(crate) fn cancel_review(
        &mut self,
        caller: &Caller,
        review: &ReviewId,
    ) -> Result<Vec<Effect>, ProtocolError> {
        self.check_caller(caller)?;
        if let Some(owned) = &self.owned {
            let matches = owned
                .sequence
                .and_then(|sequence| self.records.iter().find(|r| r.payload.sequence == sequence))
                .is_some_and(|record| &record.payload.review == review);
            if matches {
                if owned.admitted {
                    return Ok(vec![]);
                }
                return self.refuse(ProtocolError::Stale);
            }
        }
        if self
            .review
            .as_ref()
            .is_some_and(|retained| &retained.id == review)
        {
            self.review = None;
        }
        Ok(vec![])
    }

    /// Close/invalidation retires review authority. Admitted operations remain owned.
    pub(crate) fn invalidate(&mut self) -> Result<Vec<Effect>, ProtocolError> {
        self.review = None;
        if self.owned.as_ref().is_some_and(|owned| !owned.admitted) {
            return self.refuse(ProtocolError::Stale);
        }
        if let Some(owned) = &mut self.owned {
            let execution = owned.execution.clone();
            let release = !owned.preparation_released;
            owned.preparation_released = true;
            self.finalize_unfinished(&execution)?;
            if release {
                return Ok(vec![Effect::ReleasePreparation { execution }]);
            }
        }
        Ok(vec![])
    }

    pub(crate) fn tick(&mut self) -> Result<Vec<Effect>, ProtocolError> {
        let now = self.clock.now_ms();
        if self
            .review
            .as_ref()
            .is_some_and(|review| now >= review.expires)
        {
            self.review = None;
        }
        self.expire_receipts();
        if let Some(owned) = &mut self.owned {
            if owned.admitted && !owned.preparation_released && now >= owned.preparation_deadline {
                owned.preparation_released = true;
                let execution = owned.execution.clone();
                self.finalize_unfinished(&execution)?;
                return Ok(vec![Effect::ReleasePreparation { execution }]);
            }
        }
        if self
            .owned
            .as_ref()
            .is_some_and(|owned| !owned.admitted && now >= owned.preparation_deadline)
        {
            return self.refuse(ProtocolError::Expired);
        }
        Ok(vec![])
    }

    pub(crate) fn result(
        &mut self,
        caller: &Caller,
        sequence: Counter,
    ) -> Result<Receipt, ProtocolError> {
        self.check_caller(caller)?;
        self.expire_receipts();
        if let Some(record) = self.records.iter().find(|r| r.payload.sequence == sequence) {
            return Ok(record.receipt.clone());
        }
        if sequence <= self.highest_reserved {
            return Err(ProtocolError::Expired);
        }
        Err(ProtocolError::NotReserved)
    }

    pub(crate) fn result_ack(
        &mut self,
        caller: &Caller,
        sequence: Counter,
        version: Counter,
    ) -> Result<(), ProtocolError> {
        let receipt = self.result(caller, sequence)?;
        if receipt.result_version != version {
            return Err(ProtocolError::Stale);
        }
        let record = self
            .records
            .iter_mut()
            .find(|r| r.payload.sequence == sequence)
            .unwrap();
        if record.completed_at.is_some() {
            record.acknowledged = true;
        }
        Ok(())
    }

    fn expire_receipts(&mut self) {
        let now = self.clock.now_ms();
        self.records.retain(|record| {
            record
                .completed_at
                .is_none_or(|at| now.saturating_sub(at) < RECEIPT_MS)
        });
    }

    fn refuse(&mut self, reason: ProtocolError) -> Result<Vec<Effect>, ProtocolError> {
        let owned = self.owned.as_ref().ok_or(ProtocolError::Stale)?;
        if owned.admitted {
            return Err(ProtocolError::Stale);
        }
        if let Some(sequence) = owned.sequence {
            let record = self
                .records
                .iter_mut()
                .find(|r| r.payload.sequence == sequence)
                .unwrap();
            record.receipt.result_version = record.receipt.result_version.next()?;
            record.receipt.admission = Admission::NotAdmitted {
                reason: reason.into(),
            };
            record.completed_at = Some(self.clock.now_ms());
        }
        Ok(self.release_owned())
    }

    fn set_report(&mut self, report: Report) -> Result<(), ProtocolError> {
        let owned = self.owned.as_mut().unwrap();
        let outcomes = RuntimeOutcomes {
            editor_integration: report.editor_integration,
            basic_menu: report.basic_menu,
        };
        owned.runtime = if report.complete {
            Runtime::Complete { outcomes }
        } else {
            Runtime::Unfinished { outcomes }
        };
        owned.diagnostics = report.diagnostics;
        self.publish()
    }

    fn publish(&mut self) -> Result<(), ProtocolError> {
        let owned = self.owned.as_ref().unwrap();
        if let Some(sequence) = owned.sequence {
            // An expired completed receipt is not resurrected by reconciliation.
            if let Some(record) = self
                .records
                .iter_mut()
                .find(|r| r.payload.sequence == sequence)
            {
                let admission = Admission::Admitted {};
                if record.receipt.admission != admission
                    || record.receipt.durable != owned.durable
                    || record.receipt.runtime != owned.runtime
                    || record.receipt.diagnostics != owned.diagnostics
                {
                    record.receipt.result_version = record.receipt.result_version.next()?;
                    record.receipt.admission = admission;
                    record.receipt.durable = owned.durable.clone();
                    record.receipt.runtime = owned.runtime.clone();
                    record.receipt.diagnostics = owned.diagnostics.clone();
                    record.acknowledged = false;
                }
                let terminal = !matches!(
                    owned.durable,
                    Durable::Pending {} | Durable::NotAttempted {}
                ) && matches!(
                    owned.runtime,
                    Runtime::Complete { .. } | Runtime::Unfinished { .. }
                );
                if terminal && record.completed_at.is_none() {
                    record.completed_at = Some(self.clock.now_ms());
                }
            }
        } else {
            self.system_runtime = Some(owned.runtime.clone());
        }
        Ok(())
    }

    fn release_owned(&mut self) -> Vec<Effect> {
        let owned = self.owned.take().unwrap();
        let mut effects = vec![Effect::ReleasePreparation {
            execution: owned.execution,
        }];
        if self.pending_recheck {
            effects.push(Effect::Recheck);
        }
        effects
    }
}

fn empty_diagnostics() -> Diagnostics {
    Diagnostics {
        global: Nullable(None),
        editor_integration: Nullable(None),
        basic_menu: Nullable(None),
    }
}
fn unfinished_outcomes() -> RuntimeOutcomes {
    let outcome = ComponentOutcome {
        outcome: Outcome::Unfinished,
        activation_id: Nullable(None),
    };
    RuntimeOutcomes {
        editor_integration: outcome.clone(),
        basic_menu: outcome,
    }
}

fn validate_report(work: &Work, report: &Report) -> Result<(), ProtocolError> {
    bounded_record(report)?;
    for (work, result) in [
        (&work.editor_integration, &report.editor_integration),
        (&work.basic_menu, &report.basic_menu),
    ] {
        if report.complete && result.outcome == Outcome::Unfinished {
            return Err(ProtocolError::InvalidInput);
        }
        let valid = match result.outcome {
            Outcome::Started => {
                work.action == RuntimeAction::Start && result.activation_id.0.is_some()
            }
            Outcome::Stopped => {
                work.action == RuntimeAction::Stop && result.activation_id == work.activation_id
            }
            Outcome::SetupFailed => work.action == RuntimeAction::Start,
            Outcome::Blocked | Outcome::Departed | Outcome::Unfinished | Outcome::Unchanged => true,
        };
        if !valid {
            return Err(ProtocolError::Stale);
        }
    }
    Ok(())
}
fn validate_observed_report(
    report: &Report,
    observation: &Observation,
) -> Result<(), ProtocolError> {
    for (outcome, instance) in [
        (
            &report.editor_integration,
            &observation.0.editor_integration,
        ),
        (&report.basic_menu, &observation.0.basic_menu),
    ] {
        if outcome.outcome == Outcome::Started && instance.activation_id != outcome.activation_id {
            return Err(ProtocolError::Stale);
        }
        if outcome.outcome == Outcome::Stopped
            && instance.activation_id == outcome.activation_id
            && outcome.activation_id.0.is_some()
        {
            return Err(ProtocolError::Stale);
        }
    }
    Ok(())
}

fn bounded_record<T: serde::Serialize + serde::de::DeserializeOwned>(
    value: &T,
) -> Result<(), ProtocolError> {
    retained_usage(value)?;
    Ok(())
}

#[cfg(test)]
mod tests;
