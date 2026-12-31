//! Capture request syntax only. The owner checks authority, freshness and phase.
use crate::plugin_native::wire::Code;
use serde::{Deserialize, Deserializer};

#[cfg(test)]
mod tests;

const CONTROL_BYTES: usize = 4 * 1024;
const REQUEST_BYTES: usize = 64 * 1024;
const REQUEST_ID_DIGITS: usize = 128;

pub(super) enum Editor {
    Enroll {
        session: String,
    },
    Pin {
        session: String,
        attempt_id: String,
        position_id: String,
        sequence: Option<u64>,
    },
    Finish {
        session: String,
        attempt_id: String,
    },
    Abort {
        session: String,
        attempt_id: String,
    },
}

pub(super) struct Consumer {
    pub credential: String,
    pub request_id: String,
    pub operation: Operation,
}

pub(super) enum Operation {
    Snapshot {
        live: bool,
    },
    Read {
        snapshot_id: String,
        chapter_id: String,
    },
    Claim {
        snapshot_id: String,
    },
    Dispose {
        snapshot_id: String,
    },
    Cancel,
}

fn decode<'de, T: Deserialize<'de>>(raw: &'de str, limit: usize) -> Result<T, Code> {
    if raw.len() > limit {
        return Err(Code::LimitExceeded);
    }
    // Serde structs also accept positional arrays. Decode objects directly so
    // duplicate keys are rejected before any map can collapse them.
    if !raw.trim_start().starts_with('{') {
        return Err(Code::InvalidInput);
    }
    serde_json::from_str(raw).map_err(|_| Code::InvalidInput)
}

// Only omission defaults to None. An explicit null is not a string.
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

fn id(value: String) -> Result<String, Code> {
    if value.len() != 32
        || !value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(Code::InvalidInput);
    }
    Ok(value)
}

fn positive_decimal(value: &str) -> bool {
    !value.is_empty() && !value.starts_with('0') && value.bytes().all(|b| b.is_ascii_digit())
}

fn parse_sequence(value: &str) -> Result<u64, Code> {
    if value != "0" && !positive_decimal(value) {
        return Err(Code::InvalidInput);
    }
    value.parse().map_err(|_| Code::InvalidInput)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct EditorMessage {
    v: u8,
    op: String,
    session: String,
    #[serde(default, deserialize_with = "present")]
    attempt_id: Option<String>,
    #[serde(default, deserialize_with = "present")]
    position_id: Option<String>,
    #[serde(default, deserialize_with = "present")]
    sequence: Option<String>,
}

pub(super) fn editor(raw: &str, channel: bool) -> Result<Editor, Code> {
    let message: EditorMessage = decode(raw, CONTROL_BYTES)?;
    if message.v != 1 || channel != (message.op == "enroll") {
        return Err(Code::InvalidInput);
    }
    let session = id(message.session)?;
    match (
        message.op.as_str(),
        message.attempt_id,
        message.position_id,
        message.sequence,
    ) {
        ("enroll", None, None, None) => Ok(Editor::Enroll { session }),
        ("pin", Some(attempt), Some(position), sequence) => Ok(Editor::Pin {
            session,
            attempt_id: id(attempt)?,
            position_id: id(position)?,
            sequence: sequence.as_deref().map(parse_sequence).transpose()?,
        }),
        ("finish", Some(attempt), None, None) => Ok(Editor::Finish {
            session,
            attempt_id: id(attempt)?,
        }),
        ("abort", Some(attempt), None, None) => Ok(Editor::Abort {
            session,
            attempt_id: id(attempt)?,
        }),
        _ => Err(Code::InvalidInput),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ConsumerMessage {
    v: u8,
    op: String,
    credential: String,
    request_id: String,
    #[serde(default, deserialize_with = "present")]
    freshness: Option<String>,
    #[serde(default, deserialize_with = "present")]
    snapshot_id: Option<String>,
    #[serde(default, deserialize_with = "present")]
    chapter_id: Option<String>,
}

pub(super) fn consumer(raw: &str, control: bool) -> Result<Consumer, Code> {
    let limit = if control {
        CONTROL_BYTES
    } else {
        REQUEST_BYTES
    };
    let message: ConsumerMessage = decode(raw, limit)?;
    if message.v != 1 || !positive_decimal(&message.request_id) {
        return Err(Code::InvalidInput);
    }
    let credential = id(message.credential)?;
    let operation = match (
        control,
        message.op.as_str(),
        message.freshness.as_deref(),
        message.snapshot_id,
        message.chapter_id,
    ) {
        (false, "snapshotContent", Some(mode @ ("live" | "recorded")), None, None) => {
            Operation::Snapshot {
                live: mode == "live",
            }
        }
        (false, "readContent", None, Some(snapshot), Some(chapter)) => Operation::Read {
            snapshot_id: id(snapshot)?,
            chapter_id: id(chapter)?,
        },
        (true, "claimContent", None, Some(snapshot), None) => Operation::Claim {
            snapshot_id: id(snapshot)?,
        },
        (true, "disposeContent", None, Some(snapshot), None) => Operation::Dispose {
            snapshot_id: id(snapshot)?,
        },
        (true, "cancel", None, None, None) => Operation::Cancel,
        _ => return Err(Code::InvalidInput),
    };
    if message.request_id.len() > REQUEST_ID_DIGITS {
        return Err(Code::LimitExceeded);
    }
    Ok(Consumer {
        credential,
        request_id: message.request_id,
        operation,
    })
}
