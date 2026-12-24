use std::{
    io::{self, Write},
    path::Path,
};

#[cfg(unix)]
use cap_fs_ext::OpenOptionsSyncExt;
use cap_fs_ext::{FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use serde::Serialize;

use super::super::{WriterLock, WRITER_LOCK};
use super::objects::{
    loose_heads, loose_objects, oid_text, read_main, PreparedCommit, StagedFile, INDEX, INDEX_LIMIT,
};
use super::{
    checked_directory, directory_id, inspect_with_backend, is_link, open_dir, open_regular,
    read_small_file, validate_project, Backend, Inspected, Opened, Report, TrialResult, CHAPTERS,
    FIVE, FIVE_PATH, MANIFEST, MANIFEST_LIMIT, MARKER, MARKER_CONTENTS, SIX, SIX_PATH,
};
#[cfg(feature = "git2-package-trial")]
use super::{ReadOnlyRecovery, RecoveryLock};

#[cfg(test)]
mod tests;

const MAIN_HEAD: &[u8] = b"ref: refs/heads/main\n";
const DIRTY: &str =
    "Visible Git sample files differ from the saved revision. Nothing was replaced.";
const STALE: &str = "The Git sample's saved commit changed. Restart the trial before saving.";
const REPLACED: &str =
    "The Git sample folder or writer lock changed. Restart the trial before saving.";
const REFRESH_FAILED: &str = "The last commit was saved, but the visible files or Git staging index could not be refreshed. Further saves are blocked in this session.";
const INDEX_UNAVAILABLE: &str = "The Git staging index is unavailable. Nothing was replaced.";
const INDEX_CHANGED: &str = "The Git staging index changed during Save. Nothing was replaced.";
const INDEX_BUSY: &str = "The Git staging index is locked. Nothing was replaced.";

type FileId = (u64, u64);

#[cfg(all(test, feature = "git2-package-trial"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveBoundary {
    BeforeCommit,
    AfterCommit,
    BeforeIndex,
}

pub(super) struct Editable {
    backend: Backend,
    snapshot: Inspected,
    commit: String,
    layout: RepoIds,
    writer_id: FileId,
    _writer: WriterLock,
    saves_blocked: bool,
    last_save: Option<(String, String, SaveReceipt)>,
    #[cfg(test)]
    before_refresh: Option<fn(&Dir)>,
    #[cfg(all(test, feature = "git2-package-trial"))]
    interrupt_at: Option<fn(SaveBoundary)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SaveReceipt {
    pub(super) commit: String,
    pub(super) visible_files_current: bool,
    pub(super) index_current: bool,
}

impl Editable {
    pub(super) fn open_workspace(folder: &Path, backend: Backend) -> TrialResult<(Opened, Report)> {
        Self::admit(folder, backend, None)
    }

    #[cfg(feature = "git2-package-trial")]
    pub(super) fn open_pinned(
        folder: &Path,
        commit: &str,
        source_id: FileId,
    ) -> TrialResult<(Self, Report)> {
        let (opened, report) = Self::admit(folder, Backend::Embedded, Some((commit, source_id)))?;
        let Opened::Editable(editable) = opened else {
            return Err("The pinned Git sample did not pass editable admission.".into());
        };
        Ok((editable, report))
    }

    #[cfg(test)]
    fn open(folder: &Path, backend: Backend) -> TrialResult<(Self, Report)> {
        let (opened, report) = Self::open_workspace(folder, backend)?;
        let Opened::Editable(editable) = opened else {
            return Err("Expected the sample to be editable.".into());
        };
        Ok((editable, report))
    }

    fn admit(
        folder: &Path,
        backend: Backend,
        pin: Option<(&str, FileId)>,
    ) -> TrialResult<(Opened, Report)> {
        let source = checked_directory(folder)?;
        let root = Dir::open_ambient_dir(&source, ambient_authority())?;
        let root_id = directory_id(&root)?;
        if pin.is_some_and(|(_, source_id)| source_id != root_id) {
            return Err(REPLACED.into());
        }
        let repo = Repo::open(&root)?;
        let layout = repo.ids()?;
        let (writer, writer_id) = acquire_writer(&repo.git)?;
        if let Some((expected, _)) = pin {
            require_base(&repo.heads, expected)?;
        }
        let (snapshot, report) = inspect_with_backend(&source, backend)?;
        if snapshot.source_id != root_id || layout != Repo::open(&root)?.ids()? {
            return Err(REPLACED.into());
        }
        require_base(&repo.heads, &report.commit)?;
        if pin.is_some_and(|(expected, _)| report.commit != expected) {
            return Err(STALE.into());
        }
        #[cfg(feature = "git2-package-trial")]
        if backend == Backend::Embedded && pin.is_none() {
            let locks = repo.recovery_locks()?;
            if !locks.is_empty() || !report.differences.is_empty() {
                let opened = Opened::Recovery {
                    snapshot,
                    commit: report.commit.clone(),
                };
                let recovery = Some(ReadOnlyRecovery { locks });
                return Ok((opened, Report { recovery, ..report }));
            }
        }
        if !report.differences.is_empty() {
            return Err(DIRTY.into());
        }
        require_visible(&root, &snapshot)?;
        #[cfg(feature = "git2-package-trial")]
        if let Some((expected, _)) = pin {
            recheck_pinned_index(&root, &repo, &snapshot, expected)?;
        }
        let editable = Self {
            backend,
            snapshot,
            commit: report.commit.clone(),
            layout,
            writer_id,
            _writer: writer,
            saves_blocked: false,
            last_save: None,
            #[cfg(test)]
            before_refresh: None,
            #[cfg(all(test, feature = "git2-package-trial"))]
            interrupt_at: None,
        };
        editable.verify_writer(&repo.git)?;
        #[cfg(feature = "git2-package-trial")]
        if let Some((expected, _)) = pin {
            let current_root = editable.open_root()?;
            let current_repo = editable.verify_repo(&current_root)?;
            require_base(&current_repo.heads, expected)?;
            require_unlocked_for_editing(&current_repo)?;
        }
        Ok((Opened::Editable(editable), report))
    }

    pub(super) fn save_attempt(
        &mut self,
        attempt: String,
        base_commit: String,
        outline: &str,
        chapter_five: &str,
        chapter_six: &str,
    ) -> TrialResult<SaveReceipt> {
        let receipt = self.save(&base_commit, outline, chapter_five, chapter_six)?;
        self.last_save = Some((attempt, base_commit, receipt.clone()));
        Ok(receipt)
    }

    pub(super) fn check_save(
        &self,
        attempt: &str,
        base_commit: &str,
    ) -> TrialResult<Option<SaveReceipt>> {
        let root = self.open_root()?;
        let repo = self.verify_repo(&root)?;
        require_base(&repo.heads, &self.commit)?;
        if self.commit == base_commit {
            return Ok(None);
        }
        if let Some((id, base, receipt)) = &self.last_save {
            if id == attempt && base == base_commit {
                return Ok(Some(receipt.clone()));
            }
        }
        Err("The saved Git commit does not match this save attempt.".into())
    }

    fn save(
        &mut self,
        base_commit: &str,
        outline: &str,
        chapter_five: &str,
        chapter_six: &str,
    ) -> TrialResult<SaveReceipt> {
        if self.saves_blocked {
            return Err(REFRESH_FAILED.into());
        }
        oid_text(base_commit.as_bytes())?;
        if base_commit != self.commit {
            return Err(STALE.into());
        }
        if outline.len() > MANIFEST_LIMIT {
            return Err("The Git sample outline exceeds its size limit.".into());
        }
        validate_project(outline, chapter_five, chapter_six)?;
        let next = Inspected {
            source: self.snapshot.source.clone(),
            source_id: self.snapshot.source_id,
            manifest: encode_manifest(outline)?,
            chapter_five: chapter_five.to_owned(),
            chapter_six: chapter_six.to_owned(),
        };
        let root = self.open_root()?;
        let repo = self.verify_repo(&root)?;
        require_base(&repo.heads, base_commit)?;
        require_visible(&root, &self.snapshot)?;

        let prepared = PreparedCommit::build(
            self.backend,
            repo.objects.try_clone()?,
            next.source_id,
            base_commit,
            &next.manifest,
            next.chapter_five.as_bytes(),
            next.chapter_six.as_bytes(),
        )?;
        let commit = prepared.id().to_owned();
        self.verify_repo(&root)?;
        // Read the index only after taking the lock used by ordinary Git staging.
        let (index_lock, mut index_file) =
            StagedFile::create(&repo.git, "index.lock").map_err(|error| {
                if error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|error| error.kind() == io::ErrorKind::AlreadyExists)
                {
                    INDEX_BUSY
                } else {
                    INDEX_UNAVAILABLE
                }
            })?;
        let existing_index =
            read_small_file(&repo.git, INDEX, INDEX_LIMIT).map_err(|_| INDEX_UNAVAILABLE)?;
        let updated_index = prepared.replacement_index(&existing_index)?;
        index_file.write_all(&updated_index)?;
        index_file.sync_all()?;
        drop(index_file);

        let new_ref = format!("{commit}\n");
        let staged = StagedFile::new(&repo.heads, "main.lock", new_ref.as_bytes())?;
        require_base(&repo.heads, base_commit)?;
        require_visible(&root, &self.snapshot)?;
        prepared.publish_objects()?;
        self.verify_repo(&root)?;
        require_visible(&root, &self.snapshot)?;
        require_base(&repo.heads, base_commit)?;
        require_index(&repo.git, &existing_index)?;
        #[cfg(all(test, feature = "git2-package-trial"))]
        self.signal_boundary(SaveBoundary::BeforeCommit);
        staged.publish("main")?;
        #[cfg(all(test, feature = "git2-package-trial"))]
        self.signal_boundary(SaveBoundary::AfterCommit);

        // The ref rename is the commit point. Copy must now use the new bytes even if
        // refreshing one or more visible files fails.
        let previous = std::mem::replace(&mut self.snapshot, next);
        self.commit = commit.clone();
        #[cfg(test)]
        if let Some(inject) = self.before_refresh.take() {
            inject(&root);
        }
        let visible_files_current = refresh_visible(&root, &previous, &self.snapshot).is_ok();
        #[cfg(all(test, feature = "git2-package-trial"))]
        if visible_files_current {
            self.signal_boundary(SaveBoundary::BeforeIndex);
        }
        let index_current = visible_files_current
            && self.verify_repo(&root).is_ok()
            && require_base(&repo.heads, &commit).is_ok()
            && require_index(&repo.git, &existing_index).is_ok()
            && index_lock.publish(INDEX).is_ok();
        self.saves_blocked = !index_current;
        Ok(SaveReceipt {
            commit,
            visible_files_current,
            index_current,
        })
    }

    #[cfg(all(test, feature = "git2-package-trial"))]
    fn signal_boundary(&self, boundary: SaveBoundary) {
        if let Some(on_boundary) = self.interrupt_at {
            on_boundary(boundary);
        }
    }

    pub(super) fn copy_to(&self, parent: &Path) -> TrialResult<()> {
        self.snapshot.copy_to(parent)
    }

    fn open_root(&self) -> TrialResult<Dir> {
        let source = checked_directory(&self.snapshot.source)?;
        let root = Dir::open_ambient_dir(&source, ambient_authority())?;
        if directory_id(&root)? != self.snapshot.source_id {
            return Err(REPLACED.into());
        }
        Ok(root)
    }

    fn verify_repo(&self, root: &Dir) -> TrialResult<Repo> {
        let repo = Repo::open(root)?;
        if self.layout != repo.ids()? {
            return Err(REPLACED.into());
        }
        self.verify_writer(&repo.git)?;
        Ok(repo)
    }

    fn verify_writer(&self, git: &Dir) -> TrialResult<()> {
        let metadata = open_regular(git, WRITER_LOCK)?.metadata()?;
        if metadata.nlink() != 1 || self.writer_id != (metadata.dev(), metadata.ino()) {
            return Err(REPLACED.into());
        }
        Ok(())
    }
}

#[cfg(feature = "git2-package-trial")]
fn recheck_pinned_index(
    root: &Dir,
    repo: &Repo,
    snapshot: &Inspected,
    expected: &str,
) -> TrialResult<()> {
    require_unlocked_for_editing(repo)?;
    let index = read_small_file(&repo.git, INDEX, INDEX_LIMIT).map_err(|_| INDEX_UNAVAILABLE)?;
    let committed =
        super::objects::SnapshotObjects::open(root, snapshot.source_id, Backend::Embedded)?;
    if committed.commit != expected {
        return Err(STALE.into());
    }
    committed.chapter_ids()?;
    if !committed.index_matches(&index)? {
        return Err(super::objects::INDEX_DIRTY.into());
    }
    require_index(&repo.git, &index)?;
    require_base(&repo.heads, expected)?;
    require_unlocked_for_editing(repo)?;
    Ok(())
}

#[cfg(feature = "git2-package-trial")]
fn require_unlocked_for_editing(repo: &Repo) -> TrialResult<()> {
    let locks = repo.recovery_locks()?;
    if locks.contains(&RecoveryLock::Index) {
        return Err(INDEX_BUSY.into());
    }
    if locks.contains(&RecoveryLock::Branch) {
        return Err("The saved Git branch is locked. Nothing was replaced.".into());
    }
    Ok(())
}

struct Repo {
    git: Dir,
    heads: Dir,
    objects: Dir,
}

#[derive(PartialEq, Eq)]
struct RepoIds {
    git: FileId,
    heads: FileId,
    objects: FileId,
}

impl Repo {
    fn open(root: &Dir) -> TrialResult<Self> {
        let marker = read_small_file(root, MARKER, MARKER_CONTENTS.len());
        if !marker.is_ok_and(|bytes| bytes == MARKER_CONTENTS) {
            return Err("This folder is not a marked WIDE Git sample.".into());
        }
        let git = open_dir(root, ".git")?;
        if read_small_file(&git, "HEAD", MAIN_HEAD.len())? != MAIN_HEAD {
            return Err("Editable Git samples must use the fixed main branch.".into());
        }
        let heads = loose_heads(&git)?;
        let objects = loose_objects(&git)?;
        Ok(Self {
            git,
            heads,
            objects,
        })
    }

    #[cfg(feature = "git2-package-trial")]
    fn recovery_locks(&self) -> io::Result<Vec<RecoveryLock>> {
        let mut locks = Vec::new();
        for (directory, name, lock) in [
            (&self.heads, "main.lock", RecoveryLock::Branch),
            (&self.git, "index.lock", RecoveryLock::Index),
        ] {
            // Presence blocks writing. It does not establish whether the lock is stale.
            match directory.symlink_metadata(name) {
                Ok(_) => locks.push(lock),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(locks)
    }

    fn ids(&self) -> io::Result<RepoIds> {
        Ok(RepoIds {
            git: directory_id(&self.git)?,
            heads: directory_id(&self.heads)?,
            objects: directory_id(&self.objects)?,
        })
    }
}

fn acquire_writer(git: &Dir) -> TrialResult<(WriterLock, FileId)> {
    let metadata = git.symlink_metadata(WRITER_LOCK)?;
    if !metadata.is_file() || is_link(&metadata) || metadata.nlink() != 1 {
        return Err("writer.lock must be a regular file without links.".into());
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    options.nonblock(true);
    let file = git.open_with(WRITER_LOCK, &options)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || is_link(&metadata) || metadata.nlink() != 1 {
        return Err("writer.lock must be a regular file without links.".into());
    }
    let id = (metadata.dev(), metadata.ino());
    let lease = WriterLock::acquire(file.into_std())?;
    Ok((lease, id))
}

fn require_base(heads: &Dir, base: &str) -> TrialResult<()> {
    if read_main(heads)? != base {
        return Err(STALE.into());
    }
    Ok(())
}

fn require_index(git: &Dir, expected: &[u8]) -> TrialResult<()> {
    let current = read_small_file(git, INDEX, expected.len());
    if !current.is_ok_and(|bytes| bytes == expected) {
        return Err(INDEX_CHANGED.into());
    }
    Ok(())
}

fn require_visible(root: &Dir, previous: &Inspected) -> TrialResult<Dir> {
    let chapters = open_dir(root, CHAPTERS).map_err(|_| DIRTY)?;
    require_file(&chapters, FIVE, previous.chapter_five.as_bytes())?;
    require_file(&chapters, SIX, previous.chapter_six.as_bytes())?;
    require_file(root, MANIFEST, &previous.manifest)?;
    Ok(chapters)
}

fn require_file(dir: &Dir, name: &str, expected: &[u8]) -> TrialResult<()> {
    let bytes = read_small_file(dir, name, expected.len());
    if !bytes.is_ok_and(|bytes| bytes == expected) {
        return Err(DIRTY.into());
    }
    Ok(())
}

fn refresh_visible(root: &Dir, previous: &Inspected, next: &Inspected) -> TrialResult<()> {
    let chapters = require_visible(root, previous)?;
    replace_file(
        &chapters,
        FIVE,
        previous.chapter_five.as_bytes(),
        next.chapter_five.as_bytes(),
    )?;
    replace_file(
        &chapters,
        SIX,
        previous.chapter_six.as_bytes(),
        next.chapter_six.as_bytes(),
    )?;
    replace_file(root, MANIFEST, &previous.manifest, &next.manifest)?;
    require_visible(root, next)?;
    Ok(())
}

fn replace_file(dir: &Dir, name: &str, previous: &[u8], next: &[u8]) -> TrialResult<()> {
    if previous == next {
        return Ok(());
    }
    let temp = format!("{name}.wide-save.lock");
    let staged = StagedFile::new(dir, &temp, next)?;
    require_file(dir, name, previous)?;
    staged.publish(name)
}

fn encode_manifest(outline: &str) -> TrialResult<Vec<u8>> {
    #[derive(Serialize)]
    struct Chapter<'a> {
        id: &'a str,
        title: &'static str,
        path: &'static str,
    }
    #[derive(Serialize)]
    struct Manifest<'a> {
        chapters: [Chapter<'a>; 2],
    }
    fn chapter(id: &str) -> TrialResult<Chapter<'_>> {
        let (title, path) = match id {
            "chapter-five" => ("Chapter Five", FIVE_PATH),
            "chapter-six" => ("Chapter Six", SIX_PATH),
            _ => return Err("Unexpected chapter ID in the Git sample outline.".into()),
        };
        Ok(Chapter { id, title, path })
    }
    let [first, second] = serde_json::from_str::<[String; 2]>(outline)?;
    let chapters = [chapter(&first)?, chapter(&second)?];
    let mut bytes = serde_json::to_vec_pretty(&Manifest { chapters })?;
    bytes.push(b'\n');
    Ok(bytes)
}
