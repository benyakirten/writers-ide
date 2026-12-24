use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use serde::{Deserialize, Serialize};
use tauri::{State, WebviewWindow};
use tokio::sync::{Mutex, OwnedMutexGuard};

use super::super::{validate_document, validate_outline};
use super::{
    ambient_authority, checked_directory, decode_outline, directory_id,
    objects::{loose_heads, read_main, SnapshotObjects, INDEX, INDEX_LIMIT},
    open_dir, pick_folder, read_small_file, visible_differences, Backend, Difference, Dir, Opened,
    Report, TrialMode, TrialResult, MARKER, MARKER_CONTENTS,
};

pub(in crate::project_save_trial) const FLAG: &str =
    "Object.defineProperty(window, '__writersIdeGitCatalogTrial', { value: true });";
pub(in crate::project_save_trial) const EDIT_FLAG: &str =
    "Object.defineProperty(window, '__writersIdeGitCatalogEditTrial', { value: true });";

#[derive(Clone, Default)]
pub(in crate::project_save_trial) struct Session {
    catalog: Arc<Mutex<Option<Catalog>>>,
    verification: Arc<Mutex<()>>,
    editor: Option<super::Session>,
}

impl Session {
    pub(in crate::project_save_trial) fn with_editing() -> Self {
        Self {
            editor: Some(super::Session::new(Backend::Embedded)),
            ..Self::default()
        }
    }

    pub(super) fn editor(&self) -> Result<&super::Session, String> {
        self.editor
            .as_ref()
            .ok_or_else(|| "This Git catalog does not allow editing.".into())
    }
    fn access(&self) -> Result<OwnedMutexGuard<Option<Catalog>>, String> {
        Arc::clone(&self.catalog)
            .try_lock_owned()
            .map_err(|_| "A Git catalog operation is already in progress.".into())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::project_save_trial) struct CatalogReport {
    pub(super) commit: String,
    pub(super) outline: String,
    pub(super) read_ms: f64,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::project_save_trial) enum Chapter {
    ChapterFive,
    ChapterSix,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::project_save_trial) struct ChapterReport {
    pub(super) document: String,
    pub(super) read_ms: f64,
}

pub(super) struct Catalog {
    source: PathBuf,
    source_id: (u64, u64),
    snapshot: SnapshotObjects,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::project_save_trial) struct VerificationReport {
    pub(super) commit: String,
    pub(super) elapsed_ms: f64,
    pub(super) outcome: VerificationOutcome,
}

#[derive(Serialize)]
#[serde(
    tag = "status",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub(super) enum VerificationOutcome {
    Verified,
    DifferencesFound {
        files: Vec<Difference>,
        index_matches: bool,
    },
    CheckInterrupted {
        reason: String,
    },
}

pub(super) struct VerificationTarget {
    source: PathBuf,
    source_id: (u64, u64),
    commit: String,
}

struct SourceState {
    root: Dir,
    git_id: (u64, u64),
    heads_id: (u64, u64),
    index: Vec<u8>,
}

impl Catalog {
    pub(super) fn open(folder: &Path) -> TrialResult<(Self, CatalogReport)> {
        let start = Instant::now();
        let source = checked_directory(folder)?;
        let root = Dir::open_ambient_dir(&source, ambient_authority())?;
        verify_marker(&root)?;
        let source_id = directory_id(&root)?;
        let snapshot = SnapshotObjects::open(&root, source_id, Backend::Embedded)?;
        let manifest = snapshot.read_manifest()?;
        let outline = decode_outline(&manifest)?;
        validate_outline(&outline)?;
        let report = CatalogReport {
            commit: snapshot.commit.clone(),
            outline,
            read_ms: start.elapsed().as_secs_f64() * 1000.0,
        };
        Ok((
            Self {
                source,
                source_id,
                snapshot,
            },
            report,
        ))
    }

    pub(super) fn read(&self, chapter: Chapter) -> TrialResult<ChapterReport> {
        let start = Instant::now();
        let [five, six] = self.snapshot.chapter_ids()?;
        let id = match chapter {
            Chapter::ChapterFive => five,
            Chapter::ChapterSix => six,
        };
        let bytes = self.snapshot.read_body(&id)?;
        let document = String::from_utf8(bytes)?;
        validate_document(&document)?;
        let read_ms = start.elapsed().as_secs_f64() * 1000.0;
        Ok(ChapterReport { document, read_ms })
    }

    pub(super) fn verification_target(&self) -> VerificationTarget {
        VerificationTarget {
            source: self.source.clone(),
            source_id: self.source_id,
            commit: self.snapshot.commit.clone(),
        }
    }
}

fn verify_marker(root: &Dir) -> TrialResult<()> {
    let marker = read_small_file(root, MARKER, MARKER_CONTENTS.len());
    if !marker.is_ok_and(|marker| marker == MARKER_CONTENTS) {
        return Err("This folder is not a marked WIDE Git sample.".into());
    }
    Ok(())
}

fn require_unlocked(dir: &Dir, lock: &str) -> TrialResult<()> {
    match dir.symlink_metadata(lock) {
        Ok(_) => Err(format!("Git lock {lock} is present. Nothing was changed.").into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

impl SourceState {
    fn capture(target: &VerificationTarget) -> TrialResult<Self> {
        let source = checked_directory(&target.source)?;
        let root = Dir::open_ambient_dir(&source, ambient_authority())?;
        if directory_id(&root)? != target.source_id {
            return Err("The original Git sample folder was replaced.".into());
        }
        verify_marker(&root)?;
        let git = open_dir(&root, ".git")?;
        let heads = loose_heads(&git)?;
        let head = b"ref: refs/heads/main\n";
        if read_small_file(&git, "HEAD", head.len())? != head {
            return Err("The Git sample no longer uses the fixed main branch.".into());
        }
        require_unlocked(&heads, "main.lock")?;
        require_unlocked(&git, "index.lock")?;
        let index = read_small_file(&git, INDEX, INDEX_LIMIT)?;
        let git_id = directory_id(&git)?;
        let heads_id = directory_id(&heads)?;
        if read_main(&heads)? != target.commit {
            return Err(
                "Saved main changed. Restart the trial to check the newer revision.".into(),
            );
        }
        Ok(Self {
            root,
            git_id,
            heads_id,
            index,
        })
    }
}

impl VerificationTarget {
    pub(super) fn enable_editing(&self) -> TrialResult<(Opened, Report)> {
        let (editable, report) =
            super::edit::Editable::open_pinned(&self.source, &self.commit, self.source_id)?;
        Ok((Opened::Editable(editable), report))
    }

    pub(super) fn run(self, before_recheck: impl FnOnce()) -> VerificationReport {
        let start = Instant::now();
        let outcome = self.compare(before_recheck).unwrap_or_else(|error| {
            VerificationOutcome::CheckInterrupted {
                reason: error.to_string(),
            }
        });
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        VerificationReport {
            commit: self.commit,
            elapsed_ms,
            outcome,
        }
    }

    fn compare(&self, before_recheck: impl FnOnce()) -> TrialResult<VerificationOutcome> {
        let original = SourceState::capture(self)?;
        // Verification has its own scratch store, so it can run beside a chapter read.
        let snapshot = SnapshotObjects::open(&original.root, self.source_id, Backend::Embedded)?;
        if snapshot.commit != self.commit {
            return Err(
                "Saved main changed. Restart the trial to check the newer revision.".into(),
            );
        }
        let manifest = snapshot.read_manifest()?;
        let [five, six] = snapshot.chapter_ids()?;
        let chapter_five = String::from_utf8(snapshot.read_body(&five)?)?;
        let chapter_six = String::from_utf8(snapshot.read_body(&six)?)?;
        validate_document(&chapter_five)?;
        validate_document(&chapter_six)?;
        let files = visible_differences(&original.root, &manifest, &chapter_five, &chapter_six)?;
        let index_matches = snapshot.index_matches(&original.index)?;

        before_recheck();
        let current = SourceState::capture(self)?;
        if current.git_id != original.git_id || current.heads_id != original.heads_id {
            return Err("Git metadata was replaced during the check.".into());
        }
        if current.index != original.index {
            return Err("The Git staging index changed during the check.".into());
        }
        let current_files =
            visible_differences(&current.root, &manifest, &chapter_five, &chapter_six)?;
        if current_files != files {
            return Err("Visible Git sample files changed during the check.".into());
        }
        if files.is_empty() && index_matches {
            Ok(VerificationOutcome::Verified)
        } else {
            Ok(VerificationOutcome::DifferencesFound {
                files,
                index_matches,
            })
        }
    }
}

#[tauri::command]
pub(in crate::project_save_trial) async fn project_save_trial_git_catalog_open(
    window: WebviewWindow,
    state: State<'_, TrialMode>,
) -> Result<Option<CatalogReport>, String> {
    let TrialMode::GitCatalog(session) = state.inner() else {
        return Err("This operation requires the read-only Git catalog phase.".into());
    };
    let guard = session.access()?;
    if guard.is_some() {
        return Err("A Git catalog is already open. Restart the trial to open another.".into());
    }
    let (mut guard, folder) = pick_folder(window, guard, "Open a WIDE Git sample catalog").await?;
    let Some(folder) = folder else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        let (catalog, report) = Catalog::open(&folder)
            .map_err(|error| format!("Cannot open the Git catalog: {error}"))?;
        *guard = Some(catalog);
        Ok(Some(report))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(in crate::project_save_trial) async fn project_save_trial_git_catalog_chapter(
    state: State<'_, TrialMode>,
    chapter: Chapter,
) -> Result<ChapterReport, String> {
    let TrialMode::GitCatalog(session) = state.inner() else {
        return Err("This operation requires the read-only Git catalog phase.".into());
    };
    let guard = Arc::clone(&session.catalog).lock_owned().await;
    tauri::async_runtime::spawn_blocking(move || {
        let catalog = guard.as_ref().ok_or("No Git catalog is open.")?;
        catalog.read(chapter).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(in crate::project_save_trial) async fn project_save_trial_git_catalog_verify(
    state: State<'_, TrialMode>,
) -> Result<VerificationReport, String> {
    let TrialMode::GitCatalog(session) = state.inner() else {
        return Err("This operation requires the read-only Git catalog phase.".into());
    };
    let verification = Arc::clone(&session.verification)
        .try_lock_owned()
        .map_err(|_| "A Git catalog check is already in progress.")?;
    let target = {
        let guard = session.catalog.lock().await;
        let catalog = guard.as_ref().ok_or("No Git catalog is open.")?;
        catalog.verification_target()
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _verification = verification;
        target.run(|| {})
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub(in crate::project_save_trial) async fn project_save_trial_git_catalog_enable_editing(
    state: State<'_, TrialMode>,
) -> Result<Report, String> {
    let TrialMode::GitCatalog(session) = state.inner() else {
        return Err("This operation requires the Git catalog editing phase.".into());
    };
    let mut edit_guard = session.editor()?.access()?;
    if edit_guard.is_some() {
        return Err("An editable Git sample is already open.".into());
    }
    let target = {
        let guard = session.catalog.lock().await;
        let catalog = guard.as_ref().ok_or("No Git catalog is open.")?;
        catalog.verification_target()
    };
    tauri::async_runtime::spawn_blocking(move || {
        let (opened, report) = target.enable_editing().map_err(|error| error.to_string())?;
        *edit_guard = Some(opened);
        Ok(report)
    })
    .await
    .map_err(|error| error.to_string())?
}
