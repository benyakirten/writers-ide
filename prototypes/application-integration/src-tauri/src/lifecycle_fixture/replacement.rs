//! Closed constants and canonical evidence for the approved six-case slice.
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
    CASES.contains(&variant)
}
pub(super) fn incomplete(variant: &str) -> bool {
    matches!(variant, "l07-completion-loss" | "l07-destroy-during-create")
}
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
        _ => &[],
    }
}
