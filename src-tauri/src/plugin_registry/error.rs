use std::{error::Error, fmt};

pub(crate) type Result<T> = std::result::Result<T, RegistryError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OutcomeUncertainty {
    Transaction,
    Completion,
    Publication,
}

#[derive(Debug)]
pub(crate) struct UnknownOutcome {
    pub(crate) kind: OutcomeUncertainty,
    message: String,
}

impl fmt::Display for UnknownOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

#[derive(Debug)]
pub(crate) enum RegistryError {
    InvalidInput(String),
    NotFound(String),
    Conflict(String),
    VersionConflict(String),
    LimitExceeded(String),
    Unavailable(String),
    Storage(Box<dyn Error + Send + Sync>),
    RecoveryRequired(String),
    OutcomeUnknown(UnknownOutcome),
}

impl RegistryError {
    pub(crate) fn transaction_unknown(message: String) -> Self {
        Self::OutcomeUnknown(UnknownOutcome {
            kind: OutcomeUncertainty::Transaction,
            message,
        })
    }

    pub(crate) fn completion_unknown(message: String) -> Self {
        Self::OutcomeUnknown(UnknownOutcome {
            kind: OutcomeUncertainty::Completion,
            message,
        })
    }

    pub(crate) fn publication_unknown(message: String) -> Self {
        Self::OutcomeUnknown(UnknownOutcome {
            kind: OutcomeUncertainty::Publication,
            message,
        })
    }
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(s) => write!(f, "invalid registry input: {s}"),
            Self::NotFound(s) => write!(f, "registry record not found: {s}"),
            Self::Conflict(s) => write!(f, "registry state changed: {s}"),
            Self::VersionConflict(s) => write!(f, "accepted version conflict: {s}"),
            Self::LimitExceeded(s) => write!(f, "registry limit exceeded: {s}"),
            Self::Unavailable(s) => write!(f, "registry unavailable: {s}"),
            Self::Storage(e) => write!(f, "registry storage failed: {e}"),
            Self::RecoveryRequired(s) => write!(f, "registry recovery required: {s}"),
            Self::OutcomeUnknown(s) => write!(f, "registry outcome unknown: {s}"),
        }
    }
}

impl Error for RegistryError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Storage(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for RegistryError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(Box::new(error))
    }
}

impl From<std::io::Error> for RegistryError {
    fn from(error: std::io::Error) -> Self {
        Self::Storage(Box::new(error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncertainty_kind_is_explicit_and_display_text_is_unchanged() {
        for (kind, error) in [
            (
                OutcomeUncertainty::Transaction,
                RegistryError::transaction_unknown("native diagnostic".into()),
            ),
            (
                OutcomeUncertainty::Completion,
                RegistryError::completion_unknown("native diagnostic".into()),
            ),
            (
                OutcomeUncertainty::Publication,
                RegistryError::publication_unknown("native diagnostic".into()),
            ),
        ] {
            assert!(
                matches!(&error, RegistryError::OutcomeUnknown(outcome) if outcome.kind == kind)
            );
            assert_eq!(
                error.to_string(),
                "registry outcome unknown: native diagnostic"
            );
            assert!(error.source().is_none());
        }
    }
}
