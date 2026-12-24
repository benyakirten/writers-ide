use std::io;
use std::path::Path;
use std::sync::Arc;

use grit_lib::command_runner::{CommandRunner, CommandSpec, RunningCommand};
use grit_lib::config::environment::RepositoryOptions;
use grit_lib::ident::Signature;
use grit_lib::index::{MODE_REGULAR, MODE_TREE};
use grit_lib::objects::{NewCommit, ObjectId, ObjectKind, Objects, TreeEntry};
use grit_lib::refs::store::{
    Expected, RawRef, RefName, RefNameRef, RefTransaction, RefUpdate, RefUpdateFlags,
};
use grit_lib::repo::{InitOptions, Repository};

use crate::{Backend, Result, Snapshot};

const MAIN: &str = "refs/heads/main";

pub struct Adapter;

impl Backend for Adapter {
    fn init(root: &Path) -> Result<()> {
        let options = InitOptions::new()
            .with_initial_branch("main")
            .with_repository_options(repository_options());
        Repository::init(root, &options)?;
        Ok(())
    }

    fn head(root: &Path) -> Result<Option<String>> {
        let repo = open(root)?;
        let tip = repo.ref_store().read_raw(RefNameRef::from_trusted(MAIN))?;
        match tip {
            None => Ok(None),
            Some(RawRef::Direct(oid)) => Ok(Some(oid.to_string())),
            Some(RawRef::Symbolic(_)) => Err(format!("{MAIN} must be a direct ref").into()),
        }
    }

    fn prepare(root: &Path, snapshot: &Snapshot, base: Option<&str>) -> Result<String> {
        let repo = open(root)?;
        let objects = repo.objects();
        let parent = base.map(ObjectId::from_hex).transpose()?;
        let five = write_blob(&objects, b"chapter-five.json", &snapshot.five)?;
        let six = write_blob(&objects, b"chapter-six.json", &snapshot.six)?;
        let chapters = objects.write_tree([five, six])?;
        let chapters = TreeEntry {
            mode: MODE_TREE,
            name: b"chapters".to_vec(),
            oid: chapters,
        };
        let manifest = write_blob(&objects, b"project.json", &snapshot.manifest)?;
        let tree = objects.write_tree([chapters, manifest])?;

        // Keep fixture commits independent of user configuration and wall-clock time.
        let signature: Signature = "Writer's IDE Trial <trial@example.invalid> 0 +0000".parse()?;
        let commit = NewCommit::new(
            tree,
            signature.clone(),
            signature,
            "Save project snapshot\n",
        )
        .with_parents(parent);
        let oid = objects.write_commit(&commit)?;
        Ok(oid.to_string())
    }

    fn publish(root: &Path, expected: Option<&str>, next: &str) -> Result<()> {
        let repo = open(root)?;
        let next = ObjectId::from_hex(next)?;
        let expected = match expected {
            Some(oid) => Expected::Oid(ObjectId::from_hex(oid)?),
            None => Expected::Missing,
        };
        let update = RefUpdate {
            name: RefName::from_trusted(MAIN),
            new_value: Some(RawRef::Direct(next)),
            expected,
            reflog: None,
            flags: RefUpdateFlags {
                no_deref: true,
                ..RefUpdateFlags::default()
            },
        };
        let transaction = RefTransaction::new().update(update)?;
        let prepared = repo.ref_store().prepare(transaction)?;
        prepared.commit()?;
        Ok(())
    }

    fn read(root: &Path, commit: &str) -> Result<Snapshot> {
        let repo = open(root)?;
        let commit = ObjectId::from_hex(commit)?;
        let tree = repo.objects().commit_tree(&commit)?;
        let manifest = read_blob(&repo, &tree, "project.json")?;
        let five = read_blob(&repo, &tree, "chapters/chapter-five.json")?;
        let six = read_blob(&repo, &tree, "chapters/chapter-six.json")?;
        Ok(Snapshot {
            manifest,
            five,
            six,
        })
    }
}

fn open(root: &Path) -> Result<Repository> {
    let options = repository_options().with_work_tree(root);
    Ok(Repository::open(&root.join(".git"), &options)?)
}

fn repository_options() -> RepositoryOptions {
    RepositoryOptions::empty().with_command_runner(Arc::new(NoSubprocesses))
}

struct NoSubprocesses;

impl CommandRunner for NoSubprocesses {
    fn spawn(&self, _: &CommandSpec) -> io::Result<RunningCommand> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the Git backend trial does not run subprocesses",
        ))
    }
}

fn write_blob(objects: &Objects<'_>, name: &[u8], data: &[u8]) -> Result<TreeEntry> {
    let oid = objects.write(ObjectKind::Blob, data)?;
    Ok(TreeEntry {
        mode: MODE_REGULAR,
        name: name.to_vec(),
        oid,
    })
}

fn read_blob(repo: &Repository, tree: &ObjectId, path: &str) -> Result<Vec<u8>> {
    let entry = repo.odb().tree_entry_at_path(tree, path.as_bytes())?;
    let entry = entry.ok_or_else(|| format!("snapshot is missing {path}"))?;
    if entry.mode != MODE_REGULAR {
        return Err(format!("snapshot entry {path} is not a regular file").into());
    }
    let object = repo.objects().read(&entry.oid)?;
    if object.kind != ObjectKind::Blob {
        return Err(format!("snapshot entry {path} does not point to a blob").into());
    }
    Ok(object.data)
}
