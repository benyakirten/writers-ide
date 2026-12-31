use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use cap_std::fs::Dir;
use git2::{ObjectType, Oid};
use serde::{Deserialize, Serialize};

#[path = "storage/disk.rs"]
mod disk;
#[path = "storage/file_updates.rs"]
mod file_updates;
#[path = "storage/format.rs"]
mod format;
#[path = "storage/git.rs"]
mod git;
#[path = "storage/history.rs"]
mod history;
pub(super) use history::{HistoryMove, HistoryPreview, HistoryRevision, HistoryVisit};
#[path = "storage/history_caret.rs"]
mod history_caret;
pub(super) use history_caret::HistoryCaret;
#[cfg(test)]
#[path = "storage/pinned.rs"]
pub(super) mod pinned;
#[cfg(test)]
#[path = "storage/tests.rs"]
mod tests;
#[cfg(test)]
#[path = "storage/write_profile.rs"]
mod write_profile;

#[cfg(test)]
use self::write_profile::{Phase, PriorDetails};
use self::{
    disk::{Identity, Staged, Writer},
    format::{Manifest, DOCUMENT_LIMIT, MANIFEST, MANIFEST_LIMIT, MARKER, MARKER_BYTES},
    git::{Files, Layout, Scratch, ScratchReader, INDEX_LIMIT},
};

pub(super) type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[cfg(feature = "manuscript-window-benchmark")]
pub(super) fn validate_trial_document(bytes: &[u8]) -> Result<()> {
    format::validate_document(bytes)
}

#[cfg(feature = "manuscript-window-benchmark")]
pub(super) fn validate_trial_outline(outline: &[Chapter]) -> Result<()> {
    format::outline(outline)
}

#[cfg(feature = "manuscript-window-benchmark")]
pub(super) struct TrialSource {
    pub(super) title: String,
    pub(super) outline: Vec<Chapter>,
    pub(super) documents: Vec<String>,
}

#[cfg(feature = "manuscript-window-benchmark")]
pub(super) fn read_trial_source(
    folder: &Path,
    max_chapters: usize,
    max_body: usize,
    max_total: usize,
) -> Result<TrialSource> {
    let root = disk::native_dir(folder)?;
    let layout = Layout::open(&root)?;
    let (commit, _, _) = layout.main()?;
    let scratch = Scratch::new()?;
    let snapshot = read_saved_snapshot(&layout, &scratch, commit)?;
    if snapshot.manifest.chapters.len() > max_chapters {
        return Err(
            format!("The history copy trial supports up to {max_chapters} chapters.").into(),
        );
    }
    let mut documents = Vec::new();
    let mut remaining = max_total;
    for chapter in &snapshot.manifest.chapters {
        let oid = snapshot.files.chapters[&chapter.id];
        let bytes = scratch.read(
            &layout.objects,
            oid,
            ObjectType::Blob,
            max_body.min(remaining),
        )?;
        format::validate_document(&bytes)?;
        remaining -= bytes.len();
        documents.push(String::from_utf8(bytes)?);
    }
    Ok(TrialSource {
        title: snapshot.manifest.title,
        outline: snapshot.manifest.chapters,
        documents,
    })
}

fn read_saved_snapshot(layout: &Layout, scratch: &Scratch, commit: Oid) -> Result<Snapshot> {
    let files = Files::read(scratch, &layout.objects, commit)?;
    let bytes = scratch.read(
        &layout.objects,
        files.manifest,
        ObjectType::Blob,
        MANIFEST_LIMIT,
    )?;
    let manifest = Manifest::decode(&bytes)?;
    if files.chapters.len() != manifest.chapters.len()
        || manifest
            .chapters
            .iter()
            .any(|chapter| !files.chapters.contains_key(&chapter.id))
    {
        return Err("The saved manifest and chapter tree do not match.".into());
    }
    Ok(Snapshot {
        commit,
        manifest,
        files,
    })
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Chapter {
    pub(super) id: String,
    pub(super) title: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChapterEdit {
    pub(super) id: String,
    pub(super) document: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Summary {
    pub(super) commit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) published_commit: Option<String>,
    pub(super) title: String,
    pub(super) chapters: Vec<Chapter>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Receipt {
    pub(super) commit: String,
    pub(super) visible_files_current: bool,
    pub(super) index_current: bool,
}

struct SavedAttempt {
    attempt: String,
    base_commit: String,
    receipt: Receipt,
}

#[derive(Clone)]
struct Snapshot {
    commit: Oid,
    manifest: Manifest,
    files: Files,
}

pub(super) struct Project {
    path: PathBuf,
    root_id: Identity,
    layout_ids: [Identity; 5],
    objects: Dir,
    writer: Writer,
    saved: Snapshot,
    history: Option<Snapshot>,
    active_ref: Option<Oid>,
    redo: BTreeMap<Oid, Oid>,
    last_save: Option<SavedAttempt>,
    blocked: bool,
    #[cfg(test)]
    fault: Option<tests::Boundary>,
    #[cfg(test)]
    before_retirement: Option<fn(&Dir, &str)>,
}

impl Project {
    pub(super) fn create(parent: &Path, title: &str) -> Result<Self> {
        format::folder_name(title)?;
        let manifest = Manifest {
            version: format::VERSION,
            project_id: format::random_id()?,
            title: title.to_owned(),
            chapters: vec![Chapter {
                id: format::random_id()?,
                title: "Chapter 1".to_owned(),
            }],
        };
        let blank = format::encode_document(format::BLANK)?;
        Self::create_snapshot(parent, &disk::native_dir(parent)?, title, manifest, |_| {
            Ok(blank.clone())
        })
    }

    #[cfg(any(test, feature = "manuscript-window-benchmark"))]
    pub(super) fn open(folder: &Path) -> Result<Self> {
        Self::open_session(folder, false)
    }

    pub(super) fn open_history(folder: &Path) -> Result<Self> {
        Self::open_session(folder, true)
    }

    fn open_session(folder: &Path, resume_history: bool) -> Result<Self> {
        let root = disk::native_dir(folder)?;
        let layout = Layout::open(&root)?;
        let writer = Writer::acquire(&layout.git)?;
        let (commit, _, _) = layout.main()?;
        let scratch = Scratch::new()?;
        let snapshot = read_saved_snapshot(&layout, &scratch, commit)?;
        let mut project = Self::session(folder.to_owned(), &root, layout, writer, snapshot)?;
        let current = Layout::open(&project.root()?)?;
        project.require_layout(&current)?;
        project.require_main(&current, commit)?;
        if resume_history {
            project.resume_history(&current, &scratch)?;
        }
        Ok(project)
    }

    fn session(
        path: PathBuf,
        root: &Dir,
        layout: Layout,
        writer: Writer,
        saved: Snapshot,
    ) -> Result<Self> {
        Ok(Self {
            path,
            root_id: disk::dir_id(root)?,
            layout_ids: layout.ids,
            objects: layout.objects,
            writer,
            saved,
            history: None,
            active_ref: None,
            redo: BTreeMap::new(),
            last_save: None,
            blocked: false,
            #[cfg(test)]
            fault: None,
            #[cfg(test)]
            before_retirement: None,
        })
    }

    #[cfg(any(test, feature = "manuscript-window-benchmark"))]
    pub(super) fn summary(&self) -> Summary {
        Summary {
            commit: self.saved.commit.to_string(),
            published_commit: None,
            title: self.saved.manifest.title.clone(),
            chapters: self.saved.manifest.chapters.clone(),
        }
    }

    pub(super) fn chapter(&self, id: &str) -> Result<String> {
        if !format::hex(id, 32) {
            return Err("Invalid chapter ID.".into());
        }
        let oid = self
            .current()
            .files
            .chapters
            .get(id)
            .ok_or("Chapter is not in this saved project.")?;
        let bytes = self.read_chapter(&Scratch::new()?, *oid)?;
        Ok(String::from_utf8(bytes)?)
    }

    fn read_chapter(&self, scratch: &Scratch, oid: Oid) -> Result<Vec<u8>> {
        self.read_chapter_with(&scratch.reader(), oid)
    }

    fn read_chapter_with(&self, reader: &ScratchReader<'_>, oid: Oid) -> Result<Vec<u8>> {
        let bytes = reader.read(&self.objects, oid, ObjectType::Blob, DOCUMENT_LIMIT)?;
        #[cfg(test)]
        let _phase = Phase::prior_detail("prior_detail_validate_authored_json");
        format::validate_document(&bytes)?;
        Ok(bytes)
    }

    #[cfg(any(test, feature = "manuscript-window-benchmark"))]
    pub(super) fn save(
        &mut self,
        attempt: String,
        base_commit: String,
        chapters: Vec<Chapter>,
        edits: Vec<ChapterEdit>,
        retired_chapter_ids: &[String],
    ) -> Result<Receipt> {
        if self.blocked {
            return Err("The last save committed but did not refresh the folder. Make a saved copy instead.".into());
        }
        if self.saved.commit.to_string() != base_commit {
            return Err("The save does not start at the session's pinned commit.".into());
        }
        let manifest = Manifest {
            version: format::VERSION,
            project_id: self.saved.manifest.project_id.clone(),
            title: self.saved.manifest.title.clone(),
            chapters,
        };
        let manifest_bytes = manifest.encode()?;
        let (files, changed) = Self::prepare_files(
            &self.saved.files,
            &manifest,
            &manifest_bytes,
            edits,
            retired_chapter_ids,
        )?;
        self.publish(
            attempt,
            base_commit,
            manifest,
            manifest_bytes,
            files,
            changed,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn publish(
        &mut self,
        attempt: String,
        base_commit: String,
        manifest: Manifest,
        manifest_bytes: Vec<u8>,
        files: Files,
        changed: BTreeMap<String, Vec<u8>>,
        recorded: Option<Oid>,
    ) -> Result<Receipt> {
        #[cfg(test)]
        let phase = Phase::start("open_layout_and_check_main");
        let scratch = Scratch::new()?;
        let (root, layout) = self.write_layout()?;
        let (disk_main, main_bytes, main_id) = layout.main()?;
        if disk_main != self.saved.commit {
            return Err("The saved main branch changed outside the app.".into());
        }
        if !disk::absent(&layout.heads, "main.lock")? {
            return Err("The saved main branch is locked.".into());
        }

        #[cfg(test)]
        drop(phase);

        // Take the ordinary Git staging lock before comparing the actual index.
        // A stat-only refresh is not a staged edit, but unsupported flags and layouts are refused.
        #[cfg(test)]
        let phase = Phase::start("prepare_next_index_and_lock");
        let next_index = scratch.index(&files)?;
        let index_lock = Staged::new(&layout.git, "index.lock".to_owned(), &next_index)?;
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::start("verify_previous_index");
        let previous_index = scratch.index(&self.saved.files)?;
        let (disk_index, index_id) = disk::read_identified(&layout.git, "index", INDEX_LIMIT)?;
        if !scratch.index_matches(&disk_index, &previous_index, &self.saved.files)? {
            return Err(
                "The Git index changed outside the app or uses an unsupported layout.".into(),
            );
        }
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::start("verify_prior_git_snapshot");
        self.verify_saved_objects(&scratch)?;
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::start("scan_visible_before_publish");
        let before = visible(&root, &layout, &self.saved.files)?;
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::start("store_blobs_and_resolve_commit");
        scratch.store(&layout.objects, ObjectType::Blob, &manifest_bytes)?;
        for bytes in changed.values() {
            scratch.store(&layout.objects, ObjectType::Blob, bytes)?;
        }
        let commit = match recorded {
            Some(commit) => {
                let selected_files = Files::read(&scratch, &layout.objects, commit)?;
                if selected_files.manifest != files.manifest
                    || selected_files.chapters != files.chapters
                {
                    return Err("The selected Git objects changed outside the app.".into());
                }
                commit
            }
            None => files.commit(&scratch, &layout.objects, Some(disk_main))?,
        };
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::start("stage_main_ref");
        let next_main = format!("{commit}\n");
        let branch = Staged::new(&layout.heads, "main.lock".to_owned(), next_main.as_bytes())?;
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::start("recheck_layout_before_publish");
        self.write_layout()?;
        #[cfg(test)]
        drop(phase);

        if recorded.is_some() {
            #[cfg(test)]
            let _phase = Phase::start("retain_history_revisions");
            // The selected revision need not descend from Saved. Keep both before moving main.
            history::retain(&layout, disk_main)?;
            if commit != disk_main {
                history::retain(&layout, commit)?;
            }
        }
        #[cfg(test)]
        let phase = Phase::start("rescan_visible_before_publish");
        if visible(&root, &layout, &self.saved.files)? != before {
            return Err("Project files changed during Save.".into());
        }
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::start("recheck_previous_index_and_lock");
        let (index_now, index_id_now) = disk::read_identified(&layout.git, "index", INDEX_LIMIT)?;
        if index_now != disk_index || index_id_now != index_id {
            return Err("The Git index changed during Save.".into());
        }
        index_lock.verify(&next_index)?;
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        self.test_boundary(tests::Boundary::BeforePublish)?;
        #[cfg(test)]
        let phase = Phase::start("publish_main_ref");
        branch.replace("main", &main_bytes, main_id, next_main.as_bytes())?;
        #[cfg(test)]
        drop(phase);

        // From here on the capture is committed. No refresh failure is a failed save reply.
        self.history = None;
        if recorded.is_none() {
            self.redo.clear();
        }
        let previous = std::mem::replace(
            &mut self.saved,
            Snapshot {
                commit,
                manifest,
                files,
            },
        );
        let visible_files_current = self
            .refresh(
                &root,
                &layout,
                &previous.files,
                &before,
                &changed,
                &manifest_bytes,
            )
            .is_ok();
        let index_current = visible_files_current
            && (|| -> Result<()> {
                #[cfg(test)]
                self.test_boundary(tests::Boundary::BeforeIndex)?;
                #[cfg(test)]
                let phase = Phase::start("check_layout_and_main_before_index");
                self.write_layout()?;
                self.require_main(&layout, commit)?;
                #[cfg(test)]
                drop(phase);

                #[cfg(test)]
                let _phase = Phase::start("replace_index");
                index_lock.replace("index", &disk_index, index_id, &next_index)
            })()
            .is_ok();
        self.blocked = !visible_files_current || !index_current;
        let receipt = Receipt {
            commit: commit.to_string(),
            visible_files_current,
            index_current,
        };
        self.last_save = Some(SavedAttempt {
            attempt,
            base_commit,
            receipt: receipt.clone(),
        });
        Ok(receipt)
    }

    fn prepare_files(
        base: &Files,
        manifest: &Manifest,
        bytes: &[u8],
        edits: Vec<ChapterEdit>,
        retired_chapter_ids: &[String],
    ) -> Result<(Files, BTreeMap<String, Vec<u8>>)> {
        let mut chapters = BTreeMap::new();
        for chapter in &manifest.chapters {
            chapters.insert(chapter.id.clone(), base.chapters.get(&chapter.id).copied());
        }
        let declared: BTreeSet<_> = retired_chapter_ids.iter().collect();
        let omitted: BTreeSet<_> = base
            .chapters
            .keys()
            .filter(|id| !chapters.contains_key(*id))
            .collect();
        if declared.len() != retired_chapter_ids.len() || declared != omitted {
            return Err("Retired chapter IDs must exactly match the chapters removed from the saved outline.".into());
        }
        let mut changed = BTreeMap::new();
        for edit in edits {
            let slot = chapters
                .get_mut(&edit.id)
                .ok_or("Chapter edit is not in the captured outline.")?;
            if changed.contains_key(&edit.id) {
                return Err("Duplicate chapter edit.".into());
            }
            let bytes = format::encode_document(edit.document.as_bytes())?;
            *slot = Some(Oid::hash_object(ObjectType::Blob, &bytes)?);
            changed.insert(edit.id, bytes);
        }
        let mut bodies = BTreeMap::new();
        for (id, oid) in chapters {
            let oid = oid.ok_or("Every new chapter needs an authored document.")?;
            bodies.insert(id, oid);
        }
        let manifest = Oid::hash_object(ObjectType::Blob, bytes)?;
        Ok((
            Files {
                manifest,
                chapters: bodies,
            },
            changed,
        ))
    }

    fn verify_saved_objects(&self, scratch: &Scratch) -> Result<()> {
        #[cfg(test)]
        let _details = PriorDetails::enter();
        let reader = scratch.prior_snapshot_reader();
        let files = Files::read_with(&reader, &self.objects, self.saved.commit)?;
        if files.manifest != self.saved.files.manifest
            || files.chapters != self.saved.files.chapters
        {
            return Err("The saved Git objects changed outside the app.".into());
        }
        reader.read(
            &self.objects,
            files.manifest,
            ObjectType::Blob,
            MANIFEST_LIMIT,
        )?;
        for &oid in files.chapters.values() {
            self.read_chapter_with(&reader, oid)?;
        }
        Ok(())
    }

    fn refresh(
        &mut self,
        root: &Dir,
        layout: &Layout,
        previous: &Files,
        before: &Visible,
        changed: &BTreeMap<String, Vec<u8>>,
        manifest: &[u8],
    ) -> Result<()> {
        #[cfg(test)]
        self.test_boundary(tests::Boundary::AfterPublish)?;
        #[cfg(test)]
        let phase = Phase::start("check_layout_and_main_before_refresh");
        self.write_layout()?;
        self.require_main(layout, self.saved.commit)?;
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::start("scan_visible_after_publish");
        if visible(root, layout, previous)? != *before {
            return Err("The visible project changed after publication.".into());
        }
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::start("refresh_changed_files_and_guards");
        for (id, bytes) in changed {
            self.write_layout()?;
            self.require_main(layout, self.saved.commit)?;
            let filename = format::filename(id);
            match previous.chapters.get(id) {
                Some(&old) => replace_blob(
                    &layout.chapters,
                    &filename,
                    old,
                    before.chapters[id],
                    bytes,
                    DOCUMENT_LIMIT,
                )?,
                None => {
                    Staged::temporary(&layout.chapters, bytes)?.publish_new(&filename, bytes)?
                }
            }
        }
        self.write_layout()?;
        self.require_main(layout, self.saved.commit)?;
        replace_blob(
            root,
            MANIFEST,
            previous.manifest,
            before.manifest,
            manifest,
            MANIFEST_LIMIT,
        )?;
        for (id, &oid) in &previous.chapters {
            if self.saved.files.chapters.contains_key(id) {
                continue;
            }
            let name = format::filename(id);
            #[cfg(test)]
            if let Some(change) = self.before_retirement.take() {
                change(&layout.chapters, &name);
            }
            self.write_layout()?;
            self.require_main(layout, self.saved.commit)?;
            retire_chapter(&layout.chapters, &name, oid, before.chapters[id])?;
        }
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let _phase = Phase::start("scan_visible_after_refresh");
        visible(root, layout, &self.saved.files)?;
        Ok(())
    }

    pub(super) fn check_save(&self, attempt: &str, base_commit: &str) -> Result<Option<Receipt>> {
        let root = self.root()?;
        let git_dir = disk::directory(&root, ".git")?;
        let refs = disk::directory(&git_dir, "refs")?;
        let heads = disk::directory(&refs, "heads")?;
        let ids = [
            disk::dir_id(&git_dir)?,
            disk::dir_id(&refs)?,
            disk::dir_id(&heads)?,
        ];
        if ids != self.layout_ids[..3] {
            return Err("The project branch directory changed outside the app.".into());
        }
        self.writer.verify(&git_dir)?;
        git::verify_head(&git_dir)?;
        if git::read_main(&heads)?.0 != self.saved.commit {
            return Err("The saved main branch changed outside the app.".into());
        }
        if let Some(saved) = &self.last_save {
            if saved.attempt == attempt && saved.base_commit == base_commit {
                return Ok(Some(saved.receipt.clone()));
            }
        }
        if self.saved.commit.to_string() == base_commit {
            return Ok(None);
        }
        Err("The saved Git commit does not match this save attempt.".into())
    }

    pub(super) fn copy_saved(&self, parent: &Path) -> Result<()> {
        let name = format!("{} (saved copy)", self.saved.manifest.title);
        let name = if format::folder_name(&name).is_ok() {
            &name
        } else {
            "Saved project copy"
        };
        let destination = disk::native_dir(parent)?;
        if disk::inside(&destination, self.root_id)? {
            return Err("Choose a copy destination outside the original project.".into());
        }
        let scratch = Scratch::new()?;
        for &oid in self.saved.files.chapters.values() {
            self.read_chapter(&scratch, oid)?;
        }
        let manifest = Manifest {
            version: format::VERSION,
            project_id: format::random_id()?,
            title: self.saved.manifest.title.clone(),
            chapters: self.saved.manifest.chapters.clone(),
        };
        Self::create_snapshot(parent, &destination, name, manifest, |id| {
            self.read_chapter(&scratch, self.saved.files.chapters[id])
        })?;
        Ok(())
    }

    fn create_snapshot(
        parent: &Path,
        destination: &Dir,
        name: &str,
        manifest: Manifest,
        mut body: impl FnMut(&str) -> Result<Vec<u8>>,
    ) -> Result<Self> {
        let manifest_bytes = manifest.encode()?;
        let scratch = Scratch::new()?;
        if let Err(error) = destination.create_dir(name) {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                return Err(
                    "A file or folder with that name already exists. Nothing was replaced.".into(),
                );
            }
            return Err(error.into());
        }
        let root = disk::directory(destination, name)?;
        let layout = Layout::initialize(&root)?;
        let writer = Writer::acquire(&layout.git)?;
        let mut chapters = BTreeMap::new();
        for chapter in &manifest.chapters {
            let bytes = body(&chapter.id)?;
            let oid = scratch.store(&layout.objects, ObjectType::Blob, &bytes)?;
            chapters.insert(chapter.id.clone(), oid);
        }
        let manifest_id = scratch.store(&layout.objects, ObjectType::Blob, &manifest_bytes)?;
        let files = Files {
            manifest: manifest_id,
            chapters,
        };
        let commit = files.commit(&scratch, &layout.objects, None)?;
        let index = scratch.index(&files)?;
        let index_lock = Staged::new(&layout.git, "index.lock".to_owned(), &index)?;
        let main = format!("{commit}\n");
        let branch = Staged::new(&layout.heads, "main.lock".to_owned(), main.as_bytes())?;
        branch.publish_new("main", main.as_bytes())?;
        for (id, &oid) in &files.chapters {
            let bytes = scratch.read(&layout.objects, oid, ObjectType::Blob, DOCUMENT_LIMIT)?;
            disk::write_new(&layout.chapters, &format::filename(id), &bytes)?;
        }
        disk::write_new(&root, MANIFEST, &manifest_bytes)?;
        index_lock.publish_new("index", &index)?;
        // An interrupted initialization is not an openable project. Never clean up or adopt it.
        disk::write_new(&root, MARKER, MARKER_BYTES)?;
        Self::session(
            parent.join(name),
            &root,
            layout,
            writer,
            Snapshot {
                commit,
                manifest,
                files,
            },
        )
    }

    fn root(&self) -> Result<Dir> {
        let root = disk::native_dir(&self.path)?;
        if disk::dir_id(&root)? != self.root_id {
            return Err("The project folder was replaced outside the app.".into());
        }
        Ok(root)
    }

    fn write_layout(&self) -> Result<(Dir, Layout)> {
        let root = self.root()?;
        disk::allow_entries(&root, |name| {
            matches!(name, ".git" | MARKER | MANIFEST | format::CHAPTERS) || desktop_metadata(name)
        })?;
        let layout = Layout::open(&root)?;
        self.require_layout(&layout)?;
        Ok((root, layout))
    }

    fn require_layout(&self, layout: &Layout) -> Result<()> {
        if layout.ids != self.layout_ids {
            return Err("The project directory layout changed outside the app.".into());
        }
        self.writer.verify(&layout.git)
    }

    fn require_main(&self, layout: &Layout, expected: Oid) -> Result<()> {
        if layout.main()?.0 != expected {
            return Err("The saved main branch changed outside the app.".into());
        }
        Ok(())
    }
}

#[derive(PartialEq, Eq)]
struct Visible {
    manifest: Identity,
    chapters: BTreeMap<String, Identity>,
}

fn visible(root: &Dir, layout: &Layout, expected: &Files) -> Result<Visible> {
    disk::allow_entries(&layout.chapters, |name| {
        desktop_metadata(name)
            || name
                .strip_suffix(".json")
                .is_some_and(|id| expected.chapters.contains_key(id))
    })?;
    let (_, manifest) = matching_blob(root, MANIFEST, expected.manifest, MANIFEST_LIMIT)?;
    let mut chapters = BTreeMap::new();
    for (id, &oid) in &expected.chapters {
        let (_, identity) =
            matching_blob(&layout.chapters, &format::filename(id), oid, DOCUMENT_LIMIT)?;
        chapters.insert(id.clone(), identity);
    }
    Ok(Visible { manifest, chapters })
}

// Desktop file browsers may leave view metadata when a writer inspects their files.
fn desktop_metadata(name: &str) -> bool {
    name == ".DS_Store"
        || name.eq_ignore_ascii_case("desktop.ini")
        || name.eq_ignore_ascii_case("thumbs.db")
}

fn matching_blob(
    dir: &Dir,
    name: &str,
    expected: Oid,
    limit: usize,
) -> Result<(Vec<u8>, Identity)> {
    let (bytes, id) = disk::read_identified(dir, name, limit)?;
    if Oid::hash_object(ObjectType::Blob, &bytes)? != expected {
        return Err(format!("Visible project file {name} changed outside the app.").into());
    }
    Ok((bytes, id))
}

fn retire_chapter(dir: &Dir, name: &str, expected: Oid, id: Identity) -> Result<()> {
    let (_, actual_id) = matching_blob(dir, name, expected, DOCUMENT_LIMIT)?;
    if actual_id != id {
        return Err(format!("Retired chapter file {name} was replaced outside the app.").into());
    }
    // The verified bytes are still reachable from the parent commit.
    disk::remove_identified(dir, name, id)
}

fn replace_blob(
    dir: &Dir,
    name: &str,
    expected: Oid,
    id: Identity,
    new: &[u8],
    limit: usize,
) -> Result<()> {
    let (previous, actual_id) = matching_blob(dir, name, expected, limit)?;
    if actual_id != id {
        return Err(format!("Visible project file {name} was replaced outside the app.").into());
    }
    if previous != new {
        Staged::temporary(dir, new)?.replace(name, &previous, id, new)?;
    }
    Ok(())
}
