use super::*;
use crate::plugin_registry::OutcomeUncertainty;

fn disable_menu() -> Vec<BundledChoiceEdit> {
    vec![BundledChoiceEdit {
        component: BundledComponent::BasicMenu,
        expected: true,
        enabled: false,
    }]
}

#[test]
fn worker_initialization_read_batch_and_reopen_preserve_saved_intent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.sqlite");
    let session = create(&path);
    assert!(run(session.handle.read_bundled_choices())
        .unwrap()
        .is_none());
    let first = run(session.handle.ensure_bundled_configuration()).unwrap();
    assert!(first.initialized);
    assert!(first.snapshot.editor_enabled && first.snapshot.menu_enabled);
    assert_eq!(first.snapshot.stamp.revision().value(), 1);
    let saved = run(session
        .handle
        .apply_bundled_choice_batch(first.snapshot.stamp, disable_menu()))
    .unwrap();
    assert_eq!(saved.edits, disable_menu());
    assert_eq!(saved.stamp.revision().value(), 2);
    let checked = run(session.handle.ensure_bundled_configuration()).unwrap();
    assert!(!checked.initialized);
    assert!(!checked.snapshot.menu_enabled);
    assert_eq!(checked.snapshot.stamp.revision().value(), 3);
    run(session.owner.shutdown()).unwrap();
    let reopened = open(&path);
    let snapshot = run(reopened.handle.read_bundled_choices())
        .unwrap()
        .unwrap();
    assert_eq!(snapshot.namespace, checked.snapshot.namespace);
    assert!(snapshot.editor_enabled);
    assert!(!snapshot.menu_enabled);
    assert_eq!(snapshot.stamp.revision().value(), 3);
    run(reopened.owner.shutdown()).unwrap();
}

#[test]
fn malformed_bundled_batches_are_rejected_before_queue_admission() {
    let dir = tempfile::tempdir().unwrap();
    let session = create(&dir.path().join("registry.sqlite"));
    let first = run(session.handle.ensure_bundled_configuration()).unwrap();
    let (started, entering) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let mut active = Box::pin(session.handle.test_submit(move |_| {
        started.send(()).unwrap();
        wait(&released);
        Ok(())
    }));
    enqueue(active.as_mut());
    wait(&entering);
    for edits in [
        vec![],
        vec![disable_menu()[0].clone(); 2],
        vec![disable_menu()[0].clone(); 3],
    ] {
        assert!(matches!(
            run(session
                .handle
                .apply_bundled_choice_batch(first.snapshot.stamp.clone(), edits)),
            Err(RegistryError::InvalidInput(_))
        ));
        assert_eq!(session.handle.test_queue_len(), 0);
    }
    release.send(()).unwrap();
    run(active).unwrap();
    run(session.owner.shutdown()).unwrap();
}

#[test]
fn abandoned_admitted_bundled_write_drains_before_shutdown() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.sqlite");
    let session = create(&path);
    let first = run(session.handle.ensure_bundled_configuration()).unwrap();
    let (started, entering) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let mut active = Box::pin(session.handle.test_submit(move |_| {
        started.send(()).unwrap();
        wait(&released);
        Ok(())
    }));
    enqueue(active.as_mut());
    wait(&entering);
    let mut write = Box::pin(
        session
            .handle
            .apply_bundled_choice_batch(first.snapshot.stamp, disable_menu()),
    );
    enqueue(write.as_mut());
    assert_eq!(session.handle.test_queue_len(), 1);
    drop(write);
    let mut shutdown = Box::pin(session.owner.shutdown());
    enqueue(shutdown.as_mut());
    release.send(()).unwrap();
    run(active).unwrap();
    run(shutdown).unwrap();
    let reopened = open(&path);
    let saved = run(reopened.handle.read_bundled_choices())
        .unwrap()
        .unwrap();
    assert!(!saved.menu_enabled);
    assert_eq!(saved.stamp.revision().value(), 2);
    run(reopened.owner.shutdown()).unwrap();
}

#[test]
fn bundled_worker_faults_preserve_transaction_and_completion_uncertainty() {
    for fault in [
        RegistryWorkerFault::DeferredConstraintCommitFailure,
        RegistryWorkerFault::DropWriteCompletion,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("registry.sqlite");
        let session = create(&path);
        let first = run(session.handle.ensure_bundled_configuration()).unwrap();
        let guard = session
            .handle
            .arm_worker_fault(
                EnablementWriteKind::BundledBatch,
                first.snapshot.stamp.clone(),
                fault,
            )
            .unwrap();
        let result = run(session
            .handle
            .apply_bundled_choice_batch(first.snapshot.stamp.clone(), disable_menu()));
        assert!(guard.is_admitted());
        let transaction = fault == RegistryWorkerFault::DeferredConstraintCommitFailure;
        let expected = if transaction {
            OutcomeUncertainty::Transaction
        } else {
            OutcomeUncertainty::Completion
        };
        assert!(
            matches!(result, Err(RegistryError::OutcomeUnknown(outcome)) if outcome.kind == expected)
        );
        assert_eq!(session.handle.is_service_valid(), !transaction);
        if !transaction {
            assert!(matches!(
                run(session
                    .handle
                    .apply_bundled_choice_batch(first.snapshot.stamp, disable_menu())),
                Err(RegistryError::Conflict(_))
            ));
        }
        run(session.owner.shutdown()).unwrap();
        let reopened = open(&path);
        let saved = run(reopened.handle.read_bundled_choices())
            .unwrap()
            .unwrap();
        assert_eq!(saved.menu_enabled, transaction);
        assert_eq!(
            saved.stamp.revision().value(),
            if transaction { 1 } else { 2 }
        );
        run(reopened.owner.shutdown()).unwrap();
    }
}

#[test]
fn invalid_bundled_read_invalidates_service_and_refuses_later_work() {
    let dir = tempfile::tempdir().unwrap();
    let session = create(&dir.path().join("registry.sqlite"));
    run(session.handle.ensure_bundled_configuration()).unwrap();
    run(session.handle.test_submit(|store| {
        store
            .test_connection()
            .execute("DELETE FROM component_enablement_defaults", [])?;
        Ok(())
    }))
    .unwrap();
    assert!(matches!(
        run(session.handle.read_bundled_choices()),
        Err(RegistryError::RecoveryRequired(_))
    ));
    assert!(!session.handle.is_service_valid());
    assert!(matches!(
        run(session.handle.ensure_bundled_configuration()),
        Err(RegistryError::Unavailable(_))
    ));
    run(session.owner.shutdown()).unwrap();
}
