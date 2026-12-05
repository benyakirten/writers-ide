//! Remaining native-owned fault probes. No frontend can arm gates, age receipts or fill capacity.
use super::*;
use crate::enablement_broker::faults::{Cutoff, CutoffTicket};

fn native(error: Value) -> String {
    error.to_string()
}
async fn wait_until(mut ready: impl FnMut() -> bool, reason: &str) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if ready() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(reason.into());
        }
        campaign::pause(20).await;
    }
}
impl Driver<'_> {
    async fn entered(&self, ticket: &CutoffTicket, action: &str) -> Result<Value, String> {
        wait_until(
            || ticket.observation()["action"] == action,
            "native cutoff gate was not entered",
        )
        .await?;
        let gate = ticket.observation();
        if gate["forcedRelease"] == true {
            return Err("cutoff gate exceeded its unchanged fence".into());
        }
        Ok(gate)
    }
    async fn terminal_native(&self, action: &str) -> Result<Value, String> {
        wait_until(
            || {
                self.broker
                    .campaign_receipt(action)
                    .is_ok_and(|r| r["terminal"] == true)
            },
            "native fault receipt did not terminate",
        )
        .await?;
        self.broker.campaign_receipt(action).map_err(native)
    }
    async fn close_document(&self, label: &str) -> Result<String, String> {
        let session = self
            .host
            .lock()
            .windows
            .get(label)
            .ok_or("document lifetime missing")?
            .session
            .clone();
        self.app
            .get_webview_window(label)
            .ok_or("actual WebView missing")?
            .destroy()
            .map_err(|e| e.to_string())?;
        wait_until(
            || {
                let host_gone = !self.host.lock().windows.contains_key(label);
                let member_gone = self.broker.campaign_members().is_ok_and(|rows| {
                    rows.as_array()
                        .is_some_and(|rows| rows.iter().all(|m| m["document"] != label))
                });
                let destroyed = self
                    .app
                    .state::<Arc<windows::Terminations>>()
                    .confirmed(&session);
                host_gone
                    && member_gone
                    && destroyed
                    && self.app.get_webview_window(label).is_none()
            },
            "native document termination was not confirmed",
        )
        .await?;
        Ok(session)
    }
    async fn reopen_document(&self, label: &'static str, role: Role) -> Result<String, String> {
        wait_until(
            || self.broker.campaign_quiescent().unwrap_or(false),
            "native action cleanup did not release opening admission",
        )
        .await?;
        windows::create(
            self.app,
            self.host,
            self.broker,
            label,
            role,
            "faults",
            false,
        )?;
        wait_until(
            || {
                let state = self.host.lock();
                state.windows.get(label).is_some_and(|w| w.handshaken)
                    && state
                        .reports
                        .get(label)
                        .is_some_and(|cases| !cases.is_empty() && cases.iter().all(|c| c.ok))
            },
            "replacement document did not report ready",
        )
        .await?;
        self.idle().await?;
        Ok(self
            .host
            .lock()
            .windows
            .get(label)
            .ok_or("new lifetime missing")?
            .session
            .clone())
    }
}

pub(super) async fn expiry(
    driver: &Driver<'_>,
    evidence: &mut Evidence,
    action: &Value,
) -> Result<(), String> {
    driver.idle().await?;
    let before = driver.broker.campaign_durable().await.map_err(native)?;
    let before_owners = driver.snapshots().await?;
    let action_id = action["receipt"]["action"]
        .as_str()
        .ok_or("receipt identity missing")?;
    let aged = driver
        .broker
        .campaign_expire_receipt(action_id)
        .map_err(native)?;
    let query = driver
        .raw(
            "manager",
            json!({"kind":"query","sequence":action["receipt"]["sequence"]}),
        )
        .await?;
    let duplicate = driver
        .raw("manager", json!({"kind":"duplicateConfirm"}))
        .await?;
    let after = driver.broker.campaign_durable().await.map_err(native)?;
    let after_owners = driver.snapshots().await?;
    evidence.check("receipt-expiry", json!({"original":action["receipt"],"aged":aged,"query":query,"duplicate":duplicate,"before":before,"after":after,"beforeOwners":before_owners,"afterOwners":after_owners}),
        query["ok"] == false && query["error"]["code"] == "result-expired"
            && duplicate["ok"] == false && duplicate["error"]["code"] == "result-expired"
            && before == after && instances(&before_owners) == instances(&after_owners))
}

pub(super) async fn budget(driver: &Driver<'_>, evidence: &mut Evidence) -> Result<(), String> {
    driver.idle().await?;
    let before = driver.broker.campaign_durable().await.map_err(native)?;
    let current = driver.call("manager", json!({"kind":"current"})).await?;
    let (facts, refused, renewal) = {
        let ticket = driver.broker.campaign_fill_budget().map_err(native)?;
        let facts = ticket.facts();
        let refused = driver
            .raw(
                "manager",
                json!({"kind":"review","operation":{"kind":"review","request":{"kind":"recheck"}}}),
            )
            .await?;
        let renewal = driver
            .call("workspace-a", json!({"kind":"renewForBudget"}))
            .await?;
        (facts, refused, renewal)
    };
    let after = driver.broker.campaign_durable().await.map_err(native)?;
    let next = driver.call("manager", json!({"kind":"current"})).await?;
    evidence.check("full-budgets", json!({"reservation":facts,"refusal":refused,"renewal":renewal,"before":before,"after":after,"nextSequenceBefore":current["nextActionSequence"],"nextSequenceAfter":next["nextActionSequence"]}),
        refused["ok"] == false && refused["error"]["code"] == "encoded-budget"
            && renewal["valid"] == true && before == after
            && current["nextActionSequence"] == next["nextActionSequence"])
}

async fn cutoff(
    driver: &Driver<'_>,
    evidence: &mut Evidence,
    point: Cutoff,
    document: &'static str,
    name: &str,
) -> Result<(), String> {
    driver.idle().await?;
    let choice = if document == "manager" {
        "enabled"
    } else {
        "disabled"
    };
    let review = driver.call("manager", json!({"kind":"review","operation":{"kind":"review","request":{"kind":"application-choice","component":{"packageId":"@enablement/fixture","componentId":"provider"},"choice":choice}}})).await?;
    let ticket = driver.broker.campaign_arm(point).map_err(native)?;
    let submitted = driver
        .call("manager", json!({"kind":"confirmPending"}))
        .await?;
    let action = submitted["pending"]["action"]
        .as_str()
        .ok_or("pending native action missing")?;
    let gate = driver.entered(&ticket, action).await?;
    let before = driver.broker.campaign_durable().await.map_err(native)?;
    let held = driver.broker.campaign_receipt(action).map_err(native)?;
    let old_session = driver.close_document(document).await?;
    let members_after_close = driver.broker.campaign_members().map_err(native)?;
    ticket.release();
    let receipt = driver.terminal_native(action).await?;
    let after = driver.broker.campaign_durable().await.map_err(native)?;
    let finished_gate = ticket.observation();
    let known = if point == Cutoff::BeforeAdmission {
        held["admission"] == "preparing"
            && receipt["admission"] == "not-admitted"
            && receipt["durable"]["kind"] == "not-admitted"
            && before == after
    } else {
        held["admission"] == "admitted"
            && held["durable"]["kind"] == "pending"
            && receipt["admission"] == "admitted"
            && receipt["durable"]["kind"] == "saved"
            && after["revision"]
                .as_str()
                .and_then(|v| v.parse::<i64>().ok())
                == before["revision"]
                    .as_str()
                    .and_then(|v| v.parse::<i64>().ok())
                    .and_then(|v| v.checked_add(1))
            && after["providerChoice"] == (choice == "enabled")
    };
    let departed = document == "manager"
        || point == Cutoff::BeforeAdmission
        || receipt["runtime"]["members"][document]["kind"] == "departed";
    let role = if document == "manager" {
        Role::Manager
    } else {
        Role::Workspace
    };
    let new_session = driver.reopen_document(document, role).await?;
    let old_review_refusal = if document == "manager" {
        Some(
            driver
                .raw(
                    "manager",
                    json!({"kind":"confirmReview","review":review["review"]}),
                )
                .await?,
        )
    } else {
        None
    };
    let old_review_denied = old_review_refusal
        .as_ref()
        .is_none_or(|r| r["ok"] == false && r["error"]["code"] == "stale-review");
    evidence.check(name, json!({"review":review["review"],"confirmation":submitted["confirmation"],"gate":gate,"heldReceipt":held,"receipt":receipt,"before":before,"after":after,"closedDocument":document,"closedSession":old_session,"replacementSession":new_session,"membersAfterClose":members_after_close,"finishedGate":finished_gate,"oldReviewRefusal":old_review_refusal}),
        known && departed && old_session != new_session && old_review_denied
            && finished_gate["finished"] == true && finished_gate["forcedRelease"] == false)?;
    if document != "manager" {
        driver.choice("provider", "enabled").await?;
    }
    Ok(())
}

pub(super) async fn cutoffs(driver: &Driver<'_>, evidence: &mut Evidence) -> Result<(), String> {
    cutoff(
        driver,
        evidence,
        Cutoff::BeforeAdmission,
        "workspace-b",
        "participant-close-before-cutoff",
    )
    .await?;
    cutoff(
        driver,
        evidence,
        Cutoff::AfterAdmission,
        "workspace-b",
        "participant-close-after-cutoff",
    )
    .await?;
    cutoff(
        driver,
        evidence,
        Cutoff::AfterAdmission,
        "manager",
        "manager-destroyed-after-admission",
    )
    .await
}
