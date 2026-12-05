use super::*;
use serde_json::Value;
use std::time::{Duration, Instant};
use tauri::Manager;
#[path = "enablement_campaign_faults.rs"]
mod remaining;

pub(super) struct Evidence {
    pub stages: Vec<Value>,
    pub errors: Vec<String>,
    pub persistence: Option<Value>,
    retained_bytes: usize,
}
impl Evidence {
    pub(super) fn new() -> Self {
        Self {
            stages: vec![],
            errors: vec![],
            persistence: None,
            retained_bytes: 0,
        }
    }
    pub(super) fn check(
        &mut self,
        name: &str,
        evidence: Value,
        passed: bool,
    ) -> Result<(), String> {
        let stage = json!({"name":name,"ok":passed,"evidence":evidence});
        let encoded = enablement_wire::encode(&stage, 896 * 1024)
            .map_err(|_| "campaign stage exceeds evidence budget")?;
        if encoded.len() > (896 * 1024usize).saturating_sub(self.retained_bytes) {
            return Err("campaign evidence retention budget exceeded".into());
        }
        self.retained_bytes += encoded.len();
        self.stages.push(stage);
        eprintln!("enablement stage {name}: {passed}");
        if passed {
            Ok(())
        } else {
            Err(format!("stage failed: {name}"))
        }
    }
}
pub(super) struct Driver<'a> {
    pub(super) app: &'a tauri::AppHandle,
    pub(super) host: &'a Arc<Host>,
    pub(super) broker: &'a Arc<EnablementBroker>,
    pub(super) mailbox: &'a mailbox::Mailbox,
}
impl Driver<'_> {
    pub(super) async fn raw(&self, document: &str, request: Value) -> Result<Value, String> {
        self.mailbox
            .call(self.app, self.host, document, request)
            .await
    }
    pub(super) async fn call(&self, document: &str, request: Value) -> Result<Value, String> {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let result = self.raw(document, request.clone()).await?;
            if result["ok"] == true {
                return Ok(result["value"].clone());
            }
            if result["error"]["code"] != "busy" || Instant::now() >= deadline {
                return Err(format!("{document}: {}", result["error"]));
            }
            // The broker's Busy response proves this request had no admission.
            // Raw negative probes deliberately do not use this retrying helper.
            campaign::pause(100).await;
        }
    }
    pub(super) async fn idle(&self) -> Result<Value, String> {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let status = self.call("manager", json!({"kind":"status"})).await?;
            let members = status["members"].as_array().ok_or("missing membership")?;
            let operations = status["operations"]
                .as_array()
                .ok_or("missing operations")?;
            let automatic_dirty = if status["dirty"] == true {
                let current = self.call("manager", json!({"kind":"current"})).await?;
                current["base"]["retryPolicy"] == "automatic"
            } else {
                false
            };
            if !automatic_dirty
                && members.len() == 2
                && members.iter().all(|m| m["available"] == true)
                && operations.iter().all(|op| op["terminal"] == true)
            {
                return Ok(status);
            }
            if Instant::now() >= deadline {
                let owners = self.snapshots().await?;
                let diagnostics = owners.as_array().into_iter().flatten().map(|owner| json!({"document":owner["document"],"eventFailure":owner["eventFailure"],"source":owner["observation"]["source"],"revision":owner["observation"]["revision"],"generation":owner["observation"]["generation"],"planningCurrent":owner["observation"]["planningCurrent"]})).collect::<Vec<_>>();
                return Err(format!(
                    "owners did not become idle: {status}; owners: {}",
                    json!(diagnostics)
                ));
            }
            campaign::pause(100).await;
        }
    }
    pub(super) async fn snapshots(&self) -> Result<Value, String> {
        Ok(json!([
            self.call("workspace-a", json!({"kind":"snapshot"})).await?,
            self.call("workspace-b", json!({"kind":"snapshot"})).await?
        ]))
    }
    async fn fully_active(&self) -> Result<Value, String> {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            self.idle().await?;
            let snapshots = self.snapshots().await?;
            if instances(&snapshots)
                .iter()
                .filter(|row| row["status"] == "active")
                .count()
                == 10
            {
                return Ok(snapshots);
            }
            if Instant::now() >= deadline {
                return Err("automatic pass did not restore the ten runnable instances".into());
            }
            campaign::pause(100).await;
        }
    }
    async fn execute(&self, operation: Value) -> Result<Value, String> {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            self.idle().await?;
            let response = self
                .raw("manager", json!({"kind":"execute","operation":operation}))
                .await?;
            if response["ok"] == true {
                self.idle().await?;
                return Ok(response["value"].clone());
            }
            // A coalesced native pass may reserve the lane after the idle read.
            // Only a known Busy refusal permits another campaign request.
            if response["error"]["code"] != "busy" || Instant::now() >= deadline {
                return Err(format!("executing {operation}: {}", response["error"]));
            }
            campaign::pause(100).await;
        }
    }
    pub(super) async fn choice(&self, component: &str, choice: &str) -> Result<Value, String> {
        self.execute(json!({"kind":"review","request":{"kind":"application-choice","component":{"packageId":"@enablement/fixture","componentId":component},"choice":choice}})).await
    }
    async fn project(&self, component: &str, project: &str, choice: &str) -> Result<Value, String> {
        self.execute(json!({"kind":"review","request":{"kind":"project-choice","component":{"packageId":"@enablement/fixture","componentId":component},"projectId":project,"choice":choice}})).await
    }
}
fn applied(value: &Value, durable: &str) -> bool {
    value["receipt"]["admission"] == "admitted"
        && value["receipt"]["durable"]["kind"] == durable
        && value["receipt"]["terminal"] == true
        && ["workspace-a", "workspace-b"].iter().all(|label| {
            value["receipt"]["runtime"]["members"][label]["kind"] == "reported"
                && value["receipt"]["runtime"]["members"][label]["report"]["complete"] == true
        })
}
fn instances(snapshots: &Value) -> Vec<Value> {
    snapshots
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|snapshot| {
            snapshot["observation"]["instances"]
                .as_array()
                .into_iter()
                .flatten()
                .cloned()
        })
        .collect()
}
fn active_ids(snapshots: &Value, component: &str) -> Vec<Value> {
    instances(snapshots)
        .into_iter()
        .filter(|row| row["componentId"] == component)
        .map(|row| row["activationId"].clone())
        .collect()
}
fn target(row: &Value) -> Value {
    json!({"packageId":row["packageId"],"componentId":row["componentId"],"projectId":row["projectId"],"windowId":row["windowId"],"openingId":row["openingId"]})
}
fn attempt_count(snapshots: &Value, component: &str) -> u64 {
    let prefix = format!("{component}:");
    snapshots
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|snapshot| snapshot["attempts"].as_object().into_iter().flatten())
        .filter(|(key, _)| key.starts_with(&prefix))
        .filter_map(|(_, count)| count.as_u64())
        .sum()
}
fn documents(snapshots: &Value) -> Vec<Value> {
    snapshots
        .as_array()
        .into_iter()
        .flatten()
        .map(|snapshot| snapshot["documents"].clone())
        .collect()
}
fn layouts(snapshots: &Value) -> Vec<Value> {
    snapshots
        .as_array()
        .into_iter()
        .flatten()
        .map(|snapshot| snapshot["toolbarLayout"].clone())
        .collect()
}
fn placements(snapshots: &Value) -> Vec<Value> {
    snapshots
        .as_array()
        .into_iter()
        .flatten()
        .map(|snapshot| snapshot["placements"].clone())
        .collect()
}

pub(super) async fn run(
    app: &tauri::AppHandle,
    host: &Arc<Host>,
    broker: &Arc<EnablementBroker>,
    mailbox: &mailbox::Mailbox,
    faults: bool,
) -> Evidence {
    let mut evidence = Evidence::new();
    let driver = Driver {
        app,
        host,
        broker,
        mailbox,
    };
    let result = if faults {
        faults_run(&driver, &mut evidence).await
    } else {
        normal(&driver, &mut evidence).await
    };
    if let Err(error) = result {
        evidence.errors.push(error);
    }
    evidence
}

async fn normal(driver: &Driver<'_>, evidence: &mut Evidence) -> Result<(), String> {
    driver.idle().await?;
    let roles = {
        let state = driver.host.lock();
        state.windows.iter().map(|(document, lifetime)| json!({"document":document,"role":lifetime.role.name(),"session":lifetime.session,"handshaken":lifetime.handshaken})).collect::<Vec<_>>()
    };
    let denials = driver.call("probe", json!({"kind":"snapshot"})).await?;
    let denied = denials["cases"]
        .as_array()
        .is_some_and(|cases| cases.len() == 3 && cases.iter().all(|case| case["ok"] == true));
    evidence.check(
        "role-separation",
        json!({"roles":roles,"probe":denials}),
        roles.len() == 4 && denied,
    )?;
    let initial = driver.call("manager", json!({"kind":"initial"})).await?;
    let artifacts = &initial["base"]["artifacts"];
    let provenance = initial["catalogId"] == enablement_catalog::TRUSTED_CATALOG_ID
        && artifacts.as_array().is_some_and(|a| a.len() == 1)
        && artifacts[0]["artifactId"] == "b2".repeat(16)
        && artifacts[0]["version"] == "1.0.0"
        && artifacts[0]["packageId"] == "@enablement/fixture"
        && initial["base"]["catalog"]["components"]
            .as_array()
            .is_some_and(|v| v.len() == 8)
        && initial["base"]["projects"]
            .as_array()
            .is_some_and(|v| v.len() == 3);
    evidence.check(
        "selected-catalog-provenance",
        json!({"initial":initial}),
        provenance,
    )?;
    let boot = driver.fully_active().await?;
    let boot_instances = instances(&boot);
    evidence.check(
        "per-owner-application",
        json!({"owners":boot}),
        boot_instances
            .iter()
            .filter(|row| row["status"] == "active")
            .count()
            == 10,
    )?;
    let no_op = driver.choice("provider", "enabled").await?;
    driver.call("workspace-a", json!({"kind":"edit"})).await?;
    driver.call("workspace-b", json!({"kind":"edit"})).await?;
    let before = driver.snapshots().await?;
    let disabled = driver.choice("provider", "disabled").await?;
    let stopped = driver.snapshots().await?;
    evidence.check(
        "native-review-save",
        json!({"action":disabled,"noOpAction":no_op}),
        applied(&no_op, "saved")
            && no_op["review"]["plan"]["changes"]
                .as_array()
                .is_some_and(|changes| changes.is_empty())
            && applied(&disabled, "saved")
            && disabled["review"]["plan"]["requiresConsent"] == true,
    )?;
    let stops = disabled["review"]["plan"]["stops"]
        .as_array()
        .ok_or("missing stop envelope")?;
    evidence.check(
        "required-provider-cascade",
        json!({"action":disabled,"owners":stopped}),
        stops.len() == 4
            && instances(&stopped)
                .iter()
                .filter(|row| row["componentId"] == "provider" || row["componentId"] == "required")
                .all(|row| row["status"] != "active"),
    )?;
    let optional_before = active_ids(&before, "optional");
    let enabled = driver.choice("provider", "enabled").await?;
    let returned = driver.snapshots().await?;
    let optional_values = returned
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|owner| owner["optional"].as_array().into_iter().flatten())
        .collect::<Vec<_>>();
    evidence.check(
        "optional-provider-return",
        json!({"before":before,"disabled":stopped,"returned":returned,"action":enabled}),
        applied(&enabled, "saved")
            && optional_before == active_ids(&stopped, "optional")
            && optional_before == active_ids(&returned, "optional")
            && optional_values.len() == 3
            && optional_values.iter().all(|row| row["value"].is_string()),
    )?;
    let override_action = driver.project("editor", "project-1", "disabled").await?;
    let overridden = driver.snapshots().await?;
    let inherited_action = driver.project("editor", "project-1", "inherit").await?;
    let inherited = driver.snapshots().await?;
    let overridden_instances = instances(&overridden);
    evidence.check("default-override-inheritance", json!({"overrideAction":override_action,"overridden":overridden,"inheritAction":inherited_action,"inherited":inherited}), applied(&override_action, "saved") && applied(&inherited_action, "saved") && overridden_instances.iter().filter(|row| row["componentId"] == "editor" && row["projectId"] == "project-1").all(|row| row["status"] == "inactive") && overridden_instances.iter().filter(|row| row["componentId"] == "editor" && row["projectId"] == "project-2").all(|row| row["status"] == "active"))?;
    let undo_a = driver
        .call("workspace-a", json!({"kind":"undoRedo"}))
        .await?;
    let undo_b = driver
        .call("workspace-b", json!({"kind":"undoRedo"}))
        .await?;
    let undo_ok = [&undo_a, &undo_b].iter().all(|rows| {
        rows.as_array().is_some_and(|rows| {
            !rows.is_empty()
                && rows.iter().all(|row| {
                    row["undone"] == true
                        && row["redone"] == true
                        && row["before"] == row["after"]
                        && row["withoutMark"] != row["before"]
                })
        })
    });
    evidence.check(
        "content-undo-placement-preserved",
        json!({"before":before,"disabled":stopped,"after":inherited,"undo":[undo_a,undo_b]}),
        documents(&before) == documents(&inherited)
            && layouts(&before) == layouts(&stopped)
            && layouts(&before) == layouts(&inherited)
            && placements(&before) == placements(&inherited)
            && undo_ok,
    )?;
    // A genuine callback throws in only one window. Clearing the injection is not Retry.
    driver.choice("provider", "disabled").await?;
    driver
        .call("workspace-a", json!({"kind":"failProvider","value":true}))
        .await?;
    let failed_action = driver.choice("provider", "enabled").await?;
    let failed = driver.snapshots().await?;
    driver
        .call("workspace-a", json!({"kind":"failProvider","value":false}))
        .await?;
    let recheck = driver
        .execute(json!({"kind":"review","request":{"kind":"recheck"}}))
        .await?;
    let still_failed = driver.snapshots().await?;
    let failed_row = instances(&still_failed)
        .into_iter()
        .find(|row| row["componentId"] == "provider" && row["windowId"] == "workspace-a")
        .ok_or("missing failed instance")?;
    let retry = driver
        .execute(json!({"kind":"review","request":{"kind":"retry","instance":target(&failed_row)}}))
        .await?;
    let retried = driver.snapshots().await?;
    let healthy = instances(&failed)
        .into_iter()
        .find(|row| row["componentId"] == "provider" && row["windowId"] == "workspace-b")
        .ok_or("missing healthy sibling")?;
    let healthy_after = instances(&retried)
        .into_iter()
        .find(|row| row["componentId"] == "provider" && row["windowId"] == "workspace-b")
        .ok_or("missing healthy sibling after Retry")?;
    evidence.check("exact-instance-retry", json!({"failedAction":failed_action,"failed":failed,"recheck":recheck,"stillFailed":still_failed,"retry":retry,"retried":retried}), failed_row["status"] == "failed" && applied(&retry, "not-needed") && healthy["activationId"] == healthy_after["activationId"] && instances(&retried).iter().any(|row| row["componentId"] == "provider" && row["windowId"] == "workspace-a" && row["status"] == "active"))?;
    evidence.check(
        "healthy-activations-unchanged",
        json!({"before":before,"after":retried}),
        active_ids(&before, "optional") == active_ids(&retried, "optional")
            && active_ids(&inherited, "editor") == active_ids(&retried, "editor"),
    )?;
    let manual = driver
        .execute(json!({"kind":"policyReview","policy":"manual"}))
        .await?;
    let prerequisite_lost = driver
        .call("workspace-a", json!({"kind":"stopProvider"}))
        .await?;
    driver
        .call("workspace-a", json!({"kind":"refresh"}))
        .await?;
    let manual_recheck = driver
        .execute(json!({"kind":"review","request":{"kind":"recheck"}}))
        .await?;
    let manual_blocked = driver.snapshots().await?;
    let provider = instances(&manual_blocked)
        .into_iter()
        .find(|row| row["windowId"] == "workspace-a" && row["componentId"] == "provider")
        .ok_or("manual provider missing")?;
    let provider_retry = driver
        .execute(json!({"kind":"review","request":{"kind":"retry","instance":target(&provider)}}))
        .await?;
    let provider_returned = driver.snapshots().await?;
    let consumer = instances(&provider_returned)
        .into_iter()
        .find(|row| {
            row["windowId"] == "workspace-a"
                && row["componentId"] == "required"
                && row["projectId"] == "project-1"
        })
        .ok_or("manual consumer missing")?;
    let consumer_retry = driver
        .execute(json!({"kind":"review","request":{"kind":"retry","instance":target(&consumer)}}))
        .await?;
    let one_returned = driver.snapshots().await?;
    let automatic = driver
        .execute(json!({"kind":"policyReview","policy":"automatic"}))
        .await?;
    let automatically_returned = driver.fully_active().await?;
    eprintln!("enablement normal: final policy action starting");
    let manual_again = driver
        .execute(json!({"kind":"policyReview","policy":"manual"}))
        .await?;
    evidence.check(
        "retry-policy",
        json!({"manual":manual,"prerequisiteLost":prerequisite_lost,"manualRecheck":manual_recheck,"manualBlocked":manual_blocked,"providerRetry":provider_retry,"providerReturned":provider_returned,"consumerRetry":consumer_retry,"oneReturned":one_returned,"automatic":automatic,"automaticallyReturned":automatically_returned,"manualAgain":manual_again}),
        applied(&manual, "saved")
            && applied(&automatic, "saved")
            && applied(&manual_again, "saved")
                        && applied(&manual_recheck, "not-needed")
                        && applied(&provider_retry, "not-needed")
                        && applied(&consumer_retry, "not-needed")
                        && instances(&manual_blocked).iter().filter(|row| row["windowId"] == "workspace-a" && ["provider","required"].iter().any(|id| row["componentId"] == *id)).all(|row| row["status"] != "active")
                        && instances(&provider_returned).iter().filter(|row| row["windowId"] == "workspace-a" && row["componentId"] == "required").all(|row| row["status"] != "active")
                        && instances(&one_returned).iter().filter(|row| row["windowId"] == "workspace-a" && row["componentId"] == "required" && row["status"] == "active").count() == 1
                        && instances(&automatically_returned).iter().filter(|row| row["componentId"] == "required" && row["projectId"] != "project-2").all(|row| row["status"] == "active"),
    )?;
    eprintln!("enablement normal: final durable capture starting");
    let final_base = driver.call("manager", json!({"kind":"current"})).await?;
    // Acquire current durable facts, not the manager's startup copy.
    let current = driver
        .call("workspace-a", json!({"kind":"snapshot"}))
        .await?;
    evidence.persistence = Some(
        json!({"revision":current["observation"]["revision"],"retryPolicy":"manual","applications":final_base["base"]["applications"],"overrides":final_base["base"]["overrides"]}),
    );
    Ok(())
}

async fn faults_run(driver: &Driver<'_>, evidence: &mut Evidence) -> Result<(), String> {
    let unattached = driver.call("manager", json!({"kind":"status"})).await?;
    let refusal = driver
        .raw(
            "manager",
            json!({"kind":"review","operation":{"kind":"review","request":{"kind":"recheck"}}}),
        )
        .await?;
    evidence.check(
        "unattached-member",
        json!({"nativeStatus":unattached,"refusal":refusal}),
        refusal["ok"] == false
            && refusal["error"]["code"] == "incomplete-member"
            && unattached["members"].as_array().is_some_and(|members| {
                members.len() == 2
                    && members.iter().any(|member| {
                        member["document"] == "workspace-b" && member["attachment"].is_null()
                    })
            }),
    )?;
    driver
        .app
        .get_webview_window("workspace-b")
        .ok_or("missing held workspace")?
        .eval("globalThis.__enablementAttach = true;")
        .map_err(|error| error.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if driver.host.lock().reports.contains_key("workspace-b") {
            break;
        }
        if Instant::now() >= deadline {
            return Err("second workspace did not attach".into());
        }
        campaign::pause(50).await;
    }
    driver.idle().await?;
    let original = driver
        .call(
            "manager",
            json!({"kind":"review","operation":{"kind":"review","request":{"kind":"recheck"}}}),
        )
        .await?;
    let off = driver.choice("provider", "disabled").await?;
    let on = driver.choice("provider", "enabled").await?;
    let stale = driver
        .raw(
            "manager",
            json!({"kind":"confirmReview","review":original["review"]}),
        )
        .await?;
    evidence.check(
        "source-aba",
        json!({"review":original,"away":off,"back":on,"refusal":stale}),
        applied(&off, "saved")
            && applied(&on, "saved")
            && off["receipt"]["durable"]["revision"] != on["receipt"]["durable"]["revision"]
            && stale["ok"] == false
            && stale["error"]["code"] == "stale-review",
    )?;
    let old = driver
        .call(
            "manager",
            json!({"kind":"review","operation":{"kind":"review","request":{"kind":"recheck"}}}),
        )
        .await?;
    let aba = driver
        .call("workspace-a", json!({"kind":"sourceABA"}))
        .await?;
    let refused = driver.raw("manager", json!({"kind":"confirm"})).await?;
    evidence.check(
        "live-aba",
        json!({"review":old,"transition":aba,"refusal":refused}),
        refused["ok"] == false && refused["error"]["code"] == "stale-review",
    )?;
    driver.idle().await?;
    let reviewed = driver
        .call(
            "manager",
            json!({"kind":"review","operation":{"kind":"review","request":{"kind":"recheck"}}}),
        )
        .await?;
    let resource = driver
        .call("manager", json!({"kind":"resourceSave"}))
        .await?;
    for document in ["workspace-a", "workspace-b"] {
        driver.call(document, json!({"kind":"refresh"})).await?;
    }
    let after_noop = driver.call("manager", json!({"kind":"status"})).await?;
    let stale_noop = driver
        .raw(
            "manager",
            json!({"kind":"confirmReview","review":reviewed["review"]}),
        )
        .await?;
    evidence.check(
        "resource-noop-invalidation",
        json!({"review":reviewed,"write":resource,"after":after_noop,"refusal":stale_noop}),
        resource["receipt"]["durable"]["kind"] == "saved"
            && resource["before"]["revision"] == resource["after"]["revision"]
            && after_noop["revision"] != reviewed["revision"]
            && stale_noop["ok"] == false
            && stale_noop["error"]["code"] == "stale-review",
    )?;
    driver.idle().await?;
    driver.project("editor", "project-1", "disabled").await?;
    let before_duplicate = driver.snapshots().await?;
    driver
        .call("workspace-a", json!({"kind":"duplicateDelivery"}))
        .await?;
    let duplicate = driver.project("editor", "project-1", "inherit").await?;
    let after_duplicate = driver.snapshots().await?;
    let duplicate_confirm = driver
        .call("manager", json!({"kind":"duplicateConfirm"}))
        .await?;
    evidence.check(
        "duplicate-confirmation",
        json!({"original":duplicate,"duplicate":duplicate_confirm}),
        duplicate["receipt"]["action"] == duplicate_confirm["action"]
            && duplicate["receipt"]["durable"] == duplicate_confirm["durable"],
    )?;
    evidence.check(
        "duplicate-delivery",
        json!({"action":duplicate,"before":before_duplicate,"after":after_duplicate}),
        applied(&duplicate, "saved")
            && attempt_count(&after_duplicate, "editor")
                == attempt_count(&before_duplicate, "editor") + 2,
    )?;
    let late = driver.raw("workspace-a", json!({"kind":"lateAck"})).await?;
    evidence.check(
        "late-ack",
        json!({"response":late}),
        late["ok"] == false && late["error"]["code"] == "stale-application",
    )?;
    remaining::expiry(driver, evidence, &duplicate).await?;
    remaining::budget(driver, evidence).await?;
    remaining::cutoffs(driver, evidence).await?;
    driver
        .call("workspace-a", json!({"kind":"prepareExpiry"}))
        .await?;
    let expired = driver
        .execute(json!({"kind":"review","request":{"kind":"recheck"}}))
        .await?;
    evidence.check(
        "preparation-expiry",
        json!({"action":expired}),
        expired["receipt"]["admission"] == "not-admitted"
            && expired["receipt"]["durable"]["kind"] == "not-admitted"
            && expired["receipt"]["durable"]["error"]["code"] == "prepare-expired",
    )?;
    driver.choice("provider", "disabled").await?;
    driver
        .call("workspace-a", json!({"kind":"failProvider","value":true}))
        .await?;
    let setup_failure = driver.choice("provider", "enabled").await?;
    let rejected_history = driver
        .raw("workspace-a", json!({"kind":"lostHistory"}))
        .await?;
    evidence.check(
        "lost-terminal-setup-history",
        json!({"action":setup_failure,"response":rejected_history}),
        rejected_history["ok"] == false
            && rejected_history["error"]["code"] == "lost-setup-history",
    )?;
    driver
        .call("workspace-a", json!({"kind":"reattach"}))
        .await?;
    let frozen = driver.call("workspace-a", json!({"kind":"freeze"})).await?;
    let status = driver.call("manager", json!({"kind":"status"})).await?;
    evidence.check(
        "frozen-member",
        json!({"freeze":frozen,"nativeStatus":status}),
        frozen["denied"] == true
            && frozen["before"] == frozen["after"]
            && status["members"].as_array().is_some_and(|members| {
                members.len() == 2
                    && members
                        .iter()
                        .any(|m| m["document"] == "workspace-a" && m["available"] == false)
            }),
    )?;

    Ok(())
}
