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
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, OnceLock, Weak,
    },
    time::Instant,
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
        Self::seeded(|_, title| {
            serde_json::json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":title}]}]}).to_string()
        })
    }

    pub(crate) fn seeded(document: impl Fn(usize, &str) -> String) -> Result<Self> {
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
        let edits = chapters
            .iter()
            .enumerate()
            .map(|(index, chapter)| ChapterEdit {
                id: chapter.id.clone(),
                document: document(index + 1, &chapter.title),
            })
            .collect();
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

#[derive(Clone, Default)]
pub(crate) struct ReadMetrics(Arc<ReadEvidence>);

#[derive(Default)]
struct ReadEvidence {
    reads: AtomicUsize,
    peak: AtomicUsize,
    cleanup: OnceLock<(Instant, Instant)>,
    failed: AtomicBool,
}

impl ReadMetrics {
    pub fn reads(&self) -> usize {
        self.0.reads.load(Ordering::Relaxed)
    }

    pub fn peak(&self) -> usize {
        self.0.peak.load(Ordering::Relaxed)
    }

    pub fn cleanup(&self) -> Option<(Instant, Instant)> {
        self.0.cleanup.get().copied()
    }

    pub fn failed(&self) -> bool {
        self.0.failed.load(Ordering::Relaxed)
    }
}

#[derive(Default)]
pub(crate) struct ReadPass {
    storage: storage::pinned::ReadPass,
    metrics: Option<ReadMetrics>,
}

impl ReadPass {
    pub fn new(metrics: Option<ReadMetrics>) -> Self {
        Self {
            storage: Default::default(),
            metrics,
        }
    }

    // Capture release before queueing. Only the blocking worker can certify removal.
    pub fn release(self) -> impl FnOnce() {
        let measurement = self.metrics.map(|metrics| (metrics, Instant::now()));
        move || {
            let Some((metrics, released)) = measurement else {
                return drop(self.storage);
            };
            match self.storage.close() {
                Some(Ok(())) => {
                    if metrics.0.cleanup.set((released, Instant::now())).is_err() {
                        metrics.0.failed.store(true, Ordering::Relaxed);
                    }
                }
                Some(Err(_)) => metrics.0.failed.store(true, Ordering::Relaxed),
                None => {}
            }
        }
    }
    #[cfg(test)]
    pub fn path(&self) -> Option<&std::path::Path> {
        self.storage.path()
    }

    pub fn read(&mut self, pin: &Pin, id: &str) -> Result<String> {
        if !pin.valid() {
            return Err("Closed opening".into());
        }
        pin.reads.fetch_add(1, Ordering::Relaxed);
        let Some(metrics) = &self.metrics else {
            return self.storage.chapter(&pin.mapping, id);
        };
        metrics.0.reads.fetch_add(1, Ordering::Relaxed);
        self.storage.chapter_observed(&pin.mapping, id, |bytes| {
            metrics.0.peak.fetch_max(bytes, Ordering::Relaxed);
        })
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
        self.measured_publication().unwrap()
    }

    // Compare every persisted byte, including refs, loose objects and the index, around analysis.
    pub fn contents(&self) -> Result<std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>> {
        self.collect_files(|_| true)
    }
}

impl Sample {
    pub fn measured_publication(&self) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
        let root = self.root.path().join(TITLE);
        let git = root.join(".git");
        let index = git.join("index");
        let main = git.join("refs/heads/main");
        let files =
            self.collect_files(|path| !path.starts_with(&git) || path == index || path == main)?;
        if !files.contains_key(&index)
            || !files.contains_key(&main)
            || !files.contains_key(&root.join("project.json"))
        {
            return Err("Incomplete fixture publication".into());
        }
        let chapters = root.join("chapters");
        let count = files
            .keys()
            .filter(|path| path.parent() == Some(&chapters))
            .count();
        if count != 100 {
            return Err("Unexpected published chapter count".into());
        }
        Ok(files)
    }

    fn collect_files(&self, include: impl Fn(&Path) -> bool) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
        let mut files = BTreeMap::new();
        let mut directories = vec![self.root.path().join(TITLE)];
        while let Some(path) = directories.pop() {
            for entry in std::fs::read_dir(path)? {
                let entry = entry?;
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    directories.push(entry.path());
                } else if kind.is_file() {
                    let path = entry.path();
                    if include(&path) {
                        let bytes = std::fs::read(&path)?;
                        files.insert(path, bytes);
                    }
                } else {
                    return Err("Unexpected fixture entry".into());
                }
            }
        }
        Ok(files)
    }
}

#[cfg(test)]
mod measurement_tests {
    use super::*;

    #[test]
    fn peak_tracks_largest_loose_copy_and_cleanup_waits_for_removal() -> Result<()> {
        let sample = Sample::create()?;
        let before = sample.measured_publication()?;
        let opening = sample.open()?;
        let pin = opening.pin(&sample.seed)?;
        let metrics = ReadMetrics::default();
        let mut pass = ReadPass::new(Some(metrics.clone()));
        assert_eq!(metrics.peak(), 0);
        assert!(pass.path().is_none());
        let objects = sample.root.path().join(TITLE).join(".git/objects");
        let mut peak = 0;
        for id in [
            &sample.chapter_ids[99],
            &sample.initial,
            &sample.chapter_ids[0],
        ] {
            let oid = pin.mapping.chapters[id].to_string();
            let source = objects.join(&oid[..2]).join(&oid[2..]);
            peak = peak.max(std::fs::metadata(source)?.len() as usize);
            pass.read(&pin, id)?;
            assert_eq!(metrics.peak(), peak);
        }
        let path = pass.path().unwrap().to_owned();
        let start = Instant::now();
        let cleanup = pass.release();
        let queued = Instant::now();
        assert!(path.is_dir());
        assert_eq!(metrics.cleanup(), None);
        std::thread::spawn(cleanup).join().unwrap();
        let (released, removed) = metrics.cleanup().unwrap();
        assert!(start <= released && released <= queued && queued <= removed);
        assert!(!path.try_exists()?);
        assert!(!metrics.failed());
        assert_eq!(before, sample.measured_publication()?);
        Ok(())
    }

    #[test]
    fn incomplete_publication_is_an_error() -> Result<()> {
        let sample = Sample::create()?;
        let root = sample.root.path().join(TITLE);
        let chapter = root
            .join("chapters")
            .join(format!("{}.json", sample.initial));
        std::fs::remove_file(chapter)?;
        assert!(sample.measured_publication().is_err());
        Ok(())
    }
}
