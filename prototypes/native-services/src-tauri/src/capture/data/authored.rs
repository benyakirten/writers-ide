use super::{encode, Code, BODY_LIMIT};
use serde::{de, Deserialize, Deserializer, Serialize};
use std::{fmt, marker::PhantomData};

#[cfg(test)]
use crate::local_project::validation as format;

// Packaged capture needs only the format checks, not the project owner.
#[cfg(not(test))]
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
#[cfg(not(test))]
#[allow(dead_code)]
#[path = "../../../../../../src-tauri/src/local_project/storage/format.rs"]
mod format;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::plugin_native::capture) struct Chapter {
    pub id: String,
    pub title: String,
}

#[cfg(test)]
pub(in crate::plugin_native::capture) fn valid(chapters: &[Chapter]) -> bool {
    format::outline(chapters).is_ok()
}

#[cfg(test)]
pub(in crate::plugin_native::capture) fn hex(value: &str, len: usize) -> bool {
    format::hex(value, len)
}

pub(super) fn valid_id(id: &str) -> bool {
    format::hex(id, 32)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    edits: Vec<String>,
    #[serde(default, deserialize_with = "outline")]
    outline: Option<Vec<Chapter>>,
}

// Missing means reuse the pin. Explicit null is not an outline.
fn outline<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Vec<Chapter>>, D::Error> {
    let chapters = Vec::<Object<Chapter>>::deserialize(d)?;
    Ok(Some(chapters.into_iter().map(|c| c.0).collect()))
}

pub(super) fn plan(
    bytes: &[u8],
    pinned: &[Chapter],
) -> std::result::Result<(Vec<Chapter>, Vec<usize>), Code> {
    let Object(plan) =
        serde_json::from_slice::<Object<Plan>>(bytes).map_err(|_| Code::InvalidInput)?;
    let chapters = plan.outline.unwrap_or_else(|| pinned.to_vec());
    if chapters.len() > format::MAX_CHAPTERS || plan.edits.len() > format::MAX_CHAPTERS {
        return Err(Code::LimitExceeded);
    }
    format::outline(&chapters).map_err(|_| Code::InvalidInput)?;
    // A subsequence of a unique outline is itself unique and ordered.
    let mut edits = plan.edits.iter().peekable();
    let mut targets = Vec::with_capacity(edits.len());
    for (index, chapter) in chapters.iter().enumerate() {
        if edits.peek().copied() == Some(&chapter.id) {
            edits.next();
            targets.push(index);
        } else if !pinned.iter().any(|old| old.id == chapter.id) {
            return Err(Code::InvalidInput);
        }
    }
    if edits.next().is_some() {
        return Err(Code::InvalidInput);
    }
    Ok((chapters, targets))
}

// Serde normally also accepts positional arrays for named structs. Require
// JSON objects, while leaving duplicate-field checks to the typed decoder.
pub(in crate::plugin_native::capture) struct Object<T>(pub T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Map<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> de::Visitor<'de> for Map<T> {
            type Value = Object<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: de::MapAccess<'de>>(
                self,
                map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                T::deserialize(de::value::MapAccessDeserializer::new(map)).map(Object)
            }
        }
        d.deserialize_map(Map(PhantomData))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(rename = "type", deserialize_with = "doc")]
    _kind: (),
    content: Vec<Block>,
}
fn doc<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<(), D::Error> {
    if String::deserialize(d)? != "doc" {
        return Err(de::Error::custom("expected authored document"));
    }
    Ok(())
}

// Decode directly to the response model so the intermediate desktop tree
// does not have to coexist with another decoded copy of all the text.
#[derive(Deserialize, Serialize)]
#[serde(from = "Object<AuthoredBlock>", tag = "kind", rename_all = "camelCase")]
enum Block {
    Paragraph { runs: Vec<Run> },
    Heading { level: u8, runs: Vec<Run> },
    PageBreak,
}

impl From<Object<AuthoredBlock>> for Block {
    fn from(Object(block): Object<AuthoredBlock>) -> Self {
        match block {
            AuthoredBlock::Paragraph { runs } => Self::Paragraph { runs },
            AuthoredBlock::Heading { level, runs } => Self::Heading { level, runs },
            AuthoredBlock::PageBreak {} => Self::PageBreak,
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum AuthoredBlock {
    Paragraph {
        #[serde(default, rename(deserialize = "content"))]
        runs: Vec<Run>,
    },
    Heading {
        #[serde(rename(deserialize = "attrs"), deserialize_with = "level")]
        level: u8,
        #[serde(default, rename(deserialize = "content"))]
        runs: Vec<Run>,
    },
    #[serde(rename(deserialize = "pageEnd"))]
    PageBreak {},
}

fn level<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<u8, D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Attrs {
        level: u8,
    }
    let Object(attrs) = Object::<Attrs>::deserialize(d)?;
    if !(1..=6).contains(&attrs.level) {
        return Err(de::Error::custom("invalid heading level"));
    }
    Ok(attrs.level)
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum Inline {
    Text {
        text: String,
        #[serde(default)]
        marks: Vec<Object<Mark>>,
    },
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum Mark {
    Bold {},
    Italic {},
}

#[derive(Serialize, Deserialize)]
#[serde(try_from = "Object<Inline>")]
struct Run {
    text: String,
    bold: bool,
    italic: bool,
}
impl TryFrom<Object<Inline>> for Run {
    type Error = &'static str;
    fn try_from(
        Object(Inline::Text { text, marks }): Object<Inline>,
    ) -> std::result::Result<Self, Self::Error> {
        let mut run = Run {
            text,
            bold: false,
            italic: false,
        };
        if run.text.is_empty() {
            return Err("empty text");
        }
        for Object(mark) in marks {
            match mark {
                Mark::Bold {} if !run.bold => run.bold = true,
                Mark::Italic {} if !run.italic => run.italic = true,
                _ => return Err("duplicate mark"),
            }
        }
        Ok(run)
    }
}

pub(in crate::plugin_native::capture) fn body(bytes: &[u8]) -> std::result::Result<Vec<u8>, Code> {
    let Object(doc) = serde_json::from_slice::<Object<Document>>(bytes).map_err(|error| {
        if error.is_data() {
            Code::UnsupportedEntry
        } else {
            Code::InvalidInput
        }
    })?;
    if doc.content.is_empty() {
        return Err(Code::UnsupportedEntry);
    }
    encode(&doc.content, BODY_LIMIT)
}

pub(super) fn generated(text: String) -> Vec<u8> {
    let run = Run {
        text,
        bold: false,
        italic: false,
    };
    encode(&[Block::Paragraph { runs: vec![run] }], BODY_LIMIT).expect("fixed fixture paragraph")
}
