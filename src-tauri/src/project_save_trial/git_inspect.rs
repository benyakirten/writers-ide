use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

#[cfg(unix)]
use cap_fs_ext::OpenOptionsSyncExt;
use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, File, Metadata, OpenOptions},
};
use serde::{Deserialize, Serialize};
use tauri::{State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tokio::sync::{oneshot, Mutex, OwnedMutexGuard};

use super::{checked_directory, validate_project, TrialMode, TrialResult, DOCUMENT_LIMIT};

#[cfg(feature = "git2-package-trial")]
pub(super) mod catalog;
mod edit;
mod objects;
pub(super) use objects::Backend;
#[cfg(test)]
mod tests;

pub(super) const FLAG: &str =
    "Object.defineProperty(window, '__writersIdeGitInspectTrial', { value: true });";
pub(super) const EDIT_FLAG: &str =
    "Object.defineProperty(window, '__writersIdeGitEditTrial', { value: true });";
const MARKER: &str = ".wide-git-sample";
const MARKER_CONTENTS: &[u8] = b"wide-git-inspect-sample-v1\n";
const COPY_FOLDER: &str = "WIDE Saved Revision";
#[cfg(feature = "git2-package-trial")]
const RECOVERED_FOLDER: &str = "WIDE Recovered Project";
#[cfg(feature = "git2-package-trial")]
const FRESH_HISTORY_FOLDER: &str = "WIDE Fresh History Project";
const MANIFEST: &str = "project.json";
const CHAPTERS: &str = "chapters";
const FIVE: &str = "chapter-five.json";
const SIX: &str = "chapter-six.json";
const FIVE_PATH: &str = "chapters/chapter-five.json";
const SIX_PATH: &str = "chapters/chapter-six.json";
const MANIFEST_LIMIT: usize = 4096;

type SessionGuard = OwnedMutexGuard<Option<Opened>>;

// The first successfully opened sample stays active until restart.
#[derive(Clone, Default)]
pub(super) struct Session {
    sample: Arc<Mutex<Option<Opened>>>,
    backend: Backend,
}

enum Opened {
    Inspected(Inspected),
    #[cfg(feature = "git2-package-trial")]
    Recovery {
        snapshot: Inspected,
        commit: String,
    },
    Editable(edit::Editable),
}

impl Opened {
    fn copy_to(&self, parent: &Path) -> TrialResult<()> {
        match self {
            Self::Inspected(snapshot) => snapshot.copy_to(parent),
            #[cfg(feature = "git2-package-trial")]
            Self::Recovery { snapshot, .. } => snapshot.copy_to(parent),
            Self::Editable(sample) => sample.copy_to(parent),
        }
    }

    #[cfg(feature = "git2-package-trial")]
    fn recover_to(&self, parent: &Path) -> TrialResult<()> {
        let Self::Recovery { snapshot, commit } = self else {
            return Err("No read-only recovery sample is open.".into());
        };
        snapshot.recover_to(parent, commit)
    }

    #[cfg(feature = "git2-package-trial")]
    fn copy_without_history_to(&self, parent: &Path) -> TrialResult<()> {
        let Self::Recovery { snapshot, .. } = self else {
            return Err("No read-only recovery sample is open.".into());
        };
        snapshot.copy_without_history_to(parent)
    }
}

fn access_git(state: &TrialMode) -> Result<(SessionGuard, Option<Backend>), String> {
    match state {
        TrialMode::GitEdit(session) => Ok((session.access()?, Some(session.backend))),
        #[cfg(feature = "git2-package-trial")]
        TrialMode::GitCatalog(catalog) => {
            let session = catalog.editor()?;
            Ok((session.access()?, Some(session.backend)))
        }
        _ => Ok((state.git_inspect()?.access()?, None)),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Report {
    commit: String,
    outline: String,
    chapter_five: String,
    chapter_six: String,
    differences: Vec<Difference>,
    #[cfg(feature = "git2-package-trial")]
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery: Option<ReadOnlyRecovery>,
}

#[cfg(feature = "git2-package-trial")]
#[derive(Serialize)]
struct ReadOnlyRecovery {
    locks: Vec<RecoveryLock>,
}

#[cfg(feature = "git2-package-trial")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum RecoveryLock {
    Branch,
    Index,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct Difference {
    path: &'static str,
    kind: DifferenceKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum DifferenceKind {
    Changed,
    Missing,
    NotAFile,
}

struct Inspected {
    source: PathBuf,
    source_id: (u64, u64),
    manifest: Vec<u8>,
    chapter_five: String,
    chapter_six: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    chapters: [Chapter; 2],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chapter {
    id: String,
    title: String,
    path: String,
}

fn decode_outline(manifest: &[u8]) -> TrialResult<String> {
    let manifest: Manifest = serde_json::from_slice(manifest)?;
    for chapter in &manifest.chapters {
        let expected = match chapter.id.as_str() {
            "chapter-five" => ("Chapter Five", FIVE_PATH),
            "chapter-six" => ("Chapter Six", SIX_PATH),
            _ => return Err("Unexpected chapter ID in project.json.".into()),
        };
        if (chapter.title.as_str(), chapter.path.as_str()) != expected {
            return Err("Unexpected chapter title or path in project.json.".into());
        }
    }
    let ids = manifest.chapters.map(|chapter| chapter.id);
    Ok(serde_json::to_string(&ids)?)
}

impl Session {
    pub(super) fn new(backend: Backend) -> Self {
        Self {
            backend,
            ..Self::default()
        }
    }

    fn access(&self) -> Result<SessionGuard, String> {
        Arc::clone(&self.sample)
            .try_lock_owned()
            .map_err(|_| "A Git sample operation is already in progress.".into())
    }
}

async fn pick_folder<G: Send + 'static>(
    window: WebviewWindow,
    guard: G,
    title: &'static str,
) -> Result<(G, Option<PathBuf>), String> {
    let (sender, receiver) = oneshot::channel();
    let parent = window.clone();
    window
        .run_on_main_thread(move || {
            parent
                .dialog()
                .file()
                .set_title(title)
                .set_parent(&parent)
                .pick_folder(move |folder| {
                    // Keep the operation admitted until the physical picker closes.
                    let _ = sender.send((guard, folder));
                });
        })
        .map_err(|error| error.to_string())?;
    let (guard, folder) = receiver
        .await
        .map_err(|_| "The folder picker did not finish.")?;
    match folder {
        Some(FilePath::Path(path)) => Ok((guard, Some(path))),
        Some(_) => Err("Choose a local filesystem folder.".into()),
        None => Ok((guard, None)),
    }
}

#[tauri::command]
pub(super) async fn project_save_trial_git_open(
    window: WebviewWindow,
    state: State<'_, TrialMode>,
) -> Result<Option<Report>, String> {
    let (guard, backend) = access_git(&state)?;
    if guard.is_some() {
        return Err("A Git sample is already open. Restart the trial to open another.".into());
    }
    let (mut guard, folder) = pick_folder(window, guard, "Open a WIDE Git sample folder").await?;
    let Some(folder) = folder else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        let (sample, report) = if let Some(backend) = backend {
            edit::Editable::open_workspace(&folder, backend)
                .map_err(|error| format!("Cannot open the Git sample for editing: {error}"))?
        } else {
            let (snapshot, report) = inspect(&folder)
                .map_err(|error| format!("Cannot inspect the Git sample: {error}"))?;
            (Opened::Inspected(snapshot), report)
        };
        *guard = Some(sample);
        Ok(Some(report))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(super) async fn project_save_trial_git_copy(
    window: WebviewWindow,
    state: State<'_, TrialMode>,
) -> Result<bool, String> {
    let (guard, _) = access_git(&state)?;
    if guard.is_none() {
        return Err("No Git sample is open.".into());
    }
    let (guard, folder) = pick_folder(
        window,
        guard,
        "Choose a parent folder for WIDE Saved Revision",
    )
    .await?;
    let Some(folder) = folder else {
        return Ok(false);
    };
    tauri::async_runtime::spawn_blocking(move || {
        let sample = guard.as_ref().ok_or("No Git sample is open.")?;
        sample.copy_to(&folder).map_err(|error| error.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(feature = "git2-package-trial")]
#[tauri::command]
async fn project_save_trial_git_recover(
    window: WebviewWindow,
    state: State<'_, TrialMode>,
) -> Result<bool, String> {
    pick_editable_copy(window, &state, EditableCopy::PreserveHistory).await
}

#[cfg(feature = "git2-package-trial")]
#[tauri::command]
async fn project_save_trial_git_copy_without_history(
    window: WebviewWindow,
    state: State<'_, TrialMode>,
) -> Result<bool, String> {
    pick_editable_copy(window, &state, EditableCopy::FreshHistory).await
}

#[cfg(feature = "git2-package-trial")]
enum EditableCopy {
    PreserveHistory,
    FreshHistory,
}

#[cfg(feature = "git2-package-trial")]
async fn pick_editable_copy(
    window: WebviewWindow,
    state: &TrialMode,
    kind: EditableCopy,
) -> Result<bool, String> {
    let (guard, backend) = access_git(state)?;
    if backend != Some(Backend::Embedded) || !matches!(*guard, Some(Opened::Recovery { .. })) {
        return Err("Editable recovery requires a read-only recovery sample.".into());
    }
    let title = match kind {
        EditableCopy::PreserveHistory => "Choose a parent folder for WIDE Recovered Project",
        EditableCopy::FreshHistory => "Choose a parent folder for WIDE Fresh History Project",
    };
    let (guard, parent) = pick_folder(window, guard, title).await?;
    let Some(parent) = parent else {
        return Ok(false);
    };
    tauri::async_runtime::spawn_blocking(move || {
        let sample = guard.as_ref().ok_or("No Git sample is open.")?;
        let result = match kind {
            EditableCopy::PreserveHistory => sample.recover_to(&parent),
            EditableCopy::FreshHistory => sample.copy_without_history_to(&parent),
        };
        result.map_err(|error| error.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|error| error.to_string())?
}

pub(super) fn edit_handler(
) -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        project_save_trial_git_open,
        project_save_trial_git_copy,
        #[cfg(feature = "git2-package-trial")]
        project_save_trial_git_recover,
        #[cfg(feature = "git2-package-trial")]
        project_save_trial_git_copy_without_history,
        project_save_trial_git_save,
        project_save_trial_git_check_save,
    ]
}

#[cfg(feature = "git2-package-trial")]
pub(super) fn catalog_edit_handler(
) -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        catalog::project_save_trial_git_catalog_open,
        catalog::project_save_trial_git_catalog_chapter,
        catalog::project_save_trial_git_catalog_verify,
        catalog::project_save_trial_git_catalog_enable_editing,
        project_save_trial_git_copy,
        project_save_trial_git_save,
        project_save_trial_git_check_save,
    ]
}

fn edit_session(state: &TrialMode) -> Result<&Session, String> {
    match state {
        TrialMode::GitEdit(session) => Ok(session),
        #[cfg(feature = "git2-package-trial")]
        TrialMode::GitCatalog(catalog) => catalog.editor(),
        _ => Err("This project save trial command requires the Git edit phase.".into()),
    }
}

#[tauri::command(rename_all = "camelCase")]
async fn project_save_trial_git_save(
    state: State<'_, TrialMode>,
    attempt: String,
    base_commit: String,
    outline: String,
    chapter_five: String,
    chapter_six: String,
) -> Result<edit::SaveReceipt, String> {
    let mut guard = edit_session(&state)?.access()?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(Opened::Editable(sample)) = guard.as_mut() else {
            return Err("No editable Git sample is open.".into());
        };
        sample
            .save_attempt(attempt, base_commit, &outline, &chapter_five, &chapter_six)
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command(rename_all = "camelCase")]
async fn project_save_trial_git_check_save(
    state: State<'_, TrialMode>,
    attempt: String,
    base_commit: String,
) -> Result<Option<edit::SaveReceipt>, String> {
    let guard = edit_session(&state)?.access()?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(Opened::Editable(sample)) = guard.as_ref() else {
            return Err("No editable Git sample is open.".into());
        };
        sample
            .check_save(&attempt, &base_commit)
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

fn inspect(folder: &Path) -> TrialResult<(Inspected, Report)> {
    inspect_with_backend(folder, Backend::Command)
}

fn inspect_with_backend(folder: &Path, backend: Backend) -> TrialResult<(Inspected, Report)> {
    let source = checked_directory(folder)?;
    let root = Dir::open_ambient_dir(&source, ambient_authority())?;
    let marker = read_small_file(&root, MARKER, MARKER_CONTENTS.len());
    if !marker.is_ok_and(|marker| marker == MARKER_CONTENTS) {
        return Err("This folder is not a marked WIDE Git sample.".into());
    }

    let source_id = directory_id(&root)?;
    let (commit, files) = objects::read_snapshot(&root, source_id, backend)?;
    let chapter_five = String::from_utf8(files.chapter_five)?;
    let chapter_six = String::from_utf8(files.chapter_six)?;
    let outline = decode_outline(&files.manifest)?;
    validate_project(&outline, &chapter_five, &chapter_six)?;

    let differences = visible_differences(&root, &files.manifest, &chapter_five, &chapter_six)?;
    let report = Report {
        commit,
        outline,
        chapter_five: chapter_five.clone(),
        chapter_six: chapter_six.clone(),
        differences,
        #[cfg(feature = "git2-package-trial")]
        recovery: None,
    };
    let snapshot = Inspected {
        source,
        source_id,
        manifest: files.manifest,
        chapter_five,
        chapter_six,
    };
    Ok((snapshot, report))
}

fn visible_differences(
    root: &Dir,
    manifest: &[u8],
    chapter_five: &str,
    chapter_six: &str,
) -> TrialResult<Vec<Difference>> {
    let mut differences = Vec::new();
    let chapters = match root.symlink_metadata(CHAPTERS) {
        Ok(metadata) if metadata.is_dir() && !is_link(&metadata) => Ok(open_dir(root, CHAPTERS)?),
        Ok(_) => Err(DifferenceKind::NotAFile),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(DifferenceKind::Missing),
        Err(error) => return Err(error.into()),
    };
    for (file, path, expected) in [
        (FIVE, FIVE_PATH, chapter_five),
        (SIX, SIX_PATH, chapter_six),
    ] {
        let kind = match &chapters {
            Ok(chapters) => compare_file(chapters, file, expected.as_bytes())?,
            Err(kind) => Some(*kind),
        };
        if let Some(kind) = kind {
            differences.push(Difference { path, kind });
        }
    }
    if let Some(kind) = compare_file(root, MANIFEST, manifest)? {
        differences.push(Difference {
            path: MANIFEST,
            kind,
        });
    }
    Ok(differences)
}

fn compare_file(dir: &Dir, name: &str, expected: &[u8]) -> TrialResult<Option<DifferenceKind>> {
    match dir.symlink_metadata(name) {
        Ok(metadata) if !metadata.is_file() || is_link(&metadata) => {
            return Ok(Some(DifferenceKind::NotAFile));
        }
        Ok(metadata) if metadata.len() != expected.len() as u64 => {
            return Ok(Some(DifferenceKind::Changed));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Some(DifferenceKind::Missing));
        }
        Err(error) => return Err(error.into()),
    }
    let file = open_regular(dir, name)?;
    let actual = read_at_most(file, expected.len())?;
    Ok((actual != expected).then_some(DifferenceKind::Changed))
}

impl Inspected {
    fn outside_parent(&self, parent: &Path) -> TrialResult<Dir> {
        let parent = checked_directory(parent)?;
        let directory = Dir::open_ambient_dir(&parent, ambient_authority())?;
        if parent.starts_with(&self.source) || has_ancestor(&directory, self.source_id)? {
            return Err("Choose a destination outside the Git sample folder.".into());
        }
        Ok(directory)
    }

    fn fresh_folder(directory: &Dir, name: &str) -> TrialResult<()> {
        match directory.create_dir(name) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                return Err(format!("{name} already exists. Nothing was replaced.").into());
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }

    fn copy_to(&self, parent: &Path) -> TrialResult<()> {
        let directory = self.outside_parent(parent)?;
        Self::fresh_folder(&directory, COPY_FOLDER)?;
        self.write_copy(&directory).map_err(|error| {
            format!("Could not finish {COPY_FOLDER}: {error}. The new folder was left in place.")
                .into()
        })
    }

    fn write_copy(&self, parent: &Dir) -> TrialResult<()> {
        let copy = open_dir(parent, COPY_FOLDER)?;
        if has_ancestor(&copy, self.source_id)? {
            return Err("The new folder is inside the Git sample folder.".into());
        }
        self.write_saved_files(&copy)
    }

    fn write_saved_files(&self, folder: &Dir) -> TrialResult<()> {
        folder.create_dir(CHAPTERS)?;
        let chapters = open_dir(folder, CHAPTERS)?;
        write_new(&chapters, FIVE, self.chapter_five.as_bytes())?;
        write_new(&chapters, SIX, self.chapter_six.as_bytes())?;
        write_new(folder, MANIFEST, &self.manifest)
    }

    #[cfg(feature = "git2-package-trial")]
    fn recover_to(&self, parent: &Path, commit: &str) -> TrialResult<()> {
        let destination_parent = self.outside_parent(parent)?;
        let source = checked_directory(&self.source)?;
        let root = Dir::open_ambient_dir(&source, ambient_authority())?;
        if directory_id(&root)? != self.source_id
            || read_small_file(&root, MARKER, MARKER_CONTENTS.len())? != MARKER_CONTENTS
        {
            return Err("The original Git sample changed since it was opened.".into());
        }
        let history = objects::RecoveryHistory::prepare(&root, self.source_id, commit)?;
        if history.files.manifest != self.manifest
            || history.files.chapter_five != self.chapter_five.as_bytes()
            || history.files.chapter_six != self.chapter_six.as_bytes()
        {
            return Err("The saved commit no longer matches the inspected revision.".into());
        }
        self.publish_editable_copy(&destination_parent, RECOVERED_FOLDER, &history)
    }

    #[cfg(feature = "git2-package-trial")]
    fn copy_without_history_to(&self, parent: &Path) -> TrialResult<()> {
        let destination_parent = self.outside_parent(parent)?;
        let files = objects::Files {
            manifest: self.manifest.clone(),
            chapter_five: self.chapter_five.as_bytes().to_vec(),
            chapter_six: self.chapter_six.as_bytes().to_vec(),
        };
        let history = objects::RecoveryHistory::prepare_fresh(files, self.source_id)?;
        self.publish_editable_copy(&destination_parent, FRESH_HISTORY_FOLDER, &history)
    }

    #[cfg(feature = "git2-package-trial")]
    fn publish_editable_copy(
        &self,
        parent: &Dir,
        name: &str,
        history: &objects::RecoveryHistory,
    ) -> TrialResult<()> {
        Self::fresh_folder(parent, name)?;
        self.write_recovered(parent, name, history)
            .map_err(|error| {
                format!("Could not finish {name}: {error}. The new folder was left in place.")
                    .into()
            })
    }

    #[cfg(feature = "git2-package-trial")]
    fn write_recovered(
        &self,
        parent: &Dir,
        name: &str,
        history: &objects::RecoveryHistory,
    ) -> TrialResult<()> {
        let folder = open_dir(parent, name)?;
        if has_ancestor(&folder, self.source_id)? {
            return Err("The new folder is inside the Git sample folder.".into());
        }
        history.write_repository(&folder)?;
        self.write_saved_files(&folder)?;
        // Do not admit an incomplete recovered project as a writable sample.
        write_new(&folder, MARKER, MARKER_CONTENTS)
    }
}

fn has_ancestor(directory: &Dir, source_id: (u64, u64)) -> TrialResult<bool> {
    let mut current = directory.try_clone()?;
    let mut id = directory_id(&current)?;
    // Check identity too, for case-insensitive paths and a source renamed since inspection.
    for _ in 0..256 {
        if id == source_id {
            return Ok(true);
        }
        let parent = current.open_parent_dir(ambient_authority())?;
        let parent_id = directory_id(&parent)?;
        if parent_id == id {
            return Ok(false);
        }
        current = parent;
        id = parent_id;
    }
    Err("The destination has too many ancestor folders.".into())
}

fn directory_id(directory: &Dir) -> io::Result<(u64, u64)> {
    let metadata = directory.dir_metadata()?;
    Ok((metadata.dev(), metadata.ino()))
}

fn write_new(dir: &Dir, name: &str, bytes: &[u8]) -> TrialResult<()> {
    let mut options = OpenOptions::new();
    options
        .write(true)
        .create_new(true)
        .follow(FollowSymlinks::No);
    let mut file = dir.open_with(name, &options)?;
    file.write_all(bytes)?;
    Ok(())
}

fn open_dir(parent: &Dir, name: &str) -> io::Result<Dir> {
    let dir = parent.open_dir_nofollow(name)?;
    if is_link(&dir.dir_metadata()?) {
        return Err(io::Error::other("Linked folders are not supported."));
    }
    Ok(dir)
}

fn open_regular(dir: &Dir, name: &str) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    // A file replaced with a FIFO between classification and open must not block the worker.
    #[cfg(unix)]
    options.nonblock(true);
    let file = dir.open_with(name, &options)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || is_link(&metadata) {
        return Err(io::Error::other("Expected an unlinked regular file."));
    }
    Ok(file)
}

fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use cap_fs_ext::OsMetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn read_small_file(dir: &Dir, name: &str, limit: usize) -> TrialResult<Vec<u8>> {
    let metadata = dir.symlink_metadata(name)?;
    if !metadata.is_file() || is_link(&metadata) {
        return Err("Expected an unlinked regular file.".into());
    }
    let file = open_regular(dir, name)?;
    let metadata = file.metadata()?;
    if metadata.nlink() != 1 || metadata.len() > limit as u64 {
        return Err("Git sample files must be small regular files without hard links.".into());
    }
    let bytes = read_at_most(file, limit)?;
    if bytes.len() > limit {
        return Err("Git sample file exceeds its size limit.".into());
    }
    Ok(bytes)
}

fn read_at_most(file: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}
