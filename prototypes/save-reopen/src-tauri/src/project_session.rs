use serde::Deserialize;
use serde_json::{json, Value};

use crate::store::{Catalog, Item, Payload, Reference, SaveRequest, MAX_PAYLOAD_BYTES};

pub(crate) const CHAPTER_ID: &str = "chapter";
pub(crate) const CHAPTER_SIX_ID: &str = "chapter-6";
pub(crate) const NOTE_ID: &str = "research-1";
const CHAPTER_FORMAT: &str = "application/vnd.wide.fixture-authored-blocks+json";
const NOTE_FORMAT: &str = "application/vnd.wide.fixture-note+json";
const NOTE_LINK: &str = "#research-1";
const MAX_SAFE_REVISION: u64 = (1 << 53) - 1;

fn chapter_item() -> Item {
    Item {
        id: CHAPTER_ID.into(),
        parent_id: None,
        position: 0,
        title: "Chapter Five".into(),
        format: Some(CHAPTER_FORMAT.into()),
        format_version: Some(1),
    }
}

fn chapter_six_item() -> Item {
    Item {
        id: CHAPTER_SIX_ID.into(),
        parent_id: None,
        position: 1,
        title: "Chapter Six".into(),
        format: Some("text/plain".into()),
        format_version: Some(1),
    }
}

fn note_item() -> Item {
    Item {
        id: NOTE_ID.into(),
        parent_id: None,
        position: 2,
        title: "Research note".into(),
        format: Some(NOTE_FORMAT.into()),
        format_version: Some(1),
    }
}

const PASTE_CHAPTER: &str =
    include_str!("../../../../e2e/fixtures/word-processing/authored-save-source-chapter.json");

pub(crate) fn paste_seed() -> SaveRequest {
    let mut request = seed();
    request.payloads[0].bytes = PASTE_CHAPTER.as_bytes().to_vec();
    request
}

pub(crate) fn seed() -> SaveRequest {
    let paragraph = "The harbor is quiet before the first ferry. ".repeat(34);
    let chapter = json!([
        {"type":"paragraph", "attrs":{"indent":2,"align":"start"}, "content":[
            {"type":"text", "text":paragraph.trim_end(), "marks":[{"type":"bold"}]}
        ]},
        {"type":"pageEnd"},
        {"type":"paragraph", "attrs":{"indent":2,"align":"start"}, "content":[
            {"type":"text", "text":"After the explicit page break."}
        ]}
    ]);
    SaveRequest {
        expected_revision: 0,
        catalog: Catalog {
            revision: 1,
            items: vec![chapter_item(), chapter_six_item()],
            references: vec![],
        },
        payloads: vec![
            Payload {
                id: CHAPTER_ID.into(),
                bytes: chapter.to_string().into_bytes(),
            },
            Payload {
                id: CHAPTER_SIX_ID.into(),
                bytes: b"Chapter Six begins on the far shore.".to_vec(),
            },
        ],
        history: None,
    }
}

fn note_reference() -> Reference {
    Reference {
        source_id: CHAPTER_ID.into(),
        target_id: NOTE_ID.into(),
    }
}

pub(crate) fn validate_catalog(catalog: &Catalog) -> Result<bool, String> {
    if !(1..=MAX_SAFE_REVISION).contains(&catalog.revision)
        || !(2..=3).contains(&catalog.items.len())
    {
        return Err("invalid project session revision or item count".into());
    }
    let chapter = catalog.items.iter().find(|item| item.id == CHAPTER_ID);
    if chapter != Some(&chapter_item()) {
        return Err("invalid project session chapter record".into());
    }
    let chapter_six = catalog.items.iter().find(|item| item.id == CHAPTER_SIX_ID);
    if chapter_six != Some(&chapter_six_item()) {
        return Err("invalid project session Chapter Six record".into());
    }
    let has_note = catalog.items.len() == 3;
    if has_note {
        let note = catalog.items.iter().find(|item| item.id == NOTE_ID);
        if note != Some(&note_item()) || catalog.references != [note_reference()] {
            return Err("invalid project session note record or reference".into());
        }
    } else if !catalog.references.is_empty() {
        return Err("unexpected project session reference without a note".into());
    }
    Ok(has_note)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    id: String,
    text: String,
}

#[derive(Default)]
struct ChapterFacts {
    has_z: bool,
    has_note_link: bool,
    has_page_end: bool,
    has_bold: bool,
}

fn inspect_node(node: &Value, facts: &mut ChapterFacts) -> Result<(), String> {
    let kind = node["type"]
        .as_str()
        .ok_or("invalid authored chapter node")?;
    let layout_attrs = ["index", "peer", "layoutIn", "layoutOut", "layoutFiller"];
    let has_layout_attrs = layout_attrs
        .iter()
        .any(|name| node["attrs"].get(name).is_some());
    if matches!(kind, "doc" | "page") || has_layout_attrs {
        return Err("authored chapter contains a layout wrapper or attribute".into());
    }
    if kind == "text" {
        let text = node["text"]
            .as_str()
            .ok_or("invalid authored chapter text")?;
        facts.has_z |= text.contains('Z');
        if let Some(marks) = node["marks"].as_array() {
            for mark in marks {
                facts.has_bold |= mark["type"] == "bold";
                facts.has_note_link |= mark["type"] == "link" && mark["attrs"]["href"] == NOTE_LINK;
            }
        }
    }
    if let Some(content) = node.get("content") {
        let children = content
            .as_array()
            .ok_or("invalid authored chapter content")?;
        for child in children {
            inspect_node(child, facts)?;
        }
    }
    Ok(())
}

fn inspect_payloads(
    payloads: &[Payload],
    has_note: bool,
) -> Result<(ChapterFacts, Option<Note>), String> {
    if payloads.len() != 2 + usize::from(has_note) {
        return Err("project session requires a payload for each item".into());
    }
    if payloads
        .iter()
        .any(|payload| payload.bytes.len() > MAX_PAYLOAD_BYTES)
    {
        return Err("project session payload exceeds fixture byte limit".into());
    }
    let chapter_six = payloads.iter().find(|payload| payload.id == CHAPTER_SIX_ID);
    let chapter_six = chapter_six.ok_or("missing project session Chapter Six payload")?;
    std::str::from_utf8(&chapter_six.bytes)
        .map_err(|_| "project session Chapter Six payload is not UTF-8")?;
    let chapter = payloads.iter().find(|payload| payload.id == CHAPTER_ID);
    let chapter = chapter.ok_or("missing project session chapter payload")?;
    let blocks: Vec<Value> = serde_json::from_slice(&chapter.bytes)
        .map_err(|cause| format!("invalid authored chapter JSON: {cause}"))?;
    if blocks.is_empty() {
        return Err("authored chapter has no blocks".into());
    }
    let mut facts = ChapterFacts::default();
    for block in &blocks {
        facts.has_page_end |= block["type"] == "pageEnd";
        inspect_node(block, &mut facts)?;
    }
    if facts.has_note_link != has_note {
        return Err("authored chapter link does not match the project session note".into());
    }
    let note = if has_note {
        let payload = payloads.iter().find(|payload| payload.id == NOTE_ID);
        let payload = payload.ok_or("missing project session note payload")?;
        let note: Note = serde_json::from_slice(&payload.bytes)
            .map_err(|cause| format!("invalid project session note JSON: {cause}"))?;
        if note.id != NOTE_ID {
            return Err("project session note payload has the wrong ID".into());
        }
        Some(note)
    } else {
        None
    };
    Ok((facts, note))
}

pub(crate) fn validate_payloads(payloads: &[Payload], has_note: bool) -> Result<(), String> {
    inspect_payloads(payloads, has_note)?;
    Ok(())
}

pub fn verify_smoke(root: &std::path::Path) -> Result<(), String> {
    let snapshot = crate::store::read_project_snapshot(root)?;
    if snapshot.history.is_none() {
        return Err("final SQLite snapshot is missing project history".into());
    }
    let (chapter, note) = inspect_payloads(&snapshot.payloads, true)?;
    if !chapter.has_z || !chapter.has_note_link || !chapter.has_page_end || !chapter.has_bold {
        return Err(
            "final SQLite chapter is missing the keyboard edit, note link, authored break or bold"
                .into(),
        );
    }
    if !note.is_some_and(|note| note.text == "Edited note during save.") {
        return Err("final SQLite note is missing its exact edited text".into());
    }
    Ok(())
}

pub fn verify_autosave_smoke(root: &std::path::Path) -> Result<(), String> {
    verify_smoke(root)?;
    let chapter = crate::store::read_payload(root, CHAPTER_SIX_ID)?;
    if chapter.bytes != b"Chapter Six saved after explicit retry." {
        return Err("final SQLite chapter is missing the explicit retry edit".into());
    }
    Ok(())
}

pub fn verify_paste_smoke(root: &std::path::Path) -> Result<(), String> {
    let snapshot = crate::store::read_project_snapshot(root)?;
    if snapshot.catalog.revision != 2 || validate_catalog(&snapshot.catalog)? {
        return Err("paste smoke did not save exactly one revision without a note".into());
    }
    validate_payloads(&snapshot.payloads, false)?;
    let seed = paste_seed();
    let second = snapshot
        .payloads
        .iter()
        .find(|payload| payload.id == CHAPTER_SIX_ID);
    if second != Some(&seed.payloads[1]) {
        return Err("paste changed Chapter Six on disk".into());
    }
    let original: Value = serde_json::from_str(PASTE_CHAPTER).map_err(|cause| cause.to_string())?;
    let expected = expected_paste(&original)?;
    let chapter = snapshot
        .payloads
        .iter()
        .find(|payload| payload.id == CHAPTER_ID)
        .ok_or("missing saved paste chapter")?;
    let saved: Value = serde_json::from_slice(&chapter.bytes).map_err(|cause| cause.to_string())?;
    if saved != expected {
        return Err("saved chapter does not match the expected authored paste".into());
    }
    let history = snapshot
        .history
        .ok_or("paste smoke is missing stored history")?;
    let history: Value = serde_json::from_str(&history).map_err(|cause| cause.to_string())?;
    let points = history["nodes"]
        .as_array()
        .ok_or("missing stored paste points")?;
    if history["active"] != 1
        || points.len() != 2
        || !points[0]["parent"].is_null()
        || points[1]["parent"] != 0
    {
        return Err("invalid stored paste history path".into());
    }
    for (point, chapter) in points.iter().zip([original, expected]) {
        let encoded = point["chapter"]
            .as_str()
            .ok_or("missing stored paste history chapter")?;
        let stored_doc: Value = serde_json::from_str(encoded).map_err(|cause| cause.to_string())?;
        if stored_doc != chapter {
            return Err("stored paste history chapter differs from its expected version".into());
        }
    }
    Ok(())
}

fn expected_paste(original: &Value) -> Result<Value, String> {
    let first = original[1]["content"][0]["text"]
        .as_str()
        .ok_or("missing first paste seed paragraph")?;
    let second = original[2]["content"][0]["text"]
        .as_str()
        .ok_or("missing second paste seed paragraph")?;
    let prefix: String = first.chars().take(16).collect();
    let suffix: String = second.chars().skip(24).collect();
    Ok(json!([
        original[0],
        {"type":"paragraph", "attrs":{"indent":2,"align":"start"}, "content":[
            {"type":"text","text":format!("{prefix}Harbor order"),"marks":[{"type":"bold"}]},
            {"type":"text","text":" stays."}
        ]},
        {"type":"paragraph", "attrs":{"indent":0,"align":"left"}, "content":[
            {"type":"text","text":"Keep the map","marks":[{"type":"italic"}]},
            {"type":"text","text":" nearby."},
            {"type":"text","text":suffix,"marks":[{"type":"italic"}]}
        ]},
        original[3],
        original[4]
    ]))
}

#[cfg(test)]
#[path = "project_session_recovery_tests.rs"]
mod recovery_tests;

#[cfg(test)]
pub(crate) fn with_note() -> SaveRequest {
    let mut request = seed();
    request.expected_revision = request.catalog.revision;
    request.catalog.revision += 1;
    request.catalog.items.push(note_item());
    request.catalog.references.push(note_reference());
    let chapter = &mut request.payloads[0];
    let mut blocks: Value = serde_json::from_slice(&chapter.bytes).unwrap();
    blocks[0]["content"].as_array_mut().unwrap().push(json!({
        "type":"text", "text":"Z", "marks":[{"type":"link", "attrs":{"href":NOTE_LINK}}]
    }));
    chapter.bytes = blocks.to_string().into_bytes();
    request.payloads.push(Payload {
        id: NOTE_ID.into(),
        bytes: json!({"id":NOTE_ID, "text":"Edited note during save."})
            .to_string()
            .into_bytes(),
    });
    request
}
