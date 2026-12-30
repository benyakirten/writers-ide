use serde::{Deserialize, Serialize};

use super::{format, git::Files};

const FIELD: &str = "Writers-IDE-Caret: ";
const VERSION: &str = "1 ";
const PAYLOAD_LIMIT: usize = 256;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Affinity {
    Before,
    After,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    chapter: String,
    block: u32,
    offset: u32,
    affinity: Affinity,
}

impl Endpoint {
    fn belongs_to(&self, files: &Files) -> bool {
        format::hex(&self.chapter, 32) && files.chapters.contains_key(&self.chapter)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::local_project) struct HistoryCaret {
    #[serde(skip_serializing_if = "Option::is_none")]
    before: Option<Endpoint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    after: Option<Endpoint>,
}

impl HistoryCaret {
    pub(super) fn for_edge(self, parent: &Files, child: &Files) -> Option<Self> {
        let before = self.before.filter(|endpoint| endpoint.belongs_to(parent));
        let after = self.after.filter(|endpoint| endpoint.belongs_to(child));
        if before.is_none() && after.is_none() {
            return None;
        }
        Some(Self { before, after })
    }

    pub(super) fn append_field(&self, message: &mut String) -> serde_json::Result<()> {
        let payload = serde_json::to_string(self)?;
        if payload.len() <= PAYLOAD_LIMIT {
            message.push('\n');
            message.push_str(FIELD);
            message.push_str(VERSION);
            message.push_str(&payload);
            message.push('\n');
        }
        Ok(())
    }

    pub(super) fn from_commit(bytes: &[u8]) -> Option<Self> {
        let mut lines = bytes.split(|&byte| byte == b'\n');
        lines.by_ref().find(|line| line.is_empty())?; // End of Git headers.
        lines.next()?; // Skip the commit title.
        let mut fields = lines.filter_map(|line| line.strip_prefix(FIELD.as_bytes()));
        let payload = fields.next()?.strip_prefix(VERSION.as_bytes())?;
        if payload.len() > PAYLOAD_LIMIT || fields.next().is_some() {
            return None;
        }
        // Serde structs also accept sequences. The persisted format requires named fields.
        let shape: serde_json::Value = serde_json::from_slice(payload).ok()?;
        let fields = shape.as_object()?;
        for name in ["before", "after"] {
            if fields
                .get(name)
                .is_some_and(|value| !value.is_null() && !value.is_object())
            {
                return None;
            }
        }
        serde_json::from_slice(payload).ok()
    }
}
