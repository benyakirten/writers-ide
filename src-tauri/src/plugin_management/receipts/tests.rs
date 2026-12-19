use super::*;
use std::{cell::Cell, rc::Rc};

#[derive(Clone)]
struct TestClock(Rc<Cell<u64>>);
impl Clock for TestClock {
    fn now_ms(&self) -> u64 {
        self.0.get()
    }
}
fn counter(value: u64) -> Counter {
    Counter::new(value).unwrap()
}
fn caller() -> Caller {
    Caller {
        service: ServiceId::parse(&format!("{:032x}", 1)).unwrap(),
        document: DocumentId::parse(&format!("{:032x}", 2)).unwrap(),
        attachment: AttachmentId::parse(&format!("{:032x}", 3)).unwrap(),
    }
}
fn capture() -> Capture {
    Capture {
        epoch: counter(1),
        source_revision: counter(2),
        generation: counter(3),
    }
}
fn work() -> Work {
    let component = ComponentWork {
        action: RuntimeAction::None,
        target: Nullable(None),
        activation_id: Nullable(None),
        allow_retry: false,
    };
    Work {
        editor_integration: component.clone(),
        basic_menu: component,
    }
}
fn report(complete: bool) -> Report {
    let outcome = ComponentOutcome {
        outcome: Outcome::Unchanged,
        activation_id: Nullable(None),
    };
    Report {
        editor_integration: outcome.clone(),
        basic_menu: outcome,
        complete,
        diagnostics: empty_diagnostics(),
    }
}
fn observation(execution: &Execution) -> Observation {
    let instance = InstanceObservation {
        status: InstanceStatus::Inactive,
        activation_id: Nullable(None),
        history: History {
            blocked: false,
            setup: Setup::NotRun,
        },
        unavailable_required_publications: List(vec![]),
    };
    Observation(ObservationFields {
        generation: capture().generation,
        source_revision: counter(9),
        planning_current: true,
        recorder_healthy: true,
        entered: false,
        execution_highwater: execution.binding.execution_sequence,
        owned_execution: Nullable(None),
        editor_integration: instance.clone(),
        basic_menu: instance,
    })
}
fn setup() -> (Bookkeeping<TestClock>, TestClock) {
    let clock = TestClock(Rc::new(Cell::new(100)));
    (Bookkeeping::new(clock.clone(), caller()), clock)
}
fn review(model: &mut Bookkeeping<TestClock>, sequence: u64) -> Confirm {
    let id = ReviewId::parse(&format!("{sequence:032x}")).unwrap();
    model
        .retain_review(
            &caller(),
            id.clone(),
            capture(),
            ReviewRequest::Choice {
                component: super::super::Component::BasicMenu,
                enabled: true,
            },
            false,
            work(),
        )
        .unwrap();
    Confirm {
        review: id,
        sequence: counter(sequence),
        consent: false,
    }
}
fn reserve(model: &mut Bookkeeping<TestClock>, sequence: u64) -> (Confirm, Execution) {
    let payload = review(model, sequence);
    let effects = confirm(model, payload.clone()).unwrap().1;
    assert!(matches!(effects.as_slice(), [Effect::Prepare { .. }]));
    (payload, model.execution().unwrap().clone())
}
fn confirm(
    model: &mut Bookkeeping<TestClock>,
    payload: Confirm,
) -> Result<(Receipt, Vec<Effect>), ProtocolError> {
    let sequence = payload.sequence.get();
    model.confirm(
        &caller(),
        payload,
        &capture(),
        ActionId::parse(&format!("{sequence:032x}")).unwrap(),
        FenceId::parse(&format!("{sequence:032x}")).unwrap(),
    )
}
fn admit(model: &mut Bookkeeping<TestClock>, execution: &Execution) {
    model
        .prepare_ack(&caller(), execution, capture().generation, true)
        .unwrap();
    let effects = model.admit(execution, &capture()).unwrap();
    assert!(matches!(effects.as_slice(), [Effect::OwnOperation { .. }]));
}
fn save(model: &mut Bookkeeping<TestClock>, execution: &Execution) {
    model
        .durable_completed(
            execution,
            Durable::Saved {
                revision: counter(9),
            },
        )
        .unwrap();
}
fn finish(model: &mut Bookkeeping<TestClock>, execution: &Execution) {
    save(model, execution);
    let effects = model.execute(execution, counter(1)).unwrap();
    assert!(matches!(effects.as_slice(), [Effect::Execute { .. }]));
    let effects = model
        .applied(&caller(), execution, counter(1), counter(9), report(true))
        .unwrap();
    assert!(matches!(
        effects.as_slice(),
        [Effect::ReleasePreparation { .. }]
    ));
}

#[test]
fn duplicate_payload_never_restarts_preparation_and_changed_payload_rejects() {
    let (mut model, _) = setup();
    let (payload, execution) = reserve(&mut model, 1);
    let first = model.result(&caller(), counter(1)).unwrap();
    let (duplicate, effects) = confirm(&mut model, payload.clone()).unwrap();
    assert_eq!(first, duplicate);
    assert!(effects.is_empty());
    let mut changed = payload.clone();
    changed.consent = true;
    assert_eq!(
        confirm(&mut model, changed).unwrap_err(),
        ProtocolError::InvalidInput
    );
    assert_eq!(model.highest_reserved(), counter(1));
    model
        .prepare_ack(&caller(), &execution, capture().generation, false)
        .unwrap();
    let (refusal, effects) = confirm(&mut model, payload).unwrap();
    assert!(matches!(refusal.admission, Admission::NotAdmitted { .. }));
    assert!(matches!(refusal.durable, Durable::NotAttempted {}));
    assert!(effects.is_empty());
    assert!(model.execution().is_none());
}

#[test]
fn preparation_cutoff_preserves_owned_save_after_expiry_cancellation_and_disconnect() {
    let (mut model, clock) = setup();
    let (payload, execution) = reserve(&mut model, 1);
    admit(&mut model, &execution);
    assert!(model
        .cancel_review(&caller(), &payload.review)
        .unwrap()
        .is_empty());
    clock.0.set(100 + PREPARATION_MS);
    assert!(matches!(
        model.tick().unwrap().as_slice(),
        [Effect::ReleasePreparation { .. }]
    ));
    assert!(model.tick().unwrap().is_empty());
    save(&mut model, &execution);
    let receipt = model.result(&caller(), counter(1)).unwrap();
    assert!(matches!(receipt.admission, Admission::Admitted {}));
    assert!(matches!(receipt.durable, Durable::Saved { .. }));
    assert!(matches!(receipt.runtime, Runtime::Unfinished { .. }));
    assert_eq!(
        model.execute(&execution, counter(1)).unwrap_err(),
        ProtocolError::Stale
    );
    assert_eq!(model.execution(), Some(&execution));
    let replacement = reattachment();
    assert!(matches!(
        model.reattach(replacement.clone()).unwrap().as_slice(),
        [Effect::Reconcile { .. }]
    ));
    let effects = model
        .reconcile(&replacement, &execution, None, observation(&execution))
        .unwrap();
    assert!(effects
        .iter()
        .all(|effect| !matches!(effect, Effect::Execute { .. } | Effect::OwnOperation { .. })));
    assert!(model.execution().is_none());
}

#[test]
fn exact_preparation_deadline_refuses_and_retains_terminal_sequence() {
    let (mut model, clock) = setup();
    let (payload, execution) = reserve(&mut model, 1);
    model
        .prepare_ack(&caller(), &execution, capture().generation, true)
        .unwrap();
    clock.0.set(100 + PREPARATION_MS);
    let effects = model.admit(&execution, &capture()).unwrap();
    assert!(matches!(
        effects.as_slice(),
        [Effect::ReleasePreparation { .. }]
    ));
    let (receipt, effects) = confirm(&mut model, payload).unwrap();
    assert!(matches!(
        receipt.admission,
        Admission::NotAdmitted {
            reason: RefusalReason::Expired
        }
    ));
    assert!(effects.is_empty());
    assert_eq!(
        model.admit(&execution, &capture()).unwrap_err(),
        ProtocolError::Stale
    );
}

#[test]
fn review_expiry_consent_and_changed_capture_do_not_reserve_sequence() {
    let (mut model, clock) = setup();
    let payload = review(&mut model, 1);
    let mut changed = capture();
    changed.epoch = counter(2);
    assert_eq!(
        model
            .confirm(
                &caller(),
                payload.clone(),
                &changed,
                ActionId::parse(&format!("{:032x}", 1)).unwrap(),
                FenceId::parse(&format!("{:032x}", 1)).unwrap()
            )
            .unwrap_err(),
        ProtocolError::Stale
    );
    clock.0.set(100 + REVIEW_MS);
    assert_eq!(
        confirm(&mut model, payload).unwrap_err(),
        ProtocolError::Expired
    );
    assert_eq!(model.highest_reserved(), Counter::ZERO);
    model.tick().unwrap();
    let payload = review(&mut model, 1);
    model.review.as_mut().unwrap().requires_consent = true;
    assert_eq!(
        confirm(&mut model, payload.clone()).unwrap_err(),
        ProtocolError::InvalidInput
    );
    assert_eq!(model.highest_reserved(), Counter::ZERO);
    let mut consented = payload;
    consented.consent = true;
    confirm(&mut model, consented).unwrap();
}

#[test]
fn changed_capture_after_preparation_is_a_retained_refusal() {
    let (mut model, _) = setup();
    let (_, execution) = reserve(&mut model, 1);
    model
        .prepare_ack(&caller(), &execution, capture().generation, true)
        .unwrap();
    let mut changed = capture();
    changed.epoch = counter(4);
    model.admit(&execution, &changed).unwrap();
    assert!(matches!(
        model.result(&caller(), counter(1)).unwrap().admission,
        Admission::NotAdmitted {
            reason: RefusalReason::Stale
        }
    ));
}

#[test]
fn cancellation_before_admission_is_terminal_but_unknown_query_is_not_cancellation() {
    let (mut model, _) = setup();
    assert_eq!(
        model.result(&caller(), counter(1)).unwrap_err(),
        ProtocolError::NotReserved
    );
    let (payload, _) = reserve(&mut model, 1);
    model.cancel_review(&caller(), &payload.review).unwrap();
    let (receipt, effects) = confirm(&mut model, payload).unwrap();
    assert!(matches!(receipt.admission, Admission::NotAdmitted { .. }));
    assert!(effects.is_empty());
}

#[test]
fn durable_and_runtime_results_and_latest_complete_version_ack_are_independent() {
    let (mut model, _) = setup();
    let (_, execution) = reserve(&mut model, 1);
    admit(&mut model, &execution);
    let preparing = model.result(&caller(), counter(1)).unwrap();
    save(&mut model, &execution);
    let saved = model.result(&caller(), counter(1)).unwrap();
    assert!(saved.result_version > preparing.result_version);
    assert!(matches!(saved.runtime, Runtime::Pending {}));
    model
        .result_ack(&caller(), counter(1), saved.result_version)
        .unwrap();
    assert!(!model.records[0].acknowledged);
    model.execute(&execution, counter(1)).unwrap();
    model
        .applied(&caller(), &execution, counter(1), counter(9), report(true))
        .unwrap();
    let completed = model.result(&caller(), counter(1)).unwrap();
    assert!(completed.result_version > saved.result_version);
    assert!(!model.records[0].acknowledged); // Applied is not resultAck.
    assert_eq!(
        model.result_ack(&caller(), counter(1), saved.result_version),
        Err(ProtocolError::Stale)
    );
    model
        .result_ack(&caller(), counter(1), completed.result_version)
        .unwrap();
    assert!(model.records[0].acknowledged);
    assert_eq!(
        model.durable_completed(&execution, Durable::KnownFailed {}),
        Err(ProtocolError::Stale)
    );
}

#[test]
fn eight_unacknowledged_completed_refuse_ninth_then_oldest_acked_is_evicted() {
    let (mut model, _) = setup();
    for sequence in 1..=8 {
        let (_, execution) = reserve(&mut model, sequence);
        admit(&mut model, &execution);
        finish(&mut model, &execution);
    }
    assert_eq!(model.records.len(), 8);
    let ninth = review(&mut model, 9);
    assert_eq!(
        confirm(&mut model, ninth.clone()).unwrap_err(),
        ProtocolError::Busy
    );
    assert_eq!(model.highest_reserved(), counter(8));
    assert!(model.review.is_some());
    for sequence in [3, 5] {
        let receipt = model.result(&caller(), counter(sequence)).unwrap();
        model
            .result_ack(&caller(), counter(sequence), receipt.result_version)
            .unwrap();
    }
    confirm(&mut model, ninth).unwrap();
    assert_eq!(model.records.len(), 8);
    assert!(model
        .records
        .iter()
        .all(|r| r.payload.sequence != counter(3)));
    assert!(model
        .records
        .iter()
        .any(|r| r.payload.sequence == counter(5)));
    assert_eq!(
        model.result(&caller(), counter(3)).unwrap_err(),
        ProtocolError::Expired
    );
}

#[test]
fn receipt_ttl_never_evicts_pending_and_retired_sequences_never_reexecute() {
    let (mut model, clock) = setup();
    let (payload, execution) = reserve(&mut model, 1);
    admit(&mut model, &execution);
    clock.0.set(100 + RECEIPT_MS * 4);
    assert!(model.result(&caller(), counter(1)).is_ok());
    assert_eq!(model.records.len(), 1);
    save(&mut model, &execution);
    model.finalize_unfinished(&execution).unwrap();
    clock.0.set(clock.now_ms() + RECEIPT_MS);
    assert_eq!(
        model.result(&caller(), counter(1)).unwrap_err(),
        ProtocolError::Expired
    );
    assert_eq!(
        confirm(&mut model, payload).unwrap_err(),
        ProtocolError::Expired
    );
    assert_eq!(model.execution(), Some(&execution));
    assert_eq!(model.highest_reserved(), counter(1));
}

fn reattachment() -> Caller {
    let mut caller = caller();
    caller.attachment = AttachmentId::parse(&format!("{:032x}", 4)).unwrap();
    caller
}

#[test]
fn reconnect_uses_new_channel_evidence_never_replays_execution() {
    let (mut model, _) = setup();
    let (_, execution) = reserve(&mut model, 1);
    admit(&mut model, &execution);
    save(&mut model, &execution);
    model.execute(&execution, counter(7)).unwrap();
    let replacement = reattachment();
    let effects = model.reattach(replacement.clone()).unwrap();
    assert!(matches!(effects.as_slice(), [Effect::Reconcile { .. }]));
    assert_eq!(
        model
            .applied(&caller(), &execution, counter(7), counter(9), report(true))
            .unwrap_err(),
        ProtocolError::Stale
    );
    assert_eq!(
        model.execute(&execution, counter(8)).unwrap_err(),
        ProtocolError::Stale
    );
    let consumed = ConsumedExecution {
        action: execution.binding.action.clone(),
        execution_sequence: execution.binding.execution_sequence,
        report: report(true),
    };
    let effects = model
        .reconcile(
            &replacement,
            &execution,
            Some(consumed),
            observation(&execution),
        )
        .unwrap();
    assert!(effects
        .iter()
        .all(|e| !matches!(e, Effect::Execute { .. } | Effect::OwnOperation { .. })));
    let receipt = model.result(&replacement, counter(1)).unwrap();
    assert!(matches!(receipt.runtime, Runtime::Complete { .. }));
    assert!(model.execution().is_none());
}

#[test]
fn missing_consumed_record_requires_safe_fresh_observation_and_preserves_unfinished() {
    let (mut model, _) = setup();
    let (_, execution) = reserve(&mut model, 1);
    admit(&mut model, &execution);
    save(&mut model, &execution);
    let replacement = reattachment();
    model.reattach(replacement.clone()).unwrap();
    let mut unsafe_observation = observation(&execution);
    unsafe_observation.0.entered = true;
    assert_eq!(
        model
            .reconcile(&replacement, &execution, None, unsafe_observation)
            .unwrap_err(),
        ProtocolError::Stale
    );
    assert_eq!(model.execution(), Some(&execution));
    model
        .reconcile(&replacement, &execution, None, observation(&execution))
        .unwrap();
    assert!(matches!(
        model.result(&replacement, counter(1)).unwrap().runtime,
        Runtime::Unfinished { .. }
    ));
}

#[test]
fn ack_and_expiry_of_unfinished_receipt_never_discharge_execution_or_resurrect_history() {
    let (mut model, clock) = setup();
    let (_, execution) = reserve(&mut model, 1);
    admit(&mut model, &execution);
    save(&mut model, &execution);
    model.finalize_unfinished(&execution).unwrap();
    let receipt = model.result(&caller(), counter(1)).unwrap();
    model
        .result_ack(&caller(), counter(1), receipt.result_version)
        .unwrap();
    assert_eq!(model.execution(), Some(&execution));
    assert_eq!(
        model
            .start_system(
                capture(),
                execution.binding.action.clone(),
                execution.binding.fence.clone(),
                work()
            )
            .unwrap_err(),
        ProtocolError::Busy
    );
    clock.0.set(100 + RECEIPT_MS);
    model.tick().unwrap();
    assert!(model.records.is_empty());
    assert_eq!(model.execution(), Some(&execution));
    let replacement = reattachment();
    model.reattach(replacement.clone()).unwrap();
    model
        .reconcile(&replacement, &execution, None, observation(&execution))
        .unwrap();
    assert!(model.records.is_empty());
    assert!(model.execution().is_none());
}

#[test]
fn explicit_and_system_work_share_single_lane_and_rechecks_coalesce() {
    let (mut model, _) = setup();
    let (payload, execution) = reserve(&mut model, 1);
    assert_eq!(
        model
            .start_system(
                capture(),
                execution.binding.action.clone(),
                execution.binding.fence.clone(),
                work()
            )
            .unwrap_err(),
        ProtocolError::Busy
    );
    for _ in 0..100 {
        assert!(model.request_recheck().is_empty());
    }
    let effects = model.cancel_review(&caller(), &payload.review).unwrap();
    assert_eq!(
        effects
            .iter()
            .filter(|e| matches!(e, Effect::Recheck))
            .count(),
        1
    );
    let action = ActionId::parse(&format!("{:032x}", 20)).unwrap();
    let fence = FenceId::parse(&format!("{:032x}", 21)).unwrap();
    model
        .start_system(capture(), action, fence, work())
        .unwrap();
    assert_eq!(model.highest_reserved(), counter(1));
    assert_eq!(model.records.len(), 1);
    let payload = Confirm {
        review: payload.review,
        sequence: counter(2),
        consent: false,
    };
    assert_eq!(
        confirm(&mut model, payload).unwrap_err(),
        ProtocolError::Busy
    );
    let system = model.execution().unwrap().clone();
    model
        .prepare_ack(&caller(), &system, capture().generation, true)
        .unwrap();
    assert!(model.admit(&system, &capture()).unwrap().is_empty());
    model.execute(&system, counter(2)).unwrap();
    model
        .applied(
            &caller(),
            &system,
            counter(2),
            capture().source_revision,
            report(true),
        )
        .unwrap();
    assert!(matches!(
        model.system_runtime(),
        Some(Runtime::Complete { .. })
    ));
    assert_eq!(model.records.len(), 1);
    assert_eq!(model.highest_reserved(), counter(1));
}

#[test]
fn stale_service_document_fence_generation_and_delivery_cannot_complete_work() {
    let (mut model, _) = setup();
    let (_, execution) = reserve(&mut model, 1);
    let mut foreign = execution.clone();
    foreign.service = ServiceId::parse(&format!("{:032x}", 100)).unwrap();
    assert_eq!(
        model.admit(&foreign, &capture()).unwrap_err(),
        ProtocolError::Stale
    );
    foreign = execution.clone();
    foreign.document = DocumentId::parse(&format!("{:032x}", 100)).unwrap();
    assert_eq!(
        model.admit(&foreign, &capture()).unwrap_err(),
        ProtocolError::Stale
    );
    foreign = execution.clone();
    foreign.binding.fence = FenceId::parse(&format!("{:032x}", 100)).unwrap();
    assert_eq!(
        model
            .prepare_ack(&caller(), &foreign, capture().generation, true)
            .unwrap_err(),
        ProtocolError::Stale
    );
    admit(&mut model, &execution);
    save(&mut model, &execution);
    model.execute(&execution, counter(4)).unwrap();
    assert_eq!(
        model.execute(&execution, counter(4)).unwrap_err(),
        ProtocolError::Stale
    );
    assert_eq!(
        model
            .applied(&caller(), &execution, counter(5), counter(9), report(true))
            .unwrap_err(),
        ProtocolError::Stale
    );
    assert_eq!(
        model
            .applied(&caller(), &execution, counter(4), counter(8), report(true))
            .unwrap_err(),
        ProtocolError::Stale
    );
    assert_eq!(model.execution(), Some(&execution));
    let mut foreign_caller = reattachment();
    // Same-service foreign document cannot inherit the execution.
    foreign_caller.document = DocumentId::parse(&format!("{:032x}", 100)).unwrap();
    assert_eq!(
        model.reattach(foreign_caller).unwrap_err(),
        ProtocolError::Stale
    );
}

#[test]
fn unknown_durable_outcome_is_not_rewritten_or_replayed() {
    for kind in [Uncertainty::Transaction, Uncertainty::Completion] {
        let (mut model, _) = setup();
        let (_, execution) = reserve(&mut model, 1);
        admit(&mut model, &execution);
        let unknown = Durable::Unknown { kind };
        model
            .durable_completed(&execution, unknown.clone())
            .unwrap();
        assert_eq!(
            model.durable_completed(&execution, Durable::KnownFailed {}),
            Err(ProtocolError::Stale)
        );
        assert_eq!(
            model.execute(&execution, counter(1)).unwrap_err(),
            ProtocolError::Unavailable
        );
        model.finalize_unfinished(&execution).unwrap();
        let replacement = reattachment();
        model.reattach(replacement.clone()).unwrap();
        model
            .reconcile(&replacement, &execution, None, observation(&execution))
            .unwrap();
        assert_eq!(
            model.result(&replacement, counter(1)).unwrap().durable,
            unknown
        );
    }
}

#[test]
fn exhaustion_refuses_new_admission_without_wrapping_or_blocking_queries() {
    let (mut model, _) = setup();
    model.highest_reserved = counter(i64::MAX as u64);
    assert_eq!(model.next_sequence(), None);
    assert_eq!(
        model.result(&caller(), counter(1)).unwrap_err(),
        ProtocolError::Expired
    );
    model.highest_reserved = Counter::ZERO;
    model.execution_highwater = counter(i64::MAX as u64);
    let payload = review(&mut model, 1);
    assert_eq!(
        confirm(&mut model, payload).unwrap_err(),
        ProtocolError::LimitExceeded
    );
    assert_eq!(model.highest_reserved(), Counter::ZERO);
    assert!(model.records.is_empty());
    assert!(model.invalidate().unwrap().is_empty());
}

#[test]
fn pending_plus_completed_history_stays_bounded_under_repeated_actions() {
    let (mut model, _) = setup();
    for sequence in 1..=100 {
        let (_, execution) = reserve(&mut model, sequence);
        assert!(model.records.len() <= COMPLETED_LIMIT + 1);
        assert_eq!(
            model
                .records
                .iter()
                .filter(|r| r.completed_at.is_none())
                .count(),
            1
        );
        admit(&mut model, &execution);
        finish(&mut model, &execution);
        assert!(model.records.len() <= COMPLETED_LIMIT);
        let receipt = model.result(&caller(), counter(sequence)).unwrap();
        model
            .result_ack(&caller(), counter(sequence), receipt.result_version)
            .unwrap();
    }
    assert_eq!(model.highest_reserved(), counter(100));
    assert_eq!(
        model.result(&caller(), counter(1)).unwrap_err(),
        ProtocolError::Expired
    );
}

#[test]
fn invalid_reports_cannot_widen_reviewed_work_or_claim_completion() {
    let (mut model, _) = setup();
    let (_, execution) = reserve(&mut model, 1);
    admit(&mut model, &execution);
    save(&mut model, &execution);
    model.execute(&execution, counter(1)).unwrap();
    let mut invalid = report(true);
    invalid.editor_integration.outcome = Outcome::Started;
    invalid.editor_integration.activation_id =
        Nullable(Some(ActivationId::new("new-activation").unwrap()));
    assert_eq!(
        model
            .applied(&caller(), &execution, counter(1), counter(9), invalid)
            .unwrap_err(),
        ProtocolError::Stale
    );
    let mut invalid = report(true);
    invalid.basic_menu.outcome = Outcome::Unfinished;
    assert_eq!(
        model
            .applied(&caller(), &execution, counter(1), counter(9), invalid)
            .unwrap_err(),
        ProtocolError::InvalidInput
    );
}

#[test]
fn invalidation_suppresses_execution_without_cancelling_owned_save() {
    let (mut model, _) = setup();
    let (_, execution) = reserve(&mut model, 1);
    admit(&mut model, &execution);
    let effects = model.invalidate().unwrap();
    assert!(matches!(
        effects.as_slice(),
        [Effect::ReleasePreparation { .. }]
    ));
    assert!(model.invalidate().unwrap().is_empty());
    save(&mut model, &execution);
    assert_eq!(
        model.execute(&execution, counter(1)).unwrap_err(),
        ProtocolError::Stale
    );
    let effects = model
        .reconcile(&caller(), &execution, None, observation(&execution))
        .unwrap();
    assert!(effects
        .iter()
        .all(|effect| !matches!(effect, Effect::Execute { .. })));
    assert!(matches!(
        model.result(&caller(), counter(1)).unwrap().durable,
        Durable::Saved { .. }
    ));
}

#[test]
fn reconciliation_does_not_discharge_a_pending_durable_operation() {
    let (mut model, _) = setup();
    let (_, execution) = reserve(&mut model, 1);
    admit(&mut model, &execution);
    let replacement = reattachment();
    model.reattach(replacement.clone()).unwrap();
    assert!(model
        .reconcile(&replacement, &execution, None, observation(&execution))
        .unwrap()
        .is_empty());
    assert_eq!(model.execution(), Some(&execution));
    save(&mut model, &execution);
    let mut stale = observation(&execution);
    stale.0.source_revision = counter(8);
    assert_eq!(
        model
            .reconcile(&replacement, &execution, None, stale)
            .unwrap_err(),
        ProtocolError::Stale
    );
    model
        .reconcile(&replacement, &execution, None, observation(&execution))
        .unwrap();
    assert!(model.execution().is_none());
}

fn assert_consumed_rejected_before_dispatch(durable: Durable, delivery: Option<Counter>) {
    let (mut model, _) = setup();
    let (_, execution) = reserve(&mut model, 1);
    admit(&mut model, &execution);
    let pending = matches!(durable, Durable::Pending {});
    if !pending {
        model
            .durable_completed(&execution, durable.clone())
            .unwrap();
    }
    // A synthetic delivery marker also checks the durable-outcome guard alone.
    model.owned.as_mut().unwrap().delivery = delivery;
    let replacement = reattachment();
    model.reattach(replacement.clone()).unwrap();
    let receipt = model.result(&replacement, counter(1)).unwrap();
    let runtime = model.owned.as_ref().unwrap().runtime.clone();
    for complete in [true, false] {
        let consumed = ConsumedExecution {
            action: execution.binding.action.clone(),
            execution_sequence: execution.binding.execution_sequence,
            report: report(complete),
        };
        assert_eq!(
            model.reconcile(
                &replacement,
                &execution,
                Some(consumed),
                observation(&execution)
            ),
            Err(ProtocolError::Stale)
        );
        assert_eq!(model.result(&replacement, counter(1)).unwrap(), receipt);
        assert_eq!(model.execution(), Some(&execution));
        let owned = model.owned.as_ref().unwrap();
        assert_eq!(owned.durable, durable);
        assert_eq!(owned.runtime, runtime);
        assert_eq!(owned.delivery, delivery);
        assert!(owned.admitted);
        assert!(owned.reconcile_required);
    }
    // Missing processing evidence remains an honest Unfinished result. Only
    // pending durable work must retain the independent execution obligation.
    let effects = model
        .reconcile(&replacement, &execution, None, observation(&execution))
        .unwrap();
    assert!(effects
        .iter()
        .all(|effect| !matches!(effect, Effect::Execute { .. } | Effect::OwnOperation { .. })));
    let unfinished = model.result(&replacement, counter(1)).unwrap();
    assert_eq!(unfinished.durable, durable);
    assert!(matches!(unfinished.runtime, Runtime::Unfinished { .. }));
    assert_eq!(model.execution().is_some(), pending);
}

#[test]
fn reconcile_rejects_consumed_evidence_while_durable_work_is_pending() {
    assert_consumed_rejected_before_dispatch(Durable::Pending {}, None);
}

#[test]
fn reconcile_rejects_consumed_evidence_after_save_before_execute_dispatch() {
    assert_consumed_rejected_before_dispatch(
        Durable::Saved {
            revision: counter(9),
        },
        None,
    );
}

#[test]
fn reconcile_rejects_consumed_evidence_for_failed_or_unknown_durable_outcomes() {
    for durable in [
        Durable::Conflict {},
        Durable::KnownFailed {},
        Durable::Unknown {
            kind: Uncertainty::Transaction,
        },
        Durable::Unknown {
            kind: Uncertainty::Completion,
        },
    ] {
        assert_consumed_rejected_before_dispatch(durable, None);
    }
}

#[test]
fn reconcile_requires_executable_durable_outcome_even_with_delivery_marker() {
    for durable in [
        Durable::Pending {},
        Durable::Conflict {},
        Durable::KnownFailed {},
        Durable::Unknown {
            kind: Uncertainty::Transaction,
        },
        Durable::Unknown {
            kind: Uncertainty::Completion,
        },
    ] {
        assert_consumed_rejected_before_dispatch(durable, Some(counter(1)));
    }
}

#[test]
fn diagnostic_changes_advance_one_version_and_clear_previous_result_ack() {
    let (mut model, _) = setup();
    let (_, execution) = reserve(&mut model, 1);
    admit(&mut model, &execution);
    save(&mut model, &execution);
    model.execute(&execution, counter(1)).unwrap();
    let mut incomplete = report(false);
    incomplete.diagnostics.global = Nullable(Some(Diagnostic::new("first report").unwrap()));
    let before = model.result(&caller(), counter(1)).unwrap();
    model
        .applied(
            &caller(),
            &execution,
            counter(1),
            counter(9),
            incomplete.clone(),
        )
        .unwrap();
    let first = model.result(&caller(), counter(1)).unwrap();
    assert_eq!(first.result_version, before.result_version.next().unwrap());
    model
        .result_ack(&caller(), counter(1), first.result_version)
        .unwrap();
    incomplete.diagnostics.global = Nullable(Some(Diagnostic::new("updated report").unwrap()));
    model
        .applied(&caller(), &execution, counter(1), counter(9), incomplete)
        .unwrap();
    let second = model.result(&caller(), counter(1)).unwrap();
    assert_eq!(second.result_version, first.result_version.next().unwrap());
    assert!(!model.records[0].acknowledged);
}

#[test]
fn bounded_record_charges_both_representations_and_worst_case_escaping() {
    let oversized = serde_json::json!({ "items": vec!["\0".repeat(512); 8] });
    assert_eq!(
        bounded_record(&oversized),
        Err(ProtocolError::LimitExceeded)
    );
    let mut maximum = report(false);
    let diagnostic = Diagnostic::new(&"\0".repeat(512)).unwrap();
    maximum.diagnostics = Diagnostics {
        global: Nullable(Some(diagnostic.clone())),
        editor_integration: Nullable(Some(diagnostic.clone())),
        basic_menu: Nullable(Some(diagnostic)),
    };
    let usage = retained_usage(&maximum).unwrap();
    assert!(usage.encoded > 8 * 1024);
    assert!(usage.total().unwrap() <= RETAINED_CAP);
    assert!(bounded_record(&maximum).is_ok());
    let receipt = Receipt {
        sequence: counter(i64::MAX as u64),
        result_version: counter(i64::MAX as u64),
        admission: Admission::Admitted {},
        durable: Durable::Saved {
            revision: counter(i64::MAX as u64),
        },
        runtime: Runtime::Unfinished {
            outcomes: unfinished_outcomes(),
        },
        diagnostics: maximum.diagnostics,
    };
    assert!(retained_usage(&receipt).unwrap().total().unwrap() + 512 < RETAINED_CAP);
}
