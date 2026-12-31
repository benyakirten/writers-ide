use super::{super::transport::json_body, writer, Code, Result};
use serde::{Deserialize, Serialize};
use tauri::ipc::{InvokeBody, JavaScriptChannelId};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase", try_from = "String")]
pub(super) enum Mode {
    Live,
    Recorded,
}

// Serde's default enum decoder also accepts objects such as {"live":null}.
impl TryFrom<String> for Mode {
    type Error = &'static str;
    fn try_from(value: String) -> std::result::Result<Self, Self::Error> {
        match value.as_str() {
            "live" => Ok(Self::Live),
            "recorded" => Ok(Self::Recorded),
            _ => Err("invalid freshness"),
        }
    }
}

#[derive(Deserialize)]
#[serde(try_from = "String")]
pub(super) enum Outcome {
    Shown,
    Stale,
}

impl TryFrom<String> for Outcome {
    type Error = &'static str;
    fn try_from(value: String) -> std::result::Result<Self, Self::Error> {
        match value.as_str() {
            "shown" => Ok(Self::Shown),
            "stale" => Ok(Self::Stale),
            _ => Err("invalid outcome"),
        }
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "op",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Display {
    Bind {},
    Dirty {
        modes: Vec<Mode>,
    },
    Received {
        delivery_id: String,
        pass_id: String,
        outcome: Outcome,
    },
}

#[derive(Deserialize)]
#[serde(
    tag = "op",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Counter {
    Bind {},
    Scheduled { delivery_id: String },
    Begin { request_id: String, freshness: Mode },
    Complete { pass_id: String, total: u64 },
    Abandon { pass_id: String },
}

#[derive(Deserialize)]
struct Message<T> {
    v: u8,
    session: String,
    #[serde(flatten)]
    operation: T,
}

#[derive(Deserialize)]
struct Authorized {
    credential: String,
    #[serde(flatten)]
    operation: Counter,
}

fn check(valid: bool) -> Result<()> {
    valid.then_some(()).ok_or(Code::InvalidInput)
}

fn token(value: &str) -> Result<()> {
    check(
        value.len() == 32
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')),
    )
}

fn control<'a, T: Deserialize<'a>>(raw: &'a str, session: &str) -> Result<T> {
    if raw.len() > 4096 {
        return Err(Code::LimitExceeded);
    }
    check(raw.trim_start().starts_with('{'))?;
    let msg: Message<T> = serde_json::from_str(raw).map_err(|_| Code::InvalidInput)?;
    check(msg.v == 1)?;
    token(&msg.session)?;
    if msg.session != session {
        return Err(Code::Revoked);
    }
    Ok(msg.operation)
}

fn channel(value: Option<&str>, bind: bool) -> Result<()> {
    check(bind == value.is_some())?;
    if let Some(id) = value {
        check(id.parse::<JavaScriptChannelId>().is_ok())?;
    }
    Ok(())
}

pub(super) fn writer(body: &InvokeBody) -> Result<writer::Request> {
    let (raw, extra) = json_body(body)?;
    channel(extra, false)?;
    writer::decode(raw)
}

pub(super) fn display(body: &InvokeBody, session: &str) -> Result<Display> {
    let (raw, extra) = json_body(body)?;
    let operation = control(raw, session)?;
    channel(extra, matches!(operation, Display::Bind {}))?;
    match &operation {
        Display::Bind {} => (),
        Display::Dirty { modes } => check(matches!(
            modes.as_slice(),
            [_] | [Mode::Live, Mode::Recorded]
        ))?,
        Display::Received {
            delivery_id,
            pass_id,
            ..
        } => {
            token(delivery_id)?;
            token(pass_id)?;
        }
    }
    Ok(operation)
}

pub(super) fn counter(body: &InvokeBody, session: &str) -> Result<(String, Counter)> {
    let (raw, extra) = json_body(body)?;
    let Authorized {
        credential,
        operation,
    } = control(raw, session)?;
    token(&credential)?;
    channel(extra, matches!(operation, Counter::Bind {}))?;
    match &operation {
        Counter::Bind {} => (),
        Counter::Scheduled { delivery_id } => token(delivery_id)?,
        Counter::Begin { request_id, .. } => {
            if request_id.len() > 128 {
                return Err(Code::LimitExceeded);
            }
            check(
                !request_id.is_empty()
                    && !request_id.starts_with('0')
                    && request_id.bytes().all(|b| b.is_ascii_digit()),
            )?;
        }
        Counter::Complete { pass_id, total } => {
            token(pass_id)?;
            if *total > (1 << 53) - 1 {
                return Err(Code::LimitExceeded);
            }
        }
        Counter::Abandon { pass_id } => token(pass_id)?,
    }
    Ok((credential, operation))
}
