//! Isolated enablement composition. No production startup or publication entry point.
use crate::{
    campaign, commands,
    enablement_broker::EnablementBroker,
    enablement_catalog, enablement_wire,
    owned::OwnedParent,
    plugin_registry::command_resource_settings::{SettingsOwner, SettingsWriteAuthority},
    policy::{Host, Role},
    router::HostRouter,
};
use serde_json::json;
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::{RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

#[path = "enablement_campaign_driver.rs"]
mod driver;
#[path = "enablement_campaign_mailbox.rs"]
mod mailbox;
#[path = "enablement_campaign_windows.rs"]
mod windows;

/// Called only by the seed binary while its freshly initialized database is closed.
pub fn seed(path: &Path) -> Result<(), String> {
    enablement_catalog::seed(path, campaign::registry_limits())
}

fn record(parent: &OwnedParent, value: serde_json::Value) {
    let raw = enablement_wire::encode(&value, 1024 * 1024)
        .unwrap_or_else(|_| json!({"campaign":"enablement","scenario":parent.enablement_scenario.unwrap().name(),"runId":parent.run_id,"ok":false,"cleanupComplete":false,"error":"report-limit"}).to_string());
    if let Err(error) = std::fs::write(parent.parent.join("native-result.json"), &raw) {
        eprintln!("enablement report retention failed: {error}");
        return;
    }
    println!("APPLICATION_INTEGRATION_RESULT {raw}");
}

pub(crate) fn run(parent: OwnedParent) {
    let scenario = parent
        .enablement_scenario
        .expect("exclusive early dispatch");
    let (location, session) = match tauri::async_runtime::block_on(campaign::opening(&parent)) {
        Ok(value) => value,
        Err(error) => {
            record(
                &parent,
                json!({"campaign":"enablement","scenario":scenario.name(),"runId":parent.run_id,"ok":false,"cleanupComplete":error.cleanup_complete,"error":error.code}),
            );
            return;
        }
    };
    let authority = SettingsWriteAuthority::new();
    let executor_registry = session.handle.clone();
    let settings = match tauri::async_runtime::block_on(SettingsOwner::start_guarded(
        session.handle.clone(),
        16,
        16,
        authority.clone(),
        Arc::new(move |revision, settings| {
            let registry = executor_registry.clone();
            Box::pin(async move {
                registry
                    .set_command_resource_settings(revision, settings)
                    .await
            })
        }),
    )) {
        Ok(value) => value,
        Err(error) => {
            let cleaned = tauri::async_runtime::block_on(session.owner.shutdown()).is_ok();
            drop(location);
            record(
                &parent,
                json!({"campaign":"enablement","scenario":scenario.name(),"runId":parent.run_id,"ok":false,"cleanupComplete":cleaned,"error":error.to_string()}),
            );
            return;
        }
    };
    let host = Host::new(settings.operations(), settings.association());
    let broker = match tauri::async_runtime::block_on(async {
        if scenario == crate::owned::EnablementScenario::Faults {
            EnablementBroker::start_faults(session.handle.clone(), host.clone(), authority).await
        } else {
            EnablementBroker::start(session.handle.clone(), host.clone(), authority).await
        }
    }) {
        Ok(value) => value,
        Err(error) => {
            tauri::async_runtime::block_on(settings.shutdown());
            let cleaned = tauri::async_runtime::block_on(session.owner.shutdown()).is_ok();
            drop(location);
            record(
                &parent,
                json!({"campaign":"enablement","scenario":scenario.name(),"runId":parent.run_id,"ok":false,"cleanupComplete":cleaned,"error":error}),
            );
            return;
        }
    };
    let router = HostRouter::new(host.clone());
    let scheduler = host.scheduler();
    let owners = Arc::new(Mutex::new(Some((settings, session, location, scheduler))));
    let setup_owners = owners.clone();
    let setup_host = host.clone();
    let setup_broker = broker.clone();
    let setup_parent = parent.clone();
    let mailbox = Arc::new(mailbox::Mailbox::default());
    let cleaned = Arc::new(AtomicBool::new(false));
    let setup_cleaned = cleaned.clone();
    let app = tauri::Builder::default()
        .manage(router)
        .manage(broker.clone())
                .manage(mailbox.clone())
        // Deliberately omit settings_save: resource writes use broker ResourceSave permits.
        .invoke_handler(tauri::generate_handler![
            commands::session_handshake, commands::bootstrap_status, commands::fixture_report,
            commands::settings_read, commands::settings_attach, commands::settings_attachment_read,
            commands::settings_ack, commands::settings_renew, commands::settings_detach,
            crate::enablement_commands::enablement_control,
                        mailbox::enablement_campaign_report
        ])
        .setup(move |app| {
            for (label, role) in [("manager", Role::Manager), ("workspace-a", Role::Workspace), ("workspace-b", Role::Workspace), ("probe", Role::Probe)] {
                windows::create(app.handle(), &setup_host, &setup_broker, label, role, scenario.name(), scenario == crate::owned::EnablementScenario::Faults && label == "workspace-b")?;
            }
            let handle = app.handle().clone();
            let (settings, session, location, scheduler) = setup_owners.lock().unwrap_or_else(|e| e.into_inner()).take().expect("single enablement owner");
            tauri::async_runtime::spawn(async move {
                // Bounded establishment. This is not a substitute for required campaign stages.
                for _ in 0..200 {
                    let ready = {
                        let state = setup_host.lock();
                        let required: &[&str] = if scenario == crate::owned::EnablementScenario::Faults { &["manager", "workspace-a", "probe"] } else { &["manager", "workspace-a", "workspace-b", "probe"] };
                                                required.iter().all(|label| state.reports.contains_key(*label))
                    };
                    if ready { break; }
                    campaign::pause(100).await;
                }
                let mut evidence = driver::run(&handle, &setup_host, &setup_broker, &mailbox, scenario == crate::owned::EnablementScenario::Faults).await;
                setup_broker.stop_admission();
                setup_broker.shutdown().await;
                setup_host.stop_admission();
                setup_host.drain_attachments().await;
                let scheduler_joined = campaign::join_scheduler(scheduler).await;
                campaign::drain_settings(&setup_host, settings).await;
                let mut registry_closed = session.owner.shutdown().await.is_ok();
                drop(location);
                if let Some(expected) = evidence.persistence.take() {
                    let reopened = match campaign::opening(&setup_parent).await {
                        Ok((lease, fresh)) => {
                            let captured = enablement_catalog::capture(&fresh.handle).await;
                            let closed = fresh.owner.shutdown().await.is_ok();
                            registry_closed &= closed;
                            drop(lease);
                            match captured {
                                Ok(catalog) => Some((catalog.planning, closed)),
                                Err(error) => { evidence.errors.push(error); None }
                            }
                        }
                        Err(error) => { registry_closed &= error.cleanup_complete; evidence.errors.push(error.code.into()); None }
                    };
                    if let Some((planning, closed)) = reopened {
                        let passed = closed && planning["retryPolicy"] == expected["retryPolicy"]
                            && planning["applications"] == expected["applications"]
                            && planning["overrides"] == expected["overrides"]
                            && planning["source"]["revision"] == expected["revision"];
                        evidence.stages.push(json!({"name":"controlled-reopen-persistence","ok":passed,"evidence":{"before":expected,"reopened":planning,"freshRegistryDrained":closed}}));
                        if !passed { evidence.errors.push("reopened durable facts differ".into()); }
                    }
                }
                let stages = {
                    let state = setup_host.lock();
                    state.reports.iter().map(|(label, cases)| json!({"document":label,"cases":cases})).collect::<Vec<_>>()
                };
                let broker_drained = setup_broker.cleanup_succeeded();
                                let cleanup = broker_drained && scheduler_joined && registry_closed;
                evidence.stages.push(json!({"name":"awaited-broker-settings-registry-cleanup","ok":cleanup,"evidence":{"brokerDrained":broker_drained,"settingsDrained":true,"attachmentSchedulerJoined":scheduler_joined,"registryClosed":registry_closed}}));
                let complete = scenario == crate::owned::EnablementScenario::Normal && evidence.errors.is_empty() && evidence.stages.len() == 13 && evidence.stages.iter().all(|stage| stage["ok"] == true);
                record(&setup_parent, json!({"version":1,"campaign":"enablement","scenario":scenario.name(),"runId":setup_parent.run_id,"ok":complete && cleanup,"cleanupComplete":cleanup,"catalogId":enablement_catalog::TRUSTED_CATALOG_ID,"trustedStaticCallbacks":true,"verifiedExecutableDelivery":false,"observations":stages,"stages":evidence.stages,"errors":evidence.errors,"error":if complete {None}else{Some("required-campaign-evidence-incomplete")}}));
                setup_cleaned.store(cleanup, Ordering::Release);
                handle.exit(if cleanup { 0 } else { 1 });
            });
            Ok(())
        })
        .build(campaign::context());
    match app {
        Ok(app) => app.run(move |_, event| {
            if let RunEvent::ExitRequested { api, .. } = event {
                if !cleaned.load(Ordering::Acquire) {
                    api.prevent_exit();
                    broker.stop_admission();
                }
            }
        }),
        Err(error) => {
            let retained = owners.lock().unwrap_or_else(|e| e.into_inner()).take();
            let cleanup = if let Some((settings, session, location, scheduler)) = retained {
                tauri::async_runtime::block_on(async {
                    broker.shutdown().await;
                    host.stop_admission();
                    host.drain_attachments().await;
                    let joined = campaign::join_scheduler(scheduler).await;
                    campaign::drain_settings(&host, settings).await;
                    let closed = session.owner.shutdown().await.is_ok();
                    drop(location);
                    broker.cleanup_succeeded() && joined && closed
                })
            } else {
                false
            };
            record(
                &parent,
                json!({"campaign":"enablement","scenario":scenario.name(),"runId":parent.run_id,"ok":false,"cleanupComplete":cleanup,"error":error.to_string()}),
            );
        }
    }
}
