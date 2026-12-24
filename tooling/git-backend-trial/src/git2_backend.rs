use std::path::Path;

use git2::{
    Commit, ErrorClass, ErrorCode, FileMode, Oid, Repository, RepositoryInitOptions, Signature,
    Tree,
};

use crate::{Result, Snapshot};

const MAIN: &str = "refs/heads/main";
const MANIFEST: &str = "project.json";
const CHAPTERS: &str = "chapters";
const FIVE: &str = "chapter-five.json";
const SIX: &str = "chapter-six.json";

pub struct Adapter;

impl crate::Backend for Adapter {
    fn init(root: &Path) -> Result<()> {
        let mut options = RepositoryInitOptions::new();
        options.no_reinit(true).external_template(false);
        options.initial_head(MAIN)?;
        Repository::init_opts(root, &options)?;
        Ok(())
    }

    fn head(root: &Path) -> Result<Option<String>> {
        let repo = Repository::open(root)?;
        let tip = main_target(&repo)?;
        Ok(tip.map(|oid| oid.to_string()))
    }

    fn prepare(root: &Path, snapshot: &Snapshot, base: Option<&str>) -> Result<String> {
        let repo = Repository::open(root)?;
        let parent = base.map(|id| find_commit(&repo, id)).transpose()?;
        let parent = parent.as_ref();
        let tree = write_snapshot_tree(&repo, snapshot)?;
        let signature = trial_signature()?;
        let commit = repo.commit(
            None,
            &signature,
            &signature,
            "Save project snapshot",
            &tree,
            parent.as_slice(),
        )?;
        Ok(commit.to_string())
    }

    fn publish(root: &Path, expected: Option<&str>, next: &str) -> Result<()> {
        let repo = Repository::open(root)?;
        let expected = expected.map(|id| parse_oid(&repo, id)).transpose()?;
        let next = find_commit(&repo, next)?.id();
        let signature = trial_signature()?;

        let mut transaction = repo.transaction()?;
        transaction.lock_ref(MAIN)?;
        // Lock by name so the same check covers a missing branch and an existing tip.
        let actual = main_target(&repo)?;
        if actual != expected {
            let message = format!("{MAIN} changed: expected {expected:?}, found {actual:?}");
            return Err(
                git2::Error::new(ErrorCode::Modified, ErrorClass::Reference, message).into(),
            );
        }

        transaction.set_target(MAIN, next, Some(&signature), "Publish project snapshot")?;
        transaction.commit()?;
        Ok(())
    }

    fn read(root: &Path, commit: &str) -> Result<Snapshot> {
        let repo = Repository::open(root)?;
        let commit = find_commit(&repo, commit)?;
        let tree = commit.tree()?;
        let chapters_entry = tree.get_path(Path::new(CHAPTERS))?;
        let chapters = repo.find_tree(chapters_entry.id())?;
        Ok(Snapshot {
            manifest: read_blob(&repo, &tree, MANIFEST)?,
            five: read_blob(&repo, &chapters, FIVE)?,
            six: read_blob(&repo, &chapters, SIX)?,
        })
    }
}

pub(crate) fn only_parent(root: &Path, id: &str) -> Result<String> {
    let repo = Repository::open(root)?;
    let commit = find_commit(&repo, id)?;
    if commit.parent_count() != 1 {
        return Err("expected one parent commit".into());
    }
    Ok(commit.parent_id(0)?.to_string())
}

fn main_target(repo: &Repository) -> Result<Option<Oid>> {
    match repo.find_reference(MAIN) {
        Ok(reference) => {
            let target = reference
                .target()
                .ok_or("refs/heads/main is not a direct ref")?;
            Ok(Some(target))
        }
        Err(error) if error.code() == ErrorCode::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn parse_oid(repo: &Repository, id: &str) -> Result<Oid> {
    let oid = Oid::from_str_ext(id, repo.object_format())?;
    if id.len() != oid.as_bytes().len() * 2 {
        return Err("expected a full Git object ID".into());
    }
    Ok(oid)
}

pub(crate) fn find_commit<'repo>(repo: &'repo Repository, id: &str) -> Result<Commit<'repo>> {
    let oid = parse_oid(repo, id)?;
    Ok(repo.find_commit(oid)?)
}

fn trial_signature() -> Result<Signature<'static>> {
    Ok(Signature::now(
        "Writer's IDE Git Trial",
        "git-trial@example.invalid",
    )?)
}

fn write_snapshot_tree<'repo>(repo: &'repo Repository, snapshot: &Snapshot) -> Result<Tree<'repo>> {
    let manifest = repo.blob(&snapshot.manifest)?;
    let five = repo.blob(&snapshot.five)?;
    let six = repo.blob(&snapshot.six)?;

    let mut chapters = repo.treebuilder(None)?;
    chapters.insert(FIVE, five, FileMode::Blob.into())?;
    chapters.insert(SIX, six, FileMode::Blob.into())?;
    let chapters_id = chapters.write()?;

    let mut root = repo.treebuilder(None)?;
    root.insert(MANIFEST, manifest, FileMode::Blob.into())?;
    root.insert(CHAPTERS, chapters_id, FileMode::Tree.into())?;
    let root_id = root.write()?;
    Ok(repo.find_tree(root_id)?)
}

fn read_blob(repo: &Repository, tree: &Tree<'_>, name: &str) -> Result<Vec<u8>> {
    let entry = tree.get_path(Path::new(name))?;
    let blob = repo.find_blob(entry.id())?;
    Ok(blob.content().to_vec())
}
