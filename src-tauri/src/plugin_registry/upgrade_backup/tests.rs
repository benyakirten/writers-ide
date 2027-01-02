use super::*;
use std::path::Path;

#[test]
fn real_claim_failures_retain_attempts_and_exhaust_count() {
    let (_dir, _root, path, mut policy) = fixture(schema::VERSION);
    policy.fault = Some(BackupFault::AfterClaim);
    let source = Connection::open(&path).unwrap();
    for n in 1..=2 {
        assert!(matches!(
            policy.backup(&source),
            Err(RegistryError::Unavailable(_))
        ));
        assert_eq!(
            fs::metadata(policy.directory.join(format!("attempt-{n}")).join(DATABASE))
                .unwrap()
                .len(),
            0
        );
    }
    assert!(matches!(
        policy.backup(&source),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert_eq!(policy.inventory().unwrap(), (2, 0));
    assert_eq!(version(&path), schema::VERSION);
}
use crate::plugin_registry::{
    schema, selector, BootstrapFailure, LocationLease, RegistryCapacity, RegistryLimits,
    SelectedRegistry, SelectedRegistryOpening,
};

#[test]
fn policy_requires_positive_limits_within_approved_fixture_ceiling() {
    for (attempts, main, total) in [
        (0, 1, 1),
        (3, 1, 1),
        (1, 0, 1),
        (1, 1, 0),
        (1, 8 * 1024 * 1024 + 1, 16 * 1024 * 1024),
        (1, 1, 16 * 1024 * 1024 + 1),
    ] {
        assert!(matches!(
            UpgradeBackupPolicy::new(PathBuf::from("unused"), attempts, main, total),
            Err(RegistryError::InvalidInput(_))
        ));
    }
}

#[test]
fn current_opens_with_two_full_attempts_unknown_creates_no_evidence() {
    let (_dir, root, _path, policy) = fixture(schema::VERSION);
    fs::create_dir(&policy.directory).unwrap();
    for n in 1..=2 {
        let attempt = policy.directory.join(format!("attempt-{n}"));
        fs::create_dir(&attempt).unwrap();
        let file = fs::File::create(attempt.join(DATABASE)).unwrap();
        file.set_len(8 * 1024 * 1024).unwrap();
    }
    let evidence = policy.directory.clone();
    let mut selected = begin(&root, policy.clone());
    let session = run(selected.opening.complete()).unwrap_or_else(|f| panic!("{}", f.error));
    run(session.owner.shutdown()).unwrap();
    assert!(LocationLease::acquire(&root).is_err());
    drop(selected.location);
    assert!(LocationLease::acquire(&root).is_ok());
    assert_eq!(policy.inventory().unwrap(), (2, 16 * 1024 * 1024));
    assert_eq!(fs::read_dir(evidence).unwrap().count(), 2);
    let (_dir, root, path, policy) = fixture(99);
    let evidence = policy.directory.clone();
    assert!(matches!(
        reject(&root, policy),
        RegistryError::RecoveryRequired(_)
    ));
    assert!(!evidence.exists());
    assert_eq!(version(&path), 99);
}

#[test]
fn wal_budget_refusal_preserves_source_logical_state_and_creates_no_attempt() {
    let (_dir, _root, path, mut policy) = fixture(schema::VERSION);
    let source = Connection::open(&path).unwrap();
    source
        .execute_batch("PRAGMA journal_mode=WAL; UPDATE host_settings SET permission_mode='secure'")
        .unwrap();
    policy.max_database_bytes = 1;
    let evidence = policy.directory.clone();
    assert!(matches!(
        policy.backup(&Connection::open(&path).unwrap()),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert_eq!(
        schema::validate_supported(&source).unwrap(),
        schema::VERSION
    );
    let mode: String = source
        .query_row("SELECT permission_mode FROM host_settings", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(mode, "secure");
    assert!(!evidence.exists());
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
fn run<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(f)
}
fn fixture(version: i64) -> (tempfile::TempDir, PathBuf, PathBuf, UpgradeBackupPolicy) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("registry");
    fs::create_dir(&root).unwrap();
    let id = selector::GenerationId::from_bytes([11; 16]);
    let generation = root.join(id.name());
    fs::create_dir(&generation).unwrap();
    let path = generation.join(DATABASE);
    let mut c = Connection::open(&path).unwrap();
    c.execute_batch("PRAGMA foreign_keys=ON").unwrap();
    if matches!(version, 1 | 2) {
        crate::plugin_registry::migrations::seed_version(&c, version);
    } else {
        schema::initialize(&mut c).unwrap();
        if version != schema::VERSION {
            c.execute("UPDATE registry_metadata SET schema_version=?1", [version])
                .unwrap();
        }
    }
    c.execute_batch("UPDATE host_settings SET permission_mode='trust'")
        .unwrap();
    c.close().unwrap();
    fs::write(root.join("active"), selector::encode(id)).unwrap();
    let policy = UpgradeBackupPolicy::new(
        dir.path().join("registry-upgrade-backups"),
        2,
        8 * 1024 * 1024,
        16 * 1024 * 1024,
    )
    .unwrap();
    (dir, root, path, policy)
}
fn begin(root: &Path, policy: UpgradeBackupPolicy) -> SelectedRegistryOpening {
    match SelectedRegistry::begin_with_upgrade(
        root,
        policy,
        limits(),
        RegistryCapacity::with_observers(4, 4, 4).unwrap(),
    ) {
        Ok(value) => value,
        Err(_) => panic!("expected worker opening"),
    }
}
fn version(path: &Path) -> i64 {
    Connection::open(path)
        .unwrap()
        .query_row("SELECT schema_version FROM registry_metadata", [], |r| {
            r.get(0)
        })
        .unwrap()
}
fn reject(root: &Path, policy: UpgradeBackupPolicy) -> RegistryError {
    let mut selected = begin(root, policy);
    let failure = match run(selected.opening.complete()) {
        Err(failure) => failure,
        Ok(_) => panic!("refusal must not issue a ready session"),
    };
    let error = failure.error;
    run(failure.cleanup.wait()).unwrap();
    assert!(LocationLease::acquire(root).is_err());
    drop(selected.location);
    assert!(LocationLease::acquire(root).is_ok());
    error
}
#[test]
fn database_and_auxiliary_reservation_refuse_before_source_mutation() {
    for main_limit in [true, false] {
        let (_dir, _root, path, mut policy) = fixture(schema::VERSION);
        let original = fs::read(&path).unwrap();
        let size = original.len() as u64;
        if main_limit {
            policy.max_database_bytes = size - 1;
        } else {
            policy.max_evidence_bytes = size + JOURNAL_RESERVATION - 1;
        }
        let evidence = policy.directory.clone();
        assert!(matches!(
            policy.backup(&Connection::open(&path).unwrap()),
            Err(RegistryError::LimitExceeded(_))
        ));
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(version(&path), schema::VERSION);
        assert!(!evidence.exists());
    }
}
#[test]
fn partial_attempts_and_all_auxiliary_bytes_are_retained_and_counted() {
    let (_dir, _root, path, mut policy) = fixture(schema::VERSION);
    fs::create_dir(&policy.directory).unwrap();
    let first = policy.directory.join("attempt-1");
    fs::create_dir(&first).unwrap();
    fs::write(first.join(DATABASE), b"partial").unwrap();
    fs::write(first.join("registry.sqlite-journal"), b"journal").unwrap();
    let size = fs::metadata(&path).unwrap().len();
    policy.max_evidence_bytes = size + JOURNAL_RESERVATION + 13;
    let original = fs::read(&path).unwrap();
    assert!(matches!(
        policy.backup(&Connection::open(&path).unwrap()),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), original);
    policy.max_evidence_bytes += 1;
    policy.backup(&Connection::open(&path).unwrap()).unwrap();
    assert_eq!(fs::read(first.join(DATABASE)).unwrap(), b"partial");
    assert_eq!(
        fs::read(first.join("registry.sqlite-journal")).unwrap(),
        b"journal"
    );
    assert_eq!(policy.inventory().unwrap().0, 2);
    // A second current database uses the same full evidence directory.
    let (_other, _other_root, other_path, _) = fixture(schema::VERSION);
    assert!(matches!(
        policy.backup(&Connection::open(&other_path).unwrap()),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert_eq!(version(&other_path), schema::VERSION);
}
#[test]
fn empty_failed_attempts_consume_slots_without_pruning() {
    let (_dir, _root, path, policy) = fixture(schema::VERSION);
    fs::create_dir(&policy.directory).unwrap();
    for n in 1..=2 {
        fs::create_dir(policy.directory.join(format!("attempt-{n}"))).unwrap();
    }
    let evidence = policy.directory.clone();
    assert!(matches!(
        policy.backup(&Connection::open(&path).unwrap()),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert_eq!(version(&path), schema::VERSION);
    assert_eq!(fs::read_dir(evidence).unwrap().count(), 2);
}
#[test]
fn current_skips_full_or_malformed_evidence_unknown_refuses_without_backup() {
    for v in [schema::VERSION, 99] {
        let (_dir, root, path, policy) = fixture(v);
        fs::write(&policy.directory, b"not even a directory").unwrap();
        let evidence = policy.directory.clone();
        if v == schema::VERSION {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(
                "UPDATE host_settings SET command_max_caller_pending=9,command_resource_revision=3",
            )
            .unwrap();
            c.close().unwrap();
            let mut selected = begin(&root, policy);
            let session =
                run(selected.opening.complete()).unwrap_or_else(|f| panic!("{}", f.error));
            let saved = run(session.handle.read_command_resource_settings()).unwrap();
            assert_eq!(saved.settings.max_caller_pending, 9);
            assert_eq!(saved.revision.value(), 3);
            run(session.owner.shutdown()).unwrap();
        } else {
            assert!(matches!(
                reject(&root, policy),
                RegistryError::RecoveryRequired(_)
            ));
        }
        assert_eq!(version(&path), v);
        assert_eq!(fs::read(evidence).unwrap(), b"not even a directory");
    }
}
#[test]
fn malformed_evidence_refuses_without_unbounded_scan_or_reuse() {
    for entry in ["unknown", "attempt-0", "attempt-3", "attempt-01"] {
        let (_dir, _root, path, policy) = fixture(schema::VERSION);
        fs::create_dir(&policy.directory).unwrap();
        fs::write(policy.directory.join(entry), b"keep").unwrap();
        assert!(matches!(
            policy.backup(&Connection::open(&path).unwrap()),
            Err(RegistryError::LimitExceeded(_))
        ));
        assert_eq!(version(&path), schema::VERSION);
    }
    for entry in ["registry.sqlite.registry-lock", "unknown"] {
        let (_dir, _root, path, policy) = fixture(schema::VERSION);
        fs::create_dir(&policy.directory).unwrap();
        let attempt = policy.directory.join("attempt-1");
        fs::create_dir(&attempt).unwrap();
        fs::write(attempt.join(entry), b"keep").unwrap();
        assert!(matches!(
            policy.backup(&Connection::open(&path).unwrap()),
            Err(RegistryError::LimitExceeded(_))
        ));
        assert_eq!(version(&path), schema::VERSION);
        assert_eq!(fs::read(attempt.join(entry)).unwrap(), b"keep");
    }
}
#[cfg(unix)]
#[test]
fn evidence_symlinks_are_rejected_at_every_level() {
    use std::os::unix::fs::symlink;
    for component in ["directory", "attempt", "database", "journal"] {
        let (dir, _root, path, policy) = fixture(schema::VERSION);
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        if component == "directory" {
            symlink(&outside, &policy.directory).unwrap();
        } else {
            fs::create_dir(&policy.directory).unwrap();
            let attempt = policy.directory.join("attempt-1");
            if component == "attempt" {
                symlink(&outside, &attempt).unwrap();
            } else {
                fs::create_dir(&attempt).unwrap();
                symlink(
                    &outside,
                    attempt.join(if component == "database" {
                        DATABASE
                    } else {
                        "registry.sqlite-journal"
                    }),
                )
                .unwrap();
            }
        }
        assert!(matches!(
            policy.backup(&Connection::open(&path).unwrap()),
            Err(RegistryError::LimitExceeded(_))
        ));
        assert_eq!(version(&path), schema::VERSION);
        assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
    }
}
#[test]
fn ownership_and_strict_selection_precede_backup_work() {
    let (_dir, root, path, policy) = fixture(schema::VERSION);
    let evidence = policy.directory.clone();
    let lease = LocationLease::acquire(&root).unwrap();
    fs::write(root.join("active"), b"bad").unwrap();
    let cap = || RegistryCapacity::with_observers(4, 4, 4).unwrap();
    assert!(matches!(
        SelectedRegistry::begin_with_upgrade(&root, policy.clone(), limits(), cap()),
        Err(BootstrapFailure::OwnershipUnavailable(_))
    ));
    drop(lease);
    let location = match SelectedRegistry::begin_with_upgrade(&root, policy, limits(), cap()) {
        Err(BootstrapFailure::RecoveryRequired { location, .. }) => location,
        _ => panic!("strict selection must refuse"),
    };
    assert!(LocationLease::acquire(&root).is_err());
    assert!(!evidence.exists());
    assert_eq!(version(&path), schema::VERSION);
    drop(location);
}
#[test]
fn every_recognized_auxiliary_file_is_charged_and_oversized_outputs_refuse() {
    for (name, cap) in [
        ("registry.sqlite-journal", 256 * 1024),
        ("registry.sqlite-wal", 128 * 1024),
        ("registry.sqlite-shm", 32 * 1024),
    ] {
        let (_dir, _root, path, mut policy) = fixture(schema::VERSION);
        fs::create_dir(&policy.directory).unwrap();
        let attempt = policy.directory.join("attempt-1");
        fs::create_dir(&attempt).unwrap();
        let file = fs::File::create(attempt.join(name)).unwrap();
        file.set_len(cap).unwrap();
        assert_eq!(policy.inventory().unwrap(), (1, cap));
        let size = fs::metadata(&path).unwrap().len();
        policy.max_evidence_bytes = size + JOURNAL_RESERVATION + cap - 1;
        assert!(matches!(
            policy.backup(&Connection::open(&path).unwrap()),
            Err(RegistryError::LimitExceeded(_))
        ));
        assert!(!policy.directory.join("attempt-2").exists());
        file.set_len(cap + 1).unwrap();
        assert!(matches!(
            policy.backup(&Connection::open(&path).unwrap()),
            Err(RegistryError::LimitExceeded(_))
        ));
        assert_eq!(version(&path), schema::VERSION);
    }
}

#[test]
fn minimum_and_maximum_page_size_wal_backups_fit_exact_main_reservation() {
    for page_size in [512, 65_536] {
        let (_dir, _root, path, mut policy) = fixture(schema::VERSION);
        let c = Connection::open(&path).unwrap();
        c.execute_batch(&format!("PRAGMA page_size={page_size}; VACUUM; PRAGMA journal_mode=WAL; UPDATE host_settings SET permission_mode='secure';")).unwrap();
        let pages: u32 = c.query_row("PRAGMA page_count", [], |r| r.get(0)).unwrap();
        let expected = u64::from(pages) * page_size;
        policy.max_database_bytes = expected;
        policy.max_evidence_bytes = expected + JOURNAL_RESERVATION;
        policy.backup(&c).unwrap();
        let backup = policy.directory.join("attempt-1").join(DATABASE);
        assert_eq!(fs::metadata(&backup).unwrap().len(), expected);
        let b = Connection::open(&backup).unwrap();
        assert_eq!(schema::validate_supported(&b).unwrap(), schema::VERSION);
        let mode: String = b
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "delete");
        assert_eq!(fs::read_dir(backup.parent().unwrap()).unwrap().count(), 1);
    }
}

#[test]
fn wal_snapshot_copy_is_complete_and_delete_target_has_no_auxiliary_outputs() {
    let (_dir, _root, path, policy) = fixture(schema::VERSION);
    let c = Connection::open(&path).unwrap();
    c.execute_batch("PRAGMA journal_mode=WAL; UPDATE host_settings SET permission_mode='secure'")
        .unwrap();
    policy.backup(&c).unwrap();
    let backup = policy.directory.join("attempt-1").join(DATABASE);
    let b = Connection::open(&backup).unwrap();
    let mode: String = b
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "delete");
    let setting: String = b
        .query_row("SELECT permission_mode FROM host_settings", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(setting, "secure");
    assert_eq!(fs::read_dir(backup.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn incomplete_and_invalid_legacy_copies_consume_capacity_without_migration() {
    for legacy in [1, 2] {
        let (_dir, root, path, mut policy) = fixture(legacy);
        for fault in [BackupFault::PartialCopy, BackupFault::InvalidCopy] {
            policy.fault = Some(fault);
            let error = reject(&root, policy.clone());
            match fault {
                BackupFault::PartialCopy => assert!(matches!(error, RegistryError::Unavailable(_))),
                BackupFault::InvalidCopy => {
                    assert!(matches!(error, RegistryError::RecoveryRequired(_)))
                }
                BackupFault::AfterClaim => unreachable!(),
            }
            assert_eq!(version(&path), legacy);
        }
        policy.fault = None;
        let inventory = policy.inventory().unwrap();
        assert_eq!(inventory.0, 2);
        assert!(matches!(
            reject(&root, policy.clone()),
            RegistryError::LimitExceeded(_)
        ));
        assert_eq!(policy.inventory().unwrap(), inventory);
        let c = Connection::open(&path).unwrap();
        assert_eq!(schema::validate_supported(&c).unwrap(), legacy);
        assert_eq!(
            c.query_row("SELECT permission_mode FROM host_settings", [], |row| {
                row.get::<_, String>(0)
            })
            .unwrap(),
            "trust"
        );
    }
}
