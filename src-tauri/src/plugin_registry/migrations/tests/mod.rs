mod migrate_add_bundled_catalog_state_2;
mod migrate_add_project_content_read_3;

use super::*;
use crate::plugin_integrity::IntegrityLimits;
use crate::plugin_registry::schema;
pub(super) fn limits() -> RegistryLimits {
    RegistryLimits {
        integrity: IntegrityLimits::default(),
        max_rows: 100,
        max_snapshot_bytes: 1024 * 1024,
        max_text_bytes: 65536,
        max_location_bytes: 4096,
        max_review_items: 100,
    }
}
pub(super) fn database() -> Connection {
    let mut c = Connection::open_in_memory().unwrap();
    c.execute_batch("PRAGMA foreign_keys=ON").unwrap();
    schema::initialize(&mut c).unwrap();
    c
}
// Exercise synthetic steps and validation faults with the real backup and transaction.
fn execute_supported(
    connection: &mut Connection,
    steps: &[Migration],
    backup: &Path,
    limits: &RegistryLimits,
    validate_target: fn(&Connection, &RegistryLimits) -> Result<()>,
) -> Result<()> {
    prepare_upgrade(connection, limits)?;
    let original = store::validate_supported_snapshot(connection, limits)?;
    validate_chain(original, steps, limits)?;
    // No schema mutation is attempted unless the SQLite-aware backup succeeds.
    recovery::backup_database_supported(connection, backup)?;
    apply_chain(connection, steps, original, limits, validate_target)
}

// The next version is a test fixture, not a registered production migration.
fn target(c: &Connection, _: &RegistryLimits) -> Result<()> {
    let version: i64 = c.query_row("SELECT schema_version FROM registry_metadata", [], |r| {
        r.get(0)
    })?;
    let value: i64 = c.query_row("SELECT value FROM migration_probe", [], |r| r.get(0))?;
    if version != schema::VERSION + 1 || value != 7 {
        return Err(RegistryError::RecoveryRequired(
            "test target invalid".into(),
        ));
    }
    Ok(())
}
fn first() -> Migration {
    Migration {
        from: schema::VERSION,
        to: schema::VERSION + 1,
        sql: "CREATE TABLE migration_probe(value INTEGER); INSERT INTO migration_probe VALUES(7);",
    }
}
#[test]
fn backs_up_before_upgrade_and_preserves_old_schema() {
    let mut c = database();
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("backup");
    execute_supported(&mut c, &[first()], &backup, &limits(), target).unwrap();
    target(&c, &limits()).unwrap();
    let old = Connection::open(backup).unwrap();
    schema::validate(&old).unwrap();
    assert_eq!(
        old.query_row("SELECT schema_version FROM registry_metadata", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        schema::VERSION
    );
}
#[test]
fn later_step_failure_rolls_back_all_schema_and_version_changes() {
    let mut c = database();
    let dir = tempfile::tempdir().unwrap();
    let bad = Migration {
        from: schema::VERSION + 1,
        to: schema::VERSION + 2,
        sql: "INSERT INTO table_that_does_not_exist VALUES(1);",
    };
    assert!(execute_supported(
        &mut c,
        &[first(), bad],
        &dir.path().join("backup"),
        &limits(),
        target
    )
    .is_err());
    schema::validate(&c).unwrap();
    assert!(c.prepare("SELECT * FROM migration_probe").is_err());
}
#[test]
fn target_validation_failure_rolls_back_and_backup_failure_never_starts() {
    let mut c = database();
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("backup");
    let reject = |_: &Connection, _: &RegistryLimits| {
        Err(RegistryError::RecoveryRequired("test rejection".into()))
    };
    assert!(execute_supported(&mut c, &[first()], &backup, &limits(), reject).is_err());
    schema::validate(&c).unwrap();
    let original = std::fs::read(&backup).unwrap();
    assert!(execute_supported(&mut c, &[first()], &backup, &limits(), target).is_err());
    assert_eq!(std::fs::read(&backup).unwrap(), original);
    schema::validate(&c).unwrap();
}
#[test]
fn unrecognized_chain_is_rejected_before_backup() {
    let mut c = database();
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("backup");
    let wrong = Migration {
        from: schema::VERSION + 1,
        to: schema::VERSION + 2,
        sql: "SELECT 1",
    };
    assert!(execute_supported(&mut c, &[wrong], &backup, &limits(), target).is_err());
    assert!(!backup.exists());
    schema::validate(&c).unwrap();
}

#[test]
fn production_sequence_builds_definitions_without_dynamic_singletons() {
    let c = Connection::open_in_memory().unwrap();
    create_schema(&c).unwrap();
    assert_eq!(MIGRATIONS.len(), 3);
    assert_eq!((MIGRATIONS[0].from, MIGRATIONS[0].to), (0, 1));
    assert_eq!((MIGRATIONS[1].from, MIGRATIONS[1].to), (1, 2));
    assert_eq!((MIGRATIONS[2].from, MIGRATIONS[2].to), (2, schema::VERSION));
    for table in [
        "registry_metadata",
        "host_settings",
        "bundled_catalog_state",
        "component_enablement_defaults",
    ] {
        let count: i64 = c
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0);
    }
    let tables: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type='table' AND name<>'sqlite_sequence'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(tables, 21);
}

#[test]
fn current_entry_points_preserve_settings_namespace_and_existing_backup() {
    let mut c = database();
    c.execute_batch("UPDATE host_settings SET command_max_payload_depth=7, command_resource_revision=11, enablement_review_revision=13, blocked_activation_policy='manual'; INSERT INTO packages(name) VALUES ('kept');").unwrap();
    let namespace: Vec<u8> = c
        .query_row(
            "SELECT identity_namespace FROM registry_metadata",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("occupied.sqlite");
    std::fs::write(&backup, b"do not overwrite").unwrap();
    let policy = super::super::upgrade_backup::UpgradeBackupPolicy::new(
        dir.path().join("absent"),
        1,
        1024 * 1024,
        1024 * 1024,
    )
    .unwrap();
    upgrade_to_current(&mut c, &backup, &limits()).unwrap();
    upgrade_to_current_bounded(&mut c, &policy, &limits()).unwrap();
    upgrade_restore_copy(&mut c, &limits()).unwrap();
    assert_eq!(std::fs::read(&backup).unwrap(), b"do not overwrite");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    let settings: (i64, i64, i64, String) = c.query_row("SELECT command_max_payload_depth,command_resource_revision,enablement_review_revision,blocked_activation_policy FROM host_settings", [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))).unwrap();
    assert_eq!(settings, (7, 11, 13, "manual".into()));
    assert_eq!(
        c.query_row(
            "SELECT identity_namespace FROM registry_metadata",
            [],
            |row| row.get::<_, Vec<u8>>(0)
        )
        .unwrap(),
        namespace
    );
    assert_eq!(
        c.query_row("SELECT name FROM packages", [], |row| row
            .get::<_, String>(0))
            .unwrap(),
        "kept"
    );
    schema::validate(&c).unwrap();
}

#[test]
fn unknown_versions_never_initialize_reset_or_create_backup() {
    for version in [0, -1, schema::VERSION + 1, schema::VERSION + 2, i64::MAX] {
        let mut c = database();
        c.execute_batch("PRAGMA ignore_check_constraints=ON")
            .unwrap();
        c.execute("UPDATE registry_metadata SET schema_version=?1", [version])
            .unwrap();
        c.execute_batch("PRAGMA ignore_check_constraints=OFF")
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let backup = dir.path().join("backup.sqlite");
        assert!(upgrade_to_current(&mut c, &backup, &limits()).is_err());
        assert!(upgrade_restore_copy(&mut c, &limits()).is_err());
        assert!(!backup.exists());
        assert_eq!(
            c.query_row("SELECT schema_version FROM registry_metadata", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap(),
            version
        );
    }
    let mut empty = Connection::open_in_memory().unwrap();
    assert!(upgrade_restore_copy(&mut empty, &limits()).is_err());
    assert_eq!(
        empty
            .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn invalid_or_over_budget_sources_are_not_repaired_or_backed_up() {
    for alteration in [
        "DELETE FROM host_settings",
        "DROP TRIGGER packages_identity_immutable",
        "INSERT INTO components(package_id,local_id) VALUES (999,'orphan')",
        "INSERT INTO packages(name) VALUES ('one'),('two'),('three'),('four'),('five')",
    ] {
        let mut c = database();
        c.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
        c.execute_batch(alteration).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let backup = dir.path().join("backup.sqlite");
        let mut bounded = limits();
        bounded.max_rows = 4;
        assert!(
            upgrade_to_current(&mut c, &backup, &bounded).is_err(),
            "{alteration}"
        );
        assert!(
            upgrade_restore_copy(&mut c, &bounded).is_err(),
            "{alteration}"
        );
        assert!(!backup.exists());
        if alteration == "DELETE FROM host_settings" {
            assert_eq!(
                c.query_row("SELECT count(*) FROM host_settings", [], |row| row
                    .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
    }
}

#[test]
fn nesting_and_invalid_limits_are_rejected_without_backup() {
    let mut c = database();
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("backup.sqlite");
    c.execute_batch("BEGIN").unwrap();
    assert!(matches!(
        upgrade_to_current(&mut c, &backup, &limits()),
        Err(RegistryError::InvalidInput(_))
    ));
    assert!(matches!(
        upgrade_restore_copy(&mut c, &limits()),
        Err(RegistryError::InvalidInput(_))
    ));
    c.execute_batch("ROLLBACK").unwrap();
    let mut invalid = limits();
    invalid.max_rows = 0;
    assert!(upgrade_to_current(&mut c, &backup, &invalid).is_err());
    assert!(!backup.exists());
    schema::validate(&c).unwrap();
}

#[test]
fn future_chains_are_bounded_and_checked_before_backup() {
    let mut c = database();
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("backup.sqlite");
    let mut bounded = limits();
    bounded.max_review_items = 1;
    let second = Migration {
        from: schema::VERSION + 1,
        to: schema::VERSION + 2,
        sql: "SELECT 1",
    };
    assert!(execute_supported(&mut c, &[first(), second], &backup, &bounded, target).is_err());
    bounded = limits();
    bounded.max_snapshot_bytes = first().sql.len() - 1;
    assert!(validate_chain(schema::VERSION, &[first()], &bounded).is_err());
    assert!(execute_supported(&mut c, &[], &backup, &limits(), target).is_err());
    let exhausted = Migration {
        from: i64::MAX,
        to: i64::MAX,
        sql: "SELECT 1",
    };
    assert!(validate_chain(i64::MAX, &[exhausted], &limits()).is_err());
    assert!(!backup.exists());
    schema::validate(&c).unwrap();
}
