//! Closed session-close messages. Decoding validates shape, not native caller authority.
use super::super::{
    lifecycle::{
        Barrier, CloseOutcome, CloseStatus, CloseTag, Failure, ForceWarning, Owner, Phase,
    },
    wire::{self, ProtocolVersion, CONTROL_CAP},
    CleanupAttemptId, CloseRequestId, Counter, DocumentId, FenceId, ForceToken, ProtocolError,
    ServiceId,
};
use serde::{
    de::{self, DeserializeOwned, MapAccess, Visitor},
    Deserialize, Deserializer, Serialize, Serializer,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WorkspaceRequest {
    pub(crate) owner: Option<Owner>,
    pub(crate) operation: WorkspaceOperation,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum WorkspaceOperation {
    #[serde(deserialize_with = "empty_operation")]
    Attach,
    #[serde(deserialize_with = "empty_operation")]
    Read,
    Fenced {
        #[serde(deserialize_with = "decode_tag")]
        tag: CloseTag,
        generation: Counter,
    },
    Cancel {
        #[serde(deserialize_with = "decode_tag")]
        tag: CloseTag,
    },
    Accept {
        #[serde(deserialize_with = "decode_tag")]
        tag: CloseTag,
    },
    HostComplete {
        #[serde(deserialize_with = "decode_tag")]
        tag: CloseTag,
        success: bool,
    },
    ResumeReady {
        #[serde(deserialize_with = "decode_tag")]
        tag: CloseTag,
        generation: Counter,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct StatusRequest {
    pub(crate) document: Option<DocumentId>,
    pub(crate) operation: StatusOperation,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum StatusOperation {
    #[serde(deserialize_with = "empty_operation")]
    Connect,
    Read {
        #[serde(deserialize_with = "decode_tag")]
        tag: CloseTag,
    },
    KeepWaiting {
        #[serde(deserialize_with = "decode_tag")]
        tag: CloseTag,
    },
    CancelForce {
        #[serde(deserialize_with = "decode_tag")]
        tag: CloseTag,
    },
    PrepareForce {
        #[serde(deserialize_with = "decode_tag")]
        tag: CloseTag,
    },
    ConfirmForce {
        #[serde(deserialize_with = "decode_tag")]
        tag: CloseTag,
        token: ForceToken,
        warning_version: Counter,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Reply {
    Attached(State),
    Connected { document: DocumentId, state: State },
    State(State),
    ForceWarning(ForceWarning),
    Refused(Refusal),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct State {
    pub(crate) owner: Option<Owner>,
    pub(crate) generation: Counter,
    pub(crate) close: Option<CloseStatus>,
    pub(crate) fenced: bool,
    pub(crate) release: Option<CloseTag>,
    pub(crate) managed_starts_allowed: bool,
    pub(crate) native_finalization_pending: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Refusal {
    Invalid,
    Stale,
    Busy,
    Unavailable,
    Exhausted,
}

#[derive(Deserialize, Serialize)]
#[serde(remote = "Owner", deny_unknown_fields)]
struct WireOwner {
    service: ServiceId,
    document: DocumentId,
}

#[derive(Deserialize, Serialize)]
#[serde(remote = "CloseTag", deny_unknown_fields)]
struct WireTag {
    #[serde(
        serialize_with = "WireOwner::serialize",
        deserialize_with = "decode_owner"
    )]
    owner: Owner,
    request: CloseRequestId,
    attempt: CleanupAttemptId,
    fence: FenceId,
    generation: Counter,
}

#[derive(Deserialize)]
#[serde(transparent)]
struct OwnerValue(#[serde(with = "WireOwner")] Owner);

#[derive(Deserialize)]
#[serde(transparent)]
struct TagValue(#[serde(with = "WireTag")] CloseTag);

// Derived struct readers also accept positional arrays. The wire requires objects.
pub(in crate::plugin_management) fn object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<T, D::Error> {
    struct Object<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
        type Value = T;

        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("a JSON object")
        }

        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
            T::deserialize(de::value::MapAccessDeserializer::new(map))
        }
    }
    d.deserialize_map(Object(std::marker::PhantomData))
}

fn decode_owner<'de, D: Deserializer<'de>>(d: D) -> Result<Owner, D::Error> {
    object::<_, OwnerValue>(d).map(|value| value.0)
}

fn decode_tag<'de, D: Deserializer<'de>>(d: D) -> Result<CloseTag, D::Error> {
    object::<_, TagValue>(d).map(|value| value.0)
}

fn empty_operation<'de, D: Deserializer<'de>>(d: D) -> Result<(), D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Empty {}

    object::<_, Empty>(d).map(|_| ())
}

// A missing binding differs from explicit null, which is never a request binding.
fn present_document<'de, D: Deserializer<'de>>(d: D) -> Result<Option<DocumentId>, D::Error> {
    DocumentId::deserialize(d).map(Some)
}

fn present_owner<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Owner>, D::Error> {
    decode_owner(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkspaceFrame {
    #[serde(rename = "version")]
    _version: ProtocolVersion,
    #[serde(default, deserialize_with = "present_owner")]
    owner: Option<Owner>,
    #[serde(deserialize_with = "object")]
    operation: WorkspaceOperation,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusFrame {
    #[serde(rename = "version")]
    _version: ProtocolVersion,
    #[serde(default, deserialize_with = "present_document")]
    document: Option<DocumentId>,
    #[serde(deserialize_with = "object")]
    operation: StatusOperation,
}

fn decode<T: DeserializeOwned>(raw: &[u8]) -> Result<T, ProtocolError> {
    wire::preflight(raw, CONTROL_CAP)?;
    serde_json::from_slice(raw).map_err(|_| ProtocolError::InvalidInput)
}

pub(crate) fn decode_workspace(raw: &[u8]) -> Result<WorkspaceRequest, ProtocolError> {
    let frame: WorkspaceFrame = decode(raw)?;
    let owner = frame.owner;
    match (&owner, &frame.operation) {
        (None, WorkspaceOperation::Attach) | (Some(_), WorkspaceOperation::Read) => {}
        (
            Some(owner),
            WorkspaceOperation::Fenced { tag, .. }
            | WorkspaceOperation::Cancel { tag }
            | WorkspaceOperation::Accept { tag }
            | WorkspaceOperation::HostComplete { tag, .. }
            | WorkspaceOperation::ResumeReady { tag, .. },
        ) if owner == &tag.owner => {}
        _ => return Err(ProtocolError::InvalidInput),
    }
    Ok(WorkspaceRequest {
        owner,
        operation: frame.operation,
    })
}

pub(crate) fn decode_status(raw: &[u8]) -> Result<StatusRequest, ProtocolError> {
    let frame: StatusFrame = decode(raw)?;
    if frame.document.is_none() != matches!(frame.operation, StatusOperation::Connect) {
        return Err(ProtocolError::InvalidInput);
    }
    Ok(StatusRequest {
        document: frame.document,
        operation: frame.operation,
    })
}

#[derive(Serialize)]
struct ReplyFrame<'a> {
    version: ProtocolVersion,
    body: ReplyBody<'a>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ReplyBody<'a> {
    Attached {
        state: StateValue<'a>,
    },
    Connected {
        document: &'a DocumentId,
        state: StateValue<'a>,
    },
    State {
        state: StateValue<'a>,
    },
    ForceWarning {
        #[serde(with = "WireWarning")]
        warning: &'a ForceWarning,
    },
    Refused {
        refusal: Refusal,
    },
}

#[derive(Serialize)]
#[serde(transparent)]
struct OwnerRef<'a>(#[serde(with = "WireOwner")] &'a Owner);

#[derive(Serialize)]
#[serde(transparent)]
struct TagRef<'a>(#[serde(with = "WireTag")] &'a CloseTag);

#[derive(Serialize)]
#[serde(transparent)]
struct CloseRef<'a>(#[serde(with = "WireClose")] &'a CloseStatus);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StateValue<'a> {
    owner: Option<OwnerRef<'a>>,
    generation: Counter,
    close: Option<CloseRef<'a>>,
    fenced: bool,
    release: Option<TagRef<'a>>,
    managed_starts_allowed: bool,
    native_finalization_pending: bool,
}

impl<'a> From<&'a State> for StateValue<'a> {
    fn from(value: &'a State) -> Self {
        Self {
            owner: value.owner.as_ref().map(OwnerRef),
            generation: value.generation,
            close: value.close.as_ref().map(CloseRef),
            fenced: value.fenced,
            release: value.release.as_ref().map(TagRef),
            managed_starts_allowed: value.managed_starts_allowed,
            native_finalization_pending: value.native_finalization_pending,
        }
    }
}

#[derive(Serialize)]
#[serde(remote = "CloseStatus", rename_all = "camelCase")]
struct WireClose {
    #[serde(with = "WireTag")]
    tag: CloseTag,
    #[serde(with = "WireOutcome")]
    outcome: CloseOutcome,
    #[serde(with = "WirePhase")]
    phase: Phase,
    accepted_generation: Option<Counter>,
    attempt: Option<CleanupAttemptId>,
    quit: bool,
    reopen: bool,
    #[serde(with = "WireBarrier")]
    host: Barrier,
    #[serde(with = "WireBarrier")]
    drain: Barrier,
    destroyed: bool,
    #[serde(serialize_with = "failure_code")]
    failure: Option<Failure>,
    unfinished_termination: bool,
}

#[derive(Serialize)]
#[serde(remote = "CloseOutcome", rename_all = "kebab-case")]
enum WireOutcome {
    Awaiting,
    Cancelled,
    Accepted,
}

#[derive(Serialize)]
#[serde(remote = "Phase", rename_all = "kebab-case")]
enum WirePhase {
    Open,
    AwaitingDocumentDecision,
    Closing,
    Finalizing,
    CleanupFailed,
    Idle,
    Exiting,
}

#[derive(Serialize)]
#[serde(remote = "Barrier", rename_all = "kebab-case")]
enum WireBarrier {
    NotRequested,
    Pending,
    Complete,
    Failed,
}

#[derive(Serialize)]
#[serde(remote = "Failure", rename_all = "kebab-case")]
enum WireFailure {
    Hide,
    HostCleanup,
    NativeDrain,
    Destroy,
    UnexpectedDestruction,
    RegistryInvalidated,
    DocumentUncertain,
    CreationUncertain,
    Admission,
    Show,
}

fn failure_code<S: Serializer>(value: &Option<Failure>, serializer: S) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    #[serde(transparent)]
    struct Code(#[serde(with = "WireFailure")] Failure);
    value.map(Code).serialize(serializer)
}

#[derive(Serialize)]
#[serde(remote = "ForceWarning", rename_all = "camelCase")]
struct WireWarning {
    #[serde(with = "WireTag")]
    tag: CloseTag,
    status_document: DocumentId,
    token: ForceToken,
    version: Counter,
    #[serde(serialize_with = "expiry_decimal")]
    expires_at_ms: u64,
    unfinished_cleanup: bool,
}

fn expiry_decimal<S: Serializer>(value: &u64, serializer: S) -> Result<S::Ok, S::Error> {
    // This is a native clock reading, not a W2 sequence counter.
    serializer.collect_str(value)
}

pub(crate) fn encode_reply(reply: &Reply) -> Result<Vec<u8>, ProtocolError> {
    let body = match reply {
        Reply::Attached(state) => ReplyBody::Attached {
            state: state.into(),
        },
        Reply::Connected { document, state } => ReplyBody::Connected {
            document,
            state: state.into(),
        },
        Reply::State(state) => ReplyBody::State {
            state: state.into(),
        },
        Reply::ForceWarning(warning) => ReplyBody::ForceWarning { warning },
        Reply::Refused(refusal) => ReplyBody::Refused { refusal: *refusal },
    };
    wire::encode(
        &ReplyFrame {
            version: ProtocolVersion,
            body,
        },
        CONTROL_CAP,
    )
}

#[cfg(test)]
#[path = "codec_tests.rs"]
mod tests;
