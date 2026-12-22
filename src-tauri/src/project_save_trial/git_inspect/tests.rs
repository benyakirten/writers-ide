use std::{fs, path::Path, process::Stdio};

use super::*;
use crate::project_save_trial::Phase;

const PROJECT: &str = r#"{
  "chapters": [
    { "id": "chapter-six", "title": "Chapter Six", "path": "chapters/chapter-six.json" },
    { "id": "chapter-five", "title": "Chapter Five", "path": "chapters/chapter-five.json" }
  ]
}
"#;
const FIRST: &str = r#"{ "type": "doc", "content": [{"type":"paragraph","content":[{"type":"text","text":"First saved chapter"}]}] }
"#;
const SECOND: &str = r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Later saved chapter"}]}]}"#;
const OTHER: &str = r#"{"type":"doc","content":[{"type":"heading","attrs":{"level":2}},{"type":"pageEnd"},{"type":"paragraph"}]}"#;

fn git(folder: &Path, args: &[&str]) -> String {
    let program = objects::git_program().expect("Git is needed for the generated sample tests");
    let output = objects::isolated_command(&program, folder)
        .args([
            "--no-pager",
            "-c",
            "user.name=WIDE Test",
            "-c",
            "user.email=wide@example.invalid",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}

fn fixture(root: &Path) -> (PathBuf, String) {
    let folder = root.join("sample");
    fs::create_dir(&folder).unwrap();
    git(
        &folder,
        &[
            "init",
            "--template=",
            "--initial-branch=main",
            "--object-format=sha1",
        ],
    );
    fs::create_dir(folder.join(CHAPTERS)).unwrap();
    fs::write(folder.join(MARKER), MARKER_CONTENTS).unwrap();
    fs::write(folder.join(MANIFEST), PROJECT).unwrap();
    fs::write(folder.join(FIVE_PATH), FIRST).unwrap();
    fs::write(folder.join(SIX_PATH), OTHER).unwrap();
    let commit = save_fixture(&folder, "initial");
    (folder, commit)
}

fn save_fixture(folder: &Path, message: &str) -> String {
    git(folder, &["add", "--", FIVE_PATH, SIX_PATH, MANIFEST]);
    git(folder, &["commit", "-m", message]);
    git(folder, &["rev-parse", "refs/heads/main"])
}

#[test]
fn clean_sample_returns_committed_bodies_and_normalized_outline() {
    let directory = tempfile::tempdir().unwrap();
    let (folder, commit) = fixture(directory.path());
    // If inspection read the selected repository's config, Git would fail to parse it.
    fs::write(folder.join(".git/config"), b"[invalid\n").unwrap();
    let (_, report) = inspect(&folder).unwrap();
    assert_eq!(report.commit, commit);
    assert_eq!(report.outline, r#"["chapter-six","chapter-five"]"#);
    assert_eq!(report.chapter_five, FIRST);
    assert_eq!(report.chapter_six, OTHER);
    assert!(report.differences.is_empty());
}

#[test]
fn reports_only_known_visible_differences_without_repairing_them() {
    let directory = tempfile::tempdir().unwrap();
    let (folder, commit) = fixture(directory.path());
    fs::write(folder.join(FIVE_PATH), SECOND).unwrap();
    fs::remove_file(folder.join(SIX_PATH)).unwrap();
    fs::remove_file(folder.join(MANIFEST)).unwrap();
    fs::create_dir(folder.join(MANIFEST)).unwrap();
    fs::write(folder.join("unrelated"), b"ignored").unwrap();

    let (_, report) = inspect(&folder).unwrap();
    assert_eq!(report.commit, commit);
    assert_eq!(report.chapter_five, FIRST);
    assert_eq!(report.chapter_six, OTHER);
    assert_eq!(
        report.differences,
        [
            Difference {
                path: FIVE_PATH,
                kind: DifferenceKind::Changed
            },
            Difference {
                path: SIX_PATH,
                kind: DifferenceKind::Missing
            },
            Difference {
                path: MANIFEST,
                kind: DifferenceKind::NotAFile
            },
        ]
    );
    assert_eq!(fs::read(folder.join(FIVE_PATH)).unwrap(), SECOND.as_bytes());
    assert!(!folder.join(SIX_PATH).exists());
    assert!(folder.join(MANIFEST).is_dir());
}

#[test]
fn copy_uses_cached_bytes_even_after_main_moves_and_objects_disappear() {
    let directory = tempfile::tempdir().unwrap();
    let (folder, first_commit) = fixture(directory.path());
    let (snapshot, report) = inspect(&folder).unwrap();
    assert_eq!(report.commit, first_commit);
    fs::write(folder.join(FIVE_PATH), SECOND).unwrap();
    let later_commit = save_fixture(&folder, "later");
    assert_ne!(first_commit, later_commit);
    fs::rename(
        folder.join(".git/objects"),
        directory.path().join("moved-objects"),
    )
    .unwrap();

    snapshot.copy_to(directory.path()).unwrap();
    let copy = directory.path().join(COPY_FOLDER);
    assert_eq!(fs::read(copy.join(MANIFEST)).unwrap(), PROJECT.as_bytes());
    assert_eq!(fs::read(copy.join(FIVE_PATH)).unwrap(), FIRST.as_bytes());
    assert_eq!(fs::read(copy.join(SIX_PATH)).unwrap(), OTHER.as_bytes());
    assert_eq!(fs::read_dir(&copy).unwrap().count(), 2);
    assert_eq!(fs::read_dir(copy.join(CHAPTERS)).unwrap().count(), 2);
    assert!(!copy.join(".git").exists());
    assert!(!copy.join(MARKER).exists());
    assert_eq!(fs::read(folder.join(FIVE_PATH)).unwrap(), SECOND.as_bytes());
    assert_eq!(
        fs::read_to_string(folder.join(".git/refs/heads/main"))
            .unwrap()
            .trim(),
        later_commit
    );
}

#[test]
fn copy_refuses_existing_destinations_and_parents_inside_source() {
    let directory = tempfile::tempdir().unwrap();
    let (folder, _) = fixture(directory.path());
    let (snapshot, _) = inspect(&folder).unwrap();
    assert!(snapshot.copy_to(&folder).is_err());
    assert!(snapshot.copy_to(&folder.join(CHAPTERS)).is_err());
    assert!(!folder.join(CHAPTERS).join(COPY_FOLDER).exists());

    let renamed = directory.path().join("renamed-source");
    fs::rename(&folder, &renamed).unwrap();
    assert!(snapshot.copy_to(&renamed).is_err());

    let target = directory.path().join(COPY_FOLDER);
    fs::create_dir(&target).unwrap();
    assert!(snapshot.copy_to(directory.path()).is_err());
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
    fs::remove_dir(&target).unwrap();
    fs::write(&target, b"existing file").unwrap();
    assert!(snapshot.copy_to(directory.path()).is_err());
    assert_eq!(fs::read(target).unwrap(), b"existing file");
}

#[test]
fn rejects_unmarked_samples_and_invalid_saved_manifest_or_chapter() {
    let directory = tempfile::tempdir().unwrap();
    let (folder, _) = fixture(directory.path());
    fs::write(folder.join(MARKER), b"wide-git-inspect-sample-v1").unwrap();
    assert!(inspect(&folder).is_err());
    fs::write(folder.join(MARKER), MARKER_CONTENTS).unwrap();
    fs::write(
        folder.join(MANIFEST),
        PROJECT.replace("Chapter Six", "Wrong title"),
    )
    .unwrap();
    save_fixture(&folder, "invalid manifest");
    assert!(inspect(&folder).is_err());
    fs::write(folder.join(MANIFEST), PROJECT).unwrap();
    fs::write(
        folder.join(FIVE_PATH),
        r#"{"type":"doc","content":[{"type":"page"}]}"#,
    )
    .unwrap();
    save_fixture(&folder, "invalid chapter");
    assert!(inspect(&folder).is_err());
}

#[test]
fn refuses_alternate_object_store_and_linked_loose_object() {
    let directory = tempfile::tempdir().unwrap();
    let (folder, commit) = fixture(directory.path());
    let objects = folder.join(".git/objects");
    let alternates = objects.join("info/alternates");
    fs::write(&alternates, b"/unused\n").unwrap();
    assert!(inspect(&folder).is_err());
    fs::remove_file(alternates).unwrap();
    let loose_object = objects.join(&commit[..2]).join(&commit[2..]);
    fs::hard_link(loose_object, directory.path().join("linked-commit")).unwrap();
    assert!(inspect(&folder).is_err());
}

#[test]
fn git_phase_cannot_open_sqlite_or_create_trial_files() {
    let directory = tempfile::tempdir().unwrap();
    let phase = Phase::parse(Some(std::ffi::OsStr::new("git-inspect"))).unwrap();
    let mode = TrialMode::start(phase, Some(directory.path().to_owned())).unwrap();
    assert!(mode.git_inspect().is_ok());
    assert!(mode.writer().is_err());
    assert!(mode.load().is_err());
    assert!(mode.manual().is_err());
    assert!(mode.reopen().is_err());
    assert!(mode.writer_busy_line().is_err());
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}
