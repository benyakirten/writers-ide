use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProtocolError {
    InvalidInput,
    LimitExceeded,
    Busy,
    Stale,
    Unavailable,
    Expired,
    NotReserved,
}

macro_rules! native_ids {
    ($($name:ident),+ $(,)?) => {$(
        #[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize)]
        pub(crate) struct $name(String);
        impl $name {
            pub(crate) fn parse(value: &str) -> Result<Self, ProtocolError> {
                if value.len() != 32 || !value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
                    return Err(ProtocolError::InvalidInput);
                }
                Ok(Self(value.to_owned()))
            }
        }
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = String::deserialize(deserializer)?;
                Self::parse(&value).map_err(|_| de::Error::custom("invalid native ID"))
            }
        }
    )+};
}
native_ids!(
    ServiceId,
    DocumentId,
    AttachmentId,
    InstanceId,
    ReviewId,
    ActionId,
    FenceId,
    CloseRequestId,
    CleanupAttemptId,
    ChallengeId,
    ForceToken
);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub(crate) struct Counter(u64);
impl Counter {
    pub(crate) const ZERO: Self = Self(0);
    pub(crate) fn new(value: u64) -> Result<Self, ProtocolError> {
        if value > i64::MAX as u64 {
            return Err(ProtocolError::LimitExceeded);
        }
        Ok(Self(value))
    }
    pub(crate) fn get(self) -> u64 {
        self.0
    }
    pub(crate) fn next(self) -> Result<Self, ProtocolError> {
        Self::new(self.0 + 1)
    }
}
impl Serialize for Counter {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0.to_string())
    }
}
impl<'de> Deserialize<'de> for Counter {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        if value.is_empty()
            || value.len() > 19
            || (value.len() > 1 && value.starts_with('0'))
            || !value.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(de::Error::custom("noncanonical counter"));
        }
        let number = value.parse().map_err(de::Error::custom)?;
        Self::new(number).map_err(|_| de::Error::custom("counter exhausted"))
    }
}

pub(crate) trait Clock {
    fn now_ms(&self) -> u64;
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Component {
    EditorIntegration,
    BasicMenu,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Policy {
    Automatic,
    Manual,
}

pub(crate) const REVIEW_MS: u64 = 300_000;
pub(crate) const PREPARATION_MS: u64 = 5_000;
pub(crate) const RECEIPT_MS: u64 = 600_000;
pub(crate) const STATUS_MS: u64 = 5_000;
pub(crate) const FORCE_MS: u64 = 30_000;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counter_encoding_and_exhaustion() {
        for input in [
            "0",
            "-1",
            "\"01\"",
            "\"+1\"",
            "\"1.0\"",
            "\"9223372036854775808\"",
        ] {
            assert!(serde_json::from_str::<Counter>(input).is_err());
        }
        assert_eq!(serde_json::to_string(&Counter::ZERO).unwrap(), "\"0\"");
        assert!(Counter::new(i64::MAX as u64).unwrap().next().is_err());
    }
}
