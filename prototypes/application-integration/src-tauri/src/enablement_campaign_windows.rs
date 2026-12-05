use super::*;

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
    // Probe has actual Host authority but never participates in runtime membership.
    if role != Role::Probe {
        if let Err(error) = broker.register(label) {
            host.revoke_lifetime(label, &session);
            return Err(error.to_string());
        }
    }
    let nav_host = host.clone();
    let nav_session = session.clone();
    let event_host = host.clone();
    let event_broker = broker.clone();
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
    let window = match built {
        Ok(window) => window,
        Err(error) => {
            host.revoke_lifetime(label, &session);
            broker.terminated(label, &session);
            return Err(error.to_string());
        }
    };
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            event_host.revoke_lifetime(label, &session);
            event_broker.terminated(label, &session);
        }
    });
    Ok(())
}
