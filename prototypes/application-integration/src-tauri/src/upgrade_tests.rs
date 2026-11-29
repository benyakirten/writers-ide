use crate::{
    campaign,
    owned::{OwnedParent, UpgradeScenario, MARKER},
    plugin_registry as registry, seed_modules, upgrade_data,
};
use std::fs;

fn fixture(scenario: UpgradeScenario) -> (tempfile::TempDir, OwnedParent) {
    let dir = tempfile::tempdir().unwrap();
    let path = fs::canonicalize(dir.path()).unwrap();
    let id = "a".repeat(32);
    fs::write(
        path.join(MARKER),
        serde_json::json!({"schema":1,"runId":id}).to_string(),
    )
    .unwrap();
    let mut parent = OwnedParent::validate(path, id, false).unwrap();
    parent.upgrade_scenario = Some(scenario);
    seed_modules::seed_input(&parent.root(), Some(scenario)).unwrap();
    upgrade_data::seed_evidence(&parent.parent, scenario).unwrap();
    (dir, parent)
}
fn run(future: impl std::future::Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future);
}

#[test]
fn six_upgrade_inputs_use_real_bounded_opening_and_preserve_all_common_records() {
    for scenario in [
        UpgradeScenario::Upgrade,
        UpgradeScenario::Current,
        UpgradeScenario::Unknown,
        UpgradeScenario::Occupied,
        UpgradeScenario::CountFull,
        UpgradeScenario::BytesFull,
    ] {
        let (_dir, parent) = fixture(scenario);
        let path = upgrade_data::database(&parent.root()).unwrap();
        let baseline = upgrade_data::logical(&path, true).unwrap();
        let seed_baseline: upgrade_data::Baseline =
            serde_json::from_slice(&fs::read(parent.parent.join("upgrade-baseline.json")).unwrap())
                .unwrap();
        let expected_version = match scenario {
            UpgradeScenario::Current => 3,
            UpgradeScenario::Unknown => 4,
            _ => 1,
        };
        assert_eq!(seed_baseline.schema_version, expected_version);
        assert!(seed_modules::seed_input(&parent.root(), Some(scenario)).is_err());
        assert_eq!(upgrade_data::logical(&path, true).unwrap(), baseline);
        let policy = registry::UpgradeBackupPolicy::new(
            parent.parent.join("registry-upgrade-backups"),
            2,
            8 * 1024 * 1024,
            16 * 1024 * 1024,
        )
        .unwrap();
        let mut selected = registry::SelectedRegistry::begin_with_upgrade(
            &parent.root(),
            policy,
            campaign::registry_limits(),
            registry::RegistryCapacity::with_observers(16, 8, 16).unwrap(),
        )
        .unwrap_or_else(|_| panic!("seed selection failed: {scenario:?}"));
        run(async {
            match selected.opening.complete().await {
                Ok(session) => {
                    assert!(scenario.ready(), "unexpected readiness: {scenario:?}");
                    let c = rusqlite::Connection::open(&path).unwrap();
                    let state: (i64, i64, String) = c
                                            .query_row(
                                                "SELECT schema_version, enablement_review_revision, blocked_activation_policy FROM registry_metadata CROSS JOIN host_settings",
                                                [],
                                                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                                            )
                                            .unwrap();
                    assert_eq!(state, (3, 0, "automatic".into()));
                    c.close().unwrap();
                    let saved = session
                        .handle
                        .read_command_resource_settings()
                        .await
                        .unwrap();
                    if scenario == UpgradeScenario::Current {
                        assert_eq!(saved.revision.value(), 3);
                        assert_eq!(saved.settings.max_caller_pending, 9);
                    } else {
                        assert_eq!(saved.revision.value(), 0);
                        assert_eq!(saved.settings, registry::CommandResourceSettings::default());
                    }
                    session.owner.shutdown().await.unwrap();
                }
                Err(failure) => {
                    assert!(!scenario.ready(), "unexpected refusal: {:?}", failure.error);
                    let kind = crate::upgrade::RefusalKind::from_error(&failure.error)
                        .unwrap_or_else(|| {
                            panic!("unrecognized refusal for {scenario:?}: {:?}", failure.error)
                        });
                    assert!(
                        kind.matches_scenario(scenario),
                        "wrong refusal for {scenario:?}: {:?}",
                        failure.error
                    );
                    assert!(matches!(
                        registry::LocationLease::acquire_detailed(&parent.root()),
                        Err(registry::LocationAcquireError::Contended)
                    ));
                    failure.cleanup.wait().await.unwrap();
                    assert!(matches!(
                        registry::LocationLease::acquire_detailed(&parent.root()),
                        Err(registry::LocationAcquireError::Contended)
                    ));
                }
            }
        });
        assert_eq!(
            upgrade_data::logical(&path, true).unwrap(),
            baseline,
            "{scenario:?}"
        );
        let backup = parent
            .parent
            .join("registry-upgrade-backups/attempt-1/registry.sqlite");
        if scenario == UpgradeScenario::Upgrade {
            assert_eq!(upgrade_data::logical(&backup, true).unwrap(), baseline);
        }
        if scenario == UpgradeScenario::Unknown {
            assert!(!parent.parent.join("registry-upgrade-backups").exists());
        }
        if scenario == UpgradeScenario::Occupied {
            assert_eq!(
                fs::read(
                    parent
                        .parent
                        .join("registry-upgrade-backups/attempt-1/occupied-evidence")
                )
                .unwrap(),
                b"retained obstruction; never overwrite"
            );
        }
        drop(selected);
        assert!(registry::LocationLease::acquire(&parent.root()).is_ok());
    }
}

#[test]
fn malformed_known_schema3_is_not_an_unsupported_version_or_ready_service() {
    let (_dir, parent) = fixture(UpgradeScenario::Upgrade);
    let path = upgrade_data::database(&parent.root()).unwrap();
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch("UPDATE registry_metadata SET schema_version=3")
        .unwrap();
    connection.close().unwrap();
    let baseline = upgrade_data::logical(&path, false).unwrap();
    let policy = registry::UpgradeBackupPolicy::new(
        parent.parent.join("registry-upgrade-backups"),
        2,
        8 * 1024 * 1024,
        16 * 1024 * 1024,
    )
    .unwrap();
    let mut selected = registry::SelectedRegistry::begin_with_upgrade(
        &parent.root(),
        policy,
        campaign::registry_limits(),
        registry::RegistryCapacity::with_observers(16, 8, 16).unwrap(),
    )
    .unwrap_or_else(|_| panic!("seed selection failed"));
    run(async {
        let failure = match selected.opening.complete().await {
            Ok(session) => {
                session.owner.shutdown().await.unwrap();
                panic!("schema-1 shape labeled schema 3 must not become ready");
            }
            Err(failure) => failure,
        };
        assert!(matches!(
            failure.error,
            registry::RegistryError::RecoveryRequired(_)
        ));
        assert_eq!(
            crate::upgrade::RefusalKind::from_error(&failure.error),
            None
        );
        failure.cleanup.wait().await.unwrap();
    });
    assert_eq!(upgrade_data::logical(&path, false).unwrap(), baseline);
    assert!(!parent.parent.join("registry-upgrade-backups").exists());
}

#[test]
fn upgrade_cli_is_exact_exclusive_and_rejects_unknown_or_repeated_arguments() {
    let (_dir, parent) = fixture(UpgradeScenario::Upgrade);
    let base = vec![
        "--parent".into(),
        parent.parent.to_str().unwrap().into(),
        "--run-id".into(),
        parent.run_id.clone(),
    ];
    for name in [
        "upgrade",
        "current",
        "unknown",
        "occupied",
        "count-full",
        "bytes-full",
    ] {
        let mut args = base.clone();
        args.extend(["--upgrade-scenario".into(), name.into()]);
        assert_eq!(
            OwnedParent::parse_arguments(args)
                .unwrap()
                .upgrade_scenario
                .unwrap()
                .name(),
            name
        );
    }
    for extras in [
        vec!["--upgrade-scenario", "bogus"],
        vec!["--upgrade-scenario"],
        vec![
            "--upgrade-scenario",
            "upgrade",
            "--upgrade-scenario",
            "current",
        ],
        vec!["--upgrade-scenario", "upgrade", "--inspect-ownership"],
        vec!["--upgrade-scenario", "upgrade", "--resource-denial-policy"],
        vec![
            "--upgrade-scenario",
            "upgrade",
            "--shutdown-scenario",
            "slow",
        ],
        vec!["--unknown"],
    ] {
        let mut args = base.clone();
        args.extend(extras.into_iter().map(str::to_owned));
        assert!(OwnedParent::parse_arguments(args).is_err());
    }
}
