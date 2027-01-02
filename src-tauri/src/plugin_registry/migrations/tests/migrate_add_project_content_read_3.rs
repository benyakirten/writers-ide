use super::super::*;
use super::{execute_supported, limits};
use crate::plugin_registry::{store::Store, OutcomeUncertainty, UpgradeBackupPolicy};
use rusqlite::{params, types::Value};
use std::collections::BTreeMap;

fn populate(c: &Connection, version: i64) {
    seed_version(c, version);
    c.execute_batch(
        "UPDATE host_settings SET permission_mode='trust',command_max_payload_depth=7,
            command_resource_revision=11,enablement_review_revision=13,blocked_activation_policy='manual';
         INSERT INTO packages(name,installation_revision) VALUES ('sample',17);
         INSERT INTO components(package_id,local_id) VALUES (1,'main');
         INSERT INTO component_enablement_defaults VALUES (1,0);
         INSERT INTO project_registrations VALUES (1,'Example','unix',X'2F74657374','fixture',X'1234',9);
         INSERT INTO project_component_overrides VALUES (1,1,1);
         INSERT INTO permission_approvals VALUES (1,'project.files.read','project','project',1,'explicit'),
            (1,'external.open','http-https','application',NULL,'automatic');
         INSERT INTO permission_denials VALUES (1,'project.files.list','project','project',1);
         INSERT INTO recovered_permission_approvals VALUES (1,'external.open','http-https','project',1,1,0);",
    ).unwrap();
    for release in [1_u8, 2] {
        insert_artifact(c, release);
    }
    c.execute_batch(
        "INSERT INTO package_installation_state(package_id,selected_artifact_id,staged_artifact_id)
            SELECT 1,a.id,b.id FROM accepted_artifacts a,accepted_artifacts b WHERE a.version='1.0.0' AND b.version='2.0.0';
         INSERT INTO component_scope_state VALUES (1,'application',5);
         INSERT INTO component_scope_acknowledgements VALUES (1,1,'2.0.0','scope-change','application',5,'project');",
    ).unwrap();
    if version == 2 {
        c.execute_batch(
            "INSERT INTO packages(namespace,name) VALUES ('writers-ide','word-processing'),('writers-ide','basic-menu');
             INSERT INTO components(package_id,local_id) VALUES (2,'editor'),(3,'toolbar');
             INSERT INTO bundled_catalog_state VALUES (1,'writers-ide.bundled/1',2,3);
             INSERT INTO component_enablement_defaults VALUES (2,0),(3,1);",
        ).unwrap();
    }
    c.execute_batch("UPDATE sqlite_sequence SET seq=seq+20")
        .unwrap();
    assert_eq!(
        store::validate_supported_snapshot(c, &limits()).unwrap(),
        version
    );
}

fn insert_artifact(c: &Connection, release: u8) {
    let package = tempfile::tempdir().unwrap();
    let version = format!("{release}.0.0");
    let manifest = format!(
        r#"manifest_version = 1
[package]
name = "sample"
display_name = "Sample"
version = "{version}"
description = "Sample package"
permissions = [{{operation="project.files.list",resource="project"}}]
[[components]]
id = "main"
display_name = "Main"
description = "Sample component"
kind = "frontend"
entry = "main.js"
runtime_profile = "writers-ide.frontend/1"
activation_scope = "project"
default_enabled = true
capabilities = []
permissions = [{{operation="project.files.read",resource="project"}}]
"#
    );
    std::fs::write(package.path().join("manifest.toml"), manifest).unwrap();
    std::fs::write(package.path().join("main.js"), b"export default {};").unwrap();
    let record =
        crate::plugin_integrity::create_record(package.path(), &limits().integrity).unwrap();
    let id = [release; 16];
    c.execute(
        "INSERT INTO package_version_history VALUES (1,?1,'writers-ide.file-set/1',?2)",
        params![version, record.fingerprint()],
    )
    .unwrap();
    c.execute("INSERT INTO accepted_artifacts VALUES (?1,1,?2,1,'writers-ide.artifact-store/1','Sample','Sample package')", params![id,version]).unwrap();
    for entry in record.entries() {
        c.execute(
            "INSERT INTO artifact_files VALUES (?1,?2,?3,?4)",
            params![id, entry.path, entry.byte_length as i64, entry.sha256],
        )
        .unwrap();
    }
    c.execute("INSERT INTO artifact_components VALUES (?1,1,'Main','Sample component','frontend','project',1)", [id]).unwrap();
    c.execute(
        "INSERT INTO artifact_package_permissions VALUES (?1,'project.files.list','project')",
        [id],
    )
    .unwrap();
    c.execute(
        "INSERT INTO artifact_component_permissions VALUES (?1,1,'project.files.read','project')",
        [id],
    )
    .unwrap();
}

// Compare typed values, including BLOBs and allocation counters. Exact version and
// catalog validation run separately. Schema 1 has no bundled rows or table.
fn preserved(c: &Connection) -> BTreeMap<String, Vec<Vec<Value>>> {
    let mut result = BTreeMap::new();
    let mut tables = c
        .prepare("SELECT name FROM sqlite_schema WHERE type='table'")
        .unwrap();
    for name in tables.query_map([], |row| row.get::<_, String>(0)).unwrap() {
        let name = name.unwrap();
        let sql = match name.as_str() {
            "registry_metadata" => {
                "SELECT singleton,identity_namespace FROM registry_metadata".to_owned()
            }
            "native_permissions" => continue,
            _ => format!("SELECT * FROM {name} ORDER BY rowid"),
        };
        let mut statement = c.prepare(&sql).unwrap();
        let columns = statement.column_count();
        let rows = statement
            .query_map([], |row| (0..columns).map(|i| row.get(i)).collect())
            .unwrap();
        result.insert(name, rows.collect::<rusqlite::Result<_>>().unwrap());
    }
    result.entry("bundled_catalog_state".into()).or_default();
    result
}

fn policy(path: &Path) -> UpgradeBackupPolicy {
    UpgradeBackupPolicy::new(path.to_owned(), 1, 1024 * 1024, 2 * 1024 * 1024).unwrap()
}

#[test]
fn both_owned_upgrade_paths_preserve_every_legacy_record_and_reopen() {
    for version in [1, 2] {
        for bounded in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("registry.sqlite");
            let evidence = dir.path().join("evidence");
            let backup = if bounded {
                evidence.join("attempt-1/registry.sqlite")
            } else {
                dir.path().join("before.sqlite")
            };
            let source = Connection::open(&path).unwrap();
            populate(&source, version);
            let expected = preserved(&source);
            source.close().unwrap();
            assert!(matches!(
                Store::open(&path, limits()),
                Err(RegistryError::RecoveryRequired(_))
            ));
            let open = || {
                if bounded {
                    Store::open_with_bounded_upgrade(&path, &policy(&evidence), limits())
                } else {
                    Store::open_with_upgrade(&path, &backup, limits())
                }
            };
            drop(open().unwrap());
            let copy =
                Connection::open_with_flags(&backup, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .unwrap();
            assert_eq!(
                store::validate_supported_snapshot(&copy, &limits()).unwrap(),
                version
            );
            assert_eq!(preserved(&copy), expected);
            copy.close().unwrap();
            let bytes = std::fs::read(&backup).unwrap();
            drop(open().unwrap());
            assert_eq!(std::fs::read(&backup).unwrap(), bytes);
            if bounded {
                assert_eq!(std::fs::read_dir(evidence).unwrap().count(), 1);
            }
            let reopened = Store::open(&path, limits()).unwrap();
            assert_eq!(
                schema::validate_supported(reopened.test_connection()).unwrap(),
                3
            );
            assert_eq!(preserved(reopened.test_connection()), expected);
        }
    }
}

#[test]
fn legacy_catalog_or_domain_mismatch_refuses_before_backup() {
    for version in [1, 2] {
        for edit in [
            "INSERT INTO native_permissions VALUES ('project.content.read','project')",
            "PRAGMA foreign_keys=OFF; UPDATE artifact_component_permissions SET operation='project.content.read'",
            "UPDATE artifact_files SET sha256=zeroblob(32)",
            "UPDATE registry_metadata SET schema_version=3",
            "UPDATE bundled_catalog_state SET catalog_id='unknown'",
        ] {
            if version == 1 && edit.contains("bundled_catalog_state") { continue; }
            let mut c = Connection::open_in_memory().unwrap();
            populate(&c,version);
            c.execute_batch(edit).unwrap();
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("backup");
            assert!(upgrade_to_current(&mut c,&path,&limits()).is_err(),"{edit}");
            assert!(upgrade_to_current_bounded(&mut c,&policy(&path),&limits()).is_err(),"{edit}");
            assert!(!path.exists());
        }
    }
}

#[test]
fn two_steps_require_full_capacity_before_either_backup() {
    let mut c = Connection::open_in_memory().unwrap();
    seed_version(&c, 1);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("backup");
    let mut cap = limits();
    cap.max_review_items = 1;
    assert!(matches!(
        upgrade_to_current(&mut c, &path, &cap),
        Err(RegistryError::InvalidInput(_))
    ));
    assert!(matches!(
        upgrade_to_current_bounded(&mut c, &policy(&path), &cap),
        Err(RegistryError::InvalidInput(_))
    ));
    assert!(execute_supported(
        &mut c,
        &MIGRATIONS[2..],
        &path,
        &limits(),
        store::validate_snapshot
    )
    .is_err());
    assert!(!path.exists());
    assert_eq!(schema::validate_supported(&c).unwrap(), 1);
    let mut c = Connection::open_in_memory().unwrap();
    seed_version(&c, 2);
    upgrade_to_current(&mut c, &path, &cap).unwrap();
    schema::validate(&c).unwrap();
}

#[test]
fn failures_after_step_two_during_three_and_at_validation_roll_back_the_whole_chain() {
    for version in [1, 2] {
        for fault in [
            "CREATE TEMP TRIGGER fail BEFORE INSERT ON native_permissions WHEN (SELECT schema_version FROM registry_metadata)=2 BEGIN SELECT RAISE(ABORT,'before insert'); END",
            "CREATE TEMP TRIGGER fail AFTER INSERT ON native_permissions BEGIN SELECT RAISE(ABORT,'after insert'); END",
            "CREATE TEMP TRIGGER fail AFTER UPDATE ON registry_metadata WHEN NEW.schema_version=3 BEGIN DELETE FROM host_settings; END",
        ] {
            let mut c = Connection::open_in_memory().unwrap();
            populate(&c,version);
            let expected = preserved(&c);
            c.execute_batch(fault).unwrap();
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("backup");
            let error = upgrade_to_current(&mut c,&path,&limits()).unwrap_err();
            if fault.contains("DELETE") {
                assert!(matches!(error,RegistryError::RecoveryRequired(_)), "{error}");
            } else {
                assert!(matches!(error,RegistryError::Storage(_)), "{error}");
            }
            assert!(c.is_autocommit());
            let backup = Connection::open(path).unwrap();
            for db in [&c,&backup] {
                assert_eq!(store::validate_supported_snapshot(db,&limits()).unwrap(),version);
                assert_eq!(preserved(db),expected);
            }
        }
    }
}

#[test]
fn uncertain_transaction_outcomes_retain_the_backup() {
    for commit in [false, true] {
        let mut c = Connection::open_in_memory().unwrap();
        seed_version(&c, 1);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup");
        let validator: fn(&Connection, &RegistryLimits) -> Result<()> = if commit {
            |c, limits| {
                store::validate_snapshot(c, limits)?;
                c.execute_batch("PRAGMA defer_foreign_keys=ON; INSERT INTO components(package_id,local_id) VALUES (999,'orphan')")?;
                Ok(())
            }
        } else {
            |c, limits| {
                store::validate_snapshot(c, limits)?;
                // Simulate losing the transaction before the runner can roll back.
                c.execute_batch("COMMIT")?;
                Err(RegistryError::Unavailable("lost transaction".into()))
            }
        };
        let error =
            execute_supported(&mut c, &MIGRATIONS[1..], &path, &limits(), validator).unwrap_err();
        assert!(
            matches!(error,RegistryError::OutcomeUnknown(outcome) if outcome.kind == OutcomeUncertainty::Transaction)
        );
        let backup = Connection::open(path).unwrap();
        assert_eq!(schema::validate_supported(&backup).unwrap(), 1);
    }
}

#[test]
fn missing_database_and_occupied_destinations_never_initialize_or_replace() {
    for version in [1, 2] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("registry.sqlite");
        let backup = dir.path().join("before.sqlite");
        let evidence = dir.path().join("evidence");
        assert!(Store::open(&path, limits()).is_err());
        assert!(Store::open_with_upgrade(&path, &backup, limits()).is_err());
        assert!(Store::open_with_bounded_upgrade(&path, &policy(&evidence), limits()).is_err());
        assert!(!path.exists() && !backup.exists() && !evidence.exists());

        let source = Connection::open(&path).unwrap();
        populate(&source, version);
        let original = preserved(&source);
        source.close().unwrap();
        std::fs::write(&backup, b"occupied").unwrap();
        assert!(Store::open_with_upgrade(&path, &backup, limits()).is_err());
        assert_eq!(std::fs::read(&backup).unwrap(), b"occupied");
        let source = Connection::open(&path).unwrap();
        assert_eq!(
            store::validate_supported_snapshot(&source, &limits()).unwrap(),
            version
        );
        assert_eq!(preserved(&source), original);
    }
}

#[test]
fn changed_source_version_after_backup_blocks_the_planned_chain() {
    let mut c = Connection::open_in_memory().unwrap();
    seed_version(&c, 1);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("before.sqlite");
    let result = upgrade(&mut c, &limits(), |source| {
        recovery::backup_database_supported(source, &path)?;
        source.execute_batch(MIGRATIONS[1].sql)?;
        source.execute_batch("UPDATE registry_metadata SET schema_version=2")?;
        Ok(())
    });
    assert!(matches!(result, Err(RegistryError::Conflict(_))));
    assert_eq!(schema::validate_supported(&c).unwrap(), 2);
    let backup = Connection::open(path).unwrap();
    assert_eq!(schema::validate_supported(&backup).unwrap(), 1);
}

#[test]
fn catalog_growth_must_fit_before_claiming_either_backup() {
    for version in [1, 2] {
        let mut c = Connection::open_in_memory().unwrap();
        seed_version(&c, version);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup");
        let mut rows = limits();
        rows.max_rows = 3;
        let mut payload = limits();
        payload.max_location_bytes = 32_768;
        payload.max_snapshot_bytes = 32_930;
        // Pad a location so both schema definitions fit, but the new row
        // would push the data over its separate byte budget.
        c.execute_batch("INSERT INTO project_registrations VALUES (1,'Example','unix',X'2F74657374','fixture',zeroblob(32768),9)").unwrap();
        rows.max_location_bytes = payload.max_location_bytes;
        for cap in [rows, payload] {
            assert_eq!(
                store::validate_supported_snapshot(&c, &cap).unwrap(),
                version
            );
            assert!(matches!(
                upgrade_to_current(&mut c, &path, &cap),
                Err(RegistryError::LimitExceeded(_))
            ));
            assert!(matches!(
                upgrade_to_current_bounded(&mut c, &policy(&path), &cap),
                Err(RegistryError::LimitExceeded(_))
            ));
            assert!(!path.exists());
        }
    }
}

#[test]
fn schema_one_requires_room_for_step_two_definitions_before_backup() {
    let mut c = Connection::open_in_memory().unwrap();
    seed_version(&c, 1);
    let current = super::database();
    let bytes: i64 = current
        .query_row(
            "SELECT sum(length(name)+coalesce(length(sql),0)) FROM sqlite_schema",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let mut cap = limits();
    cap.max_snapshot_bytes = bytes as usize - 1;
    store::validate_supported_snapshot(&c, &cap).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("backup");
    assert!(matches!(
        upgrade_to_current(&mut c, &path, &cap),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert!(!path.exists());
    cap.max_snapshot_bytes += 1;
    upgrade_to_current(&mut c, &path, &cap).unwrap();
    schema::validate(&c).unwrap();
}
