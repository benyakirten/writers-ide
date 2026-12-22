use std::path::Path;

use gix::hash::ObjectId;
use gix::objs::tree::{Entry, EntryKind};
use gix::refs::Target;
use gix::refs::transaction::{PreviousValue, RefEdit};

use crate::{Backend, Result, Snapshot};

const MAIN_REF: &str = "refs/heads/main";
const MANIFEST: &str = "project.json";
const CHAPTERS: &str = "chapters";
const FIVE: &str = "chapter-five.json";
const SIX: &str = "chapter-six.json";

pub struct Adapter;

impl Backend for Adapter {
    fn init(root: &Path) -> Result<()> {
        let options = gix::open::Options::isolated().config_overrides(["init.defaultBranch=main"]);
        gix::ThreadSafeRepository::init_opts(
            root,
            gix::create::Kind::WithWorktree,
            gix::create::Options::default(),
            options,
        )?;
        Ok(())
    }

    fn head(root: &Path) -> Result<Option<String>> {
        let repo = open(root)?;
        let reference = repo.try_find_reference(MAIN_REF)?;
        let Some(reference) = reference.filter(|reference| reference.name().as_bstr() == MAIN_REF)
        else {
            return Ok(None);
        };
        let id = reference
            .try_id()
            .ok_or_else(|| format!("{MAIN_REF} is symbolic; expected a direct branch ref"))?;
        Ok(Some(id.to_string()))
    }

    fn prepare(root: &Path, snapshot: &Snapshot, base: Option<&str>) -> Result<String> {
        let repo = open(root)?;
        let parent = base.map(parse_id).transpose()?;
        if let Some(id) = parent {
            repo.find_commit(id)?;
        }

        let manifest = repo.write_blob(&snapshot.manifest)?.detach();
        let five = repo.write_blob(&snapshot.five)?.detach();
        let six = repo.write_blob(&snapshot.six)?.detach();
        let chapters = write_tree(
            &repo,
            vec![
                tree_entry(FIVE, EntryKind::Blob, five),
                tree_entry(SIX, EntryKind::Blob, six),
            ],
        )?;
        let tree = write_tree(
            &repo,
            vec![
                tree_entry(CHAPTERS, EntryKind::Tree, chapters),
                tree_entry(MANIFEST, EntryKind::Blob, manifest),
            ],
        )?;
        let identity = gix::actor::Signature {
            name: "Writer's IDE Git Trial".into(),
            email: "git-trial@example.invalid".into(),
            time: gix::date::Time::now_utc(),
        };
        let commit = gix::objs::Commit {
            tree,
            parents: parent.into_iter().collect(),
            author: identity.clone(),
            committer: identity,
            encoding: None,
            message: "Save project snapshot\n".into(),
            extra_headers: Vec::new(),
        };
        // Repository::commit_as also updates a ref. Prepare must write only objects.
        let id = repo.write_object(&commit)?;
        Ok(id.to_string())
    }

    fn publish(root: &Path, expected: Option<&str>, next: &str) -> Result<()> {
        let repo = open(root)?;
        let expected_id = expected.map(parse_id).transpose()?;
        let next_id = parse_id(next)?;
        let next_commit = repo.find_commit(next_id)?;
        let committer = next_commit.committer()?;
        let constraint = match expected_id {
            Some(id) => PreviousValue::MustExistAndMatch(Target::Object(id)),
            None => PreviousValue::MustNotExist,
        };
        let edit = RefEdit::update(
            MAIN_REF.try_into()?,
            next_id,
            constraint,
            "save project snapshot",
        );
        let edits = repo.edit_references_as([edit], Some(committer))?;

        // gix accepts MustNotExist when the ref already equals next_id. That is a no-op.
        // The returned edit records the previous value observed under the ref lock.
        if expected_id.is_none()
            && edits
                .iter()
                .any(|edit| edit.change.previous_value().is_some())
        {
            return Err(format!("{MAIN_REF} already exists; expected an unborn branch").into());
        }
        Ok(())
    }

    fn read(root: &Path, commit: &str) -> Result<Snapshot> {
        let repo = open(root)?;
        let id = parse_id(commit)?;
        let commit = repo.find_commit(id)?;
        let tree = commit.tree()?;
        let manifest = read_blob(&tree, &[MANIFEST])?;
        let five = read_blob(&tree, &[CHAPTERS, FIVE])?;
        let six = read_blob(&tree, &[CHAPTERS, SIX])?;
        Ok(Snapshot {
            manifest,
            five,
            six,
        })
    }
}

fn open(root: &Path) -> Result<gix::Repository> {
    let repo = gix::open_opts(root, gix::open::Options::isolated())?;
    Ok(repo)
}

fn parse_id(id: &str) -> Result<ObjectId> {
    let id = ObjectId::from_hex(id.as_bytes())?;
    Ok(id)
}

fn tree_entry(name: &str, kind: EntryKind, oid: ObjectId) -> Entry {
    Entry {
        mode: kind.into(),
        filename: name.into(),
        oid,
    }
}

fn write_tree(repo: &gix::Repository, mut entries: Vec<Entry>) -> Result<ObjectId> {
    entries.sort_unstable();
    let tree = gix::objs::Tree { entries };
    let id = repo.write_object(&tree)?;
    Ok(id.detach())
}

fn read_blob(tree: &gix::Tree<'_>, path: &[&str]) -> Result<Vec<u8>> {
    let entry = tree
        .lookup_entry(path.iter().copied())?
        .ok_or_else(|| format!("snapshot is missing {}", path.join("/")))?;
    if !entry.mode().is_blob() {
        return Err(format!("{} is not a regular file in the snapshot", path.join("/")).into());
    }
    let object = entry.object()?;
    let mut blob = object.try_into_blob()?;
    Ok(blob.take_data())
}
