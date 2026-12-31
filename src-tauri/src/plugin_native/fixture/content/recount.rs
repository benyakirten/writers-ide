//! Expected manuscript states, independent of the consumer cache and snapshot owner.
use super::{
    model::{paragraph, Block, Run},
    words::count,
};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Cases {
    rules: Vec<Rule>,
    checkpoints: Vec<Checkpoint>,
}

#[derive(Deserialize)]
struct Rule {
    name: String,
    blocks: Vec<Option<Vec<String>>>,
    total: usize,
}

#[derive(Deserialize)]
struct Checkpoint {
    name: String,
    live: usize,
    recorded: usize,
}

fn cases() -> Cases {
    serde_json::from_str(include_str!(
        "../../../../../prototypes/native-services/frontend/word-count/cases.json"
    ))
    .unwrap()
}

#[test]
fn reference_rule_matches_shared_examples() {
    for case in cases().rules {
        let mut body = Vec::new();
        for (index, block) in case.blocks.into_iter().enumerate() {
            let Some(texts) = block else {
                body.push(Block::PageBreak);
                continue;
            };
            let runs = texts
                .into_iter()
                .enumerate()
                .map(|(i, text)| Run {
                    text,
                    bold: i % 2 == 1,
                    italic: false,
                })
                .collect();
            body.push(if index == 0 {
                Block::Heading { level: 2, runs }
            } else {
                Block::Paragraph { runs }
            });
        }
        assert_eq!(count(&body), case.total, "{}", case.name);
    }
}

type Manuscript = BTreeMap<usize, Vec<Block>>;

fn full_count(state: &Manuscript) -> usize {
    state.values().map(|body| count(body)).sum()
}

#[test]
fn recount_accepted_and_confirmed_states_without_snapshot_versions() {
    let mut checkpoints = cases().checkpoints.into_iter();
    let mut check = |name: &str, live: &Manuscript, recorded: &Manuscript| {
        let expected = checkpoints.next().unwrap();
        assert_eq!(expected.name, name);
        assert_eq!(full_count(live), expected.live, "live: {name}");
        assert_eq!(full_count(recorded), expected.recorded, "recorded: {name}");
    };
    let initial: Manuscript = (1..=100)
        .map(|n| (n, vec![paragraph(format!("Chapter {n}"))]))
        .collect();
    let mut accepted = initial.clone();
    check("initial", &accepted, &initial);
    accepted.insert(42, vec![paragraph("Chapter 42 one".into())]);
    check("accepted", &accepted, &initial);
    let confirmed = accepted.clone();
    check("confirmed", &accepted, &confirmed);
    accepted.insert(42, vec![paragraph("Chapter 42 one two".into())]);
    let submitted = accepted.clone();
    accepted.insert(42, vec![paragraph("Chapter 42 one two three".into())]);
    check("later typing survives confirmation", &accepted, &submitted);
    check("caught up", &accepted, &accepted);
    // Titles and ordering are deliberately absent from the recount inputs.
    check("renamed and moved", &accepted, &accepted);
    accepted.insert(101, vec![paragraph("New chapter".into())]);
    check("added", &accepted, &accepted);
    accepted.remove(&101);
    check("removed", &accepted, &accepted);
    let before_merge = accepted.clone();
    let retired = accepted.remove(&43).unwrap();
    accepted.get_mut(&42).unwrap().extend(retired);
    check("merged", &accepted, &accepted);
    check("undo", &before_merge, &before_merge);
    check("redo", &accepted, &accepted);
    check("visit initial", &initial, &initial);
    assert!(checkpoints.next().is_none());
}
