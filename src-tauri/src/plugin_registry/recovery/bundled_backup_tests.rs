use super::*;
use crate::plugin_registry::store::{Store, StoreRecovery};

fn limits() -> RegistryLimits {
    RegistryLimits {
        integrity: crate::plugin_integrity::IntegrityLimits::default(),
        max_rows: 100,
        max_snapshot_bytes: 1024 * 1024,
        max_text_bytes: 65_536,
        max_location_bytes: 4096,
        max_review_items: 100,
    }
}

#[test]
fn live_backup_rejects_invalid_bundled_source_and_records_domain_invalid() {
    for corruption in [
        "DELETE FROM component_enablement_defaults WHERE component_id=(SELECT editor_component_id FROM bundled_catalog_state)",
        "DELETE FROM component_enablement_defaults WHERE component_id=(SELECT menu_component_id FROM bundled_catalog_state)",
        "UPDATE bundled_catalog_state SET catalog_id='unsupported'",
        "UPDATE bundled_catalog_state SET catalog_id=replace(hex(zeroblob(100000)),'0','x')",
        "DELETE FROM bundled_catalog_state",
        "UPDATE bundled_catalog_state SET editor_component_id=menu_component_id,menu_component_id=editor_component_id",
        "INSERT INTO components(package_id,local_id) SELECT package_id,'extra' FROM components WHERE id=(SELECT editor_component_id FROM bundled_catalog_state)",
        "INSERT INTO package_version_history SELECT package_id,'1.0.0','writers-ide.file-set/1',zeroblob(32) FROM components WHERE id=(SELECT editor_component_id FROM bundled_catalog_state)",
        "INSERT INTO permission_denials SELECT editor_component_id,'external.open','http-https','application',NULL FROM bundled_catalog_state",
    ] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("source.sqlite");
        let destination = directory.path().join("backup.sqlite");
        let mut store = Store::create(&path, limits()).unwrap();
        store.ensure_bundled_configuration().unwrap();
        store.test_connection().execute_batch(corruption).unwrap();
        assert_eq!(store.recovery(), None);
        assert!(matches!(store.backup(&destination), Err(RegistryError::RecoveryRequired(_))), "{corruption}");
        assert!(!destination.exists(), "{corruption}");
        assert_eq!(store.recovery(), Some(StoreRecovery::DomainInvalid), "{corruption}");
        assert!(matches!(store.read_bundled_choices(), Err(RegistryError::Unavailable(_))));
    }
}

#[test]
fn live_backup_of_supported_catalog_is_usable_and_destination_failure_is_not_source_invalidity() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("source.sqlite");
    let destination = directory.path().join("backup.sqlite");
    let mut store = Store::create(&path, limits()).unwrap();
    let expected = store.ensure_bundled_configuration().unwrap().snapshot;
    store.backup(&destination).unwrap();
    assert_eq!(store.recovery(), None);
    let mut backup = Store::open(&destination, limits()).unwrap();
    let actual = backup.read_bundled_choices().unwrap().unwrap();
    assert_eq!(actual.namespace, expected.namespace);
    assert_eq!(actual.catalog, expected.catalog);
    assert_eq!(actual.editor_enabled, expected.editor_enabled);
    assert_eq!(actual.menu_enabled, expected.menu_enabled);
    assert!(store.backup(&destination).is_err());
    assert_eq!(store.recovery(), None);
    assert!(store.read_bundled_choices().unwrap().is_some());
}

#[test]
fn bundled_backup_target_faults_do_not_report_pinned_source_as_invalid() {
    for fault in [
        BackupTestFault::InvalidTarget,
        BackupTestFault::ReadOnlyTarget,
    ] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("source.sqlite");
        let destination = directory.path().join("backup.sqlite");
        let mut store = Store::create(&path, limits()).unwrap();
        store.ensure_bundled_configuration().unwrap();
        let mut source_errors = 0;
        assert!(test_backup_target_fault(
            store.test_connection(),
            &destination,
            |_| source_errors += 1,
            fault,
        )
        .is_err());
        assert_eq!(source_errors, 0);
        assert_eq!(store.recovery(), None);
        assert!(store.read_bundled_choices().unwrap().is_some());
    }
}
