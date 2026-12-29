use std::collections::{BTreeMap, BTreeSet};

use cap_std::fs::Dir;
use git2::{ObjectType, Oid};
use serde::{Deserialize, Serialize};

#[cfg(test)]
use super::write_profile::Phase;
use super::{
    disk,
    disk::{Identity, Staged},
    format::{self, Manifest, MANIFEST_LIMIT},
    git::{self, Layout, Scratch, HISTORY_REFS},
    read_saved_snapshot, Chapter, ChapterEdit, HistoryCaret, Project, Receipt, Result, Snapshot,
    Summary,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind", deny_unknown_fields)]
pub(in crate::local_project) enum HistoryMove {
    Undo,
    Redo,
    Visit { commit: String },
}

#[derive(Serialize)]
pub(in crate::local_project) struct HistoryRevision {
    commit: String,
    parent: Option<String>,
}

#[derive(Serialize)]
pub(in crate::local_project) struct HistoryVisit {
    current: Summary,
    changed: Vec<String>,
    bodies: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    caret: Option<HistoryCaret>,
}

#[derive(Serialize)]
pub(in crate::local_project) struct HistoryPreview {
    revision: Summary,
    chapter: Option<String>,
    document: Option<String>,
}

const ACTIVE_REF: &str = "active";

impl Project {
    pub(super) fn resume_history(&mut self, layout: &Layout, scratch: &Scratch) -> Result<()> {
        let Some(dir) = refs(layout, false)? else {
            return Ok(());
        };
        let Some((id, _, _)) = read_active(&dir)? else {
            return Ok(());
        };
        if id != self.saved.commit {
            if !valid_ref(&dir, id)? {
                return Err("The active revision is not retained in the project.".into());
            }
            let snapshot = read_saved_snapshot(layout, scratch, id)?;
            if snapshot.manifest.project_id != self.saved.manifest.project_id {
                return Err("The active revision belongs to a different project.".into());
            }
            self.history = Some(snapshot);
        }
        self.active_ref = Some(id);
        Ok(())
    }

    pub(in crate::local_project) fn history_summary(&self) -> Summary {
        let current = self.current();
        Summary {
            commit: current.commit.to_string(),
            published_commit: Some(self.saved.commit.to_string()),
            title: current.manifest.title.clone(),
            chapters: current.manifest.chapters.clone(),
        }
    }

    fn select_history_revision(&mut self, layout: &Layout, id: Oid) -> Result<()> {
        let dir = refs(layout, true)?.ok_or("Could not open the project's history references.")?;
        let active = read_active(&dir)?;
        if active.as_ref().map(|(id, _, _)| *id) != self.active_ref {
            return Err("The active revision changed outside the app.".into());
        }
        let bytes = format!("{id}\n");
        let staged = Staged::temporary(&dir, bytes.as_bytes())?;
        if let Some((_, old, identity)) = active {
            staged.replace(ACTIVE_REF, &old, identity, bytes.as_bytes())?;
        } else {
            staged.publish_new(ACTIVE_REF, bytes.as_bytes())?;
        }
        self.active_ref = Some(id);
        Ok(())
    }

    pub(super) fn current(&self) -> &Snapshot {
        self.history.as_ref().unwrap_or(&self.saved)
    }

    #[cfg(test)]
    pub(in crate::local_project) fn record_history(
        &mut self,
        base: String,
        chapters: Vec<Chapter>,
        edits: Vec<ChapterEdit>,
        retired: &[String],
    ) -> Result<HistoryRevision> {
        self.record_history_with_caret(base, chapters, edits, retired, None)
    }

    pub(in crate::local_project) fn record_history_with_caret(
        &mut self,
        base: String,
        chapters: Vec<Chapter>,
        edits: Vec<ChapterEdit>,
        retired: &[String],
        caret: Option<HistoryCaret>,
    ) -> Result<HistoryRevision> {
        let parent = self.current();
        if parent.commit.to_string() != base {
            return Err("The recording does not start at the current revision.".into());
        }
        if self.blocked {
            return Err("Further project writes are blocked after the last Save.".into());
        }
        #[cfg(test)]
        let phase = Phase::start("prepare_recorded_catalog_and_bodies");
        let parent_id = parent.commit;
        let manifest = Manifest {
            version: parent.manifest.version,
            project_id: parent.manifest.project_id.clone(),
            title: parent.manifest.title.clone(),
            chapters,
        };
        let bytes = manifest.encode()?;
        let (files, edited) =
            Self::prepare_files(&parent.files, &manifest, &bytes, edits, retired)?;
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::start("open_layout_and_check_main");
        let scratch = Scratch::new()?;
        let (_, layout) = self.write_layout()?;
        self.require_main(&layout, self.saved.commit)?;
        #[cfg(test)]
        drop(phase);

        if files.manifest == parent.files.manifest && files.chapters == parent.files.chapters {
            #[cfg(test)]
            let _phase = Phase::start("read_unchanged_history_revision");
            return revision(&scratch, &layout, parent_id);
        }
        #[cfg(test)]
        let phase = Phase::start("store_recorded_blobs_and_commit");
        scratch.store(&layout.objects, ObjectType::Blob, &bytes)?;
        for bytes in edited.values() {
            scratch.store(&layout.objects, ObjectType::Blob, bytes)?;
        }
        let mut message = String::from("Record project edit\n");
        if let Some(caret) = caret.and_then(|caret| caret.for_edge(&parent.files, &files)) {
            caret.append_field(&mut message)?;
        }
        let commit =
            files.commit_with_message(&scratch, &layout.objects, Some(parent_id), &message)?;
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::start("retain_history_revision");
        retain(&layout, commit)?;
        #[cfg(test)]
        self.test_boundary(super::tests::Boundary::BeforeSelectHistory)?;
        self.select_history_revision(&layout, commit)?;
        #[cfg(test)]
        self.test_boundary(super::tests::Boundary::AfterSelectHistory)?;
        #[cfg(test)]
        drop(phase);

        self.redo.remove(&parent_id);
        self.history = Some(Snapshot {
            commit,
            manifest,
            files,
        });
        Ok(HistoryRevision {
            commit: commit.to_string(),
            parent: Some(parent_id.to_string()),
        })
    }

    pub(in crate::local_project) fn move_history(
        &mut self,
        base: &str,
        direction: HistoryMove,
        loaded: Vec<String>,
    ) -> Result<Option<HistoryVisit>> {
        if self.blocked {
            return Err("Further project writes are blocked after the last Save.".into());
        }
        let current = self.current();
        if current.commit.to_string() != base {
            return Err("The history request does not start at the current revision.".into());
        }
        let (_, layout) = self.write_layout()?;
        self.require_main(&layout, self.saved.commit)?;
        let scratch = Scratch::new()?;
        let (target_id, outgoing_caret) = match &direction {
            HistoryMove::Undo => git::undo_edge(&scratch, &layout.objects, current.commit)?,
            HistoryMove::Redo => (self.redo.get(&current.commit).copied(), None),
            HistoryMove::Visit { commit } => {
                if !format::hex(commit, 40) {
                    return Err("Invalid revision ID.".into());
                }
                let id = Oid::from_str(commit)?;
                if id != self.saved.commit && id != current.commit && !is_retained(&layout, id)? {
                    return Err("This revision is not retained in the project.".into());
                }
                (Some(id), None)
            }
        };
        let Some(target_id) = target_id.filter(|id| *id != current.commit) else {
            return Ok(None);
        };
        let target = read_saved_snapshot(&layout, &scratch, target_id)?;
        if target.manifest.project_id != current.manifest.project_id {
            return Err("The revision belongs to a different project.".into());
        }
        let loaded: BTreeSet<_> = loaded.into_iter().collect();
        let mut bodies = BTreeMap::new();
        let ids: BTreeSet<_> = current
            .files
            .chapters
            .keys()
            .chain(target.files.chapters.keys())
            .collect();
        let mut changed = Vec::new();
        for id in ids {
            let next = target.files.chapters.get(id);
            if next == current.files.chapters.get(id) {
                continue;
            }
            if let Some(oid) = next.filter(|_| loaded.contains(id)) {
                let bytes = self.read_chapter(&scratch, *oid)?;
                bodies.insert(id.clone(), String::from_utf8(bytes)?);
            }
            changed.push(id.clone());
        }
        let caret = match direction {
            HistoryMove::Undo => {
                outgoing_caret.and_then(|caret| caret.for_edge(&target.files, &current.files))
            }
            HistoryMove::Redo => git::read_caret(&scratch, &layout.objects, target_id)
                .and_then(|caret| caret.for_edge(&current.files, &target.files)),
            HistoryMove::Visit { .. } => None,
        };
        let previous_id = current.commit;
        let visit = HistoryVisit {
            current: Summary {
                commit: target_id.to_string(),
                published_commit: None,
                title: target.manifest.title.clone(),
                chapters: target.manifest.chapters.clone(),
            },
            changed,
            bodies,
            caret,
        };
        let undo = matches!(direction, HistoryMove::Undo);
        if undo {
            // Make a visited legacy parent available to the graph without walking older history.
            retain(&layout, target_id)?;
        }
        self.select_history_revision(&layout, target_id)?;
        if undo {
            self.redo.insert(target_id, previous_id);
        }
        self.history = Some(target);
        Ok(Some(visit))
    }

    pub(in crate::local_project) fn preview_history(
        &self,
        commit: &str,
        preferred_chapter: Option<&str>,
    ) -> Result<HistoryPreview> {
        if !format::hex(commit, 40) {
            return Err("Invalid revision ID.".into());
        }
        let (_, layout) = self.write_layout()?;
        self.require_main(&layout, self.saved.commit)?;
        let id = Oid::from_str(commit)?;
        if id != self.saved.commit && id != self.current().commit && !is_retained(&layout, id)? {
            return Err("This revision is not retained in the project.".into());
        }
        let scratch = Scratch::new()?;
        let snapshot = read_saved_snapshot(&layout, &scratch, id)?;
        if snapshot.manifest.project_id != self.saved.manifest.project_id {
            return Err("The revision belongs to a different project.".into());
        }
        let chapter = preferred_chapter
            .filter(|id| snapshot.files.chapters.contains_key(*id))
            .or_else(|| {
                snapshot
                    .manifest
                    .chapters
                    .first()
                    .map(|chapter| chapter.id.as_str())
            });
        let document = chapter
            .map(|id| self.read_chapter(&scratch, snapshot.files.chapters[id]))
            .transpose()?
            .map(String::from_utf8)
            .transpose()?;
        Ok(HistoryPreview {
            chapter: chapter.map(str::to_owned),
            document,
            revision: Summary {
                commit: commit.to_owned(),
                published_commit: None,
                title: snapshot.manifest.title,
                chapters: snapshot.manifest.chapters,
            },
        })
    }

    pub(in crate::local_project) fn history_revisions(&self) -> Result<Vec<HistoryRevision>> {
        let (_, layout) = self.write_layout()?;
        self.require_main(&layout, self.saved.commit)?;
        let scratch = Scratch::new()?;
        let mut ids = BTreeSet::from([self.saved.commit, self.current().commit]);
        if let Some(dir) = refs(&layout, false)? {
            for entry in dir.entries()? {
                let entry = entry?;
                let name = entry.file_name();
                let name = name.to_str().ok_or("Invalid history ref name.")?;
                // A stopped writer can leave a staging file that was never published as a ref.
                if name == ACTIVE_REF
                    || name
                        .strip_prefix(".wide-stage-")
                        .is_some_and(|suffix| format::hex(suffix, 32))
                {
                    continue;
                }
                if !format::hex(name, 40) {
                    return Err("Unsupported history ref name.".into());
                }
                let id = Oid::from_str(name)?;
                if !valid_ref(&dir, id)? {
                    return Err("Invalid retained history reference.".into());
                }
                ids.insert(id);
            }
        }
        ids.into_iter()
            .map(|id| revision(&scratch, &layout, id))
            .collect()
    }

    pub(in crate::local_project) fn save_history(
        &mut self,
        attempt: String,
        base: String,
        current: String,
    ) -> Result<Receipt> {
        if self.blocked
            || self.saved.commit.to_string() != base
            || self.current().commit.to_string() != current
        {
            return Err(
                "The history Save no longer matches the active and saved revisions.".into(),
            );
        }
        let selected = self.current().clone();
        #[cfg(test)]
        let phase = Phase::start("open_scratch_for_selected_revision");
        let scratch = Scratch::new()?;
        #[cfg(test)]
        drop(phase);

        #[cfg(test)]
        let phase = Phase::start("prepare_selected_catalog_and_changed_bodies");
        let bytes = scratch.read(
            &self.objects,
            selected.files.manifest,
            ObjectType::Blob,
            MANIFEST_LIMIT,
        )?;
        let mut changed = BTreeMap::new();
        for (id, &oid) in &selected.files.chapters {
            if self.saved.files.chapters.get(id) != Some(&oid) {
                changed.insert(id.clone(), self.read_chapter(&scratch, oid)?);
            }
        }
        #[cfg(test)]
        drop(phase);

        self.publish(
            attempt,
            base,
            selected.manifest,
            bytes,
            selected.files,
            changed,
            Some(selected.commit),
        )
    }
}

fn revision(scratch: &Scratch, layout: &Layout, commit: Oid) -> Result<HistoryRevision> {
    Ok(HistoryRevision {
        commit: commit.to_string(),
        parent: git::parent(scratch, &layout.objects, commit)?.map(|id| id.to_string()),
    })
}

fn refs(layout: &Layout, create: bool) -> Result<Option<Dir>> {
    let refs = disk::directory(&layout.git, "refs")?;
    if disk::absent(&refs, HISTORY_REFS)? {
        if !create {
            return Ok(None);
        }
        refs.create_dir(HISTORY_REFS)?;
    }
    Ok(Some(disk::directory(&refs, HISTORY_REFS)?))
}

fn read_active(dir: &Dir) -> Result<Option<(Oid, Vec<u8>, Identity)>> {
    if disk::absent(dir, ACTIVE_REF)? {
        return Ok(None);
    }
    let (bytes, identity) = disk::read_identified(dir, ACTIVE_REF, 41)?;
    let value = std::str::from_utf8(&bytes)?;
    let id = value
        .strip_suffix('\n')
        .filter(|id| format::hex(id, 40))
        .ok_or("Invalid active history reference.")?;
    Ok(Some((Oid::from_str(id)?, bytes, identity)))
}

fn valid_ref(dir: &Dir, id: Oid) -> Result<bool> {
    let name = id.to_string();
    if disk::absent(dir, &name)? {
        return Ok(false);
    }
    Ok(disk::read(dir, &name, 41)? == format!("{id}\n").as_bytes())
}

fn is_retained(layout: &Layout, id: Oid) -> Result<bool> {
    match refs(layout, false)? {
        Some(dir) => valid_ref(&dir, id),
        None => Ok(false),
    }
}

pub(super) fn retain(layout: &Layout, id: Oid) -> Result<()> {
    let dir = refs(layout, true)?.ok_or("Could not open the project's history references.")?;
    if !valid_ref(&dir, id)? {
        let bytes = format!("{id}\n");
        Staged::temporary(&dir, bytes.as_bytes())?
            .publish_new(&id.to_string(), bytes.as_bytes())?;
    }
    Ok(())
}
