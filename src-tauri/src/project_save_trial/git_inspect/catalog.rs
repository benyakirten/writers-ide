use std::{path::Path, sync::Arc, time::Instant};

use serde::{Deserialize, Serialize};
use tauri::{State, WebviewWindow};
use tokio::sync::{Mutex, OwnedMutexGuard};

use super::super::{validate_document, validate_outline};
use super::{
    ambient_authority, checked_directory, decode_outline, directory_id, objects::SnapshotObjects,
    pick_folder, read_small_file, Backend, Dir, TrialMode, TrialResult, MARKER, MARKER_CONTENTS,
};

pub(in crate::project_save_trial) const FLAG: &str =
    "Object.defineProperty(window, '__writersIdeGitCatalogTrial', { value: true });";

#[derive(Clone, Default)]
pub(in crate::project_save_trial) struct Session(Arc<Mutex<Option<Catalog>>>);

impl Session {
    fn access(&self) -> Result<OwnedMutexGuard<Option<Catalog>>, String> {
        Arc::clone(&self.0)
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
    snapshot: SnapshotObjects,
}

impl Catalog {
    pub(super) fn open(folder: &Path) -> TrialResult<(Self, CatalogReport)> {
        let start = Instant::now();
        let source = checked_directory(folder)?;
        let root = Dir::open_ambient_dir(&source, ambient_authority())?;
        let marker = read_small_file(&root, MARKER, MARKER_CONTENTS.len());
        if !marker.is_ok_and(|marker| marker == MARKER_CONTENTS) {
            return Err("This folder is not a marked WIDE Git sample.".into());
        }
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
        Ok((Self { snapshot }, report))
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
    let guard = session.access()?;
    tauri::async_runtime::spawn_blocking(move || {
        let catalog = guard.as_ref().ok_or("No Git catalog is open.")?;
        catalog.read(chapter).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}
