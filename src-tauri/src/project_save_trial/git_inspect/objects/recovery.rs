use std::collections::{BTreeSet, HashSet};

use cap_std::{ambient_authority, fs::Dir};
use git2::{Commit, Config, FileMode, Index, Oid, Repository, Signature, Tree};
use tempfile::TempDir;

use super::super::{decode_outline, validate_project, write_new, MARKER};
use super::{
    commit_tree, loose_objects, oid_text, open_dir, read_small_file, read_tree, refuse_entry,
    scratch_repository, Backend, Files, IsolatedGit, TrialResult, CHAPTERS, COMMIT_LIMIT,
    DOCUMENT_LIMIT, FIVE, INDEX, INDEX_LIMIT, LOOSE_LIMIT, MANIFEST, MANIFEST_LIMIT, SIX,
    TREE_LIMIT,
};
use crate::project_save_trial::WRITER_LOCK;

const COMMIT_COUNT_LIMIT: usize = 32;
#[cfg(test)]
pub(in crate::project_save_trial::git_inspect) const BYTE_BUDGET_EXCEEDED: &str =
    "Git recovery exceeded its decoded-object byte budget.";
const UNSUPPORTED_COMMIT: &str = "Unsupported commit header in the saved Git history.";

pub(in crate::project_save_trial::git_inspect) struct RecoveryHistory {
    pub(in crate::project_save_trial::git_inspect) files: Files,
    tip: String,
    index: Vec<u8>,
    objects: BTreeSet<String>,
    scratch: TempDir,
    #[cfg(test)]
    verified_bytes: usize,
}

struct Limits {
    commits: usize,
    #[cfg(test)]
    bytes: usize,
}

impl Limits {
    fn workspace() -> Self {
        Self {
            commits: COMMIT_COUNT_LIMIT,
            #[cfg(test)]
            bytes: usize::MAX,
        }
    }
}

impl RecoveryHistory {
    pub(in crate::project_save_trial::git_inspect) fn prepare(
        root: &Dir,
        source_id: (u64, u64),
        tip: &str,
    ) -> TrialResult<Self> {
        Self::prepare_with_limits(root, source_id, tip, Limits::workspace())
    }

    pub(in crate::project_save_trial::git_inspect) fn prepare_fresh(
        files: Files,
        source_id: (u64, u64),
    ) -> TrialResult<Self> {
        let scratch = scratch_repository(source_id)?;
        let repo = Repository::open_bare(scratch.path())?;
        repo.set_config(&Config::new()?)?;

        let five = repo.blob(&files.chapter_five)?;
        let six = repo.blob(&files.chapter_six)?;
        let manifest = repo.blob(&files.manifest)?;
        let mut chapters = repo.treebuilder(None)?;
        chapters.insert(FIVE, five, FileMode::Blob.into())?;
        chapters.insert(SIX, six, FileMode::Blob.into())?;
        let chapters_id = chapters.write()?;
        let mut root = repo.treebuilder(None)?;
        root.insert(CHAPTERS, chapters_id, FileMode::Tree.into())?;
        root.insert(MANIFEST, manifest, FileMode::Blob.into())?;
        let root_id = root.write()?;
        let tree = repo.find_tree(root_id)?;
        let signature = Signature::now("WIDE Snapshot Trial", "trial@example.invalid")?;
        let commit = repo.commit(
            None,
            &signature,
            &signature,
            "Start fresh trial history\n",
            &tree,
            &[],
        )?;
        let ids = [five, six, manifest, chapters_id, root_id, commit];
        let objects = ids.into_iter().map(|id| id.to_string()).collect();
        let index = write_plain_index(&scratch, &tree)?;
        Ok(Self {
            files,
            tip: commit.to_string(),
            index,
            objects,
            scratch,
            #[cfg(test)]
            verified_bytes: 0,
        })
    }

    #[cfg(test)]
    pub(in crate::project_save_trial::git_inspect) fn prepare_benchmark(
        root: &Dir,
        source_id: (u64, u64),
        tip: &str,
        bytes: usize,
    ) -> TrialResult<Self> {
        Self::prepare_with_limits(
            root,
            source_id,
            tip,
            Limits {
                commits: 512,
                bytes,
            },
        )
    }

    #[cfg(test)]
    pub(in crate::project_save_trial::git_inspect) fn verified_bytes(&self) -> usize {
        self.verified_bytes
    }

    #[cfg(test)]
    pub(in crate::project_save_trial::git_inspect) fn scratch_path(&self) -> &std::path::Path {
        self.scratch.path()
    }

    fn prepare_with_limits(
        root: &Dir,
        source_id: (u64, u64),
        tip: &str,
        limits: Limits,
    ) -> TrialResult<Self> {
        let tip_id = Oid::from_str(oid_text(tip.as_bytes())?)?;
        let source_git = open_dir(root, ".git")?;
        refuse_entry(&source_git, "commondir")?;
        let source_objects = loose_objects(&source_git)?;
        let git = IsolatedGit::new(source_objects, source_id, Backend::Embedded)?;
        let repo = Repository::open_bare(git.scratch.path())?;
        repo.set_config(&Config::new()?)?;

        let mut reader = HistoryReader {
            git: &git,
            objects: BTreeSet::new(),
            commits: HashSet::new(),
            limits,
            #[cfg(test)]
            verified_bytes: 0,
            trees: HashSet::new(),
            active: Vec::new(),
        };
        let commit = reader.read_commit(&repo, tip_id)?;
        let tree_id = commit.tree_id();
        let files = reader.read_snapshot(tree_id)?;
        reader.visit_parents(&repo, &commit)?;

        let tree = repo.find_tree(tree_id)?;
        let index = write_plain_index(&git.scratch, &tree)?;
        Ok(Self {
            files,
            tip: tip.to_owned(),
            index,
            objects: reader.objects,
            #[cfg(test)]
            verified_bytes: reader.verified_bytes,
            scratch: git.scratch,
        })
    }

    pub(in crate::project_save_trial::git_inspect) fn write_repository(
        &self,
        destination: &Dir,
    ) -> TrialResult<()> {
        let scratch = Dir::open_ambient_dir(self.scratch.path(), ambient_authority())?;
        let scratch_objects = open_dir(&scratch, "objects")?;
        let git = create_dir(destination, ".git")?;
        let objects = create_dir(&git, "objects")?;
        let refs = create_dir(&git, "refs")?;
        let heads = create_dir(&refs, "heads")?;
        let info = create_dir(&git, "info")?;

        let mut buckets = HashSet::new();
        for id in &self.objects {
            let (prefix, name) = id.split_at(2);
            let scratch_bucket = open_dir(&scratch_objects, prefix)?;
            let compressed = read_small_file(&scratch_bucket, name, LOOSE_LIMIT)?;
            if buckets.insert(prefix) {
                objects.create_dir(prefix)?;
            }
            let bucket = open_dir(&objects, prefix)?;
            write_new(&bucket, name, &compressed)?;
        }

        let pinned_ref = format!("{}\n", self.tip);
        let exclude = format!("/{MARKER}\n");
        write_new(
            &git,
            "config",
            b"[core]\n\trepositoryformatversion = 0\n\tbare = false\n",
        )?;
        write_new(&git, WRITER_LOCK, b"")?;
        write_new(&info, "exclude", exclude.as_bytes())?;
        write_new(&git, INDEX, &self.index)?;
        write_new(&heads, "main", pinned_ref.as_bytes())?;
        write_new(&git, "HEAD", b"ref: refs/heads/main\n")
    }
}

fn write_plain_index(scratch: &TempDir, tree: &Tree<'_>) -> TrialResult<Vec<u8>> {
    let index_path = scratch.path().join(INDEX);
    let mut tree_index = Index::new()?;
    tree_index.read_tree(tree)?;
    // Write only the staged entries. The save guard accepts a plain index with no tree cache.
    let mut index = Index::open(&index_path)?;
    for entry in tree_index.iter() {
        index.add(&entry)?;
    }
    index.write()?;
    let directory = Dir::open_ambient_dir(scratch.path(), ambient_authority())?;
    read_small_file(&directory, INDEX, INDEX_LIMIT)
}

struct HistoryReader<'a> {
    git: &'a IsolatedGit,
    objects: BTreeSet<String>,
    commits: HashSet<Oid>,
    limits: Limits,
    #[cfg(test)]
    verified_bytes: usize,
    trees: HashSet<Oid>,
    active: Vec<Oid>,
}

impl HistoryReader<'_> {
    fn read_commit<'repo>(
        &mut self,
        repo: &'repo Repository,
        id: Oid,
    ) -> TrialResult<Commit<'repo>> {
        if self.commits.len() >= self.limits.commits {
            return Err(format!(
                "Git recovery supports at most {} reachable commits.",
                self.limits.commits
            )
            .into());
        }
        let body = self.read_object(&id.to_string(), "commit", COMMIT_LIMIT)?;
        check_commit_header(&body)?;
        let commit = repo.find_commit(id)?;
        self.commits.insert(id);
        Ok(commit)
    }

    fn visit_parents(&mut self, repo: &Repository, commit: &Commit<'_>) -> TrialResult<()> {
        self.active.push(commit.id());
        for id in commit.parent_ids() {
            if self.active.contains(&id) {
                return Err("The saved Git history contains a parent cycle.".into());
            }
            if self.commits.contains(&id) {
                continue;
            }
            let parent = self.read_commit(repo, id)?;
            let tree = parent.tree_id();
            if !self.trees.contains(&tree) {
                self.read_snapshot(tree)?;
            }
            self.visit_parents(repo, &parent)?;
        }
        self.active.pop();
        Ok(())
    }

    fn read_snapshot(&mut self, tree_id: Oid) -> TrialResult<Files> {
        let root = self.read_object(&tree_id.to_string(), "tree", TREE_LIMIT)?;
        let [chapters, manifest] = read_tree(&root, [("40000", CHAPTERS), ("100644", MANIFEST)])?;
        let chapters = self.read_object(&chapters, "tree", TREE_LIMIT)?;
        let [five, six] = read_tree(&chapters, [("100644", FIVE), ("100644", SIX)])?;
        let files = Files {
            manifest: self.read_object(&manifest, "blob", MANIFEST_LIMIT)?,
            chapter_five: self.read_object(&five, "blob", DOCUMENT_LIMIT)?,
            chapter_six: self.read_object(&six, "blob", DOCUMENT_LIMIT)?,
        };
        let outline = decode_outline(&files.manifest)?;
        let chapter_five = std::str::from_utf8(&files.chapter_five)?;
        let chapter_six = std::str::from_utf8(&files.chapter_six)?;
        validate_project(&outline, chapter_five, chapter_six)?;
        self.trees.insert(tree_id);
        Ok(files)
    }

    fn read_object(&mut self, id: &str, kind: &str, limit: usize) -> TrialResult<Vec<u8>> {
        // Keep the first verified loose file for publication. A shared object still needs
        // to satisfy the type and size limit for each role (for example, a manifest blob).
        let already_staged = self.objects.contains(id);
        let body = if already_staged {
            self.git.read_local(id, kind, limit)?
        } else {
            self.git.read(id, kind, limit)?
        };
        #[cfg(test)]
        {
            // Count verified bodies before parsing them, including shared objects read again.
            if body.len() > self.limits.bytes - self.verified_bytes {
                return Err(BYTE_BUDGET_EXCEEDED.into());
            }
            self.verified_bytes += body.len();
        }
        if !already_staged {
            self.objects.insert(id.to_owned());
        }
        Ok(body)
    }
}

fn check_commit_header(body: &[u8]) -> TrialResult<()> {
    // Accept only ordinary generated commits, including merges. In particular, do not let
    // a parser skip unknown headers or treat a misplaced parent line as optional metadata.
    commit_tree(body)?;
    let mut lines = body.split(|byte| *byte == b'\n').skip(1);
    let mut line = lines.next().ok_or(UNSUPPORTED_COMMIT)?;
    while let Some(id) = line.strip_prefix(b"parent ") {
        oid_text(id)?;
        line = lines.next().ok_or(UNSUPPORTED_COMMIT)?;
    }
    let committer = lines.next().ok_or(UNSUPPORTED_COMMIT)?;
    if !line.starts_with(b"author ")
        || !committer.starts_with(b"committer ")
        || line.contains(&0)
        || committer.contains(&0)
        || lines.next() != Some(b"".as_slice())
        || lines.next().is_none()
    {
        return Err(UNSUPPORTED_COMMIT.into());
    }
    Ok(())
}

fn create_dir(parent: &Dir, name: &str) -> TrialResult<Dir> {
    parent.create_dir(name)?;
    Ok(open_dir(parent, name)?)
}
