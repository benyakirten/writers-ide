use super::*;
use crate::plugin_registry::schema;
use rusqlite::Connection;
use std::{future::Future, path::Path};

fn run<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

fn limits() -> RegistryLimits {
    RegistryLimits {
        integrity: crate::plugin_integrity::IntegrityLimits::default(),
        max_rows: 100,
        max_snapshot_bytes: 1024 * 1024,
        max_text_bytes: 65536,
        max_location_bytes: 4096,
        max_review_items: 100,
    }
}

fn fixture() -> (tempfile::TempDir, LocationLease, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("registry");
    let lease = LocationLease::acquire(&root).unwrap();
    std::fs::create_dir(&root).unwrap();
    let path = root.join("registry.sqlite");
    let mut connection = Connection::open(&path).unwrap();
    connection.execute_batch("PRAGMA foreign_keys=ON").unwrap();
    schema::initialize(&mut connection).unwrap();
    connection.execute_batch("UPDATE host_settings SET permission_mode='trust',repair_conflict_policy='ask-before-replacing-update'").unwrap();
    connection.close().unwrap();
    (directory, lease, path)
}

fn version(path: &Path) -> i64 {
    Connection::open(path)
        .unwrap()
        .query_row("SELECT schema_version FROM registry_metadata", [], |row| {
            row.get(0)
        })
        .unwrap()
}

#[test]
fn unknown_schema_never_exposes_a_ready_service_or_creates_backup() {
    for upgrade in [false, true] {
        let (directory, lease, path) = fixture();
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch("UPDATE registry_metadata SET schema_version=4")
            .unwrap();
        connection.close().unwrap();
        let original = std::fs::read(&path).unwrap();
        let backup = directory.path().join("unused.sqlite");
        let capacity = crate::plugin_registry::RegistryCapacity::with_observers(4, 4, 4).unwrap();
        let result = if upgrade {
            run(Registry::open_owned_with_upgrade(
                lease.clone(),
                path.clone(),
                backup.clone(),
                limits(),
                capacity,
            ))
        } else {
            run(Registry::open_owned(
                lease.clone(),
                path.clone(),
                limits(),
                capacity,
            ))
        };
        assert!(
            matches!(result, Err(RegistryError::RecoveryRequired(message))
            if message == "unsupported registry schema version 4")
        );
        assert!(!backup.exists());
        assert_eq!(version(&path), 4);
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }
}

#[test]
fn current_schema_upgrade_open_preserves_saved_limits_and_never_overwrites_backup() {
    let (directory, lease, path) = fixture();
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "UPDATE host_settings SET command_max_caller_pending=9,command_resource_revision=3,enablement_review_revision=73,blocked_activation_policy='manual'",
        )
        .unwrap();
    connection.close().unwrap();
    let backup = directory.path().join("already-present.sqlite");
    std::fs::write(&backup, b"retained backup").unwrap();
    let session = run(Registry::open_owned_with_upgrade(
        lease.clone(),
        path.clone(),
        backup.clone(),
        limits(),
        crate::plugin_registry::RegistryCapacity::with_observers(4, 4, 4).unwrap(),
    ))
    .unwrap();
    let settings = run(session.handle.read_command_resource_settings()).unwrap();
    assert_eq!(settings.settings.max_caller_pending, 9);
    assert_eq!(settings.revision.value(), 3);
    assert_eq!(std::fs::read(backup).unwrap(), b"retained backup");
    let host = run(session.handle.read_settings()).unwrap();
    assert_eq!(host.permission_mode, PermissionMode::Trust);
    assert_eq!(
        host.repair_conflict_policy,
        RepairConflictPolicy::AskBeforeReplacingUpdate
    );
    run(session.owner.shutdown()).unwrap();
    assert!(matches!(
        run(session.handle.read_command_resource_settings()),
        Err(RegistryError::Unavailable(_))
    ));
    let connection = Connection::open(&path).unwrap();
    let saved: (i64, String) = connection
        .query_row(
            "SELECT enablement_review_revision,blocked_activation_policy FROM host_settings",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(saved, (73, "manual".into()));
    connection.close().unwrap();
    let reopened = run(Registry::open_owned(
        lease,
        path,
        limits(),
        crate::plugin_registry::RegistryCapacity::with_observers(4, 4, 4).unwrap(),
    ))
    .unwrap();
    assert_eq!(
        run(reopened.handle.read_command_resource_settings()).unwrap(),
        settings
    );
    run(reopened.owner.shutdown()).unwrap();
}

#[test]
fn failed_readiness_after_upgrade_requires_cleanup_not_a_retry() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("registry");
    let lease = LocationLease::acquire(&root).unwrap();
    std::fs::create_dir(&root).unwrap();
    let path = root.join("registry.sqlite");
    let backup = directory.path().join("before.sqlite");
    let source = Connection::open(&path).unwrap();
    crate::plugin_registry::migrations::seed_version(&source, 1);
    source.close().unwrap();
    let (entered, receive) = std::sync::mpsc::channel();
    let (release, barrier) = std::sync::mpsc::channel();
    drop(release);
    let probe = ProbeStartup {
        lease: lease.guard(),
        after_open: Some((entered, barrier)),
    };
    let mut opening = Registry::begin_with_upgrade(
        path.clone(),
        limits(),
        RegistryCapacity::with_observers(4, 4, 4).unwrap(),
        false,
        Some(lease.clone()),
        Some(UpgradeBackup::Destination(backup.clone())),
        Some(probe),
    )
    .unwrap_or_else(|failure| panic!("{}", failure.error));
    receive
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    let failure = match run(opening.complete()) {
        Ok(_) => panic!("failed readiness exposed a handle"),
        Err(failure) => failure,
    };
    assert!(failure.error.to_string().contains("startup barrier"));
    assert!(Store::open(&path, limits()).is_err());
    run(failure.cleanup()).unwrap();
    assert_eq!(version(&backup), 1);
    assert_eq!(version(&path), 3);
    drop(Store::open(&path, limits()).unwrap());
}
