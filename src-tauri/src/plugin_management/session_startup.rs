//! Private startup protocol for one native registration. A future driver must
//! authenticate the invoking WebView and serialize calls and lifetime events.
use std::time::Instant;

use serde::{de, Deserialize, Deserializer, Serialize};

use super::{
    session_close::codec::{decode_workspace, object, WorkspaceOperation, WorkspaceRequest},
    wire::{self, ProtocolVersion, CONTROL_CAP},
    ProtocolError,
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Token([u8; 32]);

impl<'de> Deserialize<'de> for Token {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = String::deserialize(d)?;
        let bytes = value.into_bytes();
        let hex: [u8; 32] = bytes
            .try_into()
            .map_err(|_| de::Error::custom("invalid token"))?;
        if !hex
            .iter()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(de::Error::custom("invalid token"));
        }
        Ok(Self(hex))
    }
}

impl Token {
    fn random() -> Result<Self, getrandom::Error> {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut random = [0; 16];
        getrandom::fill(&mut random)?;
        let mut hex = [0; 32];
        let (pairs, _) = hex.as_chunks_mut::<2>();
        for (byte, pair) in random.into_iter().zip(pairs) {
            pair[0] = HEX[(byte >> 4) as usize];
            pair[1] = HEX[(byte & 15) as usize];
        }
        Ok(Self(hex))
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).expect("validated ASCII token")
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    #[serde(rename = "version")]
    _version: ProtocolVersion,
    #[serde(deserialize_with = "object")]
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Operation {
    Enroll { marker: Token },
    Acknowledge { marker: Token, challenge: Token },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Code {
    Busy,
    Invalid,
    Stale,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum Reply {
    Enrolled,
    Ready,
    Refused { code: Code },
}

impl Reply {
    pub(crate) fn encode(self) -> String {
        #[derive(Serialize)]
        struct Response {
            version: ProtocolVersion,
            #[serde(flatten)]
            reply: Reply,
        }
        serde_json::to_string(&Response {
            version: ProtocolVersion,
            reply: self,
        })
        .expect("fixed startup reply")
    }
}

fn decode(raw: &[u8]) -> Result<Operation, Code> {
    wire::preflight(raw, CONTROL_CAP).map_err(|_| Code::Invalid)?;
    serde_json::from_slice::<Frame>(raw)
        .map(|frame| frame.operation)
        .map_err(|_| Code::Invalid)
}

/// A native delivery effect, never an invoke reply. The driver must call a
/// marker-checked receiver before passing the challenge to the returned closure.
pub(crate) struct Delivery {
    marker: Token,
    challenge: Token,
}

impl Delivery {
    pub(crate) fn proof(&self) -> (&str, &str) {
        (self.marker.as_str(), self.challenge.as_str())
    }
}

enum Phase {
    Loading,
    Eligible,
    Enrolled(Delivery),
    AwaitingAck(Delivery),
    Ready,
    Revoked,
}

pub(crate) struct Gate {
    phase: Phase,
    deadline: Instant,
}

impl Gate {
    pub(crate) fn new(deadline: Instant) -> Self {
        Self {
            phase: Phase::Loading,
            deadline,
        }
    }

    /// Report the expected initial load only after checking native evidence.
    pub(crate) fn initial_load_finished(&mut self, now: Instant) {
        self.expire(now);
        if matches!(self.phase, Phase::Loading) {
            self.phase = Phase::Eligible;
        } else {
            self.revoke();
        }
    }

    pub(crate) fn revoke(&mut self) {
        self.phase = Phase::Revoked;
    }

    fn expire(&mut self, now: Instant) {
        if !matches!(self.phase, Phase::Ready) && now >= self.deadline {
            self.revoke();
        }
    }

    /// The caller must verify native registration before invoking this method.
    pub(crate) fn request(&mut self, raw: &[u8], now: Instant) -> Reply {
        self.expire(now);
        let result = decode(raw).and_then(|operation| self.apply(operation));
        result.unwrap_or_else(|code| Reply::Refused { code })
    }

    fn apply(&mut self, operation: Operation) -> Result<Reply, Code> {
        match (&self.phase, operation) {
            (Phase::Loading, _) => Err(Code::Busy),
            (Phase::Revoked, _) => Err(Code::Unavailable),
            (Phase::Eligible, Operation::Enroll { marker }) => {
                let challenge = Token::random().map_err(|_| {
                    self.revoke();
                    Code::Unavailable
                })?;
                self.phase = Phase::Enrolled(Delivery { marker, challenge });
                Ok(Reply::Enrolled)
            }
            (Phase::Enrolled(_), Operation::Acknowledge { .. }) => {
                self.revoke();
                Err(Code::Stale)
            }
            (Phase::AwaitingAck(expected), Operation::Acknowledge { marker, challenge }) => {
                if expected.marker != marker || expected.challenge != challenge {
                    self.revoke();
                    return Err(Code::Stale);
                }
                self.phase = Phase::Ready;
                Ok(Reply::Ready)
            }
            _ => Err(Code::Stale),
        }
    }

    /// Take the one native delivery effect. A failed dispatch must revoke the gate.
    pub(crate) fn take_delivery(&mut self, now: Instant) -> Option<Delivery> {
        self.expire(now);
        if let Phase::Enrolled(proof) = &self.phase {
            let delivery = Delivery {
                marker: proof.marker,
                challenge: proof.challenge,
            };
            self.phase = Phase::AwaitingAck(Delivery {
                marker: proof.marker,
                challenge: proof.challenge,
            });
            return Some(delivery);
        }
        None
    }

    pub(crate) fn workspace_request(
        &self,
        raw: &[u8],
        verification: CloseVerification,
    ) -> Result<WorkspaceRequest, ProtocolError> {
        if !matches!(self.phase, Phase::Ready) {
            return Err(ProtocolError::Unavailable);
        }
        let request = decode_workspace(raw)?;
        match request.operation {
            WorkspaceOperation::Attach | WorkspaceOperation::Read => Ok(request),
            WorkspaceOperation::Cancel { .. } | WorkspaceOperation::ResumeReady { .. }
                if verification != CloseVerification::Off =>
            {
                Ok(request)
            }
            WorkspaceOperation::Fenced { .. }
                if matches!(
                    verification,
                    CloseVerification::Discard | CloseVerification::Accepted
                ) =>
            {
                Ok(request)
            }
            WorkspaceOperation::Accept { .. } | WorkspaceOperation::HostComplete { .. }
                if verification == CloseVerification::Accepted =>
            {
                Ok(request)
            }
            _ => Err(ProtocolError::InvalidInput),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CloseVerification {
    Off,
    Cancel,
    Discard,
    Accepted,
}

#[cfg(test)]
#[path = "session_startup_tests.rs"]
mod tests;
