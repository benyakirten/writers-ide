use super::*;
use crate::plugin_integrity::{create_record, verify_package, IntegrityLimits};
use lifecycle::{RecoveryCause, RecoveryKind};
use rusqlite::OptionalExtension;
use std::{
    future::Future,
    path::Path,
    pin::Pin,
    sync::mpsc,
    task::{Context, Poll, Wake, Waker},
    time::{Duration, Instant},
};

#[path = "fault_tests.rs"]
mod fault_adapter_tests;

#[path = "bundled_tests.rs"]
mod bundled_tests;

const TIMEOUT: Duration = Duration::from_secs(10);

fn limits() -> RegistryLimits {
    RegistryLimits {
        integrity: IntegrityLimits::default(),
        max_rows: 512,
        max_snapshot_bytes: 1024 * 1024,
        max_text_bytes: 65536,
        max_location_bytes: 4096,
        max_review_items: 100,
    }
}

fn capacity() -> RegistryCapacity {
    RegistryCapacity::with_observers(8, 4, 4).unwrap()
}

fn wait<T>(receiver: &mpsc::Receiver<T>) -> T {
    receiver
        .recv_timeout(TIMEOUT)
        .expect("worker barrier timed out")
}

fn enqueue<F: Future>(future: Pin<&mut F>) {
    assert!(future
        .poll(&mut Context::from_waker(Waker::noop()))
        .is_pending());
}

// Bound lost completions as well as the channel barriers. Shutdown needs a runtime.
fn run<F: Future>(future: F) -> F::Output {
    struct ThreadWake(thread::Thread);
    impl Wake for ThreadWake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let entered = runtime.enter();
    let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    let deadline = Instant::now() + TIMEOUT;
    let result = loop {
        if let Poll::Ready(result) = future.as_mut().poll(&mut context) {
            break Some(result);
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            break None;
        };
        thread::park_timeout(remaining);
    };
    drop(entered);
    runtime.shutdown_background();
    result.expect("worker future did not complete within ten seconds")
}

fn create(path: &Path) -> RegistrySession {
    run(Registry::create(path.to_owned(), limits(), capacity())).unwrap()
}

fn open(path: &Path) -> RegistrySession {
    run(Registry::open(path.to_owned(), limits(), capacity())).unwrap()
}

// Build real accepted records so reopen/replacement also exercises ready validation.
// The publication receipt is a test prerequisite, not a production publication claim.
fn install(handle: &RegistryHandle) -> EnablementSnapshot {
    let source = tempfile::tempdir().unwrap();
    std::fs::write(
        source.path().join("manifest.toml"),
        r#"manifest_version = 1
[package]
name = "sample"
display_name = "Sample"
version = "1.0.0"
description = "Package description"
[[components]]
id = "main"
display_name = "Main"
description = "Component description"
kind = "frontend"
entry = "main.js"
runtime_profile = "writers-ide.frontend/1"
activation_scope = "application"
default_enabled = true
capabilities = []
permissions = []
"#,
    )
    .unwrap();
    std::fs::write(source.path().join("main.js"), b"export default {};").unwrap();
    let limits = limits();
    let record = create_record(source.path(), &limits.integrity).unwrap();
    let verified = verify_package(source.path(), &record, &limits.integrity).unwrap();
    let prepared =
        PreparedArtifact::from_verified(&verified, &source.path().join("artifacts"), &limits)
            .unwrap();
    let receipt = PublicationReceipt::for_test(&prepared);
    let artifact = run(handle.accept_artifact(prepared, receipt)).unwrap();
    let details = run(handle.package_details(artifact.package)).unwrap();
    run(handle.change_installation(
        InstallationExpectation::Existing(details.installation),
        InstallationAction::Install { select_now: true },
        Some(ArtifactTarget::Accepted(artifact.id)),
        Some(InstallationPrerequisites::for_test([artifact.id], true)),
    ))
    .unwrap();
    run(handle.read_enablement()).unwrap()
}

fn edit(snapshot: &EnablementSnapshot) -> EnablementEdit {
    let package = &snapshot.packages[0];
    let component = &package.components[0];
    EnablementEdit {
        package: package.artifact.package,
        target: package.artifact.id,
        component: component.id,
        project: None,
        expected: component.application_choice,
        enabled: Some(!component.application_choice.unwrap_or(false)),
    }
}

async fn stamped_write(
    handle: &RegistryHandle,
    snapshot: &EnablementSnapshot,
    policy: bool,
) -> Result<EnablementStamp> {
    if policy {
        let result = handle
            .set_blocked_activation_policy(
                snapshot.stamp.clone(),
                snapshot.blocked_activation_policy,
                BlockedActivationPolicy::Manual,
            )
            .await?;
        Ok(result.stamp)
    } else {
        let result = handle
            .apply_enablement_batch(snapshot.stamp.clone(), vec![edit(snapshot)])
            .await?;
        Ok(result.stamp)
    }
}

#[test]
fn current_read_stamp_saves_batch_and_policy_and_commit_stamps_are_reusable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.sqlite");
    let session = create(&path);
    let original = install(&session.handle);
    assert_eq!(
        original.blocked_activation_policy,
        BlockedActivationPolicy::Automatic
    );
    let change = edit(&original);
    let saved = run(session
        .handle
        .apply_enablement_batch(original.stamp.clone(), vec![change.clone()]))
    .unwrap();
    assert_eq!(saved.edits, vec![change.clone()]);
    assert_eq!(
        saved.stamp.revision().value(),
        original.stamp.revision().value() + 1
    );
    let observed = run(session.handle.read_enablement()).unwrap();
    assert_eq!(
        observed.packages[0].components[0].application_choice,
        change.enabled
    );
    assert_eq!(observed.stamp.revision(), saved.stamp.revision());
    let policy = run(session.handle.set_blocked_activation_policy(
        saved.stamp,
        BlockedActivationPolicy::Automatic,
        BlockedActivationPolicy::Manual,
    ))
    .unwrap();
    assert_eq!(policy.policy, BlockedActivationPolicy::Manual);
    assert_eq!(
        policy.stamp.revision().value(),
        original.stamp.revision().value() + 2
    );
    // An accepted no-op still advances the shared revision exactly once.
    let noop = EnablementEdit {
        expected: change.enabled,
        ..change
    };
    let noop_saved = run(session
        .handle
        .apply_enablement_batch(policy.stamp, vec![noop]))
    .unwrap();
    assert_eq!(
        noop_saved.stamp.revision().value(),
        original.stamp.revision().value() + 3
    );
    let final_snapshot = run(session.handle.read_enablement()).unwrap();
    assert_eq!(final_snapshot.stamp.revision(), noop_saved.stamp.revision());
    assert!(matches!(
        run(session
            .handle
            .apply_enablement_batch(original.stamp, saved.edits)),
        Err(RegistryError::Conflict(_))
    ));
    run(session.owner.shutdown()).unwrap();
    let reopened = open(&path);
    let persisted = run(reopened.handle.read_enablement()).unwrap();
    assert_eq!(persisted.namespace, final_snapshot.namespace);
    assert_eq!(persisted.stamp.revision(), final_snapshot.stamp.revision());
    assert_eq!(persisted.packages, final_snapshot.packages);
    assert_eq!(
        persisted.blocked_activation_policy,
        BlockedActivationPolicy::Manual
    );
    for policy in [false, true] {
        assert!(matches!(
            run(stamped_write(&reopened.handle, &final_snapshot, policy)),
            Err(RegistryError::Conflict(_))
        ));
    }
    run(reopened.owner.shutdown()).unwrap();
}

#[test]
fn independent_workers_reject_foreign_stamps_even_with_equal_namespace_and_revision() {
    let dir = tempfile::tempdir().unwrap();
    let first = create(&dir.path().join("first.sqlite"));
    let original = install(&first.handle);
    let backup = dir.path().join("second.sqlite");
    run(first.handle.backup(backup.clone())).unwrap();
    let second = open(&backup);
    let other = run(second.handle.read_enablement()).unwrap();
    assert_eq!(original.namespace, other.namespace);
    assert_eq!(original.stamp.revision(), other.stamp.revision());
    for (handle, foreign) in [(&first.handle, &other), (&second.handle, &original)] {
        for policy in [false, true] {
            assert!(matches!(
                run(stamped_write(handle, foreign, policy)),
                Err(RegistryError::Conflict(_))
            ));
        }
        assert!(handle.is_service_valid());
    }
    run(stamped_write(&second.handle, &other, false)).unwrap();
    run(stamped_write(&first.handle, &original, true)).unwrap();
    run(first.owner.shutdown()).unwrap();
    run(second.owner.shutdown()).unwrap();
}

#[test]
fn same_database_replacement_rejects_delivered_old_stamp_through_fresh_handle() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.sqlite");
    let session = create(&path);
    let original = install(&session.handle);
    let control = session.owner.control();
    let before = control.snapshot();
    // Complete the read on the old service, but delay delivery until replacement.
    let (read_finished, finished) = mpsc::channel();
    let mut delayed = Box::pin(session.handle.submit(true, move |store| {
        let snapshot = store.read_enablement()?;
        read_finished.send(()).unwrap();
        Ok(snapshot)
    }));
    enqueue(delayed.as_mut());
    wait(&finished);
    run(control.test_replace_service(before.revision, path, limits())).unwrap();
    let fresh = control.ready_handle(&control.snapshot().revision).unwrap();
    let old_observation = run(delayed).unwrap();
    let current = run(fresh.read_enablement()).unwrap();
    assert_eq!(current.namespace, original.namespace);
    assert_eq!(current.stamp.revision(), old_observation.stamp.revision());
    for policy in [false, true] {
        assert!(matches!(
            run(stamped_write(&fresh, &old_observation, policy)),
            Err(RegistryError::Conflict(_))
        ));
    }
    assert!(matches!(
        run(session.handle.read_enablement()),
        Err(RegistryError::Unavailable(_))
    ));
    run(stamped_write(&fresh, &current, false)).unwrap();
    run(session.owner.shutdown()).unwrap();
}

#[test]
fn abandoned_admitted_stamped_batch_drains_during_normal_shutdown() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.sqlite");
    let session = create(&path);
    let original = install(&session.handle);
    let change = edit(&original);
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
            .apply_enablement_batch(original.stamp.clone(), vec![change.clone()]),
    );
    enqueue(write.as_mut());
    assert_eq!(session.handle.test_queue_len(), 1);
    drop(write);
    let mut shutdown = Box::pin(session.owner.shutdown());
    enqueue(shutdown.as_mut());
    assert!(!session.handle.is_service_valid());
    release.send(()).unwrap();
    run(active).unwrap();
    run(shutdown).unwrap();
    let reopened = open(&path);
    let saved = run(reopened.handle.read_enablement()).unwrap();
    assert_eq!(
        saved.packages[0].components[0].application_choice,
        change.enabled
    );
    assert_eq!(
        saved.stamp.revision().value(),
        original.stamp.revision().value() + 1
    );
    run(reopened.owner.shutdown()).unwrap();
}

#[test]
fn domain_invalidation_rejects_queued_batch_as_known_not_run() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.sqlite");
    let session = create(&path);
    let original = install(&session.handle);
    let mut validity = session.handle.observe_validity().unwrap();
    let control = session.owner.control();
    let (started, entering) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let mut active = Box::pin(session.handle.test_submit(move |store| {
        started.send(()).unwrap();
        wait(&released);
        store.test_connection().execute_batch(
            "PRAGMA ignore_check_constraints=ON;
             UPDATE host_settings SET blocked_activation_policy='invalid';",
        )?;
        store.read_enablement()
    }));
    enqueue(active.as_mut());
    wait(&entering);
    let mut write = Box::pin(
        session
            .handle
            .apply_enablement_batch(original.stamp.clone(), vec![edit(&original)]),
    );
    enqueue(write.as_mut());
    assert_eq!(session.handle.test_queue_len(), 1);
    release.send(()).unwrap();
    assert!(matches!(
        run(active),
        Err(RegistryError::RecoveryRequired(_))
    ));
    assert!(!session.handle.is_service_valid());
    assert_eq!(
        control.snapshot().recovery_cause,
        Some(RecoveryCause::DomainInvalid)
    );
    assert!(matches!(run(write), Err(RegistryError::Unavailable(_))));
    run(validity.invalidated());
    run(session.owner.shutdown()).unwrap();
    // Inspect only after cleanup. This is not a read through the invalid service.
    let connection = rusqlite::Connection::open(&path).unwrap();
    let revision: i64 = connection
        .query_row(
            "SELECT enablement_review_revision FROM host_settings",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let choice: Option<bool> = connection
        .query_row(
            "SELECT enabled FROM component_enablement_defaults WHERE component_id=?1",
            [original.packages[0].components[0].id.0],
            |row| row.get(0),
        )
        .optional()
        .unwrap();
    assert_eq!(revision, original.stamp.revision().value());
    assert_eq!(
        choice,
        original.packages[0].components[0].application_choice
    );
}

#[test]
fn confirmed_conflict_survives_separate_failed_read_without_automatic_readback() {
    for policy in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let session = create(&dir.path().join("registry.sqlite"));
        let original = install(&session.handle);
        run(stamped_write(&session.handle, &original, true)).unwrap();
        // A stale write must reject on its stamp without acquiring a durable slice.
        // Any implicit acquisition would discover this corruption and invalidate.
        run(session.handle.test_submit(|store| {
            store.test_connection().execute_batch(
                "PRAGMA ignore_check_constraints=ON;
                 UPDATE host_settings SET blocked_activation_policy='invalid';",
            )?;
            Ok(())
        }))
        .unwrap();
        let conflict = run(stamped_write(&session.handle, &original, policy));
        assert!(matches!(&conflict, Err(RegistryError::Conflict(_))));
        assert!(session.handle.is_service_valid());
        let readback = run(session.handle.read_enablement());
        assert!(matches!(readback, Err(RegistryError::RecoveryRequired(_))));
        assert!(matches!(conflict, Err(RegistryError::Conflict(_))));
        assert!(!session.handle.is_service_valid());
        run(session.owner.shutdown()).unwrap();
    }
}

#[test]
fn confirmed_rollback_preserves_revision_and_allows_explicit_retry() {
    for policy in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let session = create(&dir.path().join("registry.sqlite"));
        let original = install(&session.handle);
        run(session.handle.test_submit(|store| {
            store.test_connection().execute_batch(
                "CREATE TEMP TRIGGER reject_revision BEFORE UPDATE OF enablement_review_revision
                 ON host_settings BEGIN SELECT RAISE(ABORT,'known failure'); END;",
            )?;
            Ok(())
        }))
        .unwrap();
        assert!(matches!(
            run(stamped_write(&session.handle, &original, policy)),
            Err(RegistryError::Storage(_))
        ));
        assert!(session.handle.is_service_valid());
        let after = run(session.handle.read_enablement()).unwrap();
        assert_eq!(after.stamp.revision(), original.stamp.revision());
        assert_eq!(after.packages, original.packages);
        assert_eq!(
            after.blocked_activation_policy,
            original.blocked_activation_policy
        );
        run(session.handle.test_submit(|store| {
            store
                .test_connection()
                .execute_batch("DROP TRIGGER reject_revision;")?;
            Ok(())
        }))
        .unwrap();
        run(stamped_write(&session.handle, &original, policy)).unwrap();
        run(session.owner.shutdown()).unwrap();
    }
}

#[test]
fn uncertain_stamped_transaction_invalidates_before_reply_and_suppresses_queued_batch() {
    for policy in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("registry.sqlite");
        let session = create(&path);
        let original = install(&session.handle);
        let control = session.owner.control();
        let mut validity = session.handle.observe_validity().unwrap();
        let (started, entering) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let mut active = Box::pin(session.handle.test_submit(move |store| {
            store.test_connection().execute_batch(
                "CREATE TEMP TABLE parent (id INTEGER PRIMARY KEY);
                 CREATE TEMP TABLE child (parent INTEGER REFERENCES parent(id) DEFERRABLE INITIALLY DEFERRED);
                 CREATE TEMP TRIGGER fail_commit AFTER UPDATE OF enablement_review_revision ON host_settings
                 BEGIN INSERT INTO child VALUES (1); END;",
            )?;
            started.send(()).unwrap();
            wait(&released);
            Ok(())
        }));
        enqueue(active.as_mut());
        wait(&entering);
        let mut uncertain = Box::pin(stamped_write(&session.handle, &original, policy));
        enqueue(uncertain.as_mut());
        let mut queued = Box::pin(
            session
                .handle
                .apply_enablement_batch(original.stamp.clone(), vec![edit(&original)]),
        );
        enqueue(queued.as_mut());
        assert_eq!(session.handle.test_queue_len(), 2);
        release.send(()).unwrap();
        run(active).unwrap();
        assert!(matches!(
            run(uncertain),
            Err(RegistryError::OutcomeUnknown(outcome))
                if outcome.kind == crate::plugin_registry::OutcomeUncertainty::Transaction
        ));
        assert!(!session.handle.is_service_valid());
        let recovery = control.snapshot();
        assert_eq!(
            recovery.phase,
            LifecyclePhase::RecoveryOnly(RecoveryKind::TransactionUncertain)
        );
        assert_eq!(
            recovery.recovery_cause,
            Some(RecoveryCause::TransactionUncertain)
        );
        assert!(control.ready_handle(&recovery.revision).is_err());
        run(validity.invalidated());
        assert!(matches!(run(queued), Err(RegistryError::Unavailable(_))));
        assert!(matches!(
            run(session.handle.read_enablement()),
            Err(RegistryError::Unavailable(_))
        ));
        assert!(matches!(
            run(stamped_write(&session.handle, &original, policy)),
            Err(RegistryError::Unavailable(_))
        ));
        assert!(Store::open(&path, limits()).is_err());
        run(session.owner.shutdown()).unwrap();
        // Reopen establishes a new observation, not an exactly-once receipt.
        let reopened = open(&path);
        run(reopened.handle.read_enablement()).unwrap();
        run(reopened.owner.shutdown()).unwrap();
    }
}

#[test]
fn confirmed_commit_survives_lost_delivery_without_service_invalidation() {
    let dir = tempfile::tempdir().unwrap();
    let session = create(&dir.path().join("registry.sqlite"));
    let original = install(&session.handle);
    let control = session.owner.control();
    let before = control.snapshot();
    // A closed reply channel must not undo a commit or poison the store.
    let (reply, receive) = oneshot::channel::<Result<EnablementBatchResult>>();
    drop(receive);
    let change = edit(&original);
    let expected = change.enabled;
    let expected_revision = original.stamp.revision().value() + 1;
    let operation = Operation {
        read: false,
        run: move |store: &mut Store| store.apply_enablement_batch(original.stamp, vec![change]),
        reply,
        fault: None,
    };
    // The operation must run on the SQLite worker even though delivery is abandoned.
    let shared = session.handle.shared.clone();
    run(session.handle.test_submit(move |store| {
        Box::new(operation).execute(store, &shared);
        Ok(())
    }))
    .unwrap();
    assert!(session.handle.is_service_valid());
    assert_eq!(control.snapshot(), before);
    let saved = run(session.handle.read_enablement()).unwrap();
    assert_eq!(saved.packages[0].components[0].application_choice, expected);
    assert_eq!(saved.stamp.revision().value(), expected_revision);
    run(session.owner.shutdown()).unwrap();
}

#[test]
fn lost_completion_keeps_its_kind_when_an_unrelated_transaction_invalidates_before_poll() {
    let dir = tempfile::tempdir().unwrap();
    let session = create(&dir.path().join("registry.sqlite"));
    let original = install(&session.handle);
    let (started, entering) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let mut active = Box::pin(session.handle.test_submit(move |_| {
        started.send(()).unwrap();
        wait(&released);
        Ok(())
    }));
    enqueue(active.as_mut());
    wait(&entering);
    let mut lost = Box::pin(stamped_write(&session.handle, &original, false));
    enqueue(lost.as_mut());
    let dropped = session
        .handle
        .shared
        .state
        .lock()
        .unwrap()
        .queue
        .pop_front()
        .unwrap();
    drop(dropped);
    release.send(()).unwrap();
    run(active).unwrap();
    run(session.handle.test_submit(|store| {
        store.test_connection().execute_batch(
            "CREATE TEMP TABLE parent (id INTEGER PRIMARY KEY);
             CREATE TEMP TABLE child (parent INTEGER REFERENCES parent(id) DEFERRABLE INITIALLY DEFERRED);
             CREATE TEMP TRIGGER fail_commit AFTER UPDATE OF enablement_review_revision ON host_settings
             BEGIN INSERT INTO child VALUES (1); END;",
        )?;
        Ok(())
    })).unwrap();
    assert!(
        matches!(run(stamped_write(&session.handle, &original, true)),
        Err(RegistryError::OutcomeUnknown(outcome))
            if outcome.kind == crate::plugin_registry::OutcomeUncertainty::Transaction)
    );
    assert!(!session.handle.is_service_valid());
    // Poll the earlier lost completion only after unrelated transaction uncertainty.
    assert!(
        matches!(run(lost), Err(RegistryError::OutcomeUnknown(outcome))
        if outcome.kind == crate::plugin_registry::OutcomeUncertainty::Completion)
    );
    run(session.owner.shutdown()).unwrap();
}

#[test]
fn delivery_outcome_unknown_alone_does_not_invalidate_or_replay() {
    let dir = tempfile::tempdir().unwrap();
    let session = create(&dir.path().join("registry.sqlite"));
    let original = install(&session.handle);
    let control = session.owner.control();
    let before = control.snapshot();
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
            .apply_enablement_batch(original.stamp.clone(), vec![edit(&original)]),
    );
    enqueue(write.as_mut());
    // Inject loss of the admitted operation's completion channel, without marking
    // the Store uncertain. This tests delivery reporting, not a SQLite failure.
    let lost = {
        let mut state = session.handle.shared.state.lock().unwrap();
        assert_eq!(state.queue.len(), 1);
        state.queue.pop_front().unwrap()
    };
    drop(lost);
    assert!(
        matches!(run(write), Err(RegistryError::OutcomeUnknown(outcome))
            if outcome.kind == crate::plugin_registry::OutcomeUncertainty::Completion)
    );
    assert!(session.handle.is_service_valid());
    assert_eq!(control.snapshot(), before);
    assert_eq!(session.handle.test_queue_len(), 0);
    release.send(()).unwrap();
    run(active).unwrap();
    let after = run(session.handle.read_enablement()).unwrap();
    assert_eq!(after.stamp.revision(), original.stamp.revision());
    assert_eq!(after.packages, original.packages);
    run(session.owner.shutdown()).unwrap();
}
