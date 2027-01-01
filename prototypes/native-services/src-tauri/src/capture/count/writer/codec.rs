use super::{authored, Caret, Chapter, Code, Position, Request, Result};
use serde::{Deserialize, Deserializer, Serialize};
use std::{collections::BTreeSet, io};

use authored::Object;

pub(super) const CONTROL: usize = 4096;
pub(super) const LARGE: usize = 65536;

pub(super) fn check(valid: bool) -> Result<()> {
    valid.then_some(()).ok_or(Code::InvalidInput)
}

pub(super) fn outline(chapters: &[Chapter]) -> Result<()> {
    if chapters.len() > 101 {
        return Err(Code::LimitExceeded);
    }
    check(authored::valid(chapters))
}

fn object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<T, D::Error> {
    Object::<T>::deserialize(d).map(|value| value.0)
}

fn objects<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Vec<T>, D::Error> {
    let values = Vec::<Object<T>>::deserialize(d)?;
    Ok(values.into_iter().map(|v| v.0).collect())
}

pub(super) fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    object(d).map(Some)
}

#[derive(Deserialize)]
struct Envelope {
    v: u8,
    session: String,
    #[serde(rename = "operationId")]
    operation_id: String,
    #[serde(flatten)]
    operation: Operation,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    pub(super) id: String,
    pub(super) document: String,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Direction {
    Undo {},
    Redo {},
    Visit { commit: String },
}

#[derive(Deserialize)]
#[serde(
    tag = "op",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Operation {
    Open {},
    Chapter {
        position_id: String,
        chapter_id: String,
    },
    Record {
        position_id: String,
        base_commit: String,
        #[serde(deserialize_with = "objects")]
        chapters: Vec<Chapter>,
        #[serde(deserialize_with = "objects")]
        edits: Vec<Edit>,
        retired_chapter_ids: Vec<String>,
        #[serde(default, deserialize_with = "present")]
        caret: Option<Caret>,
    },
    Move {
        position_id: String,
        base_commit: String,
        #[serde(deserialize_with = "object")]
        direction: Direction,
        loaded: Vec<String>,
    },
    Close {},
}

fn ids(values: &[String]) -> Result<()> {
    if values.len() > 4 {
        return Err(Code::LimitExceeded);
    }
    let unique: BTreeSet<_> = values.iter().collect();
    check(unique.len() == values.len() && values.iter().all(|id| authored::hex(id, 32)))
}

pub(super) fn request(raw: &str) -> Result<Request> {
    if raw.len() > LARGE {
        return Err(Code::LimitExceeded);
    }
    let Object(message): Object<Envelope> =
        serde_json::from_str(raw).map_err(|_| Code::InvalidInput)?;
    let digits = &message.operation_id;
    check(
        message.v == 1
            && authored::hex(&message.session, 32)
            && !digits.starts_with('0')
            && digits.bytes().all(|b| b.is_ascii_digit()),
    )?;
    let id = digits.parse().map_err(|_| Code::InvalidInput)?;
    if raw.len() > CONTROL && !matches!(message.operation, Operation::Record { .. }) {
        return Err(Code::LimitExceeded);
    }
    match &message.operation {
        Operation::Open {} | Operation::Close {} => (),
        Operation::Chapter {
            position_id,
            chapter_id,
        } => check(authored::hex(position_id, 32) && authored::hex(chapter_id, 32))?,
        Operation::Move {
            position_id,
            base_commit,
            direction,
            loaded,
        } => {
            check(authored::hex(position_id, 32) && authored::hex(base_commit, 40))?;
            if let Direction::Visit { commit } = direction {
                check(authored::hex(commit, 40))?;
            }
            ids(loaded)?;
        }
        Operation::Record {
            position_id,
            base_commit,
            chapters,
            edits,
            retired_chapter_ids,
            caret,
        } => {
            check(authored::hex(position_id, 32) && authored::hex(base_commit, 40))?;
            outline(chapters)?;
            ids(retired_chapter_ids)?;
            if edits.len() > 4 {
                return Err(Code::LimitExceeded);
            }
            let mut edited = BTreeSet::new();
            for edit in edits {
                check(super::member(chapters, &edit.id))?;
                let fresh = edited.insert(&edit.id);
                check(fresh)?;
                authored::body(edit.document.as_bytes())?;
            }
            if let Some(caret) = caret {
                for endpoint in [&caret.before, &caret.after].into_iter().flatten() {
                    check(
                        authored::hex(&endpoint.chapter, 32)
                            && matches!(endpoint.affinity.as_str(), "before" | "after"),
                    )?;
                }
            }
        }
    }
    Ok(Request {
        session: message.session,
        id,
        operation: message.operation,
    })
}

impl Operation {
    pub(super) fn validate(&self, current: &Position, seed: &str) -> Result<()> {
        let old = &current.chapters;
        match self {
            Self::Chapter {
                position_id,
                chapter_id,
            } => check(*position_id == current.id && super::member(old, chapter_id)),
            Self::Move {
                position_id,
                base_commit,
                direction,
                loaded,
            } => {
                check(*position_id == current.id && *base_commit == current.commit)?;
                if let Direction::Visit { commit } = direction {
                    check(commit == seed)?;
                }
                check(loaded.iter().all(|id| super::member(old, id)))
            }
            Self::Record {
                position_id,
                base_commit,
                chapters,
                edits,
                retired_chapter_ids,
                caret,
            } => {
                check(*position_id == current.id && *base_commit == current.commit)?;
                let omitted: BTreeSet<_> = old
                    .iter()
                    .filter(|c| !super::member(chapters, &c.id))
                    .map(|c| &c.id)
                    .collect();
                let retired: BTreeSet<_> = retired_chapter_ids.iter().collect();
                check(omitted == retired)?;
                for chapter in chapters {
                    check(
                        super::member(old, &chapter.id) || edits.iter().any(|e| e.id == chapter.id),
                    )?;
                }
                if let Some(caret) = caret {
                    caret.edge(old, chapters)?;
                }
                Ok(())
            }
            _ => Err(Code::InvalidInput),
        }
    }
}

pub(super) fn reply(result: impl Serialize, limit: usize) -> Result<Vec<u8>> {
    #[derive(Serialize)]
    struct Reply<T> {
        v: u8,
        result: T,
    }
    let mut bytes = vec![0; limit];
    let mut output = io::Cursor::new(bytes.as_mut_slice());
    serde_json::to_writer(&mut output, &Reply { v: 1, result }).map_err(|_| Code::LimitExceeded)?;
    let used = output.position() as usize;
    bytes.truncate(used);
    Ok(bytes)
}
