use crate::{
    enablement_router::EnablementRouter,
    wire::{self, Reply},
};
use std::sync::Arc;
use tauri::{ipc::Channel, State, WebviewWindow};

/// The label and fixed entry come from Tauri, never from the request payload.
#[tauri::command]
pub(crate) async fn enablement_control(
    window: WebviewWindow,
    router: State<'_, Arc<EnablementRouter>>,
    payload: String,
    events: Channel<String>,
) -> Reply<String> {
    let broker = router.capture();
    let label = window.label().to_owned();
    let role = {
        let state = broker.authority.lock();
        state
            .windows
            .get(&label)
            .ok_or_else(|| wire::error("denied", "Unknown actual WebView"))?
            .role
    };
    let url = window
        .url()
        .map_err(|_| wire::error("denied", "Actual WebView unavailable"))?;
    if !crate::commands::fixed_url(&url, role.shell()) {
        return Err(wire::error("denied", "Actual fixed entry denied"));
    }
    broker.request(&label, &payload, Some(events)).await
}
