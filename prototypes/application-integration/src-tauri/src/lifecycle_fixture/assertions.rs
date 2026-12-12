//! Assertion provenance checks. A failpoint or application report cannot stand
//! in for an actual native callback, even when its detail text claims otherwise.
use super::report::Trace;
pub(super) const DESTROY_REQUEST_SUCCEEDED: &str = "success is request result only";
pub(super) fn validate(variant: &str, name: &str, entries: &[&Trace]) -> Result<(), String> {
    let expected: &[(&str, &str)] = match name {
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
