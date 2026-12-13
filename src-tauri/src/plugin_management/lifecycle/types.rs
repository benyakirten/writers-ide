use super::super::{
    CleanupAttemptId, CloseRequestId, Counter, DocumentId, FenceId, ForceToken, ServiceId,
};

// None of these host inputs or effects implement Deserialize. A transport adapter
// must authenticate the actual document before forwarding application reports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Owner {
    pub service: ServiceId,
    pub document: DocumentId,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CloseTag {
    pub owner: Owner,
    pub request: CloseRequestId,
    pub attempt: CleanupAttemptId,
    pub fence: FenceId,
    pub generation: Counter,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ReplacementTag {
    pub predecessor: CloseTag,
    pub owner: Owner,
    pub generation: Counter,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Platform {
    MacOs,
    Windows,
    Linux,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Phase {
    Open,
    AwaitingDocumentDecision,
    Closing,
    Finalizing,
    CleanupFailed,
    Idle,
    Exiting,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Barrier {
    NotRequested,
    Pending,
    Complete,
    Failed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Failure {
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CloseOutcome {
    Awaiting,
    Cancelled,
    Accepted,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CloseStatus {
    pub tag: CloseTag,
    pub outcome: CloseOutcome,
    pub phase: Phase,
    pub accepted_generation: Option<Counter>,
    pub attempt: Option<CleanupAttemptId>,
    pub quit: bool,
    pub reopen: bool,
    pub host: Barrier,
    pub drain: Barrier,
    pub destroyed: bool,
    pub failure: Option<Failure>,
    pub unfinished_termination: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ForceWarning {
    pub tag: CloseTag,
    pub status_document: DocumentId,
    pub token: ForceToken,
    pub version: Counter,
    pub expires_at_ms: u64,
    // A force result is never a successful graceful-cleanup result.
    pub unfinished_cleanup: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ExitPermit {
    pub tag: CloseTag,
    pub unfinished_cleanup: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Effect {
    RetireReviewsAndPause {
        tag: CloseTag,
    },
    RequestDocumentDecision {
        tag: CloseTag,
    },
    ReleaseDocumentFence {
        tag: CloseTag,
    },
    CaptureBeforeResume {
        tag: CloseTag,
    },
    Hide {
        tag: CloseTag,
    },
    // This fence dominates all delayed preparation/execution/release messages.
    // Cleanup awaits entered work and disposes consumers before providers.
    CleanupHost {
        tag: CloseTag,
    },
    // The driver must finish admitted saves/results, settings shutdown, registry
    // shutdown and location release before reporting success for this effect.
    DrainNative {
        tag: CloseTag,
    },
    Destroy {
        tag: CloseTag,
    },
    ShowStatus {
        tag: CloseTag,
    },
    SuspendStarts {
        owner: Owner,
        generation: Counter,
    },
    // Creation is hidden, mutation-fenced and without managed-start authority.
    // Registration and lifetime tracking already exist when this effect is emitted.
    CreateReplacement {
        tag: ReplacementTag,
    },
    AdmitReplacement {
        tag: ReplacementTag,
    },
    // Pending instruction only. Native dispatch requires begin_show first.
    ShowReplacement {
        tag: ReplacementTag,
    },
    // No host was authorized to start. Still await actual native destruction.
    DestroyReplacement {
        tag: ReplacementTag,
    },
    RequestCloseForShownReplacement {
        tag: ReplacementTag,
        generation: Counter,
    },
    ShowUnavailable {
        owner: Owner,
        generation: Counter,
        failure: Failure,
    },
    ReplacementReady {
        predecessor: CloseTag,
    },
    EnterIdle {
        tag: CloseTag,
    },
    Exit {
        permit: ExitPermit,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CreationResult {
    Created,
    // Even a reported creation failure may have left a native incarnation alive.
    FailedOrUncertain,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Completion {
    Hidden {
        tag: CloseTag,
        success: bool,
    },
    HostCleanup {
        tag: CloseTag,
        success: bool,
    },
    NativeDrain {
        tag: CloseTag,
        success: bool,
    },
    DestroyRequested {
        tag: CloseTag,
        success: bool,
    },
    FreshCapture {
        tag: CloseTag,
        generation: Counter,
    },
    Created {
        tag: ReplacementTag,
        result: CreationResult,
    },
    Admitted {
        tag: ReplacementTag,
        success: bool,
    },
    Shown {
        tag: ReplacementTag,
        success: bool,
    },
    ReplacementDestroyRequested {
        tag: ReplacementTag,
        success: bool,
    },
}

// Only native hooks may supply these events. Destruction is never inferred from
// an application ACK, pagehide, a send result or a successful destroy request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum NativeEvidence {
    Destroyed { owner: Owner },
    RegistryInvalidated { owner: Owner, generation: Counter },
    DocumentUncertain { owner: Owner, generation: Counter },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReplacementStage {
    Creating,
    Admitting,
    ReadyToShow,
    Showing,
    Destroying,
    Uncertain,
}

#[derive(Clone, Debug)]
pub(super) struct Replacement {
    pub tag: ReplacementTag,
    pub stage: ReplacementStage,
    pub destroy_requested: bool,
    pub may_have_writing: bool,
}

#[derive(Clone, Debug)]
pub(super) struct CloseRecord {
    pub tag: CloseTag,
    pub outcome: CloseOutcome,
    pub accepted_at_ms: Option<u64>,
    pub host: Barrier,
    pub drain: Barrier,
    pub hide: Barrier,
    pub destroy: Barrier,
    pub destroyed: bool,
    pub status_requested: bool,
    pub failure: Option<Failure>,
}
