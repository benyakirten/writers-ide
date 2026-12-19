use super::*;

/// Supplied only by native assembly. Implementations must issue fresh random 128-bit IDs.
/// Tests may supply a deterministic sequence. This trait is never deserialized.
pub(crate) trait IdSource {
    fn next128(&mut self) -> [u8; 16];
}

pub(crate) struct Delivery {
    pub(crate) bytes: Vec<u8>,
    // The conservative call reservation follows the reply until transport drops it.
    pub(super) _reservation: Option<capacity::Reservation>,
}

pub(super) struct Retained {
    pub id: ReviewId,
    pub plan: planner::ReviewPlan,
    pub capture: receipts::Capture,
    pub expires: u64,
}

pub(super) enum ReadPurpose {
    Attach,
    Observe,
    Review(wire::ReviewRequest),
    Admit(receipts::Execution),
    System,
}

pub(super) struct Reading {
    pub tag: driver::Tag,
    pub purpose: ReadPurpose,
    pub reply: Option<capacity::Reservation>,
    pub binding: receipts::Caller,
}

pub(super) struct ActionPlan {
    pub capture: planner::Capture,
    pub tuple: receipts::Capture,
    pub write: planner::WriteIntent,
    pub execution: receipts::Execution,
    pub sequence: Option<Counter>,
}

pub(super) fn diagnostics() -> wire::Diagnostics {
    wire::Diagnostics {
        global: wire::Nullable(None),
        editor_integration: wire::Nullable(None),
        basic_menu: wire::Nullable(None),
    }
}

pub(super) fn saved(read: &BundledManagementRead) -> wire::Saved {
    wire::Saved {
        revision: Counter::new(read.choices.stamp.revision().value() as u64)
            .expect("registry revision is a protocol counter"),
        editor_enabled: read.choices.editor_enabled,
        menu_enabled: read.choices.menu_enabled,
        blocked_activation_policy: match read.blocked_activation_policy {
            crate::plugin_registry::BlockedActivationPolicy::Automatic => Policy::Automatic,
            crate::plugin_registry::BlockedActivationPolicy::Manual => Policy::Manual,
        },
    }
}

pub(super) fn close(value: lifecycle::CloseStatus) -> wire::Close {
    let phase = match value.phase {
        lifecycle::Phase::Open => wire::ClosePhase::Open,
        lifecycle::Phase::AwaitingDocumentDecision => wire::ClosePhase::AwaitingDocumentDecision,
        lifecycle::Phase::Closing => wire::ClosePhase::Closing,
        lifecycle::Phase::Finalizing => wire::ClosePhase::Finalizing,
        lifecycle::Phase::CleanupFailed => wire::ClosePhase::CleanupFailed,
        lifecycle::Phase::Idle => wire::ClosePhase::Idle,
        lifecycle::Phase::Exiting => wire::ClosePhase::Exiting,
    };
    wire::Close {
        request: value.tag.request,
        phase,
        document_generation: wire::Nullable(value.accepted_generation),
        attempt: wire::Nullable(value.attempt),
        diagnostic: wire::Nullable(value.failure.map(|failure| {
            let message = match failure {
                lifecycle::Failure::Hide => {
                    "The workspace could not be hidden. Cleanup remains owned."
                }
                lifecycle::Failure::HostCleanup => {
                    "Managed feature cleanup failed. Cleanup remains unfinished."
                }
                lifecycle::Failure::NativeDrain => {
                    "Native cleanup failed. Registry release is not confirmed."
                }
                lifecycle::Failure::Destroy => "Native window destruction is not confirmed.",
                lifecycle::Failure::UnexpectedDestruction => {
                    "The workspace was lost without confirmed cleanup."
                }
                lifecycle::Failure::RegistryInvalidated => {
                    "The registry service is invalid. Managed features must stop."
                }
                lifecycle::Failure::DocumentUncertain => {
                    "The original document lifetime cannot be established."
                }
                lifecycle::Failure::CreationUncertain => {
                    "Replacement window creation is uncertain."
                }
                lifecycle::Failure::Admission => {
                    "Replacement admission failed. No starts are authorized."
                }
                lifecycle::Failure::Show => "The replacement workspace could not be shown.",
            };
            wire::Diagnostic::new(message).expect("fixed diagnostics fit W5")
        })),
        quit: value.quit,
        reopen: value.reopen,
    }
}
