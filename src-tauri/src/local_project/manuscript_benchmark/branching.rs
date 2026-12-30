use std::time::Instant;

use git2::{FileMode, Oid, Repository, Signature, Tree};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;

use super::{generate_body, generate_body_with_break, CHAPTERS};
use crate::local_project::storage::Result;

const SAVED: &str = "refs/wide/saved";
const B: &str = "refs/wide/undo/b";
const C: &str = "refs/wide/undo/c";
const CHAPTER: &str = "chapter-1.json";
const CATALOG: &str = "project.json";

pub(super) struct History {
    repo: Option<Repository>,
    _directory: TempDir,
    active: Oid,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Operation {
    Open,
    EditB,
    Undo,
    EditC,
    VisitB,
    Save,
    Reopen,
    VisitC,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Revision {
    commit: String,
    document: Option<String>,
    catalog: Option<String>,
    native_ms: f64,
}

impl History {
    pub(super) fn create() -> Result<Self> {
        let directory = tempfile::Builder::new()
            .prefix("wide-branching-benchmark-")
            .tempdir_in("/private/tmp")?;
        let repo = Repository::init_bare(directory.path())?;
        let mut files = repo.treebuilder(None)?;
        let chapters: Vec<_> = (1..=CHAPTERS).map(|n| format!("Chapter {n}")).collect();
        let catalog = serde_json::to_vec(&chapters)?;
        files.insert(CATALOG, repo.blob(&catalog)?, FileMode::Blob.into())?;
        for (index, title) in chapters.iter().enumerate() {
            let path = format!("chapter-{}.json", index + 1);
            // The measured chapter's explicit break must be in the initial pagination target.
            let body = if index == 0 {
                generate_body_with_break(title, 1)
            } else {
                generate_body(title)
            };
            let body = body.to_string();
            files.insert(path, repo.blob(body.as_bytes())?, FileMode::Blob.into())?;
        }
        let tree = repo.find_tree(files.write()?)?;
        let sig = signature()?;
        let active = repo.commit(Some(SAVED), &sig, &sig, "A", &tree, &[])?;
        drop(tree);
        drop(files);
        let repo = Some(repo);
        Ok(Self {
            repo,
            _directory: directory,
            active,
        })
    }

    pub(super) fn run(&mut self, operation: Operation) -> Result<Revision> {
        let started = Instant::now();
        if matches!(operation, Operation::Reopen) {
            drop(self.repo.take());
            self.repo = Some(Repository::open_bare(self._directory.path())?);
        }
        let repo = self
            .repo
            .as_ref()
            .ok_or("The history repository is closed.")?;
        let mut catalog = None;
        let mut document = None;
        let next = match operation {
            Operation::Open | Operation::Reopen => {
                let saved = repo.refname_to_id(SAVED)?;
                let tree = repo.find_commit(saved)?.tree()?;
                catalog = Some(read(repo, &tree, CATALOG)?);
                document = Some(read(repo, &tree, CHAPTER)?);
                saved
            }
            Operation::EditB => commit_edit(repo, self.active, B, "B")?,
            Operation::EditC => commit_edit(repo, self.active, C, "C")?,
            Operation::Undo => repo.find_commit(self.active)?.parent_id(0)?,
            Operation::VisitB => repo.refname_to_id(B)?,
            Operation::VisitC => repo.refname_to_id(C)?,
            Operation::Save => {
                repo.reference(SAVED, self.active, true, "mark generated revision saved")?;
                self.active
            }
        };
        if document.is_none() && !matches!(operation, Operation::Save) {
            let tree = repo.find_commit(next)?.tree()?;
            document = Some(read(repo, &tree, CHAPTER)?);
        }
        self.active = next;
        let native_ms = started.elapsed().as_secs_f64() * 1_000.0;
        Ok(Revision {
            commit: next.to_string(),
            document,
            catalog,
            native_ms,
        })
    }
}

fn signature() -> Result<Signature<'static>> {
    Ok(Signature::now(
        "WIDE benchmark",
        "benchmark@example.invalid",
    )?)
}

fn commit_edit(repo: &Repository, base: Oid, reference: &str, label: &str) -> Result<Oid> {
    let parent = repo.find_commit(base)?;
    let tree = parent.tree()?;
    let document = read(repo, &tree, CHAPTER)?;
    let mut body: serde_json::Value = serde_json::from_str(&document)?;
    body["content"][0]["content"][0]["text"] = format!("Chapter 1 {label}").into();
    let bytes = serde_json::to_vec(&body)?;
    let blob = repo.blob(&bytes)?;
    let mut builder = repo.treebuilder(Some(&tree))?;
    builder.insert(CHAPTER, blob, FileMode::Blob.into())?;
    let next = repo.find_tree(builder.write()?)?;
    let sig = signature()?;
    let id = repo.commit(None, &sig, &sig, label, &next, &[&parent])?;
    repo.reference(reference, id, false, "retain generated branch")?;
    Ok(id)
}

fn read(repo: &Repository, tree: &Tree, name: &str) -> Result<String> {
    let entry = tree.get_name(name).ok_or("Missing generated file.")?;
    let blob = repo.find_blob(entry.id())?;
    Ok(std::str::from_utf8(blob.content())?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{History, Operation::*};

    #[test]
    fn reopens_b_and_retains_both_descendants_of_a() {
        let mut fixture = History::create().unwrap();
        let directory = fixture._directory.path().to_owned();
        let a = fixture.run(Open).unwrap();
        let b = fixture.run(EditB).unwrap();
        assert_eq!(fixture.run(Undo).unwrap().commit, a.commit);
        let c = fixture.run(EditC).unwrap();
        assert_ne!(c.commit, b.commit);
        assert_eq!(fixture.run(VisitB).unwrap().commit, b.commit);
        assert!(fixture.run(Save).unwrap().document.is_none());
        let reopened = fixture.run(Reopen).unwrap();
        assert_eq!(reopened.commit, b.commit);
        assert_eq!(reopened.catalog, a.catalog);
        assert_eq!(reopened.document, b.document);
        assert_eq!(fixture.run(VisitC).unwrap().document, c.document);
        let original = fixture.run(Undo).unwrap();
        assert_eq!(original.commit, a.commit);
        assert_eq!(original.document, a.document);
        assert_eq!(fixture.run(VisitB).unwrap().document, b.document);
        assert_eq!(fixture.run(Reopen).unwrap().commit, b.commit);
        drop(fixture);
        assert!(!directory.exists());
    }
}
