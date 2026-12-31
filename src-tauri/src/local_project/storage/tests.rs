use std::{env, fs, path::PathBuf, process::Command};

use serde_json::Value;
use tempfile::TempDir;

use super::{format::CHAPTERS, *};

#[path = "capture.rs"]
mod capture;

const CHILD_PROJECT: &str = "WIDE_LOCAL_PROJECT_TEST_FOLDER";
const CHILD_STOP: &str = "WIDE_LOCAL_PROJECT_TEST_STOP";
const CHILD_MERGE: &str = "WIDE_LOCAL_PROJECT_TEST_MERGE";
const INTERRUPTED: i32 = 42;
const SECOND: &str = "0123456789abcdef0123456789abcdef";
const FIRST_BODY: &str = r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"First chapter","marks":[{"type":"bold"}]}]}]}"#;
const DOCUMENT: &str = r#"{"type":"doc","content":[{"type":"heading","attrs":{"level":6},"content":[{"type":"text","text":"Café","marks":[{"type":"bold"},{"type":"italic"}]}]},{"type":"pageEnd"},{"type":"paragraph"}]}"#;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Boundary {
    BeforePublish,
    AfterPublish,
    BeforeIndex,
    BeforeSelectHistory,
    AfterSelectHistory,
}

impl Project {
    pub(super) fn test_boundary(&mut self, boundary: Boundary) -> Result<()> {
        if env::var_os(CHILD_PROJECT).is_some() {
            let stop = env::var(CHILD_STOP)?;
            if (boundary == Boundary::BeforePublish && stop == "before")
                || (boundary == Boundary::AfterPublish && stop == "after")
                || (boundary == Boundary::BeforeIndex && stop == "before-index")
                || (boundary == Boundary::BeforeSelectHistory && stop == "before-select-history")
                || (boundary == Boundary::AfterSelectHistory && stop == "after-select-history")
            {
                // Bypass destructors so the test observes the files a stopped writer leaves.
                std::process::exit(INTERRUPTED);
            }
        }
        if self.fault == Some(boundary) {
            self.fault = None;
            return Err("Injected save interruption.".into());
        }
        Ok(())
    }
}

fn fixture() -> (TempDir, PathBuf, Project) {
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path().canonicalize().unwrap();
    let project = Project::create(&parent, "Manuscript").unwrap();
    (temp, parent.join("Manuscript"), project)
}

fn first_edit(project: &Project) -> Vec<ChapterEdit> {
    vec![ChapterEdit {
        id: project.summary().chapters[0].id.clone(),
        document: DOCUMENT.into(),
    }]
}

fn save_first(project: &mut Project, attempt: &str) -> Result<Receipt> {
    let summary = project.summary();
    project.save(
        attempt.into(),
        summary.commit,
        summary.chapters,
        first_edit(project),
        &[],
    )
}

fn read_ref(path: &Path) -> String {
    fs::read_to_string(path.join(".git/refs/heads/main"))
        .unwrap()
        .trim_end()
        .to_owned()
}

#[test]
fn create_save_reopen_and_confirm_lost_reply() {
    let (_temp, folder, mut project) = fixture();
    let first = project.summary();
    let id = first.chapters[0].id.clone();
    assert!(format::hex(&id, 32));
    let blank = project.chapter(&id).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&blank).unwrap(),
        serde_json::from_slice::<Value>(format::BLANK).unwrap()
    );
    assert_eq!(
        project.check_save("unpublished", &first.commit).unwrap(),
        None
    );
    let chapters = vec![
        Chapter {
            id: SECOND.into(),
            title: "A new chapter".into(),
        },
        Chapter {
            id: id.clone(),
            title: "Renamed".into(),
        },
    ];
    let receipt = project
        .save(
            "opaque: lost reply".into(),
            first.commit.clone(),
            chapters.clone(),
            vec![ChapterEdit {
                id: SECOND.into(),
                document: DOCUMENT.into(),
            }],
            &[],
        )
        .unwrap();
    assert!(receipt.visible_files_current && receipt.index_current);
    assert_eq!(
        project
            .check_save("opaque: lost reply", &first.commit)
            .unwrap(),
        Some(receipt.clone())
    );
    assert!(project.check_save("different", &first.commit).is_err());
    assert!(project
        .check_save("opaque: lost reply", "other base")
        .is_err());
    assert_eq!(project.chapter(&id).unwrap(), blank);
    assert_eq!(read_ref(&folder), receipt.commit);
    let encoded = serde_json::to_value(&receipt).unwrap();
    assert_eq!(encoded["visibleFilesCurrent"], true);
    assert_eq!(encoded["indexCurrent"], true);
    drop(project);
    let mut reopened = Project::open(&folder).unwrap();
    assert_eq!(reopened.summary().chapters, chapters);
    assert_eq!(
        serde_json::from_str::<Value>(&reopened.chapter(SECOND).unwrap()).unwrap(),
        serde_json::from_str::<Value>(DOCUMENT).unwrap()
    );
    assert!(reopened
        .check_save("opaque: lost reply", &first.commit)
        .is_err());
    let receipt = save_first(&mut reopened, "save again").unwrap();
    assert!(receipt.index_current);
}

fn merge_fixture() -> (TempDir, PathBuf, Project) {
    let (temp, folder, mut project) = fixture();
    let mut summary = project.summary();
    let first = summary.chapters[0].id.clone();
    summary.chapters.push(Chapter {
        id: SECOND.into(),
        title: "Chapter Two".into(),
    });
    let edits = vec![
        ChapterEdit {
            id: first,
            document: FIRST_BODY.into(),
        },
        ChapterEdit {
            id: SECOND.into(),
            document: DOCUMENT.into(),
        },
    ];
    let receipt = project
        .save(
            "seed two chapters".into(),
            summary.commit,
            summary.chapters,
            edits,
            &[],
        )
        .unwrap();
    assert!(receipt.visible_files_current && receipt.index_current);
    (temp, folder, project)
}

fn visit_history(project: &mut Project, commit: &str, loaded: Vec<String>) -> Value {
    let base = project.current().commit.to_string();
    let direction = HistoryMove::Visit {
        commit: commit.into(),
    };
    serde_json::to_value(project.move_history(&base, direction, loaded).unwrap()).unwrap()
}

fn history_graph(project: &Project) -> Value {
    serde_json::to_value(project.history_revisions().unwrap()).unwrap()
}

#[test]
fn history_forks_from_legacy_parent_and_reopens_at_selected_save() {
    let (_temp, folder, mut project) = fixture();
    let root = project.summary();
    let legacy_parent = save_first(&mut project, "legacy parent").unwrap();
    let old_saved = save_first(&mut project, "legacy tip").unwrap();
    let first = root.chapters[0].id.clone();
    let baseline = history_graph(&project);
    assert_eq!(
        baseline,
        serde_json::json!([{ "commit": old_saved.commit, "parent": legacy_parent.commit }])
    );
    assert!(project
        .move_history(&root.commit, HistoryMove::Undo, vec![])
        .is_err());
    assert!(project
        .move_history(
            &old_saved.commit,
            HistoryMove::Visit {
                commit: legacy_parent.commit.clone()
            },
            vec![],
        )
        .is_err());
    project
        .move_history(&old_saved.commit, HistoryMove::Undo, vec![])
        .unwrap()
        .unwrap();
    assert!(history_graph(&project)
        .as_array()
        .unwrap()
        .contains(&serde_json::json!({ "commit": legacy_parent.commit, "parent": root.commit })));
    assert!(!history_graph(&project)
        .as_array()
        .unwrap()
        .contains(&serde_json::json!({ "commit": root.commit, "parent": null })));
    let redo = project
        .move_history(&legacy_parent.commit, HistoryMove::Redo, vec![])
        .unwrap();
    assert_eq!(
        serde_json::to_value(redo).unwrap()["current"]["commit"],
        old_saved.commit
    );
    project
        .move_history(&old_saved.commit, HistoryMove::Undo, vec![])
        .unwrap();

    let mut outline = root.chapters;
    outline[0].title = "Alternate".into();
    let branch = project
        .record_history(
            legacy_parent.commit.clone(),
            outline.clone(),
            vec![ChapterEdit {
                id: first.clone(),
                document: FIRST_BODY.into(),
            }],
            &[],
        )
        .unwrap();
    let branch = serde_json::to_value(branch).unwrap();
    assert_eq!(branch["parent"], legacy_parent.commit);
    let chosen = branch["commit"].as_str().unwrap();
    assert_eq!(read_ref(&folder), old_saved.commit);
    let chapter_path = folder.join(CHAPTERS).join(format::filename(&first));
    let saved_body = format::encode_document(DOCUMENT.as_bytes()).unwrap();
    let chosen_body = format::encode_document(FIRST_BODY.as_bytes()).unwrap();
    assert_eq!(fs::read(&chapter_path).unwrap(), saved_body);
    assert_eq!(project.chapter(&first).unwrap().as_bytes(), chosen_body);
    let same = project
        .record_history(chosen.into(), outline.clone(), vec![], &[])
        .unwrap();
    assert_eq!(serde_json::to_value(same).unwrap(), branch);

    visit_history(&mut project, &legacy_parent.commit, vec![]);
    assert!(project
        .move_history(&legacy_parent.commit, HistoryMove::Redo, vec![])
        .unwrap()
        .is_none());
    visit_history(&mut project, chosen, vec![]);
    project
        .move_history(chosen, HistoryMove::Undo, vec![])
        .unwrap();
    visit_history(&mut project, &old_saved.commit, vec![]);
    project
        .move_history(&old_saved.commit, HistoryMove::Undo, vec![])
        .unwrap();
    let redo = project
        .move_history(&legacy_parent.commit, HistoryMove::Redo, vec![])
        .unwrap();
    assert_eq!(
        serde_json::to_value(redo).unwrap()["current"]["commit"],
        old_saved.commit
    );
    visit_history(&mut project, chosen, vec![]);

    assert!(project
        .save_history(
            "stale".into(),
            old_saved.commit.clone(),
            legacy_parent.commit.clone()
        )
        .is_err());
    let receipt = project
        .save_history(
            "publish chosen".into(),
            old_saved.commit.clone(),
            chosen.into(),
        )
        .unwrap();
    assert_eq!(receipt.commit, chosen);
    assert!(receipt.visible_files_current && receipt.index_current);
    assert_eq!(read_ref(&folder), chosen);
    assert_eq!(fs::read(&chapter_path).unwrap(), chosen_body);
    assert_eq!(
        project
            .check_save("publish chosen", &old_saved.commit)
            .unwrap(),
        Some(receipt)
    );
    drop(project);

    let mut reopened = Project::open_history(&folder).unwrap();
    assert_eq!(reopened.summary().commit, chosen);
    assert_eq!(reopened.summary().chapters, outline);
    assert_eq!(reopened.chapter(&first).unwrap().as_bytes(), chosen_body);
    let graph = history_graph(&reopened);
    let graph = graph.as_array().unwrap();
    assert!(graph.contains(&branch));
    assert!(graph.contains(
        &serde_json::json!({ "commit": old_saved.commit, "parent": legacy_parent.commit })
    ));
    let old = visit_history(&mut reopened, &old_saved.commit, vec![first.clone()]);
    assert_eq!(old["current"]["commit"], old_saved.commit);
    assert_eq!(
        old["bodies"][&first].as_str().unwrap().as_bytes(),
        saved_body
    );
    assert_eq!(read_ref(&folder), chosen);
    assert_eq!(fs::read(&chapter_path).unwrap(), chosen_body);
}

#[test]
fn history_reopens_the_active_record_and_undo_without_publishing_files() {
    let (_temp, folder, mut project) = fixture();
    let root = project.summary();
    let id = root.chapters[0].id.clone();
    let filename = folder.join("chapters").join(format!("{id}.json"));
    let visible = fs::read(&filename).unwrap();
    let index_path = folder.join(".git/index");
    let index = fs::read(&index_path).unwrap();
    let record = project
        .record_history(
            root.commit.clone(),
            root.chapters.clone(),
            vec![ChapterEdit {
                id: id.clone(),
                document: FIRST_BODY.into(),
            }],
            &[],
        )
        .unwrap();
    let recorded_id = serde_json::to_value(record).unwrap()["commit"]
        .as_str()
        .unwrap()
        .to_owned();
    drop(project);

    let ordinary = Project::open(&folder).unwrap();
    assert_eq!(ordinary.summary().commit, root.commit);
    assert_eq!(ordinary.chapter(&id).unwrap().as_bytes(), visible);
    drop(ordinary);

    let mut project = Project::open_history(&folder).unwrap();
    let active = project.history_summary();
    assert_eq!(active.commit, recorded_id);
    assert_eq!(
        active.published_commit.as_deref(),
        Some(root.commit.as_str())
    );
    assert_eq!(
        project.chapter(&id).unwrap().as_bytes(),
        format::encode_document(FIRST_BODY.as_bytes()).unwrap()
    );
    project
        .move_history(&recorded_id, HistoryMove::Undo, vec![])
        .unwrap()
        .unwrap();
    assert_eq!(project.history_summary().commit, root.commit);
    project
        .move_history(&root.commit, HistoryMove::Redo, vec![])
        .unwrap()
        .unwrap();
    drop(project);
    let mut project = Project::open_history(&folder).unwrap();
    assert_eq!(project.history_summary().commit, recorded_id);
    project
        .move_history(&recorded_id, HistoryMove::Undo, vec![])
        .unwrap()
        .unwrap();
    drop(project);

    let project = Project::open_history(&folder).unwrap();
    assert_eq!(project.history_summary().commit, root.commit);
    assert!(history_graph(&project)
        .as_array()
        .unwrap()
        .iter()
        .any(|revision| revision["commit"] == recorded_id));
    assert_eq!(read_ref(&folder), root.commit);
    assert_eq!(fs::read(&filename).unwrap(), visible);
    assert_eq!(fs::read(index_path).unwrap(), index);
}

#[test]
fn reopening_exposes_both_wire_revisions_for_a_file_update() {
    let (_temp, folder, mut project) = fixture();
    let root = project.summary();
    let id = root.chapters[0].id.clone();
    let path = folder.join(CHAPTERS).join(format::filename(&id));
    let visible = fs::read(&path).unwrap();
    let ordinary = serde_json::to_value(&root).unwrap();
    assert!(ordinary.get("publishedCommit").is_none());
    let edits = first_edit(&project);
    project
        .record_history(root.commit.clone(), root.chapters, edits, &[])
        .unwrap();
    let active = project.history_summary().commit;
    drop(project);
    assert_eq!(fs::read(&path).unwrap(), visible);

    let mut reopened = Project::open_history(&folder).unwrap();
    let wire = serde_json::to_value(reopened.history_summary()).unwrap();
    assert_eq!(wire["commit"], active);
    assert_eq!(wire["publishedCommit"], root.commit);
    let published = wire["publishedCommit"].as_str().unwrap().to_owned();
    let current = wire["commit"].as_str().unwrap().to_owned();
    let receipt = reopened
        .save_history("update after reopen".into(), published, current)
        .unwrap();
    assert_eq!(receipt.commit, active);
    assert!(receipt.visible_files_current && receipt.index_current);
    assert_eq!(
        fs::read(&path).unwrap(),
        format::encode_document(DOCUMENT.as_bytes()).unwrap()
    );
}

#[test]
fn file_update_interval_is_per_project_and_stays_out_of_history() {
    let (_temp, folder, mut project) = fixture();
    let (_other_temp, _other_folder, other) = fixture();
    let root = project.summary();
    let id = root.chapters[0].id.clone();
    assert_eq!(project.file_update_interval().unwrap(), None);
    assert!(project.set_file_update_interval(Some(0)).is_err());
    assert!(project.set_file_update_interval(Some(3_601)).is_err());
    project.set_file_update_interval(Some(42)).unwrap();
    assert_eq!(other.file_update_interval().unwrap(), None);
    assert_eq!(project.history_summary().commit, root.commit);
    assert_eq!(history_graph(&project).as_array().unwrap().len(), 1);

    project
        .record_history(
            root.commit.clone(),
            root.chapters,
            vec![ChapterEdit {
                id,
                document: FIRST_BODY.into(),
            }],
            &[],
        )
        .unwrap();
    let active = project.history_summary().commit;
    project
        .move_history(&active, HistoryMove::Undo, vec![])
        .unwrap()
        .unwrap();
    assert_eq!(project.file_update_interval().unwrap(), Some(42));
    drop(project);

    let reopened = Project::open_history(&folder).unwrap();
    assert_eq!(reopened.file_update_interval().unwrap(), Some(42));
    reopened.set_file_update_interval(None).unwrap();
    drop(reopened);
    let reopened = Project::open_history(&folder).unwrap();
    assert_eq!(reopened.file_update_interval().unwrap(), None);
    assert_eq!(reopened.history_summary().commit, root.commit);
    assert_eq!(read_ref(&folder), root.commit);
}

#[test]
fn publishing_history_refuses_an_outside_edit_without_losing_the_active_revision() {
    let (_temp, folder, mut project) = fixture();
    let root = project.summary();
    let id = root.chapters[0].id.clone();
    let path = folder.join("chapters").join(format!("{id}.json"));
    let recorded = format::encode_document(FIRST_BODY.as_bytes()).unwrap();
    project
        .record_history(
            root.commit.clone(),
            root.chapters,
            vec![ChapterEdit {
                id: id.clone(),
                document: FIRST_BODY.into(),
            }],
            &[],
        )
        .unwrap();
    let active = project.history_summary().commit;
    let outside = b"outside changes";
    fs::write(&path, outside).unwrap();

    let result = project.save_history("update".into(), root.commit.clone(), active.clone());
    assert!(result.is_err());
    assert_eq!(project.history_summary().commit, active);
    assert_eq!(project.chapter(&id).unwrap().as_bytes(), recorded);
    assert_eq!(read_ref(&folder), root.commit);
    assert_eq!(fs::read(&path).unwrap(), outside);
    drop(project);

    let reopened = Project::open_history(&folder).unwrap();
    assert_eq!(reopened.history_summary().commit, active);
    assert_eq!(reopened.chapter(&id).unwrap().as_bytes(), recorded);
}

#[test]
fn history_refuses_an_invalid_active_revision_instead_of_opening_main() {
    let (_temp, folder, project) = fixture();
    let saved = project.summary().commit;
    drop(project);
    let refs = folder.join(".git/refs/writers-ide-history");
    fs::create_dir(&refs).unwrap();
    fs::write(refs.join("active"), b"invalid\n").unwrap();
    assert!(Project::open_history(&folder).is_err());
    assert_eq!(Project::open(&folder).unwrap().summary().commit, saved);
}

#[test]
fn history_preview_reads_one_chapter_without_visiting_or_publishing() {
    let (_temp, folder, mut project) = merge_fixture();
    let root = project.summary();
    let first = root.chapters[0].id.clone();
    project
        .record_history(
            root.commit.clone(),
            root.chapters,
            vec![ChapterEdit {
                id: first.clone(),
                document: merged_document(),
            }],
            &[],
        )
        .unwrap();
    let active = project.history_summary().commit;
    let saved_preview = project.preview_history(&root.commit, Some(SECOND)).unwrap();
    let wire = serde_json::to_value(saved_preview).unwrap();
    assert_eq!(wire["revision"]["commit"], root.commit);
    assert_eq!(wire["chapter"], SECOND);
    assert_eq!(
        wire["document"].as_str().unwrap(),
        project.chapter(SECOND).unwrap()
    );
    assert!(project
        .preview_history(&"f".repeat(40), Some(&first))
        .is_err());
    assert_eq!(project.history_summary().commit, active);
    assert_eq!(read_ref(&folder), root.commit);
    drop(project);
    assert_eq!(
        Project::open_history(&folder)
            .unwrap()
            .history_summary()
            .commit,
        active
    );
}

#[test]
fn history_move_reads_only_requested_changed_bodies_and_serializes_the_wire_shape() {
    const THIRD: &str = "33333333333333333333333333333333";
    let (_temp, folder, mut project) = merge_fixture();
    let mut initial = project.summary();
    initial.chapters.push(Chapter {
        id: THIRD.into(),
        title: "Unchanged".into(),
    });
    let saved = project
        .save(
            "seed unchanged chapter".into(),
            initial.commit,
            initial.chapters.clone(),
            vec![ChapterEdit {
                id: THIRD.into(),
                document: String::from_utf8(format::BLANK.to_vec()).unwrap(),
            }],
            &[],
        )
        .unwrap();
    let first = initial.chapters[0].id.clone();
    let alternate = project
        .record_history(
            saved.commit.clone(),
            initial.chapters.clone(),
            vec![
                ChapterEdit {
                    id: first.clone(),
                    document: merged_document(),
                },
                ChapterEdit {
                    id: SECOND.into(),
                    document: FIRST_BODY.into(),
                },
            ],
            &[],
        )
        .unwrap();
    let alternate = serde_json::to_value(alternate).unwrap();
    let alternate = alternate["commit"].as_str().unwrap();
    for id in [SECOND, THIRD] {
        let oid = project.current().files.chapters[id].to_string();
        let (prefix, name) = oid.split_at(2);
        fs::remove_file(folder.join(".git/objects").join(prefix).join(name)).unwrap();
    }
    let undo = serde_json::from_value(serde_json::json!({ "kind": "undo" })).unwrap();
    project.move_history(alternate, undo, vec![]).unwrap();
    let direction = serde_json::json!({ "kind": "visit", "commit": alternate });
    let rejected = serde_json::from_value(direction.clone()).unwrap();
    assert!(project
        .move_history(&saved.commit, rejected, vec![SECOND.into()])
        .is_err());
    let visit = serde_json::from_value(direction).unwrap();
    let selected = project
        .move_history(&saved.commit, visit, vec![first.clone(), THIRD.into()])
        .unwrap();
    let selected = serde_json::to_value(selected).unwrap();
    let body =
        String::from_utf8(format::encode_document(merged_document().as_bytes()).unwrap()).unwrap();
    let mut changed = vec![first.clone(), SECOND.into()];
    changed.sort();
    assert_eq!(
        selected,
        serde_json::json!({
            "current": { "commit": alternate, "title": "Manuscript", "chapters": initial.chapters },
            "changed": changed,
            "bodies": { (first): body },
        })
    );
}

#[test]
fn history_publication_retains_both_tips_before_moving_main() {
    let (_temp, folder, mut project) = merge_fixture();
    let saved = project.summary();
    let first = saved.chapters[0].clone();
    let alternate = project
        .record_history(
            saved.commit.clone(),
            vec![first.clone()],
            vec![ChapterEdit {
                id: first.id.clone(),
                document: merged_document(),
            }],
            &[SECOND.into()],
        )
        .unwrap();
    let alternate = serde_json::to_value(alternate).unwrap();
    let chosen = alternate["commit"].as_str().unwrap();
    let refs = folder.join(".git/refs").join(git::HISTORY_REFS);
    fs::remove_file(refs.join(chosen)).unwrap();
    let old_ref = refs.join(&saved.commit);
    fs::write(&old_ref, b"invalid history ref\n").unwrap();
    let before_index = fs::read(folder.join(".git/index")).unwrap();
    let before_manifest = fs::read(folder.join(MANIFEST)).unwrap();
    assert!(project
        .save_history("bad ref".into(), saved.commit.clone(), chosen.into())
        .is_err());
    assert_eq!(fs::read(&old_ref).unwrap(), b"invalid history ref\n");
    assert_eq!(read_ref(&folder), saved.commit);
    fs::remove_file(&old_ref).unwrap();

    project.fault = Some(Boundary::BeforePublish);
    assert!(project
        .save_history("before".into(), saved.commit.clone(), chosen.into())
        .is_err());
    assert_eq!(
        fs::read_to_string(old_ref).unwrap(),
        format!("{}\n", saved.commit)
    );
    assert_eq!(
        fs::read_to_string(refs.join(chosen)).unwrap(),
        format!("{chosen}\n")
    );
    assert_eq!(read_ref(&folder), saved.commit);
    assert_eq!(fs::read(folder.join(".git/index")).unwrap(), before_index);
    assert_eq!(fs::read(folder.join(MANIFEST)).unwrap(), before_manifest);
    let retired = folder.join(CHAPTERS).join(format::filename(SECOND));
    assert!(retired.is_file());
    assert_eq!(project.check_save("before", &saved.commit).unwrap(), None);

    let restored = visit_history(&mut project, &saved.commit, vec![SECOND.into()]);
    assert!(restored["bodies"][SECOND].is_string());
    let merged = visit_history(&mut project, chosen, vec![SECOND.into()]);
    assert!(merged["changed"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!(SECOND)));
    assert_eq!(merged["bodies"], serde_json::json!({}));
    let receipt = project
        .save_history("merge".into(), saved.commit, chosen.into())
        .unwrap();
    assert!(receipt.visible_files_current && receipt.index_current);
    assert!(!retired.exists());
    drop(project);
    let reopened = Project::open(&folder).unwrap();
    assert_eq!(reopened.summary().commit, chosen);
    assert_eq!(reopened.summary().chapters, vec![first.clone()]);
    assert_merge_body(&reopened, &first.id);
}

#[test]
fn history_saves_and_undoes_a_merge_across_four_loaded_chapters() {
    let (_temp, folder, mut project) = fixture();
    let mut initial = project.summary();
    initial.chapters.extend((2..=5).map(|number| Chapter {
        id: format!("{number:032x}"),
        title: format!("Chapter {number}"),
    }));
    let [second, third, unrelated] = [
        "Cut from chapter two",
        "Cut from chapter three",
        "Unrelated",
    ]
    .map(|text| {
        serde_json::json!({
            "type": "doc",
            "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": text }] }],
        })
        .to_string()
    });
    let documents = [FIRST_BODY, &second, &third, DOCUMENT, &unrelated];
    let seed_edits = initial
        .chapters
        .iter()
        .zip(documents)
        .map(|(chapter, document)| ChapterEdit {
            id: chapter.id.clone(),
            document: document.into(),
        })
        .collect();
    let chapters = initial.chapters;
    let seeded = project
        .save(
            "seed wide merge".into(),
            initial.commit,
            chapters.clone(),
            seed_edits,
            &[],
        )
        .unwrap();
    assert!(seeded.visible_files_current && seeded.index_current);

    let first = &chapters[0].id;
    let unrelated_id = &chapters[4].id;
    let chapter_dir = folder.join(CHAPTERS);
    let unrelated_path = chapter_dir.join(format::filename(unrelated_id));
    let unrelated_bytes = fs::read(&unrelated_path).unwrap();
    let retired: Vec<_> = chapters[1..4]
        .iter()
        .map(|chapter| chapter.id.clone())
        .collect();
    let outline = vec![chapters[0].clone(), chapters[4].clone()];
    let merge_edit = || ChapterEdit {
        id: first.clone(),
        document: merged_document(),
    };
    let before = history_graph(&project);
    let error = project
        .record_history(
            seeded.commit.clone(),
            outline.clone(),
            vec![merge_edit()],
            &retired[..2],
        )
        .err()
        .expect("partial retirement must be rejected");
    assert!(error.to_string().contains("exactly match"));
    assert_eq!(project.current().commit.to_string(), seeded.commit);
    assert_eq!(history_graph(&project), before);

    let recorded = project
        .record_history(
            seeded.commit.clone(),
            outline.clone(),
            vec![merge_edit()],
            &retired,
        )
        .unwrap();
    let recorded = serde_json::to_value(recorded).unwrap();
    let merged_commit = recorded["commit"].as_str().unwrap();
    assert_eq!(recorded["parent"], seeded.commit);
    assert_eq!(read_ref(&folder), seeded.commit);
    for id in &retired {
        assert!(chapter_dir.join(format::filename(id)).is_file());
    }

    let published = project
        .save_history(
            "publish wide merge".into(),
            seeded.commit.clone(),
            merged_commit.into(),
        )
        .unwrap();
    assert_eq!(published.commit, merged_commit);
    assert!(published.visible_files_current && published.index_current);
    assert_eq!(read_ref(&folder), merged_commit);
    assert_eq!(fs::read(&unrelated_path).unwrap(), unrelated_bytes);
    for id in &retired {
        assert!(!chapter_dir.join(format::filename(id)).exists());
    }
    drop(project);

    let mut reopened = Project::open_history(&folder).unwrap();
    assert_eq!(reopened.summary().commit, merged_commit);
    assert_eq!(reopened.summary().chapters, outline);
    let merged = format::encode_document(merged_document().as_bytes()).unwrap();
    assert_eq!(reopened.chapter(first).unwrap().as_bytes(), merged);
    assert_eq!(
        reopened.chapter(unrelated_id).unwrap().as_bytes(),
        unrelated_bytes
    );

    let loaded: Vec<_> = chapters[..4]
        .iter()
        .map(|chapter| chapter.id.clone())
        .collect();
    let undo = reopened
        .move_history(merged_commit, HistoryMove::Undo, loaded.clone())
        .unwrap()
        .unwrap();
    let undo = serde_json::to_value(undo).unwrap();
    assert_eq!(undo["current"]["commit"], seeded.commit);
    assert_eq!(undo["current"]["chapters"], serde_json::json!(chapters));
    for (chapter, document) in chapters.iter().zip(documents) {
        let original = format::encode_document(document.as_bytes()).unwrap();
        assert_eq!(
            reopened.chapter(&chapter.id).unwrap().as_bytes(),
            original,
            "{}",
            chapter.title
        );
    }
    let mut changed = loaded.clone();
    changed.sort();
    assert_eq!(undo["changed"], serde_json::json!(changed));
    let restored = undo["bodies"].as_object().unwrap();
    assert_eq!(restored.len(), loaded.len());
    for id in &loaded {
        assert_eq!(restored[id], reopened.chapter(id).unwrap());
    }
    assert_eq!(read_ref(&folder), merged_commit);

    let redo = reopened
        .move_history(&seeded.commit, HistoryMove::Redo, loaded)
        .unwrap()
        .unwrap();
    let redo = serde_json::to_value(redo).unwrap();
    assert_eq!(redo["current"]["commit"], merged_commit);
    assert_eq!(redo["current"]["chapters"], serde_json::json!(outline));
    assert_eq!(redo["changed"], undo["changed"]);
    assert_eq!(
        redo["bodies"],
        serde_json::json!({ (first): String::from_utf8(merged).unwrap() })
    );
}

mod desktop_clipboard_fixture {
    use super::*;

    fn paragraph(content: Vec<Value>) -> Value {
        serde_json::json!({ "type": "paragraph", "content": content })
    }

    fn text(value: &str) -> Value {
        serde_json::json!({ "type": "text", "text": value })
    }

    fn marked(value: &str, kind: &str) -> Value {
        serde_json::json!({ "type": "text", "text": value, "marks": [{ "type": kind }] })
    }

    fn small_chapters() -> Vec<Vec<Value>> {
        vec![
            vec![paragraph(vec![
                text("KEEP LEFT "),
                marked("orange", "bold"),
            ])],
            vec![paragraph(vec![marked("violet", "italic")])],
            vec![paragraph(vec![marked("green", "bold")])],
            vec![
                paragraph(vec![marked("indigo", "italic"), text(" KEEP RIGHT")]),
                serde_json::json!({ "type": "pageEnd" }),
                paragraph(vec![text("AFTER BREAK")]),
            ],
            vec![paragraph(vec![text("UNCHANGED CHAPTER")])],
        ]
    }

    fn large_chapters() -> Vec<Vec<Value>> {
        let passage =
            "At sunset the water shone and the boats turned toward the familiar harbor. ".repeat(4);
        (1..=16)
            .map(|chapter| {
                (1..=192)
                    .map(|number| {
                        let value = match (chapter, number) {
                            (1, 1) => "KEEP LEFT | Begin selected text.".to_owned(),
                            (16, 192) => "End selected text. | KEEP RIGHT".to_owned(),
                            _ => format!(
                                "Chapter {chapter}, paragraph {number}. {}",
                                passage.trim_end()
                            ),
                        };
                        paragraph(vec![text(&value)])
                    })
                    .collect()
            })
            .collect()
    }

    fn seed_project(parent: &Path, title: &str, chapters: Vec<Vec<Value>>) {
        let mut project = Project::create(parent, title).unwrap();
        let base = project.summary();
        let mut outline = base.chapters;
        outline.extend((2..=chapters.len()).map(|number| Chapter {
            id: format!("{number:032x}"),
            title: format!("Chapter {number}"),
        }));
        let documents: Vec<_> = chapters
            .into_iter()
            .map(|content| serde_json::json!({ "type": "doc", "content": content }))
            .collect();
        let edits = outline
            .iter()
            .zip(&documents)
            .map(|(chapter, doc)| ChapterEdit {
                id: chapter.id.clone(),
                document: doc.to_string(),
            })
            .collect();
        let saved = project
            .save(
                "seed clipboard check".into(),
                base.commit,
                outline.clone(),
                edits,
                &[],
            )
            .unwrap();
        assert!(saved.visible_files_current && saved.index_current);
        drop(project);

        let reopened = Project::open(&parent.join(title)).unwrap();
        let summary = reopened.summary();
        assert_eq!(summary.commit, saved.commit);
        assert_eq!(summary.chapters, outline);
        for (chapter, expected) in outline.iter().zip(documents) {
            let body = reopened.chapter(&chapter.id).unwrap();
            let actual: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(actual, expected, "{}", chapter.title);
        }
    }

    #[test]
    #[ignore = "generates disposable projects for the interactive desktop clipboard check"]
    fn prepare_git_undo_clipboard_projects() {
        let temp = tempfile::Builder::new()
            .prefix("wide-git-undo-clipboard-")
            .tempdir()
            .unwrap();
        let parent = temp.path().canonicalize().unwrap();
        seed_project(&parent, "Clipboard Check", small_chapters());
        seed_project(&parent, "Clipboard Stress", large_chapters());
        // Keep only the generated folder after both projects have reopened successfully.
        let _ = temp.keep();
        println!("Generated projects: {}", parent.display());
    }
}

mod history_benchmark {
    use std::time::{Duration, Instant};

    use super::{write_profile::PriorScratchSync, *};

    const ROUNDS: usize = 5;
    const STOP_AT: Duration = Duration::from_millis(900);
    const CHANGED_CHAPTERS: [usize; 10] = [1, 2, 4, 8, 16, 32, 64, 128, 256, 512];
    const PARAGRAPHS: usize = 24;
    const WORDS_PER_PARAGRAPH: usize = 64;
    const WORDS: &[&str] = &[
        "across", "again", "alley", "apple", "behind", "birds", "bridge", "carry", "clouds",
        "distant", "door", "early", "field", "garden", "glass", "green", "inside", "island",
        "lantern", "leaves", "morning", "night", "open", "paper", "quiet", "rain", "river",
        "shadow", "slowly", "stairs", "stone", "summer",
    ];

    fn paragraph(seed: usize) -> Value {
        // Deterministic variation keeps each chapter distinct without using manuscript data.
        let mut state = seed as u32;
        let mut words = Vec::with_capacity(WORDS_PER_PARAGRAPH);
        for _ in 0..WORDS_PER_PARAGRAPH {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            words.push(WORDS[((state >> 16) as usize) % WORDS.len()]);
        }
        serde_json::json!({
            "type": "paragraph",
            "content": [{ "type": "text", "text": words.join(" ") }]
        })
    }

    fn document(blocks: &[Value]) -> String {
        serde_json::json!({ "type": "doc", "content": blocks }).to_string()
    }

    type Phases = Vec<(&'static str, Duration)>;

    struct Sample {
        seed_bytes: usize,
        edit_bytes: usize,
        record: Duration,
        save: Duration,
        record_phases: Phases,
        save_phases: Phases,
    }

    fn time_write<T>(
        profile: Option<PriorScratchSync>,
        write: impl FnOnce() -> T,
    ) -> (T, Duration, Phases) {
        let start = Instant::now();
        let (result, phases) = match profile {
            Some(sync) => write_profile::collect_with_prior_scratch_sync(sync, write),
            None => (write(), Vec::new()),
        };
        (result, start.elapsed(), phases)
    }

    fn sample(project_chapters: usize, changed_chapters: usize, merge: bool) -> Sample {
        let bodies: Vec<Vec<_>> = (0..project_chapters)
            .map(|chapter| {
                let first = chapter * PARAGRAPHS;
                (first..first + PARAGRAPHS).map(paragraph).collect()
            })
            .collect();
        sample_bodies(
            bodies,
            changed_chapters,
            merge,
            project_chapters * PARAGRAPHS,
            None,
        )
    }

    fn sample_bodies(
        bodies: Vec<Vec<Value>>,
        changed_chapters: usize,
        merge: bool,
        replacement_seed: usize,
        profile: Option<PriorScratchSync>,
    ) -> Sample {
        let (_temp, folder, mut project) = fixture();
        let project_chapters = bodies.len();
        let base = project.summary();
        let mut outline = base.chapters;
        outline.extend((2..=project_chapters).map(|index| Chapter {
            id: format!("{index:032x}"),
            title: format!("Chapter {index}"),
        }));
        let seed: Vec<_> = outline
            .iter()
            .zip(&bodies)
            .map(|(chapter, blocks)| ChapterEdit {
                id: chapter.id.clone(),
                document: document(blocks),
            })
            .collect();
        let seed_bytes = seed.iter().map(|edit| edit.document.len()).sum();
        let mut expected: Vec<_> = seed.iter().map(|edit| edit.document.clone()).collect();
        let saved = project
            .save(
                "seed benchmark".into(),
                base.commit,
                outline.clone(),
                seed,
                &[],
            )
            .unwrap();
        assert!(saved.visible_files_current && saved.index_current);

        let mut retired = Vec::new();
        if merge {
            let mut merged = bodies[0].clone();
            merged.extend_from_slice(&bodies[1]);
            expected = vec![document(&merged)];
            retired.push(outline.pop().unwrap().id);
        } else {
            for index in 0..changed_chapters {
                let mut edited = bodies[index].clone();
                edited[0] = paragraph(replacement_seed + index);
                assert_ne!(edited[0], bodies[index][0]);
                expected[index] = document(&edited);
            }
        }
        let edits: Vec<_> = outline
            .iter()
            .zip(&expected)
            .take(changed_chapters)
            .map(|(chapter, document)| ChapterEdit {
                id: chapter.id.clone(),
                document: document.clone(),
            })
            .collect();
        let edit_bytes = edits.iter().map(|edit| edit.document.len()).sum();
        let record_base = saved.commit.clone();
        let record_outline = outline.clone();
        let record_profile = profile.map(|_| PriorScratchSync::AppDefault);
        let (recorded, record, record_phases) = time_write(record_profile, || {
            project.record_history(record_base, record_outline, edits, &retired)
        });
        let recorded = serde_json::to_value(recorded.unwrap()).unwrap();
        let selected = recorded["commit"].as_str().unwrap();
        assert_ne!(selected, saved.commit);
        assert_eq!(recorded["parent"], saved.commit);
        assert_eq!(read_ref(&folder), saved.commit);

        let attempt = "publish benchmark revision".into();
        let save_base = saved.commit;
        let save_target = selected.to_owned();
        let (receipt, save, save_phases) = time_write(profile, || {
            project.save_history(attempt, save_base, save_target)
        });
        let receipt = receipt.unwrap();
        assert!(receipt.visible_files_current && receipt.index_current);
        assert_eq!(receipt.commit, selected);
        assert_eq!(read_ref(&folder), selected);
        drop(project);

        let reopened = Project::open(&folder).unwrap();
        let summary = reopened.summary();
        assert_eq!(summary.commit, selected);
        assert_eq!(summary.chapters, outline);
        let manifest = fs::read(folder.join(MANIFEST)).unwrap();
        assert_eq!(manifest, reopened.saved.manifest.encode().unwrap());
        for (chapter, body) in outline.iter().zip(expected) {
            let bytes = format::encode_document(body.as_bytes()).unwrap();
            let version = reopened.chapter(&chapter.id).unwrap();
            assert!(
                version.as_bytes() == bytes,
                "Git body differs: {}",
                chapter.title
            );
            let visible =
                fs::read(folder.join(CHAPTERS).join(format::filename(&chapter.id))).unwrap();
            assert!(visible == bytes, "Visible body differs: {}", chapter.title);
        }
        for id in retired {
            assert!(reopened.chapter(&id).is_err());
            let path = folder.join(CHAPTERS).join(format::filename(&id));
            assert!(!path.try_exists().unwrap());
        }

        Sample {
            seed_bytes,
            edit_bytes,
            record,
            save,
            record_phases,
            save_phases,
        }
    }

    fn ms(duration: Duration) -> f64 {
        duration.as_secs_f64() * 1_000.0
    }

    fn stats(mut times: Vec<Duration>) -> (f64, f64) {
        times.sort_unstable();
        let low = times[(times.len() - 1) / 2];
        let high = times[times.len() / 2];
        ((ms(low) + ms(high)) / 2.0, ms(*times.last().unwrap()))
    }

    fn measure(project_chapters: usize, changed_chapters: usize, merge: bool) -> bool {
        let workload = if merge { "merge" } else { "edit" };
        let mut samples = Vec::new();
        let mut stop = false;
        for round in 1..=ROUNDS {
            let sample = sample(project_chapters, changed_chapters, merge);
            let total = sample.record + sample.save;
            println!(
                "{workload} project={project_chapters} changed={changed_chapters} retired={} round={round} seed_bytes={} edit_bytes={} record_ms={:.3} save_ms={:.3} total_ms={:.3}",
                usize::from(merge), sample.seed_bytes, sample.edit_bytes,
                ms(sample.record), ms(sample.save), ms(total),
            );
            samples.push(sample);
            if total >= STOP_AT {
                stop = true;
                break;
            }
        }
        let (record_p50, record_max) = stats(samples.iter().map(|sample| sample.record).collect());
        let (save_p50, save_max) = stats(samples.iter().map(|sample| sample.save).collect());
        let (total_p50, total_max) = stats(
            samples
                .iter()
                .map(|sample| sample.record + sample.save)
                .collect(),
        );
        println!(
            "{workload} project={project_chapters} changed={changed_chapters} n={} record_ms(p50/max)={record_p50:.3}/{record_max:.3} save_ms(p50/max)={save_p50:.3}/{save_max:.3} total_ms(p50/max)={total_p50:.3}/{total_max:.3}",
            samples.len(),
        );
        stop
    }

    #[derive(Clone, Copy)]
    struct ScalingCase {
        chapters: usize,
        unchanged_paragraphs: usize,
        edited_paragraphs: usize,
    }

    const SCALING_BASELINE: ScalingCase = ScalingCase {
        chapters: 32,
        unchanged_paragraphs: 768,
        edited_paragraphs: PARAGRAPHS,
    };

    fn scaling_sample(case: ScalingCase, sync: PriorScratchSync) -> Sample {
        let count = case.chapters - 1;
        let mut bodies = vec![(0..case.edited_paragraphs).map(paragraph).collect()];
        // Keep the exact same unchanged paragraphs across the chapter-count sweep.
        // Only their distribution among chapter files and the JSON document wrappers differ.
        for index in 0..count {
            let first = index * case.unchanged_paragraphs / count;
            let end = (index + 1) * case.unchanged_paragraphs / count;
            bodies.push((10_000 + first..10_000 + end).map(paragraph).collect());
        }
        sample_bodies(bodies, 1, false, 1_000_000, Some(sync))
    }

    fn print_phase_stats(name: &str, samples: &[Sample], phases: impl Fn(&Sample) -> &Phases) {
        for (index, (label, _)) in phases(&samples[0]).iter().enumerate() {
            let times = samples.iter().map(|sample| {
                let (actual, elapsed) = phases(sample)[index];
                assert_eq!(*label, actual);
                elapsed
            });
            let (median, max) = stats(times.collect());
            println!("  {name} {label} ms(p50/max)={median:.3}/{max:.3}");
        }
    }

    fn phase_sum(phases: &Phases, select: impl Fn(&str) -> bool) -> Duration {
        phases
            .iter()
            .filter(|(label, _)| select(label))
            .map(|(_, time)| *time)
            .sum()
    }

    fn print_scaling_stats(case: ScalingCase, samples: &[Sample]) {
        let (record, record_max) = stats(samples.iter().map(|sample| sample.record).collect());
        let (save, save_max) = stats(samples.iter().map(|sample| sample.save).collect());
        let (visible, _) = stats(
            samples
                .iter()
                .map(|sample| {
                    phase_sum(&sample.save_phases, |label| label.contains("scan_visible_"))
                })
                .collect(),
        );
        let (prior_git, _) = stats(
            samples
                .iter()
                .map(|sample| {
                    phase_sum(&sample.save_phases, |label| {
                        label == "verify_prior_git_snapshot"
                    })
                })
                .collect(),
        );
        let (index, _) = stats(
            samples
                .iter()
                .map(|sample| {
                    phase_sum(&sample.save_phases, |label| {
                        matches!(
                            label,
                            "prepare_next_index_and_lock"
                                | "verify_previous_index"
                                | "recheck_previous_index_and_lock"
                                | "replace_index"
                        )
                    })
                })
                .collect(),
        );
        let sample = &samples[0];
        println!(
            "chapters={} unchanged_paragraphs={} edited_paragraphs={} seed_bytes={} edit_bytes={} n={} record_ms(p50/max)={record:.3}/{record_max:.3} save_ms(p50/max)={save:.3}/{save_max:.3} save_phase_p50_ms(visible/prior_git/index)={visible:.3}/{prior_git:.3}/{index:.3}",
            case.chapters, case.unchanged_paragraphs, case.edited_paragraphs,
            sample.seed_bytes, sample.edit_bytes, samples.len(),
        );
        print_phase_stats("record", samples, |sample| &sample.record_phases);
        print_phase_stats("save", samples, |sample| &sample.save_phases);
    }

    #[test]
    #[ignore = "opt-in one-chapter history scaling profile; run in release with --ignored --nocapture"]
    fn benchmark_one_chapter_write_scaling() {
        let layouts = [2, 8, 32, 128].map(|chapters| ScalingCase {
            chapters,
            ..SCALING_BASELINE
        });
        let sizes = [96, 384, 3_072].map(|unchanged_paragraphs| ScalingCase {
            unchanged_paragraphs,
            ..SCALING_BASELINE
        });
        let edited_sizes = [96, 384, 768].map(|edited_paragraphs| ScalingCase {
            edited_paragraphs,
            ..SCALING_BASELINE
        });
        let cases: Vec<_> = layouts
            .into_iter()
            .chain(sizes)
            .chain(edited_sizes)
            .collect();
        let mut timings: Vec<_> = cases.iter().map(|_| Vec::with_capacity(ROUNDS)).collect();
        // Rotate the case order so each size runs at several points in the sweep.
        for round in 0..ROUNDS {
            for offset in 0..cases.len() {
                let index = (offset + round) % cases.len();
                // Reproduce the synced path used in the original scaling profile.
                timings[index].push(scaling_sample(
                    cases[index],
                    PriorScratchSync::ForceSyncForBenchmark,
                ));
            }
        }
        for (case, samples) in cases.into_iter().zip(timings) {
            print_scaling_stats(case, &samples);
        }
    }

    fn assert_prior_scratch_sync(phases: &Phases, expected: bool) {
        let measured = |name| phases.iter().any(|(label, _)| *label == name);
        assert!(measured("prior_detail_create_and_write_scratch_object"));
        assert!(measured("prior_detail_verify_object_and_hash"));
        assert!(measured("prior_detail_validate_authored_json"));
        assert_eq!(measured("prior_detail_sync_scratch_object"), expected);
    }

    #[test]
    fn both_scratch_sync_modes_refuse_external_chapter_changes() {
        for sync in [
            PriorScratchSync::ForceSyncForBenchmark,
            PriorScratchSync::AppDefault,
        ] {
            let (_temp, folder, mut project) = merge_fixture();
            let base = project.summary();
            let untouched = folder.join(CHAPTERS).join(format::filename(SECOND));
            let edit = ChapterEdit {
                id: base.chapters[0].id.clone(),
                document: document(&[paragraph(123)]),
            };
            project
                .record_history(base.commit.clone(), base.chapters, vec![edit], &[])
                .unwrap();
            let selected = project.current().commit.to_string();
            let outside_edit = document(&[paragraph(456)]);
            fs::write(&untouched, &outside_edit).unwrap();
            let before_index = fs::read(folder.join(".git/index")).unwrap();
            let (result, phases) = write_profile::collect_with_prior_scratch_sync(sync, || {
                project.save_history("outside edit".into(), base.commit.clone(), selected.clone())
            });
            assert_prior_scratch_sync(&phases, sync == PriorScratchSync::ForceSyncForBenchmark);
            let error = result.err().unwrap().to_string();
            assert!(error.contains("changed outside the app"), "{error}");
            assert_eq!(read_ref(&folder), base.commit);
            assert_eq!(project.current().commit.to_string(), selected);
            assert_eq!(fs::read(folder.join(".git/index")).unwrap(), before_index);
            assert_eq!(fs::read_to_string(untouched).unwrap(), outside_edit);
        }
    }

    fn scratch_sync_pair(case: ScalingCase, skip_first: bool) -> (Sample, Sample) {
        let baseline = PriorScratchSync::ForceSyncForBenchmark;
        let variant = PriorScratchSync::AppDefault;
        let (synced, unsynced) = if skip_first {
            let unsynced = scaling_sample(case, variant);
            (scaling_sample(case, baseline), unsynced)
        } else {
            (
                scaling_sample(case, baseline),
                scaling_sample(case, variant),
            )
        };
        assert_prior_scratch_sync(&synced.save_phases, true);
        assert_prior_scratch_sync(&unsynced.save_phases, false);
        assert_eq!(synced.seed_bytes, unsynced.seed_bytes);
        assert_eq!(synced.edit_bytes, unsynced.edit_bytes);
        (synced, unsynced)
    }

    fn print_scratch_sync_trial(case: ScalingCase, arm: &str, samples: &[Sample]) {
        let (save, max_save) = stats(samples.iter().map(|sample| sample.save).collect());
        let (prior, max_prior) = stats(
            samples
                .iter()
                .map(|sample| {
                    phase_sum(&sample.save_phases, |label| {
                        label == "verify_prior_git_snapshot"
                    })
                })
                .collect(),
        );
        let (sync, _) = stats(
            samples
                .iter()
                .map(|sample| {
                    phase_sum(&sample.save_phases, |label| {
                        label == "prior_detail_sync_scratch_object"
                    })
                })
                .collect(),
        );
        println!("chapters={} arm={arm} n={} save_ms(p50/max)={save:.3}/{max_save:.3} prior_ms(p50/max)={prior:.3}/{max_prior:.3} scratch_sync_ms(p50)={sync:.3}", case.chapters, samples.len());
        print_phase_stats("save", samples, |sample| &sample.save_phases);
    }

    #[test]
    #[ignore = "opt-in scratch sync A/B benchmark; run in release with --ignored --nocapture"]
    fn benchmark_prior_scratch_sync_ab() {
        for chapters in [2, 8, 32, 128] {
            let case = ScalingCase {
                chapters,
                ..SCALING_BASELINE
            };
            let mut synced = Vec::with_capacity(ROUNDS);
            let mut unsynced = Vec::with_capacity(ROUNDS);
            for round in 0..ROUNDS {
                let (baseline, variant) = scratch_sync_pair(case, round % 2 == 1);
                println!("pair chapters={chapters} round={} seed_bytes={} edit_bytes={} save_ms(sync/no_sync)={:.3}/{:.3}", round + 1, baseline.seed_bytes, baseline.edit_bytes, ms(baseline.save), ms(variant.save));
                synced.push(baseline);
                unsynced.push(variant);
            }
            print_scratch_sync_trial(case, "sync", &synced);
            print_scratch_sync_trial(case, "no_sync", &unsynced);
        }
    }

    #[test]
    #[ignore = "opt-in native history benchmark; run in release with --ignored --nocapture"]
    fn benchmark_record_and_save_history() {
        // Bytes in the report are compact chapter JSON, excluding the outline.
        // The intervals exclude fixture setup, input preparation, and verification.
        println!("{ROUNDS} fresh projects per workload; {PARAGRAPHS} paragraphs × {WORDS_PER_PARAGRAPH} words per seeded chapter; stop after one pair reaches {} ms", STOP_AT.as_millis());
        if !measure(2, 1, true) {
            for changed in CHANGED_CHAPTERS {
                if measure(changed.max(32), changed, false) {
                    println!("Stopped escalation at {changed} changed chapters.");
                    return;
                }
            }
            println!(
                "Reached workload cap: {} changed chapters.",
                CHANGED_CHAPTERS.last().unwrap()
            );
        } else {
            println!("Stopped before chapter-count sweep after the merge reached the time limit.");
        }
    }
}

fn merged_document() -> String {
    let first: Value = serde_json::from_str(FIRST_BODY).unwrap();
    let second: Value = serde_json::from_str(DOCUMENT).unwrap();
    let mut blocks = first["content"].as_array().unwrap().clone();
    blocks.extend_from_slice(second["content"].as_array().unwrap());
    serde_json::json!({ "type": "doc", "content": blocks }).to_string()
}

fn save_merge(project: &mut Project, attempt: &str) -> Result<Receipt> {
    let summary = project.summary();
    let first = summary.chapters[0].clone();
    let edit = ChapterEdit {
        id: first.id.clone(),
        document: merged_document(),
    };
    project.save(
        attempt.into(),
        summary.commit,
        vec![first],
        vec![edit],
        &[SECOND.into()],
    )
}

fn assert_merge_body(project: &Project, first: &str) {
    let merged = project.chapter(first).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&merged).unwrap(),
        serde_json::from_str::<Value>(&merged_document()).unwrap()
    );
    assert!(project.chapter(SECOND).is_err());
}

fn assert_old_chapters(project: &Project, previous: &Summary) {
    let scratch = Scratch::new().unwrap();
    let prior = Oid::from_str(&previous.commit).unwrap();
    let old = Files::read(&scratch, &project.objects, prior).unwrap();
    let manifest = scratch
        .read(
            &project.objects,
            old.manifest,
            ObjectType::Blob,
            MANIFEST_LIMIT,
        )
        .unwrap();
    assert_eq!(
        Manifest::decode(&manifest).unwrap().chapters,
        previous.chapters
    );
    for (id, original) in [
        (&previous.chapters[0].id, FIRST_BODY),
        (&previous.chapters[1].id, DOCUMENT),
    ] {
        let body = project.read_chapter(&scratch, old.chapters[id]).unwrap();
        assert_eq!(body, format::encode_document(original.as_bytes()).unwrap());
    }
}

#[test]
fn merge_save_carries_forward_a_chapter_not_read_by_the_editor() {
    const THIRD: &str = "33333333333333333333333333333333";
    let (_temp, folder, mut project) = merge_fixture();
    let mut seed = project.summary();
    let third = Chapter {
        id: THIRD.into(),
        title: "Unread chapter".into(),
    };
    seed.chapters.push(third.clone());
    let unread_body = ChapterEdit {
        id: third.id.clone(),
        document: DOCUMENT.into(),
    };
    let receipt = project
        .save(
            "seed unread chapter".into(),
            seed.commit,
            seed.chapters,
            vec![unread_body],
            &[],
        )
        .unwrap();
    assert!(receipt.visible_files_current && receipt.index_current);
    drop(project);

    let mut project = Project::open(&folder).unwrap();
    let previous = project.summary();
    let first = previous.chapters[0].clone();
    let merged = ChapterEdit {
        id: first.id.clone(),
        document: merged_document(),
    };
    let receipt = project
        .save(
            "merge loaded chapters".into(),
            previous.commit,
            vec![first.clone(), third.clone()],
            vec![merged],
            &[SECOND.into()],
        )
        .unwrap();
    assert!(receipt.visible_files_current && receipt.index_current);
    drop(project);

    let reopened = Project::open(&folder).unwrap();
    assert_merge_body(&reopened, &first.id);
    let unread = reopened.chapter(THIRD).unwrap();
    assert_eq!(
        unread.as_bytes(),
        format::encode_document(DOCUMENT.as_bytes()).unwrap()
    );
    assert_eq!(reopened.summary().chapters, vec![first, third]);
}

#[test]
fn saves_and_reopens_a_merge_with_the_original_revision_intact() {
    let (_temp, folder, mut project) = merge_fixture();
    let previous = project.summary();
    let attempt = "merge reply lost";
    let receipt = save_merge(&mut project, attempt).unwrap();
    assert!(receipt.visible_files_current && receipt.index_current);
    assert_eq!(
        project.check_save(attempt, &previous.commit).unwrap(),
        Some(receipt.clone())
    );
    let first = &previous.chapters[0].id;
    let chapter_dir = folder.join(CHAPTERS);
    assert!(!chapter_dir.join(format::filename(SECOND)).exists());
    assert_eq!(
        fs::read(chapter_dir.join(format::filename(first))).unwrap(),
        format::encode_document(merged_document().as_bytes()).unwrap()
    );
    let manifest = Manifest::decode(&fs::read(folder.join(MANIFEST)).unwrap()).unwrap();
    assert_eq!(manifest.chapters, previous.chapters[..1]);
    let index = git2::Index::open(&folder.join(".git/index")).unwrap();
    assert_eq!(index.len(), 2);
    let retired = format!("{CHAPTERS}/{}", format::filename(SECOND));
    assert!(index.get_path(retired.as_ref(), 0).is_none());
    let scratch = Scratch::new().unwrap();
    let bytes = scratch
        .read(
            &project.objects,
            project.saved.commit,
            ObjectType::Commit,
            4096,
        )
        .unwrap();
    let parent = format!("parent {}", previous.commit);
    assert_eq!(
        String::from_utf8(bytes).unwrap().lines().nth(1),
        Some(parent.as_str())
    );
    drop(project);
    let mut reopened = Project::open(&folder).unwrap();
    assert_eq!(reopened.summary().commit, receipt.commit);
    assert_eq!(reopened.summary().chapters, previous.chapters[..1]);
    assert_merge_body(&reopened, first);
    assert_old_chapters(&reopened, &previous);
    let restored_bodies = vec![
        ChapterEdit {
            id: first.clone(),
            document: FIRST_BODY.into(),
        },
        ChapterEdit {
            id: SECOND.into(),
            document: DOCUMENT.into(),
        },
    ];
    let restored = reopened
        .save(
            "save after undo".into(),
            receipt.commit,
            previous.chapters.clone(),
            restored_bodies,
            &[],
        )
        .unwrap();
    assert!(restored.visible_files_current && restored.index_current);
    assert_eq!(reopened.summary().chapters, previous.chapters);
    assert_eq!(
        fs::read(chapter_dir.join(format::filename(SECOND))).unwrap(),
        format::encode_document(DOCUMENT.as_bytes()).unwrap()
    );
}

#[test]
fn refuses_unapproved_or_mismatched_retirements_and_outside_chapter_edits() {
    let (_temp, folder, mut project) = merge_fixture();
    let previous = project.summary();
    let outline = previous.chapters[..1].to_vec();
    let index = fs::read(folder.join(".git/index")).unwrap();
    let path = folder.join(CHAPTERS).join(format::filename(SECOND));
    let original = fs::read(&path).unwrap();
    for retirements in [
        vec![],
        vec![SECOND.into(), SECOND.into()],
        vec![outline[0].id.clone()],
    ] {
        let error = project
            .save(
                "invalid retirements".into(),
                previous.commit.clone(),
                outline.clone(),
                vec![],
                &retirements,
            )
            .unwrap_err();
        assert!(error.to_string().contains("exactly match"));
    }
    let error = project
        .save(
            "not omitted".into(),
            previous.commit.clone(),
            previous.chapters.clone(),
            vec![],
            &[SECOND.into()],
        )
        .unwrap_err();
    assert!(error.to_string().contains("exactly match"));
    assert_eq!(fs::read(&path).unwrap(), original);
    fs::write(&path, b"outside edits").unwrap();
    assert!(save_merge(&mut project, "dirty retirement").is_err());
    assert_eq!(fs::read(&path).unwrap(), b"outside edits");
    assert_eq!(fs::read(folder.join(".git/index")).unwrap(), index);
    assert_eq!(read_ref(&folder), previous.commit);
    assert_eq!(
        project
            .check_save("dirty retirement", &previous.commit)
            .unwrap(),
        None
    );
}

#[test]
fn keeps_changed_or_replaced_retirement_files_after_publication() {
    fn change(dir: &Dir, name: &str) {
        dir.write(name, b"outside edits").unwrap();
    }
    fn replace(dir: &Dir, name: &str) {
        let original = dir.read(name).unwrap();
        dir.rename(name, dir, "moved chapter").unwrap();
        disk::write_new(dir, name, &original).unwrap();
    }
    for mutation in [change as fn(&Dir, &str), replace] {
        let (temp, folder, mut project) = merge_fixture();
        let previous = project.summary();
        let index = fs::read(folder.join(".git/index")).unwrap();
        project.before_retirement = Some(mutation);
        let receipt = save_merge(&mut project, "saved before outside change").unwrap();
        assert!(!receipt.visible_files_current && !receipt.index_current);
        assert_eq!(read_ref(&folder), receipt.commit);
        assert_eq!(
            project
                .check_save("saved before outside change", &previous.commit)
                .unwrap(),
            Some(receipt)
        );
        let path = folder.join(CHAPTERS).join(format::filename(SECOND));
        let bytes = fs::read(&path).unwrap();
        if path.with_file_name("moved chapter").exists() {
            assert_eq!(bytes, format::encode_document(DOCUMENT.as_bytes()).unwrap());
        } else {
            assert_eq!(bytes, b"outside edits");
        }
        assert_eq!(fs::read(folder.join(".git/index")).unwrap(), index);
        assert!(save_first(&mut project, "blocked after refresh").is_err());
        let first = &previous.chapters[0].id;
        assert_merge_body(&project, first);
        assert_old_chapters(&project, &previous);
        let parent = temp.path().canonicalize().unwrap();
        project.copy_saved(&parent).unwrap();
        let copy = Project::open(&parent.join("Manuscript (saved copy)")).unwrap();
        assert_merge_body(&copy, first);
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn save_refuses_a_changed_saved_blob_even_when_visible_files_match() {
    let (_temp, folder, mut project) = merge_fixture();
    let before = project.summary();
    let first = &before.chapters[0].id;
    let object_path = |id: &str| {
        let oid = project.saved.files.chapters[id].to_string();
        let (prefix, name) = oid.split_at(2);
        folder.join(".git/objects").join(prefix).join(name)
    };
    // Both files contain valid loose objects, but the copied bytes belong to a different ID.
    let unrelated_bytes = fs::read(object_path(first)).unwrap();
    fs::write(object_path(SECOND), unrelated_bytes).unwrap();
    let index_path = folder.join(".git/index");
    let original_index = fs::read(&index_path).unwrap();
    let visible_path = folder.join(CHAPTERS).join(format::filename(first));
    let original_visible = fs::read(&visible_path).unwrap();
    assert!(save_first(&mut project, "wrong saved object").is_err());
    assert_eq!(read_ref(&folder), before.commit);
    assert_eq!(fs::read(index_path).unwrap(), original_index);
    assert_eq!(fs::read(visible_path).unwrap(), original_visible);
}

#[test]
fn open_reads_only_catalog_and_chapter_reads_stay_pinned() {
    let (_temp, folder, mut project) = fixture();
    let initial = project.summary();
    let id = &initial.chapters[0].id;
    let initial_body = project.chapter(id).unwrap();
    let receipt = save_first(&mut project, "next").unwrap();
    let changed = project.chapter(id).unwrap();
    let oid = project.saved.files.chapters[id].to_string();
    let (prefix, rest) = oid.split_at(2);
    let loose = folder.join(".git/objects").join(prefix).join(rest);
    drop(project);
    let compressed = fs::read(&loose).unwrap();
    fs::remove_file(&loose).unwrap();
    let mut pinned = Project::open(&folder).unwrap();
    assert_eq!(pinned.summary().commit, receipt.commit);
    assert!(pinned.chapter(id).is_err());
    fs::write(loose, compressed).unwrap();
    fs::write(
        folder.join(".git/refs/heads/main"),
        format!("{}\n", initial.commit),
    )
    .unwrap();
    assert_eq!(pinned.chapter(id).unwrap(), changed);
    assert_ne!(changed, initial_body);
    assert!(pinned.check_save("next", &initial.commit).is_err());
    assert!(save_first(&mut pinned, "stale").is_err());
    assert_eq!(read_ref(&folder), initial.commit);
}

#[test]
fn refuses_other_writer_existing_destination_and_foreign_folder() {
    let (temp, folder, project) = fixture();
    let parent = temp.path().canonicalize().unwrap();
    assert!(Project::open(&folder).is_err());
    assert!(Project::create(&parent, "Manuscript").is_err());
    let foreign = parent.join("foreign");
    fs::create_dir(&foreign).unwrap();
    fs::create_dir(foreign.join(".git")).unwrap();
    fs::write(foreign.join("project.json"), b"{}\n").unwrap();
    assert!(Project::open(&foreign).is_err());
    assert!(!foreign.join(".git").join(disk::WRITER).exists());
    drop(project);
    assert!(folder.join(".git").join(disk::WRITER).is_file());
    Project::open(&folder).unwrap();
}

#[test]
fn outside_files_index_and_git_lock_are_left_alone() {
    let (_temp, folder, mut project) = fixture();
    let summary = project.summary();
    let name = format::filename(&summary.chapters[0].id);
    let chapter = folder.join(CHAPTERS).join(name);
    let original = fs::read(&chapter).unwrap();
    fs::write(&chapter, b"outside prose").unwrap();
    assert!(save_first(&mut project, "dirty").is_err());
    assert_eq!(fs::read(&chapter).unwrap(), b"outside prose");
    assert_eq!(
        project.chapter(&summary.chapters[0].id).unwrap().as_bytes(),
        original
    );
    fs::write(&chapter, original).unwrap();
    let index = folder.join(".git/index");
    let clean = fs::read(&index).unwrap();
    fs::write(&index, b"unexpected staging index").unwrap();
    assert!(save_first(&mut project, "staged").is_err());
    assert_eq!(fs::read(&index).unwrap(), b"unexpected staging index");
    fs::write(&index, clean).unwrap();
    let lock = folder.join(".git/refs/heads/main.lock");
    fs::write(&lock, b"a competing Git writer").unwrap();
    assert!(save_first(&mut project, "branch locked").is_err());
    assert_eq!(fs::read(&lock).unwrap(), b"a competing Git writer");
    let unexpected = folder.join(CHAPTERS).join(format::filename(SECOND));
    fs::write(&unexpected, b"outside chapter").unwrap();
    fs::remove_file(lock).unwrap();
    assert!(save_first(&mut project, "extra").is_err());
    assert_eq!(fs::read(unexpected).unwrap(), b"outside chapter");
    assert_eq!(read_ref(&folder), summary.commit);
}

#[test]
fn stat_only_index_refresh_does_not_block_save() {
    let (_temp, folder, mut project) = fixture();
    let index_path = folder.join(".git/index");
    let original = fs::read(&index_path).unwrap();
    let chapter = &project.summary().chapters[0];
    let path = format!("{CHAPTERS}/{}", format::filename(&chapter.id));
    let mut index = git2::Index::open(&index_path).unwrap();
    let mut entry = index.get_path(path.as_ref(), 0).unwrap();
    entry.mtime = git2::IndexTime::new(123, 45);
    entry.file_size = 321;
    index.add(&entry).unwrap();
    index.write().unwrap();
    assert_ne!(fs::read(&index_path).unwrap(), original);
    assert!(
        save_first(&mut project, "after stat refresh")
            .unwrap()
            .index_current
    );
}

#[test]
fn desktop_file_browser_metadata_is_left_alone() {
    let (_temp, folder, mut project) = fixture();
    let root_metadata = folder.join(".DS_Store");
    let chapter_metadata = folder.join(CHAPTERS).join("desktop.ini");
    fs::write(&root_metadata, b"root view preferences").unwrap();
    fs::write(&chapter_metadata, b"chapter view preferences").unwrap();
    assert!(
        save_first(&mut project, "viewed files")
            .unwrap()
            .index_current
    );
    assert_eq!(fs::read(root_metadata).unwrap(), b"root view preferences");
    assert_eq!(
        fs::read(chapter_metadata).unwrap(),
        b"chapter view preferences"
    );
}

#[test]
fn refuses_unsupported_storage_layout() {
    let (_temp, folder, mut project) = fixture();
    let foreign = folder.join(".git/packed-refs");
    fs::write(&foreign, b"unexpected packed refs").unwrap();
    assert!(save_first(&mut project, "packed").is_err());
    assert_eq!(fs::read(&foreign).unwrap(), b"unexpected packed refs");
    drop(project);
    assert!(Project::open(&folder).is_err());
}

#[cfg(unix)]
#[test]
fn refuses_linked_paths_and_visible_files() {
    use std::os::unix::fs::symlink;

    let (temp, folder, mut project) = fixture();
    let parent = temp.path().canonicalize().unwrap();
    let chapter = folder
        .join(CHAPTERS)
        .join(format::filename(&project.summary().chapters[0].id));
    let outside = parent.join("outside.json");
    fs::rename(&chapter, &outside).unwrap();
    symlink(&outside, &chapter).unwrap();
    assert!(save_first(&mut project, "linked").is_err());
    assert!(fs::symlink_metadata(&chapter).unwrap().is_symlink());
    assert!(fs::read(&outside).unwrap().starts_with(b"{\n"));
    drop(project);
    let alias = parent.join("alias");
    symlink(&folder, &alias).unwrap();
    assert!(Project::open(&alias).is_err());
    assert!(Project::create(&alias, "created through alias").is_err());
}

#[test]
fn failures_before_publication_leave_main_visible_files_and_index_unchanged() {
    let (_temp, folder, mut project) = fixture();
    let summary = project.summary();
    let visible = fs::read(folder.join(MANIFEST)).unwrap();
    let index = fs::read(folder.join(".git/index")).unwrap();
    project.fault = Some(Boundary::BeforePublish);
    assert!(save_first(&mut project, "interrupted").is_err());
    assert_eq!(
        project.check_save("interrupted", &summary.commit).unwrap(),
        None
    );
    assert_eq!(read_ref(&folder), summary.commit);
    assert_eq!(fs::read(folder.join(MANIFEST)).unwrap(), visible);
    assert_eq!(fs::read(folder.join(".git/index")).unwrap(), index);
    assert!(!folder.join(".git/index.lock").exists());
    assert!(!folder.join(".git/refs/heads/main.lock").exists());
    assert!(save_first(&mut project, "retry").unwrap().index_current);
}

#[test]
fn failures_after_publication_confirm_and_copy_the_saved_revision() {
    for boundary in [Boundary::AfterPublish, Boundary::BeforeIndex] {
        let (temp, folder, mut project) = fixture();
        let summary = project.summary();
        let previous_index = fs::read(folder.join(".git/index")).unwrap();
        project.fault = Some(boundary);
        let receipt = save_first(&mut project, "reply lost after publish").unwrap();
        assert_eq!(
            receipt.visible_files_current,
            boundary == Boundary::BeforeIndex
        );
        assert!(!receipt.index_current);
        assert_eq!(read_ref(&folder), receipt.commit);
        assert_eq!(fs::read(folder.join(".git/index")).unwrap(), previous_index);
        assert_eq!(
            project
                .check_save("reply lost after publish", &summary.commit)
                .unwrap(),
            Some(receipt.clone())
        );
        assert!(save_first(&mut project, "blocked").is_err());
        let saved = project.chapter(&summary.chapters[0].id).unwrap();
        assert!(saved.contains("Café"));
        // Check Save depends on the branch, not on a successful working-file refresh.
        let chapters = folder.join(CHAPTERS);
        let moved = folder.join("moved-chapters");
        fs::rename(&chapters, &moved).unwrap();
        assert_eq!(
            project
                .check_save("reply lost after publish", &summary.commit)
                .unwrap(),
            Some(receipt.clone())
        );
        fs::rename(moved, chapters).unwrap();
        assert!(project.copy_saved(&folder).is_err());
        let parent = temp.path().canonicalize().unwrap();
        project.copy_saved(&parent).unwrap();
        assert!(project.copy_saved(&parent).is_err());
        let copy = Project::open(&parent.join("Manuscript (saved copy)")).unwrap();
        assert_eq!(copy.chapter(&summary.chapters[0].id).unwrap(), saved);
        assert_ne!(
            copy.saved.manifest.project_id,
            project.saved.manifest.project_id
        );
        let commit = Scratch::new()
            .unwrap()
            .read(&copy.objects, copy.saved.commit, ObjectType::Commit, 4096)
            .unwrap();
        assert!(!String::from_utf8(commit).unwrap().contains("\nparent "));
        assert_eq!(read_ref(&folder), receipt.commit);
        drop(project);
        let mut reopened = Project::open(&folder).unwrap();
        assert_eq!(reopened.chapter(&summary.chapters[0].id).unwrap(), saved);
        assert!(save_first(&mut reopened, "no automatic repair").is_err());
    }
}

#[test]
#[ignore = "subprocess helper"]
fn interrupted_save_child() {
    let folder = PathBuf::from(env::var_os(CHILD_PROJECT).unwrap());
    let mut project = Project::open(&folder).unwrap();
    if env::var_os(CHILD_MERGE).is_some() {
        save_merge(&mut project, "stopped merge writer").unwrap();
    } else {
        save_first(&mut project, "stopped writer").unwrap();
    }
    panic!("The test writer should have stopped before returning a receipt.");
}

enum StoppedWriter {
    Save,
    SaveMerge,
    Record,
    UpdateFiles,
}

fn stop_writer(folder: &Path, temp: &Path, stop: &str, writer: StoppedWriter) {
    let child = match writer {
        StoppedWriter::Save | StoppedWriter::SaveMerge => {
            "local_project::storage::tests::interrupted_save_child"
        }
        StoppedWriter::Record => "local_project::storage::tests::interrupted_record_child",
        StoppedWriter::UpdateFiles => {
            "local_project::storage::tests::interrupted_file_update_child"
        }
    };
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(["--exact", child, "--ignored"])
        .env(CHILD_PROJECT, folder)
        .env(CHILD_STOP, stop)
        .env("TMPDIR", temp)
        .env("TEMP", temp)
        .env("TMP", temp)
        .env_remove("PATH")
        .env_remove(CHILD_MERGE);
    if matches!(writer, StoppedWriter::SaveMerge) {
        command.env(CHILD_MERGE, "1");
    }
    let result = command.output().unwrap();
    assert_eq!(result.status.code(), Some(INTERRUPTED), "{result:?}");
}

fn interrupted_record_caret(chapter: &str) -> Value {
    serde_json::json!({
        "before": {"chapter": chapter, "block": 0, "offset": 0, "affinity": "after"},
        "after": {"chapter": chapter, "block": 0, "offset": 4, "affinity": "before"},
    })
}

#[test]
#[ignore = "subprocess helper"]
fn interrupted_record_child() {
    let folder = PathBuf::from(env::var_os(CHILD_PROJECT).unwrap());
    let mut project = Project::open_history(&folder).unwrap();
    let root = project.history_summary();
    let caret = interrupted_record_caret(&root.chapters[0].id);
    let edits = first_edit(&project);
    project
        .record_history_with_caret(
            root.commit,
            root.chapters,
            edits,
            &[],
            serde_json::from_value(caret).unwrap(),
        )
        .unwrap();
    panic!("The test writer should have stopped before returning a revision.");
}

#[test]
fn interrupted_record_preserves_the_published_files_and_a_complete_history_edge() {
    for (stop, selected) in [
        ("before-select-history", false),
        ("after-select-history", true),
    ] {
        let (temp, folder, project) = fixture();
        let root = project.summary();
        let chapter = &root.chapters[0].id;
        let chapter_path = folder.join(CHAPTERS).join(format::filename(chapter));
        let index_path = folder.join(".git/index");
        let published = fs::read(&chapter_path).unwrap();
        let index = fs::read(&index_path).unwrap();
        drop(project);

        let temp = temp.path().canonicalize().unwrap();
        stop_writer(&folder, &temp, stop, StoppedWriter::Record);
        let mut reopened = Project::open_history(&folder).unwrap();
        let active = reopened.history_summary().commit;
        let graph = history_graph(&reopened);
        let child = graph
            .as_array()
            .unwrap()
            .iter()
            .find(|revision| revision["parent"] == root.commit)
            .unwrap();
        let recorded = child["commit"].as_str().unwrap();
        assert_eq!(active, if selected { recorded } else { &root.commit });
        if !selected {
            visit_history(&mut reopened, recorded, vec![]);
        }
        assert_eq!(
            reopened.chapter(chapter).unwrap().as_bytes(),
            format::encode_document(DOCUMENT.as_bytes()).unwrap()
        );
        let undo = history_caret_visit(&mut reopened, recorded, HistoryMove::Undo);
        assert_eq!(undo["current"]["commit"], root.commit);
        assert_eq!(undo["caret"], interrupted_record_caret(chapter));
        assert_eq!(read_ref(&folder), root.commit);
        assert_eq!(fs::read(chapter_path).unwrap(), published);
        assert_eq!(fs::read(index_path).unwrap(), index);
    }
}

#[test]
#[ignore = "subprocess helper"]
fn interrupted_file_update_child() {
    let folder = PathBuf::from(env::var_os(CHILD_PROJECT).unwrap());
    let mut project = Project::open_history(&folder).unwrap();
    let active = project.history_summary();
    project
        .save_history(
            "stopped project file update".into(),
            active.published_commit.unwrap(),
            active.commit,
        )
        .unwrap();
    panic!("The test writer should have stopped before returning a file update receipt.");
}

#[test]
fn interrupted_file_update_reopens_the_active_merge_without_repairing_files_or_index() {
    for stop in ["before", "after", "before-index"] {
        let (temp, folder, mut project) = merge_fixture();
        let published = project.summary();
        let first = published.chapters[0].clone();
        let first_path = folder.join(CHAPTERS).join(format::filename(&first.id));
        let retired_path = folder.join(CHAPTERS).join(format::filename(SECOND));
        let manifest_path = folder.join(MANIFEST);
        let index_path = folder.join(".git/index");
        let original_first = fs::read(&first_path).unwrap();
        let original_retired = fs::read(&retired_path).unwrap();
        let original_manifest = fs::read(&manifest_path).unwrap();
        let original_index = fs::read(&index_path).unwrap();
        let merged = merged_document();
        project
            .record_history(
                published.commit.clone(),
                vec![first.clone()],
                vec![ChapterEdit {
                    id: first.id.clone(),
                    document: merged.clone(),
                }],
                &[SECOND.into()],
            )
            .unwrap();
        let active = project.history_summary().commit;
        drop(project);

        let temp = temp.path().canonicalize().unwrap();
        stop_writer(&folder, &temp, stop, StoppedWriter::UpdateFiles);
        let mut project = Project::open_history(&folder).unwrap();
        let reopened = project.history_summary();
        let expected_main = if stop == "before" {
            &published.commit
        } else {
            &active
        };
        assert_eq!(reopened.commit, active);
        assert_eq!(reopened.published_commit.as_ref(), Some(expected_main));
        assert_eq!(reopened.chapters, std::slice::from_ref(&first));
        assert_eq!(&read_ref(&folder), expected_main);
        assert_merge_body(&project, &first.id);
        assert_old_chapters(&project, &published);
        assert!(project
            .save_history(
                "refuse remaining lock".into(),
                expected_main.clone(),
                active
            )
            .is_err());

        let manifest = fs::read(manifest_path).unwrap();
        let first_body = fs::read(first_path).unwrap();
        if stop == "before-index" {
            assert_eq!(Manifest::decode(&manifest).unwrap().chapters, [first]);
            assert_eq!(
                first_body,
                format::encode_document(merged.as_bytes()).unwrap()
            );
            assert!(!retired_path.exists());
        } else {
            assert_eq!(manifest, original_manifest);
            assert_eq!(first_body, original_first);
            assert_eq!(fs::read(retired_path).unwrap(), original_retired);
        }
        assert_eq!(fs::read(index_path).unwrap(), original_index);
        assert!(folder.join(".git/index.lock").is_file());
    }
}

#[test]
fn fresh_reader_opens_the_published_state_after_a_writer_process_stops() {
    for stop in ["before", "after"] {
        let (temp, folder, project) = fixture();
        let summary = project.summary();
        let chapter_path = folder
            .join(CHAPTERS)
            .join(format::filename(&summary.chapters[0].id));
        let original = fs::read(&chapter_path).unwrap();
        let old_index = fs::read(folder.join(".git/index")).unwrap();
        drop(project);
        let temp = temp.path().canonicalize().unwrap();
        stop_writer(&folder, &temp, stop, StoppedWriter::Save);
        let mut reopened = Project::open(&folder).unwrap();
        let next = reopened.summary();
        let body = reopened.chapter(&summary.chapters[0].id).unwrap();
        if stop == "before" {
            assert_eq!(next.commit, summary.commit);
            assert_eq!(body.as_bytes(), original);
        } else {
            assert_ne!(next.commit, summary.commit);
            assert!(body.contains("Café"));
        }
        assert!(save_first(&mut reopened, "refuse remaining lock").is_err());
        reopened.copy_saved(&temp).unwrap();
        let copy = Project::open(&temp.join("Manuscript (saved copy)")).unwrap();
        assert_eq!(copy.chapter(&summary.chapters[0].id).unwrap(), body);
        assert_eq!(fs::read(&chapter_path).unwrap(), original);
        assert_eq!(fs::read(folder.join(".git/index")).unwrap(), old_index);
        assert!(folder.join(".git/index.lock").is_file());
    }
}

#[test]
fn interruption_preserves_a_complete_revision_before_and_after_chapter_retirement() {
    for stop in ["before", "after", "before-index"] {
        let (temp, folder, project) = merge_fixture();
        let previous = project.summary();
        let index_path = folder.join(".git/index");
        let original_index = fs::read(&index_path).unwrap();
        let retired_path = folder.join(CHAPTERS).join(format::filename(SECOND));
        let original_body = fs::read(&retired_path).unwrap();
        drop(project);
        let temp = temp.path().canonicalize().unwrap();
        stop_writer(&folder, &temp, stop, StoppedWriter::SaveMerge);
        let mut reopened = Project::open(&folder).unwrap();
        let committed = reopened.summary();
        if stop == "before" {
            assert_eq!(committed.commit, previous.commit);
            assert_eq!(committed.chapters, previous.chapters);
        } else {
            assert_ne!(committed.commit, previous.commit);
            assert_eq!(committed.chapters, previous.chapters[..1]);
            assert_merge_body(&reopened, &previous.chapters[0].id);
        }
        if stop == "before-index" {
            assert!(!retired_path.exists());
        } else {
            assert_eq!(fs::read(&retired_path).unwrap(), original_body);
        }
        assert_eq!(fs::read(&index_path).unwrap(), original_index);
        assert!(folder.join(".git/index.lock").is_file());
        assert_old_chapters(&reopened, &previous);
        assert!(save_first(&mut reopened, "refuse remaining lock").is_err());
        reopened.copy_saved(&temp).unwrap();
        let copy = Project::open(&temp.join("Manuscript (saved copy)")).unwrap();
        assert_eq!(copy.summary().chapters, committed.chapters);
        if stop != "before" {
            assert_merge_body(&copy, &previous.chapters[0].id);
        }
    }
}

#[test]
fn staged_new_entries_do_not_replace_a_destination_that_appeared_late() {
    let (_temp, folder, _project) = fixture();
    let dir = disk::native_dir(&folder.join(CHAPTERS)).unwrap();
    let name = format::filename(SECOND);
    let staged = Staged::temporary(&dir, b"captured prose").unwrap();
    disk::write_new(&dir, &name, b"new outside file").unwrap();
    assert!(staged.publish_new(&name, b"captured prose").is_err());
    assert_eq!(disk::read(&dir, &name, 100).unwrap(), b"new outside file");
}

#[test]
fn manifest_and_documents_refuse_unsupported_input() {
    let m = Manifest {
        version: format::VERSION,
        project_id: SECOND.into(),
        title: "Book".into(),
        chapters: vec![Chapter {
            id: "a".repeat(32),
            title: "Chapter".into(),
        }],
    };
    let bytes = m.encode().unwrap();
    let decoded = Manifest::decode(&bytes).unwrap();
    assert_eq!(decoded.chapters, m.chapters);
    let error = Manifest::decode(br#"{"version":2}"#).err().unwrap();
    assert!(error
        .to_string()
        .contains("Unsupported Writer's IDE project version"));
    let text = String::from_utf8(bytes).unwrap();
    assert!(Manifest::decode(text.replace(&"a".repeat(32), &"A".repeat(32)).as_bytes()).is_err());
    assert!(Manifest::decode(
        text.replace("\"version\": 1", "\"version\": 1, \"extra\": 0")
            .as_bytes()
    )
    .is_err());
    let mut duplicate = m;
    duplicate.chapters.push(duplicate.chapters[0].clone());
    assert!(duplicate.encode().is_err());
    let explicit_empty = br#"{"type":"doc","content":[{"type":"paragraph","content":[]}]}"#;
    let formatted = format::encode_document(explicit_empty).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&formatted).unwrap(),
        serde_json::from_slice::<Value>(explicit_empty).unwrap()
    );
    for invalid in [
        r#"{"type":"doc","content":[]}"#,
        r#"{"type":"doc","content":[{"type":"page"}]}"#,
        r#"{"type":"doc","content":[{"type":"heading","attrs":{"level":7}}]}"#,
        r#"{"type":"doc","content":[{"type":"paragraph","attrs":{"peer":true}}]}"#,
        r#"{"type":"doc","content":[{"type":"pageEnd","attrs":{"index":0}}]}"#,
        r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"x","marks":[{"type":"bold","attrs":{"value":1}}]}]}]}"#,
        r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"x","marks":[{"type":"bold"},{"type":"bold"}]}]}]}"#,
        r#"{"type":"doc","content":[{"type":"paragraph","content":null}]}"#,
    ] {
        assert!(
            format::encode_document(invalid.as_bytes()).is_err(),
            "accepted {invalid}"
        );
    }
}

#[test]
fn history_caret_reopens_and_follows_the_child_edge_for_undo_and_redo() {
    let (_temp, folder, mut project) = fixture();
    let root = project.summary();
    let first = root.chapters[0].clone();
    let mut chapters = root.chapters;
    chapters.push(Chapter {
        id: SECOND.into(),
        title: "Second".into(),
    });
    project
        .save(
            "seed caret test".into(),
            root.commit,
            chapters,
            vec![ChapterEdit {
                id: SECOND.into(),
                document: FIRST_BODY.into(),
            }],
            &[],
        )
        .unwrap();
    let parent = project.summary().commit;
    let expected = serde_json::json!({
        "before": {"chapter": SECOND, "block": 0, "offset": 4, "affinity": "before"},
        "after": {"chapter": first.id, "block": 0, "offset": 3, "affinity": "after"},
    });
    let record = project
        .record_history_with_caret(
            parent.clone(),
            vec![first.clone()],
            vec![ChapterEdit {
                id: first.id,
                document: r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"a🙂b"}]}]}"#.into(),
            }],
            &[SECOND.into()],
            serde_json::from_value(expected.clone()).unwrap(),
        )
        .unwrap();
    let child = serde_json::to_value(record).unwrap()["commit"]
        .as_str()
        .unwrap()
        .to_owned();
    drop(project);

    let mut project = Project::open_history(&folder).unwrap();
    assert_eq!(project.history_summary().commit, child);
    let undo = history_caret_visit(&mut project, &child, HistoryMove::Undo);
    assert_eq!(undo["current"]["commit"], parent);
    assert_eq!(undo["caret"], expected);
    assert_eq!(undo["bodies"], serde_json::json!({}));
    let redo = history_caret_visit(&mut project, &parent, HistoryMove::Redo);
    assert_eq!(redo["current"]["commit"], child);
    assert_eq!(redo["caret"], expected);
    assert_eq!(redo["bodies"], serde_json::json!({}));
    assert_eq!(read_ref(&folder), parent);

    let to_parent = HistoryMove::Visit {
        commit: parent.clone(),
    };
    let to_child = HistoryMove::Visit {
        commit: child.clone(),
    };
    assert!(history_caret_visit(&mut project, &child, to_parent)
        .get("caret")
        .is_none());
    assert!(history_caret_visit(&mut project, &parent, to_child)
        .get("caret")
        .is_none());
}

#[test]
fn history_caret_noop_keeps_legacy_save_and_history_fallback() {
    let (_temp, folder, mut project) = fixture();
    let root = project.summary().commit;
    save_first(&mut project, "legacy caret test").unwrap();
    let saved = project.summary();
    let graph = history_graph(&project);
    let caret = serde_json::json!({
        "before": null,
        "after": {"chapter": saved.chapters[0].id, "block": 0, "offset": 2, "affinity": "after"},
    });
    let same = project
        .record_history_with_caret(
            saved.commit.clone(),
            saved.chapters,
            vec![],
            &[],
            serde_json::from_value(caret).unwrap(),
        )
        .unwrap();
    assert_eq!(serde_json::to_value(same).unwrap()["commit"], saved.commit);
    assert_eq!(history_graph(&project), graph);
    assert_eq!(read_ref(&folder), saved.commit);

    let undo = history_caret_visit(&mut project, &saved.commit, HistoryMove::Undo);
    assert_eq!(undo["current"]["commit"], root);
    assert!(undo.get("caret").is_none());
    let redo = history_caret_visit(&mut project, &root, HistoryMove::Redo);
    assert_eq!(redo["current"]["commit"], saved.commit);
    assert!(redo.get("caret").is_none());
}

#[test]
fn history_caret_drops_an_endpoint_outside_its_chapter_catalog() {
    let (_temp, _folder, mut project) = fixture();
    let root = project.summary();
    let after = serde_json::json!({
        "chapter": root.chapters[0].id, "block": 0, "offset": 0, "affinity": "after",
    });
    let caret = serde_json::json!({
        "before": {"chapter": SECOND, "block": 0, "offset": 0, "affinity": "before"},
        "after": after,
    });
    let record = project
        .record_history_with_caret(
            root.commit,
            root.chapters,
            first_edit(&project),
            &[],
            serde_json::from_value(caret).unwrap(),
        )
        .unwrap();
    let commit = serde_json::to_value(record).unwrap();
    let undo = history_caret_visit(
        &mut project,
        commit["commit"].as_str().unwrap(),
        HistoryMove::Undo,
    );
    assert_eq!(undo["caret"], serde_json::json!({"after": after}));
}

#[test]
fn history_caret_ignores_malformed_persisted_metadata_in_both_directions() {
    let (_temp, _folder, mut project) = fixture();
    let root = project.summary().commit;
    let scratch = Scratch::new().unwrap();
    let (_, layout) = project.write_layout().unwrap();
    let id = &project.summary().chapters[0].id;
    let valid =
        format!(r#"{{"after":{{"chapter":"{id}","block":0,"offset":0,"affinity":"after"}}}}"#);
    let oversized = format!("{valid}{}", " ".repeat(256));
    let invalid_offset = valid.replace("\"offset\":0", "\"offset\":4294967296");
    let invalid_affinity = valid.replace("\"affinity\":\"after\"", "\"affinity\":\"near\"");
    let wrong_chapter = valid.replace(id, SECOND);
    let array_endpoint = format!(r#"{{"after":["{id}",0,0,"after"]}}"#);
    for field in [
        "1 {invalid json".into(),
        format!("2 {valid}"),
        format!("1 {oversized}"),
        format!("1 {invalid_offset}"),
        format!("1 {invalid_affinity}"),
        format!("1 {wrong_chapter}"),
        format!("1 {array_endpoint}"),
        format!("1 {valid}\nWriters-IDE-Caret: 1 {valid}"),
    ] {
        let message = format!("Record project edit\n\nWriters-IDE-Caret: {field}\n");
        let parent = project.current();
        let child = parent
            .files
            .commit_with_message(&scratch, &layout.objects, Some(parent.commit), &message)
            .unwrap();
        history::retain(&layout, child).unwrap();
        let child = child.to_string();
        history_caret_visit(
            &mut project,
            &root,
            HistoryMove::Visit {
                commit: child.clone(),
            },
        );
        let undo = history_caret_visit(&mut project, &child, HistoryMove::Undo);
        assert_eq!(undo["current"]["commit"], root);
        assert!(undo.get("caret").is_none(), "{field}");
        let redo = history_caret_visit(&mut project, &root, HistoryMove::Redo);
        assert_eq!(redo["current"]["commit"], child);
        assert!(redo.get("caret").is_none(), "{field}");
        history_caret_visit(
            &mut project,
            &child,
            HistoryMove::Visit {
                commit: root.clone(),
            },
        );
    }
}

fn history_caret_visit(project: &mut Project, base: &str, direction: HistoryMove) -> Value {
    let visit = project
        .move_history(base, direction, vec![])
        .unwrap()
        .unwrap();
    serde_json::to_value(visit).unwrap()
}
