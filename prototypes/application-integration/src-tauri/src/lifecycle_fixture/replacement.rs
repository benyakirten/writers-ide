//! Closed constants and canonical evidence for replacement and native Quit races.
use crate::plugin_management::lifecycle::{CloseTag, Owner};
use serde::{Deserialize, Serialize};

pub(super) const CASES: &[&str] = &[
    "l08-reopen-frontend",
    "l08-reopen-native",
    "l06-old-incarnation-replay",
    "l07-completion-loss",
    "l07-destroy-during-create",
    "l09-before-create",
];
pub(super) fn selected(variant: &str) -> bool {
    CASES.contains(&variant) || quit_race(variant)
}
pub(super) const QUIT_CASES: &[&str] = &[
    "l09-during-create",
    "l09-before-admit",
    "l09-before-show",
    "l09-show-success",
    "l09-show-uncertain",
];
pub(super) fn quit_race(variant: &str) -> bool {
    QUIT_CASES.contains(&variant)
}
pub(super) fn quit_gate(variant: &str) -> Option<&'static str> {
    match variant {
        "l09-during-create" => Some("quit-during-create"),
        "l09-before-admit" => Some("quit-before-admit"),
        "l09-before-show" => Some("quit-before-show"),
        "l09-show-success" | "l09-show-uncertain" => Some("quit-show-result"),
        _ => None,
    }
}
pub(super) fn incomplete(variant: &str) -> bool {
    matches!(
        variant,
        "l07-completion-loss" | "l07-destroy-during-create" | "l09-show-uncertain"
    )
}
pub(super) const EMPTY_HASH: &str =
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
pub(super) const EMPTY_SENTINEL: &str = "empty-replacement-document";
pub(super) const EXTRA_SHOW_REOPEN: &str =
    "fixed Reopen after withheld Show; no new candidate allowed";
pub(super) const RECORDS: &[(&str, &str, &str)] = &[
    (
        "replacement-build-returned-hidden",
        "native-observation",
        "native build returned; replacement visibility false",
    ),
    (
        "replacement-created-delivered",
        "native-observation",
        "actual creation success delivered to shared model",
    ),
    (
        "replacement-ready-observed",
        "application-report",
        "inert replacement page reports attached sink ready",
    ),
    (
        "replacement-admitted",
        "native-observation",
        "shared model admitted exact hidden replacement; no starts granted",
    ),
    (
        "replacement-show-requested",
        "native-observation",
        "native Show requested after exact admission",
    ),
    (
        "replacement-visible",
        "native-observation",
        "native replacement visibility true after Show",
    ),
    (
        "replacement-shown-delivered",
        "native-observation",
        "actual Show success delivered; replacement is current",
    ),
    (
        "replacement-start-granted",
        "native-observation",
        "one initialization grant after Show and predecessor status destruction",
    ),
    (
        "status-readonly",
        "native-observation",
        "predecessor released; status controls revoked without retargeting",
    ),
    (
        "fixture-reopen-injected",
        "fixture-failpoint",
        "fixed native Reopen stimulus; not an OS route",
    ),
    (
        "reopen-coalesced",
        "native-observation",
        "one retained Reopen; held barrier still blocks replacement",
    ),
    (
        "fixture-quit-injected",
        "fixture-failpoint",
        "fixed native Quit before replacement registration; not an OS route",
    ),
    (
        "model-exit-permit-issued",
        "native-observation",
        "shared model issued graceful exit permit after fixture Quit",
    ),
    (
        "model-exit-permit-consumed",
        "native-observation",
        "exact shared-model exit permit consumed once after status retirement",
    ),
    (
        "creation-delivery-withheld",
        "fixture-failpoint",
        "actual hidden build retained; Created completion not delivered",
    ),
    (
        "replacement-ownership-retained",
        "native-observation",
        "uncertain or incomplete creation retained; no admission, Show or starts",
    ),
    (
        "replacement-show-ready",
        "native-observation",
        "admission complete; native Show not dispatched",
    ),
    (
        "replacement-show-dispatch-started",
        "native-observation",
        "native-only begin_show succeeded; Show may expose document",
    ),
    (
        "replacement-show-dispatch-refused",
        "native-observation",
        "pending Show refused after native Quit; no Show dispatched",
    ),
    (
        "show-completion-held",
        "fixture-failpoint",
        "actual native Show observed; model completion held",
    ),
    (
        "show-completion-withheld",
        "fixture-failpoint",
        "actual Show completion not delivered; model outcome unresolved",
    ),
    (
        "quit-race-retained",
        "native-observation",
        "Quit retained unresolved Show; no starts, disposal or new replacement",
    ),
    (
        "replacement-abort-requested",
        "native-observation",
        "shared model requested destruction of never-shown candidate",
    ),
    (
        "replacement-abort-delivered",
        "native-observation",
        "exact native candidate destruction delivered; reservation released",
    ),
    (
        "replacement-consent-issued",
        "native-observation",
        "fresh visible decision issued without initialization permission",
    ),
    (
        "replacement-consent-cancelled",
        "application-report",
        "consent-only decision cancelled; visible bootstrap retained",
    ),
    (
        "shown-quit-close-requested",
        "native-observation",
        "shared model requested a fresh close for shown replacement",
    ),
    (
        "quit-race-reopen-refused",
        "native-observation",
        "Reopen refused while Quit retains unresolved Show",
    ),
    (
        "old-destruction-rejected",
        "native-observation",
        "retired owner refused; current visible workspace unchanged",
    ),
];
pub(super) const EXTRA_REOPEN: &str =
    "fixed Reopen after withheld creation; no new candidate allowed";
pub(super) const GATES: &[&str] = &[
    "predecessor-frontend",
    "predecessor-native",
    "before-replacement-registration",
    "replacement-creation-delivery",
    "quit-during-create",
    "quit-before-admit",
    "quit-before-show",
    "quit-show-result",
];

fn scalar<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .unwrap()
        .as_str()
        .unwrap()
        .into()
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CloseBinding {
    pub service: String,
    pub document: String,
    pub request: String,
    pub attempt: String,
    pub fence: String,
    pub generation: String,
}
impl CloseBinding {
    pub fn from_tag(tag: &CloseTag) -> Self {
        Self {
            service: scalar(&tag.owner.service),
            document: scalar(&tag.owner.document),
            request: scalar(&tag.request),
            attempt: scalar(&tag.attempt),
            fence: scalar(&tag.fence),
            generation: tag.generation.get().to_string(),
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if [
            &self.service,
            &self.document,
            &self.request,
            &self.attempt,
            &self.fence,
        ]
        .iter()
        .any(|value| !super::wire::hex(value, 32))
        {
            return Err("invalid close binding identity".into());
        }
        let identities: std::collections::BTreeSet<_> = [
            &self.service,
            &self.document,
            &self.request,
            &self.attempt,
            &self.fence,
        ]
        .into_iter()
        .collect();
        if identities.len() != 5 {
            return Err("close identities reused across roles".into());
        }
        super::wire::decimal(&self.generation)?;
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RegistrationDetail {
    pub service: String,
    pub predecessor: Option<CloseBinding>,
}
impl RegistrationDetail {
    pub fn new(owner: &Owner, predecessor: Option<&CloseTag>) -> Self {
        Self {
            service: scalar(&owner.service),
            predecessor: predecessor.map(CloseBinding::from_tag),
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct ReplayDetail {
    pub source_sequence: String,
}

pub(super) fn required(variant: &str) -> &'static [&'static str] {
    match variant {
        "l08-reopen-frontend" => &[
            "native-reopen-during-frontend-barrier",
            "one-pending-reopen",
            "immediate-status",
            "no-overlapping-workspace",
            "replacement-after-all-barriers",
        ],
        "l08-reopen-native" => &[
            "native-reopen-during-native-barrier",
            "one-pending-reopen",
            "immediate-status",
            "no-overlapping-workspace",
            "replacement-after-all-barriers",
        ],
        "l06-old-incarnation-replay" => &[
            "replay-labelled-as-injection",
            "old-destroy-cannot-release-current-owner",
        ],
        "l07-completion-loss" => &[
            "registered-before-create",
            "real-hidden-window-built",
            "creation-delivery-suppressed",
            "uncertain-ownership-retained",
            "no-replacement-or-admission",
        ],
        "l07-destroy-during-create" => &[
            "registered-before-create",
            "exact-destruction-during-create-retained",
            "no-replacement-or-admission",
        ],
        "l09-before-create" => &[
            "explicit-before-create-barrier",
            "native-quit-wins",
            "no-managed-start",
        ],
        "l09-during-create" => &[
            "explicit-during-create-barrier",
            "native-quit-wins",
            "created-owner-retained-until-destroyed",
            "no-managed-start",
        ],
        "l09-before-admit" => &[
            "explicit-before-admit-barrier",
            "native-quit-wins",
            "no-managed-start",
        ],
        "l09-before-show" => &[
            "explicit-before-show-barrier",
            "native-quit-wins",
            "unshown-replacement-not-started",
        ],
        "l09-show-success" => &[
            "quit-during-show-barrier",
            "actual-show-observed",
            "fresh-visible-loss-decision",
            "predecessor-consent-not-reused",
        ],
        "l09-show-uncertain" => &[
            "quit-during-show-barrier",
            "uncertain-show-retains-owner",
            "no-second-replacement",
        ],
        _ => &[],
    }
}
