//! Bounded observational return path for native-issued packaged-fixture jobs.
use super::*;
use serde::Deserialize;
use serde_json::Value;
use std::time::{Duration, Instant};
use tauri::{Manager, State, WebviewWindow};

#[derive(Default)]
pub(crate) struct Mailbox {
    job: Mutex<Option<Job>>,
}
struct Job {
    id: String,
    document: String,
    session: String,
    response: Option<Value>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    version: u8,
    session: String,
    id: String,
    result: Value,
}

#[tauri::command]
pub(crate) fn enablement_campaign_report(
    window: WebviewWindow,
    router: State<'_, Arc<HostRouter>>,
    mailbox: State<'_, Arc<Mailbox>>,
    payload: String,
) -> crate::wire::Reply<()> {
    if payload.len() > 1024 * 1024 {
        return Err(enablement_wire::fail("encoded-limit"));
    }
    let response: Response = serde_json::from_str(&payload)
        .map_err(|_| enablement_wire::fail("invalid-campaign-response"))?;
    let host = router.capture();
    host.authorize(window.label(), &response.session, response.version, None)?;
    let role = host
        .lock()
        .windows
        .get(window.label())
        .map(|w| w.role)
        .ok_or_else(|| enablement_wire::fail("denied"))?;
    let url = window.url().map_err(|_| enablement_wire::fail("denied"))?;
    if !commands::fixed_url(&url, role.shell()) {
        return Err(enablement_wire::fail("denied"));
    }
    let mut slot = mailbox.job.lock().unwrap_or_else(|e| e.into_inner());
    let job = slot
        .as_mut()
        .filter(|job| {
            job.id == response.id
                && job.document == window.label()
                && job.session == response.session
        })
        .ok_or_else(|| enablement_wire::fail("unsolicited-campaign-response"))?;
    if job.response.is_some() {
        return Err(enablement_wire::fail("duplicate-campaign-response"));
    }
    job.response = Some(response.result);
    Ok(())
}

impl Mailbox {
    pub(super) async fn call(
        &self,
        app: &tauri::AppHandle,
        host: &Host,
        document: &str,
        request: Value,
    ) -> Result<Value, String> {
        let id = crate::owned::random_marker();
        let session = host
            .lock()
            .windows
            .get(document)
            .map(|w| w.session.clone())
            .ok_or_else(|| format!("missing native document {document}"))?;
        {
            let mut slot = self.job.lock().unwrap_or_else(|e| e.into_inner());
            if slot.is_some() {
                return Err("campaign mailbox occupied".into());
            }
            *slot = Some(Job {
                id: id.clone(),
                document: document.into(),
                session,
                response: None,
            });
        }
        let script = format!(
            "globalThis.__enablementHarness.dispatch({}, {});",
            json!(id),
            request
        );
        let evaluated = app
            .get_webview_window(document)
            .ok_or("missing actual WebView")
            .and_then(|window| window.eval(&script).map_err(|_| "native evaluation failed"));
        if let Err(error) = evaluated {
            self.job.lock().unwrap_or_else(|e| e.into_inner()).take();
            return Err(error.into());
        }
        let deadline = Instant::now() + Duration::from_secs(40);
        loop {
            {
                let mut slot = self.job.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(result) = slot.as_mut().and_then(|job| job.response.take()) {
                    slot.take();
                    return Ok(result);
                }
                if Instant::now() >= deadline {
                    slot.take();
                    return Err(format!(
                        "campaign job timeout: {document}: {}",
                        request["kind"]
                    ));
                }
            }
            campaign::pause(20).await;
        }
    }
}
