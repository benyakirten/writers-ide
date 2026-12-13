//! Assertion provenance checks. A failpoint or application report cannot stand
//! in for an actual native callback, even when its detail text claims otherwise.
use super::report::Trace;
#[path = "platform_assertions.rs"]
mod platform;
pub(super) const DESTROY_REQUEST_SUCCEEDED: &str = "success is request result only";
pub(super) const REPLY_WITHHELD: &str =
    "fixture-only acceptance reply withheld after native acceptance";
pub(super) const CLEANUP_HELD: &str =
    "original CleanupHost effect retained for accepted-close recovery";
pub(super) const CLEANUP_RELEASED: &str =
    "original CleanupHost effect released after fenced recovery acknowledgement";
pub(super) const DUPLICATE_ACCEPT: &str = "shared model accepted duplicate with no effects";
pub(super) const LATE_CANCEL: &str = "shared model refused Cancel after acceptance";
pub(super) const RECOVERY_FENCED: &str =
    "frontend reports both retained-state reads checked and local mutation fence closed";
pub(super) const IPC_SCHEDULED: &str =
    "one delayed channel completion scheduled from confirmed native hiding";
pub(super) const IPC_SENT: &str =
    "one delayed channel completion sent after sixty seconds; native workspace still hidden";
pub(super) const TIMER_OBSERVED: &str =
    "frontend reports passive timer continuation; native receipt after sixty hidden seconds";
pub(super) const IPC_OBSERVED: &str =
    "frontend reports awaited channel continuation; native receipt after sixty hidden seconds";
pub(super) const OPERATOR_SWITCHED: &str =
    "operator self-report of switching application; not native foreground identity evidence";
pub(super) const PROBES_READY: &str =
    "both hidden probe reports validated; registered status notified once";
pub(super) const HIDDEN_RELEASED: &str = "both hidden continuations and required operator report received; native workspace still hidden";
pub(super) fn validate(variant: &str, name: &str, entries: &[&Trace]) -> Result<(), String> {
    if platform::selected(variant) && super::required_assertions(variant).contains(&name) {
        return platform::validate_assertion(variant, name, entries);
    }
    let expected: &[(&str, &str)] = match name {
        "retained-acceptance-status" => &[
            ("fixture-failpoint", "accept-reply-withheld"),
            ("native-observation", "close-status-read"),
            ("native-observation", "close-status-read"),
        ],
        "one-cleanup-attempt" => &[
            ("fixture-failpoint", "cleanup-delivery-held"),
            ("fixture-failpoint", "accept-reply-withheld"),
            ("native-observation", "close-status-read"),
            ("native-observation", "duplicate-accept-no-effects"),
            ("native-observation", "late-cancel-refused"),
            ("native-observation", "close-status-read"),
            ("application-report", "close-recovery-observed"),
            ("fixture-failpoint", "cleanup-delivery-released"),
        ],
        "duplicate-accept-idempotent-and-late-cancel-refused" => &[
            ("native-observation", "close-status-read"),
            ("native-observation", "duplicate-accept-no-effects"),
            ("native-observation", "late-cancel-refused"),
            ("native-observation", "close-status-read"),
        ],
        "mutation-fence-retained" => &[
            ("application-report", "accepted-fenced-generation"),
            ("fixture-failpoint", "accept-reply-withheld"),
            ("application-report", "close-recovery-observed"),
            ("fixture-failpoint", "cleanup-delivery-released"),
        ],
        "sixty-second-hidden-interval" | "no-workspace-wake-probes" => &[
            ("native-observation", "hidden"),
            ("native-observation", "hidden-ipc-scheduled"),
            ("native-observation", "hidden-ipc-completion-sent"),
            ("native-observation", "hidden-check-released"),
        ],
        "passive-timer-progress" => &[
            ("native-observation", "hidden"),
            ("application-report", "hidden-timer-observed"),
            ("native-observation", "hidden-check-released"),
        ],
        "awaited-ipc-progress" => &[
            ("native-observation", "hidden"),
            ("native-observation", "hidden-ipc-scheduled"),
            ("native-observation", "hidden-ipc-completion-sent"),
            ("application-report", "hidden-ipc-observed"),
            ("native-observation", "hidden-check-released"),
        ],
        "operator-switched-application" => &[
            ("native-observation", "hidden"),
            ("application-report", "operator-switched-application"),
            ("native-observation", "hidden-check-released"),
        ],
        "synchronous-close-veto" => &[("native-hook", "close-veto")],
        "visible-decision" => &[("native-observation", "visible-decision")],
        "cancel-preserves-document" => &[
            ("application-report", "generated-text-hash"),
            ("application-report", "cancel"),
            ("application-report", "generated-text-hash"),
            ("native-observation", "cancelled-document-still-visible"),
        ],
        "stale-acceptance-rejected" => &[
            ("application-report", "generated-text-hash"),
            ("native-observation", "stale-acceptance-rejected"),
        ],
        "hidden-consumer-before-provider" => &[
            ("native-observation", "hidden"),
            ("application-report", "consumer-complete"),
            ("application-report", "provider-complete"),
        ],
        "separate-graceful-barriers" => &[
            ("native-observation", "hidden"),
            ("application-report", "consumer-complete"),
            ("application-report", "provider-complete"),
            ("native-observation", "native-sentinel-complete"),
            ("native-observation", "destroy-requested"),
            ("native-observation", "destroy-request-returned"),
            ("native-hook", "destroyed"),
        ],
        "no-status-before-fast-completion" => {
            &[("native-observation", "fast-complete-without-status")]
        }
        "failure-requests-status-immediately" => &[
            ("application-report", "consumer-cleanup-failed"),
            ("native-observation", "status-requested"),
        ],
        "native-five-second-status" => &[
            ("application-report", "accepted-fenced-generation"),
            ("native-observation", "status-requested"),
        ],
        "independent-status-keep-waiting" => &[
            ("native-observation", "status-requested"),
            ("application-report", "keep-waiting"),
            ("application-report", "keep-waiting-observed"),
        ],
        "missing-barrier-retains-owner" => {
            &[("native-observation", "missing-barrier-owner-retained")]
        }
        "held-barrier-blocks-next-stage" => match variant {
            "l06-front" => &[
                ("application-report", "provider-complete"),
                ("fixture-failpoint", "gate-held"),
                ("native-observation", "held-barrier-owner-retained"),
                ("fixture-failpoint", "gate-released"),
                ("native-observation", "native-sentinel-started"),
            ],
            "l06-native" => &[
                ("native-observation", "native-sentinel-joined"),
                ("fixture-failpoint", "gate-held"),
                ("native-observation", "held-barrier-owner-retained"),
                ("fixture-failpoint", "gate-released"),
                ("native-observation", "native-sentinel-complete"),
            ],
            "l06-destroy" => &[
                ("native-hook", "destroyed"),
                ("fixture-failpoint", "gate-held"),
                ("native-observation", "held-barrier-owner-retained"),
                ("fixture-failpoint", "gate-released"),
                ("native-observation", "destroyed-delivered"),
            ],
            _ => return Err("held barrier assertion requires an implemented L06 variant".into()),
        },
        "keep-waiting-during-workspace-stall" => &[
            ("application-report", "workspace-stall-started"),
            ("application-report", "keep-waiting"),
            ("application-report", "keep-waiting-observed"),
            ("application-report", "workspace-stall-finished"),
        ],
        _ => return Err("undefined assertion".into()),
    };
    if entries.len() != expected.len()
        || entries
            .iter()
            .zip(expected)
            .any(|(entry, (origin, kind))| entry.origin != *origin || entry.kind != *kind)
    {
        return Err("assertion lacks direct source-labelled evidence".into());
    }
    let sequences: Vec<u64> = entries
        .iter()
        .map(|entry| entry.sequence.parse().expect("native ordinal"))
        .collect();
    if name == "separate-graceful-barriers" {
        // The request must precede both its result and actual destruction.
        // Destroyed can arrive inside destroy(), before the request returns.
        if !sequences[..6].windows(2).all(|pair| pair[0] < pair[1])
            || sequences[6] <= sequences[4]
            || entries[5].detail != DESTROY_REQUEST_SUCCEEDED
        {
            return Err("graceful barriers reordered or destruction request unsuccessful".into());
        }
        check_binding(entries)?;
    } else if !sequences.windows(2).all(|pair| pair[0] < pair[1]) {
        return Err("assertion evidence reordered".into());
    }
    if name == "held-barrier-blocks-next-stage" {
        let detail = match variant {
            "l06-front" => "hold frontend completion delivery",
            "l06-native" => "hold joined native sentinel delivery",
            "l06-destroy" => "hold actual native Destroyed delivery to model",
            _ => return Err("unknown gate variant".into()),
        };
        if entries[1].detail != detail
            || entries[2].detail
                != "shared model retains exact owner and missing barrier; next stage blocked"
            || entries[3].detail != "explicit release only after retained-owner observation"
        {
            return Err(
                "gate proof has wrong variant or unrecognized hold/observation/release detail"
                    .into(),
            );
        }
        check_binding(entries)?;
    }
    if name == "cancel-preserves-document"
        && (entries[0].detail != entries[2].detail
            || entries
                .iter()
                .any(|entry| entry.document != entries[0].document))
    {
        return Err("Cancel evidence changed generated hash or document".into());
    }
    if name == "keep-waiting-during-workspace-stall"
        && (entries[0].document != entries[3].document
            || entries[1].document != entries[2].document
            || entries[0].document == entries[1].document)
    {
        return Err("stall requires distinct workspace and status callers".into());
    }
    validate_additions(variant, name, entries)?;
    Ok(())
}
#[cfg(test)]
#[path = "assertion_tests.rs"]
mod tests;

fn check_binding(entries: &[&Trace]) -> Result<(), String> {
    let first = entries[0];
    if first.attempt.is_none()
        || entries.iter().any(|entry| {
            entry.document != first.document
                || entry.attempt != first.attempt
                || entry.generation != first.generation
        })
    {
        return Err("barrier proof has wrong document, attempt or generation".into());
    }
    Ok(())
}
fn elapsed(entry: &Trace) -> Result<u64, String> {
    super::wire::decimal(&entry.elapsed_ms)
}
fn after(start: &Trace, end: &Trace, minimum: u64) -> Result<(), String> {
    if elapsed(end)?
        .checked_sub(elapsed(start)?)
        .is_none_or(|duration| duration < minimum)
    {
        return Err("native interval shorter than required bound".into());
    }
    Ok(())
}
fn validate_additions(variant: &str, name: &str, entries: &[&Trace]) -> Result<(), String> {
    let recovery = matches!(
        name,
        "retained-acceptance-status"
            | "one-cleanup-attempt"
            | "duplicate-accept-idempotent-and-late-cancel-refused"
            | "mutation-fence-retained"
    );
    let hidden = matches!(
        name,
        "sixty-second-hidden-interval"
            | "passive-timer-progress"
            | "awaited-ipc-progress"
            | "no-workspace-wake-probes"
            | "operator-switched-application"
    );
    if recovery && variant != "l02-lost-reply" {
        return Err("recovery assertion requires lost-reply variant".into());
    }
    if hidden && !matches!(variant, "l04-hidden" | "l04-other-application") {
        return Err("hidden assertion requires L04 variant".into());
    }
    if recovery || hidden {
        if name == "operator-switched-application" {
            if variant != "l04-other-application" || entries[1].document == entries[0].document {
                return Err("operator self-report requires separate manual status document".into());
            }
            if entries[0].document != entries[2].document
                || entries.iter().any(|entry| {
                    entry.attempt.is_none()
                        || entry.attempt != entries[0].attempt
                        || entry.generation != entries[0].generation
                })
            {
                return Err("operator report has wrong accepted binding".into());
            }
        } else {
            check_binding(entries)?;
        }
        let mut first_state = None;
        for entry in entries {
            let detail = match entry.kind.as_str() {
                "accept-reply-withheld" => Some(REPLY_WITHHELD),
                "cleanup-delivery-held" => Some(CLEANUP_HELD),
                "cleanup-delivery-released" => Some(CLEANUP_RELEASED),
                "duplicate-accept-no-effects" => Some(DUPLICATE_ACCEPT),
                "late-cancel-refused" => Some(LATE_CANCEL),
                "close-recovery-observed" => Some(RECOVERY_FENCED),
                "hidden-ipc-scheduled" => Some(IPC_SCHEDULED),
                "hidden-ipc-completion-sent" => Some(IPC_SENT),
                "hidden-timer-observed" => Some(TIMER_OBSERVED),
                "hidden-ipc-observed" => Some(IPC_OBSERVED),
                "operator-switched-application" => Some(OPERATOR_SWITCHED),
                "hidden-check-released" => Some(HIDDEN_RELEASED),
                _ => None,
            };
            if detail.is_some_and(|detail| entry.detail != detail) {
                return Err("unrecognized fixed evidence detail".into());
            }
            if entry.kind == "close-status-read" {
                let state: super::wire::CloseState = serde_json::from_str(&entry.detail)
                    .map_err(|_| "invalid closed status projection")?;
                let canonical =
                    serde_json::to_string(&state).map_err(|_| "status encoding failed")?;
                if canonical != entry.detail
                    || !state.retained(&entry.generation)
                    || first_state.as_ref().is_some_and(|first| first != &state)
                {
                    return Err("status projection not canonical retained acceptance".into());
                }
                first_state = Some(state);
            }
        }
    }
    match name {
        "sixty-second-hidden-interval" | "no-workspace-wake-probes" => {
            after(entries[0], entries[2], 60_000)?;
            after(entries[0], entries[3], 60_000)?;
        }
        "passive-timer-progress" | "operator-switched-application" => {
            after(entries[0], entries[1], 60_000)?
        }
        "awaited-ipc-progress" => {
            after(entries[0], entries[2], 60_000)?;
            after(entries[0], entries[3], 60_000)?;
        }
        "native-five-second-status"
            if matches!(variant, "l04-hidden" | "l04-other-application") =>
        {
            check_binding(entries)?;
            after(entries[0], entries[1], 5_000)?;
        }
        _ => {}
    }
    Ok(())
}
fn unique<'a>(trace: &'a [Trace], kind: &str) -> Result<&'a Trace, String> {
    let mut entries = trace.iter().filter(|entry| entry.kind == kind);
    let entry = entries
        .next()
        .ok_or_else(|| format!("missing required evidence: {kind}"))?;
    if entries.next().is_some() {
        return Err(format!("duplicate required evidence: {kind}"));
    }
    Ok(entry)
}
fn proof<'a>(trace: &'a [Trace], kinds: &[&str]) -> Result<Vec<&'a Trace>, String> {
    let mut reads = trace
        .iter()
        .filter(|entry| entry.kind == "close-status-read");
    kinds
        .iter()
        .map(|kind| {
            if *kind == "close-status-read" {
                reads
                    .next()
                    .ok_or_else(|| "missing close status read".into())
            } else {
                unique(trace, kind)
            }
        })
        .collect()
}
fn new_case(variant: &str) -> bool {
    matches!(
        variant,
        "l02-lost-reply" | "l04-hidden" | "l04-other-application"
    )
}
fn proof_kinds(name: &str) -> &'static [&'static str] {
    match name {
        "retained-acceptance-status" => &[
            "accept-reply-withheld",
            "close-status-read",
            "close-status-read",
        ],
        "one-cleanup-attempt" => &[
            "cleanup-delivery-held",
            "accept-reply-withheld",
            "close-status-read",
            "duplicate-accept-no-effects",
            "late-cancel-refused",
            "close-status-read",
            "close-recovery-observed",
            "cleanup-delivery-released",
        ],
        "duplicate-accept-idempotent-and-late-cancel-refused" => &[
            "close-status-read",
            "duplicate-accept-no-effects",
            "late-cancel-refused",
            "close-status-read",
        ],
        "mutation-fence-retained" => &[
            "accepted-fenced-generation",
            "accept-reply-withheld",
            "close-recovery-observed",
            "cleanup-delivery-released",
        ],
        "sixty-second-hidden-interval" | "no-workspace-wake-probes" => &[
            "hidden",
            "hidden-ipc-scheduled",
            "hidden-ipc-completion-sent",
            "hidden-check-released",
        ],
        "passive-timer-progress" => &["hidden", "hidden-timer-observed", "hidden-check-released"],
        "awaited-ipc-progress" => &[
            "hidden",
            "hidden-ipc-scheduled",
            "hidden-ipc-completion-sent",
            "hidden-ipc-observed",
            "hidden-check-released",
        ],
        "operator-switched-application" => &[
            "hidden",
            "operator-switched-application",
            "hidden-check-released",
        ],
        "native-five-second-status" => &["accepted-fenced-generation", "status-requested"],
        _ => &[],
    }
}
type CaseProof = (&'static str, Vec<String>);
pub(super) fn case_proofs(variant: &str, trace: &[Trace]) -> Result<Vec<CaseProof>, String> {
    if platform::selected(variant) {
        return platform::case_proofs(variant, trace);
    }
    if !new_case(variant) {
        return Ok(Vec::new());
    }
    validate_case(variant, trace)?;
    let mut result = Vec::new();
    for name in super::required_assertions(variant) {
        let entries = proof(trace, proof_kinds(name))?;
        let ordinals = entries.iter().map(|entry| entry.sequence.clone()).collect();
        result.push((*name, ordinals));
    }
    Ok(result)
}
/// Rejects L10-only records before a non-L10 report is finalized.
pub(super) fn reject_platform_additions(trace: &[Trace]) -> Result<(), String> {
    platform::reject_additions(trace)
}
/// Rechecks raw observations independently of the published assertion flags.
pub(super) fn validate_case(variant: &str, trace: &[Trace]) -> Result<(), String> {
    if platform::selected(variant) {
        return platform::validate_case(variant, trace, true);
    }
    reject_platform_additions(trace)?;
    super::replacement_assertions::reject_additions(trace)?;
    if !new_case(variant) {
        return Ok(());
    }
    for (index, entry) in trace.iter().enumerate() {
        if super::wire::decimal(&entry.sequence)? != (index + 1) as u64 {
            return Err("trace ordinals are not canonical contiguous native order".into());
        }
    }
    for pair in trace.windows(2) {
        if elapsed(&pair[0])? > elapsed(&pair[1])? {
            return Err("native trace time moved backwards".into());
        }
    }
    for name in super::required_assertions(variant) {
        let entries = proof(trace, proof_kinds(name))?;
        validate(variant, name, &entries)?;
    }
    for (name, kinds) in [
        ("synchronous-close-veto", &["close-veto"][..]),
        ("visible-decision", &["visible-decision"][..]),
        (
            "separate-graceful-barriers",
            &[
                "hidden",
                "consumer-complete",
                "provider-complete",
                "native-sentinel-complete",
                "destroy-requested",
                "destroy-request-returned",
                "destroyed",
            ][..],
        ),
    ] {
        // Status destruction and close hooks are separate documents, not workspace barriers.
        let workspace = unique(trace, "accepted-fenced-generation")?
            .document
            .clone();
        let workspace_trace: Vec<Trace> = trace
            .iter()
            .filter(|entry| entry.document == workspace)
            .cloned()
            .collect();
        let entries = proof(&workspace_trace, kinds)?;
        validate(variant, name, &entries)?;
    }
    let accepted = unique(trace, "accepted-fenced-generation")?;
    let hidden = unique(trace, "hidden")?;
    let consumer = unique(trace, "consumer-complete")?;
    let visible_decision = unique(trace, "visible-decision")?;
    let workspace_close = trace
        .iter()
        .find(|entry| entry.kind == "close-veto" && entry.document == accepted.document)
        .ok_or("workspace close hook missing")?;
    check_binding(&[accepted, visible_decision, hidden, consumer])?;
    if super::wire::decimal(&workspace_close.sequence)?
        >= super::wire::decimal(&visible_decision.sequence)?
        || super::wire::decimal(&visible_decision.sequence)?
            >= super::wire::decimal(&accepted.sequence)?
    {
        return Err("first acceptance did not follow the visible native decision".into());
    }
    if accepted
        .sequence
        .parse::<u64>()
        .map_err(|_| "invalid ordinal")?
        >= hidden
            .sequence
            .parse::<u64>()
            .map_err(|_| "invalid ordinal")?
    {
        return Err("hiding preceded exact acceptance fence".into());
    }
    let sentinel = proof(
        trace,
        &[
            "native-sentinel-started",
            "native-sentinel-joined",
            "native-sentinel-complete",
        ],
    )?;
    check_binding(&sentinel)?;
    if sentinel
        .iter()
        .any(|entry| entry.origin != "native-observation")
        || !sentinel.windows(2).all(|pair| {
            super::wire::decimal(&pair[0].sequence).unwrap_or(u64::MAX)
                < super::wire::decimal(&pair[1].sequence).unwrap_or(0)
        })
    {
        return Err("native sentinel did not start, join and complete in order".into());
    }
    let provider = unique(trace, "provider-complete")?;
    if super::wire::decimal(&provider.sequence)? >= super::wire::decimal(&sentinel[0].sequence)? {
        return Err("native sentinel started before provider completion".into());
    }
    if trace.iter().any(|entry| {
        entry.document == hidden.document
            && entry.kind == "visible"
            && super::wire::decimal(&entry.sequence).unwrap_or(0)
                > super::wire::decimal(&hidden.sequence).unwrap_or(u64::MAX)
    }) {
        return Err("workspace shown after accepted hiding".into());
    }
    let release = if variant == "l02-lost-reply" {
        if trace
            .iter()
            .filter(|entry| entry.kind == "close-status-read")
            .count()
            != 2
        {
            return Err("lost reply requires exactly two status reads".into());
        }
        let held = unique(trace, "cleanup-delivery-held")?;
        if super::wire::decimal(&held.sequence)? <= super::wire::decimal(&hidden.sequence)? {
            return Err("cleanup effect held before confirmed native hiding".into());
        }
        unique(trace, "cleanup-delivery-released")?
    } else {
        let timer = unique(trace, "hidden-timer-observed")?;
        let ipc = unique(trace, "hidden-ipc-observed")?;
        let release = unique(trace, "hidden-check-released")?;
        let request = unique(trace, "status-requested")?;
        let ready = unique(trace, "status-ready")?;
        let reserved: Vec<_> = trace
            .iter()
            .filter(|entry| entry.kind == "creation-reserved" && entry.detail == "status")
            .collect();
        let created: Vec<_> = trace
            .iter()
            .filter(|entry| entry.kind == "creation-returned" && entry.detail == "status")
            .collect();
        let visible: Vec<_> = trace
            .iter()
            .filter(|entry| entry.kind == "visible" && entry.detail == "status")
            .collect();
        if reserved.len() != 1
            || created.len() != 1
            || visible.len() != 1
            || ready.document == hidden.document
            || ready.origin != "application-report"
            || ready.attempt != hidden.attempt
            || ready.generation != hidden.generation
            || [reserved[0], created[0], visible[0]].iter().any(|entry| {
                entry.origin != "native-observation"
                    || entry.document != ready.document
                    || entry.attempt != hidden.attempt
                    || entry.generation != hidden.generation
            })
        {
            return Err("missing independent native status creation and readiness".into());
        }
        let status_order = [request, reserved[0], created[0], visible[0], ready];
        if !status_order.windows(2).all(|pair| {
            pair[0].sequence.parse::<u64>().unwrap_or(u64::MAX)
                < pair[1].sequence.parse::<u64>().unwrap_or(0)
        }) {
            return Err("status creation evidence reordered".into());
        }
        let status_destroy_request = unique(trace, "status-destroy-requested")?;
        let status_destroy_return = unique(trace, "status-destroy-request-returned")?;
        let destroyed: Vec<_> = trace
            .iter()
            .filter(|entry| entry.kind == "destroyed" && entry.document == ready.document)
            .collect();
        if destroyed.len() != 1
            || destroyed[0].origin != "native-hook"
            || status_destroy_request.origin != "native-observation"
            || status_destroy_return.origin != "native-observation"
        {
            return Err("missing separate native status destruction".into());
        }
        check_binding(&[
            ready,
            status_destroy_request,
            status_destroy_return,
            destroyed[0],
        ])?;
        if super::wire::decimal(&status_destroy_request.sequence)?
            >= super::wire::decimal(&status_destroy_return.sequence)?
            || super::wire::decimal(&status_destroy_request.sequence)?
                >= super::wire::decimal(&destroyed[0].sequence)?
        {
            return Err("status destruction observation preceded its request".into());
        }
        check_binding(&[hidden, timer, ipc, release])?;
        let released: u64 = release.sequence.parse().map_err(|_| "invalid ordinal")?;
        for probe in [timer, ipc, ready] {
            if probe
                .sequence
                .parse::<u64>()
                .map_err(|_| "invalid ordinal")?
                >= released
            {
                return Err("hidden release preceded continuation or status readiness".into());
            }
        }
        if variant == "l04-other-application" {
            let notification = unique(trace, "hidden-probes-ready-sent")?;
            let operator = unique(trace, "operator-switched-application")?;
            if notification.origin != "native-observation" || notification.detail != PROBES_READY {
                return Err("invalid native status readiness notification".into());
            }
            check_binding(&[ready, notification, operator])?;
            let notification_sequence = super::wire::decimal(&notification.sequence)?;
            if super::wire::decimal(&ready.sequence)? >= notification_sequence
                || super::wire::decimal(&operator.sequence)? <= notification_sequence
            {
                return Err("status readiness notification out of order".into());
            }
            if operator.document != ready.document
                || operator.attempt != hidden.attempt
                || operator.generation != hidden.generation
            {
                return Err("operator report lacks actual status binding".into());
            }
            for probe in [timer, ipc] {
                if probe
                    .sequence
                    .parse::<u64>()
                    .map_err(|_| "invalid ordinal")?
                    >= notification
                        .sequence
                        .parse::<u64>()
                        .map_err(|_| "invalid ordinal")?
                {
                    return Err("operator report preceded both continuations".into());
                }
            }
        } else if trace.iter().any(|entry| {
            matches!(
                entry.kind.as_str(),
                "operator-switched-application" | "hidden-probes-ready-sent"
            )
        }) {
            return Err("automatic hidden case cannot certify operator switch".into());
        }
        let start: u64 = hidden.sequence.parse().map_err(|_| "invalid ordinal")?;
        for entry in trace {
            let ordinal: u64 = entry.sequence.parse().map_err(|_| "invalid ordinal")?;
            if entry.document == hidden.document
                && ordinal > start
                && ordinal < released
                && entry.kind == "focus-changed"
                && (entry.origin != "native-hook"
                    || !matches!(entry.detail.as_str(), "focused" | "unfocused")
                    || entry.attempt != hidden.attempt
                    || entry.generation != hidden.generation)
            {
                return Err("focus observation has forged source or binding".into());
            }
            if entry.document == hidden.document
                && ordinal > start
                && ordinal < released
                && !matches!(
                    entry.kind.as_str(),
                    "focus-changed"
                        | "status-requested"
                        | "hidden-ipc-scheduled"
                        | "hidden-ipc-completion-sent"
                        | "hidden-timer-observed"
                        | "hidden-ipc-observed"
                )
            {
                return Err("unapproved workspace traffic during hidden interval".into());
            }
        }
        release
    };
    check_binding(&[hidden, release, consumer])?;
    if release
        .sequence
        .parse::<u64>()
        .map_err(|_| "invalid ordinal")?
        >= consumer
            .sequence
            .parse::<u64>()
            .map_err(|_| "invalid ordinal")?
    {
        return Err("consumer completed before recovery or hidden release".into());
    }
    Ok(())
}
