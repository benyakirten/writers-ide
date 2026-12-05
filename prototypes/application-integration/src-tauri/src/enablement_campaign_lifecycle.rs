//! Sequential native service ownership for the isolated packaged campaign.
use super::*;
use crate::{enablement_router::EnablementRouter, plugin_registry};
use serde_json::Value;
use std::time::{Duration, Instant};
use tauri::Manager;

pub(super) struct Round {
    pub host: Arc<Host>,
    pub broker: Arc<EnablementBroker>,
    owners: Option<Owners>,
    drained: Option<Value>,
}
struct Owners {
    settings: SettingsOwner,
    session: plugin_registry::RegistrySession,
    location: plugin_registry::LocationLease,
    scheduler: std::thread::JoinHandle<()>,
}
pub(super) struct OpenFailure {
    pub error: String,
    pub cleanup: bool,
}
impl Round {
    pub(super) async fn open(parent: &OwnedParent) -> Result<Self, OpenFailure> {
        let (location, session) = campaign::opening(parent).await.map_err(|e| OpenFailure {
            error: e.code.into(),
            cleanup: e.cleanup_complete,
        })?;
        let authority = SettingsWriteAuthority::new();
        let executor = session.handle.clone();
        let settings = match SettingsOwner::start_guarded(
            session.handle.clone(),
            16,
            16,
            authority.clone(),
            Arc::new(move |revision, settings| {
                let registry = executor.clone();
                Box::pin(async move {
                    registry
                        .set_command_resource_settings(revision, settings)
                        .await
                })
            }),
        )
        .await
        {
            Ok(settings) => settings,
            Err(error) => {
                let cleanup = session.owner.shutdown().await.is_ok();
                drop(location);
                return Err(OpenFailure {
                    error: error.to_string(),
                    cleanup,
                });
            }
        };
        let host = Host::new(settings.operations(), settings.association());
        let started = if parent.enablement_scenario
            == Some(crate::owned::EnablementScenario::Faults)
        {
            EnablementBroker::start_faults(session.handle.clone(), host.clone(), authority).await
        } else {
            EnablementBroker::start(session.handle.clone(), host.clone(), authority).await
        };
        let broker = match started {
            Ok(broker) => broker,
            Err(error) => {
                settings.shutdown().await;
                let cleanup = session.owner.shutdown().await.is_ok();
                drop(location);
                return Err(OpenFailure {
                    error: error.to_string(),
                    cleanup,
                });
            }
        };
        let scheduler = host.scheduler();
        Ok(Self {
            host,
            broker,
            owners: Some(Owners {
                settings,
                session,
                location,
                scheduler,
            }),
            drained: None,
        })
    }
    pub(super) fn create_windows(
        &self,
        app: &tauri::AppHandle,
        scenario: &str,
        hold: bool,
    ) -> Result<(), String> {
        for (label, role) in DOCUMENTS {
            windows::create(
                app,
                &self.host,
                &self.broker,
                label,
                role,
                scenario,
                hold && label == "workspace-b",
            )?;
        }
        Ok(())
    }
    pub(super) async fn ready(&self, hold: bool) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let ready = {
                let state = self.host.lock();
                DOCUMENTS
                    .iter()
                    .filter(|(label, _)| !hold || *label != "workspace-b")
                    .all(|(label, _)| {
                        state
                            .reports
                            .get(*label)
                            .is_some_and(|cases| !cases.is_empty() && cases.iter().all(|c| c.ok))
                    })
            };
            if ready {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err("document establishment did not complete".into());
            }
            campaign::pause(50).await;
        }
    }
    pub(super) async fn drain(&mut self) -> Value {
        if let Some(facts) = &self.drained {
            return facts.clone();
        }
        let owners = self
            .owners
            .take()
            .expect("round owns its drain exactly once");
        eprintln!("enablement cleanup: broker drain starting");
        self.broker.stop_admission();
        self.broker.shutdown().await;
        eprintln!("enablement cleanup: broker drained");
        let broker_drained = self.broker.cleanup_succeeded();
        self.host.stop_admission();
        self.host.drain_attachments().await;
        eprintln!("enablement cleanup: attachments drained; scheduler join starting");
        let joined = campaign::join_scheduler(owners.scheduler).await;
        eprintln!("enablement cleanup: scheduler joined; settings drain starting");
        campaign::drain_settings(&self.host, owners.settings).await;
        eprintln!("enablement cleanup: settings drained; registry shutdown starting");
        let registry_result = owners.session.owner.shutdown().await;
        eprintln!("enablement cleanup: registry shutdown returned");
        let registry_error = registry_result
            .as_ref()
            .err()
            .map(|error| error.to_string());
        let closed = registry_result.is_ok();
        drop(owners.location);
        let facts = json!({"brokerDrained":broker_drained,"settingsDrained":true,"attachmentSchedulerJoined":joined,"registryClosed":closed,"registryError":registry_error,"locationOwnerDropped":true,"ok":broker_drained && joined && closed});
        self.drained = Some(facts.clone());
        facts
    }
    pub(super) fn identities(&self, app: &tauri::AppHandle) -> Value {
        app.state::<Arc<windows::Terminations>>().identities()
    }
    pub(super) async fn destroy_windows(
        &self,
        app: &tauri::AppHandle,
        identities: &Value,
    ) -> Result<Value, String> {
        for (label, _) in DOCUMENTS {
            if let Some(window) = app.get_webview_window(label) {
                window.destroy().map_err(|e| e.to_string())?;
            }
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let terminations = app.state::<Arc<windows::Terminations>>();
            let labels = DOCUMENTS.map(|(label, _)| label);
            let all_absent = labels.iter().all(|label| {
                app.get_webview_window(label).is_none()
                    && !self.host.lock().windows.contains_key(*label)
            });
            let confirmed = all_absent && terminations.all_confirmed(identities, &labels);
            if confirmed {
                return Ok(json!({"nativeDestroyed":true,"documents":identities}));
            }
            if Instant::now() >= deadline {
                return Err(
                    "native WebView destruction was not confirmed; replacement refused".into(),
                );
            }
            campaign::pause(20).await;
        }
    }
}
const DOCUMENTS: [(&str, Role); 4] = [
    ("manager", Role::Manager),
    ("workspace-a", Role::Workspace),
    ("workspace-b", Role::Workspace),
    ("probe", Role::Probe),
];

/// The route remains on the retired service until every old owner is drained and
/// every native Destroyed callback is observed. No automatic recovery is installed.
pub(super) async fn replace(
    app: &tauri::AppHandle,
    parent: &OwnedParent,
    round: &mut Round,
    cleanup: &mut bool,
    proof: &mut Value,
) -> Result<(), String> {
    let old_documents = round.identities(app);
    proof["oldDocuments"] = old_documents.clone();
    let drain = round.drain().await;
    *cleanup &= drain["ok"] == true;
    proof["drain"] = drain.clone();
    let broker_router = app.state::<Arc<EnablementRouter>>();
    // Keep the authorization scoped across destruction and fresh establishment.
    // Every error return drops it without clearing an explicit stopping decision.
    let _controlled_replacement = broker_router
        .begin_controlled_replacement(&round.broker)
        .map_err(|error| error.to_string())?;
    let destroyed = match round.destroy_windows(app, &old_documents).await {
        Ok(destroyed) => destroyed,
        Err(error) => {
            *cleanup = false;
            return Err(error);
        }
    };
    proof["destruction"] = destroyed;
    if !*cleanup {
        return Err(format!("retired service cleanup failed: {drain}"));
    }
    let mut fresh = match Round::open(parent).await {
        Ok(fresh) => fresh,
        Err(error) => {
            *cleanup &= error.cleanup;
            return Err(error.error);
        }
    };
    let host_router = app.state::<Arc<HostRouter>>();
    let installed = host_router
        .replace(&round.host, fresh.host.clone())
        .and_then(|()| broker_router.replace(&round.broker, fresh.broker.clone()));
    if let Err(error) = installed {
        let failed_drain = fresh.drain().await;
        *cleanup &= failed_drain["ok"] == true;
        proof["failedFreshDrain"] = failed_drain.clone();
        return Err(format!(
            "replacement route installation failed: {error}; cleanup: {failed_drain}"
        ));
    }
    // Transfer ownership before creating documents: a partial creation/ready failure
    // must still drain the newly installed service in the final cleanup path.
    *round = fresh;
    let created = round.create_windows(app, "faults", false);
    proof["freshDocuments"] = round.identities(app);
    created?;
    round.ready(false).await?;
    proof["freshObservations"] = json!(observe(round));
    Ok(())
}
