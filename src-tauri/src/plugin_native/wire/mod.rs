//! Private v1 messages. Callers must still check the document, credential, grants and target.
pub(super) mod reply;
pub(super) mod request;
#[cfg(test)]
mod tests;

use serde::Serialize;

const VERSION: u8 = 1;
const SMALL_BYTES: usize = 4 * 1024;
const REQUEST_BYTES: usize = 64 * 1024;
const URL_BYTES: usize = 8 * 1024;
const PAGE_BYTES: usize = 1024 * 1024;
const STATUS_BYTES: usize = 16 * 1024;
pub(super) const READ_BYTES: usize = 16 * 1024 * 1024;
const PAGE_ENTRIES: usize = 256;
// The subscription ID must also fit a notice and the smaller control route.
const SUBSCRIPTION_ID_DIGITS: usize = 128;

fn check_request_id(id: &str) -> Result<(), Code> {
    if id.is_empty() || id.starts_with('0') || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Code::InvalidInput);
    }
    Ok(())
}

fn check_subscription_id(id: &str) -> Result<(), Code> {
    check_request_id(id)?;
    if id.len() > SUBSCRIPTION_ID_DIGITS {
        return Err(Code::LimitExceeded);
    }
    Ok(())
}

fn check_delivery(request_id: &str, delivery_id: &str) -> Result<(), Code> {
    check_subscription_id(request_id)?;
    if delivery_id.len() != 32
        || !delivery_id
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(Code::InvalidInput);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Code {
    Revoked,
    Cancelled,
    DeadlineExceeded,
    PermissionDenied,
    InvalidInput,
    Unavailable,
    NotFound,
    FileChanged,
    LimitExceeded,
    UnsupportedEntry,
    Io,
}
