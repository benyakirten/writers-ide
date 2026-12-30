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
