//! Independent expectations for the generated writer script, not writer admission rules.
use super::*;
use crate::local_project::Sample;

#[derive(Default)]
pub(in crate::plugin_native::capture::count) struct History {
    pub(super) records: Vec<String>,
    added: Option<String>,
}

impl History {
    pub(in crate::plugin_native::capture::count) fn complete(&self) -> bool {
        self.records.len() == 5 && self.added.is_some()
    }

    pub(in crate::plugin_native::capture::count) fn added(&self) -> Option<&str> {
        self.added.as_deref()
    }

    pub(in crate::plugin_native::capture::count) fn matches_outline(
        &self,
        sample: &Sample,
        step: usize,
        chapters: &[Chapter],
    ) -> bool {
        matches_outline(sample, step, self.added(), chapters)
    }
}

fn matches_outline(
    sample: &Sample,
    step: usize,
    added: Option<&str>,
    chapters: &[Chapter],
) -> bool {
    let mut expected: Vec<_> = sample
        .chapter_ids
        .iter()
        .enumerate()
        .map(|(i, id)| Chapter {
            id: id.clone(),
            title: format!("Chapter {}", i + 1),
        })
        .collect();
    if step >= 5 {
        expected[41].title = "Revised chapter".into();
    }
    if step >= 6 {
        expected.swap(41, 42);
    }
    if matches!(step, 7 | 9) {
        let Some(id) = added else { return false };
        expected.insert(
            43,
            Chapter {
                id: id.into(),
                title: "Chapter 101".into(),
            },
        );
    }
    chapters == expected
}

fn add_caret(caret: Option<&Caret>, initial: &str, added: &str) -> bool {
    let Some(Caret {
        before: Some(before),
        after: Some(after),
    }) = caret
    else {
        return false;
    };
    before.chapter == initial
        && after.chapter == added
        && after.block == 0
        && after.offset == 0
        && after.affinity == "after"
}

impl Completion {
    pub(in crate::plugin_native::capture::count) fn verify_history(
        &self,
        sample: &Sample,
        history: &mut History,
        step: usize,
    ) -> bool {
        match (&self.request.operation, &self.outcome) {
            (Operation::Open {}, Ok(Outcome::Open(summary))) => {
                summary.commit == sample.seed
                    && history.matches_outline(sample, 0, &summary.chapters)
            }
            (
                Operation::Record {
                    edits,
                    chapters,
                    base_commit,
                    retired_chapter_ids,
                    caret,
                    ..
                },
                Ok(Outcome::Record(revision)),
            ) => {
                let expected_records = match step {
                    1 | 2 => step - 1,
                    5..=7 => step - 3,
                    _ => return false,
                };
                let parent = history.records.last().unwrap_or(&sample.seed);
                if history.records.len() != expected_records
                    || base_commit != parent
                    || revision.parent.as_ref() != Some(parent)
                    || revision.commit == sample.seed
                    || history.records.contains(&revision.commit)
                    || !retired_chapter_ids.is_empty()
                {
                    return false;
                }
                let added = match (step, edits.as_slice()) {
                    (1 | 2, [edit]) if edit.id == sample.initial => None,
                    (5 | 6, []) => None,
                    (7, [edit])
                        if authored::hex(&edit.id, 32)
                            && !sample.chapter_ids.contains(&edit.id)
                            && add_caret(caret.as_ref(), &sample.initial, &edit.id)
                            && authored::body(edit.document.as_bytes())
                                == Ok(authored::blank()) =>
                    {
                        Some(edit.id.clone())
                    }
                    _ => return false,
                };
                if !matches_outline(sample, step, added.as_deref(), chapters) {
                    return false;
                }
                history.added = added;
                history.records.push(revision.commit.clone());
                true
            }
            (
                Operation::Move {
                    direction,
                    loaded,
                    base_commit,
                    ..
                },
                Ok(Outcome::Move(Some(visit))),
            ) => {
                let (base, target) = match (step, direction, history.records.as_slice()) {
                    (3, Direction::Undo {}, [a, b]) => (b, a),
                    (4, Direction::Redo {}, [a, b]) => (a, b),
                    (8, Direction::Undo {}, [_, _, _, moved, add]) => (add, moved),
                    (9, Direction::Redo {}, [_, _, _, moved, add]) => (moved, add),
                    _ => return false,
                };
                if base_commit != base
                    || visit.current.commit != *target
                    || !history.matches_outline(sample, step, &visit.current.chapters)
                {
                    return false;
                }
                if step <= 4 {
                    return loaded == std::slice::from_ref(&sample.initial)
                        && visit.changed == *loaded;
                }
                let Some(added) = history.added() else {
                    return false;
                };
                let expected_loaded = if step == 8 {
                    vec![sample.initial.as_str(), added]
                } else {
                    vec![sample.initial.as_str()]
                };
                *loaded == expected_loaded
                    && visit.changed == [added]
                    && visit.bodies.is_empty()
                    && add_caret(visit.caret.as_ref(), &sample.initial, added)
            }
            (Operation::Chapter { .. }, Ok(Outcome::Chapter(_)))
            | (Operation::Close {}, Ok(Outcome::Closed)) => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn add_and_navigation_reject_same_size_substitutions_and_wrong_history_edges() {
        let sample = Sample::create().unwrap();
        let mut history = History {
            records: (1..=4).map(|n| format!("{n:040x}")).collect(),
            added: None,
        };
        let parent = history.records[3].clone();
        let child = format!("{:040x}", 5);
        let added = token().unwrap();
        let mut chapters: Vec<Chapter> = sample
            .open()
            .unwrap()
            .summary::<Summary>()
            .unwrap()
            .chapters;
        chapters[41].title = "Revised chapter".into();
        chapters.swap(41, 42);
        let moved = chapters.clone();
        chapters.insert(
            43,
            Chapter {
                id: added.clone(),
                title: "Chapter 101".into(),
            },
        );
        let caret = json!({
            "before":{"chapter":sample.initial,"block":0,"offset":22,"affinity":"after"},
            "after":{"chapter":added,"block":0,"offset":0,"affinity":"after"}
        });
        let mut fields = json!({"v":1,"session":token().unwrap(),"operationId":"1","positionId":token().unwrap(),
            "op":"record","baseCommit":parent,"chapters":chapters,"retiredChapterIds":[],"caret":caret,
            "edits":[{"id":added,"document":r#"{"type":"doc","content":[{"type":"paragraph"}]}"#}]});
        let record = |input: &serde_json::Value| Completion {
            request: decode(&input.to_string()).unwrap(),
            outcome: Ok(Outcome::Record(Revision {
                commit: child.clone(),
                parent: Some(parent.clone()),
            })),
        };
        let mut invalid = fields.clone();
        invalid["caret"]["before"]["chapter"] = json!(sample.chapter_ids[0]);
        assert!(!record(&invalid).verify_history(&sample, &mut history, 7));
        invalid = fields.clone();
        invalid["edits"][0]["document"] =
            json!(r#"{"type":"doc","content":[{"type":"paragraph"},{"type":"paragraph"}]}"#);
        assert!(!record(&invalid).verify_history(&sample, &mut history, 7));
        assert!(record(&fields).verify_history(&sample, &mut history, 7));
        chapters[43].id = token().unwrap();
        assert!(!history.matches_outline(&sample, 9, &chapters));
        assert!(!history.matches_outline(&sample, 8, &chapters));
        fields = json!({"v":1,"session":token().unwrap(),"operationId":"2","positionId":token().unwrap(),
            "op":"move","baseCommit":child,"direction":{"kind":"undo"},"loaded":[sample.initial,added]});
        let mut undo = Completion {
            request: decode(&fields.to_string()).unwrap(),
            outcome: Ok(Outcome::Move(Some(Visit {
                current: Summary {
                    commit: parent,
                    published_commit: None,
                    title: "Manuscript".into(),
                    chapters: moved,
                },
                changed: vec![added.clone()],
                bodies: BTreeMap::new(),
                caret: Some(serde_json::from_value(caret).unwrap()),
            }))),
        };
        assert!(undo.verify_history(&sample, &mut history, 8));
        fields["loaded"] = json!([sample.initial]);
        undo.request = decode(&fields.to_string()).unwrap();
        assert!(!undo.verify_history(&sample, &mut history, 8));
        fields["loaded"] = json!([sample.initial, added]);
        undo.request = decode(&fields.to_string()).unwrap();
        let Ok(Outcome::Move(Some(visit))) = &mut undo.outcome else {
            panic!()
        };
        visit.changed = vec![sample.initial.clone()];
        assert!(!undo.verify_history(&sample, &mut history, 8));
        sample.cleanup().unwrap();
    }
}
