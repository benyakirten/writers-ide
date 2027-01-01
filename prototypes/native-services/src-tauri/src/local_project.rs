//! Only the native fixture creates project paths. No command accepts a directory or object ID.
#[allow(dead_code, unused_imports, unexpected_cfgs)]
#[path = "."]
mod storage {
    include!("../../../../src-tauri/src/local_project/storage.rs");

    #[cfg(test)]
    #[path = "record_contention.rs"]
    mod record_contention;

    // Desktop storage includes this helper only in tests. Opt in here, not in the app.
    #[cfg(not(test))]
    #[path = "../../../../src-tauri/src/local_project/storage/pinned.rs"]
    pub(super) mod pinned;

    // Keep the desktop format module private while sharing its validators with capture.
    pub(crate) mod validation {
        use super::{format, Chapter, Result};

        pub(crate) const MAX_CHAPTERS: usize = format::MAX_CHAPTERS;

        pub(crate) fn hex(value: &str, len: usize) -> bool {
            format::hex(value, len)
        }

        pub(crate) fn outline(chapters: impl serde::Serialize) -> Result<()> {
            let chapters: Vec<Chapter> = crate::local_project::convert(chapters)?;
            format::outline(&chapters)
        }
    }
}

pub(crate) use storage::validation;

use git2::Oid;
use serde::{de::DeserializeOwned, Serialize};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Weak,
};
use storage::{Chapter, ChapterEdit, Project, Result};
use tempfile::TempDir;

const TITLE: &str = "Manuscript";

// Use the desktop serde contracts without exposing storage types across the fixture boundary.
fn convert<T: DeserializeOwned>(value: impl Serialize) -> Result<T> {
    Ok(serde_json::from_value(serde_json::to_value(value)?)?)
}

pub(crate) struct Sample {
    root: TempDir,
    pub seed: String,
    pub initial: String,
    pub chapter_ids: Vec<String>,
    seed_file: String,
}

impl Sample {
    pub fn create() -> Result<Self> {
        let root = tempfile::tempdir()?;
        let parent = root.path().canonicalize()?;
        let mut project = Project::create(&parent, TITLE)?;
        let base = project.history_summary();
        let mut chapters = base.chapters;
        chapters.extend((2..=100).map(|number| Chapter {
            id: format!("{number:032x}"),
            title: format!("Chapter {number}"),
        }));
        let initial = chapters[41].id.clone();
        let chapter_ids = chapters.iter().map(|chapter| chapter.id.clone()).collect();
        let edits = chapters.iter().map(|chapter| ChapterEdit {
            id: chapter.id.clone(),
            document: serde_json::json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":chapter.title}]}]}).to_string(),
        }).collect();
        project.record_history_with_caret(base.commit.clone(), chapters, edits, &[], None)?;
        let current = project.history_summary().commit;
        let receipt = project.save_history("seed".into(), base.commit, current)?;
        if !receipt.visible_files_current || !receipt.index_current {
            return Err("Incomplete seed publication".into());
        }
        let mut sample = Self {
            root,
            seed: receipt.commit,
            initial,
            chapter_ids,
            seed_file: String::new(),
        };
        sample.seed_file = sample.published_chapter()?;
        Ok(sample)
    }

    pub fn open(&self) -> Result<Opening> {
        let path = self.root.path().canonicalize()?.join(TITLE);
        let project = Project::open_history(&path)?;
        let objects = project.analysis_objects()?;
        let mut scope = [0; 16];
        getrandom::fill(&mut scope).map_err(|_| "No opening identity")?;
        Ok(Opening {
            project,
            objects,
            scope,
            reads: Arc::default(),
            live: Arc::new(()),
        })
    }

    pub fn publication_unchanged(&self) -> bool {
        self.published_chapter()
            .is_ok_and(|file| file == self.seed_file)
    }

    pub fn published_chapter(&self) -> Result<String> {
        let path = self
            .root
            .path()
            .join(TITLE)
            .join("chapters")
            .join(format!("{}.json", self.initial));
        Ok(std::fs::read_to_string(path)?)
    }

    pub fn cleanup(self) -> Result<()> {
        self.root.close()?;
        Ok(())
    }
}

pub(crate) struct Opening {
    project: Project,
    objects: Arc<storage::pinned::Objects>,
    scope: [u8; 16],
    reads: Arc<AtomicUsize>,
    live: Arc<()>,
}

impl Opening {
    pub fn summary<T: DeserializeOwned>(&self) -> Result<T> {
        convert(self.project.history_summary())
    }
    pub fn chapter(&self, id: &str) -> Result<String> {
        self.project.chapter(id)
    }
    pub fn record<T: DeserializeOwned>(
        &mut self,
        base: String,
        chapters: impl Serialize,
        edits: impl Serialize,
        retired: &[String],
        caret: impl Serialize,
    ) -> Result<T> {
        let revision = self.project.record_history_with_caret(
            base,
            convert(chapters)?,
            convert(edits)?,
            retired,
            convert(caret)?,
        )?;
        convert(revision)
    }
    pub fn navigate<T: DeserializeOwned>(
        &mut self,
        base: &str,
        direction: impl Serialize,
        loaded: Vec<String>,
    ) -> Result<T> {
        let visit = self
            .project
            .move_history(base, convert(direction)?, loaded)?;
        convert(visit)
    }
    pub fn pin(&self, expected: &str) -> Result<Pin> {
        let mapping = self.project.pin(&self.objects, Oid::from_str(expected)?)?;
        Ok(Pin {
            mapping: Arc::new(mapping),
            scope: self.scope,
            reads: self.reads.clone(),
            live: Arc::downgrade(&self.live),
        })
    }
    pub fn reads(&self) -> usize {
        self.reads.load(Ordering::Relaxed)
    }
}

#[derive(Clone)]
pub(crate) struct Pin {
    mapping: Arc<storage::pinned::Pin>,
    pub scope: [u8; 16],
    live: Weak<()>,
    reads: Arc<AtomicUsize>,
}

impl Pin {
    pub fn valid(&self) -> bool {
        self.live.strong_count() != 0
    }
    pub fn chapters<T: DeserializeOwned>(&self) -> Result<T> {
        convert(&self.mapping.outline)
    }
    pub fn identity(&self, id: &str) -> Option<&[u8]> {
        self.mapping.chapters.get(id).map(Oid::as_bytes)
    }
    pub fn read(&self, id: &str) -> Result<String> {
        if !self.valid() {
            return Err("Closed opening".into());
        }
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.mapping.chapter(id)
    }
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct ReadPass(storage::pinned::ReadPass);

#[cfg(test)]
impl ReadPass {
    pub fn path(&self) -> Option<&std::path::Path> {
        self.0.path()
    }

    pub fn read(&mut self, pin: &Pin, id: &str) -> Result<String> {
        if !pin.valid() {
            return Err("Closed opening".into());
        }
        pin.reads.fetch_add(1, Ordering::Relaxed);
        self.0.chapter(&pin.mapping, id)
    }
}

pub(crate) fn pending_identity(document: &[u8]) -> Result<Vec<u8>> {
    Ok(storage::pinned::pending_blob(document)?.as_bytes().to_vec())
}

#[cfg(test)]
impl Opening {
    pub fn update_files(&mut self, published: &str, active: &str) -> Result<()> {
        self.project
            .save_history("update".into(), published.into(), active.into())?;
        Ok(())
    }
}

#[cfg(test)]
impl Sample {
    pub fn change_visible_chapter(&self, document: &str) -> Result<()> {
        let path = self
            .root
            .path()
            .join(TITLE)
            .join("chapters")
            .join(format!("{}.json", self.initial));
        Ok(std::fs::write(path, document)?)
    }

    // The writer adds loose objects and changes private history refs, not the publication.
    pub fn publication(&self) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
        let mut files = self.contents().unwrap();
        files.retain(|path, _| {
            path.ends_with(".git/index")
                || path.ends_with(".git/refs/heads/main")
                || !path.iter().any(|part| part == ".git")
        });
        assert!(files.keys().any(|path| path.ends_with(".git/index")));
        assert!(files
            .keys()
            .any(|path| path.ends_with(".git/refs/heads/main")));
        assert!(files.keys().any(|path| path.ends_with("project.json")));
        assert_eq!(
            files
                .keys()
                .filter(|path| path.parent().unwrap().ends_with("chapters"))
                .count(),
            100
        );
        files
    }

    // Compare every persisted byte, including refs, loose objects and the index, around analysis.
    pub fn contents(&self) -> Result<std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>> {
        let mut files = std::collections::BTreeMap::new();
        let mut directories = vec![self.root.path().join(TITLE)];
        while let Some(path) = directories.pop() {
            for entry in std::fs::read_dir(path)? {
                let entry = entry?;
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    directories.push(entry.path());
                } else if kind.is_file() {
                    files.insert(entry.path(), std::fs::read(entry.path())?);
                } else {
                    return Err("Unexpected fixture entry".into());
                }
            }
        }
        Ok(files)
    }
}
