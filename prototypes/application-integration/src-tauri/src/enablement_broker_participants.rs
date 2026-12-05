use super::*;
struct ObservationAttempt<'a> {
    broker: &'a EnablementBroker,
    label: &'a str,
    session: &'a str,
    attachment: String,
    generation: Option<i64>,
    complete: bool,
}
impl Drop for ObservationAttempt<'_> {
    fn drop(&mut self) {
        if self.complete {
            return;
        }
        let mut state = self.broker.lock();
        if let Some(member) = state.members.get_mut(self.label).filter(|m| {
            m.session == self.session && m.attachment.as_ref() == Some(&self.attachment)
        }) {
            if self
                .generation
                .is_some_and(|generation| generation < member.generation)
            {
                return;
            }
            member.available = false;
            member.observation_fault = true;
            if let Some(generation) = self.generation {
                member.generation = member.generation.max(generation);
            }
            if let Some(prepared) = &mut member.prepared {
                prepared.accepted = Some(false);
            }
            state.review = None;
            state.dirty = true;
        }
        drop(state);
        self.broker.changed.notify_waiters();
    }
}
impl EnablementBroker {
    pub(super) fn attach(
        &self,
        label: &str,
        session: &str,
        role: Role,
        events: Option<Channel<String>>,
    ) -> Reply<Value> {
        if role == Role::Manager {
            let state = self.lock();
            self.usable(&state)?;
            return Ok(
                json!({"version":1,"service":self.service,"catalogId":state.catalog.catalog_id,"source":state.generation.to_string(),"revision":state.revision,"base":state.catalog.planning,"nextActionSequence":next(*state.manager_highwater.get(session).ok_or_else(||fail("unregistered"))?)?.to_string()}),
            );
        }
        let events = Arc::new(events.ok_or_else(|| fail("events-required"))?);
        let (value, old) = {
            let mut state = self.lock();
            self.usable(&state)?;
            let source = state.generation.to_string();
            let revision = state.revision.clone();
            let catalog = state.catalog.clone();
            state.review = None;
            let member = state
                .members
                .get_mut(label)
                .filter(|m| m.session == session)
                .ok_or_else(|| fail("unregistered"))?;
            let next_status = next(member.status_sequence)?;
            let old = member.events.replace(events);
            member.status_sequence = next_status;
            member.status_deadline = Instant::now() + REPORT_TTL;
            member.observed_attachment = None;
            member.refresh_required = true;
            member.retirement_generation = None;
            member.retire_acked = None;
            let attachment = random_marker();
            member.attachment = Some(attachment.clone());
            member.attachment_retired = false;
            member.available = false;
            member.lease = Instant::now() + Duration::from_secs(30);
            member.initial_deadline = Instant::now() + REPORT_TTL;
            // A new attachment never inherits usable preparation. Issued high-water remains.
            if let Some(prepared) = &mut member.prepared {
                // Reattachment suppresses old delivery, not the admitted native
                // write or an entered callback. Retire only at action completion.
                prepared.accepted = Some(false);
            }
            let challenge = random_marker();
            member.sync_challenge = Some(challenge.clone());
            member.sync_expected = member.synchronized;
            let value = json!({"version":1,"service":self.service,"document":label,"attachment":attachment,"catalogId":catalog.catalog_id,"source":source,"revision":revision,"base":catalog.planning,
                "retireThrough":{"challenge":challenge,"expectedHighwater":member.sync_expected.to_string(),"retiredThrough":member.retired.to_string()},"issued":member.issued.to_string(),"execution":member.prepared.as_ref().map(|p|json!({"action":p.action,"sequence":p.sequence.to_string(),"attachment":p.attachment,"dispatched":p.dispatched})),"openings":member.tickets.iter().map(|(id,t)|json!({"ticket":id,"sequence":t.sequence.to_string(),"project":t.project,"opening":t.opening,"state":t.state})).collect::<Vec<_>>(),"statusSequence":member.status_sequence.to_string(),"nextOpeningSequence":next(member.structural)?.to_string(),"leaseMs":30000,"fenceMs":5000});
            (value, old)
        };
        self.dispose_foreign(old)?;
        Ok(value)
    }
    fn member<'a>(
        &self,
        state: &'a mut BrokerState,
        label: &str,
        session: &str,
        attachment: &str,
    ) -> Reply<&'a mut Member> {
        state
            .members
            .get_mut(label)
            .filter(|m| m.session == session && m.attachment.as_deref() == Some(attachment))
            .ok_or_else(|| fail("stale-attachment"))
    }
    pub(super) fn participant(
        &self,
        label: &str,
        session: &str,
        operation: Operation,
    ) -> Reply<Value> {
        // Declared before the state guard so validation failure releases the mutex
        // before retiring the last known healthy transport state.
        let mut observation_attempt = match &operation {
            Operation::Observe {
                attachment,
                observation,
            } => Some(ObservationAttempt {
                broker: self,
                label,
                session,
                attachment: attachment.clone(),
                generation: counter(&observation.generation).ok(),
                complete: false,
            }),
            _ => None,
        };
        let mut state = self.lock();
        let value = match operation {
            Operation::Synchronize { attachment } => {
                self.usable(&state)?;
                let source = state.generation.to_string();
                let revision = state.revision.clone();
                let catalog = state.catalog.clone();
                let member = self.member(&mut state, label, session, &attachment)?;
                if member.attachment_retired {
                    return Err(fail("attachment-retired"));
                }
                if member.prepared.is_none()
                    && member.sync_challenge.is_some()
                    && member.sync_expected != member.synchronized
                {
                    member.sync_challenge = Some(random_marker());
                    member.sync_expected = member.synchronized;
                }
                json!({"version":1,"kind":"synchronized","service":self.service,"document":label,"attachment":attachment,"source":source,"revision":revision,"catalogId":catalog.catalog_id,"base":catalog.planning,
                    "retireThrough":{"challenge":member.sync_challenge,"expectedHighwater":member.sync_expected.to_string(),"retiredThrough":member.retired.to_string()},"openings":member.tickets.iter().map(|(id,t)|json!({"ticket":id,"sequence":t.sequence.to_string(),"project":t.project,"opening":t.opening,"state":t.state})).collect::<Vec<_>>(),"nextOpeningSequence":next(member.structural)?.to_string()})
            }
            Operation::Renew {
                attachment,
                challenge,
            } => {
                crate::wire::challenge(&challenge)?;
                self.usable(&state)?;
                let member = self.member(&mut state, label, session, &attachment)?;
                if member.attachment_retired || Instant::now() >= member.lease {
                    return Err(fail("lease-expired"));
                }
                member.lease = Instant::now() + Duration::from_secs(30);
                json!({"version":1,"service":self.service,"attachment":attachment,"challenge":challenge,"valid":true,"leaseMs":30000})
            }
            Operation::Observe {
                attachment,
                observation,
            } => {
                self.usable(&state)?;
                let generation = counter(&observation.generation)?;
                let highwater = counter(&observation.highwater)?;
                counter(&observation.revision)?;
                counter(&observation.source)?;
                if observation.instances.len() > 16 || observation.openings.len() > 2 {
                    return Err(fail("population-limit"));
                }
                let bytes = protocol::encoded_len(&observation, OBSERVATION_CAP)?;
                if Self::retained(&state)?.saturating_add(bytes) > NORMAL_CAP {
                    return Err(fail("encoded-budget"));
                }
                let current = observation.source == state.generation.to_string()
                    && observation.revision == state.revision
                    && observation.catalog == state.catalog.catalog_id;
                let lane = state.lane.is_some();
                let durable_known = observation.owned_action.as_ref().is_some_and(|action| {
                    state.receipts.iter().any(|r| {
                        r.action == *action
                            && r.admission == "admitted"
                            && matches!(r.durable["kind"].as_str(), Some("saved" | "not-needed"))
                    })
                });
                let member = self.member(&mut state, label, session, &attachment)?;
                if member.attachment_retired
                    || Instant::now() >= member.lease
                    || (member.observed_attachment != member.attachment
                        && Instant::now() >= member.initial_deadline)
                {
                    member.attachment_retired = true;
                    return Err(fail("attachment-retired"));
                }
                if generation < member.generation
                    || member
                        .retirement_generation
                        .is_some_and(|before| generation <= before)
                    || (member.observation_fault && generation <= member.generation)
                    || highwater > member.issued
                    || highwater < member.synchronized
                {
                    return Err(fail("stale-observation"));
                }
                if let Some(old) = &member.observation {
                    if generation == member.generation && **old != observation {
                        return Err(fail("generation-reused"));
                    }
                    preserve_history(old, &observation)?;
                    if generation == member.generation
                        && **old == observation
                        && member.available
                        && current
                    {
                        if let Some(attempt) = &mut observation_attempt {
                            attempt.complete = true;
                        }
                        return Ok(json!({"kind":"observed","current":true}));
                    }
                }
                let mut openings = std::collections::BTreeSet::new();
                for opening in &observation.openings {
                    let ticket = member
                        .tickets
                        .get(&opening.ticket)
                        .ok_or_else(|| fail("unknown-opening"))?;
                    if ticket.state != OpeningState::Live
                        || ticket.opening.as_deref() != Some(&opening.opening)
                        || ticket.project != opening.project
                        || !openings.insert(&opening.opening)
                    {
                        return Err(fail("incomplete-opening"));
                    }
                }
                if observation.openings.len() != member.tickets.len()
                    || member
                        .tickets
                        .values()
                        .any(|t| t.state != OpeningState::Live)
                {
                    return Err(fail("incomplete-opening"));
                }
                let mut instance_ids = std::collections::BTreeSet::new();
                for instance in &observation.instances {
                    validate_instance(instance)?;
                    if !instance_ids.insert(identity(instance).to_string()) {
                        return Err(fail("duplicate-instance"));
                    }
                    if instance["windowId"] != label {
                        return Err(fail("foreign-instance"));
                    }
                    if !instance["openingId"].is_null()
                        && !observation.openings.iter().any(|o| {
                            instance["openingId"] == o.opening && instance["projectId"] == o.project
                        })
                    {
                        return Err(fail("foreign-instance"));
                    }
                }
                let executing_progress = durable_known
                    && member.prepared.as_ref().is_some_and(|p| {
                        p.dispatched
                            && p.accepted == Some(true)
                            && observation.owned_action.as_deref() == Some(&p.action)
                            && p.attachment == attachment
                    });
                let expected_progress = current
                    && observation.owned_action.is_some()
                    && (executing_progress
                        || (observation.owned_action == member.last_action
                            && member.prepared.is_none()));
                if observation.owned_action.is_some() && !expected_progress {
                    return Err(fail("unknown-owned-progress"));
                }
                let changed = generation != member.generation;
                if changed && !expected_progress {
                    if let Some(p) = &mut member.prepared {
                        p.accepted = Some(false);
                    }
                }
                member.generation = generation;
                member.observation_fault = false;
                member.refresh_required = false;
                member.retirement_generation = None;
                member.synchronized = highwater;
                member.available = current
                    && observation.planning_current
                    && observation.recorder_healthy
                    && !observation.entered
                    && member.sync_challenge.is_none()
                    && member.status_acked == member.status_sequence
                    && highwater == member.retired
                    && Instant::now() < member.lease;
                if lane {
                    member.available = false;
                }
                member.observed_attachment = Some(attachment);
                member.observation = Some(Arc::new(observation));
                if member.available {
                    member.last_action = None;
                }
                if changed {
                    state.review = None;
                    if !expected_progress {
                        state.dirty = true;
                    }
                }
                json!({"kind":"observed","current":current})
            }
            Operation::PrepareAck {
                attachment,
                action,
                sequence,
                generation,
                accepted,
            } => {
                let sequence = counter(&sequence)?;
                let generation = counter(&generation)?;
                let member = self.member(&mut state, label, session, &attachment)?;
                let prepared = member
                    .prepared
                    .as_mut()
                    .filter(|p| {
                        p.action == action
                            && p.sequence == sequence
                            && p.attachment == attachment
                            && p.generation == generation
                    })
                    .ok_or_else(|| fail("stale-prepare"))?;
                if member.attachment_retired
                    || Instant::now() >= prepared.deadline
                    || !member.available
                {
                    return Err(fail("prepare-expired"));
                }
                if prepared.accepted.is_some_and(|old| old != accepted) {
                    return Err(fail("ack-mismatch"));
                }
                prepared.accepted = Some(accepted);
                member.synchronized = sequence;
                json!({"kind":"prepareRecorded"})
            }
            Operation::Applied {
                attachment,
                action,
                sequence,
                source,
                revision,
                report,
            } => {
                let sequence = counter(&sequence)?;
                if source != state.generation.to_string() || revision != state.revision {
                    return Err(fail("stale-source"));
                }
                let report_bytes = protocol::encoded_len(&report, RESULT_CAP)?;
                if Self::retained(&state)?.saturating_add(report_bytes) > NORMAL_CAP {
                    let member = self.member(&mut state, label, session, &attachment)?;
                    member.available = false;
                    if let Some(prepared) = &mut member.prepared {
                        prepared.accepted = Some(false);
                    }
                    drop(state);
                    self.changed.notify_waiters();
                    return Err(fail("encoded-budget"));
                }
                let durable_known = state.receipts.iter().any(|r| {
                    r.action == action
                        && ["saved", "not-needed"]
                            .contains(&r.durable["kind"].as_str().unwrap_or(""))
                        && r.completed.is_none()
                });
                if !durable_known {
                    return Err(fail("stale-application"));
                }
                let member = self.member(&mut state, label, session, &attachment)?;
                let p = member
                    .prepared
                    .as_mut()
                    .filter(|p| {
                        p.action == action
                            && p.sequence == sequence
                            && p.attachment == attachment
                            && p.accepted == Some(true)
                            && p.dispatched
                            && !member.attachment_retired
                    })
                    .ok_or_else(|| fail("stale-application"))?;
                if p.report_deadline
                    .is_none_or(|deadline| Instant::now() >= deadline)
                {
                    return Err(fail("application-expired"));
                }
                validate_report(&p.targets, &report)?;
                if let Some(old) = &p.applied {
                    if protocol::encode(old, RESULT_CAP)? != protocol::encode(&report, RESULT_CAP)?
                    {
                        return Err(fail("ack-mismatch"));
                    }
                } else {
                    p.applied = Some(report);
                }
                json!({"kind":"applicationRecorded"})
            }
            Operation::StatusAck {
                attachment,
                sequence,
            } => {
                let sequence = counter(&sequence)?;
                let member = self.member(&mut state, label, session, &attachment)?;
                if member.attachment_retired
                    || sequence != member.status_sequence
                    || (sequence != member.status_acked && Instant::now() >= member.status_deadline)
                {
                    return Err(fail("stale-status"));
                }
                member.status_acked = sequence;
                json!({"kind":"statusRecorded"})
            }
            Operation::RetireAck {
                attachment,
                challenge,
                highwater,
            } => {
                let highwater = counter(&highwater)?;
                let member = self.member(&mut state, label, session, &attachment)?;
                if member
                    .retire_acked
                    .as_ref()
                    .is_some_and(|(old, value)| old == &challenge && *value == highwater)
                {
                    return Ok(json!({"kind":"retired","highwater":highwater.to_string()}));
                }
                if member.sync_challenge.as_deref() != Some(&challenge)
                    || member.synchronized != member.sync_expected
                    || (member.retired > 0
                        && (member.observed_attachment.as_deref() != Some(&attachment)
                            || member.refresh_required))
                    || highwater != member.retired
                    || member.observation.as_ref().is_some_and(|o| o.entered)
                    || member.prepared.is_some()
                {
                    return Err(fail("retirement-refused"));
                }
                if member.generation == i64::MAX {
                    return Err(fail("counter-exhausted"));
                }
                member.synchronized = highwater;
                member.retire_acked = Some((challenge, highwater));
                member.sync_challenge = None;
                member.retirement_generation = Some(member.generation);
                member.refresh_required = true;
                member.available = false;
                json!({"kind":"retired","highwater":highwater.to_string()})
            }
            Operation::Release { attachment } => {
                let member = self.member(&mut state, label, session, &attachment)?;
                member.available = false;
                if let Some(p) = &mut member.prepared {
                    p.accepted = Some(false);
                }
                state.review = None;
                state.dirty = true;
                json!({"kind":"released"})
            }
            Operation::OpeningReserve {
                attachment,
                sequence,
                project,
            } => {
                self.usable(&state)?;
                if state.lane.is_some() {
                    return Err(fail("busy"));
                }
                state
                    .catalog
                    .project(&project)
                    .map_err(|_| fail("unknown-project"))?;
                let sequence = counter(&sequence)?;
                let member = self.member(&mut state, label, session, &attachment)?;
                if let Some((ticket, existing)) =
                    member.tickets.iter().find(|(_, t)| t.sequence == sequence)
                {
                    if existing.project != project {
                        return Err(fail("payload-mismatch"));
                    }
                    return Ok(
                        json!({"kind":"openingReserved","ticket":ticket,"sequence":sequence.to_string()}),
                    );
                }
                if sequence <= member.structural {
                    return Err(fail("opening-result-expired"));
                }
                if !member.available
                    || member.tickets.len() >= 2
                    || sequence != next(member.structural)?
                {
                    return Err(fail("opening-refused"));
                }
                member.structural = sequence;
                let ticket = random_marker();
                member.tickets.insert(
                    ticket.clone(),
                    Ticket {
                        sequence,
                        project,
                        opening: None,
                        state: OpeningState::Initializing,
                        deadline: Instant::now() + REPORT_TTL,
                    },
                );
                member.available = false;
                state.review = None;
                json!({"kind":"openingReserved","ticket":ticket,"sequence":sequence.to_string()})
            }
            Operation::OpeningUpdate {
                attachment,
                ticket,
                state: desired,
                opening,
                reference_closed,
                definitions_removed,
            } => {
                let busy = state.lane.is_some();
                state.review = None;
                state.dirty = true;
                let member = self.member(&mut state, label, session, &attachment)?;
                member.available = false;
                if let Some(prepared) = &mut member.prepared {
                    prepared.accepted = Some(false);
                }
                let entry = member
                    .tickets
                    .get_mut(&ticket)
                    .ok_or_else(|| fail("retired-ticket"))?;
                if desired == OpeningState::Live {
                    if busy
                        || member.attachment_retired
                        || ![OpeningState::Initializing, OpeningState::Live].contains(&entry.state)
                        || (entry.state == OpeningState::Initializing
                            && Instant::now() >= entry.deadline)
                        || opening
                            .as_ref()
                            .is_none_or(|id| id.is_empty() || id.len() > 256)
                        || entry
                            .opening
                            .as_ref()
                            .is_some_and(|old| Some(old) != opening.as_ref())
                    {
                        return Err(fail("opening-refused"));
                    }
                    entry.opening = opening;
                    entry.state = desired;
                } else if desired == OpeningState::Closed {
                    if !reference_closed || !definitions_removed {
                        entry.state = OpeningState::CleanupFailed;
                        return Err(fail("cleanup-incomplete"));
                    }
                    member.tickets.remove(&ticket);
                } else if matches!(desired, OpeningState::Closing | OpeningState::CleanupFailed) {
                    entry.state = desired;
                } else {
                    return Err(fail("opening-transition"));
                }
                member.available = false;
                if let Some(p) = &mut member.prepared {
                    p.accepted = Some(false);
                }
                state.review = None;
                state.dirty = true;
                json!({"kind":"openingUpdated","ticket":ticket})
            }
            _ => return Err(fail("denied")),
        };
        if let Some(attempt) = &mut observation_attempt {
            attempt.complete = true;
        }
        drop(state);
        self.changed.notify_waiters();
        Ok(value)
    }
}
pub(super) fn identity(value: &Value) -> Value {
    json!({"packageId":value["packageId"],"componentId":value["componentId"],"projectId":value["projectId"],"windowId":value["windowId"],"openingId":value["openingId"]})
}
fn preserve_history(old: &Observation, new: &Observation) -> Reply<()> {
    for previous in &old.instances {
        let remains = previous["openingId"].is_null()
            || new
                .openings
                .iter()
                .any(|o| previous["openingId"] == o.opening);
        if remains
            && !new
                .instances
                .iter()
                .any(|v| identity(v) == identity(previous))
        {
            return Err(fail("lost-instance-history"));
        }
        if let Some(current) = new
            .instances
            .iter()
            .find(|v| identity(v) == identity(previous))
        {
            if previous["history"]["setup"] == "failed" && current["history"]["setup"] == "not-run"
            {
                return Err(fail("lost-setup-history"));
            }
            if previous["history"]["blocked"] == true && current["history"]["blocked"] != true {
                return Err(fail("lost-blockage-history"));
            }
        }
    }
    Ok(())
}
fn validate_instance(value: &Value) -> Reply<()> {
    let fields = [
        "packageId",
        "componentId",
        "projectId",
        "windowId",
        "openingId",
        "status",
        "activationId",
        "unavailableRequiredPublications",
        "history",
    ];
    let object = value.as_object().ok_or_else(|| fail("invalid-instance"))?;
    if object.len() != fields.len() || fields.iter().any(|f| !object.contains_key(*f)) {
        return Err(fail("invalid-instance"));
    }
    for field in ["packageId", "componentId", "windowId"] {
        if value[field]
            .as_str()
            .is_none_or(|s| s.is_empty() || s.len() > 514)
        {
            return Err(fail("invalid-instance"));
        }
    }
    for field in ["projectId", "openingId", "activationId"] {
        if !value[field].is_null()
            && value[field]
                .as_str()
                .is_none_or(|s| s.is_empty() || s.len() > 256)
        {
            return Err(fail("invalid-instance"));
        }
    }
    let history = value["history"]
        .as_object()
        .ok_or_else(|| fail("invalid-history"))?;
    if history.len() != 2
        || !value["history"]["blocked"].is_boolean()
        || !["not-run", "succeeded", "failed"]
            .contains(&value["history"]["setup"].as_str().unwrap_or(""))
    {
        return Err(fail("invalid-history"));
    }
    if !["active", "inactive", "failed"].contains(&value["status"].as_str().unwrap_or("")) {
        return Err(fail("invalid-instance"));
    }
    if value["status"] == "active" {
        if value["activationId"].is_null() || value["history"]["setup"] != "succeeded" {
            return Err(fail("invalid-instance"));
        }
    } else if !value["activationId"].is_null() {
        return Err(fail("invalid-instance"));
    }
    let publications = value["unavailableRequiredPublications"]
        .as_array()
        .ok_or_else(|| fail("invalid-publication"))?;
    if publications.len() > 64 {
        return Err(fail("invalid-publication"));
    }
    for publication in publications {
        if publication.as_object().is_none_or(|o| o.len() != 2)
            || ["alias", "activationId"].iter().any(|f| {
                publication[*f]
                    .as_str()
                    .is_none_or(|s| s.is_empty() || s.len() > 256)
            })
        {
            return Err(fail("invalid-publication"));
        }
    }
    Ok(())
}
fn validate_report(targets: &Value, report: &ApplicationReport) -> Reply<()> {
    let targets = targets.as_array().ok_or_else(|| fail("invalid-report"))?;
    if targets.len() != report.instances.len() || report.instances.len() > 16 {
        return Err(fail("invalid-report"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for result in &report.instances {
        let id = identity(result);
        let fields = [
            "packageId",
            "componentId",
            "projectId",
            "windowId",
            "openingId",
            "outcome",
            "observed",
        ];
        if result
            .as_object()
            .is_none_or(|o| o.len() != fields.len() || fields.iter().any(|f| !o.contains_key(*f)))
        {
            return Err(fail("invalid-report"));
        }
        let unavailable = matches!(result["outcome"].as_str(), Some("unfinished" | "departed"));
        if report.complete && unavailable {
            return Err(fail("invalid-report"));
        }
        if result["observed"].is_null() {
            if !unavailable {
                return Err(fail("invalid-report"));
            }
        } else {
            validate_instance(&result["observed"])?;
            if identity(&result["observed"]) != id {
                return Err(fail("invalid-report"));
            }
            if (result["outcome"] == "started" && result["observed"]["status"] != "active")
                || (result["outcome"] == "stopped" && result["observed"]["status"] == "active")
                || (result["outcome"] == "own-setup-failed"
                    && result["observed"]["history"]["setup"] != "failed")
            {
                return Err(fail("invalid-report"));
            }
        }
        if !targets.iter().any(|t| identity(t) == id)
            || !seen.insert(id.to_string())
            || ![
                "unchanged",
                "started",
                "stopped",
                "blocked",
                "own-setup-failed",
                "departed",
                "unfinished",
            ]
            .contains(&result["outcome"].as_str().unwrap_or(""))
        {
            return Err(fail("invalid-report"));
        }
    }
    Ok(())
}
