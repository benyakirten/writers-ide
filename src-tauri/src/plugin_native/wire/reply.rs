use super::{Code, PAGE_BYTES, PAGE_ENTRIES, READ_BYTES, SMALL_BYTES, STATUS_BYTES, VERSION};
use serde::Serialize;
use std::io::{self, Write};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Attachment<'a> {
    pub credential: &'a str,
    pub project_files: bool,
    pub external_links: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status<'a> {
    pub revision: &'a str,
    pub initialized: bool,
    pub reconciling: bool,
    pub needs_reconciliation: bool,
    pub last_reconciled_at: Option<i64>,
    pub last_error: Option<&'a str>,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    File,
    Directory,
    Unsupported,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Entry<'a> {
    pub path: &'a str,
    pub kind: Kind,
    pub size_bytes: Option<u64>,
    pub modified_at: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page<'a> {
    pub entries: &'a [Entry<'a>],
    pub status: &'a Status<'a>,
    pub next_token: Option<&'a str>,
}

#[derive(Serialize)]
struct Success<T> {
    v: u8,
    result: T,
}

#[derive(Serialize)]
struct Failure {
    v: u8,
    code: Code,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Offer<'a> {
    v: u8,
    attempt_id: &'a str,
    ticket: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Notice<'a> {
    v: u8,
    request_id: &'a str,
    delivery_id: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Taken<'a> {
    request_id: &'a str,
    delivery_id: &'a str,
    status: &'a Status<'a>,
}

// Stop during serialization, including JSON escaping, rather than building an oversized reply.
struct BoundedJson {
    bytes: Vec<u8>,
    limit: usize,
}

impl Write for BoundedJson {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > self.limit - self.bytes.len() {
            return Err(io::Error::other("native reply too large"));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn encode(value: impl Serialize, limit: usize) -> Result<Vec<u8>, Code> {
    let mut writer = BoundedJson {
        bytes: Vec::new(),
        limit,
    };
    serde_json::to_writer(&mut writer, &value).map_err(|_| Code::LimitExceeded)?;
    Ok(writer.bytes)
}

pub(crate) fn offer(attempt_id: &str, ticket: &str) -> Result<Vec<u8>, Code> {
    encode(
        Offer {
            v: VERSION,
            attempt_id,
            ticket,
        },
        SMALL_BYTES,
    )
}

pub(crate) fn attached(result: Attachment<'_>) -> Result<Vec<u8>, Code> {
    encode(Success { v: VERSION, result }, SMALL_BYTES)
}

pub(crate) fn ack() -> Result<Vec<u8>, Code> {
    encode(
        Success {
            v: VERSION,
            result: (),
        },
        SMALL_BYTES,
    )
}

pub(crate) fn failure(code: Code) -> Result<Vec<u8>, Code> {
    encode(Failure { v: VERSION, code }, SMALL_BYTES)
}

pub(crate) fn page(result: Page<'_>) -> Result<Vec<u8>, Code> {
    if result.entries.len() > PAGE_ENTRIES {
        return Err(Code::LimitExceeded);
    }
    encode(result.status, STATUS_BYTES)?;
    encode(Success { v: VERSION, result }, PAGE_BYTES)
}

pub(crate) fn notice(request_id: &str, delivery_id: &str) -> Result<Vec<u8>, Code> {
    super::check_delivery(request_id, delivery_id)?;
    encode(
        Notice {
            v: VERSION,
            request_id,
            delivery_id,
        },
        SMALL_BYTES,
    )
}

pub(crate) fn taken(
    request_id: &str,
    delivery_id: &str,
    status: &Status<'_>,
) -> Result<Vec<u8>, Code> {
    super::check_delivery(request_id, delivery_id)?;
    let result = Taken {
        request_id,
        delivery_id,
        status,
    };
    encode(Success { v: VERSION, result }, STATUS_BYTES)
}

pub(crate) fn read(bytes: Vec<u8>) -> Result<Vec<u8>, Code> {
    if bytes.len() > READ_BYTES {
        return Err(Code::LimitExceeded);
    }
    Ok(bytes)
}
