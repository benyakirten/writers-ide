use super::super::{Counter, ProtocolError};
use super::*;
use serde::{
    de::{self, DeserializeOwned, DeserializeSeed, MapAccess, SeqAccess, Visitor},
    Deserialize, Serialize,
};
use std::{
    collections::BTreeSet,
    io::{self, Write},
};

pub(crate) const CONTROL_CAP: usize = 4 * 1024;
pub(crate) const OBSERVATION_CAP: usize = 16 * 1024;
pub(crate) const REPLY_CAP: usize = 32 * 1024;
pub(crate) const RETAINED_CAP: usize = 16 * 1024;
pub(crate) const AGGREGATE_CAP: usize = 1024 * 1024;
pub(crate) const RESERVED_CONTROL_CAP: usize = 160 * 1024;
pub(crate) const MAX_DEPTH: usize = 12;
pub(crate) const MAX_FIELDS: usize = 24;
pub(crate) const MAX_ITEMS: usize = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PayloadUsage {
    pub(crate) encoded: usize,
    pub(crate) decoded: usize,
}
impl PayloadUsage {
    pub(crate) fn total(self) -> Result<usize, ProtocolError> {
        self.encoded
            .checked_add(self.decoded)
            .ok_or(ProtocolError::LimitExceeded)
    }
}

struct Scan<'a> {
    depth: usize,
    decoded: &'a mut usize,
    failure: &'a mut Option<ProtocolError>,
}
impl Scan<'_> {
    fn reject<E: de::Error>(&mut self, error: ProtocolError) -> E {
        *self.failure = Some(error);
        E::custom("wire preflight")
    }
    fn charge<E: de::Error>(&mut self, bytes: usize) -> Result<(), E> {
        *self.decoded += bytes;
        if *self.decoded > REPLY_CAP {
            return Err(self.reject(ProtocolError::LimitExceeded));
        }
        Ok(())
    }
}
impl<'de> DeserializeSeed<'de> for Scan<'_> {
    type Value = ();
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Scan<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("bounded JSON")
    }
    fn visit_bool<E: de::Error>(mut self, _: bool) -> Result<(), E> {
        self.charge(1)
    }
    fn visit_u64<E: de::Error>(mut self, _: u64) -> Result<(), E> {
        self.charge(8)
    }
    fn visit_i64<E: de::Error>(mut self, _: i64) -> Result<(), E> {
        self.charge(8)
    }
    fn visit_f64<E: de::Error>(mut self, _: f64) -> Result<(), E> {
        self.charge(8)
    }
    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E: de::Error>(mut self, v: &str) -> Result<(), E> {
        if v.len() > 512 {
            return Err(self.reject(ProtocolError::LimitExceeded));
        }
        self.charge(v.len())
    }
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut a: A) -> Result<(), A::Error> {
        if self.depth >= MAX_DEPTH {
            return Err(self.reject(ProtocolError::LimitExceeded));
        }
        for count in 0..=MAX_ITEMS {
            let next = a.next_element_seed(Scan {
                depth: self.depth + 1,
                decoded: self.decoded,
                failure: self.failure,
            })?;
            if next.is_none() {
                return Ok(());
            }
            if count == MAX_ITEMS {
                return Err(self.reject(ProtocolError::LimitExceeded));
            }
        }
        unreachable!()
    }
    fn visit_map<A: MapAccess<'de>>(mut self, mut a: A) -> Result<(), A::Error> {
        if self.depth >= MAX_DEPTH {
            return Err(self.reject(ProtocolError::LimitExceeded));
        }
        let mut keys = BTreeSet::new();
        loop {
            let next = a.next_key::<String>()?;
            let Some(key) = next else {
                break;
            };
            if keys.len() >= MAX_FIELDS || key.len() > 64 {
                return Err(self.reject(ProtocolError::LimitExceeded));
            }
            self.charge(key.len())?;
            if !keys.insert(key) {
                return Err(self.reject(ProtocolError::InvalidInput));
            }
            a.next_value_seed(Scan {
                depth: self.depth + 1,
                decoded: self.decoded,
                failure: self.failure,
            })?;
        }
        Ok(())
    }
}

/// Streaming shape/byte checks run before building typed collections or a JSON graph.
pub(crate) fn preflight(raw: &[u8], cap: usize) -> Result<PayloadUsage, ProtocolError> {
    if raw.len() > cap {
        return Err(ProtocolError::LimitExceeded);
    }
    if raw.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(ProtocolError::InvalidInput);
    }
    let mut decoded = 0;
    let mut failure = None;
    let mut d = serde_json::Deserializer::from_slice(raw);
    let result = Scan {
        depth: 0,
        decoded: &mut decoded,
        failure: &mut failure,
    }
    .deserialize(&mut d);
    result.map_err(|_| failure.unwrap_or(ProtocolError::InvalidInput))?;
    d.end().map_err(|_| ProtocolError::InvalidInput)?;
    Ok(PayloadUsage {
        encoded: raw.len(),
        decoded,
    })
}
fn read<T: DeserializeOwned>(raw: &[u8], cap: usize) -> Result<T, ProtocolError> {
    preflight(raw, cap)?;
    serde_json::from_slice(raw).map_err(|_| ProtocolError::InvalidInput)
}
#[derive(Deserialize)]
struct Classification {
    operation: Kind,
}
#[derive(Deserialize)]
struct Kind {
    kind: String,
}
pub(crate) fn parse_attach(raw: &[u8]) -> Result<AttachRequest, ProtocolError> {
    read(raw, CONTROL_CAP)
}
pub(crate) fn parse_reattach(raw: &[u8]) -> Result<ReattachRequest, ProtocolError> {
    read(raw, CONTROL_CAP)
}
pub(crate) fn parse_shutdown(raw: &[u8]) -> Result<ShutdownRequest, ProtocolError> {
    read(raw, CONTROL_CAP)
}
pub(crate) fn parse(raw: &[u8]) -> Result<Request, ProtocolError> {
    preflight(raw, OBSERVATION_CAP)?;
    let class: Classification =
        serde_json::from_slice(raw).map_err(|_| ProtocolError::InvalidInput)?;
    let cap = match class.operation.kind.as_str() {
        "observe" | "applied" | "reconcileAction" => OBSERVATION_CAP,
        _ => CONTROL_CAP,
    };
    if raw.len() > cap {
        return Err(ProtocolError::LimitExceeded);
    }
    let request: Request = serde_json::from_slice(raw).map_err(|_| ProtocolError::InvalidInput)?;
    validate_operation(&request.operation)?;
    Ok(request)
}
fn positive(value: Counter) -> Result<(), ProtocolError> {
    if value == Counter::ZERO {
        return Err(ProtocolError::InvalidInput);
    }
    Ok(())
}
fn validate_operation(operation: &Operation) -> Result<(), ProtocolError> {
    match operation {
        Operation::Confirm { sequence, .. }
        | Operation::Result { sequence }
        | Operation::ResultAck { sequence, .. } => positive(*sequence)?,
        Operation::PrepareAck {
            execution_sequence, ..
        }
        | Operation::Applied {
            execution_sequence, ..
        } => positive(*execution_sequence)?,
        Operation::ReconcileAction {
            action,
            execution_sequence,
            consumed,
            observation,
        } => {
            positive(*execution_sequence)?;
            if let Some(record) = &consumed.0 {
                if &record.action != action
                    || record.execution_sequence != *execution_sequence
                    || record.execution_sequence > observation.0.execution_highwater
                {
                    return Err(ProtocolError::InvalidInput);
                }
            }
        }
        _ => {}
    }
    Ok(())
}

struct Output {
    bytes: Vec<u8>,
    cap: usize,
}
impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.cap.saturating_sub(self.bytes.len()) {
            return Err(io::Error::other("wire encoded limit"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
pub(crate) fn encode<T: Serialize>(value: &T, cap: usize) -> Result<Vec<u8>, ProtocolError> {
    let mut output = Output {
        bytes: Vec::new(),
        cap,
    };
    serde_json::to_writer(&mut output, value).map_err(|_| ProtocolError::LimitExceeded)?;
    Ok(output.bytes)
}
fn checked_encode<T: Serialize + DeserializeOwned>(
    value: &T,
    cap: usize,
) -> Result<Vec<u8>, ProtocolError> {
    let bytes = encode(value, cap)?;
    let _: T = read(&bytes, cap)?;
    Ok(bytes)
}
pub(crate) fn encode_reply(value: &Reply) -> Result<Vec<u8>, ProtocolError> {
    let cap = match value.body {
        ReplyBody::Attached { .. }
        | ReplyBody::Status { .. }
        | ReplyBody::Review { .. }
        | ReplyBody::Receipt { .. } => REPLY_CAP,
        _ => CONTROL_CAP,
    };
    checked_encode(value, cap)
}
pub(crate) fn encode_event(value: &Event) -> Result<Vec<u8>, ProtocolError> {
    let cap = match value.body {
        EventBody::Status { .. } | EventBody::Execute { .. } => REPLY_CAP,
        _ => CONTROL_CAP,
    };
    checked_encode(value, cap)
}
pub(crate) fn encode_initial_refusal(value: &InitialRefusal) -> Result<Vec<u8>, ProtocolError> {
    checked_encode(value, CONTROL_CAP)
}
pub(crate) fn encode_shutdown_reply(value: &ShutdownReply) -> Result<Vec<u8>, ProtocolError> {
    checked_encode(value, CONTROL_CAP)
}
/// Charge encoded and decoded scalar/text representations separately. Container counts
/// are fixed by DTOs/preflight; this is not a Rust heap-size measurement.
pub(crate) fn retained_usage<T: Serialize + DeserializeOwned>(
    value: &T,
) -> Result<PayloadUsage, ProtocolError> {
    let bytes = checked_encode(value, RETAINED_CAP)?;
    let usage = preflight(&bytes, RETAINED_CAP)?;
    if usage.total()? > RETAINED_CAP {
        return Err(ProtocolError::LimitExceeded);
    }
    Ok(usage)
}
