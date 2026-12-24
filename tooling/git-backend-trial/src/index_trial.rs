use std::{fs, io, path::Path, process::ExitCode};

use git2::{Index, Repository};

use gix::lock::{self, acquire::Fail};

use crate::{Backend, FIVE, MANIFEST, Result, SIX, Snapshot, git2_backend, write_visible};

use git2_backend::Adapter;

// The low 12 bits encode the path length. All other flags must be unset in this trial.
const PATH_LENGTH_MASK: u16 = 0x0fff;

pub(crate) fn publish(root: &Path, expected: &str, next: &str) -> Result<ExitCode> {
    let repo = Repository::open(root)?;
    let old_commit = git2_backend::find_commit(&repo, expected)?;
    let next_commit = git2_backend::find_commit(&repo, next)?;
    if next_commit.parent_count() != 1 || next_commit.parent_id(0)? != old_commit.id() {
        return Err("expected a prepared child of the saved commit".into());
    }
    let mut old_index = Index::new()?;
    old_index.read_tree(&old_commit.tree()?)?;
    let previous = Adapter::read(root, expected)?;
    let snapshot = Adapter::read(root, next)?;

    // libgit2 writes an index snapshot to a file; use a private one to encode it.
    let scratch = tempfile::tempdir()?;
    let scratch_path = scratch.path().join("index");
    let mut next_index = Index::open_ext(&scratch_path, repo.object_format())?;
    next_index.read_tree(&next_commit.tree()?)?;
    next_index.write()?;
    let mut next_bytes = fs::File::open(scratch_path)?;
    let index_path = repo.path().join("index");

    // Check the actual index only after taking the same lock that `git add` uses.
    // A private sample uses Git's default shared-repository setting (process umask).
    let mut staged = lock::File::acquire_to_update_resource(
        &index_path,
        Fail::Immediately,
        None,
        Default::default(),
    )?;
    if !fs::symlink_metadata(&index_path)?.is_file() {
        return Err("expected a regular index in the generated sample".into());
    }
    let current = Index::open_ext(&index_path, repo.object_format())?;
    if !matches_tree(&current, &old_index) {
        return Err("The index differs from the saved tree. Nothing was published.".into());
    }
    require_visible(root, &previous)?;
    io::copy(&mut next_bytes, &mut staged)?;
    Adapter::publish(root, Some(expected), next)?;
    println!("{next}");

    if let Err(error) = write_visible(root, &snapshot) {
        eprintln!(
            "Committed, but visible files are out of date and the index was not updated: {error}"
        );
        return Ok(ExitCode::from(43));
    }
    if let Err(error) = staged.commit() {
        eprintln!("Committed, but could not update the index: {error}");
        return Ok(ExitCode::from(44));
    }
    Ok(ExitCode::SUCCESS)
}

fn matches_tree(current: &Index, tree: &Index) -> bool {
    current.len() == tree.len()
        && current.iter().zip(tree.iter()).all(|(left, right)| {
            left.path == right.path
                && left.id == right.id
                && left.mode == right.mode
                && (left.flags & !PATH_LENGTH_MASK) == 0
                && left.flags_extended == 0
        })
}

fn require_visible(root: &Path, snapshot: &Snapshot) -> Result<()> {
    for (path, bytes) in [
        (MANIFEST, &snapshot.manifest),
        (FIVE, &snapshot.five),
        (SIX, &snapshot.six),
    ] {
        let actual = fs::read(root.join(path))?;
        if actual != *bytes {
            return Err(format!(
                "Visible {path} differs from the saved commit. Nothing was published."
            )
            .into());
        }
    }
    Ok(())
}
