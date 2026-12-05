//! Genuine manager invocations against two real worker failures and fresh services.
use super::*;
use crate::plugin_registry::RegistryWorkerFault;
use driver::Driver;
use lifecycle::Round;
use serde_json::Value;

fn driver<'a>(
    app: &'a tauri::AppHandle,
    round: &'a Round,
    mailbox: &'a mailbox::Mailbox,
) -> Driver<'a> {
    Driver {
        app,
        host: &round.host,
        broker: &round.broker,
        mailbox,
    }
}
fn attempts(owners: &Value) -> Value {
    json!(owners
        .as_array()
        .into_iter()
        .flatten()
        .map(|owner| json!({"document":owner["document"],"attempts":owner["attempts"]}))
        .collect::<Vec<_>>())
}
async fn uncertainty(
    driver: &Driver<'_>,
    fault: RegistryWorkerFault,
    proof: &mut Value,
) -> Result<(), String> {
    driver.idle().await?;
    let before = driver
        .broker
        .campaign_durable()
        .await
        .map_err(|e| e.to_string())?;
    proof["before"] = before.clone();
    let before_owners = driver.snapshots().await?;
    proof["beforeOwners"] = before_owners.clone();
    let choice = if before["providerChoice"] == true {
        "disabled"
    } else {
        "enabled"
    };
    proof["requestedChoice"] = json!(choice);
    let review = driver.call("manager", json!({"kind":"review","operation":{"kind":"review","request":{"kind":"application-choice","component":{"packageId":"@enablement/fixture","componentId":"provider"},"choice":choice}}})).await?;
    proof["review"] = review;
    let ticket = driver
        .broker
        .campaign_arm_write_fault(fault)
        .map_err(|e| e.to_string())?;
    // Do not use execute(): uncertainty deliberately makes idle() unavailable.
    let confirmed = driver.call("manager", json!({"kind":"confirm"})).await;
    proof["fault"] = ticket.observation();
    let result = confirmed?;
    proof["result"] = result.clone();
    let query = driver.call("manager", json!({"kind":"query"})).await?;
    proof["query"] = query.clone();
    let duplicate = driver
        .call("manager", json!({"kind":"duplicateConfirm"}))
        .await?;
    proof["duplicate"] = duplicate.clone();
    let refused = driver
        .raw(
            "manager",
            json!({"kind":"review","operation":{"kind":"review","request":{"kind":"recheck"}}}),
        )
        .await?;
    proof["newReview"] = refused.clone();
    let status = driver.call("manager", json!({"kind":"status"})).await?;
    proof["status"] = status.clone();
    let after_owners = driver.snapshots().await?;
    proof["afterOwners"] = after_owners.clone();
    let fault_name = proof["fault"]["fault"]
        .as_str()
        .ok_or("worker fault observation missing")?
        .to_owned();
    let expected = match fault_name.as_str() {
        "transaction" => "transaction-outcome-unknown",
        "completion" => "completion-outcome-unknown",
        _ => return Err("unexpected worker fault observation".into()),
    };
    let receipt = &result["receipt"];
    let passed = proof["case"] == proof["fault"]["fault"]
        && proof["fault"]["armed"] == true
        && proof["fault"]["admitted"] == true
        && proof["fault"]["action"] == receipt["action"]
        && receipt["admission"] == "admitted"
        && receipt["terminal"] == true
        && receipt["durable"]["kind"] == expected
        && query == *receipt
        && duplicate == *receipt
        && refused["ok"] == false
        && refused["error"]["code"] == "unavailable"
        && status["invalid"] == true
        && attempts(&before_owners) == attempts(&after_owners);
    proof["ok"] = json!(passed);
    if passed {
        Ok(())
    } else {
        Err(format!("genuine {fault_name} uncertainty proof failed"))
    }
}
fn fresh_members(old: &Value, fresh: &Value) -> bool {
    let Some(old) = old["members"].as_array() else {
        return false;
    };
    let Some(fresh) = fresh["members"].as_array() else {
        return false;
    };
    old.len() == 2
        && fresh.len() == 2
        && fresh.iter().all(|new| {
            old.iter()
                .find(|retired| retired["document"] == new["document"])
                .is_some_and(|retired| {
                    new["session"] != retired["session"]
                        && new["attachment"].is_string()
                        && new["attachment"] != retired["attachment"]
                        && new["openings"].as_array().is_some_and(|openings| {
                            openings.len()
                                == if new["document"] == "workspace-a" {
                                    2
                                } else {
                                    1
                                }
                                && openings.iter().all(|opening| {
                                    opening["state"] == "live"
                                        && opening["ticket"].is_string()
                                        && retired["openings"].as_array().is_some_and(
                                            |old_openings| {
                                                old_openings.iter().all(|old_opening| {
                                                    old_opening["ticket"] != opening["ticket"]
                                                        && old_opening["opening"]
                                                            != opening["opening"]
                                                })
                                            },
                                        )
                                })
                        })
                })
        })
}
fn fresh_documents(proof: &Value) -> bool {
    let Some(old) = proof["destruction"]["documents"].as_array() else {
        return false;
    };
    let Some(fresh) = proof["freshDocuments"].as_array() else {
        return false;
    };
    old.len() == 4
        && fresh.len() == 4
        && old.iter().all(|retired| {
            fresh.iter().any(|new| {
                new["document"] == retired["document"] && new["session"] != retired["session"]
            })
        })
}
async fn replace(
    app: &tauri::AppHandle,
    parent: &OwnedParent,
    round: &mut Round,
    mailbox: &mailbox::Mailbox,
    cleanup: &mut bool,
    proof: &mut Value,
    previous: Option<&Value>,
) -> Result<(), String> {
    let old_status = driver(app, round, mailbox)
        .call("manager", json!({"kind":"status"}))
        .await?;
    proof["oldStatus"] = old_status.clone();
    let retired = round.identities(app);
    // Record the ordered drain even if destruction or fresh opening later fails.
    let drain = round.drain().await;
    *cleanup &= drain["ok"] == true;
    proof["drain"] = drain;
    proof["replacement"] = json!({});
    lifecycle::replace(app, parent, round, cleanup, &mut proof["replacement"]).await?;
    let replacement = proof["replacement"].clone();
    let fresh = driver(app, round, mailbox);
    let status = fresh.idle().await?;
    proof["freshStatus"] = status.clone();
    let current = fresh.call("manager", json!({"kind":"current"})).await?;
    proof["freshCurrent"] = current.clone();
    let recovered = round
        .broker
        .campaign_durable()
        .await
        .map_err(|e| e.to_string())?;
    proof["recoveredCurrent"] = recovered.clone();
    let before_replay = fresh.snapshots().await?;
    proof["beforeReplayOwners"] = before_replay.clone();
    let operation = previous
        .map(|v| v["result"]["confirmation"].clone())
        .unwrap_or(json!({"kind":"result","sequence":"1"}));
    let stale_service = fresh
        .raw(
            "manager",
            json!({"kind":"retiredRequest","service":old_status["service"],"operation":operation}),
        )
        .await?;
    proof["staleService"] = stale_service.clone();
    let manager_session = retired
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["document"] == "manager"))
        .ok_or("retired manager identity missing")?["session"]
        .clone();
    let stale_document = fresh.raw("manager", json!({"kind":"retiredRequest","session":manager_session,"service":old_status["service"],"operation":operation})).await?;
    proof["staleDocument"] = stale_document.clone();
    let old_sequence = previous
        .map(|p| p["result"]["receipt"]["sequence"].clone())
        .unwrap_or(json!("1"));
    let old_result = fresh.raw("manager", json!({"kind":"retiredRequest","service":old_status["service"],"operation":{"kind":"result","sequence":old_sequence}})).await?;
    proof["oldResult"] = old_result.clone();
    let after_replay = fresh.snapshots().await?;
    proof["afterReplayOwners"] = after_replay.clone();
    let after = round
        .broker
        .campaign_durable()
        .await
        .map_err(|e| e.to_string())?;
    proof["afterReplayCurrent"] = after.clone();
    let recovery_matches = previous.is_none_or(|previous| {
        let before = &previous["before"];
        let before_revision = before["revision"]
            .as_str()
            .and_then(|v| v.parse::<i64>().ok());
        let expected_revision = if previous["fault"]["fault"] == "completion" {
            before_revision.and_then(|v| v.checked_add(1))
        } else {
            before_revision
        };
        let observed_revision = recovered["revision"]
            .as_str()
            .and_then(|v| v.parse::<i64>().ok());
        expected_revision.is_some()
            && observed_revision == expected_revision
            && recovered["providerChoice"]
                == if previous["fault"]["fault"] == "completion" {
                    json!(previous["requestedChoice"] == "enabled")
                } else {
                    before["providerChoice"].clone()
                }
    });
    let passed = replacement["drain"]["ok"] == true
        && replacement["destruction"]["nativeDestroyed"] == true
        && fresh_documents(&replacement)
        && fresh_members(&old_status, &status)
        && old_status["service"] != status["service"]
        && status["invalid"] == false
        && current["nextActionSequence"] == "1"
        && stale_service["ok"] == false
        && stale_service["error"]["code"] == "stale-service"
        && stale_document["ok"] == false
        && stale_document["error"]["code"] == "denied"
        && old_result["ok"] == false
        && old_result["error"]["code"] == "stale-service"
        && recovered == after
        && attempts(&before_replay) == attempts(&after_replay)
        && recovery_matches;
    proof["historicalOutcomeResolved"] = json!(false);
    proof["ok"] = json!(passed);
    if passed {
        Ok(())
    } else {
        Err("controlled replacement/current reread proof failed".into())
    }
}

pub(super) async fn run(
    app: &tauri::AppHandle,
    parent: &OwnedParent,
    round: &mut Round,
    mailbox: &mailbox::Mailbox,
    cleanup: &mut bool,
    evidence: &mut driver::Evidence,
) {
    let mut uncertainties = vec![];
    let mut replacements = vec![json!({"phase":"after-stale-member"})];
    let result = async {
        replace(
            app,
            parent,
            round,
            mailbox,
            cleanup,
            &mut replacements[0],
            None,
        )
        .await?;
        for (fault, name) in [
            (
                RegistryWorkerFault::DeferredConstraintCommitFailure,
                "transaction",
            ),
            (RegistryWorkerFault::DropWriteCompletion, "completion"),
        ] {
            uncertainties.push(json!({"case":name}));
            let proof = uncertainties
                .last_mut()
                .expect("inserted uncertainty proof");
            uncertainty(&driver(app, round, mailbox), fault, proof).await?;
            replacements.push(json!({"phase":format!("after-{name}")}));
            let replacement = replacements.last_mut().expect("inserted replacement proof");
            replace(
                app,
                parent,
                round,
                mailbox,
                cleanup,
                replacement,
                Some(proof),
            )
            .await?;
        }
        // Recovery permits a new explicit saved action. It never reuses the old
        // confirmation, execution delivery or Retry allowance.
        let recovered_action = driver(app, round, mailbox)
            .choice("provider", "enabled")
            .await?;
        let saved = recovered_action["receipt"]["durable"]["kind"] == "saved"
            && recovered_action["receipt"]["terminal"] == true;
        replacements.last_mut().unwrap()["freshAction"] = recovered_action;
        if !saved {
            return Err("fresh recovered explicit action did not save".into());
        }
        Ok::<(), String>(())
    }
    .await;
    let passed = result.is_ok();
    if let Err(error) = result {
        evidence.errors.push(error);
    }
    let uncertainty_ok = uncertainties.len() == 2 && uncertainties.iter().all(|p| p["ok"] == true);
    let replacement_ok =
        passed && replacements.len() == 3 && replacements.iter().all(|p| p["ok"] == true);
    for check in [
        evidence.check(
            "transaction-completion-uncertainty",
            json!({"cases":uncertainties}),
            uncertainty_ok,
        ),
        evidence.check(
            "shutdown-service-replacement",
            json!({"rounds":replacements}),
            replacement_ok,
        ),
    ] {
        if let Err(error) = check {
            evidence.errors.push(error);
        }
    }
}
