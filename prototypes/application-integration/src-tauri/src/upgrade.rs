//! Fixture-only bounded upgrades. No publication, recovery UI or native commands.
use crate::{
    campaign, commands,
    owned::{OwnedParent, UpgradeScenario},
    plugin_registry as registry,
    policy::{Host, Role},
    resources::Resources,
    upgrade_data,
};
use registry::command_resource_settings::SettingsOwner;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use tauri::{Manager, RunEvent};

fn capacity() -> registry::RegistryCapacity {
    registry::RegistryCapacity::with_observers(16, 8, 16).unwrap()
}
fn policy(parent: &OwnedParent) -> registry::UpgradeBackupPolicy {
    registry::UpgradeBackupPolicy::new(
        parent.parent.join("registry-upgrade-backups"),
        2,
        8 * 1024 * 1024,
        16 * 1024 * 1024,
    )
    .unwrap()
}
fn version(path: &Path) -> Result<i64, String> {
    rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|c| {
            c.query_row("SELECT schema_version FROM registry_metadata", [], |r| {
                r.get(0)
            })
        })
        .map_err(|e| e.to_string())
}
fn evidence(parent: &OwnedParent) -> Result<BTreeMap<String, (u64, String)>, String> {
    let dir = parent.parent.join("registry-upgrade-backups");
    let mut result = BTreeMap::new();
    if !dir.exists() {
        return Ok(result);
    }
    for attempt in fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let attempt = attempt.map_err(|e| e.to_string())?;
        let name = attempt.file_name().to_string_lossy().into_owned();
        if result.len() > 12 || !attempt.file_type().map_err(|e| e.to_string())?.is_dir() {
            return Err("unsafe evidence directory".into());
        }
        result.insert(name.clone(), (0, "directory".into()));
        for file in fs::read_dir(attempt.path()).map_err(|e| e.to_string())? {
            let file = file.map_err(|e| e.to_string())?;
            let metadata = fs::symlink_metadata(file.path()).map_err(|e| e.to_string())?;
            if !metadata.is_file() || metadata.len() > 8 * 1024 * 1024 || result.len() > 12 {
                return Err("unbounded evidence".into());
            }
            let mut digest = Sha256::new();
            let mut reader = fs::File::open(file.path()).map_err(|e| e.to_string())?;
            let mut buffer = [0; 65536];
            loop {
                let n = reader.read(&mut buffer).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                digest.update(&buffer[..n]);
            }
            result.insert(
                format!("{name}/{}", file.file_name().to_string_lossy()),
                (metadata.len(), format!("{:x}", digest.finalize())),
            );
        }
    }
    Ok(result)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum RefusalKind {
    UnsupportedSchema,
    OccupiedEvidence,
    EvidenceCapacity,
}
impl RefusalKind {
    pub(crate) fn from_error(error: &registry::RegistryError) -> Option<Self> {
        // The core has typed categories but no backup-specific error variants.
        // Match exact inner messages, never Display text or broad substrings.
        match error {
            registry::RegistryError::RecoveryRequired(message)
                if message == "unsupported registry schema version 3" =>
            {
                Some(Self::UnsupportedSchema)
            }
            registry::RegistryError::LimitExceeded(message)
                if message == "upgrade backup refused: unknown attempt output" =>
            {
                Some(Self::OccupiedEvidence)
            }
            registry::RegistryError::LimitExceeded(message)
                if message
                    == "upgrade backup refused: backup evidence reservation does not fit" =>
            {
                Some(Self::EvidenceCapacity)
            }
            _ => None,
        }
    }
    pub(crate) fn matches_scenario(self, scenario: UpgradeScenario) -> bool {
        matches!(
            (self, scenario),
            (Self::UnsupportedSchema, UpgradeScenario::Unknown)
                | (Self::OccupiedEvidence, UpgradeScenario::Occupied)
                | (
                    Self::EvidenceCapacity,
                    UpgradeScenario::CountFull | UpgradeScenario::BytesFull
                )
        )
    }
}
struct Evidence {
    path: PathBuf,
    baseline: String,
    retained: BTreeMap<String, (u64, String)>,
    before_version: i64,
    stages: Vec<Value>,
    settings: Value,
    refusal_kind: Option<RefusalKind>,
}
impl Evidence {
    fn stage(&mut self, name: &str, ok: bool) {
        self.stages.push(json!({"name":name,"ok":ok}));
    }
    fn finish(
        mut self,
        parent: &OwnedParent,
        ready: bool,
        cleanup: bool,
        error: Option<String>,
    ) -> bool {
        let scenario = parent.upgrade_scenario.unwrap();
        if !ready {
            self.stage(
                "upgrade-expected-refusal",
                self.refusal_kind
                    .is_some_and(|kind| kind.matches_scenario(scenario)),
            );
        }
        let after = upgrade_data::logical(&self.path, true);
        self.stage(
            "upgrade-common-records-preserved",
            after
                .as_ref()
                .is_ok_and(|v| upgrade_data::logical_sha256(v) == self.baseline),
        );
        let after_version = version(&self.path).ok();
        self.stage(
            "upgrade-schema-version",
            after_version == Some(if ready { 2 } else { self.before_version }),
        );
        let inventory = evidence(parent);
        let retained = inventory
            .as_ref()
            .is_ok_and(|v| self.retained.iter().all(|(k, x)| v.get(k) == Some(x)));
        self.stage("upgrade-retained-evidence-preserved", retained);
        let count = inventory
            .as_ref()
            .map(|v| v.keys().filter(|k| !k.contains('/')).count())
            .unwrap_or(usize::MAX);
        let bytes = inventory
            .as_ref()
            .map(|v| v.values().map(|v| v.0).sum::<u64>())
            .unwrap_or(u64::MAX);
        self.stage(
            "upgrade-backup-bounds",
            count <= 2 && bytes <= 16 * 1024 * 1024,
        );
        let backup = parent
            .parent
            .join("registry-upgrade-backups/attempt-1/registry.sqlite");
        let backup_ok = if scenario == UpgradeScenario::Upgrade && ready {
            version(&backup) == Ok(1)
                && upgrade_data::logical(&backup, true)
                    .is_ok_and(|v| upgrade_data::logical_sha256(&v) == self.baseline)
        } else {
            inventory.as_ref().is_ok_and(|v| v == &self.retained)
        };
        self.stage("upgrade-backup-evidence", backup_ok);
        self.stage("upgrade-awaited-cleanup", cleanup);
        let checks = self.stages.iter().all(|s| s["ok"] == true);
        let ok = ready && cleanup && checks;
        let report = json!({"version":1,"runId":parent.run_id,"upgradeScenario":scenario.name(),"startupOutcome":if ready {"ready"} else {"refused"},"cleanupComplete":cleanup,"ok":ok,"nativeStages":self.stages,"fixture":{"nativeSourceSha256":env!("FIXTURE_NATIVE_SHA256"),"frontendDistSha256":env!("FIXTURE_FRONTEND_SHA256"),"publicationAttempted":false},"upgrade":{"sourceSchemaBefore":self.before_version,"sourceSchemaAfter":after_version,"backupCount":count,"backupBytes":bytes,"maxBackupCount":2,"maxDatabaseBytes":8*1024*1024,"maxEvidenceBytes":16*1024*1024,"auxiliaryReservationBytes":512*1024,"commonRecordsPreserved":after.is_ok_and(|v|upgrade_data::logical_sha256(&v)==self.baseline),"retainedEvidencePreserved":retained,"backupValidated":backup_ok,"settings":self.settings,"refusalReason":error,"refusalKind":self.refusal_kind,"occupiedCase":"unknown retained output obstructs policy inventory; no overwrite or race hook"}});
        record(parent, &report) && ok
    }
}
fn startup_failure(parent: &OwnedParent, error: String, cleanup: bool) {
    record(
        parent,
        &json!({"version":1,"runId":parent.run_id,"upgradeScenario":parent.upgrade_scenario.unwrap().name(),"startupOutcome":"refused","cleanupComplete":cleanup,"ok":false,"error":error,"nativeStages":[{"name":"upgrade-startup-preconditions","ok":false},{"name":"upgrade-expected-refusal","ok":false}],"fixture":{"nativeSourceSha256":env!("FIXTURE_NATIVE_SHA256"),"frontendDistSha256":env!("FIXTURE_FRONTEND_SHA256"),"publicationAttempted":false},"upgrade":{"refusalReason":error,"refusalKind":null}}),
    );
}
fn record(parent: &OwnedParent, report: &Value) -> bool {
    let written = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(parent.parent.join("native-result.json"))
        .and_then(|mut f| {
            f.write_all(report.to_string().as_bytes())?;
            f.sync_all()
        })
        .is_ok();
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "APPLICATION_INTEGRATION_RESULT {report}");
    let _ = out.flush();
    written
}

pub fn run(parent: OwnedParent) {
    let prepared = (|| -> Result<Evidence, String> {
        // The seed records its closed input while it still owns the location.
        // Do not inspect registry storage before shared startup acquires ownership.
        let file = parent.parent.join("upgrade-baseline.json");
        let metadata = fs::symlink_metadata(&file).map_err(|e| e.to_string())?;
        if !metadata.is_file() || metadata.is_symlink() || metadata.len() > 1024 {
            return Err("invalid seed baseline".into());
        }
        let baseline: upgrade_data::Baseline =
            serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        if !crate::owned::marker(&baseline.generation) || baseline.common_records_sha256.len() != 64
        {
            return Err("invalid baseline identity".into());
        }
        Ok(Evidence {
            baseline: baseline.common_records_sha256,
            before_version: baseline.schema_version,
            path: parent
                .root()
                .join(baseline.generation)
                .join("registry.sqlite"),
            retained: evidence(&parent)?,
            stages: vec![],
            settings: Value::Null,
            refusal_kind: None,
        })
    })();
    let mut proof = match prepared {
        Ok(v) => v,
        Err(error) => {
            startup_failure(&parent, error, true);
            std::process::exit(1);
        }
    };
    let root = parent.root();
    let backup = policy(&parent);
    let opening = tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(move || {
        registry::SelectedRegistry::begin_with_upgrade(
            &root,
            backup,
            campaign::registry_limits(),
            capacity(),
        )
    }));
    let (location, mut opening) = match opening {
        Ok(Ok(selected)) => (selected.location, selected.opening),
        Ok(Err(registry::BootstrapFailure::Opening { location, failure })) => {
            proof.refusal_kind = RefusalKind::from_error(&failure.error);
            let clean = tauri::async_runtime::block_on(failure.cleanup.wait()).is_ok();
            proof.finish(&parent, false, clean, Some(failure.error.to_string()));
            drop(location);
            std::process::exit(1);
        }
        Ok(Err(registry::BootstrapFailure::RecoveryRequired { location, error })) => {
            startup_failure(&parent, error.to_string(), true);
            drop(location);
            std::process::exit(1);
        }
        Ok(Err(registry::BootstrapFailure::InitializationBlocked { location })) => {
            startup_failure(&parent, "InitializationBlocked".into(), true);
            drop(location);
            std::process::exit(1);
        }
        Ok(Err(registry::BootstrapFailure::OwnershipUnavailable(_))) => {
            startup_failure(&parent, "OwnershipUnavailable".into(), true);
            std::process::exit(1);
        }
        Err(_) => {
            startup_failure(&parent, "bootstrap task failed".into(), false);
            std::process::exit(1);
        }
    };
    let result = tauri::async_runtime::block_on(opening.complete());
    let session = match result {
        Ok(session) => session,
        Err(failure) => {
            proof.refusal_kind = RefusalKind::from_error(&failure.error);
            proof.stage("upgrade-no-ready-service-on-refusal", true);
            proof.stage(
                "upgrade-ownership-retained-through-cleanup",
                matches!(
                    registry::LocationLease::acquire_detailed(&parent.root()),
                    Err(registry::LocationAcquireError::Contended)
                ),
            );
            let clean = tauri::async_runtime::block_on(failure.cleanup.wait()).is_ok();
            proof.stage(
                "upgrade-ownership-retained-after-cleanup",
                matches!(
                    registry::LocationLease::acquire_detailed(&parent.root()),
                    Err(registry::LocationAcquireError::Contended)
                ),
            );
            proof.finish(&parent, false, clean, Some(failure.error.to_string()));
            drop(location);
            std::process::exit(1);
        }
    };
    proof.stage(
        "upgrade-selected-owned-startup",
        parent.upgrade_scenario.unwrap().ready(),
    );
    let saved =
        match tauri::async_runtime::block_on(session.handle.read_command_resource_settings()) {
            Ok(saved) => saved,
            Err(error) => {
                let clean = tauri::async_runtime::block_on(session.owner.shutdown()).is_ok();
                proof.finish(&parent, false, clean, Some(error.to_string()));
                drop(location);
                std::process::exit(1);
            }
        };
    let current = parent.upgrade_scenario == Some(UpgradeScenario::Current);
    proof.stage(
        "upgrade-authoritative-settings",
        if current {
            saved.revision.value() == 3 && saved.settings.max_caller_pending == 9
        } else {
            saved.revision.value() == 0
                && saved.settings == registry::CommandResourceSettings::default()
        },
    );
    proof.settings = json!({"revision":saved.revision.value().to_string(),"limits":crate::wire::Limits::from(&saved.settings)});
    let settings = match tauri::async_runtime::block_on(SettingsOwner::start(
        session.handle.clone(),
        16,
        16,
    )) {
        Ok(v) => v,
        Err(e) => {
            let clean = tauri::async_runtime::block_on(session.owner.shutdown()).is_ok();
            drop(location);
            proof.finish(
                &parent,
                false,
                clean,
                Some(format!("settings startup: {e:?}")),
            );
            std::process::exit(1);
        }
    };
    let resources = match Resources::new(&parent.parent) {
        Ok(v) => Arc::new(v),
        Err(e) => {
            tauri::async_runtime::block_on(settings.shutdown());
            let clean = tauri::async_runtime::block_on(session.owner.shutdown()).is_ok();
            drop(location);
            proof.finish(&parent, false, clean, Some(e));
            std::process::exit(1);
        }
    };
    let host = Host::new(settings.operations(), settings.association());
    let router = crate::router::HostRouter::new(host.clone());
    let cleaned = Arc::new(AtomicBool::new(false));
    let scheduler = host.scheduler();
    let owners = Arc::new(std::sync::Mutex::new(Some((
        settings, session, location, scheduler, proof,
    ))));
    let setup_owners = owners.clone();
    let setup_host = host.clone();
    let setup_resources = resources.clone();
    let setup_cleaned = cleaned.clone();
    let setup_parent = parent.clone();
    let route = resources.clone();
    let app = tauri::Builder::default()
        .manage(router.clone())
        .register_uri_scheme_protocol("fixture-resource", move |context, request| {
            route.respond(context.webview_label(), &request)
        })
        .invoke_handler(tauri::generate_handler![
            commands::session_handshake,
            commands::bootstrap_status,
            commands::settings_read,
            commands::settings_save,
            commands::settings_result,
            commands::settings_application_status,
            commands::settings_attach,
            commands::settings_attachment_read,
            commands::settings_ack,
            commands::settings_renew,
            commands::settings_detach,
            commands::fixture_report
        ])
        .setup(move |app| {
            for (label, role) in [
                ("manager", Role::Manager),
                ("workspace-a", Role::Workspace),
                ("workspace-b", Role::Workspace),
                ("probe", Role::Probe),
            ] {
                crate::windows::create(
                    app.handle(),
                    &setup_host,
                    &setup_resources,
                    label,
                    role,
                    false,
                )?;
            }
            let app = app.handle().clone();
            let (settings, session, location, scheduler, mut proof) =
                setup_owners.lock().unwrap().take().unwrap();
            let host = setup_host.clone();
            let resources = setup_resources.clone();
            let parent = setup_parent.clone();
            let cleaned = setup_cleaned.clone();
            tauri::async_runtime::spawn(async move {
                let revision = saved.revision;
                let mut frontend_ready = false;
                for _ in 0..150 {
                    frontend_ready = {
                        let s = host.lock();
                        s.windows.get("manager").is_some_and(|w| w.handshaken)
                            && ["workspace-a", "workspace-b"].iter().all(|label| {
                                s.attachments.values().any(|a| {
                                    let state = a.lock();
                                    a.label == *label
                                        && state.applied == Some(revision)
                                        && !state.closed
                                })
                            })
                    };
                    if frontend_ready {
                        for label in ["workspace-a", "workspace-b"] {
                            if let Some(window) = app.get_webview_window(label) {
                                let _ = window.eval("document.getElementById('report')?.click()");
                            }
                        }
                        if let Some(window) = app.get_webview_window("manager") {
                            let _ = window.eval("Array.from(document.querySelectorAll('button')).find(b=>b.textContent==='Report observations')?.click()");
                        }
                        campaign::pause(100).await;
                        frontend_ready = {
                            let state = host.lock();
                            let reported = |label: &str, name: &str| state.reports.get(label).is_some_and(|cases| cases.iter().any(|case| case.name==name && case.ok));
                            reported("manager", "manager-saved-state-visible") && ["workspace-a", "workspace-b"].iter().all(|label| reported(label, "workspace-settings-ready") && reported(label, "workspace-real-host-active"))
                        };
                        if frontend_ready { break; }
                    }
                    campaign::pause(100).await;
                }
                proof.stage("upgrade-packaged-manager-workspaces-ready", frontend_ready);
                host.stop_admission();
                host.drain_attachments().await;
                let joined = campaign::join_scheduler(scheduler).await;
                campaign::drain_settings(&host, settings).await;
                let registry_clean = session.owner.shutdown().await.is_ok();
                drop(location);
                let mut clean = joined && registry_clean && resources.close_all();
                // Reopen through strict selection, not the evidence path helper.
                let reopened = campaign::opening(&parent).await;
                let mut reopened_location = None;
                                let reopened_ok = match reopened {
                    Ok((location, session)) => {
                        let same = session
                            .handle
                            .read_command_resource_settings()
                            .await
                            .is_ok_and(|v| v == saved);
                        clean &= session.owner.shutdown().await.is_ok();
                        reopened_location = Some(location);
                        same
                    }
                    Err(_) => false,
                };
                proof.stage("upgrade-clean-reopen-settings-preserved", reopened_ok);
                let ok = proof.finish(&parent, true, clean, None);
                drop(reopened_location);
                cleaned.store(true, Ordering::Release);
                app.exit(if ok { 0 } else { 1 });
            });
            Ok(())
        })
        .build(campaign::context());
    match app {
        Ok(app) => app.run(move |_, event| {
            if let RunEvent::ExitRequested { api, .. } = event {
                if !cleaned.load(Ordering::Acquire) {
                    api.prevent_exit();
                    router.stop_admission();
                }
            }
        }),
        Err(error) => {
            if let Some((settings, session, location, scheduler, proof)) =
                owners.lock().unwrap().take()
            {
                host.stop_admission();
                let clean = tauri::async_runtime::block_on(async {
                    host.drain_attachments().await;
                    let joined = campaign::join_scheduler(scheduler).await;
                    campaign::drain_settings(&host, settings).await;
                    let registry = session.owner.shutdown().await.is_ok();
                    joined && registry
                });
                proof.finish(&parent, false, clean, Some(error.to_string()));
                drop(location);
            }
            std::process::exit(1);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refusal_classification_requires_exact_typed_error_and_expected_scenario() {
        use registry::RegistryError;
        let cases = [
            (
                RegistryError::RecoveryRequired("unsupported registry schema version 3".into()),
                RefusalKind::UnsupportedSchema,
                "unsupported-schema",
            ),
            (
                RegistryError::LimitExceeded(
                    "upgrade backup refused: unknown attempt output".into(),
                ),
                RefusalKind::OccupiedEvidence,
                "occupied-evidence",
            ),
            (
                RegistryError::LimitExceeded(
                    "upgrade backup refused: backup evidence reservation does not fit".into(),
                ),
                RefusalKind::EvidenceCapacity,
                "evidence-capacity",
            ),
        ];
        for (error, expected, wire) in cases {
            assert_eq!(RefusalKind::from_error(&error), Some(expected));
            assert_eq!(serde_json::to_value(expected).unwrap(), wire);
            for scenario in [
                UpgradeScenario::Upgrade,
                UpgradeScenario::Current,
                UpgradeScenario::Unknown,
                UpgradeScenario::Occupied,
                UpgradeScenario::CountFull,
                UpgradeScenario::BytesFull,
            ] {
                let matches = match scenario {
                    UpgradeScenario::Unknown => expected == RefusalKind::UnsupportedSchema,
                    UpgradeScenario::Occupied => expected == RefusalKind::OccupiedEvidence,
                    UpgradeScenario::CountFull | UpgradeScenario::BytesFull => {
                        expected == RefusalKind::EvidenceCapacity
                    }
                    _ => false,
                };
                assert_eq!(expected.matches_scenario(scenario), matches);
            }
        }
        for error in [
            RegistryError::Unavailable("bounded upgrade backup is busy or locked".into()),
            RegistryError::LimitExceeded("busy".into()),
            RegistryError::Storage(Box::new(std::io::Error::other(
                "upgrade backup refused: unknown attempt output",
            ))),
            RegistryError::Unavailable(
                "upgrade backup refused: backup evidence reservation does not fit".into(),
            ),
            RegistryError::LimitExceeded("unsupported registry schema version 3".into()),
            RegistryError::RecoveryRequired("unsupported registry schema version 4".into()),
            RegistryError::RecoveryRequired(
                "unsupported registry schema version 3: unrelated failure".into(),
            ),
            RegistryError::LimitExceeded(
                "upgrade backup refused: unknown attempt output suffix".into(),
            ),
            RegistryError::LimitExceeded("upgrade backup refused: database byte limit".into()),
        ] {
            assert_eq!(RefusalKind::from_error(&error), None, "{error:?}");
        }
    }

    #[test]
    fn refusal_reports_fail_expected_stage_for_unrelated_error_or_scenario_mismatch() {
        use registry::RegistryError;
        for (error, expected_kind, expected_stage) in [
            (
                RegistryError::RecoveryRequired("unsupported registry schema version 3".into()),
                Some("unsupported-schema"),
                true,
            ),
            (
                RegistryError::LimitExceeded(
                    "upgrade backup refused: unknown attempt output".into(),
                ),
                Some("occupied-evidence"),
                false,
            ),
            (RegistryError::Unavailable("busy".into()), None, false),
            (
                RegistryError::Storage(Box::new(std::io::Error::other("disk failure"))),
                None,
                false,
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = fs::canonicalize(dir.path()).unwrap();
            let id = "d".repeat(32);
            fs::write(
                path.join(crate::owned::MARKER),
                json!({"schema":1,"runId":id}).to_string(),
            )
            .unwrap();
            let mut parent = OwnedParent::validate(path, id, false).unwrap();
            parent.upgrade_scenario = Some(UpgradeScenario::Unknown);
            crate::seed_modules::seed_input(&parent.root(), parent.upgrade_scenario).unwrap();
            let path = upgrade_data::database(&parent.root()).unwrap();
            let proof = Evidence {
                baseline: upgrade_data::logical_sha256(
                    &upgrade_data::logical(&path, true).unwrap(),
                ),
                path,
                retained: BTreeMap::new(),
                before_version: 3,
                stages: vec![],
                settings: Value::Null,
                refusal_kind: RefusalKind::from_error(&error),
            };
            assert!(!proof.finish(&parent, false, true, Some(error.to_string())));
            let report: Value = serde_json::from_slice(
                &fs::read(parent.parent.join("native-result.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(report["upgrade"]["refusalKind"], json!(expected_kind));
            assert_eq!(report["upgrade"]["refusalReason"], error.to_string());
            let stage = report["nativeStages"]
                .as_array()
                .unwrap()
                .iter()
                .find(|stage| stage["name"] == "upgrade-expected-refusal")
                .unwrap();
            assert_eq!(stage["ok"], expected_stage);
            assert_eq!(report["ok"], false);
        }
    }

    #[test]
    fn result_evidence_is_create_new_and_never_replaces_an_existing_report() {
        let dir = tempfile::tempdir().unwrap();
        let path = fs::canonicalize(dir.path()).unwrap();
        let id = "c".repeat(32);
        fs::write(
            path.join(crate::owned::MARKER),
            json!({"schema":1,"runId":id}).to_string(),
        )
        .unwrap();
        let parent = OwnedParent::validate(path, id, false).unwrap();
        let first =
            json!({"version":1,"ok":false,"startupOutcome":"refused","cleanupComplete":true});
        assert!(record(&parent, &first));
        assert!(!record(&parent, &json!({"ok":true})));
        assert_eq!(
            serde_json::from_slice::<Value>(
                &fs::read(parent.parent.join("native-result.json")).unwrap()
            )
            .unwrap(),
            first
        );
    }
}
