//! Independent raw-trace validation. Assertion booleans cannot waive an obligation.
use super::{
    replacement::{self, CloseBinding, RegistrationDetail, ReplayDetail},
    report::Trace,
    wire,
};
use std::collections::{BTreeMap, BTreeSet};

const QUIT_RECORDS: &[(&str, u8)] = &[
    ("replacement-show-ready", 1),
    ("replacement-show-dispatch-started", 2),
    ("show-completion-held", 2),
    ("replacement-show-dispatch-refused", 3),
    ("replacement-abort-requested", 4),
    ("replacement-abort-delivered", 4),
    ("quit-race-retained", 2),
    ("shown-quit-close-requested", 5),
    ("replacement-consent-issued", 5),
    ("replacement-consent-observed", 5),
    ("replacement-consent-cancelled", 0),
    ("show-completion-withheld", 6),
    ("quit-race-reopen-refused", 6),
];
fn validate_quit_cardinalities(variant: &str, trace: &[Trace]) -> Result<(), String> {
    let race = replacement::quit_race(variant);
    let show = variant.starts_with("l09-show-");
    for (kind, rule) in QUIT_RECORDS {
        let expected = race
            && match rule {
                1 => show || variant == "l09-before-show",
                2 => show,
                3 => variant == "l09-before-show",
                4 => !show,
                5 => variant == "l09-show-success",
                6 => variant == "l09-show-uncertain",
                _ => false,
            };
        count(trace, kind, usize::from(expected))?;
    }
    Ok(())
}
fn validate_quit_case(
    variant: &str,
    trace: &[Trace],
    predecessor: &CloseBinding,
    bindings: &BTreeMap<String, CloseBinding>,
    statuses: &[String],
) -> Result<(), String> {
    if trace.len() > 512 {
        return Err("Quit trace budget exceeded".into());
    }
    for entry in trace {
        let encoded = serde_json::to_vec(entry).map_err(|_| "Quit trace encoding failed")?;
        if encoded.len() > 2048 {
            return Err("Quit trace entry budget exceeded".into());
        }
    }
    let registrations = records(trace, "workspace-registered");
    let child = registrations[1];
    let detail: RegistrationDetail = canonical(&child.detail)?;
    let old_ids = [
        &predecessor.service,
        &predecessor.document,
        &predecessor.request,
        &predecessor.attempt,
        &predecessor.fence,
    ];
    if child.origin != "native-observation"
        || detail.predecessor.as_ref() != Some(predecessor)
        || !wire::hex(&detail.service, 32)
        || detail.service == child.document
        || old_ids.contains(&&detail.service)
        || old_ids.contains(&&child.document)
    {
        return Err("invalid Quit candidate lineage".into());
    }
    tuple(child, &child.document, None, "0")?;
    let scoped: Vec<_> = trace
        .iter()
        .filter(|entry| entry.document == child.document)
        .cloned()
        .collect();
    let previous: Vec<_> = trace
        .iter()
        .filter(|entry| entry.document == predecessor.document)
        .cloned()
        .collect();
    let status: Vec<_> = trace
        .iter()
        .filter(|entry| entry.document == statuses[0])
        .cloned()
        .collect();
    let reopen = records(trace, "fixture-reopen-injected")
        .into_iter()
        .find(|entry| entry.detail == "fixed native Reopen stimulus; not an OS route")
        .ok_or("missing initial Reopen")?;
    if wire::decimal(&one(&previous, "status-requested")?.elapsed_ms)?
        .saturating_sub(wire::decimal(&reopen.elapsed_ms)?)
        > 100
    {
        return Err("Reopen status effect was not immediate".into());
    }
    before(one(&previous, "destroyed-delivered")?, child)?;
    before(one(&status, "status-readonly")?, child)?;
    let built = one(&scoped, "replacement-build-returned-hidden")?;
    tuple(built, &child.document, None, "0")?;
    before(one(&scoped, "creation-returned")?, built)?;
    for entry in trace {
        let workspace_kind = matches!(
            entry.kind.as_str(),
            "workspace-registered"
                | "workspace-close-bound"
                | "generated-text-hash"
                | "workspace-ready"
                | "close-veto"
                | "visible-decision"
                | "accepted-fenced-generation"
                | "hidden"
                | "consumer-complete"
                | "provider-complete"
                | "native-sentinel-started"
                | "native-sentinel-joined"
                | "native-sentinel-complete"
                | "destroy-requested"
                | "destroy-request-returned"
                | "destroyed-delivered"
                | "status-requested"
        );
        let status_kind = matches!(
            entry.kind.as_str(),
            "status-ready"
                | "status-readonly"
                | "status-destroy-requested"
                | "status-destroy-request-returned"
        );
        if (workspace_kind && statuses.contains(&entry.document))
            || (status_kind && !statuses.contains(&entry.document))
        {
            return Err("evidence attributed to wrong native role".into());
        }
        if entry.kind == "replacement-start-granted" {
            return Err("Quit race granted managed starts".into());
        }
    }
    let initial_visible = one(&previous, "visible")?;
    if initial_visible.origin != "native-observation" || initial_visible.detail != "workspace" {
        return Err("initial workspace visibility not observed".into());
    }
    tuple(initial_visible, &predecessor.document, None, "0")?;
    before(one(&previous, "creation-returned")?, initial_visible)?;
    before(initial_visible, one(&previous, "generated-text-hash")?)?;
    let show = variant.starts_with("l09-show-");
    let success = variant == "l09-show-success";
    let uncertain = variant == "l09-show-uncertain";
    for kind in [
        "replacement-start-granted",
        "generated-text-hash",
        "workspace-ready",
        "close-veto",
    ] {
        count(&scoped, kind, 0)?;
    }
    for (kind, expected) in [
        ("replacement-created-delivered", true),
        ("replacement-ready-observed", variant != "l09-during-create"),
        ("replacement-admitted", show || variant == "l09-before-show"),
        ("replacement-show-requested", show),
        ("replacement-visible", show),
        ("replacement-shown-delivered", success),
    ] {
        if kind == "replacement-ready-observed" && !expected {
            if records(trace, kind).len() > 1 {
                return Err("duplicate inert readiness".into());
            }
        } else {
            count(trace, kind, usize::from(expected))?;
        }
        for entry in records(trace, kind) {
            tuple(entry, &child.document, None, "0")?;
        }
    }
    for (kind, _) in QUIT_RECORDS {
        if matches!(
            *kind,
            "replacement-consent-issued" | "replacement-consent-observed"
        ) {
            continue;
        }
        for entry in records(trace, kind) {
            tuple(entry, &child.document, None, "0")?;
        }
    }
    let held = records(trace, "replacement-gate-held")[1];
    let released = records(trace, "replacement-gate-released")[1];
    let quit = one(trace, "fixture-quit-injected")?;
    if held.detail != replacement::quit_gate(variant).unwrap() {
        return Err("wrong Quit target gate".into());
    }
    for entry in [held, released, quit] {
        tuple(entry, &child.document, None, "0")?;
    }
    before(built, held)?;
    before(held, quit)?;
    before(quit, released)?;
    let created = one(trace, "replacement-created-delivered")?;
    before(built, created)?;
    if variant == "l09-during-create" {
        before(released, created)?;
    } else {
        before(created, held)?;
        before(one(trace, "replacement-ready-observed")?, held)?;
    }
    if show || variant == "l09-before-show" {
        let admitted = one(trace, "replacement-admitted")?;
        before(created, admitted)?;
        before(one(trace, "replacement-ready-observed")?, admitted)?;
        before(admitted, one(trace, "replacement-show-ready")?)?;
        before(one(trace, "replacement-show-ready")?, held)?;
    }
    if show {
        let observations = records(&scoped, "visible");
        if observations.len() > 1 {
            return Err("duplicate real Show visibility".into());
        }
        for entry in observations {
            if entry.origin != "native-observation" || entry.detail != "workspace" {
                return Err("invalid real Show observation".into());
            }
            tuple(entry, &child.document, None, "0")?;
            before(one(trace, "replacement-show-requested")?, entry)?;
            before(entry, one(trace, "replacement-visible")?)?;
        }
        for pair in [
            [
                "replacement-show-ready",
                "replacement-show-dispatch-started",
            ],
            [
                "replacement-show-dispatch-started",
                "replacement-show-requested",
            ],
            ["replacement-show-requested", "replacement-visible"],
            ["replacement-visible", "show-completion-held"],
            ["show-completion-held", "replacement-gate-held"],
        ] {
            if pair[1] == "replacement-gate-held" {
                before(one(trace, pair[0])?, held)?;
            } else {
                before(one(trace, pair[0])?, one(trace, pair[1])?)?;
            }
        }
        before(released, one(trace, "quit-race-retained")?)?;
    } else {
        count(&scoped, "visible", 0)?;
        for kind in [
            "workspace-close-bound",
            "visible-decision",
            "accepted-fenced-generation",
            "hidden",
            "consumer-complete",
            "provider-complete",
            "native-sentinel-started",
            "native-sentinel-joined",
            "native-sentinel-complete",
            "destroyed-delivered",
            "status-requested",
        ] {
            count(&scoped, kind, 0)?;
        }
        if variant == "l09-before-show" {
            before(released, one(trace, "replacement-show-dispatch-refused")?)?;
            before(
                one(trace, "replacement-show-dispatch-refused")?,
                one(trace, "replacement-abort-requested")?,
            )?;
        }
        let requested = one(trace, "replacement-abort-requested")?;
        let request = one(&scoped, "destroy-requested")?;
        let returned = one(&scoped, "destroy-request-returned")?;
        let actual = one(&scoped, "destroyed")?;
        let delivered = one(trace, "replacement-abort-delivered")?;
        before(released, requested)?;
        before(created, requested)?;
        before(requested, request)?;
        before(request, returned)?;
        before(request, actual)?;
        before(returned, delivered)?;
        before(actual, delivered)?;
        for entry in [request, returned, actual] {
            tuple(entry, &child.document, None, "0")?;
        }
        if request.origin != "native-observation"
            || request.detail != "request only; completion is not destruction"
            || returned.origin != "native-observation"
            || returned.detail != super::assertions::DESTROY_REQUEST_SUCCEEDED
            || actual.origin != "native-hook"
            || actual.detail != "exact pre-registered native label"
        {
            return Err("abort lacks actual native destruction".into());
        }
    }
    if uncertain {
        before(
            one(trace, "quit-race-retained")?,
            one(trace, "show-completion-withheld")?,
        )?;
        let extra = records(trace, "fixture-reopen-injected")
            .into_iter()
            .find(|entry| entry.detail == replacement::EXTRA_SHOW_REOPEN)
            .ok_or("missing unresolved Show Reopen")?;
        tuple(extra, &child.document, None, "0")?;
        before(one(trace, "show-completion-withheld")?, extra)?;
        before(extra, one(trace, "quit-race-reopen-refused")?)?;
        for kind in [
            "workspace-close-bound",
            "visible-decision",
            "accepted-fenced-generation",
            "hidden",
            "consumer-complete",
            "provider-complete",
            "native-sentinel-started",
            "native-sentinel-joined",
            "native-sentinel-complete",
            "destroy-requested",
            "destroy-request-returned",
            "destroyed",
            "destroyed-delivered",
            "status-requested",
        ] {
            count(&scoped, kind, 0)?;
        }
    }
    let final_binding = if success {
        let binding = bindings
            .get(&child.document)
            .ok_or("missing fresh child consent binding")?;
        for value in [
            &binding.service,
            &binding.document,
            &binding.request,
            &binding.attempt,
            &binding.fence,
        ] {
            if old_ids.contains(&value) {
                return Err("borrowed predecessor consent identity".into());
            }
        }
        workspace_cleanup_mode(&scoped, binding, true)?;
        before(
            one(trace, "quit-race-retained")?,
            one(trace, "replacement-shown-delivered")?,
        )?;
        before(
            one(trace, "replacement-shown-delivered")?,
            one(trace, "shown-quit-close-requested")?,
        )?;
        before(
            one(trace, "shown-quit-close-requested")?,
            one(&status, "status-destroy-requested")?,
        )?;
        before(
            one(&status, "destroyed")?,
            one(&scoped, "workspace-close-bound")?,
        )?;
        binding
    } else {
        predecessor
    };
    if statuses.len() > 1 {
        if !success {
            return Err("unexpected child status".into());
        }
        let second: Vec<_> = trace
            .iter()
            .filter(|entry| entry.document == statuses[1])
            .cloned()
            .collect();
        status_proof(&second, final_binding, true)?;
        let request = one(&scoped, "status-requested")?;
        tuple(request, &child.document, Some(&final_binding.attempt), "0")?;
        let accepted = one(&scoped, "accepted-fenced-generation")?;
        before(accepted, request)?;
        if request.origin != "native-observation"
            || request.detail != "shared model effect; native scheduler or failure transition"
            || wire::decimal(&request.elapsed_ms)?
                .saturating_sub(wire::decimal(&accepted.elapsed_ms)?)
                < 5000
        {
            return Err("child status lacks native threshold proof".into());
        }
        before(request, one(&second, "creation-reserved")?)?;
        before(
            one(&scoped, "destroyed-delivered")?,
            one(&second, "status-destroy-requested")?,
        )?;
    }
    for scoped_trace in [&previous, &scoped] {
        if let Some(accepted) = records(scoped_trace, "accepted-fenced-generation").first() {
            let hidden = one(scoped_trace, "hidden")?;
            if wire::decimal(&hidden.elapsed_ms)?
                .saturating_sub(wire::decimal(&accepted.elapsed_ms)?)
                > 5000
            {
                return Err("accepted Quit document was not hidden promptly".into());
            }
        }
    }
    if !uncertain {
        let issued = one(trace, "model-exit-permit-issued")?;
        let consumed = one(trace, "model-exit-permit-consumed")?;
        for entry in [issued, consumed] {
            tuple(
                entry,
                &final_binding.document,
                Some(&final_binding.attempt),
                &final_binding.generation,
            )?;
        }
        before(
            if success {
                one(&scoped, "destroyed-delivered")?
            } else {
                one(trace, "replacement-abort-delivered")?
            },
            issued,
        )?;
        before(issued, consumed)?;
        if !success {
            before(issued, one(&status, "status-destroy-requested")?)?;
        }
        for document in statuses {
            let actual = trace
                .iter()
                .find(|entry| entry.document == *document && entry.kind == "destroyed")
                .ok_or("status retirement missing")?;
            before(actual, consumed)?;
        }
    }
    // Count reservations until their actual callback, including hidden candidates.
    let mut live = BTreeMap::new();
    for entry in trace {
        if entry.kind == "creation-reserved" {
            if live
                .insert(entry.document.clone(), entry.detail.clone())
                .is_some()
                || live.len() > 2
            {
                return Err("overlapping reservation".into());
            }
            for role in ["workspace", "status"] {
                if live.values().filter(|value| value.as_str() == role).count() > 1 {
                    return Err("overlapping role lifetime".into());
                }
            }
        } else if entry.kind == "destroyed" && live.remove(&entry.document).is_none() {
            return Err("unowned destruction".into());
        }
    }
    if live.len() != if uncertain { 2 } else { 0 } {
        return Err("wrong terminal retained windows".into());
    }
    let ready = one(&previous, "workspace-ready")?;
    if wire::decimal(&ready.elapsed_ms)? > 30000
        || wire::decimal(&trace.last().ok_or("empty trace")?.elapsed_ms)?
            .saturating_sub(wire::decimal(&ready.elapsed_ms)?)
            > 120000
    {
        return Err("Quit deadline exceeded".into());
    }
    let terminal = records(trace, "test-termination-permit");
    if terminal.len() > 1 {
        return Err("duplicate terminal marker".into());
    }
    if let Some(entry) = terminal.first() {
        tuple(
            entry,
            &final_binding.document,
            Some(&final_binding.attempt),
            &final_binding.generation,
        )?;
        if ordinal(entry)? != trace.len() as u64
            || entry.origin != "fixture-failpoint"
            || entry.detail
                != if uncertain {
                    "fixed expected-incomplete lab termination; not production Force"
                } else {
                    "fixture ends after graceful workspace release; not last-window platform qualification"
                }
        {
            return Err("invalid Quit terminal marker".into());
        }
        if !uncertain {
            before(one(trace, "model-exit-permit-consumed")?, entry)?;
        }
    }
    Ok(())
}

fn ordinal(entry: &Trace) -> Result<u64, String> {
    wire::decimal(&entry.sequence)
}
fn before(first: &Trace, second: &Trace) -> Result<(), String> {
    if ordinal(first)? >= ordinal(second)? {
        return Err(format!("{} must precede {}", first.kind, second.kind));
    }
    Ok(())
}
fn records<'a>(trace: &'a [Trace], kind: &str) -> Vec<&'a Trace> {
    trace.iter().filter(|entry| entry.kind == kind).collect()
}
fn one<'a>(trace: &'a [Trace], kind: &str) -> Result<&'a Trace, String> {
    let entries = records(trace, kind);
    if entries.len() != 1 {
        return Err(format!("expected exactly one {kind}"));
    }
    Ok(entries[0])
}
fn count(trace: &[Trace], kind: &str, expected: usize) -> Result<(), String> {
    if records(trace, kind).len() != expected {
        return Err(format!("wrong {kind} count"));
    }
    Ok(())
}
fn tuple(
    entry: &Trace,
    document: &str,
    attempt: Option<&str>,
    generation: &str,
) -> Result<(), String> {
    if entry.document != document
        || entry.attempt.as_deref() != attempt
        || entry.generation != generation
    {
        return Err(format!("foreign {} tuple", entry.kind));
    }
    Ok(())
}
fn canonical<T: serde::de::DeserializeOwned + serde::Serialize>(detail: &str) -> Result<T, String> {
    let parsed: T =
        serde_json::from_str(detail).map_err(|_| "malformed canonical evidence detail")?;
    if serde_json::to_string(&parsed).map_err(|_| "evidence encoding failed")? != detail {
        return Err("noncanonical evidence detail".into());
    }
    Ok(parsed)
}
fn workspace_cleanup(trace: &[Trace], binding: &CloseBinding) -> Result<(), String> {
    workspace_cleanup_mode(trace, binding, false)
}
fn workspace_cleanup_mode(
    trace: &[Trace],
    binding: &CloseBinding,
    consent: bool,
) -> Result<(), String> {
    let kinds = [
        "visible-decision",
        "workspace-close-bound",
        "accepted-fenced-generation",
        "hidden",
        "consumer-complete",
        "provider-complete",
        "native-sentinel-started",
        "native-sentinel-joined",
        "native-sentinel-complete",
        "destroy-requested",
        "destroy-request-returned",
        "destroyed",
        "destroyed-delivered",
    ];
    for kind in kinds {
        one(trace, kind)?;
    }
    let accepted = one(trace, "accepted-fenced-generation")?;
    if accepted.origin != "application-report" {
        return Err("acceptance is not application evidence".into());
    }
    tuple(
        accepted,
        &binding.document,
        Some(&binding.attempt),
        &binding.generation,
    )?;
    let close = one(trace, "workspace-close-bound")?;
    if consent {
        count(trace, "close-veto", 0)?;
        count(trace, "generated-text-hash", 0)?;
        count(trace, "workspace-ready", 0)?;
        if binding.generation != "0" {
            return Err("consent child must remain generation zero".into());
        }
        let issued = one(trace, "replacement-consent-issued")?;
        let observed = one(trace, "replacement-consent-observed")?;
        let expected = format!(
            "{{\"hash\":\"{}\",\"sentinel\":\"{}\"}}",
            replacement::EMPTY_HASH,
            replacement::EMPTY_SENTINEL
        );
        if observed.origin != "application-report" || observed.detail != expected {
            return Err("missing canonical empty-document acknowledgement".into());
        }
        for entry in [issued, observed] {
            tuple(entry, &binding.document, Some(&binding.attempt), "0")?;
        }
        before(close, one(trace, "visible-decision")?)?;
        before(one(trace, "visible-decision")?, issued)?;
        before(issued, observed)?;
        before(observed, accepted)?;
    } else {
        let close_hook = one(trace, "close-veto")?;
        tuple(close_hook, &binding.document, None, &binding.generation)?;
        if close_hook.detail != "prevent_close called synchronously" {
            return Err("close callback lacks synchronous veto proof".into());
        }
        let changed = one(trace, "generated-text-hash")?;
        let ready = one(trace, "workspace-ready")?;
        for entry in [changed, ready] {
            tuple(entry, &binding.document, None, "1")?;
            if entry.origin != "application-report" {
                return Err("initialization lacks application report".into());
            }
        }
        if !wire::hex(&changed.detail, 64) {
            return Err("invalid generated text proof".into());
        }
        before(changed, ready)?;
        before(ready, close_hook)?;
        before(close_hook, close)?;
        let close_hook = [close_hook];
        super::assertions::validate("replacement", "synchronous-close-veto", &close_hook)?;
    }
    before(close, one(trace, "visible-decision")?)?;
    before(one(trace, "visible-decision")?, accepted)?;
    before(accepted, one(trace, "hidden")?)?;
    let cleanup: Result<Vec<_>, _> = [
        "hidden",
        "consumer-complete",
        "provider-complete",
        "native-sentinel-complete",
        "destroy-requested",
        "destroy-request-returned",
        "destroyed",
    ]
    .iter()
    .map(|kind| one(trace, kind))
    .collect();
    super::assertions::validate("replacement", "separate-graceful-barriers", &cleanup?)?;
    for kind in [
        "native-sentinel-started",
        "native-sentinel-joined",
        "native-sentinel-complete",
        "destroyed-delivered",
    ] {
        let entry = one(trace, kind)?;
        if entry.origin != "native-observation" {
            return Err("forged native completion".into());
        }
        tuple(
            entry,
            &binding.document,
            Some(&binding.attempt),
            &binding.generation,
        )?;
    }
    for pair in [
        ["provider-complete", "native-sentinel-started"],
        ["native-sentinel-started", "native-sentinel-joined"],
        ["native-sentinel-joined", "native-sentinel-complete"],
        ["destroyed", "destroyed-delivered"],
    ] {
        before(one(trace, pair[0])?, one(trace, pair[1])?)?;
    }
    if one(trace, "destroyed")?.detail != "exact pre-registered native label" {
        return Err("destruction lacks exact label proof".into());
    }
    for kind in ["visible-decision", "workspace-close-bound"] {
        tuple(
            one(trace, kind)?,
            &binding.document,
            Some(&binding.attempt),
            &binding.generation,
        )?;
    }
    let decision = [one(trace, "visible-decision")?];
    super::assertions::validate("replacement", "visible-decision", &decision)?;

    for entry in trace {
        if ordinal(entry)? > ordinal(one(trace, "hidden")?)?
            && matches!(entry.kind.as_str(), "visible" | "replacement-visible")
        {
            return Err("closed workspace shown again".into());
        }
    }
    Ok(())
}
fn status_proof(trace: &[Trace], binding: &CloseBinding, destroyed: bool) -> Result<(), String> {
    let ready = one(trace, "status-ready")?;
    for (kind, origin, detail) in [
        ("creation-reserved", "native-observation", "status"),
        ("creation-returned", "native-observation", "status"),
        ("visible", "native-observation", "status"),
        (
            "status-ready",
            "application-report",
            "independent document ready",
        ),
    ] {
        let entry = one(trace, kind)?;
        if entry.origin != origin || entry.detail != detail {
            return Err("status readiness lacks native creation proof".into());
        }
        tuple(
            entry,
            &ready.document,
            Some(&binding.attempt),
            &binding.generation,
        )?;
    }
    for pair in [
        ["creation-reserved", "creation-returned"],
        ["creation-returned", "visible"],
        ["visible", "status-ready"],
    ] {
        before(one(trace, pair[0])?, one(trace, pair[1])?)?;
    }
    for kind in [
        "destroyed",
        "status-destroy-requested",
        "status-destroy-request-returned",
    ] {
        count(trace, kind, usize::from(destroyed))?;
    }
    if destroyed {
        let request = one(trace, "status-destroy-requested")?;
        let returned = one(trace, "status-destroy-request-returned")?;
        let actual = one(trace, "destroyed")?;
        if request.origin != "native-observation"
            || returned.origin != "native-observation"
            || actual.origin != "native-hook"
            || actual.detail != "exact pre-registered native label"
            || request.detail != "workspace released; await separate status Destroyed callback"
            || returned.detail != "request result only; not actual status destruction"
        {
            return Err("invalid status destruction proof".into());
        }
        for entry in [request, returned, actual] {
            tuple(
                entry,
                &ready.document,
                Some(&binding.attempt),
                &binding.generation,
            )?;
        }
        before(ready, request)?;
        before(request, returned)?;
        before(request, actual)?;
    }
    Ok(())
}
pub(super) fn validate_assertion(
    variant: &str,
    name: &str,
    entries: &[&Trace],
) -> Result<(), String> {
    if !replacement::required(variant).contains(&name) {
        return Err("undefined replacement assertion".into());
    }
    let trace: Vec<_> = entries.iter().map(|entry| (*entry).clone()).collect();
    validate_case(variant, &trace)
}
pub(super) fn case_proofs(
    variant: &str,
    trace: &[Trace],
) -> Result<Vec<(&'static str, Vec<String>)>, String> {
    validate_case(variant, trace)?;
    let evidence: Vec<_> = trace.iter().map(|entry| entry.sequence.clone()).collect();
    Ok(replacement::required(variant)
        .iter()
        .map(|name| (*name, evidence.clone()))
        .collect())
}
pub(super) fn reject_additions(trace: &[Trace]) -> Result<(), String> {
    if trace.iter().any(|entry| {
        entry.kind.starts_with("replacement-")
            || replacement::RECORDS
                .iter()
                .any(|(kind, _, _)| entry.kind == *kind)
            || matches!(
                entry.kind.as_str(),
                "workspace-registered"
                    | "workspace-close-bound"
                    | "old-destruction-replayed"
                    | "replacement-gate-held"
                    | "replacement-gate-released"
            )
    }) {
        return Err("replacement evidence outside approved replacement slice".into());
    }
    Ok(())
}
pub(super) fn validate_case(variant: &str, trace: &[Trace]) -> Result<(), String> {
    if !replacement::selected(variant) {
        return reject_additions(trace);
    }
    let race = replacement::quit_race(variant);
    let negative = replacement::incomplete(variant);
    let quit = variant == "l09-before-create";
    let abort = race && !variant.starts_with("l09-show-");
    for (index, entry) in trace.iter().enumerate() {
        if ordinal(entry)? != (index + 1) as u64
            || !wire::hex(&entry.document, 32)
            || entry
                .attempt
                .as_ref()
                .is_some_and(|attempt| !wire::hex(attempt, 32))
        {
            return Err("invalid trace identity or ordinal".into());
        }
        wire::decimal(&entry.generation)?;
        wire::decimal(&entry.elapsed_ms)?;
        if index > 0
            && wire::decimal(&trace[index - 1].elapsed_ms)? > wire::decimal(&entry.elapsed_ms)?
        {
            return Err("trace time moved backwards".into());
        }
        if let Some((_, origin, detail)) = replacement::RECORDS
            .iter()
            .find(|(kind, _, _)| entry.kind == *kind)
        {
            let extra = (entry.kind == "fixture-reopen-injected"
                && ((variant == "l07-completion-loss"
                    && entry.detail == replacement::EXTRA_REOPEN)
                    || (variant == "l09-show-uncertain"
                        && entry.detail == replacement::EXTRA_SHOW_REOPEN)))
                || (race
                    && entry.kind == "fixture-quit-injected"
                    && entry.detail
                        == format!(
                            "fixed native Quit at {}; not an OS route",
                            replacement::quit_gate(variant).unwrap()
                        ));
            if entry.origin != *origin || (!extra && entry.detail != *detail) {
                return Err(format!("invalid {} origin/detail", entry.kind));
            }
        } else if entry.kind.starts_with("replacement-")
            && !matches!(
                entry.kind.as_str(),
                "replacement-gate-held"
                    | "replacement-gate-released"
                    | "replacement-consent-observed"
            )
        {
            return Err("unknown replacement record".into());
        }
    }
    let registrations = records(trace, "workspace-registered");
    if registrations.len() != if quit { 1 } else { 2 } {
        return Err("wrong workspace registration count".into());
    }
    count(trace, "status-readonly", 1)?;
    count(
        trace,
        "replacement-build-returned-hidden",
        usize::from(!quit),
    )?;
    let initial = registrations[0];
    let initial_detail: RegistrationDetail = canonical(&initial.detail)?;
    if initial.origin != "native-observation"
        || initial_detail.predecessor.is_some()
        || !wire::hex(&initial_detail.service, 32)
        || initial_detail.service == initial.document
    {
        return Err("invalid initial registration".into());
    }
    tuple(initial, &initial.document, None, "0")?;
    let workspace_documents: BTreeSet<_> = registrations
        .iter()
        .map(|entry| entry.document.as_str())
        .collect();
    if workspace_documents.len() != registrations.len() {
        return Err("workspace document reused".into());
    }
    let mut bindings = BTreeMap::new();
    for entry in records(trace, "workspace-close-bound") {
        let binding: CloseBinding = canonical(&entry.detail)?;
        binding.validate()?;
        if entry.origin != "native-observation" {
            return Err("forged close binding".into());
        }
        tuple(
            entry,
            &binding.document,
            Some(&binding.attempt),
            &binding.generation,
        )?;
        let registration = registrations
            .iter()
            .find(|registration| registration.document == binding.document)
            .ok_or("unregistered close binding")?;
        let detail: RegistrationDetail = canonical(&registration.detail)?;
        if detail.service != binding.service
            || bindings.insert(binding.document.clone(), binding).is_some()
        {
            return Err("close binding reused or service changed".into());
        }
        before(registration, entry)?;
    }
    if bindings.len() != if negative || quit || abort { 1 } else { 2 } {
        return Err("wrong per-lifetime close binding count".into());
    }
    let predecessor = bindings
        .get(&initial.document)
        .ok_or("predecessor close missing")?;
    let predecessor_trace: Vec<_> = trace
        .iter()
        .filter(|entry| entry.document == initial.document)
        .cloned()
        .collect();
    workspace_cleanup(&predecessor_trace, predecessor)?;
    let predecessor_destroyed = one(&predecessor_trace, "destroyed")?;
    let predecessor_delivered = one(&predecessor_trace, "destroyed-delivered")?;
    let mut native_labels = BTreeSet::new();
    let reserved = records(trace, "creation-reserved");
    let mut statuses = Vec::new();
    for entry in reserved {
        if entry.origin != "native-observation"
            || !matches!(entry.detail.as_str(), "workspace" | "status")
            || !native_labels.insert(format!("lifecycle-{}-{}", entry.detail, entry.document))
        {
            return Err("unrecognized or duplicate native reservation".into());
        }
        if entry.detail == "workspace" {
            if !workspace_documents.contains(entry.document.as_str()) {
                return Err("unregistered native workspace".into());
            }
            let registration = registrations
                .iter()
                .find(|registration| registration.document == entry.document)
                .unwrap();
            before(registration, entry)?;
            tuple(entry, &entry.document, None, "0")?;
            let scoped: Vec<_> = trace
                .iter()
                .filter(|item| item.document == entry.document)
                .cloned()
                .collect();
            let returned = one(&scoped, "creation-returned")?;
            if returned.origin != "native-observation" || returned.detail != "workspace" {
                return Err("missing actual workspace build return".into());
            }
            before(entry, returned)?;
            tuple(returned, &entry.document, None, "0")?;
        } else {
            statuses.push(entry.document.clone());
        }
    }
    if native_labels.len() != registrations.len() + statuses.len()
        || statuses.is_empty()
        || statuses.len() > 2
    {
        return Err("native lifetime bound violated".into());
    }
    if statuses
        .iter()
        .any(|document| workspace_documents.contains(document.as_str()))
    {
        return Err("status/workspace identity collision".into());
    }
    let known_documents: BTreeSet<_> = workspace_documents
        .iter()
        .copied()
        .chain(statuses.iter().map(String::as_str))
        .collect();
    if trace
        .iter()
        .any(|entry| !known_documents.contains(entry.document.as_str()))
    {
        return Err("unregistered trace document".into());
    }
    count(trace, "status-requested", statuses.len())?;
    let first_status_trace: Vec<_> = trace
        .iter()
        .filter(|entry| entry.document == statuses[0])
        .cloned()
        .collect();
    status_proof(&first_status_trace, predecessor, !negative)?;
    let readonly = one(&first_status_trace, "status-readonly")?;
    tuple(
        readonly,
        &statuses[0],
        Some(&predecessor.attempt),
        &predecessor.generation,
    )?;
    before(predecessor_delivered, readonly)?;
    let initial_reopens: Vec<_> = records(trace, "fixture-reopen-injected")
        .into_iter()
        .filter(|entry| {
            entry.detail != replacement::EXTRA_REOPEN
                && entry.detail != replacement::EXTRA_SHOW_REOPEN
        })
        .collect();
    if initial_reopens.len() != 3 {
        return Err("initial Reopen script requires exactly three stimuli".into());
    }
    let coalesced = one(trace, "reopen-coalesced")?;
    let gate_name = if variant == "l08-reopen-native" {
        "predecessor-native"
    } else {
        "predecessor-frontend"
    };
    let held = records(trace, "replacement-gate-held");
    let released = records(trace, "replacement-gate-released");
    if held.len() != if negative || quit || race { 2 } else { 1 }
        || released.len() != if quit || race { 2 } else { 1 }
    {
        return Err("wrong replacement gate count".into());
    }
    let mut active_gate: Option<&Trace> = None;
    for entry in trace.iter().filter(|entry| {
        matches!(
            entry.kind.as_str(),
            "replacement-gate-held" | "replacement-gate-released"
        )
    }) {
        if entry.origin != "fixture-failpoint"
            || !replacement::GATES.contains(&entry.detail.as_str())
        {
            return Err("invalid replacement gate".into());
        }
        if entry.kind == "replacement-gate-held" {
            if active_gate.replace(entry).is_some() {
                return Err("overlapping gates".into());
            }
        } else {
            let hold = active_gate.take().ok_or("gate released without hold")?;
            if hold.detail != entry.detail
                || hold.document != entry.document
                || hold.attempt != entry.attempt
                || hold.generation != entry.generation
            {
                return Err("gate release foreign to held gate".into());
            }
        }
    }
    if active_gate.is_some() != (negative && !race) {
        return Err("unexpected terminal held gate".into());
    }
    if held[0].detail != gate_name || released[0].detail != gate_name {
        return Err("wrong predecessor gate script".into());
    }
    for entry in initial_reopens
        .iter()
        .copied()
        .chain([held[0], coalesced, released[0]])
    {
        tuple(
            entry,
            &predecessor.document,
            Some(&predecessor.attempt),
            &predecessor.generation,
        )?;
    }
    let precursor = one(
        &predecessor_trace,
        if variant == "l08-reopen-native" {
            "native-sentinel-joined"
        } else {
            "provider-complete"
        },
    )?;
    let successor = one(
        &predecessor_trace,
        if variant == "l08-reopen-native" {
            "native-sentinel-complete"
        } else {
            "native-sentinel-started"
        },
    )?;
    before(precursor, held[0])?;
    for pair in initial_reopens.windows(2) {
        before(pair[0], pair[1])?;
    }
    before(held[0], initial_reopens[0])?;
    before(initial_reopens[2], coalesced)?;
    before(coalesced, released[0])?;
    before(one(&first_status_trace, "status-ready")?, released[0])?;
    before(released[0], successor)?;
    let status_requested = one(&predecessor_trace, "status-requested")?;
    if status_requested.origin != "native-observation"
        || status_requested.detail != "shared model effect; native scheduler or failure transition"
    {
        return Err("forged status request".into());
    }
    tuple(
        status_requested,
        &predecessor.document,
        Some(&predecessor.attempt),
        &predecessor.generation,
    )?;
    before(initial_reopens[0], status_requested)?;
    before(status_requested, initial_reopens[1])?;
    before(
        status_requested,
        one(&first_status_trace, "creation-reserved")?,
    )?;
    if wire::decimal(&one(&first_status_trace, "visible")?.elapsed_ms)?
        .saturating_sub(wire::decimal(&status_requested.elapsed_ms)?)
        > 5000
    {
        return Err("immediate status exceeded native bound".into());
    }
    count(trace, "fixture-quit-injected", usize::from(quit || race))?;
    count(
        trace,
        "model-exit-permit-issued",
        usize::from(quit || (race && !negative)),
    )?;
    count(
        trace,
        "model-exit-permit-consumed",
        usize::from(quit || (race && !negative)),
    )?;
    count(
        trace,
        "old-destruction-replayed",
        usize::from(variant == "l06-old-incarnation-replay"),
    )?;
    count(
        trace,
        "old-destruction-rejected",
        usize::from(variant == "l06-old-incarnation-replay"),
    )?;
    count(
        trace,
        "creation-delivery-withheld",
        usize::from(negative && !race),
    )?;
    count(
        trace,
        "replacement-ownership-retained",
        usize::from(negative && !race),
    )?;
    count(
        trace,
        "fixture-reopen-injected",
        if matches!(variant, "l07-completion-loss" | "l09-show-uncertain") {
            4
        } else {
            3
        },
    )?;
    validate_quit_cardinalities(variant, trace)?;
    if race {
        return validate_quit_case(variant, trace, predecessor, &bindings, &statuses);
    }
    if quit {
        if statuses.len() != 1 || held[1].detail != "before-replacement-registration" {
            return Err("pre-create Quit built another lifetime".into());
        }
        let quit_entry = one(trace, "fixture-quit-injected")?;
        let issued = one(trace, "model-exit-permit-issued")?;
        let consumed = one(trace, "model-exit-permit-consumed")?;
        for entry in [held[1], released[1], quit_entry, issued, consumed] {
            tuple(
                entry,
                &predecessor.document,
                Some(&predecessor.attempt),
                &predecessor.generation,
            )?;
        }
        before(readonly, held[1])?;
        before(held[1], quit_entry)?;
        before(quit_entry, issued)?;
        before(
            issued,
            one(&first_status_trace, "status-destroy-requested")?,
        )?;
        before(one(&first_status_trace, "destroyed")?, consumed)?;
        for (kind, _, _) in replacement::RECORDS.iter().filter(|(kind, _, _)| {
            kind.starts_with("replacement-") || *kind == "creation-delivery-withheld"
        }) {
            count(trace, kind, 0)?;
        }
    } else {
        let child = registrations[1];
        let detail: RegistrationDetail = canonical(&child.detail)?;
        let predecessor_identities = [
            &predecessor.service,
            &predecessor.document,
            &predecessor.request,
            &predecessor.attempt,
            &predecessor.fence,
        ];
        if predecessor_identities.contains(&&detail.service)
            || predecessor_identities.contains(&&child.document)
            || detail.service == child.document
        {
            return Err("candidate identity reused from predecessor".into());
        }
        if child.origin != "native-observation"
            || detail.predecessor.as_ref() != Some(predecessor)
            || !wire::hex(&detail.service, 32)
            || detail.service == predecessor.service
        {
            return Err("replacement registration relation invalid".into());
        }
        tuple(child, &child.document, None, "0")?;
        before(predecessor_destroyed, child)?;
        before(predecessor_delivered, child)?;
        before(readonly, child)?;
        let child_trace: Vec<_> = trace
            .iter()
            .filter(|entry| entry.document == child.document)
            .cloned()
            .collect();
        let built = one(&child_trace, "replacement-build-returned-hidden")?;
        tuple(built, &child.document, None, "0")?;
        before(one(&child_trace, "creation-returned")?, built)?;
        // Every stage record is unique and belongs only to this candidate's bootstrap tuple.
        let stages = [
            "replacement-created-delivered",
            "replacement-ready-observed",
            "replacement-admitted",
            "replacement-show-requested",
            "replacement-visible",
            "replacement-shown-delivered",
            "replacement-start-granted",
        ];
        for kind in stages {
            if negative && kind == "replacement-ready-observed" {
                if records(trace, kind).len() > 1 {
                    return Err("duplicate inert readiness".into());
                }
            } else {
                count(trace, kind, usize::from(!negative))?;
            }
            for entry in records(trace, kind) {
                tuple(entry, &child.document, None, "0")?;
            }
        }
        if negative {
            if statuses.len() != 1 || held[1].detail != "replacement-creation-delivery" {
                return Err("negative creation gate or status lost".into());
            }
            tuple(held[1], &child.document, None, "0")?;
            let withheld = one(trace, "creation-delivery-withheld")?;
            let retained = one(trace, "replacement-ownership-retained")?;
            for entry in [withheld, retained] {
                tuple(entry, &child.document, None, "0")?;
            }
            before(built, held[1])?;
            before(held[1], withheld)?;
            before(withheld, retained)?;
            for kind in [
                "visible",
                "visible-decision",
                "workspace-close-bound",
                "accepted-fenced-generation",
                "generated-text-hash",
                "workspace-ready",
                "hidden",
                "consumer-complete",
                "provider-complete",
                "native-sentinel-started",
                "native-sentinel-complete",
                "destroyed-delivered",
            ] {
                count(&child_trace, kind, 0)?;
            }
            if variant == "l07-completion-loss" {
                for kind in ["destroyed", "destroy-requested", "destroy-request-returned"] {
                    count(&child_trace, kind, 0)?;
                }
                let extra = records(trace, "fixture-reopen-injected")
                    .into_iter()
                    .find(|entry| entry.detail == replacement::EXTRA_REOPEN)
                    .ok_or("missing post-withhold Reopen")?;
                tuple(
                    extra,
                    &predecessor.document,
                    Some(&predecessor.attempt),
                    &predecessor.generation,
                )?;
                before(withheld, extra)?;
                before(extra, retained)?;
            } else {
                let request = one(&child_trace, "destroy-requested")?;
                let returned = one(&child_trace, "destroy-request-returned")?;
                let destroyed = one(&child_trace, "destroyed")?;
                for entry in [request, returned, destroyed] {
                    tuple(entry, &child.document, None, "0")?;
                }
                if request.origin != "native-observation"
                    || returned.origin != "native-observation"
                    || returned.detail != super::assertions::DESTROY_REQUEST_SUCCEEDED
                    || request.detail != "request only; completion is not destruction"
                    || destroyed.origin != "native-hook"
                    || destroyed.detail != "exact pre-registered native label"
                {
                    return Err("controlled creation destruction not native evidence".into());
                }
                before(withheld, request)?;
                before(request, returned)?;
                before(request, destroyed)?;
                before(returned, retained)?;
                before(destroyed, retained)?;
            }
        } else {
            let child_binding = bindings
                .get(&child.document)
                .ok_or("shown child close binding missing")?;
            for (old, new) in [
                (&predecessor.service, &child_binding.service),
                (&predecessor.document, &child_binding.document),
                (&predecessor.request, &child_binding.request),
                (&predecessor.attempt, &child_binding.attempt),
                (&predecessor.fence, &child_binding.fence),
            ] {
                if old == new {
                    return Err("replacement close identity reused".into());
                }
            }
            let all_identities: BTreeSet<_> = [
                &predecessor.service,
                &predecessor.document,
                &predecessor.request,
                &predecessor.attempt,
                &predecessor.fence,
                &child_binding.service,
                &child_binding.document,
                &child_binding.request,
                &child_binding.attempt,
                &child_binding.fence,
            ]
            .into_iter()
            .collect();
            if all_identities.len() != 10 {
                return Err("close identity reused across lifetimes or roles".into());
            }
            workspace_cleanup(&child_trace, child_binding)?;
            let admitted = one(trace, "replacement-admitted")?;
            before(built, one(trace, "replacement-created-delivered")?)?;
            before(one(trace, "replacement-created-delivered")?, admitted)?;
            before(one(trace, "replacement-ready-observed")?, admitted)?;
            for pair in [
                ["replacement-admitted", "replacement-show-requested"],
                ["replacement-show-requested", "replacement-visible"],
                ["replacement-visible", "replacement-shown-delivered"],
                ["replacement-shown-delivered", "replacement-start-granted"],
            ] {
                before(one(trace, pair[0])?, one(trace, pair[1])?)?;
            }
            before(
                one(trace, "replacement-shown-delivered")?,
                one(&first_status_trace, "status-destroy-requested")?,
            )?;
            before(
                one(&first_status_trace, "destroyed")?,
                one(trace, "replacement-start-granted")?,
            )?;
            let changed = one(&child_trace, "generated-text-hash")?;
            tuple(changed, &child.document, None, "1")?;
            if changed.origin != "application-report" || !wire::hex(&changed.detail, 64) {
                return Err("child initialization lacks generation-one Changed".into());
            }
            before(one(trace, "replacement-start-granted")?, changed)?;
            before(changed, one(&child_trace, "workspace-ready")?)?;
            before(
                one(&child_trace, "workspace-ready")?,
                one(&child_trace, "close-veto")?,
            )?;
            if statuses.len() == 2 {
                let second: Vec<_> = trace
                    .iter()
                    .filter(|entry| entry.document == statuses[1])
                    .cloned()
                    .collect();
                status_proof(&second, child_binding, true)?;
                let request = one(&child_trace, "status-requested")?;
                tuple(
                    request,
                    &child.document,
                    Some(&child_binding.attempt),
                    &child_binding.generation,
                )?;
                if request.origin != "native-observation"
                    || request.detail
                        != "shared model effect; native scheduler or failure transition"
                {
                    return Err("second status request lacks exact owner proof".into());
                }
                before(request, one(&second, "creation-reserved")?)?;
                before(
                    one(&first_status_trace, "destroyed")?,
                    one(&second, "creation-reserved")?,
                )?;
                count(&second, "status-readonly", 0)?;
            }
            if variant == "l06-old-incarnation-replay" {
                let replay = one(trace, "old-destruction-replayed")?;
                if replay.origin != "fixture-failpoint" {
                    return Err("replay relabelled native callback".into());
                }
                let detail: ReplayDetail = canonical(&replay.detail)?;
                if wire::decimal(&detail.source_sequence)? == 0
                    || detail.source_sequence != predecessor_destroyed.sequence
                {
                    return Err("replay source is not original actual destruction".into());
                }
                tuple(
                    replay,
                    &predecessor.document,
                    Some(&predecessor.attempt),
                    &predecessor.generation,
                )?;
                let rejected = one(trace, "old-destruction-rejected")?;
                tuple(rejected, &child.document, None, "0")?;
                before(one(trace, "replacement-shown-delivered")?, replay)?;
                before(replay, rejected)?;
                before(rejected, one(trace, "replacement-start-granted")?)?;
            }
        }
    }
    // The terminal marker is optional only while constructing proofs before atomic finalization.
    let terminal = records(trace, "test-termination-permit");
    if terminal.len() > 1 {
        return Err("duplicate laboratory terminal marker".into());
    }
    if let Some(entry) = terminal.first() {
        let final_binding = if negative || quit {
            predecessor
        } else {
            bindings
                .get(&registrations[1].document)
                .ok_or("final close binding missing")?
        };
        tuple(
            entry,
            &final_binding.document,
            Some(&final_binding.attempt),
            &final_binding.generation,
        )?;
        if ordinal(entry)? != trace.len() as u64
            || entry.origin != "fixture-failpoint"
            || entry.detail
                != if negative {
                    "fixed expected-incomplete lab termination; not production Force"
                } else {
                    "fixture ends after graceful workspace release; not last-window platform qualification"
                }
        {
            return Err("invalid atomic terminal marker".into());
        }
        if quit {
            before(one(trace, "model-exit-permit-consumed")?, entry)?;
        }
    }
    Ok(())
}
