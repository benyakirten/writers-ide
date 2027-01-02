use super::super::*;
use super::{database, execute_supported, limits};

fn schema1() -> Connection {
    let connection = Connection::open_in_memory().unwrap();
    connection.execute_batch("PRAGMA foreign_keys=ON").unwrap();
    connection.execute_batch(MIGRATIONS[0].sql).unwrap();
    connection.execute_batch(
        "INSERT INTO registry_metadata VALUES (1,1,zeroblob(16));
         INSERT INTO host_settings(singleton,permission_mode,command_max_payload_depth,command_resource_revision,enablement_review_revision,blocked_activation_policy)
         VALUES (1,'trust',7,11,13,'manual');
         INSERT INTO packages(name) VALUES ('kept');
         INSERT INTO components(package_id,local_id) VALUES (1,'kept');
         INSERT INTO component_enablement_defaults VALUES (1,0);",
    ).unwrap();
    connection
}

fn definitions(connection: &Connection) -> Vec<(String, String, String)> {
    connection.prepare("SELECT type,name,sql FROM sqlite_schema WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%' ORDER BY type,name").unwrap()
        .query_map([], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).unwrap()
        .collect::<rusqlite::Result<_>>().unwrap()
}

fn assert_preserved(connection: &Connection, version: i64) {
    let state: (i64, Vec<u8>, String, i64, i64, i64, String, i64) = connection.query_row(
        "SELECT schema_version,identity_namespace,permission_mode,command_max_payload_depth,command_resource_revision,enablement_review_revision,blocked_activation_policy,enabled
         FROM registry_metadata CROSS JOIN host_settings CROSS JOIN component_enablement_defaults",
        [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?,row.get(5)?,row.get(6)?,row.get(7)?)),
    ).unwrap();
    assert_eq!(
        state,
        (
            version,
            vec![0; 16],
            "trust".into(),
            7,
            11,
            13,
            "manual".into(),
            0
        )
    );
    assert_eq!(schema::allocation_bounds(connection).unwrap(), [1, 1, 0]);
}

#[test]
fn ordinary_schema1_open_preserves_delete_journal_before_refusal() {
    let source = schema1();
    assert_eq!(
        store::validate_supported_snapshot(&source, &limits()).unwrap(),
        1
    );
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("source.sqlite");
    recovery::backup_database_supported(&source, &path).unwrap();
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch("PRAGMA journal_mode=DELETE")
        .unwrap();
    connection.close().unwrap();
    let original = std::fs::read(&path).unwrap();

    assert!(matches!(
        store::Store::open(&path, limits()),
        Err(RegistryError::RecoveryRequired(_))
    ));
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert!(!directory.path().join("source.sqlite-wal").exists());
    assert!(!directory.path().join("source.sqlite-shm").exists());
    let reopened = Connection::open(&path).unwrap();
    let journal: String = reopened
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(journal, "delete");
    assert_eq!(definitions(&reopened), definitions(&source));
    assert_preserved(&reopened, 1);
}

#[test]
fn invalid_schema1_upgrade_open_preserves_delete_journal_before_any_backup() {
    for bounded in [false, true] {
        let source = schema1();
        source.execute_batch(
            "INSERT INTO project_registrations(display_name,path_encoding,path_bytes,directory_identity_scheme,directory_identity_bytes,location_revision)
             VALUES (char(10),'unix',X'2F66697874757265','fixture',X'1234',1);",
        ).unwrap();
        // This passes exact schema, constraints and scalar limits. Only the full
        // domain validator rejects the control character in the location label.
        assert_eq!(
            schema::validate_supported_with_limits(&source, &limits()).unwrap(),
            1
        );
        assert!(matches!(
            store::validate_supported_snapshot(&source, &limits()),
            Err(RegistryError::RecoveryRequired(_))
        ));
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("source.sqlite");
        recovery::backup_database_supported(&source, &path).unwrap();
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch("PRAGMA journal_mode=DELETE")
            .unwrap();
        connection.close().unwrap();
        let original = std::fs::read(&path).unwrap();
        let backup = directory.path().join("before.sqlite");
        let evidence = directory.path().join("evidence");
        let result = if bounded {
            let policy = crate::plugin_registry::upgrade_backup::UpgradeBackupPolicy::new(
                evidence.clone(),
                1,
                1024 * 1024,
                2 * 1024 * 1024,
            )
            .unwrap();
            store::Store::open_with_bounded_upgrade(&path, &policy, limits())
        } else {
            store::Store::open_with_upgrade(&path, &backup, limits())
        };
        assert!(matches!(result, Err(RegistryError::RecoveryRequired(_))));
        assert!(!backup.exists());
        assert!(!evidence.exists());
        assert!(!directory.path().join("source.sqlite-wal").exists());
        assert!(!directory.path().join("source.sqlite-shm").exists());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let reopened = Connection::open(&path).unwrap();
        let journal: String = reopened
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(journal, "delete");
        assert_eq!(schema::validate_supported(&reopened).unwrap(), 1);
        assert!(reopened
            .prepare("SELECT * FROM bundled_catalog_state")
            .is_err());
    }
}

#[test]
fn recognized_schema1_requires_explicit_upgrade_and_preserves_backup() {
    let mut connection = schema1();
    let original = definitions(&connection);
    assert_eq!(
        schema::validate_supported_with_limits(&connection, &limits()).unwrap(),
        1
    );
    assert!(schema::validate_with_limits(&connection, &limits()).is_err());
    assert!(upgrade_restore_copy(&mut connection, &limits()).is_err());
    assert_eq!(definitions(&connection), original);
    assert_preserved(&connection, 1);

    let directory = tempfile::tempdir().unwrap();
    let ordinary = directory.path().join("ordinary.sqlite");
    recovery::backup_database_supported(&connection, &ordinary).unwrap();
    assert!(store::Store::open(&ordinary, limits()).is_err());
    let unopened = Connection::open(&ordinary).unwrap();
    assert_eq!(definitions(&unopened), original);
    assert_preserved(&unopened, 1);

    let backup = directory.path().join("before.sqlite");
    upgrade_to_current(&mut connection, &backup, &limits()).unwrap();
    schema::validate_with_limits(&connection, &limits()).unwrap();
    assert_preserved(&connection, schema::VERSION);
    let retained = Connection::open(&backup).unwrap();
    assert_eq!(schema::validate_supported(&retained).unwrap(), 1);
    assert_eq!(definitions(&retained), original);
    assert_preserved(&retained, 1);
    assert!(retained
        .prepare("SELECT * FROM bundled_catalog_state")
        .is_err());

    let mut fresh = Connection::open_in_memory().unwrap();
    schema::initialize(&mut fresh).unwrap();
    assert_eq!(definitions(&connection), definitions(&fresh));
    let configured: i64 = connection
        .query_row("SELECT count(*) FROM bundled_catalog_state", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(configured, 0);
    // A current restore copy remains unchanged and does not initialize the catalog.
    upgrade_restore_copy(&mut connection, &limits()).unwrap();
    assert_preserved(&connection, schema::VERSION);
}

#[test]
fn current_restore_copy_preserves_catalog_and_all_choice_combinations() {
    for editor in [0, 1] {
        for menu in [0, 1] {
            let connection = database();
            connection.execute_batch(
                "INSERT INTO packages(namespace,name) VALUES ('writers-ide','word-processing'),('writers-ide','basic-menu');
                 INSERT INTO components(package_id,local_id) VALUES (1,'editor'),(2,'toolbar');
                 INSERT INTO bundled_catalog_state VALUES (1,'writers-ide.bundled/1',1,2);",
            ).unwrap();
            connection
                .execute(
                    "INSERT INTO component_enablement_defaults VALUES (1,?1),(2,?2)",
                    [editor, menu],
                )
                .unwrap();
            let directory = tempfile::tempdir().unwrap();
            let backup = directory.path().join("current.sqlite");
            recovery::backup_database_supported(&connection, &backup).unwrap();
            let mut restored = Connection::open(&backup).unwrap();
            upgrade_restore_copy(&mut restored, &limits()).unwrap();
            let membership: (i64, String, i64, i64) = restored.query_row(
                "SELECT singleton,catalog_id,editor_component_id,menu_component_id FROM bundled_catalog_state",
                [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)),
            ).unwrap();
            assert_eq!(membership, (1, "writers-ide.bundled/1".into(), 1, 2));
            let choices: (i64, i64) = restored.query_row(
                "SELECT e.enabled,m.enabled FROM component_enablement_defaults e CROSS JOIN component_enablement_defaults m WHERE e.component_id=1 AND m.component_id=2",
                [], |row| Ok((row.get(0)?,row.get(1)?)),
            ).unwrap();
            assert_eq!(choices, (editor, menu));
            assert_eq!(definitions(&restored), definitions(&connection));
            assert_eq!(schema::allocation_bounds(&restored).unwrap(), [2, 2, 0]);
            assert_eq!(
                schema::validate_supported(&restored).unwrap(),
                schema::VERSION
            );
        }
    }
}

#[test]
fn bounded_schema1_upgrade_retains_exact_source() {
    let mut connection = schema1();
    let directory = tempfile::tempdir().unwrap();
    let evidence = directory.path().join("evidence");
    let policy = crate::plugin_registry::upgrade_backup::UpgradeBackupPolicy::new(
        evidence.clone(),
        1,
        1024 * 1024,
        2 * 1024 * 1024,
    )
    .unwrap();
    upgrade_to_current_bounded(&mut connection, &policy, &limits()).unwrap();
    assert_preserved(&connection, schema::VERSION);
    let retained = Connection::open(evidence.join("attempt-1/registry.sqlite")).unwrap();
    assert_eq!(schema::validate_supported(&retained).unwrap(), 1);
    assert_preserved(&retained, 1);
    upgrade_to_current_bounded(&mut connection, &policy, &limits()).unwrap();
    assert_eq!(std::fs::read_dir(evidence).unwrap().count(), 1);
}

#[test]
fn real_current_target_rejection_rolls_back_and_existing_backup_blocks_upgrade() {
    let mut connection = schema1();
    let original = definitions(&connection);
    let directory = tempfile::tempdir().unwrap();
    let backup = directory.path().join("before.sqlite");
    let reject = |_: &Connection, _: &RegistryLimits| {
        Err(RegistryError::RecoveryRequired(
            "injected target rejection".into(),
        ))
    };
    assert!(execute_supported(
        &mut connection,
        &MIGRATIONS[1..],
        &backup,
        &limits(),
        reject
    )
    .is_err());
    assert_eq!(definitions(&connection), original);
    assert_preserved(&connection, 1);
    let retained = std::fs::read(&backup).unwrap();
    assert!(upgrade_to_current(&mut connection, &backup, &limits()).is_err());
    assert_eq!(std::fs::read(backup).unwrap(), retained);
    assert_eq!(definitions(&connection), original);
    assert_preserved(&connection, 1);
}

#[test]
fn schema1_definition_mismatch_and_excessive_payload_refuse_before_backup() {
    for alteration in [
        "DROP TRIGGER packages_identity_immutable",
        "UPDATE registry_metadata SET schema_version=2",
        "INSERT INTO packages(name) VALUES ('too-long')",
    ] {
        let mut connection = schema1();
        connection.execute_batch(alteration).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let backup = directory.path().join("before.sqlite");
        let mut bounded = limits();
        if alteration.contains("too-long") {
            bounded.max_text_bytes = 7;
        }
        assert!(upgrade_to_current(&mut connection, &backup, &bounded).is_err());
        assert!(!backup.exists());
        assert!(connection
            .prepare("SELECT * FROM bundled_catalog_state")
            .is_err());
    }
}
