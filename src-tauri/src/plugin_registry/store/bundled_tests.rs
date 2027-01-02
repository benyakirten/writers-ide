use super::*;
use crate::plugin_integrity::{create_record, verify_package, IntegrityLimits};
use tempfile::TempDir;

#[test]
fn management_read_is_read_only_before_configuration_and_at_maximum_revision() {
    let (_dir, mut s) = store();
    for _ in 0..2 {
        assert!(s.read_bundled_management().unwrap().is_none());
        assert_eq!(revision(&s), 0);
        assert_eq!(count(&s, "packages"), 0);
        assert_eq!(count(&s, "bundled_catalog_state"), 0);
    }
    let configured = s.ensure_bundled_configuration().unwrap();
    let snapshot = s.read_bundled_management().unwrap().unwrap();
    assert!(snapshot
        .choices
        .stamp
        .same_provenance(&configured.snapshot.stamp));
    assert_eq!(snapshot.choices.namespace, configured.snapshot.namespace);
    assert_eq!(snapshot.choices.catalog, BundledCatalogId::V1);
    s.connection
        .execute(
            "UPDATE host_settings SET enablement_review_revision=?1",
            [i64::MAX],
        )
        .unwrap();
    for _ in 0..2 {
        let snapshot = s.read_bundled_management().unwrap().unwrap();
        assert_eq!(snapshot.choices.stamp.revision().value(), i64::MAX);
        assert!(snapshot.choices.editor_enabled && snapshot.choices.menu_enabled);
        assert_eq!(
            snapshot.blocked_activation_policy,
            BlockedActivationPolicy::Automatic
        );
        assert!(matches!(
            s.set_blocked_activation_policy(
                snapshot.choices.stamp,
                BlockedActivationPolicy::Automatic,
                BlockedActivationPolicy::Automatic
            ),
            Err(RegistryError::LimitExceeded(_))
        ));
        assert_eq!(revision(&s), i64::MAX);
    }
}

#[test]
fn management_reads_preserve_revision_while_accepted_noops_invalidate_reviews() {
    let (_dir, mut s) = store();
    s.ensure_bundled_configuration().unwrap();
    for policy_write in [false, true] {
        let before = s.read_bundled_management().unwrap().unwrap();
        let again = s.read_bundled_management().unwrap().unwrap();
        assert!(before.choices.stamp.same_provenance(&again.choices.stamp));
        let saved = if policy_write {
            s.set_blocked_activation_policy(
                before.choices.stamp.clone(),
                BlockedActivationPolicy::Automatic,
                BlockedActivationPolicy::Automatic,
            )
            .unwrap()
            .stamp
        } else {
            s.apply_bundled_choice_batch(
                before.choices.stamp.clone(),
                vec![edit(BundledComponent::BasicMenu, true, true)],
            )
            .unwrap()
            .stamp
        };
        let after = s.read_bundled_management().unwrap().unwrap();
        assert!(after.choices.stamp.same_provenance(&saved));
        assert_eq!(
            saved.revision().value(),
            before.choices.stamp.revision().value() + 1
        );
        assert!(after.choices.editor_enabled && after.choices.menu_enabled);
        assert_eq!(
            after.blocked_activation_policy,
            BlockedActivationPolicy::Automatic
        );
        assert!(matches!(
            s.apply_bundled_choice_batch(
                before.choices.stamp,
                vec![edit(BundledComponent::BasicMenu, true, false)]
            ),
            Err(RegistryError::Conflict(_))
        ));
    }
}

#[test]
fn management_read_rejects_invalid_bundled_domains_without_repair() {
    for sql in [
        "DELETE FROM component_enablement_defaults WHERE component_id=(SELECT menu_component_id FROM bundled_catalog_state)",
        "UPDATE bundled_catalog_state SET catalog_id='unknown'",
        "UPDATE bundled_catalog_state SET editor_component_id=menu_component_id,menu_component_id=editor_component_id",
    ] {
        let (_dir, mut s) = store();
        s.ensure_bundled_configuration().unwrap();
        let before = revision(&s);
        s.connection.execute(sql, []).unwrap();
        assert!(matches!(s.read_bundled_management(), Err(RegistryError::RecoveryRequired(_))), "{sql}");
        assert_eq!(revision(&s), before);
    }
    let (_dir, mut s) = store();
    s.connection
        .execute(
            "INSERT INTO packages(namespace,name) VALUES('writers-ide','basic-menu')",
            [],
        )
        .unwrap();
    assert!(matches!(
        s.read_bundled_management(),
        Err(RegistryError::Conflict(_))
    ));
    assert_eq!(count(&s, "bundled_catalog_state"), 0);
    assert_eq!(revision(&s), 0);
}

#[test]
fn management_read_validates_settings_and_bounds_even_without_configuration() {
    for configured in [false, true] {
        for assignment in [
            "blocked_activation_policy='invalid'",
            "permission_mode='invalid'",
            "repair_conflict_policy='invalid'",
            "enablement_review_revision=-1",
        ] {
            let (_dir, mut s) = store();
            if configured {
                s.ensure_bundled_configuration().unwrap();
            }
            let before = revision(&s);
            s.connection
                .execute_batch("PRAGMA ignore_check_constraints=ON")
                .unwrap();
            s.connection
                .execute(&format!("UPDATE host_settings SET {assignment}"), [])
                .unwrap();
            assert!(
                matches!(
                    s.read_bundled_management(),
                    Err(RegistryError::RecoveryRequired(_))
                ),
                "{assignment}, configured={configured}"
            );
            assert_eq!(count(&s, "bundled_catalog_state"), i64::from(configured));
            if !assignment.starts_with("enablement_review_revision") {
                assert_eq!(revision(&s), before);
            }
        }
        let (_dir, mut s) = store();
        if configured {
            s.ensure_bundled_configuration().unwrap();
        }
        let before = revision(&s);
        s.limits.max_snapshot_bytes = 1;
        assert!(matches!(
            s.read_bundled_management(),
            Err(RegistryError::LimitExceeded(_))
        ));
        assert_eq!(revision(&s), before);
    }
}

#[test]
fn management_read_does_not_inherit_installed_projection_population_caps() {
    let (_dir, mut s) = store();
    s.ensure_bundled_configuration().unwrap();
    for index in 0..9 {
        let name = format!("installed-{index}");
        let p = prepared(&name);
        let receipt = PublicationReceipt::for_test(&p);
        let artifact = s.accept_artifact(p, receipt).unwrap();
        let expected = installation(&s.connection, artifact.package).unwrap();
        s.change_installation(
            InstallationExpectation::Existing(expected),
            InstallationAction::Install { select_now: true },
            Some(ArtifactTarget::Accepted(artifact.id)),
            Some(InstallationPrerequisites::for_test(vec![artifact.id], true)),
        )
        .unwrap();
    }
    s.validate_ready().unwrap();
    assert_eq!(count(&s, "accepted_artifacts"), 9);
    assert_eq!(count(&s, "components"), 11);
    assert!(matches!(
        s.read_enablement(),
        Err(RegistryError::LimitExceeded(_))
    ));
    let before = revision(&s);
    let snapshot = s.read_bundled_management().unwrap().unwrap();
    assert_eq!(snapshot.choices.stamp.revision().value(), before);
    assert!(snapshot.choices.editor_enabled && snapshot.choices.menu_enabled);
    assert_eq!(
        snapshot.blocked_activation_policy,
        BlockedActivationPolicy::Automatic
    );
    assert_eq!(revision(&s), before);
}

fn limits() -> RegistryLimits {
    RegistryLimits {
        integrity: IntegrityLimits {
            max_files: 64,
            max_file_bytes: 65536,
            max_total_bytes: 262144,
            max_path_bytes: 256,
            max_depth: 8,
        },
        max_rows: 512,
        max_snapshot_bytes: 1048576,
        max_text_bytes: 4096,
        max_location_bytes: 1024,
        max_review_items: 32,
    }
}
fn store() -> (TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::create(&dir.path().join("registry.sqlite"), limits()).unwrap();
    (dir, s)
}
fn revision(s: &Store) -> i64 {
    enablement::read_revision(&s.connection).unwrap().value()
}
fn count(s: &Store, table: &str) -> i64 {
    s.connection
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}
fn edit(component: BundledComponent, expected: bool, enabled: bool) -> BundledChoiceEdit {
    BundledChoiceEdit {
        component,
        expected,
        enabled,
    }
}
fn choices(s: &mut Store) -> (bool, bool) {
    let snapshot = s.read_bundled_choices().unwrap().unwrap();
    (snapshot.editor_enabled, snapshot.menu_enabled)
}
fn membership(s: &Store) -> ([i64; 2], [i64; 2]) {
    let (ids, _) = configuration(&s.connection).unwrap().unwrap();
    let packages = ids.map(|id| {
        s.connection
            .query_row("SELECT package_id FROM components WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .unwrap()
    });
    (ids, packages)
}

#[test]
fn pristine_read_is_nonmutating_and_ensure_is_complete_without_artifacts() {
    let (dir, mut s) = store();
    let namespace = s.read_enablement().unwrap().namespace;
    assert!(s.read_bundled_choices().unwrap().is_none());
    assert_eq!(revision(&s), 0);
    drop(s);
    let mut s = Store::open(&dir.path().join("registry.sqlite"), limits()).unwrap();
    assert!(s.read_bundled_management().unwrap().is_none());
    assert_eq!(s.read_enablement().unwrap().namespace, namespace);
    assert_eq!(revision(&s), 0);
    assert_eq!(count(&s, "packages"), 0);
    assert_eq!(count(&s, "components"), 0);
    assert_eq!(count(&s, "component_enablement_defaults"), 0);
    let configured = s.ensure_bundled_configuration().unwrap();
    assert_eq!(configured.snapshot.namespace, namespace);
    assert!(configured.initialized);
    assert_eq!(configured.snapshot.catalog, BundledCatalogId::V1);
    assert_eq!(configured.snapshot.stamp.revision().value(), 1);
    assert_eq!(choices(&mut s), (true, true));
    for table in ["packages", "components", "component_enablement_defaults"] {
        assert_eq!(count(&s, table), 2, "{table}");
    }
    assert_eq!(count(&s, "bundled_catalog_state"), 1);
    for table in [
        "accepted_artifacts",
        "package_version_history",
        "package_installation_state",
        "component_scope_state",
        "permission_approvals",
    ] {
        assert_eq!(count(&s, table), 0, "{table}");
    }
    assert!(s.read_enablement().unwrap().packages.is_empty());
    s.validate_ready().unwrap();
}

#[test]
fn all_choice_combinations_survive_ensure_reopen_and_results_keep_expected_values() {
    for editor in [false, true] {
        for menu in [false, true] {
            let (dir, mut s) = store();
            let original = s.ensure_bundled_configuration().unwrap().snapshot;
            let identities = membership(&s);
            let edits = vec![
                edit(BundledComponent::EditorIntegration, true, editor),
                edit(BundledComponent::BasicMenu, true, menu),
            ];
            let saved = s
                .apply_bundled_choice_batch(original.stamp.clone(), edits.clone())
                .unwrap();
            assert_eq!(saved.edits, edits);
            assert_eq!(saved.stamp.revision().value(), 2);
            let acquired = s.read_bundled_management().unwrap().unwrap().choices;
            assert!(acquired.stamp.same_provenance(&saved.stamp));
            assert_eq!(acquired.namespace, original.namespace);
            assert_eq!(
                (acquired.editor_enabled, acquired.menu_enabled),
                (editor, menu)
            );
            assert_eq!(membership(&s), identities);
            assert_eq!(revision(&s), 2);
            let ensured = s.ensure_bundled_configuration().unwrap();
            assert!(!ensured.initialized);
            assert_eq!(ensured.snapshot.stamp.revision().value(), 3);
            assert_eq!(choices(&mut s), (editor, menu));
            assert_eq!(ensured.snapshot.namespace, original.namespace);
            assert_eq!(membership(&s), identities);
            drop(s);
            let mut s = Store::open(&dir.path().join("registry.sqlite"), limits()).unwrap();
            let reopened = s.read_bundled_choices().unwrap().unwrap();
            assert_eq!(reopened.namespace, original.namespace);
            assert_eq!(reopened.catalog, BundledCatalogId::V1);
            assert_eq!(membership(&s), identities);
            assert_eq!(reopened.stamp.revision().value(), 3);
            assert_eq!(revision(&s), 3);
            assert_eq!(
                (reopened.editor_enabled, reopened.menu_enabled),
                (editor, menu)
            );
            assert!(!reopened.stamp.same_provenance(&ensured.snapshot.stamp));
            assert!(matches!(
                s.apply_bundled_choice_batch(
                    ensured.snapshot.stamp,
                    vec![edit(BundledComponent::BasicMenu, menu, !menu)]
                ),
                Err(RegistryError::Conflict(_))
            ));
        }
    }
}

#[test]
fn malformed_batches_are_invalid_and_do_not_advance_revision() {
    let (_dir, mut s) = store();
    let snapshot = s.ensure_bundled_configuration().unwrap().snapshot;
    let one = edit(BundledComponent::EditorIntegration, true, false);
    for edits in [vec![], vec![one.clone(), one.clone()], vec![one.clone(); 3]] {
        assert!(matches!(
            s.apply_bundled_choice_batch(snapshot.stamp.clone(), edits),
            Err(RegistryError::InvalidInput(_))
        ));
        assert_eq!(revision(&s), 1);
    }
    assert_eq!(choices(&mut s), (true, true));
}

#[test]
fn unconfigured_foreign_stale_and_late_expected_mismatch_batches_conflict() {
    let (_dir, mut s) = store();
    let stamp = s.read_enablement().unwrap().stamp;
    assert!(matches!(
        s.apply_bundled_choice_batch(stamp, vec![edit(BundledComponent::BasicMenu, true, false)]),
        Err(RegistryError::Conflict(_))
    ));
    assert_eq!(revision(&s), 0);
    let snapshot = s.ensure_bundled_configuration().unwrap().snapshot;
    let (_other_dir, mut other) = store();
    let foreign = other.ensure_bundled_configuration().unwrap().snapshot.stamp;
    assert!(matches!(
        s.apply_bundled_choice_batch(
            foreign,
            vec![edit(BundledComponent::BasicMenu, true, false)]
        ),
        Err(RegistryError::Conflict(_))
    ));
    assert!(matches!(
        s.apply_bundled_choice_batch(
            snapshot.stamp.clone(),
            vec![
                edit(BundledComponent::EditorIntegration, true, false),
                edit(BundledComponent::BasicMenu, false, false)
            ]
        ),
        Err(RegistryError::Conflict(_))
    ));
    assert_eq!(choices(&mut s), (true, true));
    assert_eq!(revision(&s), 1);
    s.ensure_bundled_configuration().unwrap();
    assert!(matches!(
        s.apply_bundled_choice_batch(
            snapshot.stamp,
            vec![edit(BundledComponent::BasicMenu, true, false)]
        ),
        Err(RegistryError::Conflict(_))
    ));
    assert_eq!(revision(&s), 2);
}

#[test]
fn accepted_noops_and_unrelated_resource_noops_invalidate_bundled_reviews() {
    let (_dir, mut s) = store();
    let snapshot = s.ensure_bundled_configuration().unwrap().snapshot;
    let saved = s
        .apply_bundled_choice_batch(
            snapshot.stamp.clone(),
            vec![edit(BundledComponent::BasicMenu, true, true)],
        )
        .unwrap();
    assert_eq!(saved.stamp.revision().value(), 2);
    assert_eq!(choices(&mut s), (true, true));
    let resource = s.read_command_resource_settings().unwrap();
    s.set_command_resource_settings(resource.revision, resource.settings)
        .unwrap();
    assert_eq!(revision(&s), 3);
    assert!(matches!(
        s.apply_bundled_choice_batch(
            saved.stamp,
            vec![edit(BundledComponent::BasicMenu, true, false)]
        ),
        Err(RegistryError::Conflict(_))
    ));
    let installed_stamp = s.read_enablement().unwrap().stamp;
    s.ensure_bundled_configuration().unwrap();
    assert!(matches!(
        s.set_blocked_activation_policy(
            installed_stamp,
            BlockedActivationPolicy::Automatic,
            BlockedActivationPolicy::Manual
        ),
        Err(RegistryError::Conflict(_))
    ));
}

#[test]
fn exhaustion_rolls_back_initialization_and_rejects_ensure_and_batch_noops() {
    for configured in [false, true] {
        let (_dir, mut s) = store();
        if configured {
            s.ensure_bundled_configuration().unwrap();
        }
        s.connection
            .execute(
                "UPDATE host_settings SET enablement_review_revision=?1",
                [i64::MAX],
            )
            .unwrap();
        assert!(matches!(
            s.ensure_bundled_configuration(),
            Err(RegistryError::LimitExceeded(_))
        ));
        assert_eq!(count(&s, "bundled_catalog_state"), i64::from(configured));
        assert_eq!(count(&s, "packages"), if configured { 2 } else { 0 });
        assert_eq!(revision(&s), i64::MAX);
        if configured {
            let snapshot = s.read_bundled_choices().unwrap().unwrap();
            for desired in [false, true] {
                assert!(matches!(
                    s.apply_bundled_choice_batch(
                        snapshot.stamp.clone(),
                        vec![edit(BundledComponent::BasicMenu, true, desired)]
                    ),
                    Err(RegistryError::LimitExceeded(_))
                ));
                assert_eq!(choices(&mut s), (true, true));
            }
        }
    }
}

#[test]
fn reserved_preexisting_identity_without_marker_conflicts_without_adoption() {
    for name in ["word-processing", "basic-menu"] {
        let (_dir, mut s) = store();
        s.connection
            .execute(
                "INSERT INTO packages(namespace,name) VALUES('writers-ide',?1)",
                [name],
            )
            .unwrap();
        assert!(matches!(
            s.read_bundled_choices(),
            Err(RegistryError::Conflict(_))
        ));
        assert!(matches!(
            s.ensure_bundled_configuration(),
            Err(RegistryError::Conflict(_))
        ));
        assert_eq!(revision(&s), 0);
        assert_eq!(count(&s, "packages"), 1);
        assert_eq!(count(&s, "components"), 0);
        assert_eq!(count(&s, "bundled_catalog_state"), 0);
        assert!(s.recovery().is_none());
    }
}

#[test]
fn missing_choices_unknown_catalog_and_wrong_identity_require_recovery_without_repair() {
    for sql in [
        "DELETE FROM component_enablement_defaults WHERE component_id=(SELECT editor_component_id FROM bundled_catalog_state)",
        "DELETE FROM component_enablement_defaults WHERE component_id=(SELECT menu_component_id FROM bundled_catalog_state)",
        "UPDATE bundled_catalog_state SET catalog_id='writers-ide.bundled/unknown'",
        "UPDATE bundled_catalog_state SET editor_component_id=menu_component_id,menu_component_id=editor_component_id",
        "PRAGMA foreign_keys=OFF; UPDATE bundled_catalog_state SET editor_component_id=999; PRAGMA foreign_keys=ON;",
        "INSERT INTO components(package_id,local_id) SELECT package_id,'extra' FROM components WHERE local_id='editor'",
        "DELETE FROM bundled_catalog_state",
    ] {
        for ensure in [false, true] {
            let (_dir, mut s) = store();
            s.ensure_bundled_configuration().unwrap();
            s.connection.execute_batch(sql).unwrap();
            let result = if ensure { s.ensure_bundled_configuration().map(|_| ()) } else { s.read_bundled_choices().map(|_| ()) };
            if sql == "DELETE FROM bundled_catalog_state" {
                assert!(matches!(result, Err(RegistryError::Conflict(_))), "{sql}: {result:?}");
            } else {
                assert!(matches!(result, Err(RegistryError::RecoveryRequired(_))), "{sql}: {result:?}");
                assert_eq!(s.recovery(), Some(StoreRecovery::DomainInvalid));
            }
            assert_eq!(revision(&s), 1);
        }
    }
}

#[test]
fn foreign_membership_is_rejected_by_read_batch_and_reopening() {
    for operation in 0..3 {
        let (dir, mut s) = store();
        let snapshot = s.ensure_bundled_configuration().unwrap().snapshot;
        s.connection.execute_batch("INSERT INTO packages(name) VALUES('foreign'); INSERT INTO components(package_id,local_id) VALUES(last_insert_rowid(),'editor'); UPDATE bundled_catalog_state SET editor_component_id=last_insert_rowid();").unwrap();
        let result = match operation {
            0 => s.read_bundled_choices().map(|_| ()),
            1 => s
                .apply_bundled_choice_batch(
                    snapshot.stamp,
                    vec![edit(BundledComponent::BasicMenu, true, false)],
                )
                .map(|_| ()),
            _ => {
                drop(s);
                Store::open(&dir.path().join("registry.sqlite"), limits()).map(|_| ())
            }
        };
        assert!(
            matches!(result, Err(RegistryError::RecoveryRequired(_))),
            "{result:?}"
        );
    }
}

#[test]
fn installed_history_scope_permissions_and_overrides_are_not_bundled_state() {
    for sql in [
        "INSERT INTO package_version_history(package_id,version,fingerprint_scheme,fingerprint) SELECT package_id,'1.0.0','writers-ide.file-set/1',zeroblob(32) FROM components WHERE local_id='editor'",
        "INSERT INTO accepted_artifacts(id,package_id,version,integrity_record_version,storage_layout,display_name,description) SELECT zeroblob(16),package_id,'1.0.0',1,'artifact-v1','Bundled','Invalid installed record' FROM components WHERE local_id='editor'",
        "INSERT INTO package_installation_state(package_id,selected_artifact_id) SELECT package_id,zeroblob(16) FROM components WHERE local_id='editor'",
        "INSERT INTO component_scope_state(component_id,last_reviewed_scope,scope_revision) SELECT editor_component_id,'application',1 FROM bundled_catalog_state",
        "INSERT INTO component_scope_acknowledgements(component_id,package_id,target_version,review_kind,target_scope) SELECT c.id,c.package_id,'1.0.0','initial','application' FROM components c WHERE local_id='editor'",
        "INSERT INTO permission_approvals(component_id,operation,resource,coverage_scope,source) SELECT editor_component_id,'external.open','http-https','application','explicit' FROM bundled_catalog_state",
        "INSERT INTO permission_denials(component_id,operation,resource,coverage_scope) SELECT editor_component_id,'external.open','http-https','application' FROM bundled_catalog_state",
        "INSERT INTO recovered_permission_approvals(component_id,operation,resource,coverage_scope,had_explicit_approval,had_automatic_approval) SELECT editor_component_id,'external.open','http-https','application',1,0 FROM bundled_catalog_state",
        "INSERT INTO project_registrations(display_name,path_encoding,path_bytes,directory_identity_scheme,directory_identity_bytes,location_revision) VALUES('Project','test',x'01','test',x'02',1); INSERT INTO project_component_overrides(project_registration_id,component_id,enabled) SELECT last_insert_rowid(),editor_component_id,0 FROM bundled_catalog_state",
    ] {
        let (_dir, mut s) = store();
        s.ensure_bundled_configuration().unwrap();
        s.connection.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
        s.connection.execute_batch(sql).unwrap();
        s.connection.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        assert!(matches!(s.validate_ready(), Err(RegistryError::RecoveryRequired(_))), "{sql}");
        assert!(matches!(s.read_bundled_choices(), Err(RegistryError::RecoveryRequired(_))), "{sql}");
        assert_eq!(revision(&s), 1);
    }
}

#[test]
fn limits_charge_rows_catalog_text_and_total_payload_and_rollback_init() {
    let (_dir, mut s) = store();
    let original = s.limits.clone();
    s.limits.max_rows = 1;
    assert!(matches!(
        s.ensure_bundled_configuration(),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert_eq!(count(&s, "packages"), 0);
    assert_eq!(count(&s, "components"), 0);
    assert_eq!(count(&s, "bundled_catalog_state"), 0);
    assert_eq!(revision(&s), 0);
    s.limits = original;
    s.ensure_bundled_configuration().unwrap();
    s.connection
        .execute(
            "UPDATE bundled_catalog_state SET catalog_id=?1",
            ["x".repeat(4097)],
        )
        .unwrap();
    assert!(matches!(
        s.read_bundled_choices(),
        Err(RegistryError::LimitExceeded(_))
    ));
    // SQL length checks charge catalog bytes before copying or interpreting them.
    s.connection
        .execute(
            "UPDATE bundled_catalog_state SET catalog_id=?1",
            [BundledCatalogId::V1.as_str()],
        )
        .unwrap();
    let mut exact = s.limits.clone();
    exact.max_text_bytes = BundledCatalogId::V1.as_str().len();
    validation::bounds(&s.connection, &exact).unwrap();
    exact.max_text_bytes -= 1;
    assert!(matches!(
        validation::bounds(&s.connection, &exact),
        Err(RegistryError::LimitExceeded(_))
    ));
    exact = s.limits.clone();
    let mut minimum = 0;
    for bytes in 1..2048 {
        exact.max_snapshot_bytes = bytes;
        if validation::bounds(&s.connection, &exact).is_ok() {
            minimum = bytes;
            break;
        }
    }
    assert!(minimum > BundledCatalogId::V1.as_str().len());
    exact.max_snapshot_bytes = minimum - 1;
    assert!(matches!(
        validation::bounds(&s.connection, &exact),
        Err(RegistryError::LimitExceeded(_))
    ));
    exact.max_snapshot_bytes = minimum;
    validation::bounds(&s.connection, &exact).unwrap();
}

#[test]
fn late_sql_failures_rollback_complete_initialization_and_choice_batch() {
    let (_dir, mut s) = store();
    s.connection.execute_batch("CREATE TEMP TRIGGER reject_catalog BEFORE INSERT ON bundled_catalog_state BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert!(matches!(
        s.ensure_bundled_configuration(),
        Err(RegistryError::Storage(_))
    ));
    for table in [
        "packages",
        "components",
        "component_enablement_defaults",
        "bundled_catalog_state",
    ] {
        assert_eq!(count(&s, table), 0);
    }
    assert_eq!(revision(&s), 0);
    s.connection
        .execute_batch("DROP TRIGGER reject_catalog")
        .unwrap();
    let snapshot = s.ensure_bundled_configuration().unwrap().snapshot;
    s.connection.execute_batch("CREATE TEMP TRIGGER reject_menu BEFORE UPDATE ON component_enablement_defaults WHEN NEW.component_id=(SELECT menu_component_id FROM bundled_catalog_state) BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert!(matches!(
        s.apply_bundled_choice_batch(
            snapshot.stamp.clone(),
            vec![
                edit(BundledComponent::EditorIntegration, true, false),
                edit(BundledComponent::BasicMenu, true, false)
            ]
        ),
        Err(RegistryError::Storage(_))
    ));
    assert_eq!(choices(&mut s), (true, true));
    assert_eq!(revision(&s), 1);
    s.connection
        .execute_batch("DROP TRIGGER reject_menu")
        .unwrap();
    s.apply_bundled_choice_batch(
        snapshot.stamp,
        vec![edit(BundledComponent::EditorIntegration, true, false)],
    )
    .unwrap();
}

fn prepared(name: &str) -> PreparedArtifact {
    let dir = tempfile::tempdir().unwrap();
    let manifest = format!(
        r#"manifest_version = 1
[package]
namespace = "writers-ide"
name = "{name}"
display_name = "Reserved"
version = "1.0.0"
description = "Test reserved identity"
[[components]]
id = "main"
display_name = "Main"
description = "Component"
kind = "frontend"
entry = "main.js"
runtime_profile = "writers-ide.frontend/1"
activation_scope = "application"
default_enabled = true
capabilities = []
permissions = []
"#
    );
    std::fs::write(dir.path().join("manifest.toml"), manifest).unwrap();
    std::fs::write(dir.path().join("main.js"), b"export default {};").unwrap();
    let record = create_record(dir.path(), &limits().integrity).unwrap();
    let verified = verify_package(dir.path(), &record, &limits().integrity).unwrap();
    PreparedArtifact::from_verified(&verified, Path::new("/test-only-artifact-store"), &limits())
        .unwrap()
}

#[test]
fn reserved_artifact_acceptance_and_atomic_install_are_rejected_before_and_after_init() {
    for name in ["word-processing", "basic-menu"] {
        for configured in [false, true] {
            let (_dir, mut s) = store();
            if configured {
                s.ensure_bundled_configuration().unwrap();
            }
            let before = revision(&s);
            let p = prepared(name);
            let receipt = PublicationReceipt::for_test(&p);
            assert!(matches!(
                s.accept_artifact(p, receipt),
                Err(RegistryError::Conflict(_))
            ));
            let p = prepared(name);
            let receipt = PublicationReceipt::for_test(&p);
            assert!(matches!(
                s.change_installation(
                    InstallationExpectation::AbsentPackage(format!("@writers-ide/{name}")),
                    InstallationAction::Install { select_now: true },
                    Some(ArtifactTarget::Prepared(Box::new((p, receipt)))),
                    None
                ),
                Err(RegistryError::Conflict(_))
            ));
            assert_eq!(revision(&s), before);
            assert_eq!(count(&s, "accepted_artifacts"), 0);
            assert_eq!(count(&s, "package_version_history"), 0);
            assert_eq!(count(&s, "packages"), if configured { 2 } else { 0 });
        }
    }
}

#[test]
fn installed_setters_cannot_mutate_bundled_choices_or_permissions() {
    let (_dir, mut s) = store();
    let snapshot = s.ensure_bundled_configuration().unwrap().snapshot;
    let (ids, packages) = membership(&s);
    let installation = InstallationSnapshot {
        package: PackageId(packages[0]),
        revision: Revision(1),
        pointers: None,
    };
    assert!(matches!(
        s.set_enablement(EnablementChange {
            installation: installation.clone(),
            target: ArtifactId([7; 16]),
            component: ComponentId(ids[0]),
            project: None,
            expected: Some(true),
            enabled: Some(false)
        }),
        Err(RegistryError::Conflict(_))
    ));
    assert!(matches!(
        s.change_installation(
            InstallationExpectation::Existing(installation.clone()),
            InstallationAction::Uninstall,
            None,
            None
        ),
        Err(RegistryError::Conflict(_))
    ));
    let settings = s.read_settings().unwrap();
    assert!(matches!(
        s.save_permission_review(PermissionReview {
            installation: installation.clone(),
            target: None,
            expected_settings: settings,
            items: vec![]
        }),
        Err(RegistryError::Conflict(_))
    ));
    assert!(matches!(
        s.acknowledge_scope(ScopeReview {
            installation,
            target: ArtifactId([7; 16]),
            acknowledgement: ScopeAcknowledgement {
                component: ComponentId(ids[0]),
                target_version: "1.0.0".into(),
                baseline: None,
                target_scope: ActivationScope::Application
            }
        }),
        Err(RegistryError::Conflict(_))
    ));
    assert!(matches!(
        s.apply_enablement_batch(
            snapshot.stamp,
            vec![EnablementEdit {
                package: PackageId(packages[0]),
                target: ArtifactId([7; 16]),
                component: ComponentId(ids[0]),
                project: None,
                expected: Some(true),
                enabled: Some(false)
            }]
        ),
        Err(RegistryError::Conflict(_))
    ));
    assert_eq!(choices(&mut s), (true, true));
    assert_eq!(revision(&s), 1);
    assert_eq!(count(&s, "component_scope_state"), 0);
    assert_eq!(count(&s, "permission_denials"), 0);
}

#[test]
fn commit_uncertainty_retains_existing_recovery_semantics_for_ensure_and_batch() {
    for configured in [false, true] {
        let (dir, mut s) = store();
        let snapshot = if configured {
            Some(s.ensure_bundled_configuration().unwrap().snapshot)
        } else {
            None
        };
        s.fixture_prepare_commit_failure().unwrap();
        let result = match snapshot {
            Some(snapshot) => s
                .apply_bundled_choice_batch(
                    snapshot.stamp,
                    vec![edit(BundledComponent::BasicMenu, true, false)],
                )
                .map(|_| ()),
            None => s.ensure_bundled_configuration().map(|_| ()),
        };
        assert!(matches!(result, Err(RegistryError::OutcomeUnknown(_))));
        assert_eq!(s.recovery(), Some(StoreRecovery::TransactionUncertain));
        assert!(matches!(
            s.read_bundled_choices(),
            Err(RegistryError::Unavailable(_))
        ));
        assert!(matches!(
            s.ensure_bundled_configuration(),
            Err(RegistryError::Unavailable(_))
        ));
        drop(s);
        let mut reopened = Store::open(&dir.path().join("registry.sqlite"), limits()).unwrap();
        assert_eq!(revision(&reopened), i64::from(configured));
        assert_eq!(
            reopened.read_bundled_choices().unwrap().is_some(),
            configured
        );
        if configured {
            assert_eq!(choices(&mut reopened), (true, true));
        }
    }
}

#[test]
fn rollback_uncertainty_is_not_reported_as_a_known_failed_save() {
    let (dir, mut s) = store();
    let snapshot = s.ensure_bundled_configuration().unwrap().snapshot;
    s.connection.execute_batch("CREATE TEMP TRIGGER reject_menu BEFORE UPDATE ON component_enablement_defaults WHEN NEW.component_id=(SELECT menu_component_id FROM bundled_catalog_state) BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    s.fail_rollback = true;
    assert!(matches!(
        s.apply_bundled_choice_batch(
            snapshot.stamp,
            vec![
                edit(BundledComponent::EditorIntegration, true, false),
                edit(BundledComponent::BasicMenu, true, false)
            ]
        ),
        Err(RegistryError::OutcomeUnknown(_))
    ));
    assert_eq!(s.recovery(), Some(StoreRecovery::TransactionUncertain));
    assert!(matches!(
        s.read_bundled_choices(),
        Err(RegistryError::Unavailable(_))
    ));
    drop(s);
    let mut reopened = Store::open(&dir.path().join("registry.sqlite"), limits()).unwrap();
    assert_eq!(choices(&mut reopened), (true, true));
    assert_eq!(revision(&reopened), 1);
}

#[test]
fn missing_unchanged_choice_blocks_batch_without_recreating_or_changing_any_choice() {
    let (_dir, mut s) = store();
    let snapshot = s.ensure_bundled_configuration().unwrap().snapshot;
    s.connection.execute("DELETE FROM component_enablement_defaults WHERE component_id=(SELECT editor_component_id FROM bundled_catalog_state)", []).unwrap();
    assert!(matches!(
        s.apply_bundled_choice_batch(
            snapshot.stamp,
            vec![edit(BundledComponent::BasicMenu, true, false)]
        ),
        Err(RegistryError::RecoveryRequired(_))
    ));
    assert_eq!(count(&s, "component_enablement_defaults"), 1);
    let menu: bool = s.connection.query_row("SELECT enabled FROM component_enablement_defaults WHERE component_id=(SELECT menu_component_id FROM bundled_catalog_state)", [], |r| r.get(0)).unwrap();
    assert!(menu);
    assert_eq!(revision(&s), 1);
}

#[test]
fn current_backup_restore_preserves_membership_namespace_and_choices() {
    let (dir, mut s) = store();
    let initial = s.ensure_bundled_configuration().unwrap().snapshot;
    s.apply_bundled_choice_batch(
        initial.stamp,
        vec![edit(BundledComponent::EditorIntegration, true, false)],
    )
    .unwrap();
    let backup = dir.path().join("backup.sqlite");
    s.backup(&backup).unwrap();
    let destination = dir.path().join("restored.sqlite");
    crate::plugin_registry::recovery::prepare_restore(
        &backup,
        Some(&dir.path().join("registry.sqlite")),
        &destination,
        true,
        &limits(),
    )
    .unwrap();
    let mut restored = Store::open(&destination, limits()).unwrap();
    let snapshot = restored.read_bundled_choices().unwrap().unwrap();
    assert_eq!(snapshot.namespace, initial.namespace);
    assert_eq!(
        (snapshot.editor_enabled, snapshot.menu_enabled),
        (false, true)
    );
    assert_eq!(snapshot.catalog, BundledCatalogId::V1);
    assert!(!restored.ensure_bundled_configuration().unwrap().initialized);
    assert_eq!(membership(&restored), membership(&s));
}
