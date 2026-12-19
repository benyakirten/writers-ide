use super::super::*;
use super::{ActivationId, Catalog, Diagnostic, List, Nullable, ProtocolVersion};
use serde::{de, Deserialize, Deserializer, Serialize};

macro_rules! record {
    ($name:ident { $($field:ident : $ty:ty),* $(,)? }) => {
        #[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        pub(crate) struct $name { $(pub(crate) $field: $ty),* }
    };
}
macro_rules! words {
    ($name:ident { $($variant:ident),* $(,)? }) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub(crate) enum $name { $($variant),* }
    };
}
record!(AttachRequest {
    version: ProtocolVersion,
    operation: AttachOperation
});
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum AttachOperation {
    Attach { catalog: Catalog },
}
record!(ReattachRequest {
    version: ProtocolVersion,
    service: ServiceId,
    document: DocumentId,
    operation: ReattachOperation
});
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum ReattachOperation {
    Reattach {},
}
record!(Request {
    version: ProtocolVersion,
    service: ServiceId,
    document: DocumentId,
    attachment: AttachmentId,
    operation: Operation
});
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Operation {
    Observe {
        observation: Observation,
    },
    Review {
        request: ReviewRequest,
    },
    Confirm {
        review: ReviewId,
        sequence: Counter,
        consent: bool,
    },
    CancelReview {
        review: ReviewId,
    },
    Result {
        sequence: Counter,
    },
    ResultAck {
        sequence: Counter,
        result_version: Counter,
    },
    Status {},
    PrepareAck {
        action: ActionId,
        execution_sequence: Counter,
        fence: FenceId,
        generation: Counter,
        accepted: bool,
    },
    Applied {
        action: ActionId,
        execution_sequence: Counter,
        delivery_sequence: Counter,
        fence: FenceId,
        source_revision: Counter,
        report: Report,
    },
    StatusAck {
        delivery_sequence: Counter,
    },
    Renew {
        challenge: ChallengeId,
        request_sequence: Counter,
    },
    ReconcileAction {
        action: ActionId,
        execution_sequence: Counter,
        consumed: Nullable<ConsumedExecution>,
        observation: Observation,
    },
    CloseDecision(CloseDecision),
    CloseStatus {
        request: CloseRequestId,
    },
    CleanupAck {
        attempt: CleanupAttemptId,
        fence: FenceId,
        document_generation: Counter,
        outcome: CleanupOutcome,
        diagnostic: Nullable<Diagnostic>,
    },
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "decision",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum CloseDecision {
    Accept {
        request: CloseRequestId,
        document_generation: Counter,
    },
    Cancel {
        request: CloseRequestId,
    },
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum ReviewRequest {
    Choice { component: Component, enabled: bool },
    Retry { target: InstanceId },
    Policy { policy: Policy },
}
words!(CleanupOutcome { Complete, Failed });
words!(InstanceStatus {
    Inactive,
    Active,
    Failed
});
words!(Setup {
    NotRun,
    Succeeded,
    Failed
});
record!(History {
    blocked: bool,
    setup: Setup
});
record!(Publication {
    alias: EditorAlias,
    activation_id: ActivationId
});
words!(EditorAlias { Editor });
record!(InstanceObservation { status: InstanceStatus, activation_id: Nullable<ActivationId>, history: History, unavailable_required_publications: List<Publication, 1> });
record!(OwnedExecution {
    action: ActionId,
    execution_sequence: Counter
});
record!(ObservationFields {
    generation: Counter, source_revision: Counter, planning_current: bool, recorder_healthy: bool,
    entered: bool, execution_highwater: Counter, owned_execution: Nullable<OwnedExecution>,
    editor_integration: InstanceObservation, basic_menu: InstanceObservation,
});
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub(crate) struct Observation(pub(crate) ObservationFields);
impl<'de> Deserialize<'de> for Observation {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let fields = ObservationFields::deserialize(d)?;
        let invalid = || de::Error::custom("inconsistent observation");
        for instance in [&fields.editor_integration, &fields.basic_menu] {
            if instance.status == InstanceStatus::Active
                && (instance.activation_id.0.is_none()
                    || instance.history.setup != Setup::Succeeded)
            {
                return Err(invalid());
            }
            if instance.status != InstanceStatus::Active && instance.activation_id.0.is_some() {
                return Err(invalid());
            }
        }
        if !fields
            .editor_integration
            .unavailable_required_publications
            .0
            .is_empty()
        {
            return Err(invalid());
        }
        if let Some(publication) = fields
            .basic_menu
            .unavailable_required_publications
            .0
            .first()
        {
            if fields.editor_integration.activation_id.0.as_ref()
                != Some(&publication.activation_id)
            {
                return Err(invalid());
            }
        }
        if let Some(owned) = &fields.owned_execution.0 {
            if owned.execution_sequence == Counter::ZERO
                || owned.execution_sequence > fields.execution_highwater
            {
                return Err(invalid());
            }
        }
        Ok(Self(fields))
    }
}
words!(Outcome {
    Unchanged,
    Started,
    Stopped,
    Blocked,
    SetupFailed,
    Departed,
    Unfinished
});
record!(ComponentOutcome { outcome: Outcome, activation_id: Nullable<ActivationId> });
record!(Diagnostics { global: Nullable<Diagnostic>, editor_integration: Nullable<Diagnostic>, basic_menu: Nullable<Diagnostic> });
record!(Report {
    editor_integration: ComponentOutcome,
    basic_menu: ComponentOutcome,
    complete: bool,
    diagnostics: Diagnostics
});
record!(ConsumedExecution {
    action: ActionId,
    execution_sequence: Counter,
    report: Report
});
record!(Saved {
    revision: Counter,
    editor_enabled: bool,
    menu_enabled: bool,
    blocked_activation_policy: Policy
});
record!(InstanceTargets { editor_integration: Nullable<InstanceId>, basic_menu: Nullable<InstanceId> });
record!(Attached { saved: Saved, instance_targets: InstanceTargets, highest_reserved_sequence: Counter, next_sequence: Nullable<Counter>, renewal_challenge: ChallengeId });

// These are projections of the planner's changes/contexts/instances/starts/stops/consent.
// They contain no database keys, artifact identities, stamps or caller-supplied edits.
words!(BlockerCode {
    Disabled,
    RequiredProvider,
    RequiredPublication,
    ActivationFailed,
    ManualRetry,
    Static,
    NativeUnavailable,
    StylesUnavailable,
    InitialReview,
    ScopeChange,
    UnsupportedProfile
});
words!(RuntimeAction { None, Start, Stop });
record!(ChoiceDelta {
    component: Component,
    before: bool,
    after: bool
});
record!(ContextEffect { before: bool, effective: bool, blockers: List<BlockerCode, 8>, required: List<Component, 1> });
record!(InstanceEffect { observed: InstanceObservation, blockers: List<BlockerCode, 8>, action: RuntimeAction });
record!(ContextEffects {
    editor_integration: ContextEffect,
    basic_menu: ContextEffect
});
record!(InstanceEffects {
    editor_integration: InstanceEffect,
    basic_menu: InstanceEffect
});
record!(PlanFields { request: ReviewRequest, changes: List<ChoiceDelta, 2>, contexts: ContextEffects, instances: InstanceEffects, starts: List<Component, 2>, stops: List<Component, 2>, requires_consent: bool });
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub(crate) struct Plan(pub(crate) PlanFields);
impl<'de> Deserialize<'de> for Plan {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let fields = PlanFields::deserialize(d)?;
        if fields.changes.0.len() == 2
            && fields.changes.0[0].component == fields.changes.0[1].component
        {
            return Err(de::Error::custom("duplicate choice component"));
        }
        if fields
            .starts
            .0
            .iter()
            .any(|component| fields.stops.0.contains(component))
        {
            return Err(de::Error::custom("conflicting runtime actions"));
        }
        Ok(Self(fields))
    }
}
record!(Review {
    review: ReviewId,
    source_revision: Counter,
    generation: Counter,
    expires_in_ms: Counter,
    plan: Plan
});
words!(RefusalReason {
    InvalidInput,
    LimitExceeded,
    Busy,
    Stale,
    Unavailable,
    Expired,
    NotReserved
});
impl From<ProtocolError> for RefusalReason {
    fn from(value: ProtocolError) -> Self {
        match value {
            ProtocolError::InvalidInput => Self::InvalidInput,
            ProtocolError::LimitExceeded => Self::LimitExceeded,
            ProtocolError::Busy => Self::Busy,
            ProtocolError::Stale => Self::Stale,
            ProtocolError::Unavailable => Self::Unavailable,
            ProtocolError::Expired => Self::Expired,
            ProtocolError::NotReserved => Self::NotReserved,
        }
    }
}
record!(Refusal { reason: RefusalReason, diagnostic: Nullable<Diagnostic> });
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum Admission {
    Preparing {},
    Admitted {},
    NotAdmitted { reason: RefusalReason },
}
words!(Uncertainty {
    Transaction,
    Completion
});
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum Durable {
    NotAttempted {},
    NotNeeded {},
    Pending {},
    Saved { revision: Counter },
    Conflict {},
    KnownFailed {},
    Unknown { kind: Uncertainty },
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum Runtime {
    NotAttempted {},
    Pending {},
    Complete { outcomes: RuntimeOutcomes },
    Unfinished { outcomes: RuntimeOutcomes },
}
// Receipt diagnostics have one global and two component slots. Do not duplicate
// the applied report's diagnostic text inside the runtime dimension.
record!(RuntimeOutcomes {
    editor_integration: ComponentOutcome,
    basic_menu: ComponentOutcome
});
record!(Receipt {
    sequence: Counter,
    result_version: Counter,
    admission: Admission,
    durable: Durable,
    runtime: Runtime,
    diagnostics: Diagnostics
});
words!(ClosePhase {
    Open,
    AwaitingDocumentDecision,
    Closing,
    Finalizing,
    CleanupFailed,
    Idle,
    Exiting
});
record!(Close { request: CloseRequestId, phase: ClosePhase, document_generation: Nullable<Counter>, attempt: Nullable<CleanupAttemptId>, diagnostic: Nullable<Diagnostic>, quit: bool, reopen: bool });
record!(ComponentStatus { observation: InstanceObservation, target: Nullable<InstanceId>, blockers: List<BlockerCode, 8> });
// Receipts and close progress have separate bounded messages. Status references
// the current explicit sequence and carries system results without nesting more
// diagnostic sets into its three diagnostic slots.
record!(Status { saved: Saved, generation: Counter, planning_current: bool, recorder_healthy: bool, editor_integration: ComponentStatus, basic_menu: ComponentStatus, execution: Nullable<OwnedExecution>, current_sequence: Nullable<Counter>, system_runtime: Nullable<Runtime>, diagnostics: Diagnostics });
record!(Reply {
    version: ProtocolVersion,
    service: ServiceId,
    document: DocumentId,
    attachment: AttachmentId,
    body: ReplyBody
});
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum ReplyBody {
    Attached {
        attached: Attached,
    },
    Status {
        status: Status,
    },
    Review {
        review: Review,
    },
    Receipt {
        receipt: Receipt,
    },
    Expired {
        sequence: Counter,
    },
    NotReserved {
        sequence: Counter,
    },
    Acknowledged {},
    Renewed {
        request_sequence: Counter,
        challenge: ChallengeId,
        remaining_lease_ms: Counter,
    },
    Close {
        close: Close,
    },
    Refused {
        refusal: Refusal,
    },
}
record!(InitialRefusal {
    version: ProtocolVersion,
    body: InitialRefusalBody
});
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum InitialRefusalBody {
    Refused { refusal: Refusal },
}
record!(Event {
    version: ProtocolVersion,
    service: ServiceId,
    document: DocumentId,
    attachment: AttachmentId,
    delivery_sequence: Counter,
    body: EventBody
});
record!(ExecutionBinding {
    action: ActionId,
    execution_sequence: Counter,
    fence: FenceId,
    expected_generation: Counter
});
record!(ComponentWork { action: RuntimeAction, target: Nullable<InstanceId>, activation_id: Nullable<ActivationId>, allow_retry: bool });
record!(Work {
    editor_integration: ComponentWork,
    basic_menu: ComponentWork
});
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum EventBody {
    SavedState {
        saved: Saved,
    },
    Status {
        status: Box<Status>,
    },
    Prepare {
        binding: ExecutionBinding,
        source_revision: Counter,
        expires_in_ms: Counter,
    },
    ReleasePreparation {
        binding: ExecutionBinding,
    },
    Execute {
        binding: ExecutionBinding,
        source_revision: Counter,
        work: Work,
    },
    Retire {
        attempt: CleanupAttemptId,
        fence: FenceId,
        document_generation: Counter,
    },
    ServiceUnavailable {
        diagnostic: Nullable<Diagnostic>,
    },
    CloseProgress {
        close: Close,
    },
    ReconcileAction {
        action: ActionId,
        execution_sequence: Counter,
    },
}
// A separate entry has no choice, observation, execution, or native-evidence variants.
record!(ShutdownRequest {
    version: ProtocolVersion,
    operation: ShutdownOperation
});
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum ShutdownOperation {
    Connect {},
    Status {
        attempt: CleanupAttemptId,
    },
    KeepWaiting {
        attempt: CleanupAttemptId,
    },
    PrepareForce {
        attempt: CleanupAttemptId,
    },
    CancelForce {
        attempt: CleanupAttemptId,
    },
    ConfirmForce {
        attempt: CleanupAttemptId,
        token: ForceToken,
        warning_version: Counter,
    },
}
record!(ShutdownReply {
    version: ProtocolVersion,
    body: ShutdownReplyBody
});
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum ShutdownReplyBody {
    Status {
        close: Close,
    },
    Acknowledged {},
    Refused {
        refusal: Refusal,
    },
    ForcePrepared {
        attempt: CleanupAttemptId,
        token: ForceToken,
        warning_version: Counter,
        expires_in_ms: Counter,
        diagnostic: Nullable<Diagnostic>,
    },
}
