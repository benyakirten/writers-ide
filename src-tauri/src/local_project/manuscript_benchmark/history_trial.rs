use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use git2::{FileMode, Oid, Repository, Signature};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tempfile::TempDir;

use crate::local_project::storage::{validate_trial_document, Result};

const SAVED: &str = "refs/wide/saved";
const RETAINED: &str = "refs/wide/revisions";
const OUTLINE: &str = "outline-title";
const BODIES: [&str; 2] = ["chapter-1.json", "chapter-2.json"];
const RUN_PREFIX: &str = "wide-git-history-restart-";
const RUN_ENV: &str = "WIDE_HISTORY_RESTART_TOKEN";
const RUN_MARKER: &str = "generated-history-trial";
const RUN_MARKER_BYTES: &[u8] = b"Writer's IDE generated history restart trial v1\n";
const MAX_REVISIONS: usize = 64;
const MAX_BODY_BYTES: usize = 128 * 1024;

#[derive(Deserialize, Serialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    title: String,
    documents: [String; 2],
}

impl Snapshot {
    fn validate(&self) -> Result<()> {
        if self.title.trim().is_empty()
            || self.title.len() > 256
            || self.title.chars().any(char::is_control)
            || self
                .documents
                .iter()
                .any(|body| body.len() > MAX_BODY_BYTES)
        {
            return Err("Use a nonempty outline title and two small generated chapters.".into());
        }
        for body in &self.documents {
            validate_trial_document(body.as_bytes())?;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Request {
    Status,
    Record {
        base: String,
        title: String,
        documents: [String; 2],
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
    #[serde(rename = "processId")]
    process_id: u32,
}

#[derive(Serialize)]
struct Revision {
    id: String,
    parent: Option<String>,
    title: String,
}

pub(super) struct Trial {
    repository: PathBuf,
    _directory: Option<TempDir>,
    active: Oid,
}

impl Trial {
    pub(super) fn create() -> Result<Self> {
        let directory = tempfile::Builder::new()
            .prefix("wide-git-history-trial-")
            .tempdir_in("/private/tmp")?;
        let repository = directory.path().to_owned();
        let active = seed(&repository)?;
        Ok(Self {
            repository,
            _directory: Some(directory),
            active,
        })
    }

    pub(super) fn restart_run(create: bool) -> Result<Self> {
        let token = std::env::var(RUN_ENV)?;
        Self::open_restart(&token, create)
    }

    fn open_restart(token: &str, create: bool) -> Result<Self> {
        let suffix = token
            .strip_prefix(RUN_PREFIX)
            .ok_or("Invalid generated history run token.")?;
        if suffix.len() != 6 || !suffix.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return Err("Invalid generated history run token.".into());
        }
        let root = Path::new("/private/tmp").join(token);
        let info = fs::symlink_metadata(&root)?;
        if !info.is_dir()
            || info.permissions().mode() & 0o777 != 0o700
            || root.canonicalize()? != root
        {
            return Err("Expected a real, private generated history directory.".into());
        }
        let marker = root.join(RUN_MARKER);
        let repository = root.join("history.git");
        let active = if create {
            if fs::read_dir(&root)?.next().is_some() {
                return Err("The generated run directory must be empty before seeding.".into());
            }
            let active = seed(&repository)?;
            fs::write(marker, RUN_MARKER_BYTES)?;
            active
        } else {
            let marker_info = fs::symlink_metadata(&marker)?;
            if !marker_info.is_file()
                || marker_info.len() != RUN_MARKER_BYTES.len() as u64
                || fs::read(marker)? != RUN_MARKER_BYTES
                || repository.canonicalize()? != repository
            {
                return Err("Refusing to reopen an unmarked generated history repository.".into());
            }
            let repo = Repository::open_bare(&repository)?;
            let saved = repo.refname_to_id(SAVED)?;
            if repo.refname_to_id(&format!("{RETAINED}/{saved}"))? != saved {
                return Err("The saved trial revision is not retained.".into());
            }
            saved
        };
        Ok(Self {
            repository,
            _directory: None,
            active,
        })
    }

    pub(super) fn run(&mut self, request: Request) -> Result<State> {
        let repo = Repository::open_bare(&self.repository)?;
        let current = self.active;
        let mut active = current;
        match request {
            Request::Status => {}
            Request::Record {
                base,
                title,
                documents,
            } => {
                check_base(current, &base)?;
                let snapshot = Snapshot { title, documents };
                snapshot.validate()?;
                let previous = read_snapshot(&repo, active)?;
                if !same_snapshot(&previous, &snapshot)? {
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

fn seed(path: &Path) -> Result<Oid> {
    let repo = Repository::init_bare(path)?;
    let documents = [
        ("The lantern swung above the empty road. ", "After the explicit break."),
        ("The lantern swung above the empty quay. ", "Chapter two after the explicit break."),
    ].map(|(phrase, tail)| {
        let heading = phrase.repeat(11);
        json!({"type":"doc", "content":[
            {"type":"heading", "attrs":{"level":2}, "content":[{"type":"text", "text":heading.trim_end()}]},
            {"type":"pageEnd"},
            {"type":"paragraph", "content":[{"type":"text", "marks":[{"type":"italic"}], "text":tail}]}
        ]}).to_string()
    });
    let snapshot = Snapshot {
        title: "First chapter".into(),
        documents,
    };
    let active = prepare(&repo, None, &snapshot)?;
    retain(&repo, active)?;
    publish(&repo, active)?;
    Ok(active)
}

fn same_snapshot(left: &Snapshot, right: &Snapshot) -> Result<bool> {
    if left.title != right.title {
        return Ok(false);
    }
    for (left, right) in left.documents.iter().zip(&right.documents) {
        let before: serde_json::Value = serde_json::from_str(left)?;
        let after: serde_json::Value = serde_json::from_str(right)?;
        if before != after {
            return Ok(false);
        }
    }
    Ok(true)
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
    builder.insert(OUTLINE, title, FileMode::Blob.into())?;
    for (name, body) in BODIES.into_iter().zip(&snapshot.documents) {
        let chapter = repo.blob(body.as_bytes())?;
        builder.insert(name, chapter, FileMode::Blob.into())?;
    }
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
        documents: [
            read_file(repo, &tree, BODIES[0])?,
            read_file(repo, &tree, BODIES[1])?,
        ],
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
        process_id: std::process::id(),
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
            documents: [doc.to_string(), doc.to_string()],
        }
    }

    fn record(trial: &mut Trial, base: &str, snapshot: Snapshot) -> Result<State> {
        trial.run(Request::Record {
            base: base.into(),
            title: snapshot.title,
            documents: snapshot.documents,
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
    fn restart_requires_a_private_runner_directory_and_preserves_it_across_sessions() {
        assert!(Trial::open_restart("../real-project", false).is_err());
        let directory = tempfile::Builder::new()
            .prefix(RUN_PREFIX)
            .tempdir_in("/private/tmp")
            .unwrap();
        let token = directory.path().file_name().unwrap().to_str().unwrap();
        fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(Trial::open_restart(token, true).is_err());
        fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();
        assert!(Trial::open_restart(token, false).is_err());
        let mut writer = Trial::open_restart(token, true).unwrap();
        let a = writer.run(Request::Status).unwrap();
        let b = record(&mut writer, &a.active, changed("Outline B", "B text")).unwrap();
        let saved = writer
            .run(Request::Save {
                base: b.active.clone(),
            })
            .unwrap();
        assert_eq!(saved.saved, b.active);
        drop(writer);
        assert!(Trial::open_restart(token, true).is_err());
        let mut reader = Trial::open_restart(token, false).unwrap();
        let reopened = reader.run(Request::Status).unwrap();
        assert_eq!(reopened.active, b.active);
        assert_eq!(reopened.snapshot.documents, b.snapshot.documents);
        drop(reader);
        assert!(directory.path().join("history.git").exists());
    }

    #[test]
    fn rejects_invalid_and_skips_unchanged_snapshots() {
        let mut trial = Trial::create().unwrap();
        let a = trial.run(Request::Status).unwrap();
        let invalid = Snapshot {
            title: "Broken".into(),
            documents: [a.snapshot.documents[0].clone(), "{bad".into()],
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
            let path = &trial.repository;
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
