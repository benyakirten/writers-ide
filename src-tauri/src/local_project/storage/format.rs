use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{Chapter, Result};

pub(super) const MANIFEST: &str = "project.json";
pub(super) const CHAPTERS: &str = "chapters";
pub(super) const MARKER: &str = ".writers-ide-project";
pub(super) const MARKER_BYTES: &[u8] = b"Writer's IDE desktop project\n";
pub(super) const VERSION: u32 = 1;
pub(super) const MANIFEST_LIMIT: usize = 2 * 1024 * 1024;
pub(super) const DOCUMENT_LIMIT: usize = 8 * 1024 * 1024;
pub(super) const MAX_CHAPTERS: usize = 10_000;
pub(super) const BLANK: &[u8] = b"{\"type\":\"doc\",\"content\":[{\"type\":\"paragraph\"}]}";

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Manifest {
    pub(super) version: u32,
    pub(super) project_id: String,
    pub(super) title: String,
    pub(super) chapters: Vec<Chapter>,
}

impl Manifest {
    pub(super) fn decode(bytes: &[u8]) -> Result<Self> {
        #[derive(Deserialize)]
        struct Version {
            version: u32,
        }
        if serde_json::from_slice::<Version>(bytes)?.version != VERSION {
            return Err("Unsupported Writer's IDE project version.".into());
        }
        let manifest: Self = serde_json::from_slice(bytes)?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub(super) fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        pretty(self, MANIFEST_LIMIT)
    }

    fn validate(&self) -> Result<()> {
        if self.version != VERSION || !hex(&self.project_id, 32) {
            return Err("Invalid project version or identity.".into());
        }
        title(&self.title)?;
        outline(&self.chapters)
    }
}

pub(super) fn outline(chapters: &[Chapter]) -> Result<()> {
    if chapters.is_empty() || chapters.len() > MAX_CHAPTERS {
        return Err("The project has an unsupported chapter count.".into());
    }
    let mut seen = HashSet::with_capacity(chapters.len());
    for chapter in chapters {
        if !hex(&chapter.id, 32) || !seen.insert(&chapter.id) {
            return Err("Invalid or duplicate chapter ID.".into());
        }
        title(&chapter.title)?;
    }
    Ok(())
}

fn title(value: &str) -> Result<()> {
    if value.trim().is_empty() || value.len() > 1024 || value.chars().any(char::is_control) {
        return Err(
            "Expected a nonempty title without control characters (up to 1024 bytes).".into(),
        );
    }
    Ok(())
}

pub(super) fn folder_name(name: &str) -> Result<()> {
    title(name)?;
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].into_iter().any(|prefix| {
        matches!(
            stem.strip_prefix(prefix),
            Some("0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        )
    });
    if name.len() > 240
        || name.starts_with('.')
        || name.starts_with(' ')
        || name.ends_with(['.', ' '])
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || reserved
    {
        return Err("The project title cannot be used as a new folder name.".into());
    }
    Ok(())
}

pub(super) fn hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(super) fn random_id() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| format!("Could not generate a project ID: {e}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(super) fn filename(id: &str) -> String {
    format!("{id}.json")
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum Document {
    Doc { content: Vec<Block> },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum Block {
    Paragraph {
        #[serde(default)]
        content: Vec<Inline>,
    },
    Heading {
        attrs: HeadingAttrs,
        #[serde(default)]
        content: Vec<Inline>,
    },
    PageEnd {},
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HeadingAttrs {
    level: u8,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum Inline {
    Text {
        text: String,
        #[serde(default)]
        marks: Vec<Mark>,
    },
}

#[derive(Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum Mark {
    Bold {},
    Italic {},
}

fn parse_document(bytes: &[u8]) -> Result<Document> {
    if bytes.len() > DOCUMENT_LIMIT {
        return Err("The chapter document exceeds its size limit.".into());
    }
    let document = serde_json::from_slice(bytes)?;
    let Document::Doc { content } = &document;
    if content.is_empty() {
        return Err("A chapter must contain at least one authored block.".into());
    }
    for block in content {
        let inline = match block {
            Block::Paragraph { content } => content,
            Block::Heading { attrs, content } => {
                if !(1..=6).contains(&attrs.level) {
                    return Err("Heading levels must be between 1 and 6.".into());
                }
                content
            }
            Block::PageEnd {} => continue,
        };
        for Inline::Text { text, marks } in inline {
            if text.is_empty() || marks.len() > 2 || (marks.len() == 2 && marks[0] == marks[1]) {
                return Err("Empty text and duplicate text marks are not supported.".into());
            }
        }
    }
    Ok(document)
}

pub(super) fn validate_document(bytes: &[u8]) -> Result<()> {
    parse_document(bytes)?;
    Ok(())
}

pub(super) fn encode_document(bytes: &[u8]) -> Result<Vec<u8>> {
    validate_document(bytes)?;
    // Keep the supplied JSON shape. The typed parser rejects fields rather than dropping them.
    let json: serde_json::Value = serde_json::from_slice(bytes)?;
    pretty(&json, DOCUMENT_LIMIT)
}

fn pretty(value: &impl Serialize, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    if bytes.len() > limit {
        return Err("The formatted project file exceeds its size limit.".into());
    }
    Ok(bytes)
}
