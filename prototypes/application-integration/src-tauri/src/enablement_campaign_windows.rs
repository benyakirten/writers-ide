use super::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Weak,
};
use tauri::Manager;

#[derive(Clone)]
struct Lifetime {
    session: String,
    host: Weak<Host>,
    broker: Weak<EnablementBroker>,
}
#[derive(Default)]
struct Lifetimes {
    registered: BTreeMap<String, Lifetime>,
    creating: BTreeMap<String, Lifetime>,
    destroyed: BTreeSet<String>,
}
#[derive(Default)]
pub(super) struct Terminations(Mutex<Lifetimes>);
impl Terminations {
    fn begin(&self, label: &str, lifetime: Lifetime) -> Result<(), String> {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.creating.contains_key(label)
            || state
                .registered
                .get(label)
                .is_some_and(|old| !state.destroyed.contains(&old.session))
        {
            return Err("native document destruction is required before label reuse".into());
        }
        state.creating.insert(label.into(), lifetime);
        Ok(())
    }
    fn cancel_uncreated(&self, label: &str) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .creating
            .remove(label);
    }
    fn created(&self, label: &str, session: &str) -> Result<(), String> {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !state
            .creating
            .get(label)
            .is_some_and(|pending| pending.session == session)
        {
            return Err("native document creation identity changed".into());
        }
        let lifetime = state
            .creating
            .remove(label)
            .expect("checked creation reservation");
        state.registered.insert(label.into(), lifetime);
        if state.destroyed.contains(session) {
            return Err("native document was destroyed during creation".into());
        }
        Ok(())
    }
    fn destroyed(&self, label: &str) {
        let lifetime = {
            let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
            state
                .creating
                .get(label)
                .or_else(|| state.registered.get(label))
                .cloned()
        };
        if let Some(lifetime) = lifetime {
            if let Some(host) = lifetime.host.upgrade() {
                host.revoke_lifetime(label, &lifetime.session);
            }
            if let Some(broker) = lifetime.broker.upgrade() {
                broker.terminated(label, &lifetime.session);
            }
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .destroyed
                .insert(lifetime.session);
        }
    }
    pub(super) fn confirmed(&self, session: &str) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .destroyed
            .contains(session)
    }
    pub(super) fn identities(&self) -> serde_json::Value {
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        json!(state
            .registered
            .iter()
            .map(|(label, lifetime)| json!({"document":label,"session":lifetime.session}))
            .collect::<Vec<_>>())
    }
    pub(super) fn all_confirmed(&self, identities: &serde_json::Value, labels: &[&str]) -> bool {
        let Some(rows) = identities.as_array() else {
            return false;
        };
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        rows.len() == labels.len()
            && labels.iter().all(|label| {
                !state.creating.contains_key(*label)
                    && state.registered.get(*label).is_some_and(|lifetime| {
                        state.destroyed.contains(&lifetime.session)
                            && rows
                                .iter()
                                .filter(|row| {
                                    row["document"] == *label && row["session"] == lifetime.session
                                })
                                .count()
                                == 1
                    })
            })
    }
}

/// Installed on the app builder before setup creates any native window. The
/// pending creation identity also covers destruction before build() returns.
pub(super) fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    if matches!(event, WindowEvent::Destroyed) {
        window
            .state::<Arc<Terminations>>()
            .destroyed(window.label());
    }
}

pub(super) fn create(
    app: &tauri::AppHandle,
    host: &Arc<Host>,
    broker: &Arc<EnablementBroker>,
    label: &'static str,
    role: Role,
    scenario: &str,
    hold_attachment: bool,
) -> Result<(), String> {
    let session = host
        .register(label, role)
        .map_err(|error| error.to_string())?;
    let terminations = app.state::<Arc<Terminations>>().inner().clone();
    if let Err(error) = terminations.begin(
        label,
        Lifetime {
            session: session.clone(),
            host: Arc::downgrade(host),
            broker: Arc::downgrade(broker),
        },
    ) {
        host.revoke_lifetime(label, &session);
        return Err(error);
    }
    // Probe has actual Host authority but never participates in runtime membership.
    if role != Role::Probe {
        if let Err(error) = broker.register(label) {
            terminations.cancel_uncreated(label);
            host.revoke_lifetime(label, &session);
            return Err(error.to_string());
        }
    }
    let nav_host = host.clone();
    let nav_session = session.clone();
    let script = format!("Object.defineProperty(globalThis, '__ENABLEMENT_FIXTURE__', {{value:Object.freeze({}), writable:false, configurable:false}});", json!({"scenario":scenario,"holdAttachment":hold_attachment}));
    let built = WebviewWindowBuilder::new(app, label, WebviewUrl::App(role.shell().into()))
        .title(format!("Native enablement: {label}"))
        .initialization_script(&script)
        .on_navigation(move |url| {
            let initial = nav_host
                .lock()
                .windows
                .get(label)
                .is_some_and(|window| window.session == nav_session && !window.handshaken);
            if !initial || !commands::fixed_url(url, role.shell()) {
                // Revocation is not proof that the native document terminated.
                nav_host.revoke_lifetime(label, &nav_session);
                return false;
            }
            true
        })
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .build();
    match built {
        Ok(_window) => terminations.created(label, &session),
        Err(error) => {
            // Keep the pending native identity fail-closed: a failed build does
            // not establish that no partial native document survived.
            host.revoke_lifetime(label, &session);
            broker.terminated(label, &session);
            Err(error.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lifetime(session: &str) -> Lifetime {
        Lifetime {
            session: session.into(),
            host: Weak::new(),
            broker: Weak::new(),
        }
    }
    fn register(tracker: &Terminations, label: &str, session: &str) {
        tracker.begin(label, lifetime(session)).unwrap();
        tracker.created(label, session).unwrap();
    }
    #[test]
    fn retained_registration_does_not_depend_on_live_authority() {
        let tracker = Terminations::default();
        // No Host exists: weak authority loss cannot remove the native identity.
        register(&tracker, "manager", "old");
        let identities = tracker.identities();
        assert_eq!(identities, json!([{"document":"manager","session":"old"}]));
        assert!(!tracker.all_confirmed(&identities, &["manager"]));
        tracker.destroyed("manager");
        assert_eq!(tracker.identities(), identities);
        assert!(tracker.all_confirmed(&identities, &["manager"]));
    }
    #[test]
    fn same_label_requires_confirmed_destruction_and_preserves_old_evidence() {
        let tracker = Terminations::default();
        register(&tracker, "manager", "old");
        let old = tracker.identities();
        assert!(tracker.begin("manager", lifetime("fresh")).is_err());
        assert_eq!(tracker.identities(), old);
        tracker.destroyed("manager");
        register(&tracker, "manager", "fresh");
        assert!(tracker.confirmed("old"));
        assert!(!tracker.confirmed("fresh"));
        assert!(!tracker.all_confirmed(&old, &["manager"]));
        assert_eq!(
            tracker.identities(),
            json!([{"document":"manager","session":"fresh"}])
        );
    }
    #[test]
    fn destruction_during_creation_is_not_missed_or_reported_ready() {
        let tracker = Terminations::default();
        tracker.begin("manager", lifetime("early")).unwrap();
        tracker.destroyed("manager");
        assert!(tracker.confirmed("early"));
        assert!(tracker.created("manager", "early").is_err());
        assert_eq!(
            tracker.identities(),
            json!([{"document":"manager","session":"early"}])
        );
        assert!(tracker.all_confirmed(&tracker.identities(), &["manager"]));
    }
    #[test]
    fn partial_creation_and_missing_labels_cannot_confirm_destruction() {
        let tracker = Terminations::default();
        register(&tracker, "manager", "old");
        tracker.destroyed("manager");
        assert!(!tracker.all_confirmed(&tracker.identities(), &["manager", "workspace-a"]));
        tracker.begin("manager", lifetime("pending")).unwrap();
        assert!(tracker.begin("manager", lifetime("other")).is_err());
        assert!(tracker.created("manager", "wrong").is_err());
        assert!(!tracker.all_confirmed(&tracker.identities(), &["manager"]));
        tracker.destroyed("manager");
        assert!(tracker.confirmed("pending"));
        assert!(!tracker.all_confirmed(&tracker.identities(), &["manager"]));
    }
    #[test]
    fn confirmation_requires_every_exact_registered_session() {
        let tracker = Terminations::default();
        register(&tracker, "manager", "manager-session");
        register(&tracker, "workspace-a", "workspace-session");
        let identities = tracker.identities();
        tracker.destroyed("manager");
        assert!(!tracker.all_confirmed(&identities, &["manager", "workspace-a"]));
        tracker.destroyed("workspace-a");
        assert!(tracker.all_confirmed(&identities, &["manager", "workspace-a"]));
        assert!(!tracker.all_confirmed(&json!([]), &["manager", "workspace-a"]));
        assert!(!tracker.all_confirmed(&json!([{"document":"manager","session":"manager-session"},{"document":"manager","session":"manager-session"}]), &["manager", "workspace-a"]));
    }
}
