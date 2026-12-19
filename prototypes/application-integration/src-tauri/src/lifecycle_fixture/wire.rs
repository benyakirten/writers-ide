//! Closed application-report protocol. Native evidence has no wire representation.
use serde::{Deserialize, Serialize};

pub const MAX_REQUEST: usize = 4096;
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    pub document: String,
    pub generation: String,
    #[serde(deserialize_with = "required_nullable")]
    pub attempt: Option<String>,
    pub operation: Operation,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Operation {
    Attach {},
    Ready {},
    ReplacementReady {},
    ReplacementConsentObserved { hash: String, sentinel: String },
    Changed { hash: String, sentinel: String },
    Close {},
    Accept { fenced: bool },
    Cancel {},
    CloseStatus {},
    CloseRecoveryObserved { fenced: bool },
    HiddenIpcStart {},
    HiddenProbeObserved { probe: Probe },
    OperatorSwitchedApplication {},
    ConsumerComplete {},
    ProviderComplete {},
    CleanupFailed {},
    StallStarted {},
    StallFinished {},
    KeepWaiting {},
    KeepWaitingObserved {},
}
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Probe {
    Timer,
    Ipc,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CloseState {
    pub outcome: Outcome,
    #[serde(deserialize_with = "required_nullable")]
    pub accepted_generation: Option<String>,
    pub host: BarrierState,
    pub drain: BarrierState,
    pub destroyed: bool,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Awaiting,
    Cancelled,
    Accepted,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum BarrierState {
    NotRequested,
    Pending,
    Complete,
    Failed,
}
impl CloseState {
    pub(crate) fn project(status: &crate::plugin_management::lifecycle::CloseStatus) -> Self {
        use crate::plugin_management::lifecycle::{Barrier, CloseOutcome};
        fn barrier(value: Barrier) -> BarrierState {
            match value {
                Barrier::NotRequested => BarrierState::NotRequested,
                Barrier::Pending => BarrierState::Pending,
                Barrier::Complete => BarrierState::Complete,
                Barrier::Failed => BarrierState::Failed,
            }
        }
        Self {
            outcome: match status.outcome {
                CloseOutcome::Awaiting => Outcome::Awaiting,
                CloseOutcome::Cancelled => Outcome::Cancelled,
                CloseOutcome::Accepted => Outcome::Accepted,
            },
            accepted_generation: status
                .accepted_generation
                .map(|value| value.get().to_string()),
            host: barrier(status.host),
            drain: barrier(status.drain),
            destroyed: status.destroyed,
        }
    }
    pub(crate) fn retained(&self, generation: &str) -> bool {
        self.outcome == Outcome::Accepted
            && self.accepted_generation.as_deref() == Some(generation)
            && self.host == BarrierState::Pending
            && self.drain == BarrierState::NotRequested
            && !self.destroyed
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusReply {
    #[serde(flatten)]
    pub event: Event,
    pub state: CloseState,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub kind: String,
    pub document: String,
    pub attempt: Option<String>,
    pub generation: String,
}
fn required_nullable<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(deserializer)
}
pub fn hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
pub fn decimal(value: &str) -> Result<u64, String> {
    if value.is_empty()
        || (value.len() > 1 && value.starts_with('0'))
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err("canonical unsigned decimal required".into());
    }
    let number = value.parse().map_err(|_| "counter overflow")?;
    let counter = crate::plugin_management::Counter::new(number).map_err(|_| "counter overflow")?;
    Ok(counter.get())
}
pub fn parse(raw: &str) -> Result<Request, String> {
    if raw.len() > MAX_REQUEST {
        return Err("request exceeds 4 KiB".into());
    }
    let request: Request = serde_json::from_str(raw).map_err(|_| "invalid lifecycle request")?;
    if !hex(&request.document, 32) || request.attempt.as_ref().is_some_and(|id| !hex(id, 32)) {
        return Err("invalid document or attempt".into());
    }
    decimal(&request.generation)?;
    if let Operation::Changed { hash, sentinel } = &request.operation {
        if !hex(hash, 64) || sentinel != "generated-lifecycle-text" {
            return Err("only generated text hash and fixed sentinel allowed".into());
        }
    }
    if let Operation::ReplacementConsentObserved { hash, sentinel } = &request.operation {
        if hash != super::replacement::EMPTY_HASH || sentinel != super::replacement::EMPTY_SENTINEL
        {
            return Err("exact empty replacement hash and sentinel required".into());
        }
    }
    Ok(request)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn raw(operation: &str) -> String {
        format!("{{\"document\":\"{}\",\"generation\":\"0\",\"attempt\":null,\"operation\":{operation}}}", "a".repeat(32))
    }
    #[test]
    fn closed_protocol_cannot_supply_native_facts() {
        for kind in ["native-drain", "destroyed", "destroy", "role", "force"] {
            assert!(parse(&raw(&format!("{{\"kind\":\"{kind}\"}}"))).is_err());
        }
        for kind in [
            "attach",
            "ready",
            "close",
            "cancel",
            "consumer-complete",
            "provider-complete",
            "cleanup-failed",
            "stall-started",
            "stall-finished",
            "keep-waiting",
            "keep-waiting-observed",
        ] {
            let operation = format!("{{\"kind\":\"{kind}\",\"role\":\"status\"}}");
            assert!(
                parse(&raw(&operation)).is_err(),
                "accepted unknown field on {kind}"
            );
        }
        assert!(parse(&raw("{\"kind\":\"attach\"}")).is_ok());
        assert!(parse(&raw("{\"kind\":\"attach\"}").replace("\"attempt\":null,", "")).is_err());
    }
    #[test]
    fn size_duplicates_and_canonical_scalars() {
        assert!(parse(&" ".repeat(MAX_REQUEST + 1)).is_err());
        assert!(parse(&raw(
            "{\"kind\":\"accept\",\"fenced\":true,\"fenced\":false}"
        ))
        .is_err());
        for value in [
            "",
            "00",
            "+1",
            "1.0",
            "9223372036854775808",
            "18446744073709551615",
            "18446744073709551616",
        ] {
            assert!(decimal(value).is_err());
        }
        assert_eq!(decimal("0").unwrap(), 0);
        assert_eq!(decimal("9223372036854775807").unwrap(), i64::MAX as u64);
        let valid = raw(r#"{"kind":"attach"}"#);
        assert!(parse(&valid.replace(
            "\"generation\":\"0\"",
            "\"generation\":\"9223372036854775807\""
        ))
        .is_ok());
        assert!(parse(&valid.replace(
            "\"generation\":\"0\"",
            "\"generation\":\"9223372036854775808\""
        ))
        .is_err());
    }
    #[test]
    fn every_envelope_field_is_required_and_attempt_must_be_explicitly_nullable() {
        let valid = raw(r#"{"kind":"attach"}"#);
        for field in ["document", "generation", "attempt", "operation"] {
            let mut envelope: serde_json::Value = serde_json::from_str(&valid).unwrap();
            envelope.as_object_mut().unwrap().remove(field);
            assert!(parse(&envelope.to_string()).is_err(), "missing {field}");
        }
        assert!(parse(&valid).is_ok());
        assert!(parse(&valid.replace(
            "\"attempt\":null",
            &format!("\"attempt\":\"{}\"", "b".repeat(32))
        ))
        .is_ok());
    }
    #[test]
    fn duplicate_keys_are_rejected_after_json_escape_decoding() {
        for operation in [
            r#"{"kind":"attach","kind":"attach"}"#,
            r#"{"kind":"attach","kind":"ready"}"#,
            r#"{"kind":"attach","\u006bind":"ready"}"#,
            r#"{"\u006bind":"attach","kind":"ready"}"#,
            r#"{"kind":"accept","fenced":true,"\u0066enced":true}"#,
        ] {
            assert!(
                parse(&raw(operation)).is_err(),
                "accepted duplicate operation key: {operation}"
            );
        }
        let valid = raw(r#"{"kind":"attach"}"#);
        for fields in [
            r#""attempt":null,"attempt":null"#,
            r#""attempt":null,"\u0061ttempt":null"#,
        ] {
            assert!(parse(&valid.replace("\"attempt\":null", fields)).is_err());
        }
        assert!(parse(&raw(r#"{"\u006bind":"attach"}"#)).is_ok());
    }
}
