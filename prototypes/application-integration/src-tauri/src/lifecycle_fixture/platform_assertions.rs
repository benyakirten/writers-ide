//! Independent checks of the two initial-workspace platform traces.
use super::{after, check_binding, elapsed, unique, CaseProof, Trace};

pub(super) fn selected(variant: &str) -> bool {
    matches!(variant, "l10-last-window" | "l10-fixture-quit")
}
const RECORDS: &[(&str, &str, &str)] = &[
    (
        "fixture-quit-scripted",
        "fixture-failpoint",
        "fixed native Quit through shared dispatcher; no menu callback claimed",
    ),
    (
        "fixture-quit-dispatched",
        "native-observation",
        "shared native Quit dispatcher accepted fixed fixture source",
    ),
    (
        "platform-idle-entered",
        "native-observation",
        "shared model entered Idle after final workspace cleanup",
    ),
    (
        "platform-idle-observation-start",
        "native-observation",
        "native UI acknowledgement: no live windows; released owner remains Idle",
    ),
    (
        "platform-idle-observation-complete",
        "native-observation",
        "native UI acknowledgement: no live windows; Idle retained for at least 5000 ms",
    ),
    (
        "platform-exit-permit-issued",
        "native-observation",
        "exact graceful model exit permit retained for finalization",
    ),
    (
        "platform-exit-permit-consumed",
        "native-observation",
        "exact graceful model exit permit consumed once after all native destruction",
    ),
];
const TERMINAL: &str = "fixture requests code 0 only after exact graceful model permit consumption";
pub(super) fn reject_additions(trace: &[Trace]) -> Result<(), String> {
    if trace
        .iter()
        .any(|entry| RECORDS.iter().any(|(kind, _, _)| entry.kind == *kind))
    {
        return Err("platform evidence in an unrelated case".into());
    }
    Ok(())
}
fn before(left: &Trace, right: &Trace) -> Result<(), String> {
    if super::super::wire::decimal(&left.sequence)? >= super::super::wire::decimal(&right.sequence)?
    {
        return Err("platform evidence reordered".into());
    }
    Ok(())
}
fn one<'a>(trace: &'a [Trace], kind: &str, origin: &str) -> Result<&'a Trace, String> {
    let entry = unique(trace, kind)?;
    if entry.origin != origin {
        return Err(format!("wrong source for {kind}"));
    }
    Ok(entry)
}
pub(super) fn case_proofs(variant: &str, trace: &[Trace]) -> Result<Vec<CaseProof>, String> {
    validate_case(variant, trace, false)?;
    let evidence: Vec<String> = trace
        .iter()
        .filter(|entry| entry.kind != "test-termination-permit")
        .map(|entry| entry.sequence.clone())
        .collect();
    Ok(super::super::required_assertions(variant)
        .iter()
        .map(|name| (*name, evidence.clone()))
        .collect())
}
pub(super) fn validate_assertion(
    variant: &str,
    name: &str,
    entries: &[&Trace],
) -> Result<(), String> {
    if !super::super::required_assertions(variant).contains(&name) {
        return Err("undefined platform assertion".into());
    }
    let trace: Vec<Trace> = entries.iter().map(|entry| (*entry).clone()).collect();
    validate_case(variant, &trace, false)
}
pub(super) fn validate_case(
    variant: &str,
    trace: &[Trace],
    terminal_required: bool,
) -> Result<(), String> {
    let idle = variant == "l10-last-window" && cfg!(target_os = "macos");
    let script = idle || variant == "l10-fixture-quit";
    for (index, entry) in trace.iter().enumerate() {
        if super::super::wire::decimal(&entry.sequence)? != (index + 1) as u64 {
            return Err("noncontiguous platform trace".into());
        }
        elapsed(entry)?;
    }
    for pair in trace.windows(2) {
        after(&pair[0], &pair[1], 0)?;
    }
    let accepted = one(trace, "accepted-fenced-generation", "application-report")?;
    if accepted.attempt.is_none()
        || accepted.generation != "1"
        || !super::super::wire::hex(&accepted.document, 32)
        || !super::super::wire::hex(accepted.attempt.as_deref().unwrap_or(""), 32)
    {
        return Err("platform acceptance must bind generation one".into());
    }
    let binding = one(trace, "workspace-close-bound", "native-observation")?;
    check_binding(&[accepted, binding])?;
    let close: super::super::replacement::CloseBinding =
        serde_json::from_str(&binding.detail).map_err(|_| "invalid close binding")?;
    let canonical = serde_json::to_string(&close).map_err(|_| "invalid close binding")?;
    let identities = [
        &close.service,
        &close.document,
        &close.request,
        &close.attempt,
        &close.fence,
    ];
    let distinct: std::collections::HashSet<_> = identities.iter().collect();
    if canonical != binding.detail
        || distinct.len() != 5
        || identities
            .iter()
            .any(|value| !super::super::wire::hex(value, 32))
        || close.document != accepted.document
        || Some(&close.attempt) != accepted.attempt.as_ref()
        || close.generation != "1"
    {
        return Err("noncanonical or foreign close binding".into());
    }
    let ready = one(trace, "workspace-ready", "application-report")?;
    let hash = one(trace, "generated-text-hash", "application-report")?;
    let decision = one(trace, "visible-decision", "native-observation")?;
    if !super::super::wire::hex(&hash.detail, 64)
        || hash.attempt.is_some()
        || ready.attempt.is_some()
        || elapsed(ready)? > 30_000
    {
        return Err("invalid initial readiness".into());
    }
    before(hash, ready)?;
    before(ready, binding)?;
    before(binding, decision)?;
    before(decision, accepted)?;
    check_binding(&[accepted, decision])?;
    let mut chain = vec![accepted];
    for (kind, origin) in [
        ("hidden", "native-observation"),
        ("consumer-complete", "application-report"),
        ("provider-complete", "application-report"),
        ("native-sentinel-started", "native-observation"),
        ("native-sentinel-joined", "native-observation"),
        ("native-sentinel-complete", "native-observation"),
        ("destroy-requested", "native-observation"),
    ] {
        chain.push(one(trace, kind, origin)?);
    }
    for pair in chain.windows(2) {
        before(pair[0], pair[1])?;
    }
    check_binding(&chain)?;
    if elapsed(chain[1])?.saturating_sub(elapsed(accepted)?) > 5000 {
        return Err("late hiding".into());
    }
    let returned = one(trace, "destroy-request-returned", "native-observation")?;
    let workspace_destroyed: Vec<_> = trace
        .iter()
        .filter(|entry| entry.kind == "destroyed" && entry.document == accepted.document)
        .collect();
    if workspace_destroyed.len() != 1
        || workspace_destroyed[0].origin != "native-hook"
        || returned.detail != super::DESTROY_REQUEST_SUCCEEDED
    {
        return Err("missing actual workspace destruction".into());
    }
    let destroyed = workspace_destroyed[0];
    let delivered = one(trace, "destroyed-delivered", "native-observation")?;
    check_binding(&[accepted, returned, destroyed, delivered])?;
    before(chain[7], returned)?;
    before(chain[7], destroyed)?;
    before(returned, delivered)?;
    before(destroyed, delivered)?;
    let issued = one(trace, "platform-exit-permit-issued", "native-observation")?;
    let consumed = one(trace, "platform-exit-permit-consumed", "native-observation")?;
    before(delivered, issued)?;
    before(issued, consumed)?;
    let mut allowed = std::collections::HashSet::new();
    for entry in [
        accepted, binding, ready, hash, decision, returned, destroyed, delivered,
    ] {
        allowed.insert(entry.sequence.as_str());
    }
    for entry in &chain {
        allowed.insert(entry.sequence.as_str());
    }
    for (kind, origin, detail) in RECORDS {
        let count = if kind.starts_with("platform-idle-") {
            usize::from(idle)
        } else if kind.starts_with("fixture-quit-") {
            usize::from(script)
        } else {
            1
        };
        let entries: Vec<_> = trace.iter().filter(|entry| entry.kind == *kind).collect();
        if entries.len() != count {
            return Err(format!("wrong cardinality for {kind}"));
        }
        for entry in entries {
            if entry.document != accepted.document {
                return Err(format!("foreign workspace document for {kind}"));
            }
            if entry.origin != *origin || entry.detail != *detail {
                return Err(format!("wrong closed platform detail for {kind}"));
            }
            allowed.insert(entry.sequence.as_str());
        }
    }
    let mut startup = Vec::new();
    for kind in ["creation-reserved", "creation-returned", "visible"] {
        let entries: Vec<_> = trace
            .iter()
            .filter(|entry| entry.kind == kind && entry.document == accepted.document)
            .collect();
        if entries.len() != 1
            || entries[0].origin != "native-observation"
            || entries[0].detail != "workspace"
            || entries[0].attempt.is_some()
        {
            return Err("extra or invalid workspace lifetime".into());
        }
        allowed.insert(entries[0].sequence.as_str());
        startup.push(entries[0]);
    }
    before(startup[0], startup[1])?;
    before(startup[1], startup[2])?;
    before(startup[2], hash)?;
    if variant == "l10-last-window" {
        let request = one(trace, "programmatic-close-request", "application-report")?;
        let veto = one(trace, "close-veto", "native-hook")?;
        if request.attempt.is_some() || veto.attempt.is_some() {
            return Err("close reused an attempt".into());
        }
        before(ready, request)?;
        before(request, veto)?;
        before(veto, binding)?;
        allowed.insert(request.sequence.as_str());
        allowed.insert(veto.sequence.as_str());
    }
    let requests: Vec<_> = trace
        .iter()
        .filter(|entry| entry.kind == "status-requested")
        .collect();
    if requests.len() > 1 {
        return Err("extra status request".into());
    }
    let mut status_document = None;
    if let Some(request) = requests.first() {
        check_binding(&[accepted, request])?;
        if request.origin != "native-observation" {
            return Err("wrong status source".into());
        }
        after(accepted, request, 5000)?;
        before(chain[1], request)?;
        allowed.insert(request.sequence.as_str());
        let reservation: Vec<_> = trace
            .iter()
            .filter(|entry| entry.kind == "creation-reserved" && entry.detail == "status")
            .collect();
        if reservation.len() != 1 || reservation[0].document == accepted.document {
            return Err("missing independent status".into());
        }
        let status = reservation[0];
        if !super::super::wire::hex(&status.document, 32) {
            return Err("invalid status document".into());
        }
        status_document = Some(status.document.as_str());
        let mut previous = *request;
        for (kind, origin) in [
            ("creation-reserved", "native-observation"),
            ("creation-returned", "native-observation"),
            ("visible", "native-observation"),
            ("status-ready", "application-report"),
            ("status-destroy-requested", "native-observation"),
        ] {
            let entries: Vec<_> = trace
                .iter()
                .filter(|entry| entry.kind == kind && entry.document == status.document)
                .collect();
            if entries.len() != 1 || entries[0].origin != origin {
                return Err("missing status barrier".into());
            }
            let entry = entries[0];
            check_binding(&[status, entry])?;
            if entry.attempt != accepted.attempt
                || entry.generation != "1"
                || (matches!(kind, "creation-reserved" | "creation-returned" | "visible")
                    && entry.detail != "status")
            {
                return Err("foreign status tuple".into());
            }
            before(previous, entry)?;
            if kind == "visible" && elapsed(entry)?.saturating_sub(elapsed(request)?) > 5000 {
                return Err("late status visibility".into());
            }
            allowed.insert(entry.sequence.as_str());
            previous = entry;
        }
        before(delivered, previous)?;
        for (kind, origin) in [
            ("status-destroy-request-returned", "native-observation"),
            ("destroyed", "native-hook"),
        ] {
            let entries: Vec<_> = trace
                .iter()
                .filter(|entry| entry.kind == kind && entry.document == status.document)
                .collect();
            if entries.len() != 1 || entries[0].origin != origin {
                return Err("missing actual status destruction".into());
            }
            check_binding(&[status, entries[0]])?;
            before(previous, entries[0])?;
            before(entries[0], consumed)?;
            if idle {
                before(
                    entries[0],
                    unique(trace, "platform-idle-observation-start")?,
                )?;
            }
            allowed.insert(entries[0].sequence.as_str());
        }
    }
    if idle {
        let entered = unique(trace, "platform-idle-entered")?;
        let start = unique(trace, "platform-idle-observation-start")?;
        let complete = unique(trace, "platform-idle-observation-complete")?;
        before(delivered, entered)?;
        before(entered, start)?;
        before(start, complete)?;
        after(start, complete, 5000)?;
        before(complete, unique(trace, "fixture-quit-scripted")?)?;
    }
    if script {
        let scripted = unique(trace, "fixture-quit-scripted")?;
        let dispatched = unique(trace, "fixture-quit-dispatched")?;
        before(scripted, dispatched)?;
        if idle {
            before(dispatched, issued)?;
        } else {
            before(ready, scripted)?;
            before(dispatched, binding)?;
        }
        if !idle && (scripted.attempt.is_some() || dispatched.attempt.is_some()) {
            return Err("pre-decision Quit has attempt".into());
        }
    }
    let terminal: Vec<_> = trace
        .iter()
        .filter(|entry| entry.kind == "test-termination-permit")
        .collect();
    if terminal.len() > 1 || (terminal_required && terminal.len() != 1) {
        return Err("missing or duplicate terminal permit".into());
    }
    if let Some(end) = terminal.first() {
        if end.origin != "fixture-failpoint"
            || end.detail != TERMINAL
            || trace
                .last()
                .is_none_or(|last| last.sequence != end.sequence)
        {
            return Err("invalid terminal boundary".into());
        }
        before(consumed, end)?;
        allowed.insert(end.sequence.as_str());
    }
    if elapsed(trace.last().ok_or("empty platform trace")?)?.saturating_sub(elapsed(ready)?)
        > 120_000
    {
        return Err("armed deadline exceeded".into());
    }
    for entry in trace {
        if entry.kind == "focus-changed" {
            if entry.origin != "native-hook"
                || !matches!(entry.detail.as_str(), "focused" | "unfocused")
                || (entry.document != accepted.document
                    && Some(entry.document.as_str()) != status_document)
            {
                return Err("foreign focus observation".into());
            }
        } else if entry.kind == "exit-source-gate-retained" {
            if entry.origin != "native-observation"
                || entry.detail != "source unclassified; code=None is not explicit Quit"
            {
                return Err("invalid unclassified exit veto observation".into());
            }
            check_binding(&[accepted, entry])?;
            before(accepted, entry)?;
        } else if !allowed.contains(entry.sequence.as_str()) {
            return Err(format!("unexpected platform record: {}", entry.kind));
        }
        if entry.document == accepted.document {
            let before_binding = super::super::wire::decimal(&entry.sequence)?
                < super::super::wire::decimal(&binding.sequence)?;
            let expected_attempt = if before_binding {
                None
            } else {
                accepted.attempt.as_ref()
            };
            // Workspace registration and initial native focus may precede Changed.
            let initial = super::super::wire::decimal(&entry.sequence)?
                < super::super::wire::decimal(&hash.sequence)?;
            if entry.attempt.as_ref() != expected_attempt
                || (entry.generation != "1" && !(initial && entry.generation == "0"))
            {
                return Err("platform workspace tuple changed".into());
            }
        } else if Some(entry.document.as_str()) != status_document
            || entry.attempt != accepted.attempt
            || entry.generation != "1"
        {
            return Err("extra workspace or foreign status".into());
        }
    }
    Ok(())
}
