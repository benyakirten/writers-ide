use std::{env, fs, path::PathBuf, process::Command};

use serde_json::Value;
use tempfile::TempDir;

use super::{format::CHAPTERS, *};

const CHILD_PROJECT: &str = "WIDE_LOCAL_PROJECT_TEST_FOLDER";
const CHILD_STOP: &str = "WIDE_LOCAL_PROJECT_TEST_STOP";
const INTERRUPTED: i32 = 42;
const SECOND: &str = "0123456789abcdef0123456789abcdef";
const DOCUMENT: &str = r#"{"type":"doc","content":[{"type":"heading","attrs":{"level":6},"content":[{"type":"text","text":"Café","marks":[{"type":"bold"},{"type":"italic"}]}]},{"type":"pageEnd"},{"type":"paragraph"}]}"#;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Boundary {
    BeforePublish,
    AfterPublish,
    BeforeIndex,
}

impl Project {
    pub(super) fn test_boundary(&mut self, boundary: Boundary) -> Result<()> {
        if env::var_os(CHILD_PROJECT).is_some() {
            let stop = env::var(CHILD_STOP)?;
            if (boundary == Boundary::BeforePublish && stop == "before")
                || (boundary == Boundary::AfterPublish && stop == "after")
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
    save_first(&mut project, "stopped writer").unwrap();
    panic!("The test writer should have stopped before returning a receipt.");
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
        let result = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "local_project::storage::tests::interrupted_save_child",
                "--ignored",
            ])
            .env(CHILD_PROJECT, &folder)
            .env(CHILD_STOP, stop)
            .env("TMPDIR", &temp)
            .env("TEMP", &temp)
            .env("TMP", &temp)
            .env_remove("PATH")
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(INTERRUPTED), "{result:?}");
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
