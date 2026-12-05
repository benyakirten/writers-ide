//! Native-owned fault controls for the isolated campaign. No command exposes these controls.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Cutoff {
    BeforeAdmission,
    AfterAdmission,
}
#[derive(Default)]
pub(super) struct Faults {
    gate: Mutex<Option<Arc<Gate>>>,
    write: Mutex<Option<Arc<WriteFault>>>,
}
struct WriteFault {
    fault: crate::plugin_registry::RegistryWorkerFault,
    state: Mutex<WriteFaultState>,
}
#[derive(Default)]
struct WriteFaultState {
    action: Option<String>,
    guard: Option<crate::plugin_registry::RegistryWorkerFaultGuard>,
    cancelled: bool,
}
pub(crate) struct WriteFaultTicket(Arc<WriteFault>);
impl WriteFaultTicket {
    pub(crate) fn observation(&self) -> Value {
        let state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        let fault = match self.0.fault {
            crate::plugin_registry::RegistryWorkerFault::DeferredConstraintCommitFailure => {
                "transaction"
            }
            crate::plugin_registry::RegistryWorkerFault::DropWriteCompletion => "completion",
        };
        json!({"action":state.action,"fault":fault,"armed":state.guard.is_some(),"admitted":state.guard.as_ref().is_some_and(|guard| guard.is_admitted())})
    }
}
impl Drop for WriteFaultTicket {
    fn drop(&mut self) {
        let guard = {
            let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
            state.cancelled = true;
            state.guard.take()
        };
        drop(guard);
    }
}
struct Gate {
    point: Cutoff,
    state: Mutex<GateState>,
    wake: Arc<Notify>,
}
#[derive(Default)]
struct GateState {
    action: Option<String>,
    released: bool,
    finished: bool,
    forced_release: bool,
}
pub(crate) struct CutoffTicket(Arc<Gate>);
impl CutoffTicket {
    pub(crate) fn observation(&self) -> Value {
        let state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        json!({"point":self.0.point,"action":state.action,"released":state.released,"finished":state.finished,"forcedRelease":state.forced_release})
    }
    pub(crate) fn release(&self) {
        {
            let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
            state.released = true;
            if state.action.is_none() {
                state.finished = true;
            }
        }
        self.0.wake.notify_waiters();
    }
}
impl Drop for CutoffTicket {
    fn drop(&mut self) {
        self.release();
    }
}
pub(crate) struct BudgetTicket {
    _reservation: operations::WorkBudget,
    facts: Value,
}
impl BudgetTicket {
    pub(crate) fn facts(&self) -> Value {
        self.facts.clone()
    }
}
impl EnablementBroker {
    fn campaign_faults(&self) -> Reply<&Faults> {
        self.faults
            .as_ref()
            .ok_or_else(|| fail("fault-controls-disabled"))
    }
    pub(crate) fn campaign_arm_write_fault(
        &self,
        fault: crate::plugin_registry::RegistryWorkerFault,
    ) -> Reply<WriteFaultTicket> {
        let faults = self.campaign_faults()?;
        let state = self.lock();
        self.usable(&state)?;
        if state.lane.is_some() {
            return Err(fail("busy"));
        }
        let mut slot = faults.write.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().is_some_and(|old| {
            !old.state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .cancelled
        }) {
            return Err(fail("fault-gate-busy"));
        }
        let fault = Arc::new(WriteFault {
            fault,
            state: Mutex::new(WriteFaultState::default()),
        });
        *slot = Some(fault.clone());
        Ok(WriteFaultTicket(fault))
    }
    pub(super) fn campaign_bind_write_fault(
        &self,
        action: &str,
        review: &Review,
        has_edits: bool,
    ) -> Reply<()> {
        if review.manager == "@automatic" || (review.policy.is_none() && !has_edits) {
            return Ok(());
        }
        let Some(faults) = &self.faults else {
            return Ok(());
        };
        let slot = faults.write.lock().unwrap_or_else(|e| e.into_inner());
        let Some(fault) = slot.as_ref() else {
            return Ok(());
        };
        let mut state = fault.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.cancelled || state.action.is_some() {
            return Ok(());
        }
        let kind = if review.policy.is_some() {
            crate::plugin_registry::EnablementWriteKind::BlockedActivationPolicy
        } else {
            crate::plugin_registry::EnablementWriteKind::Batch
        };
        let guard = self
            .registry
            .arm_worker_fault(kind, review.capture.durable.stamp.clone(), fault.fault)
            .map_err(|_| fail("fault-arm-failed"))?;
        state.action = Some(action.into());
        state.guard = Some(guard);
        Ok(())
    }
    pub(crate) fn campaign_arm(&self, point: Cutoff) -> Reply<CutoffTicket> {
        let faults = self.campaign_faults()?;
        let state = self.lock();
        self.usable(&state)?;
        if state.lane.is_some() {
            return Err(fail("busy"));
        }
        let mut slot = faults.gate.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().is_some_and(|gate| {
            !gate
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .finished
        }) {
            return Err(fail("fault-gate-busy"));
        }
        let gate = Arc::new(Gate {
            point,
            state: Mutex::new(GateState::default()),
            wake: self.changed.clone(),
        });
        *slot = Some(gate.clone());
        Ok(CutoffTicket(gate))
    }
    pub(super) async fn campaign_checkpoint(&self, point: Cutoff, action: &str, automatic: bool) {
        if automatic {
            return;
        }
        let Some(faults) = &self.faults else {
            return;
        };
        let gate = {
            let slot = faults.gate.lock().unwrap_or_else(|e| e.into_inner());
            slot.as_ref().filter(|gate| gate.point == point).cloned()
        };
        let Some(gate) = gate else {
            return;
        };
        {
            let mut state = gate.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.action.is_some() || state.finished {
                return;
            }
            state.action = Some(action.into());
        }
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let force = self.lock().stopping || Instant::now() >= deadline;
            {
                let mut state = gate.state.lock().unwrap_or_else(|e| e.into_inner());
                if state.released || force {
                    state.forced_release = !state.released;
                    state.finished = true;
                    return;
                }
            }
            notified.await;
        }
    }
    pub(crate) fn campaign_receipt(&self, action: &str) -> Reply<Value> {
        self.campaign_faults()?;
        let _response = self.reserve_response(2 * RESULT_CAP, None)?;
        let result = {
            let state = self.lock();
            state
                .receipts
                .iter()
                .find(|r| r.action == action)
                .map(Receipt::value)
                .ok_or_else(|| fail("result-expired"))
        };
        result
    }
    pub(crate) fn campaign_quiescent(&self) -> Reply<bool> {
        self.campaign_faults()?;
        let state = self.lock();
        Ok(state.lane.is_none() && state.tasks == 0 && !state.stopping && !state.invalid)
    }
    pub(crate) fn campaign_members(&self) -> Reply<Value> {
        self.campaign_faults()?;
        let state = self.lock();
        Ok(json!(state
            .members
            .iter()
            .map(|(label, member)| json!({"document":label,"session":member.session}))
            .collect::<Vec<_>>()))
    }
    pub(crate) async fn campaign_durable(&self) -> Reply<Value> {
        self.campaign_faults()?;
        let durable = self
            .registry
            .read_enablement()
            .await
            .map_err(|_| fail("durable-read-unavailable"))?;
        let provider = durable
            .packages
            .iter()
            .find(|p| p.canonical_id == enablement_catalog::PACKAGE_ID)
            .and_then(|p| p.components.iter().find(|c| c.local_id == "provider"))
            .ok_or_else(|| fail("provider-missing"))?;
        Ok(
            json!({"service":self.service,"revision":durable.stamp.revision().value().to_string(),"providerChoice":provider.application_choice}),
        )
    }
    pub(crate) fn campaign_expire_receipt(&self, action: &str) -> Reply<Value> {
        self.campaign_faults()?;
        let now = Instant::now();
        let facts = {
            let mut state = self.lock();
            if state.lane.is_some() {
                return Err(fail("busy"));
            }
            let receipt = state
                .receipts
                .iter_mut()
                .find(|r| r.action == action)
                .ok_or_else(|| fail("result-expired"))?;
            if receipt.completed.is_none() {
                return Err(fail("receipt-still-pending"));
            }
            receipt.completed = Some(now - RECEIPT_TTL - Duration::from_secs(1));
            json!({"action":receipt.action,"sequence":receipt.sequence.to_string(),"expiredBy":"native-receipt-age"})
        };
        self.tick(now);
        Ok(facts)
    }
    pub(crate) fn campaign_fill_budget(&self) -> Reply<BudgetTicket> {
        self.campaign_faults()?;
        let state = self.lock();
        self.usable(&state)?;
        if state.lane.is_some() {
            return Err(fail("busy"));
        }
        let retained = Self::retained(&state)?;
        let reservation = self.reserve_work_locked(&state, NORMAL_CAP.saturating_sub(retained))?;
        Ok(BudgetTicket {
            _reservation: reservation,
            facts: json!({"retainedBefore":retained,"ordinaryCap":NORMAL_CAP,"totalCap":TOTAL_CAP,"reserved":NORMAL_CAP - retained}),
        })
    }
}
