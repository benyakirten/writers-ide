use super::*;
use crate::plugin_integrity::IntegrityLimits;
use tempfile::TempDir;

fn limits() -> RegistryLimits {
    RegistryLimits {
        integrity: IntegrityLimits {
            max_files: 64,
            max_file_bytes: 65536,
            max_total_bytes: 262144,
            max_path_bytes: 256,
            max_depth: 8,
        },
        max_rows: 2048,
        max_snapshot_bytes: 8 * MAX_BYTES,
        max_text_bytes: MAX_BYTES,
        max_location_bytes: 1024,
        max_review_items: 64,
    }
}
fn store() -> (TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::create(&dir.path().join("registry.sqlite"), limits()).unwrap();
    (dir, store)
}
// Populate only native durable records. No plugin modules or callbacks execute.
// All IDs and fingerprints are deterministic fixture values, not service stamps.
fn package(s: &Store, id: i64, scopes: &[ActivationScope]) -> ArtifactFacts {
    let artifact = ArtifactId([id as u8; 16]);
    let fingerprint = [id as u8; 32];
    s.connection
        .execute(
            "INSERT INTO packages(id,name) VALUES(?1,?2)",
            params![id, format!("package-{id}")],
        )
        .unwrap();
    s.connection.execute("INSERT INTO package_version_history(package_id,version,fingerprint_scheme,fingerprint) VALUES(?1,'1.0.0','writers-ide.file-set/1',?2)", params![id, fingerprint.as_slice()]).unwrap();
    s.connection.execute("INSERT INTO accepted_artifacts(id,package_id,version,integrity_record_version,storage_layout,display_name,description) VALUES(?1,?2,'1.0.0',1,?3,'Package','Description')", params![artifact.0.as_slice(), id, STORAGE_LAYOUT]).unwrap();
    s.connection
        .execute(
            "INSERT INTO package_installation_state(package_id,selected_artifact_id) VALUES(?1,?2)",
            params![id, artifact.0.as_slice()],
        )
        .unwrap();
    for (index, scope) in scopes.iter().enumerate() {
        let component = id * 100 + index as i64;
        s.connection
            .execute(
                "INSERT INTO components(id,package_id,local_id) VALUES(?1,?2,?3)",
                params![component, id, format!("component-{index}")],
            )
            .unwrap();
        s.connection.execute("INSERT INTO artifact_components(artifact_id,component_id,display_name,description,kind,activation_scope,default_enabled) VALUES(?1,?2,'Component','Description','frontend',?3,0)", params![artifact.0.as_slice(), component, scope_sql(*scope)]).unwrap();
    }
    ArtifactFacts {
        id: artifact,
        package: PackageId(id),
        version: "1.0.0".into(),
        fingerprint,
    }
}
fn project(s: &Store, id: i64, name: &str) {
    s.connection.execute("INSERT INTO project_registrations(id,display_name,path_encoding,path_bytes,directory_identity_scheme,directory_identity_bytes,location_revision) VALUES(?1,?2,'test',?3,'test',?3,1)", params![id, name, [id as u8].as_slice()]).unwrap();
}
fn edit(
    artifact: &ArtifactFacts,
    component: i64,
    project: Option<i64>,
    expected: Option<bool>,
    enabled: Option<bool>,
) -> EnablementEdit {
    EnablementEdit {
        package: artifact.package,
        target: artifact.id,
        component: ComponentId(component),
        project: project.map(ProjectId),
        expected,
        enabled,
    }
}
fn revision(s: &Store) -> i64 {
    read_revision(&s.connection).unwrap().value()
}

fn audit_step<T>(s: &mut Store, label: &str, operation: impl FnOnce(&mut Store) -> Result<T>) -> T {
    let before = revision(s);
    let value = operation(s).unwrap_or_else(|error| panic!("{label}: {error}"));
    assert_eq!(revision(s), before + 1, "{label} must advance exactly once");
    value
}
fn audit_prepared(version: &str, scope: ActivationScope, required: bool) -> PreparedArtifact {
    use crate::plugin_integrity::{create_record, verify_package};
    let dir = tempfile::tempdir().unwrap();
    let permission = if required {
        "{operation = \"external.open\", resource = \"http-https\"}"
    } else {
        ""
    };
    let text = format!(
        r#"manifest_version = 1
[package]
name = "audit"
display_name = "Audit"
version = "{version}"
description = "Revision audit"
[[components]]
id = "main"
display_name = "Main"
description = "Revision audit component"
kind = "frontend"
entry = "main.js"
runtime_profile = "writers-ide.frontend/1"
activation_scope = "{}"
default_enabled = true
capabilities = []
permissions = [{permission}]
"#,
        scope_sql(scope)
    );
    std::fs::write(dir.path().join("manifest.toml"), text).unwrap();
    std::fs::write(dir.path().join("main.js"), b"export default {};").unwrap();
    let record = create_record(dir.path(), &limits().integrity).unwrap();
    let verified = verify_package(dir.path(), &record, &limits().integrity).unwrap();
    PreparedArtifact::from_verified(&verified, Path::new("/test-only-artifact-store"), &limits())
        .unwrap()
}
fn audit_accept(
    s: &mut Store,
    version: &str,
    scope: ActivationScope,
    required: bool,
) -> ArtifactFacts {
    let prepared = audit_prepared(version, scope, required);
    let receipt = PublicationReceipt::for_test(&prepared);
    audit_step(s, "artifact acceptance", |s| {
        s.accept_artifact(prepared, receipt)
    })
}
fn audit_transition(
    s: &mut Store,
    package: PackageId,
    action: InstallationAction,
    target: Option<ArtifactId>,
) -> InstallationSnapshot {
    let expected = installation(&s.connection, package).unwrap();
    let mut verified = artifact_ids(&s.connection, package, &s.limits).unwrap();
    verified.extend(target);
    audit_step(s, &format!("installation {action:?}"), |s| {
        s.change_installation(
            InstallationExpectation::Existing(expected),
            action,
            target.map(ArtifactTarget::Accepted),
            Some(InstallationPrerequisites::for_test(verified, true)),
        )
    })
}
fn audit_project(name: &str, byte: u8) -> PreparedProject {
    PreparedProject::for_test(
        name.into(),
        ProjectLocation {
            path_encoding: "test-only-path/1".into(),
            path_bytes: vec![byte],
            directory_identity_scheme: "test-only-identity/1".into(),
            directory_identity_bytes: vec![byte, 0],
        },
    )
}

#[test]
fn batch_population_overflow_rolls_back_every_edit_and_revision_and_reopens() {
    let (dir, mut s) = store();
    s.limits.max_rows = 8;
    let artifact = audit_accept(&mut s, "1.0.0", ActivationScope::Project, false);
    audit_transition(
        &mut s,
        artifact.package,
        InstallationAction::Install { select_now: true },
        Some(artifact.id),
    );
    let first_project = audit_step(&mut s, "first registration", |s| {
        s.register_project(audit_project("First", 1))
    });
    let second_project = audit_step(&mut s, "second registration", |s| {
        s.register_project(audit_project("Second", 2))
    });
    let component = s.read_enablement().unwrap().packages[0].components[0].id;
    // Stable identities and overrides may remain after declarations disappear.
    // Populate retained history independently of the one selected declaration.
    let mut retained = Vec::new();
    for index in 0..7 {
        s.connection
            .execute(
                "INSERT INTO components(package_id,local_id) VALUES(?1,?2)",
                params![artifact.package.0, format!("retained-{index}")],
            )
            .unwrap();
        retained.push(ComponentId(s.connection.last_insert_rowid()));
    }
    for retained_component in &retained[..4] {
        for project in [first_project, second_project] {
            s.connection
                .execute(
                    "INSERT INTO project_component_overrides VALUES(?1,?2,0)",
                    params![project.0, retained_component.0],
                )
                .unwrap();
        }
    }
    // This is valid persisted state, not a fixture already over a population cap.
    validate_snapshot(&s.connection, &s.limits).unwrap();
    let snapshot = s.read_enablement().unwrap();
    assert_eq!(snapshot.packages[0].components.len(), 1);
    assert_eq!(
        snapshot.packages[0].components[0].project_overrides.len(),
        2
    );
    let before = revision(&s);
    let edits = vec![
        EnablementEdit {
            package: artifact.package,
            target: artifact.id,
            component,
            project: None,
            expected: Some(true),
            enabled: Some(false),
        },
        EnablementEdit {
            package: artifact.package,
            target: artifact.id,
            component,
            project: Some(first_project),
            expected: None,
            enabled: Some(true),
        },
        EnablementEdit {
            package: artifact.package,
            target: artifact.id,
            component,
            project: Some(second_project),
            expected: None,
            enabled: Some(true),
        },
    ];
    let result = s.apply_enablement_batch(snapshot.stamp, edits);
    assert!(
        matches!(result, Err(RegistryError::LimitExceeded(ref reason)) if reason == "project_component_overrides row budget")
    );
    assert_eq!(
        raw_choice(&s.connection, component, None).unwrap(),
        Some(true)
    );
    for project in [first_project, second_project] {
        assert_eq!(
            raw_choice(&s.connection, component, Some(project)).unwrap(),
            None
        );
    }
    let override_rows: i64 = s
        .connection
        .query_row(
            "SELECT count(*) FROM project_component_overrides",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(override_rows, 8);
    assert_eq!(revision(&s), before);
    assert_eq!(s.recovery(), None);
    validate_snapshot(&s.connection, &s.limits).unwrap();
    let limits = s.limits.clone();
    drop(s);
    let mut reopened = Store::open(&dir.path().join("registry.sqlite"), limits).unwrap();
    assert_eq!(
        reopened.read_enablement().unwrap().stamp.revision().value(),
        before
    );
    // S1 must also enforce whole-registry bounds, including retained rows that
    // its selected projection intentionally does not return.
    reopened.limits.max_rows = 7;
    assert!(matches!(
        reopened.read_enablement(),
        Err(RegistryError::LimitExceeded(_))
    ));
}

#[test]
fn policy_payload_growth_also_preserves_persistent_bounds_and_revision() {
    let (_dir, mut s) = store();
    let initial = s.read_enablement().unwrap();
    let saved = s
        .set_blocked_activation_policy(
            initial.stamp,
            BlockedActivationPolicy::Automatic,
            BlockedActivationPolicy::Manual,
        )
        .unwrap();
    s.register_project(audit_project(&"p".repeat(40_000), 1))
        .unwrap();
    // Find the exact scalar payload budget for this otherwise validated store.
    let mut low = 1;
    let mut high = s.limits.max_snapshot_bytes;
    while low < high {
        let middle = low + (high - low) / 2;
        let candidate = RegistryLimits {
            max_snapshot_bytes: middle,
            ..s.limits.clone()
        };
        match validation::bounds(&s.connection, &candidate) {
            Ok(()) => high = middle,
            Err(RegistryError::LimitExceeded(_)) => low = middle + 1,
            Err(error) => panic!("unexpected bounds error: {error}"),
        }
    }
    s.limits.max_snapshot_bytes = low;
    validate_snapshot(&s.connection, &s.limits).unwrap();
    let current = s.read_enablement().unwrap();
    assert!(current.stamp.revision() > saved.stamp.revision());
    let before = revision(&s);
    assert!(matches!(
        s.set_blocked_activation_policy(
            current.stamp,
            BlockedActivationPolicy::Manual,
            BlockedActivationPolicy::Automatic
        ),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert_eq!(revision(&s), before);
    assert_eq!(
        policy(&s.connection).unwrap(),
        BlockedActivationPolicy::Manual
    );
    assert_eq!(s.recovery(), None);
    validate_snapshot(&s.connection, &s.limits).unwrap();
}

#[test]
fn projection_rejects_missing_selected_join_rows_instead_of_omitting_them() {
    for target in ["package", "artifact", "history", "component", "owner"] {
        let (_dir, mut s) = store();
        let artifact = package(&s, 1, &[ActivationScope::Project; 2]);
        let other = package(&s, 2, &[ActivationScope::Project]);
        assert_eq!(s.read_enablement().unwrap().packages.len(), 2);
        s.connection
            .execute_batch("PRAGMA foreign_keys=OFF")
            .unwrap();
        match target {
            "package" => {
                s.connection
                    .execute("DELETE FROM packages WHERE id=1", [])
                    .unwrap();
            }
            "artifact" => {
                s.connection
                    .execute(
                        "DELETE FROM accepted_artifacts WHERE id=?1",
                        [artifact.id.0.as_slice()],
                    )
                    .unwrap();
            }
            "history" => {
                s.connection
                    .execute("DELETE FROM package_version_history WHERE package_id=1", [])
                    .unwrap();
            }
            "component" => {
                s.connection
                    .execute("DELETE FROM components WHERE id=101", [])
                    .unwrap();
            }
            "owner" => {
                s.connection
                    .execute_batch("DROP TRIGGER artifact_components_owner_update")
                    .unwrap();
                s.connection.execute("UPDATE artifact_components SET component_id=?1 WHERE artifact_id=?2 AND component_id=101", params![other.package.0 * 100, artifact.id.0.as_slice()]).unwrap();
            }
            _ => unreachable!(),
        }
        s.connection
            .execute_batch("PRAGMA foreign_keys=ON")
            .unwrap();
        assert!(
            matches!(s.read_enablement(), Err(RegistryError::RecoveryRequired(_))),
            "{target}"
        );
        assert_eq!(s.recovery(), Some(StoreRecovery::DomainInvalid), "{target}");
    }
}

#[test]
fn shared_revision_host_mode_and_uninstall_implicit_permission_cleanup_advance_once() {
    let (_dir, mut s) = store();
    let artifact = audit_accept(&mut s, "1.0.0", ActivationScope::Project, true);
    let installed = audit_transition(
        &mut s,
        artifact.package,
        InstallationAction::Install { select_now: true },
        Some(artifact.id),
    );
    let component = s.read_enablement().unwrap().packages[0].components[0].id;
    let key = DecisionKey {
        component,
        permission: NativePermission::ExternalOpen,
        coverage: Coverage::Application,
    };
    let secure = s.read_settings().unwrap();
    let trust = HostSettings {
        permission_mode: PermissionMode::Trust,
        ..secure
    };
    audit_step(&mut s, "enable Trust", |s| {
        s.set_host_settings(secure, trust)
    });
    for round in 0..2 {
        let expected = decisions::decision(&s.connection, &key).unwrap();
        audit_step(&mut s, "automatic approval", |s| {
            s.save_permission_review(PermissionReview {
                installation: installed.clone(),
                target: Some(artifact.id),
                expected_settings: trust,
                items: vec![PermissionReviewItem {
                    key: key.clone(),
                    expected,
                    effect: PermissionEffect::ApproveAutomatic,
                    consume_recovered: false,
                }],
            })
        });
        if round == 0 {
            audit_step(
                &mut s,
                "Secure mode and implicit automatic-approval cleanup",
                |s| s.set_host_settings(trust, secure),
            );
            assert_eq!(
                decisions::decision(&s.connection, &key).unwrap().approval,
                None
            );
            audit_step(&mut s, "return to Trust", |s| {
                s.set_host_settings(secure, trust)
            });
        }
    }
    s.connection.execute("INSERT INTO recovered_permission_approvals VALUES(?1,'external.open','http-https','application',NULL,1,1)", [component.0]).unwrap();
    audit_transition(
        &mut s,
        artifact.package,
        InstallationAction::Uninstall,
        None,
    );
    let decision = decisions::decision(&s.connection, &key).unwrap();
    assert_eq!(decision.approval, None);
    assert_eq!(decision.recovered, None);
    assert_eq!(
        raw_choice(&s.connection, component, None).unwrap(),
        Some(true)
    );
}

#[test]
fn shared_revision_audits_all_installation_actions_acceptance_and_cleanup() {
    let (_dir, mut s) = store();
    let first = audit_accept(&mut s, "1.0.0", ActivationScope::Project, true);
    let component = s.package_details(first.package).unwrap().artifacts[0].components[0].id;
    let installed = audit_transition(
        &mut s,
        first.package,
        InstallationAction::Install { select_now: true },
        Some(first.id),
    );
    assert_eq!(
        raw_choice(&s.connection, component, None).unwrap(),
        Some(true)
    );
    let review = ScopeReview {
        installation: installed.clone(),
        target: first.id,
        acknowledgement: ScopeAcknowledgement {
            component,
            target_version: first.version.clone(),
            baseline: None,
            target_scope: ActivationScope::Project,
        },
    };
    audit_step(
        &mut s,
        "selected initial scope review with implicit baseline write",
        |s| s.acknowledge_scope(review),
    );
    assert!(decisions::baseline(&s.connection, component)
        .unwrap()
        .is_some());
    let key = DecisionKey {
        component,
        permission: NativePermission::ExternalOpen,
        coverage: Coverage::Application,
    };
    let before = decisions::decision(&s.connection, &key).unwrap();
    let settings = s.read_settings().unwrap();
    audit_step(&mut s, "permission approval", |s| {
        s.save_permission_review(PermissionReview {
            installation: installed.clone(),
            target: Some(first.id),
            expected_settings: settings,
            items: vec![PermissionReviewItem {
                key: key.clone(),
                expected: before,
                effect: PermissionEffect::ApproveExplicit,
                consume_recovered: false,
            }],
        })
    });
    let update = audit_accept(&mut s, "2.0.0", ActivationScope::Application, false);
    let staged = audit_transition(
        &mut s,
        first.package,
        InstallationAction::StageUpdate,
        Some(update.id),
    );
    audit_step(&mut s, "legacy staged choice no-op", |s| {
        s.set_enablement(EnablementChange {
            installation: staged.clone(),
            target: update.id,
            component,
            project: None,
            expected: Some(true),
            enabled: Some(true),
        })
    });
    let baseline = decisions::baseline(&s.connection, component).unwrap();
    let review = ScopeReview {
        installation: staged.clone(),
        target: update.id,
        acknowledgement: ScopeAcknowledgement {
            component,
            target_version: update.version.clone(),
            baseline,
            target_scope: ActivationScope::Application,
        },
    };
    audit_step(&mut s, "staged scope review", |s| {
        s.acknowledge_scope(review.clone())
    });
    audit_step(&mut s, "accepted identical staged scope review", |s| {
        s.acknowledge_scope(review)
    });
    audit_transition(
        &mut s,
        first.package,
        InstallationAction::StageUpdate,
        Some(update.id),
    ); // Pointer no-op.
    let promoted = audit_transition(
        &mut s,
        first.package,
        InstallationAction::PromoteStage,
        None,
    );
    assert_eq!(
        promoted.pointers.as_ref().unwrap().selected,
        Some(update.id)
    );
    assert_eq!(
        decisions::baseline(&s.connection, component)
            .unwrap()
            .unwrap()
            .scope,
        ActivationScope::Application
    );
    assert_eq!(
        decisions::decision(&s.connection, &key).unwrap().approval,
        None
    ); // Implicit cleanup.
    audit_transition(
        &mut s,
        first.package,
        InstallationAction::RestorePrevious,
        None,
    );
    audit_transition(&mut s, first.package, InstallationAction::CancelStage, None);
    audit_transition(&mut s, first.package, InstallationAction::CancelStage, None); // Accepted no-op.
    let repair = audit_accept(&mut s, "2.0.0", ActivationScope::Application, false);
    let next = audit_accept(&mut s, "3.0.0", ActivationScope::Application, false);
    audit_transition(
        &mut s,
        first.package,
        InstallationAction::StageUpdate,
        Some(next.id),
    );
    audit_transition(
        &mut s,
        first.package,
        InstallationAction::Repair { keep_update: true },
        Some(repair.id),
    );
    audit_transition(&mut s, first.package, InstallationAction::CancelStage, None);
    audit_transition(
        &mut s,
        first.package,
        InstallationAction::CancelAllPending,
        None,
    );
    audit_transition(
        &mut s,
        first.package,
        InstallationAction::CancelAllPending,
        None,
    ); // Accepted no-op.
    audit_transition(
        &mut s,
        first.package,
        InstallationAction::Repair { keep_update: false },
        Some(repair.id),
    );
    audit_transition(
        &mut s,
        first.package,
        InstallationAction::PromoteStage,
        None,
    );
    audit_transition(&mut s, first.package, InstallationAction::Uninstall, None);
    audit_transition(&mut s, first.package, InstallationAction::Uninstall, None); // Accepted no-op.
    audit_step(&mut s, "unused artifact cleanup", |s| {
        s.remove_unused_artifact(next.id, ArtifactUnused::for_test(next.id))
    });
    audit_transition(
        &mut s,
        first.package,
        InstallationAction::Install { select_now: false },
        Some(first.id),
    );
    audit_transition(
        &mut s,
        first.package,
        InstallationAction::ReplaceStagedInstall,
        Some(update.id),
    );
    audit_transition(
        &mut s,
        first.package,
        InstallationAction::ReplaceStagedInstall,
        Some(update.id),
    ); // Accepted no-op.
    audit_transition(
        &mut s,
        first.package,
        InstallationAction::CancelAllPending,
        None,
    );
    // Fresh copies of a known release are distinct accepted artifacts, not
    // acceptance no-ops. Reusing an artifact ID is rejected by the existing API.
    let prepared = audit_prepared("4.0.0", ActivationScope::Project, false);
    let receipt = PublicationReceipt::for_test(&prepared);
    audit_step(&mut s, "first exact acceptance", |s| {
        s.accept_artifact(prepared, receipt)
    });
    let prepared = audit_prepared("4.0.0", ActivationScope::Project, false);
    let receipt = PublicationReceipt::for_test(&prepared);
    audit_step(&mut s, "same release fresh artifact acceptance", |s| {
        s.accept_artifact(prepared, receipt)
    });
}

#[test]
fn shared_revision_prepared_first_install_advances_once_for_all_implicit_writes() {
    let (_dir, mut s) = store();
    let prepared = audit_prepared("1.0.0", ActivationScope::Project, true);
    let id = prepared.id();
    let receipt = PublicationReceipt::for_test(&prepared);
    let installed = audit_step(&mut s, "combined acceptance and first selection", |s| {
        s.change_installation(
            InstallationExpectation::AbsentPackage("audit".into()),
            InstallationAction::Install { select_now: true },
            Some(ArtifactTarget::Prepared(Box::new((prepared, receipt)))),
            Some(InstallationPrerequisites::for_test([id], true)),
        )
    });
    assert_eq!(revision(&s), 1);
    assert_eq!(installed.pointers.as_ref().unwrap().selected, Some(id));
    let snapshot = s.read_enablement().unwrap();
    assert_eq!(
        snapshot.packages[0].components[0].application_choice,
        Some(true)
    );
}

#[test]
fn shared_revision_settings_projects_permissions_choices_and_legacy_preconditions() {
    let (_dir, mut s) = store();
    let artifact = audit_accept(&mut s, "1.0.0", ActivationScope::Project, true);
    let installed = audit_transition(
        &mut s,
        artifact.package,
        InstallationAction::Install { select_now: true },
        Some(artifact.id),
    );
    let component = s.read_enablement().unwrap().packages[0].components[0].id;
    let secure = s.read_settings().unwrap();
    let trust = HostSettings {
        permission_mode: PermissionMode::Trust,
        ..secure
    };
    audit_step(&mut s, "host mode update", |s| {
        s.set_host_settings(secure, trust)
    });
    audit_step(&mut s, "host settings no-op", |s| {
        s.set_host_settings(trust, trust)
    });
    let project = audit_step(&mut s, "registration", |s| {
        s.register_project(audit_project("Original", 1))
    });
    audit_step(&mut s, "name refresh", |s| {
        s.refresh_project_name(project, Revision(1), audit_project("Renamed", 1))
    });
    audit_step(&mut s, "name refresh no-op", |s| {
        s.refresh_project_name(project, Revision(1), audit_project("Renamed", 1))
    });
    let location_revision = audit_step(&mut s, "project relink", |s| {
        s.relink_project(
            project,
            Revision(1),
            audit_project("Moved", 2),
            RelinkPrerequisite::for_test(project, Revision(1)),
        )
    });
    audit_step(&mut s, "same-location relink", |s| {
        s.relink_project(
            project,
            location_revision,
            audit_project("Moved", 2),
            RelinkPrerequisite::for_test(project, location_revision),
        )
    });
    let change = EnablementChange {
        installation: installed.clone(),
        target: artifact.id,
        component,
        project: None,
        expected: Some(true),
        enabled: Some(false),
    };
    audit_step(&mut s, "legacy application choice", |s| {
        s.set_enablement(change)
    });
    let change = EnablementChange {
        installation: installed.clone(),
        target: artifact.id,
        component,
        project: Some(project),
        expected: None,
        enabled: None,
    };
    audit_step(&mut s, "legacy inherit no-op", |s| s.set_enablement(change));
    for effect in [
        PermissionEffect::ApproveAutomatic,
        PermissionEffect::ApproveAutomatic,
        PermissionEffect::Deny,
        PermissionEffect::ClearDenial,
        PermissionEffect::ClearDenial,
        PermissionEffect::ClearApproval,
        PermissionEffect::ClearApproval,
    ] {
        let key = DecisionKey {
            component,
            permission: NativePermission::ExternalOpen,
            coverage: Coverage::Application,
        };
        let expected = decisions::decision(&s.connection, &key).unwrap();
        audit_step(&mut s, &format!("permission {effect:?}"), |s| {
            s.save_permission_review(PermissionReview {
                installation: installed.clone(),
                target: Some(artifact.id),
                expected_settings: trust,
                items: vec![PermissionReviewItem {
                    key,
                    expected,
                    effect,
                    consume_recovered: false,
                }],
            })
        });
    }
    let resources = s.read_command_resource_settings().unwrap();
    let desired = CommandResourceSettings {
        max_caller_pending: resources.settings.max_caller_pending + 1,
        ..resources.settings
    };
    let updated = audit_step(&mut s, "resource update", |s| {
        s.set_command_resource_settings(resources.revision, desired)
    });
    let unchanged = audit_step(&mut s, "resource no-op", |s| {
        s.set_command_resource_settings(updated.revision, desired)
    });
    assert_eq!(updated, unchanged);
    // Old installation and resource expectations remain valid across unrelated
    // shared revisions. Only their own original preconditions govern these APIs.
    audit_step(
        &mut s,
        "legacy choice after unrelated shared changes",
        |s| {
            s.set_enablement(EnablementChange {
                installation: installed.clone(),
                target: artifact.id,
                component,
                project: None,
                expected: Some(false),
                enabled: Some(false),
            })
        },
    );
    let before = revision(&s);
    assert!(matches!(
        s.set_command_resource_settings(resources.revision, desired),
        Err(RegistryError::Conflict(_))
    ));
    assert!(matches!(
        s.set_host_settings(secure, secure),
        Err(RegistryError::Conflict(_))
    ));
    assert!(matches!(
        s.refresh_project_name(project, Revision(1), audit_project("Stale", 1)),
        Err(RegistryError::Conflict(_))
    ));
    assert!(matches!(
        s.set_enablement(EnablementChange {
            installation: installed,
            target: artifact.id,
            component,
            project: None,
            expected: Some(true),
            enabled: Some(true)
        }),
        Err(RegistryError::Conflict(_))
    ));
    assert_eq!(revision(&s), before);
    assert_eq!(s.read_command_resource_settings().unwrap(), updated);
}

#[test]
fn shared_revision_exhaustion_rolls_back_resource_noop_update_and_prior_mutation() {
    let (_dir, mut s) = store();
    let resources = s.read_command_resource_settings().unwrap();
    s.connection
        .execute(
            "UPDATE host_settings SET enablement_review_revision=?1",
            [i64::MAX],
        )
        .unwrap();
    assert!(matches!(
        s.set_command_resource_settings(resources.revision, resources.settings),
        Err(RegistryError::LimitExceeded(_))
    ));
    let desired = CommandResourceSettings {
        max_caller_pending: 1,
        ..resources.settings
    };
    assert!(matches!(
        s.set_command_resource_settings(resources.revision, desired),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert!(matches!(
        s.register_project(audit_project("Must roll back", 1)),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert_eq!(s.read_command_resource_settings().unwrap(), resources);
    assert!(s.read_enablement().unwrap().projects.is_empty());
    assert_eq!(revision(&s), i64::MAX);
    assert_eq!(s.recovery(), None);
    // A rollback failure after the callback has succeeded is still uncertain.
    s.fail_rollback = true;
    assert!(matches!(
        s.set_command_resource_settings(resources.revision, resources.settings),
        Err(RegistryError::OutcomeUnknown(_))
    ));
    assert_eq!(s.recovery(), Some(StoreRecovery::TransactionUncertain));
    assert!(matches!(
        s.read_enablement(),
        Err(RegistryError::Unavailable(_))
    ));
}

#[test]
fn shared_revision_reads_backups_and_known_failures_do_not_advance() {
    let (dir, mut s) = store();
    let artifact = audit_accept(&mut s, "1.0.0", ActivationScope::Project, true);
    audit_transition(
        &mut s,
        artifact.package,
        InstallationAction::Install { select_now: true },
        Some(artifact.id),
    );
    let project = audit_step(&mut s, "registration", |s| {
        s.register_project(audit_project("Project", 1))
    });
    let before = revision(&s);
    s.read_settings().unwrap();
    s.read_enablement().unwrap();
    s.read_command_resource_settings().unwrap();
    s.package_details(artifact.package).unwrap();
    s.project_details(project).unwrap();
    let backup = dir.path().join("backup.sqlite");
    s.backup(&backup).unwrap();
    assert_eq!(revision(&s), before);
    let backup = Connection::open_with_flags(backup, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(read_revision(&backup).unwrap().value(), before);
    assert!(matches!(
        s.remove_unused_artifact(artifact.id, ArtifactUnused::for_test(artifact.id)),
        Err(RegistryError::Conflict(_))
    ));
    let stale = InstallationSnapshot {
        package: artifact.package,
        revision: Revision(1),
        pointers: None,
    };
    assert!(matches!(
        s.change_installation(
            InstallationExpectation::Existing(stale),
            InstallationAction::Uninstall,
            None,
            None
        ),
        Err(RegistryError::Conflict(_))
    ));
    assert_eq!(revision(&s), before);
}

#[test]
fn canonical_revision_codec_and_opaque_associations() {
    for value in [0, 1, 9_007_199_254_740_992, i64::MAX] {
        let revision = EnablementRevision::new(value).unwrap();
        let encoded = serde_json::to_string(&revision).unwrap();
        assert_eq!(encoded, format!("\"{value}\""));
        assert_eq!(
            serde_json::from_str::<EnablementRevision>(&encoded).unwrap(),
            revision
        );
    }
    for text in [
        "0",
        "-1",
        "\"\"",
        "\"00\"",
        "\"01\"",
        "\"+1\"",
        "\"-1\"",
        "\" 1\"",
        "\"1.0\"",
        "\"9223372036854775808\"",
    ] {
        assert!(
            serde_json::from_str::<EnablementRevision>(text).is_err(),
            "{text}"
        );
    }
    assert!(EnablementRevision::new(-1).is_err());
    assert!(matches!(
        EnablementRevision::new(i64::MAX).unwrap().next(),
        Err(RegistryError::LimitExceeded(_))
    ));
    let a = Arc::new(());
    let b = Arc::new(());
    let zero = EnablementRevision::default();
    let stamp = EnablementStamp::new(&a, zero);
    stamp.check(&a, zero).unwrap();
    assert!(matches!(
        stamp.check(&b, zero),
        Err(RegistryError::Conflict(_))
    ));
    assert!(matches!(
        stamp.check(&a, zero.next().unwrap()),
        Err(RegistryError::Conflict(_))
    ));
}

#[test]
fn projection_expands_all_registered_projects_and_preserves_raw_choices() {
    let (_dir, mut s) = store();
    let artifact = package(
        &s,
        1,
        &[ActivationScope::Project, ActivationScope::Application],
    );
    project(&s, 1, "Unopened project");
    project(&s, 2, "Other project");
    s.connection
        .execute(
            "INSERT INTO component_enablement_defaults VALUES(101,0)",
            [],
        )
        .unwrap();
    s.connection
        .execute(
            "INSERT INTO project_component_overrides VALUES(1,100,1)",
            [],
        )
        .unwrap();
    // Retained application-component overrides must stay inactive and untouched.
    s.connection
        .execute(
            "INSERT INTO project_component_overrides VALUES(1,101,1)",
            [],
        )
        .unwrap();
    let snapshot = s.read_enablement().unwrap();
    assert_eq!(
        snapshot.blocked_activation_policy,
        BlockedActivationPolicy::Automatic
    );
    assert_eq!(snapshot.permission_mode, PermissionMode::Secure);
    assert_eq!(snapshot.projects.len(), 2);
    assert_eq!(snapshot.projects[0].display_name, "Unopened project");
    assert_eq!(snapshot.packages[0].artifact, artifact);
    assert_eq!(snapshot.packages[0].canonical_id, "package-1");
    let components = &snapshot.packages[0].components;
    assert_eq!(components[0].application_choice, None);
    assert_eq!(components[0].blocker, Some(ScopeBlocker::InitialReview));
    assert_eq!(
        components[0].project_overrides,
        vec![
            EnablementOverride {
                project: ProjectId(1),
                enabled: Some(true)
            },
            EnablementOverride {
                project: ProjectId(2),
                enabled: None
            }
        ]
    );
    assert_eq!(components[1].application_choice, Some(false));
    assert!(components[1].project_overrides.is_empty());
    assert_eq!(
        raw_choice(&s.connection, ComponentId(101), Some(ProjectId(1))).unwrap(),
        Some(true)
    );
    assert_eq!(revision(&s), 0);
}

#[test]
fn projection_separates_active_denied_recovered_and_empty_decisions() {
    let (_dir, mut s) = store();
    let artifact = package(
        &s,
        1,
        &[ActivationScope::Project, ActivationScope::Application],
    );
    project(&s, 1, "Project");
    s.connection
        .execute(
            "INSERT INTO artifact_package_permissions VALUES(?1,'external.open','http-https')",
            [artifact.id.0.as_slice()],
        )
        .unwrap();
    s.connection.execute("INSERT INTO artifact_component_permissions VALUES(?1,100,'external.open','http-https')", [artifact.id.0.as_slice()]).unwrap();
    s.connection.execute("INSERT INTO permission_approvals VALUES(100,'external.open','http-https','application',NULL,'automatic')", []).unwrap();
    s.connection.execute("INSERT INTO permission_denials VALUES(100,'external.open','http-https','application',NULL)", []).unwrap();
    s.connection.execute("INSERT INTO recovered_permission_approvals VALUES(100,'external.open','http-https','project',1,1,1)", []).unwrap();
    s.connection.execute("INSERT INTO permission_approvals VALUES(101,'external.open','http-https','project',1,'explicit')", []).unwrap();
    // An obsolete permission record is retained but excluded.
    s.connection.execute("INSERT INTO permission_denials VALUES(100,'project.files.read','project','application',NULL)", []).unwrap();
    let snapshot = s.read_enablement().unwrap();
    let components = &snapshot.packages[0].components;
    assert_eq!(
        components[0].requirements,
        vec![NativePermission::ExternalOpen]
    );
    assert_eq!(components[0].decisions.len(), 2);
    let application = &components[0].decisions[0];
    assert_eq!(application.approval, Some(ApprovalSource::Automatic));
    assert!(application.denied);
    assert_eq!(application.recovered, None);
    let project = &components[0].decisions[1];
    assert_eq!(project.approval, None);
    assert!(!project.denied);
    assert_eq!(project.recovered, Some((true, true)));
    assert!(!permission_covered(
        PermissionMode::Trust,
        ComponentId(100),
        NativePermission::ExternalOpen,
        Some(ProjectId(1)),
        &components[0].decisions
    ));
    assert_eq!(components[1].decisions.len(), 1);
    assert_eq!(components[1].decisions[0].approval, None);
    assert!(!components[1].decisions[0].denied);
}

#[test]
fn scope_acknowledgements_require_full_selected_target_and_current_baseline() {
    let (_dir, mut s) = store();
    package(&s, 1, &[ActivationScope::Project]);
    s.connection.execute("INSERT INTO component_scope_acknowledgements VALUES(100,1,'1.0.0','initial',NULL,NULL,'project')", []).unwrap();
    let snapshot = s.read_enablement().unwrap();
    assert!(snapshot.packages[0].components[0].acknowledgement.is_some());
    s.connection.execute("INSERT INTO package_version_history(package_id,version,fingerprint_scheme,fingerprint) VALUES(1,'1.0.0+other','writers-ide.file-set/1',?1)", [[2_u8; 32].as_slice()]).unwrap();
    s.connection
        .execute(
            "UPDATE component_scope_acknowledgements SET target_version='1.0.0+other'",
            [],
        )
        .unwrap();
    assert!(s.read_enablement().unwrap().packages[0].components[0]
        .acknowledgement
        .is_none());
    s.connection
        .execute("DELETE FROM component_scope_acknowledgements", [])
        .unwrap();
    s.connection
        .execute(
            "INSERT INTO component_scope_state VALUES(100,'application',2)",
            [],
        )
        .unwrap();
    s.connection.execute("INSERT INTO component_scope_acknowledgements VALUES(100,1,'1.0.0','scope-change','application',1,'project')", []).unwrap();
    let snapshot = s.read_enablement().unwrap();
    assert_eq!(
        snapshot.packages[0].components[0].blocker,
        Some(ScopeBlocker::ScopeChange)
    );
    assert!(snapshot.packages[0].components[0].acknowledgement.is_none());
    s.connection
        .execute(
            "UPDATE component_scope_acknowledgements SET expected_scope_revision=2",
            [],
        )
        .unwrap();
    let snapshot = s.read_enablement().unwrap();
    let component = &snapshot.packages[0].components[0];
    assert_eq!(
        component.acknowledgement.as_ref().unwrap().baseline,
        component.baseline
    );
    // Nested baseline in the acknowledgement is a separate returned row.
    let mut budget = Budget::new(&limits());
    read(&s.connection, &limits(), &s.enablement_association).unwrap();
    read_baseline(&s.connection, ComponentId(100), &mut budget).unwrap();
    read_acknowledgement(
        &s.connection,
        &snapshot.packages[0].artifact,
        ComponentId(100),
        ActivationScope::Project,
        component.baseline.as_ref(),
        &mut budget,
    )
    .unwrap();
    assert_eq!(budget.rows, 3);
}

#[test]
fn batch_is_atomic_advances_once_and_raw_inherit_deletes() {
    let (_dir, mut s) = store();
    let artifact = package(&s, 1, &[ActivationScope::Project]);
    project(&s, 1, "Project");
    let before = s.read_enablement().unwrap();
    let edits = vec![
        edit(&artifact, 100, None, None, Some(false)),
        edit(&artifact, 100, Some(1), None, Some(true)),
    ];
    let saved = s
        .apply_enablement_batch(before.stamp.clone(), edits.clone())
        .unwrap();
    assert_eq!(saved.edits, edits);
    assert_eq!(saved.stamp.revision().value(), 1);
    assert_eq!(revision(&s), 1);
    assert!(matches!(
        s.apply_enablement_batch(
            before.stamp,
            vec![edit(&artifact, 100, None, Some(false), Some(false))]
        ),
        Err(RegistryError::Conflict(_))
    ));
    let saved = s
        .apply_enablement_batch(
            saved.stamp,
            vec![
                edit(&artifact, 100, None, Some(false), Some(false)),
                edit(&artifact, 100, Some(1), Some(true), None),
            ],
        )
        .unwrap();
    assert_eq!(saved.stamp.revision().value(), 2);
    assert_eq!(
        raw_choice(&s.connection, ComponentId(100), None).unwrap(),
        Some(false)
    );
    assert_eq!(
        raw_choice(&s.connection, ComponentId(100), Some(ProjectId(1))).unwrap(),
        None
    );
    let snapshot = s.read_enablement().unwrap();
    let invalid = vec![
        edit(&artifact, 100, None, Some(false), Some(true)),
        edit(&artifact, 100, Some(1), Some(false), Some(true)),
    ];
    assert!(matches!(
        s.apply_enablement_batch(snapshot.stamp, invalid),
        Err(RegistryError::Conflict(_))
    ));
    assert_eq!(revision(&s), 2);
    assert_eq!(
        raw_choice(&s.connection, ComponentId(100), None).unwrap(),
        Some(false)
    );
}

#[test]
fn batch_rejects_duplicate_scope_wrong_ownership_unknown_project_and_staged_only() {
    let (_dir, mut s) = store();
    let artifact = package(
        &s,
        1,
        &[ActivationScope::Project, ActivationScope::Application],
    );
    let other = package(&s, 2, &[ActivationScope::Project]);
    project(&s, 1, "Project");
    let base = edit(&artifact, 100, None, None, Some(true));
    let invalid_batches = vec![
        vec![],
        vec![base.clone(); MAX_BATCH + 1],
        vec![base.clone(), base.clone()],
        vec![edit(&other, 100, None, None, Some(true))],
        vec![edit(&artifact, 101, Some(1), None, Some(true))],
        vec![edit(&artifact, 100, Some(99), None, Some(true))],
        vec![edit(&artifact, 100, None, None, None)],
    ];
    for edits in invalid_batches {
        let stamp = s.read_enablement().unwrap().stamp;
        assert!(s.apply_enablement_batch(stamp, edits).is_err());
        assert_eq!(revision(&s), 0);
    }
    s.connection.execute("UPDATE package_installation_state SET selected_artifact_id=NULL,staged_artifact_id=?1 WHERE package_id=1", [artifact.id.0.as_slice()]).unwrap();
    let stamp = s.read_enablement().unwrap().stamp;
    assert!(matches!(
        s.apply_enablement_batch(stamp, vec![base]),
        Err(RegistryError::Conflict(_))
    ));
}

#[test]
fn accepted_noop_and_choice_aba_conflict_with_old_stamp() {
    let (_dir, mut s) = store();
    let artifact = package(&s, 1, &[ActivationScope::Project]);
    let first = s.read_enablement().unwrap();
    let saved = s
        .apply_enablement_batch(
            first.stamp.clone(),
            vec![edit(&artifact, 100, None, None, Some(true))],
        )
        .unwrap();
    let old = saved.stamp.clone();
    let saved = s
        .apply_enablement_batch(
            saved.stamp,
            vec![edit(&artifact, 100, None, Some(true), Some(false))],
        )
        .unwrap();
    let saved = s
        .apply_enablement_batch(
            saved.stamp,
            vec![edit(&artifact, 100, None, Some(false), Some(true))],
        )
        .unwrap();
    assert!(matches!(
        s.apply_enablement_batch(
            old,
            vec![edit(&artifact, 100, None, Some(true), Some(true))]
        ),
        Err(RegistryError::Conflict(_))
    ));
    let saved = s
        .apply_enablement_batch(
            saved.stamp,
            vec![edit(&artifact, 100, None, Some(true), Some(true))],
        )
        .unwrap();
    assert_eq!(saved.stamp.revision().value(), 4);
    assert_eq!(revision(&s), 4);
}

#[test]
fn policy_checks_both_expectations_and_foreign_service_and_exhaustion() {
    let (_dir, mut s) = store();
    let (_other_dir, mut other) = store();
    let old = s.read_enablement().unwrap();
    let foreign = other.read_enablement().unwrap();
    assert!(matches!(
        s.set_blocked_activation_policy(
            foreign.stamp,
            BlockedActivationPolicy::Automatic,
            BlockedActivationPolicy::Manual
        ),
        Err(RegistryError::Conflict(_))
    ));
    assert!(matches!(
        s.set_blocked_activation_policy(
            old.stamp.clone(),
            BlockedActivationPolicy::Manual,
            BlockedActivationPolicy::Manual
        ),
        Err(RegistryError::Conflict(_))
    ));
    let saved = s
        .set_blocked_activation_policy(
            old.stamp.clone(),
            BlockedActivationPolicy::Automatic,
            BlockedActivationPolicy::Manual,
        )
        .unwrap();
    assert_eq!(saved.policy, BlockedActivationPolicy::Manual);
    assert_eq!(saved.stamp.revision().value(), 1);
    assert!(matches!(
        s.set_blocked_activation_policy(
            old.stamp,
            BlockedActivationPolicy::Manual,
            BlockedActivationPolicy::Manual
        ),
        Err(RegistryError::Conflict(_))
    ));
    let saved = s
        .set_blocked_activation_policy(
            saved.stamp,
            BlockedActivationPolicy::Manual,
            BlockedActivationPolicy::Manual,
        )
        .unwrap();
    assert_eq!(saved.stamp.revision().value(), 2);
    s.connection
        .execute(
            "UPDATE host_settings SET enablement_review_revision=?1",
            [i64::MAX],
        )
        .unwrap();
    let snapshot = s.read_enablement().unwrap();
    assert!(matches!(
        s.set_blocked_activation_policy(
            snapshot.stamp,
            BlockedActivationPolicy::Manual,
            BlockedActivationPolicy::Automatic
        ),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert_eq!(
        policy(&s.connection).unwrap(),
        BlockedActivationPolicy::Manual
    );
    assert_eq!(revision(&s), i64::MAX);
}

#[test]
fn batch_sql_failure_rolls_back_prior_edits_and_preserves_revision() {
    let (_dir, mut s) = store();
    let artifact = package(&s, 1, &[ActivationScope::Project]);
    project(&s, 1, "Project");
    s.connection.execute_batch("CREATE TEMP TRIGGER fail_override BEFORE INSERT ON project_component_overrides BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
    let stamp = s.read_enablement().unwrap().stamp;
    let result = s.apply_enablement_batch(
        stamp,
        vec![
            edit(&artifact, 100, None, None, Some(true)),
            edit(&artifact, 100, Some(1), None, Some(true)),
        ],
    );
    assert!(matches!(result, Err(RegistryError::Storage(_))));
    assert_eq!(revision(&s), 0);
    assert_eq!(
        raw_choice(&s.connection, ComponentId(100), None).unwrap(),
        None
    );
    assert_eq!(s.recovery(), None);
}

#[test]
fn batch_uncertain_rollback_poisons_without_followup_read() {
    let (_dir, mut s) = store();
    let artifact = package(&s, 1, &[ActivationScope::Project]);
    let stamp = s.read_enablement().unwrap().stamp;
    s.fail_rollback = true;
    let result = s.apply_enablement_batch(
        stamp,
        vec![edit(&artifact, 100, None, Some(false), Some(true))],
    );
    assert!(matches!(result, Err(RegistryError::OutcomeUnknown(_))));
    assert_eq!(s.recovery(), Some(StoreRecovery::TransactionUncertain));
    assert!(matches!(
        s.read_enablement(),
        Err(RegistryError::Unavailable(_))
    ));
}

#[test]
fn exact_population_caps_and_all_forty_edits_pass() {
    let (_dir, mut s) = store();
    let mut artifacts = Vec::new();
    for id in 1..=4 {
        artifacts.push(package(&s, id, &[ActivationScope::Project; 2]));
    }
    for id in 1..=4 {
        project(&s, id, "Project");
    }
    let snapshot = s.read_enablement().unwrap();
    assert_eq!(snapshot.packages.len(), MAX_PACKAGES);
    assert_eq!(snapshot.projects.len(), MAX_PROJECTS);
    let mut edits = Vec::new();
    for artifact in &artifacts {
        for offset in 0..2 {
            let component = artifact.package.0 * 100 + offset;
            edits.push(edit(artifact, component, None, None, Some(true)));
            for project in 1..=4 {
                edits.push(edit(artifact, component, Some(project), None, Some(false)));
            }
        }
    }
    assert_eq!(edits.len(), MAX_BATCH);
    let saved = s.apply_enablement_batch(snapshot.stamp, edits).unwrap();
    assert_eq!(saved.edits.len(), MAX_BATCH);
    assert_eq!(revision(&s), 1);
    let snapshot = s.read_enablement().unwrap();
    assert!(snapshot
        .packages
        .iter()
        .flat_map(|p| &p.components)
        .all(|c| c.application_choice == Some(true) && c.project_overrides.len() == 4));
}

#[test]
fn excess_packages_components_and_unopened_projects_refuse_complete_read() {
    for kind in 0..3 {
        let (_dir, mut s) = store();
        match kind {
            0 => {
                for id in 1..=5 {
                    package(&s, id, &[ActivationScope::Project]);
                }
            }
            1 => {
                package(&s, 1, &[ActivationScope::Project; 9]);
            }
            _ => {
                for id in 1..=5 {
                    project(&s, id, "Project");
                }
            }
        }
        assert!(matches!(
            s.read_enablement(),
            Err(RegistryError::LimitExceeded(_))
        ));
        assert_eq!(revision(&s), 0);
    }
}

#[test]
fn budgets_charge_before_copy_and_before_nested_expansion() {
    let mut budget = Budget::new(&limits());
    budget.reserve(MAX_ROWS, MAX_BYTES).unwrap();
    assert!(matches!(
        budget.reserve(1, 0),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert!(matches!(
        budget.reserve(0, 1),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert!(matches!(
        budget.reserve(usize::MAX, 0),
        Err(RegistryError::LimitExceeded(_))
    ));
    let (_dir, mut s) = store();
    project(&s, 1, "Project");
    // Snapshot fields: namespace/revision/two enums (26); project identity and
    // qualified public identity (32). Text bytes consume the remaining budget.
    s.connection
        .execute(
            "UPDATE project_registrations SET display_name=?1",
            ["x".repeat(MAX_BYTES - 58)],
        )
        .unwrap();
    assert_eq!(
        s.read_enablement().unwrap().projects[0].display_name.len(),
        MAX_BYTES - 58
    );
    s.connection
        .execute(
            "UPDATE project_registrations SET display_name=?1",
            ["x".repeat(MAX_BYTES - 57)],
        )
        .unwrap();
    assert!(matches!(
        s.read_enablement(),
        Err(RegistryError::LimitExceeded(_))
    ));
    s.limits.max_text_bytes = 3;
    s.connection
        .execute("UPDATE project_registrations SET display_name='four'", [])
        .unwrap();
    assert!(matches!(
        s.read_enablement(),
        Err(RegistryError::LimitExceeded(_))
    ));
}

#[test]
fn one_sqlite_snapshot_remains_coherent_across_external_commit() {
    let (dir, mut s) = store();
    let artifact = package(&s, 1, &[ActivationScope::Project]);
    let writer = Connection::open(dir.path().join("registry.sqlite")).unwrap();
    let association = Arc::clone(&s.enablement_association);
    let tx = s.connection.transaction().unwrap();
    assert_eq!(read_revision(&tx).unwrap().value(), 0); // Establish the read snapshot.
    writer.execute_batch("BEGIN IMMEDIATE; INSERT INTO component_enablement_defaults VALUES(100,1); UPDATE host_settings SET enablement_review_revision=1,blocked_activation_policy='manual'; COMMIT;").unwrap();
    let historical = read(&tx, &limits(), &association).unwrap();
    assert_eq!(historical.stamp.revision().value(), 0);
    assert_eq!(historical.packages[0].artifact, artifact);
    assert_eq!(
        historical.packages[0].components[0].application_choice,
        None
    );
    assert_eq!(
        historical.blocked_activation_policy,
        BlockedActivationPolicy::Automatic
    );
    tx.commit().unwrap();
    let current = s.read_enablement().unwrap();
    assert_eq!(current.stamp.revision().value(), 1);
    assert_eq!(
        current.packages[0].components[0].application_choice,
        Some(true)
    );
    assert_eq!(
        current.blocked_activation_policy,
        BlockedActivationPolicy::Manual
    );
}

#[test]
fn permission_aba_invalidates_choice_review_and_exhausted_batch_is_unchanged() {
    let (_dir, mut s) = store();
    let artifact = package(&s, 1, &[ActivationScope::Project]);
    let old = s.read_enablement().unwrap().stamp;
    s.mutate(|tx, _| {
        tx.execute("INSERT INTO permission_denials VALUES(100,'external.open','http-https','application',NULL)", [])?;
        Ok(())
    }).unwrap();
    s.mutate(|tx, _| {
        tx.execute("DELETE FROM permission_denials WHERE component_id=100", [])?;
        Ok(())
    })
    .unwrap();
    assert_eq!(revision(&s), 2);
    assert!(matches!(
        s.apply_enablement_batch(old, vec![edit(&artifact, 100, None, None, Some(true))]),
        Err(RegistryError::Conflict(_))
    ));
    s.connection
        .execute(
            "UPDATE host_settings SET enablement_review_revision=?1",
            [i64::MAX],
        )
        .unwrap();
    let current = s.read_enablement().unwrap().stamp;
    assert!(matches!(
        s.apply_enablement_batch(current, vec![edit(&artifact, 100, None, None, Some(true))]),
        Err(RegistryError::LimitExceeded(_))
    ));
    assert_eq!(revision(&s), i64::MAX);
    assert_eq!(
        raw_choice(&s.connection, ComponentId(100), None).unwrap(),
        None
    );
}

#[test]
fn malformed_stored_types_and_policy_are_not_defaulted() {
    let (_dir, mut s) = store();
    s.connection.execute_batch("PRAGMA ignore_check_constraints=ON; UPDATE host_settings SET blocked_activation_policy='invalid';").unwrap();
    assert!(matches!(
        s.read_enablement(),
        Err(RegistryError::RecoveryRequired(_))
    ));
    let (_dir, mut s) = store();
    s.connection.execute_batch("PRAGMA ignore_check_constraints=ON; UPDATE host_settings SET enablement_review_revision=-1;").unwrap();
    assert!(matches!(
        s.read_enablement(),
        Err(RegistryError::RecoveryRequired(_))
    ));
    let (_dir, mut s) = store();
    project(&s, 1, "Project");
    s.connection
        .execute(
            "UPDATE project_registrations SET display_name=CAST(x'ff' AS TEXT)",
            [],
        )
        .unwrap();
    assert!(matches!(
        s.read_enablement(),
        Err(RegistryError::RecoveryRequired(_))
    ));
}

#[test]
fn reopen_preserves_policy_but_rejects_same_namespace_revision_stamp() {
    let (dir, mut s) = store();
    let before = s.read_enablement().unwrap();
    let saved = s
        .set_blocked_activation_policy(
            before.stamp,
            BlockedActivationPolicy::Automatic,
            BlockedActivationPolicy::Manual,
        )
        .unwrap();
    let namespace = s.read_enablement().unwrap().namespace;
    drop(s);
    let mut reopened = Store::open(&dir.path().join("registry.sqlite"), limits()).unwrap();
    let snapshot = reopened.read_enablement().unwrap();
    assert_eq!(snapshot.namespace, namespace);
    assert_eq!(snapshot.stamp.revision(), saved.stamp.revision());
    assert_eq!(
        snapshot.blocked_activation_policy,
        BlockedActivationPolicy::Manual
    );
    assert!(matches!(
        reopened.set_blocked_activation_policy(
            saved.stamp,
            BlockedActivationPolicy::Manual,
            BlockedActivationPolicy::Automatic
        ),
        Err(RegistryError::Conflict(_))
    ));
}
