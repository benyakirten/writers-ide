use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use git2::{FileMode, Oid, Repository, Signature};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tempfile::TempDir;

use crate::local_project::storage::{
    read_trial_source, validate_trial_document, validate_trial_outline, Chapter, Result,
};

const SAVED: &str = "refs/wide/saved";
const RETAINED: &str = "refs/wide/revisions";
const OUTLINE: &str = "outline.json";
const MAX_CHAPTERS: usize = 16;
const MAX_TOTAL_BYTES: usize = 512 * 1024;
const RUN_PREFIX: &str = "wide-git-history-restart-";
const RUN_ENV: &str = "WIDE_HISTORY_RESTART_TOKEN";
const RUN_MARKER: &str = "generated-history-trial";
const RUN_MARKER_BYTES: &[u8] = b"Writer's IDE generated history restart trial v1\n";
const MAX_REVISIONS: usize = 64;
const MAX_BODY_BYTES: usize = 128 * 1024;

#[derive(Deserialize, Serialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    title: String,
    outline: Vec<Chapter>,
    documents: Vec<String>,
}

#[derive(Deserialize, Serialize)]
struct Outline {
    title: String,
    chapters: Vec<Chapter>,
}

impl Snapshot {
    fn validate(&self) -> Result<()> {
        if self.title.trim().is_empty()
            || self.title.len() > 1024
            || self.outline.len() > MAX_CHAPTERS
            || self.documents.len() != self.outline.len()
            || self.title.chars().any(char::is_control)
            || self
                .documents
                .iter()
                .any(|body| body.len() > MAX_BODY_BYTES)
        {
            return Err("The title or chapter count or size exceeds the trial limits.".into());
        }
        validate_trial_outline(&self.outline)?;
        let total: usize = self.documents.iter().map(String::len).sum();
        if total > MAX_TOTAL_BYTES {
            return Err("The chapter bodies exceed the trial's total size limit.".into());
        }
        for body in &self.documents {
            validate_trial_document(body.as_bytes())?;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Request {
    Status,
    Record {
        base: String,
        title: String,
        outline: Vec<Chapter>,
        documents: Vec<String>,
        #[serde(default, rename = "retiredChapterIds")]
        retired_chapter_ids: Vec<String>,
    },
    Undo {
        base: String,
    },
    InspectVisit {
        base: String,
        target: String,
    },
    Visit {
        base: String,
        target: String,
    },
    Save {
        base: String,
    },
    Reopen {
        base: String,
    },
}

#[derive(Serialize)]
pub(super) struct State {
    active: String,
    saved: String,
    parent: Option<String>,
    snapshot: Snapshot,
    revisions: Vec<Revision>,
    #[serde(rename = "processId")]
    process_id: u32,
    #[serde(rename = "nativeMs", skip_serializing_if = "Option::is_none")]
    pub(super) native_ms: Option<f64>,
}

#[derive(Serialize)]
struct Revision {
    id: String,
    parent: Option<String>,
    title: String,
}

pub(super) struct Trial {
    repository: PathBuf,
    _directory: Option<TempDir>,
    active: Oid,
    allow_merges: bool,
}

impl Trial {
    pub(super) fn create() -> Result<Self> {
        Self::create_generated(&generated_snapshot())
    }

    pub(super) fn scaling(chapters: usize) -> Result<Self> {
        Self::create_generated(&Self::scaling_snapshot(chapters)?)
    }

    pub(super) fn manual_clipboard() -> Result<Self> {
        let mut snapshot = Self::scaling_snapshot(2)?;
        snapshot.title = "Generated clipboard manuscript".into();
        let mut chapter: serde_json::Value = serde_json::from_str(&snapshot.documents[0])?;
        chapter["content"][1]["content"][0]["marks"] = json!([{"type":"bold"}]);
        snapshot.documents[0] = serde_json::to_string(&chapter)?;
        let mut trial = Self::create_generated(&snapshot)?;
        trial.allow_merges = true;
        Ok(trial)
    }

    pub(super) fn staged_switch(chapters: usize) -> Result<Self> {
        let mut snapshot = Self::scaling_snapshot(chapters)?;
        let mut trial = Self::create_generated(&snapshot)?;
        let repo = Repository::open_bare(&trial.repository)?;
        let base = trial.active;
        let original = snapshot.documents[0].clone();
        snapshot.title = "Generated branch B".into();
        snapshot.documents[0] =
            original.replacen("After the explicit break", "B After the explicit break", 1);
        let b = prepare(&repo, Some(base), &snapshot)?;
        retain(&repo, b)?;
        snapshot.title = "Generated branch C".into();
        snapshot.documents[0] =
            original.replacen("After the explicit break", "C After the explicit break", 1);
        let c = prepare(&repo, Some(base), &snapshot)?;
        retain(&repo, c)?;
        publish(&repo, b)?;
        trial.active = b;
        Ok(trial)
    }

    fn scaling_snapshot(chapters: usize) -> Result<Snapshot> {
        if !matches!(chapters, 2 | 8 | 16) {
            return Err("Unsupported continuous workspace benchmark size.".into());
        }
        let outline = numbered_outline(chapters);
        let documents = outline.iter().map(|chapter| {
            let paragraph = |text| json!({"type":"paragraph", "content":[{"type":"text", "text":text}]});
            json!({"type":"doc", "content":[
                {"type":"heading", "attrs":{"level":2}, "content":[{"type":"text", "text":chapter.title}]},
                paragraph(super::PASSAGE.repeat(2)),
                paragraph(super::PASSAGE.repeat(2)),
                {"type":"pageEnd"},
                paragraph(format!("After the explicit break in {}. {}", chapter.title, super::PASSAGE)),
            ]}).to_string()
        }).collect();
        Ok(Snapshot {
            title: "Generated scaling manuscript".into(),
            outline,
            documents,
        })
    }

    fn create_generated(snapshot: &Snapshot) -> Result<Self> {
        snapshot.validate()?;
        let directory = tempfile::Builder::new()
            .prefix("wide-git-history-trial-")
            .tempdir_in("/private/tmp")?;
        let repository = directory.path().to_owned();
        let active = seed_snapshot(&repository, snapshot)?;
        Ok(Self {
            repository,
            _directory: Some(directory),
            active,
            allow_merges: false,
        })
    }

    pub(super) fn copy_project(folder: &Path, allow_merges: bool) -> Result<Self> {
        let source = read_trial_source(folder, MAX_CHAPTERS, MAX_BODY_BYTES, MAX_TOTAL_BYTES)?;
        let snapshot = Snapshot {
            title: source.title,
            outline: source.outline,
            documents: source.documents,
        };
        let directory = tempfile::Builder::new()
            .prefix("wide-git-history-copy-")
            .tempdir_in("/private/tmp")?;
        let repository = directory.path().to_owned();
        let active = seed_snapshot(&repository, &snapshot)?;
        Ok(Self {
            repository,
            _directory: Some(directory),
            active,
            allow_merges,
        })
    }

    pub(super) fn copy_check() -> Result<Self> {
        use crate::local_project::storage::{ChapterEdit, Project};

        let source = tempfile::Builder::new()
            .prefix("wide-history-source-check-")
            .tempdir_in("/private/tmp")?;
        let project_title = "First chapter";
        let mut project = Project::create(source.path(), project_title)?;
        let initial = project.summary();
        let mut chapters = initial.chapters;
        let mut generated = generated_snapshot();
        chapters.push(generated.outline[1].clone());
        chapters.push(Chapter {
            id: format!("{:032x}", 3),
            title: "Paste chapter".into(),
        });
        let first = "First paragraph. ".to_owned()
            + "The lantern swung above the empty road. "
                .repeat(11)
                .trim_end();
        let paste_body = json!({"type":"doc","content":[
            {"type":"paragraph","content":[{"type":"text","text":first}]},
            {"type":"paragraph","content":[{"type":"text","text":"Second paragraph. The ferry returned."}]},
            {"type":"pageEnd"},
            {"type":"paragraph","content":[{"type":"text","text":"After the explicit break."}]}
        ]});
        generated.documents.push(paste_body.to_string());
        let edits = chapters
            .iter()
            .zip(generated.documents)
            .map(|(chapter, document)| ChapterEdit {
                id: chapter.id.clone(),
                document,
            })
            .collect();
        project.save(
            "history copy smoke".into(),
            initial.commit,
            chapters,
            edits,
            &[],
        )?;
        // The read-only import must work even while the original writer owns its lease.
        Self::copy_project(&source.path().join(project_title), false)
    }

    pub(super) fn restart_run(create: bool) -> Result<Self> {
        let token = std::env::var(RUN_ENV)?;
        Self::open_restart(&token, create)
    }

    fn open_restart(token: &str, create: bool) -> Result<Self> {
        let suffix = token
            .strip_prefix(RUN_PREFIX)
            .ok_or("Invalid generated history run token.")?;
        if suffix.len() != 6 || !suffix.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return Err("Invalid generated history run token.".into());
        }
        let root = Path::new("/private/tmp").join(token);
        let info = fs::symlink_metadata(&root)?;
        if !info.is_dir()
            || info.permissions().mode() & 0o777 != 0o700
            || root.canonicalize()? != root
        {
            return Err("Expected a real, private generated history directory.".into());
        }
        let marker = root.join(RUN_MARKER);
        let repository = root.join("history.git");
        let active = if create {
            if fs::read_dir(&root)?.next().is_some() {
                return Err("The generated run directory must be empty before seeding.".into());
            }
            let active = seed(&repository)?;
            fs::write(marker, RUN_MARKER_BYTES)?;
            active
        } else {
            let marker_info = fs::symlink_metadata(&marker)?;
            if !marker_info.is_file()
                || marker_info.len() != RUN_MARKER_BYTES.len() as u64
                || fs::read(marker)? != RUN_MARKER_BYTES
                || repository.canonicalize()? != repository
            {
                return Err("Refusing to reopen an unmarked generated history repository.".into());
            }
            let repo = Repository::open_bare(&repository)?;
            let saved = repo.refname_to_id(SAVED)?;
            if repo.refname_to_id(&format!("{RETAINED}/{saved}"))? != saved {
                return Err("The saved trial revision is not retained.".into());
            }
            saved
        };
        Ok(Self {
            repository,
            _directory: None,
            active,
            allow_merges: false,
        })
    }

    pub(super) fn run(&mut self, request: Request) -> Result<State> {
        let repo = Repository::open_bare(&self.repository)?;
        let current = self.active;
        let mut active = current;
        match request {
            Request::Status => {}
            Request::Record {
                base,
                title,
                outline,
                documents,
                retired_chapter_ids,
            } => {
                check_base(current, &base)?;
                let mut snapshot = Snapshot {
                    title,
                    outline,
                    documents,
                };
                snapshot.validate()?;
                let previous = read_snapshot(&repo, active)?;
                validate_retirements(
                    &previous,
                    &snapshot,
                    &retired_chapter_ids,
                    self.allow_merges,
                )?;
                reuse_unchanged_bodies(&previous, &mut snapshot)?;
                if previous != snapshot {
                    if repo.references_glob(&format!("{RETAINED}/*"))?.count() >= MAX_REVISIONS {
                        return Err("This disposable trial has reached its revision limit.".into());
                    }
                    active = prepare(&repo, Some(active), &snapshot)?;
                    retain(&repo, active)?;
                }
            }
            Request::Undo { base } => {
                check_base(current, &base)?;
                let commit = repo.find_commit(active)?;
                if commit.parent_count() == 0 {
                    return Err("Already at the first revision.".into());
                }
                active = commit.parent_id(0)?;
            }
            Request::InspectVisit { base, target } => {
                check_base(current, &base)?;
                return state(&repo, retained_target(&repo, &target)?);
            }
            Request::Visit { base, target } => {
                check_base(current, &base)?;
                active = retained_target(&repo, &target)?;
            }
            Request::Save { base } => {
                check_base(current, &base)?;
                publish(&repo, active)?;
            }
            Request::Reopen { base } => {
                check_base(current, &base)?;
                active = repo.refname_to_id(SAVED)?;
            }
        }
        let next = state(&repo, active)?;
        self.active = active;
        Ok(next)
    }
}

fn retained_target(repo: &Repository, target: &str) -> Result<Oid> {
    let target = Oid::from_str(target)?;
    let retained = repo.refname_to_id(&format!("{RETAINED}/{target}"))?;
    if retained != target {
        return Err("Only a retained trial revision can be restored.".into());
    }
    Ok(target)
}

fn generated_outline() -> Vec<Chapter> {
    numbered_outline(2)
}

fn numbered_outline(chapters: usize) -> Vec<Chapter> {
    (1..=chapters)
        .map(|index| Chapter {
            id: format!("{index:032x}"),
            title: format!("Chapter {index}"),
        })
        .collect()
}

fn seed(path: &Path) -> Result<Oid> {
    seed_snapshot(path, &generated_snapshot())
}

fn generated_snapshot() -> Snapshot {
    let documents = [
        ("The lantern swung above the empty road. ", "After the explicit break."),
        ("The lantern swung above the empty quay. ", "Chapter two after the explicit break."),
    ].map(|(phrase, tail)| {
        let heading = phrase.repeat(11);
        json!({"type":"doc", "content":[
            {"type":"heading", "attrs":{"level":2}, "content":[{"type":"text", "text":heading.trim_end()}]},
            {"type":"pageEnd"},
            {"type":"paragraph", "content":[{"type":"text", "marks":[{"type":"italic"}], "text":tail}]}
        ]}).to_string()
    });
    Snapshot {
        title: "First chapter".into(),
        outline: generated_outline(),
        documents: documents.into(),
    }
}

fn seed_snapshot(path: &Path, snapshot: &Snapshot) -> Result<Oid> {
    let repo = Repository::init_bare(path)?;
    let active = prepare(&repo, None, snapshot)?;
    retain(&repo, active)?;
    publish(&repo, active)?;
    Ok(active)
}

fn validate_retirements(
    previous: &Snapshot,
    next: &Snapshot,
    retired: &[String],
    allow_merges: bool,
) -> Result<()> {
    if retired.is_empty() && previous.outline.len() == next.outline.len() {
        return Ok(());
    }
    if !allow_merges || retired.is_empty() {
        return Err("Only the continuous trial can record explicitly retired chapters.".into());
    }
    let retained = previous
        .outline
        .iter()
        .filter(|chapter| !retired.contains(&chapter.id));
    let same_order = retained
        .map(|chapter| &chapter.id)
        .eq(next.outline.iter().map(|chapter| &chapter.id));
    let removed = previous.outline.len().checked_sub(next.outline.len());
    if !same_order
        || removed != Some(retired.len())
        || previous.outline.first().map(|chapter| &chapter.id)
            != next.outline.first().map(|chapter| &chapter.id)
    {
        return Err("A merge must retain the first chapter and remove exactly the declared chapters without reordering them.".into());
    }
    Ok(())
}

fn reuse_unchanged_bodies(previous: &Snapshot, next: &mut Snapshot) -> Result<()> {
    for (chapter, document) in next.outline.iter().zip(&mut next.documents) {
        let index = previous
            .outline
            .iter()
            .position(|entry| entry.id == chapter.id)
            .ok_or("The trial does not replace chapter IDs.")?;
        let saved = &previous.documents[index];
        if &*document == saved {
            continue;
        }
        let before: serde_json::Value = serde_json::from_str(saved)?;
        let after: serde_json::Value = serde_json::from_str(document)?;
        if before == after {
            document.clone_from(saved);
        }
    }
    Ok(())
}

fn check_base(active: Oid, base: &str) -> Result<()> {
    if active != Oid::from_str(base)? {
        return Err("The trial revision changed. Read its current state before retrying.".into());
    }
    Ok(())
}

fn prepare(repo: &Repository, parent: Option<Oid>, snapshot: &Snapshot) -> Result<Oid> {
    snapshot.validate()?;
    let mut builder = repo.treebuilder(None)?;
    let manifest = Outline {
        title: snapshot.title.clone(),
        chapters: snapshot.outline.clone(),
    };
    let outline = serde_json::to_vec(&manifest)?;
    let blob = repo.blob(&outline)?;
    builder.insert(OUTLINE, blob, FileMode::Blob.into())?;
    for (chapter, body) in snapshot.outline.iter().zip(&snapshot.documents) {
        let blob = repo.blob(body.as_bytes())?;
        builder.insert(&chapter.id, blob, FileMode::Blob.into())?;
    }
    let tree = repo.find_tree(builder.write()?)?;
    let signature = Signature::now("WIDE history trial", "trial@example.invalid")?;
    let parent = parent.map(|id| repo.find_commit(id)).transpose()?;
    let parents: Vec<_> = parent.iter().collect();
    Ok(repo.commit(
        None,
        &signature,
        &signature,
        "Project snapshot",
        &tree,
        &parents,
    )?)
}

fn retain(repo: &Repository, id: Oid) -> Result<()> {
    repo.reference(
        &format!("{RETAINED}/{id}"),
        id,
        false,
        "retain project snapshot",
    )?;
    Ok(())
}

fn publish(repo: &Repository, id: Oid) -> Result<()> {
    repo.reference(SAVED, id, true, "mark project snapshot saved")?;
    Ok(())
}

fn read_file(repo: &Repository, tree: &git2::Tree<'_>, name: &str) -> Result<String> {
    let entry = tree
        .get_name(name)
        .ok_or("The trial snapshot is incomplete.")?;
    let blob = repo.find_blob(entry.id())?;
    Ok(std::str::from_utf8(blob.content())?.to_owned())
}

fn read_snapshot(repo: &Repository, id: Oid) -> Result<Snapshot> {
    let tree = repo.find_commit(id)?.tree()?;
    let outline = read_outline(repo, &tree)?;
    let documents = outline
        .chapters
        .iter()
        .map(|chapter| read_file(repo, &tree, &chapter.id))
        .collect::<Result<_>>()?;
    Ok(Snapshot {
        title: outline.title,
        outline: outline.chapters,
        documents,
    })
}

fn read_outline(repo: &Repository, tree: &git2::Tree<'_>) -> Result<Outline> {
    let json = read_file(repo, tree, OUTLINE)?;
    Ok(serde_json::from_str(&json)?)
}

fn revision(repo: &Repository, id: Oid) -> Result<Revision> {
    let commit = repo.find_commit(id)?;
    let parent = commit.parent_ids().next().map(|id| id.to_string());
    let title = read_outline(repo, &commit.tree()?)?.title;
    Ok(Revision {
        id: id.to_string(),
        parent,
        title,
    })
}

fn state(repo: &Repository, active: Oid) -> Result<State> {
    let saved = repo.refname_to_id(SAVED)?.to_string();
    let snapshot = read_snapshot(repo, active)?;
    let parent = revision(repo, active)?.parent;
    let mut revisions = Vec::new();
    for reference in repo.references_glob(&format!("{RETAINED}/*"))? {
        let id = reference?
            .target()
            .ok_or("Expected a direct trial revision ref.")?;
        revisions.push(revision(repo, id)?);
    }
    revisions.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(State {
        active: active.to_string(),
        saved,
        parent,
        snapshot,
        revisions,
        process_id: std::process::id(),
        native_ms: None,
    })
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, process::Command};

    use super::*;

    fn changed(title: &str, text: &str) -> Snapshot {
        let doc = json!({"type":"doc", "content":[{"type":"paragraph", "content":[{"type":"text", "text":text}]}]});
        Snapshot {
            title: title.into(),
            outline: generated_outline(),
            documents: vec![doc.to_string(), doc.to_string()],
        }
    }

    fn record(trial: &mut Trial, base: &str, snapshot: Snapshot) -> Result<State> {
        trial.run(Request::Record {
            base: base.into(),
            title: snapshot.title,
            outline: snapshot.outline,
            documents: snapshot.documents,
            retired_chapter_ids: Vec::new(),
        })
    }

    #[test]
    fn scaling_seeds_bounded_manuscripts_with_one_explicit_break_per_chapter() {
        for chapters in [2, 8, 16] {
            let mut trial = Trial::scaling(chapters).unwrap();
            let directory = trial.repository.clone();
            let state = trial.run(Request::Status).unwrap();
            assert_eq!(state.snapshot.outline.len(), chapters);
            assert_eq!(state.snapshot.documents.len(), chapters);
            state.snapshot.validate().unwrap();
            for (index, body) in state.snapshot.documents.iter().enumerate() {
                assert_eq!(body.matches("\"pageEnd\"").count(), 1);
                assert!(body.contains(&format!(
                    "After the explicit break in Chapter {}.",
                    index + 1
                )));
            }
            assert_eq!(state.active, state.saved);
            drop(trial);
            assert!(!directory.exists());
        }
        assert!(Trial::scaling(17).is_err());
    }

    #[test]
    fn manual_clipboard_starts_with_a_bold_paragraph_and_two_saved_chapters() {
        let mut trial = Trial::manual_clipboard().unwrap();
        let state = trial.run(Request::Status).unwrap();
        assert_eq!(state.active, state.saved);
        assert_eq!(state.snapshot.outline.len(), 2);
        let first: serde_json::Value = serde_json::from_str(&state.snapshot.documents[0]).unwrap();
        assert_eq!(
            first["content"][1]["content"][0]["marks"],
            json!([{"type":"bold"}])
        );
        assert_eq!(first["content"][3]["type"], "pageEnd");
    }

    #[test]
    fn manual_clipboard_records_a_declared_merge_and_can_visit_its_parent() {
        let mut trial = Trial::manual_clipboard().unwrap();
        let original = trial.run(Request::Status).unwrap();
        let first = &original.snapshot.outline[0];
        let second = &original.snapshot.outline[1];
        // Pasting the cut text back restores both bodies' blocks, not the retired chapter.
        let first_body: serde_json::Value =
            serde_json::from_str(&original.snapshot.documents[0]).unwrap();
        let second_body: serde_json::Value =
            serde_json::from_str(&original.snapshot.documents[1]).unwrap();
        let mut blocks = first_body["content"].as_array().unwrap().clone();
        blocks.extend(second_body["content"].as_array().unwrap().iter().cloned());
        let merged_body = json!({"type":"doc", "content":blocks}).to_string();
        let record_merge = |retired_chapter_ids| Request::Record {
            base: original.active.clone(),
            title: original.snapshot.title.clone(),
            outline: vec![first.clone()],
            documents: vec![merged_body.clone()],
            retired_chapter_ids,
        };
        assert!(trial.run(record_merge(Vec::new())).is_err());
        let recorded = trial.run(record_merge(vec![second.id.clone()])).unwrap();
        assert_ne!(recorded.active, original.active);
        assert_eq!(recorded.saved, original.saved);
        assert_eq!(recorded.parent.as_deref(), Some(original.active.as_str()));
        assert_eq!(recorded.revisions.len(), original.revisions.len() + 1);
        assert_eq!(recorded.snapshot.outline, vec![first.clone()]);
        assert_eq!(recorded.snapshot.documents, vec![merged_body]);
        let preview = trial
            .run(Request::InspectVisit {
                base: recorded.active.clone(),
                target: original.active.clone(),
            })
            .unwrap();
        assert_eq!(preview.snapshot, original.snapshot);
        let restored = trial
            .run(Request::Visit {
                base: recorded.active,
                target: original.active.clone(),
            })
            .unwrap();
        assert_eq!(restored.active, original.active);
        assert_eq!(restored.saved, original.saved);
        assert_eq!(restored.snapshot, original.snapshot);
    }

    #[test]
    fn staged_switch_starts_at_saved_b_with_c_retained_as_a_sibling() {
        for chapters in [2, 8, 16] {
            let mut trial = Trial::staged_switch(chapters).unwrap();
            let b = trial.run(Request::Status).unwrap();
            assert_eq!(b.snapshot.documents.len(), chapters);
            assert_eq!(b.active, b.saved);
            let c = b
                .revisions
                .iter()
                .find(|revision| revision.title == "Generated branch C")
                .unwrap();
            assert_eq!(c.parent, b.parent);
            let preview = trial
                .run(Request::InspectVisit {
                    base: b.active,
                    target: c.id.clone(),
                })
                .unwrap();
            assert_eq!(
                preview.snapshot.documents[0],
                b.snapshot.documents[0].replacen("B After", "C After", 1)
            );
            assert_eq!(preview.snapshot.documents[1..], b.snapshot.documents[1..]);
        }
    }

    #[test]
    fn closing_a_copy_drops_only_the_temporary_repository_and_allows_another_open() {
        use crate::local_project::{
            manuscript_benchmark::{close_history_copy, Workload},
            storage::Project,
        };

        let root = tempfile::tempdir_in("/private/tmp").unwrap();
        let original = Project::create(root.path(), "Original").unwrap();
        let path = root.path().join("Original");
        let commit = original.summary().commit;
        let trial = Trial::copy_project(&path, true).unwrap();
        let repository = trial.repository.clone();
        let mut workload = Some(Workload::HistoryCopy {
            trial,
            allow_merges: true,
        });
        close_history_copy(&mut workload).unwrap();
        assert!(!repository.exists());
        assert!(matches!(
            workload,
            Some(Workload::HistoryCopyPending { allow_merges: true })
        ));
        close_history_copy(&mut workload).unwrap();
        assert_eq!(original.summary().commit, commit);
        assert!(Trial::copy_project(&path, true).is_ok());

        let generated = Trial::create().unwrap();
        let mut workload = Some(Workload::HistoryTrial(generated));
        assert!(close_history_copy(&mut workload).is_err());
        assert!(matches!(workload, Some(Workload::HistoryTrial(_))));
    }

    #[test]
    fn records_a_declared_merge_and_retains_the_previous_chapters() {
        let mut trial = Trial::create().unwrap();
        let original = trial.run(Request::Status).unwrap();
        let retained = &original.snapshot.outline[0];
        let retired = original.snapshot.outline[1].id.clone();
        let record_merge = |retired_chapter_ids| Request::Record {
            base: original.active.clone(),
            title: original.snapshot.title.clone(),
            outline: vec![retained.clone()],
            documents: vec![changed("Merge", "Merged text").documents[0].clone()],
            retired_chapter_ids,
        };
        assert!(trial.run(record_merge(vec![retired.clone()])).is_err());
        trial.allow_merges = true;
        assert!(trial.run(record_merge(Vec::new())).is_err());
        assert!(trial.run(record_merge(vec![retained.id.clone()])).is_err());
        assert!(trial
            .run(record_merge(vec![retired.clone(), retired.clone()]))
            .is_err());
        assert_eq!(trial.run(Request::Status).unwrap().revisions.len(), 1);

        let merged = trial.run(record_merge(vec![retired])).unwrap();
        assert_eq!(merged.snapshot.outline, vec![retained.clone()]);
        assert_eq!(merged.parent.as_deref(), Some(original.active.as_str()));
        trial
            .run(Request::Save {
                base: merged.active.clone(),
            })
            .unwrap();
        let restored = trial
            .run(Request::Undo {
                base: merged.active.clone(),
            })
            .unwrap();
        assert_eq!(restored.snapshot, original.snapshot);
        assert_eq!(restored.saved, merged.active);
        let reopened = trial
            .run(Request::Reopen {
                base: restored.active,
            })
            .unwrap();
        assert_eq!(reopened.snapshot, merged.snapshot);
        assert_eq!(reopened.revisions.len(), 2);
    }

    #[test]
    fn copy_reads_the_saved_commit_and_never_changes_the_original_project() {
        use crate::local_project::storage::{ChapterEdit, Project};

        let root = tempfile::tempdir_in("/private/tmp").unwrap();
        assert!(Trial::copy_project(root.path(), false).is_err());
        let mut original = Project::create(root.path(), "Original").unwrap();
        let path = root.path().join("Original");
        let initial = original.summary();
        let mut outline = initial.chapters;
        outline.extend((2..=3).map(|index| Chapter {
            id: format!("{index:032x}"),
            title: format!("Chapter {index}"),
        }));
        let edits: Vec<_> = outline
            .iter()
            .enumerate()
            .map(|(index, chapter)| ChapterEdit {
                id: chapter.id.clone(),
                document: changed("Seed", &format!("Saved chapter {index}")).documents[0].clone(),
            })
            .collect();
        original
            .save(
                "copy source seed".into(),
                initial.commit,
                outline.clone(),
                edits,
                &[],
            )
            .unwrap();
        let main_path = path.join(".git/refs/heads/main");
        let original_main = fs::read(&main_path).unwrap();
        let original_outline = fs::read(path.join("project.json")).unwrap();
        let visible = path
            .join("chapters")
            .join(format!("{}.json", outline[0].id));
        let saved_text = original.chapter(&outline[0].id).unwrap();
        fs::write(&visible, b"Uncommitted outside change").unwrap();

        let mut copy = Trial::copy_project(&path, false).unwrap();
        let a = copy.run(Request::Status).unwrap();
        assert_eq!(a.snapshot.outline, outline);
        assert_eq!(a.snapshot.documents[0], saved_text);
        let mut changed = a.snapshot;
        changed.outline.swap(1, 2);
        changed.documents.swap(1, 2);
        changed.outline[1].title = "Moved and renamed".into();
        let unchanged_body = changed.documents[1].clone();
        changed.documents[0] = r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Only in the copy"}]}]}"#.into();
        let b = record(&mut copy, &a.active, changed).unwrap();
        assert_eq!(b.snapshot.outline[1].id, outline[2].id);
        assert_eq!(b.snapshot.documents[1], unchanged_body);
        copy.run(Request::Save { base: b.active }).unwrap();
        assert_eq!(fs::read(&main_path).unwrap(), original_main);
        assert_eq!(
            fs::read(path.join("project.json")).unwrap(),
            original_outline
        );
        assert_eq!(fs::read(&visible).unwrap(), b"Uncommitted outside change");
        assert_eq!(original.chapter(&outline[0].id).unwrap(), saved_text);
        let copy_path = copy.repository.clone();
        drop(copy);
        assert!(!copy_path.exists());
        assert!(path.exists());
    }

    #[test]
    fn restores_text_and_outline_as_one_snapshot_without_pruning_forks() {
        let mut trial = Trial::create().unwrap();
        let a = trial.run(Request::Status).unwrap();
        let b = record(&mut trial, &a.active, changed("Outline B", "B text")).unwrap();
        assert!(record(&mut trial, &a.active, changed("Stale", "Stale text")).is_err());
        let undone = trial
            .run(Request::Undo {
                base: b.active.clone(),
            })
            .unwrap();
        assert_eq!(undone.snapshot, a.snapshot);
        let c = record(&mut trial, &a.active, changed("Outline C", "C text")).unwrap();
        let selected = trial
            .run(Request::Visit {
                base: c.active.clone(),
                target: b.active.clone(),
            })
            .unwrap();
        assert_eq!(selected.snapshot, b.snapshot);
        let saved = trial
            .run(Request::Save {
                base: b.active.clone(),
            })
            .unwrap();
        assert_eq!(saved.saved, b.active);
        let alt = trial
            .run(Request::Visit {
                base: b.active.clone(),
                target: c.active.clone(),
            })
            .unwrap();
        assert_eq!(alt.snapshot, c.snapshot);
        let reopened = trial
            .run(Request::Reopen {
                base: c.active.clone(),
            })
            .unwrap();
        assert_eq!(reopened.snapshot, b.snapshot);
        assert_eq!(reopened.revisions.len(), 3);
        assert_eq!(reopened.parent, Some(a.active));
    }

    #[test]
    fn inspecting_a_revision_keeps_current_and_saved_until_a_checked_visit() {
        let mut trial = Trial::create().unwrap();
        let a = trial.run(Request::Status).unwrap();
        let b = record(&mut trial, &a.active, changed("Outline B", "B text")).unwrap();
        trial
            .run(Request::Save {
                base: b.active.clone(),
            })
            .unwrap();
        trial
            .run(Request::Undo {
                base: b.active.clone(),
            })
            .unwrap();
        let c = record(&mut trial, &a.active, changed("Outline C", "C text")).unwrap();
        trial
            .run(Request::Visit {
                base: c.active.clone(),
                target: b.active.clone(),
            })
            .unwrap();

        let preview = trial
            .run(Request::InspectVisit {
                base: b.active.clone(),
                target: c.active.clone(),
            })
            .unwrap();
        assert_eq!(preview.snapshot, c.snapshot);
        assert_eq!(preview.saved, b.active);
        let current = trial.run(Request::Status).unwrap();
        assert_eq!(current.active, b.active);
        assert_eq!(current.snapshot, b.snapshot);

        assert!(trial
            .run(Request::InspectVisit {
                base: a.active.clone(),
                target: c.active.clone()
            })
            .is_err());
        assert!(trial
            .run(Request::InspectVisit {
                base: b.active.clone(),
                target: "0".repeat(c.active.len())
            })
            .is_err());
        assert!(trial
            .run(Request::Visit {
                base: a.active,
                target: c.active.clone()
            })
            .is_err());
        let switched = trial
            .run(Request::Visit {
                base: b.active.clone(),
                target: c.active.clone(),
            })
            .unwrap();
        assert_eq!(switched.active, c.active);
        assert_eq!(switched.saved, b.active);
        assert_eq!(switched.snapshot, preview.snapshot);
    }

    #[test]
    fn restart_requires_a_private_runner_directory_and_preserves_it_across_sessions() {
        assert!(Trial::open_restart("../real-project", false).is_err());
        let directory = tempfile::Builder::new()
            .prefix(RUN_PREFIX)
            .tempdir_in("/private/tmp")
            .unwrap();
        let token = directory.path().file_name().unwrap().to_str().unwrap();
        fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(Trial::open_restart(token, true).is_err());
        fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();
        assert!(Trial::open_restart(token, false).is_err());
        let mut writer = Trial::open_restart(token, true).unwrap();
        let a = writer.run(Request::Status).unwrap();
        let b = record(&mut writer, &a.active, changed("Outline B", "B text")).unwrap();
        let saved = writer
            .run(Request::Save {
                base: b.active.clone(),
            })
            .unwrap();
        assert_eq!(saved.saved, b.active);
        drop(writer);
        assert!(Trial::open_restart(token, true).is_err());
        let mut reader = Trial::open_restart(token, false).unwrap();
        let reopened = reader.run(Request::Status).unwrap();
        assert_eq!(reopened.active, b.active);
        assert_eq!(reopened.snapshot.documents, b.snapshot.documents);
        drop(reader);
        assert!(directory.path().join("history.git").exists());
    }

    #[test]
    fn rejects_invalid_and_skips_unchanged_snapshots() {
        let mut trial = Trial::create().unwrap();
        let a = trial.run(Request::Status).unwrap();
        let invalid = Snapshot {
            title: "Broken".into(),
            outline: generated_outline(),
            documents: vec![a.snapshot.documents[0].clone(), "{bad".into()],
        };
        assert!(record(&mut trial, &a.active, invalid).is_err());
        let same = record(&mut trial, &a.active, a.snapshot).unwrap();
        assert_eq!(same.active, a.active);
        assert_eq!(same.revisions.len(), 1);
    }

    #[test]
    #[ignore = "invoked in a separate process by the interruption test"]
    fn history_interruption_writer() {
        let path = PathBuf::from(std::env::var_os("WIDE_HISTORY_TEST_REPO").unwrap());
        let repo = Repository::open_bare(path).unwrap();
        let parent = repo.refname_to_id(SAVED).unwrap();
        let id = prepare(
            &repo,
            Some(parent),
            &changed("Worker snapshot", "Worker text"),
        )
        .unwrap();
        let phase = std::env::var("WIDE_HISTORY_TEST_PHASE").unwrap();
        if phase != "prepared" {
            retain(&repo, id).unwrap();
        }
        if phase == "saved" {
            publish(&repo, id).unwrap();
        }
        std::process::exit(73);
    }

    #[test]
    fn reopening_after_process_exit_respects_retention_and_saved_publication() {
        for (phase, expected_refs, saved) in [
            ("prepared", 1, false),
            ("retained", 2, false),
            ("saved", 2, true),
        ] {
            let trial = Trial::create().unwrap();
            let path = &trial.repository;
            let status = Command::new(std::env::current_exe().unwrap())
                .args([
                    "history_interruption_writer",
                    "--ignored",
                    "--test-threads=1",
                ])
                .env("WIDE_HISTORY_TEST_REPO", path)
                .env("WIDE_HISTORY_TEST_PHASE", phase)
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(73));
            let repo = Repository::open_bare(path).unwrap();
            let revision = repo.refname_to_id(SAVED).unwrap();
            let reopened = state(&repo, revision).unwrap();
            assert_eq!(reopened.revisions.len(), expected_refs);
            assert_eq!(reopened.snapshot.title == "Worker snapshot", saved);
            if !saved && expected_refs == 2 {
                let alt = reopened
                    .revisions
                    .iter()
                    .find(|r| r.title == "Worker snapshot")
                    .unwrap();
                let captured = read_snapshot(&repo, Oid::from_str(&alt.id).unwrap()).unwrap();
                assert_eq!(captured, changed("Worker snapshot", "Worker text"));
            }
        }
    }
}
