use git2::{FileMode, Oid, Repository, Signature};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tempfile::TempDir;

use crate::local_project::storage::{validate_trial_document, Result};

const SAVED: &str = "refs/wide/saved";
const RETAINED: &str = "refs/wide/revisions";
const OUTLINE: &str = "outline-title";
const BODY: &str = "chapter.json";
const MAX_REVISIONS: usize = 64;
const MAX_BODY_BYTES: usize = 128 * 1024;

#[derive(Deserialize, Serialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    title: String,
    document: String,
}

impl Snapshot {
    fn validate(&self) -> Result<()> {
        if self.title.trim().is_empty()
            || self.title.len() > 256
            || self.title.chars().any(char::is_control)
            || self.document.len() > MAX_BODY_BYTES
        {
            return Err("Use a nonempty outline title and a small generated chapter.".into());
        }
        validate_trial_document(self.document.as_bytes())
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Request {
    Status,
    Record {
        base: String,
        title: String,
        document: String,
    },
    Undo {
        base: String,
    },
    Visit {
        base: String,
        target: String,
    },
    Save {
        base: String,
    },
    Reopen {
        base: String,
    },
}

#[derive(Serialize)]
pub(super) struct State {
    active: String,
    saved: String,
    parent: Option<String>,
    snapshot: Snapshot,
    revisions: Vec<Revision>,
}

#[derive(Serialize)]
struct Revision {
    id: String,
    parent: Option<String>,
    title: String,
}

pub(super) struct Trial {
    directory: TempDir,
    active: Oid,
}

impl Trial {
    pub(super) fn create() -> Result<Self> {
        let directory = tempfile::Builder::new()
            .prefix("wide-git-history-trial-")
            .tempdir_in("/private/tmp")?;
        let repo = Repository::init_bare(directory.path())?;
        let heading = "The lantern swung above the empty road. ".repeat(11);
        let document = json!({"type":"doc", "content":[
            {"type":"heading", "attrs":{"level":2}, "content":[{"type":"text", "text":heading.trim_end()}]},
            {"type":"pageEnd"},
            {"type":"paragraph", "content":[{"type":"text", "marks":[{"type":"italic"}], "text":"After the explicit break."}]}
        ]});
        let snapshot = Snapshot {
            title: "First chapter".into(),
            document: document.to_string(),
        };
        let active = prepare(&repo, None, &snapshot)?;
        retain(&repo, active)?;
        publish(&repo, active)?;
        Ok(Self { directory, active })
    }

    pub(super) fn run(&mut self, request: Request) -> Result<State> {
        let repo = Repository::open_bare(self.directory.path())?;
        let current = self.active;
        let mut active = current;
        match request {
            Request::Status => {}
            Request::Record {
                base,
                title,
                document,
            } => {
                check_base(current, &base)?;
                let snapshot = Snapshot { title, document };
                snapshot.validate()?;
                let previous = read_snapshot(&repo, active)?;
                let old_body: serde_json::Value = serde_json::from_str(&previous.document)?;
                let new_body: serde_json::Value = serde_json::from_str(&snapshot.document)?;
                if previous.title != snapshot.title || old_body != new_body {
                    if repo.references_glob(&format!("{RETAINED}/*"))?.count() >= MAX_REVISIONS {
                        return Err("This disposable trial has reached its revision limit.".into());
                    }
                    active = prepare(&repo, Some(active), &snapshot)?;
                    retain(&repo, active)?;
                }
            }
            Request::Undo { base } => {
                check_base(current, &base)?;
                let commit = repo.find_commit(active)?;
                if commit.parent_count() == 0 {
                    return Err("Already at the first revision.".into());
                }
                active = commit.parent_id(0)?;
            }
            Request::Visit { base, target } => {
                check_base(current, &base)?;
                let target = Oid::from_str(&target)?;
                let retained = repo.refname_to_id(&format!("{RETAINED}/{target}"))?;
                if retained != target {
                    return Err("Only a retained trial revision can be restored.".into());
                }
                active = target;
            }
            Request::Save { base } => {
                check_base(current, &base)?;
                publish(&repo, active)?;
            }
            Request::Reopen { base } => {
                check_base(current, &base)?;
                active = repo.refname_to_id(SAVED)?;
            }
        }
        self.active = active;
        state(&repo, active)
    }
}

fn check_base(active: Oid, base: &str) -> Result<()> {
    if active != Oid::from_str(base)? {
        return Err("The trial revision changed. Read its current state before retrying.".into());
    }
    Ok(())
}

fn prepare(repo: &Repository, parent: Option<Oid>, snapshot: &Snapshot) -> Result<Oid> {
    snapshot.validate()?;
    let mut builder = repo.treebuilder(None)?;
    let title = repo.blob(snapshot.title.as_bytes())?;
    let chapter = repo.blob(snapshot.document.as_bytes())?;
    builder.insert(OUTLINE, title, FileMode::Blob.into())?;
    builder.insert(BODY, chapter, FileMode::Blob.into())?;
    let tree = repo.find_tree(builder.write()?)?;
    let signature = Signature::now("WIDE history trial", "trial@example.invalid")?;
    let parent = parent.map(|id| repo.find_commit(id)).transpose()?;
    let parents: Vec<_> = parent.iter().collect();
    Ok(repo.commit(
        None,
        &signature,
        &signature,
        "Project snapshot",
        &tree,
        &parents,
    )?)
}

fn retain(repo: &Repository, id: Oid) -> Result<()> {
    repo.reference(
        &format!("{RETAINED}/{id}"),
        id,
        false,
        "retain project snapshot",
    )?;
    Ok(())
}

fn publish(repo: &Repository, id: Oid) -> Result<()> {
    repo.reference(SAVED, id, true, "mark project snapshot saved")?;
    Ok(())
}

fn read_file(repo: &Repository, tree: &git2::Tree<'_>, name: &str) -> Result<String> {
    let entry = tree
        .get_name(name)
        .ok_or("The trial snapshot is incomplete.")?;
    let blob = repo.find_blob(entry.id())?;
    Ok(std::str::from_utf8(blob.content())?.to_owned())
}

fn read_snapshot(repo: &Repository, id: Oid) -> Result<Snapshot> {
    let tree = repo.find_commit(id)?.tree()?;
    Ok(Snapshot {
        title: read_file(repo, &tree, OUTLINE)?,
        document: read_file(repo, &tree, BODY)?,
    })
}

fn revision(repo: &Repository, id: Oid) -> Result<Revision> {
    let commit = repo.find_commit(id)?;
    let parent = commit.parent_ids().next().map(|id| id.to_string());
    let title = read_file(repo, &commit.tree()?, OUTLINE)?;
    Ok(Revision {
        id: id.to_string(),
        parent,
        title,
    })
}

fn state(repo: &Repository, active: Oid) -> Result<State> {
    let saved = repo.refname_to_id(SAVED)?.to_string();
    let snapshot = read_snapshot(repo, active)?;
    let parent = revision(repo, active)?.parent;
    let mut revisions = Vec::new();
    for reference in repo.references_glob(&format!("{RETAINED}/*"))? {
        let id = reference?
            .target()
            .ok_or("Expected a direct trial revision ref.")?;
        revisions.push(revision(repo, id)?);
    }
    revisions.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(State {
        active: active.to_string(),
        saved,
        parent,
        snapshot,
        revisions,
    })
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, process::Command};

    use super::*;

    fn changed(title: &str, text: &str) -> Snapshot {
        let doc = json!({"type":"doc", "content":[{"type":"paragraph", "content":[{"type":"text", "text":text}]}]});
        Snapshot {
            title: title.into(),
            document: doc.to_string(),
        }
    }

    fn record(trial: &mut Trial, base: &str, snapshot: Snapshot) -> Result<State> {
        trial.run(Request::Record {
            base: base.into(),
            title: snapshot.title,
            document: snapshot.document,
        })
    }

    #[test]
    fn restores_text_and_outline_as_one_snapshot_without_pruning_forks() {
        let mut trial = Trial::create().unwrap();
        let a = trial.run(Request::Status).unwrap();
        let b = record(&mut trial, &a.active, changed("Outline B", "B text")).unwrap();
        assert!(record(&mut trial, &a.active, changed("Stale", "Stale text")).is_err());
        let undone = trial
            .run(Request::Undo {
                base: b.active.clone(),
            })
            .unwrap();
        assert_eq!(undone.snapshot, a.snapshot);
        let c = record(&mut trial, &a.active, changed("Outline C", "C text")).unwrap();
        let selected = trial
            .run(Request::Visit {
                base: c.active.clone(),
                target: b.active.clone(),
            })
            .unwrap();
        assert_eq!(selected.snapshot, b.snapshot);
        let saved = trial
            .run(Request::Save {
                base: b.active.clone(),
            })
            .unwrap();
        assert_eq!(saved.saved, b.active);
        let alt = trial
            .run(Request::Visit {
                base: b.active.clone(),
                target: c.active.clone(),
            })
            .unwrap();
        assert_eq!(alt.snapshot, c.snapshot);
        let reopened = trial
            .run(Request::Reopen {
                base: c.active.clone(),
            })
            .unwrap();
        assert_eq!(reopened.snapshot, b.snapshot);
        assert_eq!(reopened.revisions.len(), 3);
        assert_eq!(reopened.parent, Some(a.active));
    }

    #[test]
    fn rejects_invalid_and_skips_unchanged_snapshots() {
        let mut trial = Trial::create().unwrap();
        let a = trial.run(Request::Status).unwrap();
        let invalid = Snapshot {
            title: "Broken".into(),
            document: "{bad".into(),
        };
        assert!(record(&mut trial, &a.active, invalid).is_err());
        let same = record(&mut trial, &a.active, a.snapshot).unwrap();
        assert_eq!(same.active, a.active);
        assert_eq!(same.revisions.len(), 1);
    }

    #[test]
    #[ignore = "invoked in a separate process by the interruption test"]
    fn history_interruption_writer() {
        let path = PathBuf::from(std::env::var_os("WIDE_HISTORY_TEST_REPO").unwrap());
        let repo = Repository::open_bare(path).unwrap();
        let parent = repo.refname_to_id(SAVED).unwrap();
        let id = prepare(
            &repo,
            Some(parent),
            &changed("Worker snapshot", "Worker text"),
        )
        .unwrap();
        let phase = std::env::var("WIDE_HISTORY_TEST_PHASE").unwrap();
        if phase != "prepared" {
            retain(&repo, id).unwrap();
        }
        if phase == "saved" {
            publish(&repo, id).unwrap();
        }
        std::process::exit(73);
    }

    #[test]
    fn reopening_after_process_exit_respects_retention_and_saved_publication() {
        for (phase, expected_refs, saved) in [
            ("prepared", 1, false),
            ("retained", 2, false),
            ("saved", 2, true),
        ] {
            let trial = Trial::create().unwrap();
            let path = trial.directory.path();
            let status = Command::new(std::env::current_exe().unwrap())
                .args([
                    "history_interruption_writer",
                    "--ignored",
                    "--test-threads=1",
                ])
                .env("WIDE_HISTORY_TEST_REPO", path)
                .env("WIDE_HISTORY_TEST_PHASE", phase)
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(73));
            let repo = Repository::open_bare(path).unwrap();
            let revision = repo.refname_to_id(SAVED).unwrap();
            let reopened = state(&repo, revision).unwrap();
            assert_eq!(reopened.revisions.len(), expected_refs);
            assert_eq!(reopened.snapshot.title == "Worker snapshot", saved);
            if !saved && expected_refs == 2 {
                let alt = reopened
                    .revisions
                    .iter()
                    .find(|r| r.title == "Worker snapshot")
                    .unwrap();
                let captured = read_snapshot(&repo, Oid::from_str(&alt.id).unwrap()).unwrap();
                assert_eq!(captured, changed("Worker snapshot", "Worker text"));
            }
        }
    }
}
