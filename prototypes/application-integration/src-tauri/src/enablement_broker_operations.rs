use super::*;
use crate::plugin_registry::command_resource_settings::{SaveOutcome, SettingsWritePermit};
use crate::plugin_registry::{BlockedActivationPolicy, OutcomeUncertainty, RegistryError};
use tokio::sync::oneshot;

struct OwnedTask {
    broker: Arc<EnablementBroker>,
    action: String,
    finished: bool,
}
impl OwnedTask {
    fn finish(mut self) {
        self.finished = true;
    }
}
impl Drop for OwnedTask {
    fn drop(&mut self) {
        if !self.finished {
            let admitted = {
                let state = self.broker.lock();
                state
                    .receipts
                    .iter()
                    .any(|r| r.action == self.action && r.admission == "admitted")
            };
            if admitted {
                let mut state = self.broker.lock();
                let pending = state
                    .receipts
                    .iter()
                    .any(|r| r.action == self.action && r.durable["kind"] == "pending");
                if pending {
                    state.invalid = true;
                }
                state.cleanup_failed = true;
            }
            self.broker.finish_action(&self.action, Some(json!({"kind":if admitted {"completion-outcome-unknown"} else {"not-admitted"}})), "unfinished");
        }
        let mut state = self.broker.lock();
        if state.lane.as_deref() == Some(&self.action) {
            state.lane = None;
            state.reserved = 0;
            let now = Instant::now();
            let source = state.generation.to_string();
            let revision = state.revision.clone();
            let catalog = state.catalog.catalog_id.clone();
            if !state.invalid && !state.stopping {
                for member in state.members.values_mut() {
                    if EnablementBroker::idle_observation(member, &source, &revision, &catalog, now)
                    {
                        member.available = true;
                    }
                }
            }
        }
        state.tasks -= 1;
        drop(state);
        self.broker.changed.notify_waiters();
    }
}
pub(super) struct ResponseBudget<'a> {
    broker: &'a EnablementBroker,
    bytes: usize,
    key: Option<(String, String)>,
}
impl Drop for ResponseBudget<'_> {
    fn drop(&mut self) {
        let mut state = self.broker.lock();
        state.transport_reserved -= self.bytes;
        if let Some(key) = &self.key {
            state.waiters.remove(key);
        }
    }
}
impl EnablementBroker {
    pub(super) fn reserve_response(
        &self,
        bytes: usize,
        key: Option<(String, String)>,
    ) -> Reply<ResponseBudget<'_>> {
        let mut state = self.lock();
        if bytes > 0 && Self::retained(&state)?.saturating_add(bytes) > TOTAL_CAP {
            return Err(fail("encoded-budget"));
        }
        if key.as_ref().is_some_and(|key| state.waiters.contains(key)) {
            return Err(fail("endpoint-busy"));
        }
        if let Some(key) = &key {
            state.waiters.insert(key.clone());
        }
        state.transport_reserved += bytes;
        Ok(ResponseBudget {
            broker: self,
            bytes,
            key,
        })
    }
    fn preview_plan(
        snapshot: &Value,
        request: &Value,
        policy: Option<RetryPolicy>,
    ) -> Reply<Value> {
        let mut plan = crate::enablement_planner::preview(snapshot, request)
            .map_err(|_| fail("invalid-complete-capture"))?;
        if policy.is_some() {
            // Policy saves advance intent only. Any lifecycle work belongs to a
            // separate fresh recheck, not this consent/preparation envelope.
            plan["starts"] = json!([]);
            plan["stops"] = json!([]);
            plan["requiresConsent"] = json!(false);
            if let Some(instances) = plan["instances"].as_array_mut() {
                for instance in instances {
                    instance["action"] = json!("none");
                }
            }
        }
        Ok(plan)
    }
    pub(super) fn validate_catalog_refresh(
        &self,
        capture: &CapturedCatalog,
        expected: Option<&EnablementStamp>,
    ) -> Reply<()> {
        protocol::encode(&capture.planning["catalog"], 2 * 1024 * 1024)?;
        protocol::encode(&capture.planning, 4 * 1024 * 1024)?;
        let compatible = {
            let state = self.lock();
            capture.catalog_id == state.catalog.catalog_id
                && ["catalog", "artifacts", "projects"]
                    .iter()
                    .all(|key| capture.planning[*key] == state.catalog.planning[*key])
                && expected.is_none_or(|stamp| capture.durable.stamp.same_provenance(stamp))
        };
        if !compatible {
            self.invalidate("catalog-replacement-required");
            return Err(fail("catalog-replacement-required"));
        }
        Ok(())
    }
    fn authorize_review(&self, label: &str, review: &Review) -> Reply<()> {
        if review.manager == "@automatic" {
            return Ok(());
        }
        self.authority
            .authorize(label, &review.manager, 1, Some(Role::Manager))
    }
    pub(super) fn maybe_automatic(self: &Arc<Self>) {
        let action = random_marker();
        let inputs = {
            let mut state = self.lock();
            if !state.dirty || state.lane.is_some() || state.review.is_some() {
                return;
            }
            let Ok(members) = Self::complete_members(&state) else {
                return;
            };
            let Ok(sequence) = next(state.automatic_sequence) else {
                return;
            };
            if self.reserve_lane(&mut state, &action).is_err() {
                return;
            }
            if state.receipts.len() >= 32 {
                let Some(index) = state.receipts.iter().position(|r| r.completed.is_some()) else {
                    state.lane = None;
                    state.reserved = 0;
                    state.tasks -= 1;
                    return;
                };
                state.receipts.remove(index);
            }
            state.automatic_sequence = sequence;
            state.dirty = false;
            state.receipts.push_back(Receipt {
                manager: "@automatic".into(),
                sequence,
                payload: "automatic".into(),
                action: action.clone(),
                admission: "preparing",
                operation: json!({"kind":"recheck"}),
                durable: json!({"kind":"pending"}),
                runtime: json!({"kind":"pending"}),
                completed: None,
            });
            (members, state.generation)
        };
        let broker = self.clone();
        let guard = OwnedTask {
            broker: broker.clone(),
            action: action.clone(),
            finished: false,
        };
        self.runtime.spawn(async move {
            let outcome = broker.automatic_capture(&action, inputs.0, inputs.1).await;
            if let Err(error) = outcome {
                broker.finish_action(
                    &action,
                    Some(json!({"kind":"not-admitted","error":error})),
                    "unfinished",
                );
            }
            guard.finish();
        });
    }
    async fn automatic_capture(
        &self,
        action: &str,
        members: BTreeMap<String, (String, String, i64)>,
        generation: i64,
    ) -> Reply<()> {
        let capture = self
            .bounded(
                async {
                    enablement_catalog::capture(&self.registry)
                        .await
                        .map(Arc::new)
                        .map_err(|_| fail("capture-failed"))
                },
                Instant::now() + PREPARE_TTL,
            )
            .await?;
        self.validate_catalog_refresh(&capture, None)?;
        let snapshot = self.snapshot(&capture, &members, generation)?;
        let request = json!({"kind":"recheck"});
        let plan = Self::preview_plan(&snapshot, &request, None)?;
        if !capture
            .durable
            .stamp
            .same_provenance(&self.lock().catalog.durable.stamp)
        {
            return Err(fail("capture-changed"));
        }
        let review = Review {
            id: action.into(),
            manager: "@automatic".into(),
            request,
            plan,
            capture,
            members,
            generation,
            expires: Instant::now() + REVIEW_TTL,
            policy: None,
        };
        self.prepare_execute("", action, &review).await
    }
    fn retained(state: &BrokerState) -> Reply<usize> {
        // CapturedCatalog retains both its public planning Value and the mapping's
        // owned planning Value. They are distinct allocations, not Arc aliases.
        let mut bytes = 2 * protocol::encode(&state.catalog.planning, 4 * 1024 * 1024)?.len();
        for member in state.members.values() {
            if let Some(observation) = &member.observation {
                bytes = bytes
                    .checked_add(protocol::encode(&**observation, OBSERVATION_CAP)?.len())
                    .ok_or_else(|| fail("encoded-limit"))?;
            }
            if let Some(p) = member.prepared.as_ref().filter(|_| state.reserved == 0) {
                bytes += protocol::encode(&p.targets, 1024 * 1024)?.len();
                if let Some(report) = &p.applied {
                    bytes += protocol::encode(report, RESULT_CAP)?.len();
                }
            }
        }
        if let Some(review) = &state.review {
            bytes += protocol::encode(&review.plan, 1024 * 1024)?.len();
            bytes += 2 * protocol::encode(&review.capture.planning, 4 * 1024 * 1024)?.len();
        }
        for receipt in &state.receipts {
            bytes += receipt.payload.len() + protocol::encode(&receipt.value(), RESULT_CAP)?.len();
        }
        Ok(bytes + state.reserved + state.transport_reserved)
    }
    fn reserve_lane(&self, state: &mut BrokerState, id: &str) -> Reply<()> {
        self.usable(state)?;
        if state.lane.is_some() {
            return Err(fail("busy"));
        }
        if Self::retained(state)? + ACTION_RESERVATION > TOTAL_CAP {
            return Err(fail("encoded-budget"));
        }
        state.lane = Some(id.into());
        state.reserved = ACTION_RESERVATION;
        state.tasks += 1;
        Ok(())
    }
    fn idle_observation(
        member: &Member,
        source: &str,
        revision: &str,
        catalog: &str,
        now: Instant,
    ) -> bool {
        if member.prepared.is_some()
            || member.attachment_retired
            || member.observation_fault
            || member.refresh_required
            || member.events.is_none()
            || member.attachment.is_none()
            || member.observed_attachment != member.attachment
            || member.sync_challenge.is_some()
            || member.issued != member.retired
            || member.synchronized != member.retired
            || member.status_acked != member.status_sequence
            || now >= member.lease
        {
            return false;
        }
        let Some(observation) = &member.observation else {
            return false;
        };
        if observation.entered
            || !observation.planning_current
            || !observation.recorder_healthy
            || observation.source != source
            || observation.revision != revision
            || observation.catalog != catalog
            || observation.generation != member.generation.to_string()
            || observation.highwater != member.retired.to_string()
            || observation.openings.len() != member.tickets.len()
        {
            return false;
        }
        member.tickets.iter().all(|(id, ticket)| {
            ticket.state == OpeningState::Live
                && observation.openings.iter().any(|o| {
                    o.ticket == *id
                        && o.project == ticket.project
                        && ticket.opening.as_ref() == Some(&o.opening)
                })
        })
    }
    fn complete_members(state: &BrokerState) -> Reply<BTreeMap<String, (String, String, i64)>> {
        // No members is different from an unavailable registered member. Durable
        // choices for unopened registrations still have a complete empty live slice.
        let mut result = BTreeMap::new();
        for (label, m) in &state.members {
            if !m.available
                || !Self::idle_observation(
                    m,
                    &state.generation.to_string(),
                    &state.revision,
                    &state.catalog.catalog_id,
                    Instant::now(),
                )
                || m.attachment_retired
                || Instant::now() >= m.lease
                || m.events.is_none()
                || m.observation.is_none()
                || m.issued != m.retired
                || m.synchronized != m.retired
                || m.sync_challenge.is_some()
                || m.tickets.values().any(|t| t.state != OpeningState::Live)
            {
                return Err(fail("incomplete-member"));
            }
            result.insert(
                label.clone(),
                (
                    m.session.clone(),
                    m.attachment
                        .clone()
                        .ok_or_else(|| fail("unattached-member"))?,
                    m.generation,
                ),
            );
        }
        Ok(result)
    }
    fn snapshot(
        &self,
        capture: &CapturedCatalog,
        expected: &BTreeMap<String, (String, String, i64)>,
        generation: i64,
    ) -> Reply<Value> {
        let state = self.lock();
        self.usable(&state)?;
        if state.generation != generation || Self::complete_members(&state)? != *expected {
            return Err(fail("capture-changed"));
        }
        let mut snapshot = capture.planning.clone();
        // The reference planner's source revision is a safe numeric fixture field,
        // not a native revision codec. Encode all native provenance in its opaque
        // association; retain the actual stamp separately for transaction authority.
        snapshot["source"] = json!({"association":format!("{}:{}:{}:{}",self.service,capture.catalog_id,generation,capture.durable.stamp.revision().value()),"revision":0});
        let mut windows = Vec::new();
        let mut instances = Vec::new();
        for (label, m) in &state.members {
            self.authority
                .authorize(label, &m.session, 1, Some(Role::Workspace))?;
            let observation = m
                .observation
                .as_ref()
                .ok_or_else(|| fail("incomplete-member"))?;
            if observation.source != generation.to_string()
                || observation.revision != capture.durable.stamp.revision().value().to_string()
                || observation.catalog != capture.catalog_id
                || !observation.planning_current
                || !observation.recorder_healthy
                || observation.entered
            {
                return Err(fail("stale-observation"));
            }
            let openings = observation
                .openings
                .iter()
                .map(|o| json!({"id":o.opening,"projectId":o.project}))
                .collect::<Vec<_>>();
            windows.push(json!({"id":label,"name":label,"openings":openings}));
            instances.extend(observation.instances.iter().cloned());
        }
        snapshot["windows"] = json!(windows);
        snapshot["instances"] = json!(instances);
        protocol::encode(&snapshot, CAPTURE_CAP)?;
        Ok(snapshot)
    }
    pub(super) async fn begin_review(
        self: &Arc<Self>,
        label: &str,
        session: &str,
        request: Value,
        policy: Option<RetryPolicy>,
    ) -> Reply<String> {
        let id = random_marker();
        let (members, generation) = {
            let mut state = self.lock();
            self.authority
                .authorize(label, session, 1, Some(Role::Manager))?;
            if state.lane.is_some() {
                return Err(fail("busy"));
            }
            let members = Self::complete_members(&state)?;
            state.review = None;
            self.reserve_lane(&mut state, &id)?;
            (members, state.generation)
        };
        let broker = self.clone();
        let manager = session.to_owned();
        let label = label.to_owned();
        let (send, receive) = oneshot::channel();
        let guard = OwnedTask {
            broker: broker.clone(),
            action: id.clone(),
            finished: false,
        };
        tokio::spawn(async move {
            let work = broker.capture_review(
                &label,
                &manager,
                id.clone(),
                request,
                policy,
                (members, generation),
            );
            let result = broker
                .bounded_authorized(work, Instant::now() + PREPARE_TTL, Some((&label, &manager)))
                .await;
            {
                // Capture has no remote release obligations. Its work future is
                // gone, retained review data is in state, and the IPC response
                // has its own reservation. Make the review confirmable before
                // waking its caller, while still counting completion delivery.
                let mut state = broker.lock();
                if state.lane.as_deref() == Some(&id) {
                    state.lane = None;
                    state.reserved = 0;
                }
            }
            let _ = send.send(result);
            guard.finish();
        });
        receive.await.map_err(|_| fail("capture-completion-lost"))?
    }
    async fn capture_review(
        &self,
        label: &str,
        manager: &str,
        id: String,
        request: Value,
        policy: Option<RetryPolicy>,
        provenance: (BTreeMap<String, (String, String, i64)>, i64),
    ) -> Reply<String> {
        let (members, generation) = provenance;
        let capture = Arc::new(
            enablement_catalog::capture(&self.registry)
                .await
                .map_err(|_| fail("capture-failed"))?,
        );
        self.validate_catalog_refresh(&capture, None)?;
        let snapshot = self.snapshot(&capture, &members, generation)?;
        let plan = Self::preview_plan(&snapshot, &request, policy)?;
        self.authority
            .authorize(label, manager, 1, Some(Role::Manager))?;
        let result = protocol::encode(
            &json!({"kind":"review","review":id,"plan":plan,"policy":policy,"source":generation.to_string(),"revision":capture.durable.stamp.revision().value().to_string(),"expiresInMs":60000}),
            1024 * 1024,
        )?;
        let mut state = self.lock();
        self.usable(&state)?;
        self.authority
            .authorize(label, manager, 1, Some(Role::Manager))?;
        if state.generation != generation
            || Self::complete_members(&state)? != members
            || !state
                .catalog
                .durable
                .stamp
                .same_provenance(&capture.durable.stamp)
        {
            return Err(fail("capture-changed"));
        }
        for (label, (session, _, _)) in &members {
            self.authority
                .authorize(label, session, 1, Some(Role::Workspace))?;
        }
        state.review = Some(Arc::new(Review {
            id,
            manager: manager.into(),
            request,
            plan,
            capture,
            members,
            generation,
            expires: Instant::now() + REVIEW_TTL,
            policy,
        }));
        Ok(result)
    }
    // One scheduler wakes all bounded acquisition/preparation/reporting waits.
    async fn bounded<T>(
        &self,
        future: impl std::future::Future<Output = Reply<T>>,
        deadline: Instant,
    ) -> Reply<T> {
        self.bounded_authorized(future, deadline, None).await
    }
    async fn bounded_authorized<T>(
        &self,
        future: impl std::future::Future<Output = Reply<T>>,
        deadline: Instant,
        manager: Option<(&str, &str)>,
    ) -> Reply<T> {
        tokio::pin!(future);
        let notified = self.changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        std::future::poll_fn(|cx| {
            use std::{future::Future, task::Poll};
            let _ = notified.as_mut().poll(cx);
            if Instant::now() >= deadline {
                return Poll::Ready(Err(fail("deadline-expired")));
            }
            let usable = {
                let state = self.lock();
                self.usable(&state)
            };
            if let Err(error) = usable {
                return Poll::Ready(Err(error));
            }
            if let Some((label, session)) = manager {
                if let Err(error) = self
                    .authority
                    .authorize(label, session, 1, Some(Role::Manager))
                {
                    return Poll::Ready(Err(error));
                }
            }
            if let Poll::Ready(result) = future.as_mut().poll(cx) {
                return Poll::Ready(result);
            }
            notified.set(self.changed.notified());
            let _ = notified.as_mut().poll(cx);
            Poll::Pending
        })
        .await
    }
    fn reserve_receipt(
        state: &mut BrokerState,
        session: &str,
        sequence: i64,
        payload: &str,
        action: &str,
    ) -> Reply<Option<Value>> {
        let now = Instant::now();
        state.receipts.retain(|r| {
            r.completed
                .is_none_or(|at| now.saturating_duration_since(at) < RECEIPT_TTL)
        });
        if let Some(existing) = state
            .receipts
            .iter()
            .find(|r| r.manager == session && r.sequence == sequence)
        {
            if existing.payload != payload {
                return Err(fail("payload-mismatch"));
            }
            return Ok(Some(existing.value()));
        }
        let highwater = *state
            .manager_highwater
            .get(session)
            .ok_or_else(|| fail("unregistered-manager"))?;
        if sequence <= highwater {
            return Err(fail("result-expired"));
        }
        if sequence != next(highwater)? {
            return Err(fail("sequence-gap"));
        }
        if state.receipts.len() >= 32 {
            let index = state
                .receipts
                .iter()
                .position(|r| r.completed.is_some())
                .ok_or_else(|| fail("receipt-capacity"))?;
            state.receipts.remove(index);
        }
        // Only called after the caller has checked lane and reserved result capacity.
        state.manager_highwater.insert(session.into(), sequence);
        state.receipts.push_back(Receipt {
            manager: session.into(),
            sequence,
            payload: payload.into(),
            action: action.into(),
            admission: "preparing",
            operation: Value::Null,
            durable: json!({"kind":"pending"}),
            runtime: json!({"kind":"pending"}),
            completed: None,
        });
        Ok(None)
    }
    pub(super) fn confirm(
        self: &Arc<Self>,
        label: &str,
        session: &str,
        id: &str,
        sequence: &str,
        consent: bool,
        payload: &str,
    ) -> Reply<Value> {
        let sequence = counter(sequence)?;
        let action = random_marker();
        let review = {
            let mut state = self.lock();
            let now = Instant::now();
            state.receipts.retain(|r| {
                r.completed
                    .is_none_or(|at| now.saturating_duration_since(at) < RECEIPT_TTL)
            });
            // Duplicates are checked before service availability or the consumed review.
            if let Some(r) = state
                .receipts
                .iter()
                .find(|r| r.manager == session && r.sequence == sequence)
            {
                if r.payload != payload {
                    return Err(fail("payload-mismatch"));
                }
                return Ok(r.value());
            }
            let highwater = *state
                .manager_highwater
                .get(session)
                .ok_or_else(|| fail("unregistered-manager"))?;
            if sequence <= highwater {
                return Err(fail("result-expired"));
            }
            let review = state
                .review
                .clone()
                .filter(|r| r.id == id && r.manager == session)
                .ok_or_else(|| fail("stale-review"))?;
            if Instant::now() >= review.expires + RECEIPT_TTL {
                return Err(fail("review-expired"));
            }
            if review.plan["requiresConsent"] == true && !consent {
                return Err(fail("consent-required"));
            }
            if review.generation != state.generation
                || Self::complete_members(&state)? != review.members
            {
                return Err(fail("review-changed"));
            }
            self.reserve_lane(&mut state, &action)?;
            if let Err(error) =
                Self::reserve_receipt(&mut state, session, sequence, payload, &action)
            {
                state.lane = None;
                state.reserved = 0;
                state.tasks -= 1;
                return Err(error);
            }
            if let Some(receipt) = state.receipts.iter_mut().find(|r| r.action == action) {
                receipt.operation =
                    json!({"review":review.id,"request":review.request,"policy":review.policy});
            }
            review
        };
        let broker = self.clone();
        let label = label.to_owned();
        let guard = OwnedTask {
            broker: broker.clone(),
            action: action.clone(),
            finished: false,
        };
        let result = json!({"kind":"pending","action":action,"sequence":sequence.to_string()});
        tokio::spawn(async move {
            let outcome = broker.prepare_execute(&label, &action, &review).await;
            if let Err(error) = outcome {
                broker.finish_action(
                    &action,
                    Some(json!({"kind":"not-admitted","error":error})),
                    "unfinished",
                );
            }
            drop(review);
            guard.finish();
        });
        Ok(result)
    }
    async fn prepare_execute(&self, label: &str, action: &str, review: &Review) -> Reply<()> {
        if Instant::now() >= review.expires {
            let capture = self
                .bounded(
                    async {
                        enablement_catalog::capture(&self.registry)
                            .await
                            .map_err(|_| fail("capture-failed"))
                    },
                    Instant::now() + PREPARE_TTL,
                )
                .await?;
            self.validate_catalog_refresh(&capture, None)?;
            let snapshot = self.snapshot(&capture, &review.members, review.generation)?;
            let plan = Self::preview_plan(&snapshot, &review.request, review.policy)?;
            if !capture
                .durable
                .stamp
                .same_provenance(&review.capture.durable.stamp)
                || plan != review.plan
            {
                return Err(fail("renewed-review-required"));
            }
        }
        let deadline = Instant::now() + PREPARE_TTL;
        let deliveries = {
            let mut state = self.lock();
            self.usable(&state)?;
            if state.generation != review.generation
                || Self::complete_members(&state)? != review.members
            {
                return Err(fail("review-changed"));
            }
            if let Some(receipt) = state.receipts.iter_mut().find(|r| r.action == action) {
                receipt.runtime =
                    json!({"kind":"pending","documents":review.members.keys().collect::<Vec<_>>()});
                receipt.operation =
                    json!({"review":review.id,"request":review.request,"policy":review.policy});
            }
            let mut deliveries = Vec::new();
            for (label, m) in &mut state.members {
                let sequence = next(m.issued)?;
                let targets = review.plan["instances"]
                    .as_array()
                    .ok_or_else(|| fail("invalid-plan"))?
                    .iter()
                    .filter(|v| v["windowId"] == *label)
                    .map(participants::identity)
                    .collect::<Vec<_>>();
                let attachment = m
                    .attachment
                    .clone()
                    .ok_or_else(|| fail("unattached-member"))?;
                let envelope = json!({"version":1,"kind":"prepare","service":self.service,"document":label,"attachment":attachment,"action":action,"sequence":sequence.to_string(),"generation":m.generation.to_string(),"source":review.generation.to_string(),"revision":review.capture.durable.stamp.revision().value().to_string(),"catalog":review.capture.catalog_id,"targets":targets,"fenceMs":5000});
                protocol::encode(&envelope, 1024 * 1024)?;
                deliveries.push((
                    m.events.clone().ok_or_else(|| fail("unattached-member"))?,
                    envelope,
                ));
                m.issued = sequence;
                m.prepared = Some(Prepared {
                    action: action.into(),
                    attachment,
                    sequence,
                    generation: m.generation,
                    accepted: None,
                    deadline,
                    targets: json!(targets),
                    applied: None,
                    dispatched: false,
                    report_deadline: None,
                });
            }
            deliveries
        };
        for (channel, value) in deliveries {
            self.send(&channel, value)?;
        }
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let state = self.lock();
                self.validate_preparation(&state, review, action, deadline, false)?;
                if state.members.values().all(|m| {
                    m.prepared
                        .as_ref()
                        .is_some_and(|p| p.accepted == Some(true))
                }) {
                    break;
                }
            }
            self.authorize_review(label, review)?;
            notified.await;
        }
        let fresh = self
            .bounded(
                async {
                    self.registry
                        .read_enablement()
                        .await
                        .map_err(|_| fail("capture-failed"))
                },
                deadline,
            )
            .await?;
        if !fresh.stamp.same_provenance(&review.capture.durable.stamp) {
            return Err(fail("stale-stamp"));
        }
        self.authorize_review(label, review)?;
        let edits = if review.policy.is_none()
            && ["application-choice", "project-choice"]
                .contains(&review.request["kind"].as_str().unwrap_or(""))
        {
            review
                .capture
                .edits(&review.plan["changes"], &review.request)
                .map_err(|_| fail("invalid-edits"))?
        } else {
            vec![]
        };
        if review.policy.is_none()
            && ["application-choice", "project-choice"]
                .contains(&review.request["kind"].as_str().unwrap_or(""))
            && edits.is_empty()
        {
            return Err(fail("empty-choice-batch"));
        }
        // Preflight every execution envelope before the broker admission cutoff.
        {
            let mut state = self.lock();
            self.validate_preparation(&state, review, action, deadline, true)?;
            self.authorize_review(label, review)?;
            if review.manager != "@automatic"
                && state.review.as_ref().is_none_or(|retained| {
                    retained.id != review.id || retained.manager != review.manager
                })
            {
                return Err(fail("stale-review"));
            }
            next(state.generation)?;
            for (label, m) in &state.members {
                let will_write = review.policy.is_some() || !edits.is_empty();
                self.execution_envelope(&state, label, m, review, action, will_write)?;
            }
            // Serialize the final lifetime decision with Host revocation too.
            // No await, serialization, send or foreign destructor follows while
            // this authority guard is held; only the native admission transition.
            let authority = self.authority.lock();
            if review.manager != "@automatic" {
                authorize_locked(&authority, label, &review.manager, Role::Manager)?;
            }
            for (document, (session, _, _)) in &review.members {
                authorize_locked(&authority, document, session, Role::Workspace)?;
            }
            let now = Instant::now();
            if now >= deadline
                || state.members.values().any(|m| {
                    now >= m.lease || m.prepared.as_ref().is_none_or(|p| now >= p.deadline)
                })
            {
                return Err(fail("prepare-expired"));
            }
            self.usable(&state)?;
            let receipt = state
                .receipts
                .iter_mut()
                .find(|r| r.action == action)
                .ok_or_else(|| fail("receipt-lost"))?;
            receipt.admission = "admitted";
            if review.manager != "@automatic" {
                state.review = None;
            }
        }
        // Nothing after this point may turn caller loss into cancellation of the write.
        let outcome: Result<Option<EnablementStamp>, RegistryError> =
            if let Some(policy) = review.policy {
                let desired = match policy {
                    RetryPolicy::Automatic => BlockedActivationPolicy::Automatic,
                    RetryPolicy::Manual => BlockedActivationPolicy::Manual,
                };
                self.registry
                    .set_blocked_activation_policy(
                        review.capture.durable.stamp.clone(),
                        review.capture.durable.blocked_activation_policy,
                        desired,
                    )
                    .await
                    .map(|r| Some(r.stamp))
            } else if !edits.is_empty() {
                self.registry
                    .apply_enablement_batch(review.capture.durable.stamp.clone(), edits)
                    .await
                    .map(|r| Some(r.stamp))
            } else {
                Ok(None)
            };
        match outcome {
            Err(error) => {
                let kind = native_outcome(&error);
                if matches!(error, RegistryError::OutcomeUnknown(_)) {
                    self.invalidate(kind);
                }
                {
                    let mut state = self.lock();
                    if let Some(receipt) = state.receipts.iter_mut().find(|r| r.action == action) {
                        receipt.durable = json!({"kind":kind});
                    }
                }
                self.changed.notify_waiters();
                let may_refresh = !self.lock().invalid;
                if may_refresh {
                    self.refresh_after_failure().await;
                }
                self.finish_action(action, None, "unfinished");
                Ok(())
            }
            Ok(stamp) => {
                let wrote = stamp.is_some();
                let revision = stamp
                    .as_ref()
                    .unwrap_or(&review.capture.durable.stamp)
                    .revision()
                    .value()
                    .to_string();
                {
                    let mut state = self.lock();
                    if wrote && review.policy.is_some() {
                        state.dirty = true;
                    }
                    if wrote {
                        if let Ok(generation) = next(state.generation) {
                            state.generation = generation;
                        } else {
                            state.invalid = true;
                        }
                        state.revision = revision.clone();
                    }
                    let receipt = state
                        .receipts
                        .iter_mut()
                        .find(|r| r.action == action)
                        .expect("reserved receipt");
                    receipt.durable =
                        json!({"kind":if wrote {"saved"}else{"not-needed"},"revision":revision});
                }
                self.changed.notify_waiters();
                // The durable result is queryable now, independently of this refresh and reports.
                if wrote {
                    let refreshed = self
                        .bounded(
                            async {
                                enablement_catalog::capture(&self.registry)
                                    .await
                                    .map_err(|_| fail("capture-failed"))
                            },
                            Instant::now() + PREPARE_TTL,
                        )
                        .await;
                    match refreshed {
                        Ok(catalog) => {
                            if self
                                .validate_catalog_refresh(&catalog, stamp.as_ref())
                                .is_err()
                            {
                                self.finish_action(action, None, "unfinished");
                                return Ok(());
                            }
                            self.lock().catalog = Arc::new(catalog);
                        }
                        Err(_) => {
                            self.finish_action(action, None, "unfinished");
                            return Ok(());
                        }
                    }
                }
                let dispatch = Instant::now();
                let deliveries = {
                    let mut state = self.lock();
                    let mut deliveries = Vec::new();
                    if !state.invalid && !state.stopping && self.registry.is_service_valid() {
                        for (label, m) in &state.members {
                            if self
                                .authority
                                .authorize(label, &m.session, 1, Some(Role::Workspace))
                                .is_ok()
                                && m.prepared.as_ref().is_some_and(|p| {
                                    p.action == action
                                        && p.accepted == Some(true)
                                        && Instant::now() < p.deadline
                                })
                            {
                                if let Ok(value) =
                                    self.execution_envelope(&state, label, m, review, action, wrote)
                                {
                                    if let Some(channel) = &m.events {
                                        deliveries.push((label.clone(), channel.clone(), value));
                                    }
                                }
                            }
                        }
                    }
                    for (label, _, _) in &deliveries {
                        if let Some(prepared) = state
                            .members
                            .get_mut(label)
                            .and_then(|m| m.prepared.as_mut())
                        {
                            prepared.dispatched = true;
                            prepared.report_deadline = Some(dispatch + REPORT_TTL);
                        }
                    }
                    deliveries
                };
                for (_, channel, value) in deliveries {
                    let _ = self.send(&channel, value);
                }
                loop {
                    let notified = self.changed.notified();
                    tokio::pin!(notified);
                    notified.as_mut().enable();
                    let done = {
                        let state = self.lock();
                        state.stopping
                            || state.invalid
                            || state.members.values().all(|m| {
                                m.prepared.as_ref().is_none_or(|p| {
                                    p.action != action
                                        || p.applied.is_some()
                                        || p.accepted == Some(false)
                                })
                            })
                            || Instant::now() >= dispatch + REPORT_TTL
                    };
                    if done {
                        break;
                    }
                    notified.await;
                }
                self.finish_action(action, None, "unfinished");
                Ok(())
            }
        }
    }
    async fn refresh_after_failure(&self) {
        let refreshed = self
            .bounded(
                async {
                    enablement_catalog::capture(&self.registry)
                        .await
                        .map_err(|_| fail("capture-failed"))
                },
                Instant::now() + PREPARE_TTL,
            )
            .await;
        if let Ok(catalog) = &refreshed {
            if self.validate_catalog_refresh(catalog, None).is_err() {
                return;
            }
        }
        let deliveries = {
            let mut state = self.lock();
            match refreshed {
                Ok(catalog) => {
                    if catalog
                        .durable
                        .stamp
                        .same_provenance(&state.catalog.durable.stamp)
                    {
                        return;
                    }
                    if let Ok(generation) = next(state.generation) {
                        state.generation = generation;
                    } else {
                        state.invalid = true;
                    }
                    state.revision = catalog.durable.stamp.revision().value().to_string();
                    state.catalog = Arc::new(catalog);
                    state.dirty = true;
                    state
                        .members
                        .values_mut()
                        .filter_map(|m| {
                            m.available = false;
                            if let Some(p) = &mut m.prepared {
                                p.accepted = Some(false);
                            }
                            m.events.clone()
                        })
                        .collect::<Vec<_>>()
                }
                Err(_) => {
                    state.invalid = true;
                    vec![]
                }
            }
        };
        let source = self.lock().generation.to_string();
        for channel in deliveries {
            let _ = self.send(
                &channel,
                json!({"version":1,"kind":"invalidate","service":self.service,"source":source}),
            );
        }
    }
    fn validate_preparation(
        &self,
        state: &BrokerState,
        review: &Review,
        action: &str,
        deadline: Instant,
        all: bool,
    ) -> Reply<()> {
        self.usable(state)?;
        if Instant::now() >= deadline
            || state.generation != review.generation
            || state.members.len() != review.members.len()
        {
            return Err(fail("prepare-expired"));
        }
        for (label, (session, attachment, generation)) in &review.members {
            self.authority
                .authorize(label, session, 1, Some(Role::Workspace))?;
            let m = state
                .members
                .get(label)
                .filter(|m| {
                    m.session == *session
                        && m.attachment.as_ref() == Some(attachment)
                        && m.generation == *generation
                        && m.available
                        && Instant::now() < m.lease
                })
                .ok_or_else(|| fail("participant-changed"))?;
            let p = m
                .prepared
                .as_ref()
                .filter(|p| {
                    p.action == action
                        && p.accepted != Some(false)
                        && (!all || p.accepted == Some(true))
                })
                .ok_or_else(|| fail("prepare-refused"))?;
            if Instant::now() >= p.deadline {
                return Err(fail("prepare-expired"));
            }
        }
        Ok(())
    }
    fn execution_envelope(
        &self,
        state: &BrokerState,
        label: &str,
        m: &Member,
        review: &Review,
        action: &str,
        advance: bool,
    ) -> Reply<Value> {
        let p = m.prepared.as_ref().ok_or_else(|| fail("prepare-missing"))?;
        let starts = if review.policy.is_some() {
            vec![]
        } else {
            review.plan["starts"]
                .as_array()
                .ok_or_else(|| fail("invalid-plan"))?
                .iter()
                .filter(|v| v["windowId"] == label)
                .cloned()
                .collect::<Vec<_>>()
        };
        let stops = if review.policy.is_some() {
            vec![]
        } else {
            review.plan["stops"]
                .as_array()
                .ok_or_else(|| fail("invalid-plan"))?
                .iter()
                .filter(|v| v["windowId"] == label)
                .cloned()
                .collect::<Vec<_>>()
        };
        let (source, revision) = if advance && state.generation == review.generation {
            (
                next(state.generation)?.to_string(),
                next(review.capture.durable.stamp.revision().value())?.to_string(),
            )
        } else {
            (state.generation.to_string(), state.revision.clone())
        };
        let value = json!({"version":1,"kind":if advance {"advanceAndApply"}else{"apply"},"service":self.service,"document":label,"attachment":p.attachment,"action":action,"sequence":p.sequence.to_string(),"generation":p.generation.to_string(),"catalog":review.capture.catalog_id,"preparedSource":review.generation.to_string(),"preparedRevision":review.capture.durable.stamp.revision().value().to_string(),"source":source,"revision":revision,"request":review.request,"policy":review.policy,"changes":review.plan["changes"],"targets":p.targets,"retryAllowances":if review.request["kind"]=="retry" {starts.clone()}else{vec![]},"starts":starts,"stops":stops,"instances":review.plan["instances"].as_array().ok_or_else(||fail("invalid-plan"))?.iter().filter(|v|v["windowId"]==label).cloned().collect::<Vec<_>>(),"extendsFence":false});
        protocol::encode(&value, 1024 * 1024)?;
        Ok(value)
    }
    fn finish_action(&self, action: &str, durable: Option<Value>, fallback: &str) {
        let deliveries = {
            let mut state = self.lock();
            let mut runtime = BTreeMap::new();
            let mut deliveries = Vec::new();
            for (label, m) in &mut state.members {
                if m.prepared.as_ref().is_some_and(|p| p.action == action) {
                    let p = m.prepared.take().expect("matched");
                    runtime.insert(
                        label.clone(),
                        p.applied
                            .as_ref()
                            .map(|r| json!({"kind":"reported","report":r}))
                            .unwrap_or_else(|| json!({"kind":fallback})),
                    );
                    m.retired = m.retired.max(p.sequence);
                    m.available = false;
                    m.refresh_required = true;
                    m.last_action = Some(action.into());
                    let challenge = random_marker();
                    m.sync_challenge = Some(challenge.clone());
                    m.sync_expected = m.synchronized;
                    if let Some(channel) = &m.events {
                        deliveries.push((channel.clone(),json!({"version":1,"kind":"release","service":self.service,"document":label,"attachment":p.attachment,"action":action,"sequence":p.sequence.to_string(),"retireThrough":{"challenge":challenge,"expectedHighwater":m.sync_expected.to_string(),"retiredThrough":m.retired.to_string()}})));
                    }
                }
            }
            let cancelled_review = state
                .receipts
                .iter()
                .find(|r| r.action == action && r.admission != "admitted")
                .and_then(|r| r.operation["review"].as_str())
                .map(str::to_owned);
            if state
                .review
                .as_ref()
                .is_some_and(|review| cancelled_review.as_deref() == Some(&review.id))
            {
                state.review = None;
            }
            if let Some(r) = state.receipts.iter_mut().find(|r| r.action == action) {
                if r.completed.is_none() {
                    if let Some(durable) = durable {
                        if r.durable["kind"] == "pending" {
                            r.durable = durable;
                        }
                    }
                    if let Some(documents) = r.runtime["documents"].as_array() {
                        for document in documents {
                            if let Some(label) = document.as_str() {
                                runtime
                                    .entry(label.into())
                                    .or_insert_with(|| json!({"kind":"departed"}));
                            }
                        }
                    }
                    r.runtime = json!({"kind":"terminal","members":runtime});
                    if protocol::encode(&r.value(), RESULT_CAP).is_err() {
                        r.runtime = json!({"kind":"unfinished","reason":"report-limit"});
                    }
                    r.completed = Some(Instant::now());
                    if r.admission != "admitted" {
                        r.admission = "not-admitted";
                    }
                }
            }
            // The native task keeps lane/payload capacity through release delivery
            // and destruction of its retained capture. OwnedTask releases it last.
            deliveries
        };
        for (channel, value) in deliveries {
            let _ = self.send(&channel, value);
        }
        self.changed.notify_waiters();
    }
    pub(super) fn resource_save(
        self: &Arc<Self>,
        label: &str,
        session: &str,
        sequence: &str,
        expected: crate::plugin_registry::CommandResourceRevision,
        settings: crate::wire::Limits,
        payload: &str,
    ) -> Reply<Value> {
        let settings = settings.native()?;
        let sequence = counter(sequence)?;
        let action = random_marker();
        let permit: SettingsWritePermit;
        let deliveries = {
            let mut state = self.lock();
            self.authority
                .authorize(label, session, 1, Some(Role::Manager))?;
            let now = Instant::now();
            state.receipts.retain(|r| {
                r.completed
                    .is_none_or(|at| now.saturating_duration_since(at) < RECEIPT_TTL)
            });
            if let Some(r) = state
                .receipts
                .iter()
                .find(|r| r.manager == session && r.sequence == sequence)
            {
                if r.payload != payload {
                    return Err(fail("payload-mismatch"));
                }
                return Ok(r.value());
            }
            let authority = self.authority.lock();
            authorize_locked(&authority, label, session, Role::Manager)?;
            let successor_generation = next(state.generation)?;
            next(successor_generation)?;
            self.reserve_lane(&mut state, &action)?;
            if let Err(error) =
                Self::reserve_receipt(&mut state, session, sequence, payload, &action)
            {
                state.lane = None;
                state.reserved = 0;
                state.tasks -= 1;
                return Err(error);
            }
            // Receipt, permit and source retirement share this native serialized cutoff.
            permit = self.writer.permit();
            state.review = None;
            state.generation = successor_generation;
            state.dirty = true;
            let receipt = state.receipts.back_mut().expect("reserved");
            receipt.admission = "admitted";
            receipt.operation = json!({"kind":"resourceSave","expectedRevision":expected,"settings":crate::wire::Limits::from(&settings)});
            state
                .members
                .values_mut()
                .filter_map(|m| {
                    m.available = false;
                    m.events.clone()
                })
                .collect::<Vec<_>>()
        };
        let source = self.lock().generation.to_string();
        let broker = self.clone();
        let guard = OwnedTask {
            broker: broker.clone(),
            action: action.clone(),
            finished: false,
        };
        let value = json!({"kind":"pending","action":action,"sequence":sequence.to_string()});
        tokio::spawn(async move {
            // Establish native task ownership before invoking any foreign sender.
            for channel in deliveries {
                let _ = broker.send(&channel,json!({"version":1,"kind":"invalidate","service":broker.service,"source":source}));
            }
            let result = broker
                .authority
                .operations
                .save_permitted(expected, settings, permit)
                .await;
            let durable = match result {
                Ok(SaveOutcome::Saved(snapshot)) => {
                    json!({"kind":"saved","snapshot":crate::wire::snapshot(&broker.authority.epoch,&snapshot)})
                }
                Ok(SaveOutcome::Conflict {
                    current,
                    read_error,
                    ..
                }) => {
                    json!({"kind":"conflict","current":current.map(|snapshot|crate::wire::snapshot(&broker.authority.epoch,&snapshot)),"readError":read_error.as_ref().map(|error|native_outcome(error))})
                }
                Err(error) => {
                    let kind = native_outcome(&error);
                    if matches!(error, RegistryError::OutcomeUnknown(_)) {
                        broker.invalidate(kind);
                    }
                    json!({"kind":kind})
                }
            };
            {
                let mut state = broker.lock();
                if let Some(r) = state.receipts.iter_mut().find(|r| r.action == action) {
                    r.durable = durable;
                }
            }
            broker.changed.notify_waiters();
            let may_refresh = broker.registry.is_service_valid() && !broker.lock().invalid;
            if may_refresh {
                let refreshed = broker
                    .bounded(
                        async {
                            enablement_catalog::capture(&broker.registry)
                                .await
                                .map_err(|_| fail("capture-failed"))
                        },
                        Instant::now() + PREPARE_TTL,
                    )
                    .await;
                match refreshed {
                    Ok(catalog) => {
                        if broker.validate_catalog_refresh(&catalog, None).is_err() {
                            broker.finish_action(&action, None, "unfinished");
                            guard.finish();
                            return;
                        }
                        let mut state = broker.lock();
                        state.revision = catalog.durable.stamp.revision().value().to_string();
                        state.catalog = Arc::new(catalog);
                        if let Ok(generation) = next(state.generation) {
                            state.generation = generation;
                        } else {
                            state.invalid = true;
                        }
                    }
                    Err(_) => {
                        broker.lock().invalid = true;
                    }
                }
            }
            broker.finish_action(&action, None, "unchanged");
            guard.finish();
        });
        Ok(value)
    }
}
fn authorize_locked(
    authority: &crate::policy::State,
    label: &str,
    session: &str,
    role: Role,
) -> Reply<()> {
    if authority.stopping
        || authority
            .windows
            .get(label)
            .is_none_or(|window| window.session != session || window.role != role)
    {
        return Err(fail("denied"));
    }
    Ok(())
}
pub(super) fn native_outcome(error: &RegistryError) -> &'static str {
    match error {
        RegistryError::OutcomeUnknown(outcome) => match outcome.kind {
            OutcomeUncertainty::Transaction => "transaction-outcome-unknown",
            OutcomeUncertainty::Completion => "completion-outcome-unknown",
            // Publication is a separate lifecycle operation, not a broker choice/settings write.
            OutcomeUncertainty::Publication => "outcome-unknown",
        },
        RegistryError::Conflict(_) => "conflict",
        RegistryError::LimitExceeded(_) => "known-refused",
        RegistryError::Unavailable(_) => "known-refused",
        _ => "known-failed",
    }
}
