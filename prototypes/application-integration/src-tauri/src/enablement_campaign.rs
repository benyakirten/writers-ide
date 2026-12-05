//! Isolated enablement composition. No production startup or publication entry point.
use crate::{
    campaign, commands,
    enablement_broker::EnablementBroker,
    enablement_catalog,
    enablement_router::EnablementRouter,
    enablement_wire,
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
use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

#[path = "enablement_campaign_driver.rs"]
mod driver;
#[path = "enablement_campaign_lifecycle.rs"]
mod lifecycle;
#[path = "enablement_campaign_mailbox.rs"]
mod mailbox;
#[path = "enablement_campaign_replacement.rs"]
mod replacement;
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
    let faults = scenario == crate::owned::EnablementScenario::Faults;
    let round = match tauri::async_runtime::block_on(lifecycle::Round::open(&parent)) {
        Ok(round) => round,
        Err(error) => {
            record(
                &parent,
                json!({"campaign":"enablement","scenario":scenario.name(),"runId":parent.run_id,"ok":false,"cleanupComplete":error.cleanup,"error":error.error}),
            );
            return;
        }
    };
    let host_router = HostRouter::new(round.host.clone());
    let broker_router = EnablementRouter::new(round.broker.clone());
    let exit_router = broker_router.clone();
    let owners = Arc::new(Mutex::new(Some(round)));
    let setup_owners = owners.clone();
    let setup_parent = parent.clone();
    let mailbox = Arc::new(mailbox::Mailbox::default());
    // Failed cleanup remains incomplete and cannot authorize normal termination.
    let finished = Arc::new(AtomicBool::new(false));
    let setup_finished = finished.clone();
    let app = tauri::Builder::default()
        .manage(host_router)
        .manage(broker_router)
        .manage(mailbox.clone())
        .manage(Arc::new(windows::Terminations::default()))
        .on_window_event(windows::on_window_event)
        // Deliberately omit settings_save: resource writes use broker ResourceSave permits.
        .invoke_handler(tauri::generate_handler![
            commands::session_handshake, commands::bootstrap_status, commands::fixture_report,
            commands::settings_read, commands::settings_attach, commands::settings_attachment_read,
            commands::settings_ack, commands::settings_renew, commands::settings_detach,
            crate::enablement_commands::enablement_control,
            mailbox::enablement_campaign_report
        ])
        .setup(move |app| {
            {
                let owner = setup_owners.lock().unwrap_or_else(|e| e.into_inner());
                owner.as_ref().expect("single enablement owner").create_windows(app.handle(), scenario.name(), faults)?;
            }
            let handle = app.handle().clone();
            let mut round = setup_owners.lock().unwrap_or_else(|e| e.into_inner()).take().expect("single enablement owner");
            tauri::async_runtime::spawn(async move {
                let mut cleanup = true;

                let mut evidence = match round.ready(faults).await {
                    Ok(()) => driver::run(&handle, &round.host, &round.broker, &mailbox, faults).await,
                    Err(error) => {
                        let mut evidence = driver::Evidence::new();
                        evidence.errors.push(error);
                        evidence
                    }
                };
                eprintln!("enablement campaign: driver returned");
                let observations = observe(&round);
                if faults && evidence.errors.is_empty() {
                    replacement::run(&handle, &setup_parent, &mut round, &mailbox, &mut cleanup, &mut evidence).await;
                }
                let drain = round.drain().await;
                cleanup &= drain["ok"] == true;
                if let Some(expected) = evidence.persistence.take() {
                    // A fresh read establishes current durable facts, never a historical
                    // resolution of an uncertain operation from a retired service.
                    eprintln!("enablement persistence: registry reopen starting");
                    let reopened = match campaign::opening(&setup_parent).await {
                        Ok((lease, fresh)) => {
                            eprintln!("enablement persistence: registry reopened; capture starting");
                            let captured = enablement_catalog::capture(&fresh.handle).await;
                            eprintln!("enablement persistence: capture returned; registry shutdown starting");
                            let closed = fresh.owner.shutdown().await.is_ok();
                            eprintln!("enablement persistence: registry shutdown returned");
                            cleanup &= closed;
                            drop(lease);
                            match captured {
                                Ok(catalog) => Some((catalog.planning, closed)),
                                Err(error) => { evidence.errors.push(error); None }
                            }
                        }
                        Err(error) => { cleanup &= error.cleanup_complete; evidence.errors.push(error.code.into()); None }
                    };
                    if let Some((planning, closed)) = reopened {
                        let passed = closed && planning["retryPolicy"] == expected["retryPolicy"]
                            && planning["applications"] == expected["applications"]
                            && planning["overrides"] == expected["overrides"]
                            && planning["source"]["revision"] == expected["revision"];
                        if let Err(error) = evidence.check("controlled-reopen-persistence", json!({"before":expected,"reopened":planning,"freshRegistryDrained":closed}), passed) {
                            evidence.errors.push(error);
                        }
                    }
                }
                if let Err(error) = evidence.check("awaited-broker-settings-registry-cleanup", json!({"brokerDrained":drain["brokerDrained"],"settingsDrained":drain["settingsDrained"],"attachmentSchedulerJoined":drain["attachmentSchedulerJoined"],"registryClosed":drain["registryClosed"],"registryError":drain["registryError"],"allRoundsClean":cleanup}), cleanup) {
                    evidence.errors.push(error);
                }
                let count = if faults { 18 } else { 13 };
                let complete = evidence.errors.is_empty() && evidence.stages.len() == count && evidence.stages.iter().all(|stage| stage["ok"] == true);
                record(&setup_parent, json!({"version":1,"campaign":"enablement","scenario":scenario.name(),"runId":setup_parent.run_id,"ok":complete && cleanup,"cleanupComplete":cleanup,"catalogId":enablement_catalog::TRUSTED_CATALOG_ID,"trustedStaticCallbacks":true,"verifiedExecutableDelivery":false,"observations":observations,"stages":evidence.stages,"errors":evidence.errors,"error":if complete {None}else{Some("required-campaign-evidence-incomplete")}}));
                setup_finished.store(cleanup, Ordering::Release);
                handle.exit(if complete && cleanup { 0 } else { 1 });
            });
            Ok(())
        })
        .build(campaign::context());
    match app {
        Ok(app) => app.run(move |app, event| {
            if let RunEvent::ExitRequested { api, code, .. } = event {
                if !finished.load(Ordering::Acquire) {
                    api.prevent_exit();
                    let windowless = app.webview_windows().is_empty();
                    exit_router.stop_for_exit(code, windowless);
                }
            }
        }),
        Err(error) => {
            let retained = owners.lock().unwrap_or_else(|e| e.into_inner()).take();
            let cleanup = if let Some(mut round) = retained {
                tauri::async_runtime::block_on(round.drain())["ok"] == true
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
fn observe(round: &lifecycle::Round) -> Vec<serde_json::Value> {
    let state = round.host.lock();
    state
        .reports
        .iter()
        .map(|(label, cases)| json!({"document":label,"cases":cases}))
        .collect()
}
