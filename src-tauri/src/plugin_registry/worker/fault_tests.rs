use super::*;
use crate::plugin_registry::OutcomeUncertainty;

fn kind(policy: bool) -> EnablementWriteKind {
    if policy {
        EnablementWriteKind::BlockedActivationPolicy
    } else {
        EnablementWriteKind::Batch
    }
}

#[test]
fn worker_fault_deferred_commit_uses_real_poisoning_and_survives_guard_drop_after_admission() {
    for policy in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("registry.sqlite");
        let session = create(&path);
        let original = install(&session.handle);
        let control = session.owner.control();
        let mut validity = session.handle.observe_validity().unwrap();
        let guard = session
            .handle
            .arm_worker_fault(
                kind(policy),
                original.stamp.clone(),
                RegistryWorkerFault::DeferredConstraintCommitFailure,
            )
            .unwrap();
        let (started, entering) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let mut active = Box::pin(session.handle.test_submit(move |_| {
            started.send(()).unwrap();
            wait(&released);
            Ok(())
        }));
        enqueue(active.as_mut());
        wait(&entering);
        let mut uncertain = Box::pin(stamped_write(&session.handle, &original, policy));
        enqueue(uncertain.as_mut());
        assert!(guard.is_admitted());
        drop(guard);
        let mut queued = Box::pin(stamped_write(&session.handle, &original, !policy));
        enqueue(queued.as_mut());
        release.send(()).unwrap();
        run(active).unwrap();
        assert!(matches!(
            run(uncertain),
            Err(RegistryError::OutcomeUnknown(outcome))
                if outcome.kind == OutcomeUncertainty::Transaction
        ));
        assert!(!session.handle.is_service_valid());
        assert_eq!(
            control.snapshot().recovery_cause,
            Some(RecoveryCause::TransactionUncertain)
        );
        assert_eq!(
            control.snapshot().phase,
            LifecyclePhase::RecoveryOnly(RecoveryKind::TransactionUncertain)
        );
        run(validity.invalidated());
        assert!(matches!(run(queued), Err(RegistryError::Unavailable(_))));
        assert!(matches!(
            run(session.handle.read_enablement()),
            Err(RegistryError::Unavailable(_))
        ));
        run(session.owner.shutdown()).unwrap();
        let reopened = open(&path);
        let after = run(reopened.handle.read_enablement()).unwrap();
        assert_eq!(after.stamp.revision(), original.stamp.revision());
        assert_eq!(after.packages, original.packages);
        assert_eq!(
            after.blocked_activation_policy,
            original.blocked_activation_policy
        );
        // Temporary fault objects do not survive worker replacement.
        run(stamped_write(&reopened.handle, &after, policy)).unwrap();
        run(reopened.owner.shutdown()).unwrap();
    }
}

#[test]
fn worker_fault_completion_loss_commits_once_without_invalidating_for_both_write_kinds() {
    for policy in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("registry.sqlite");
        let session = create(&path);
        let original = install(&session.handle);
        let control = session.owner.control();
        let before = control.snapshot();
        let guard = session
            .handle
            .arm_worker_fault(
                kind(policy),
                original.stamp.clone(),
                RegistryWorkerFault::DropWriteCompletion,
            )
            .unwrap();
        assert!(matches!(
            run(stamped_write(&session.handle, &original, policy)),
            Err(RegistryError::OutcomeUnknown(outcome))
                if outcome.kind == OutcomeUncertainty::Completion
        ));
        assert!(guard.is_admitted());
        assert!(session.handle.is_service_valid());
        assert_eq!(control.snapshot(), before);
        let after = run(session.handle.read_enablement()).unwrap();
        assert_eq!(
            after.stamp.revision().value(),
            original.stamp.revision().value() + 1
        );
        if policy {
            assert_eq!(
                after.blocked_activation_policy,
                BlockedActivationPolicy::Manual
            );
        } else {
            assert_eq!(
                after.packages[0].components[0].application_choice,
                edit(&original).enabled
            );
        }
        // No replay: the original stamp conflicts, and a fresh write is unaffected.
        assert!(matches!(
            run(stamped_write(&session.handle, &original, policy)),
            Err(RegistryError::Conflict(_))
        ));
        run(stamped_write(&session.handle, &after, policy)).unwrap();
        let saved = run(session.handle.read_enablement()).unwrap();
        assert_eq!(
            saved.stamp.revision().value(),
            original.stamp.revision().value() + 2
        );
        run(session.owner.shutdown()).unwrap();
        let reopened = open(&path);
        let durable = run(reopened.handle.read_enablement()).unwrap();
        assert_eq!(durable.stamp.revision(), saved.stamp.revision());
        assert_eq!(durable.packages, saved.packages);
        assert_eq!(
            durable.blocked_activation_policy,
            saved.blocked_activation_policy
        );
        drop(guard);
        run(reopened.owner.shutdown()).unwrap();
    }
}

#[test]
fn worker_fault_ignores_reads_other_kinds_foreign_stamps_and_other_services() {
    let dir = tempfile::tempdir().unwrap();
    let session = create(&dir.path().join("registry.sqlite"));
    let original = install(&session.handle);
    let other = create(&dir.path().join("other.sqlite"));
    let foreign = install(&other.handle);
    let guard = session
        .handle
        .arm_worker_fault(
            EnablementWriteKind::Batch,
            original.stamp.clone(),
            RegistryWorkerFault::DropWriteCompletion,
        )
        .unwrap();
    assert!(session
        .handle
        .arm_worker_fault(
            EnablementWriteKind::Batch,
            original.stamp.clone(),
            RegistryWorkerFault::DeferredConstraintCommitFailure,
        )
        .is_err());
    run(session.handle.read_enablement()).unwrap();
    assert!(!guard.is_admitted());
    assert!(matches!(
        run(session.handle.set_blocked_activation_policy(
            original.stamp.clone(),
            BlockedActivationPolicy::Manual,
            BlockedActivationPolicy::Automatic,
        )),
        Err(RegistryError::Conflict(_))
    ));
    assert!(matches!(
        run(session
            .handle
            .apply_enablement_batch(foreign.stamp.clone(), vec![edit(&original)],)),
        Err(RegistryError::Conflict(_))
    ));
    run(stamped_write(&other.handle, &foreign, false)).unwrap();
    assert!(!guard.is_admitted());
    assert!(
        matches!(run(stamped_write(&session.handle, &original, false)),
        Err(RegistryError::OutcomeUnknown(outcome)) if outcome.kind == OutcomeUncertainty::Completion)
    );
    assert!(guard.is_admitted());
    run(session.owner.shutdown()).unwrap();
    run(other.owner.shutdown()).unwrap();
}

#[test]
fn worker_fault_guard_cancels_only_its_own_unadmitted_arm() {
    let dir = tempfile::tempdir().unwrap();
    let session = create(&dir.path().join("registry.sqlite"));
    let original = install(&session.handle);
    let canceled = session
        .handle
        .arm_worker_fault(
            EnablementWriteKind::Batch,
            original.stamp.clone(),
            RegistryWorkerFault::DeferredConstraintCommitFailure,
        )
        .unwrap();
    assert!(!canceled.is_admitted());
    drop(canceled);
    run(stamped_write(&session.handle, &original, false)).unwrap();
    let after = run(session.handle.read_enablement()).unwrap();
    let old = session
        .handle
        .arm_worker_fault(
            EnablementWriteKind::Batch,
            after.stamp.clone(),
            RegistryWorkerFault::DropWriteCompletion,
        )
        .unwrap();
    assert!(run(stamped_write(&session.handle, &after, false)).is_err());
    assert!(old.is_admitted());
    let current = run(session.handle.read_enablement()).unwrap();
    let new = session
        .handle
        .arm_worker_fault(
            EnablementWriteKind::Batch,
            current.stamp.clone(),
            RegistryWorkerFault::DropWriteCompletion,
        )
        .unwrap();
    drop(old);
    assert!(
        matches!(run(stamped_write(&session.handle, &current, false)),
        Err(RegistryError::OutcomeUnknown(outcome)) if outcome.kind == OutcomeUncertainty::Completion)
    );
    assert!(new.is_admitted());
    run(session.owner.shutdown()).unwrap();
}

#[test]
fn worker_fault_queue_refusal_does_not_consume_arm() {
    let dir = tempfile::tempdir().unwrap();
    let session = create(&dir.path().join("registry.sqlite"));
    let original = install(&session.handle);
    let guard = session
        .handle
        .arm_worker_fault(
            EnablementWriteKind::Batch,
            original.stamp.clone(),
            RegistryWorkerFault::DropWriteCompletion,
        )
        .unwrap();
    let (started, entering) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let mut active = Box::pin(session.handle.test_submit(move |_| {
        started.send(()).unwrap();
        wait(&released);
        Ok(())
    }));
    enqueue(active.as_mut());
    wait(&entering);
    let mut reads = Vec::new();
    for _ in 0..8 {
        let mut read = Box::pin(session.handle.read_enablement());
        enqueue(read.as_mut());
        reads.push(read);
    }
    assert!(matches!(
        run(stamped_write(&session.handle, &original, false)),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert!(!guard.is_admitted());
    release.send(()).unwrap();
    run(active).unwrap();
    for read in reads {
        run(read).unwrap();
    }
    assert!(
        matches!(run(stamped_write(&session.handle, &original, false)),
        Err(RegistryError::OutcomeUnknown(outcome)) if outcome.kind == OutcomeUncertainty::Completion)
    );
    assert!(guard.is_admitted());
    run(session.owner.shutdown()).unwrap();
}

#[test]
fn worker_fault_known_write_failure_cleans_up_deferred_fault_and_closed_service_refuses_arm() {
    let dir = tempfile::tempdir().unwrap();
    let session = create(&dir.path().join("registry.sqlite"));
    let original = install(&session.handle);
    let guard = session
        .handle
        .arm_worker_fault(
            EnablementWriteKind::BlockedActivationPolicy,
            original.stamp.clone(),
            RegistryWorkerFault::DeferredConstraintCommitFailure,
        )
        .unwrap();
    assert!(matches!(
        run(session.handle.set_blocked_activation_policy(
            original.stamp.clone(),
            BlockedActivationPolicy::Manual,
            BlockedActivationPolicy::Automatic,
        )),
        Err(RegistryError::Conflict(_))
    ));
    assert!(guard.is_admitted());
    assert!(session.handle.is_service_valid());
    run(stamped_write(&session.handle, &original, true)).unwrap();
    let handle = session.handle.clone();
    run(session.owner.shutdown()).unwrap();
    assert!(matches!(
        handle.arm_worker_fault(
            EnablementWriteKind::Batch,
            original.stamp,
            RegistryWorkerFault::DropWriteCompletion,
        ),
        Err(RegistryError::Unavailable(_))
    ));
}
