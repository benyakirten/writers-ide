use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Stdio},
};

use super::super::{inspect, objects, COPY_FOLDER};
use super::*;
use crate::project_save_trial::WRITER_BUSY_MESSAGE;

#[cfg(feature = "git2-package-trial")]
mod catalog;
#[cfg(feature = "git2-package-trial")]
mod interruption;
#[cfg(feature = "git2-package-trial")]
mod recovery;
#[cfg(feature = "git2-package-trial")]
mod recovery_benchmark;

const ORIGINAL_ORDER: &str = r#"["chapter-six","chapter-five"]"#;
const MOVED_ORDER: &str = r#"["chapter-five","chapter-six"]"#;
const FIRST: &str = r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Original chapter"}]}]}"#;
const EDITED: &str = r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Edited chapter"}]}]}"#;
const OTHER: &str = r#"{"type":"doc","content":[{"type":"paragraph"}]}"#;
const MAIN_PATH: &str = ".git/refs/heads/main";
const LOCK_PATH: &str = ".git/refs/heads/main.lock";
const SAMPLE_ENV: &str = "WIDE_GIT_EDIT_TEST_SAMPLE";
const PHASE_ENV: &str = "WIDE_GIT_EDIT_TEST_PHASE";

fn git(folder: &Path, args: &[&str]) -> String {
    let executable = objects::git_program().unwrap();
    let result = objects::isolated_command(&executable, folder)
        .args([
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
        result.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}

#[cfg(feature = "git2-package-trial")]
fn source_files(folder: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut files = std::collections::BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            files.extend(source_files(&path));
        } else {
            let bytes = fs::read(&path).unwrap();
            files.insert(path, bytes);
        }
    }
    files
}

fn fixture(parent: &Path) -> (PathBuf, String) {
    let sample = parent.join("sample");
    fs::create_dir(&sample).unwrap();
    git(
        &sample,
        &[
            "init",
            "--template=",
            "--initial-branch=main",
            "--object-format=sha1",
        ],
    );
    fs::create_dir(sample.join(CHAPTERS)).unwrap();
    fs::write(sample.join(FIVE_PATH), FIRST).unwrap();
    fs::write(sample.join(SIX_PATH), OTHER).unwrap();
    fs::write(
        sample.join(MANIFEST),
        encode_manifest(ORIGINAL_ORDER).unwrap(),
    )
    .unwrap();
    fs::write(sample.join(MARKER), MARKER_CONTENTS).unwrap();
    fs::write(sample.join(".git").join(WRITER_LOCK), []).unwrap();
    git(&sample, &["add", "--", FIVE_PATH, SIX_PATH, MANIFEST]);
    git(&sample, &["commit", "-m", "Initial sample"]);
    let base = git(&sample, &["rev-parse", "refs/heads/main"]);
    (sample, base)
}

#[test]
fn saves_text_and_outline_as_one_child_and_reopens() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, base) = fixture(parent.path());
    let config_path = sample.join(".git/config");
    let config = fs::read(&config_path).unwrap();
    let index_path = sample.join(".git/index");
    let index = fs::read(&index_path).unwrap();
    fs::write(&config_path, b"[invalid\n").unwrap();
    fs::write(sample.join("unrelated.txt"), b"leave me alone").unwrap();

    let (mut editable, report) = Editable::open(&sample, Backend::Command).unwrap();
    assert_eq!(report.outline, ORIGINAL_ORDER);
    assert_eq!(report.chapter_five, FIRST);
    assert_eq!(report.commit, base);
    let saved = editable.save(&base, MOVED_ORDER, EDITED, OTHER).unwrap();
    assert_ne!(saved.commit, base);
    assert!(saved.visible_files_current);
    let serialized = serde_json::to_value(&saved).unwrap();
    assert_eq!(serialized["visibleFilesCurrent"], true);
    assert_eq!(serialized["indexCurrent"], true);
    assert!(!sample.join(LOCK_PATH).exists());
    assert_eq!(fs::read(&config_path).unwrap(), b"[invalid\n");
    assert_ne!(fs::read(&index_path).unwrap(), index);
    assert_eq!(
        fs::read(sample.join("unrelated.txt")).unwrap(),
        b"leave me alone"
    );

    fs::write(&config_path, config).unwrap();
    assert_eq!(
        git(&sample, &["write-tree"]),
        git(&sample, &["rev-parse", "HEAD^{tree}"])
    );
    assert_eq!(
        git(
            &sample,
            &["status", "--porcelain", "--", FIVE_PATH, SIX_PATH, MANIFEST]
        ),
        ""
    );
    assert!(!sample.join(".git/index.lock").exists());
    assert_eq!(git(&sample, &["rev-parse", "main^1"]), base);
    assert_eq!(
        git(&sample, &["rev-parse", "refs/heads/main"]),
        saved.commit
    );
    drop(editable);
    let (mut reopened, report) = Editable::open(&sample, Backend::Command).unwrap();
    assert_eq!(report.commit, saved.commit);
    assert_eq!(report.outline, MOVED_ORDER);
    assert_eq!(report.chapter_five, EDITED);
    assert_eq!(report.chapter_six, OTHER);
    assert!(report.differences.is_empty());
    let later = reopened
        .save(&saved.commit, ORIGINAL_ORDER, FIRST, EDITED)
        .unwrap();
    assert!(later.visible_files_current && later.index_current);
    assert_eq!(git(&sample, &["rev-parse", "main^1"]), saved.commit);
    assert_eq!(
        git(&sample, &["rev-parse", "refs/heads/main"]),
        later.commit
    );
    assert_eq!(fs::read(sample.join(SIX_PATH)).unwrap(), EDITED.as_bytes());
}

#[test]
fn saves_and_reopens_in_separate_processes() {
    if let Some(sample) = env::var_os(SAMPLE_ENV) {
        let sample = PathBuf::from(sample);
        let (mut editable, report) = Editable::open(&sample, Backend::Command).unwrap();
        match env::var(PHASE_ENV).unwrap().as_str() {
            "save" => {
                assert_eq!(report.outline, ORIGINAL_ORDER);
                assert_eq!(report.chapter_five, FIRST);
                let saved = editable
                    .save(&report.commit, MOVED_ORDER, EDITED, OTHER)
                    .unwrap();
                assert!(saved.visible_files_current);
            }
            "reopen" => {
                assert_eq!(report.outline, MOVED_ORDER);
                assert_eq!(report.chapter_five, EDITED);
                assert_eq!(report.chapter_six, OTHER);
                assert!(report.differences.is_empty());
            }
            phase => panic!("unexpected Git test phase: {phase}"),
        }
        return;
    }

    let parent = tempfile::tempdir().unwrap();
    let (sample, base) = fixture(parent.path());
    for phase in ["save", "reopen"] {
        run_edit_process(
            "saves_and_reopens_in_separate_processes",
            &sample,
            phase,
            Backend::Command,
        );
    }
    assert_eq!(git(&sample, &["rev-parse", "main^1"]), base);
    assert_eq!(
        fs::read(sample.join(MANIFEST)).unwrap(),
        encode_manifest(MOVED_ORDER).unwrap()
    );
    assert_eq!(fs::read(sample.join(FIVE_PATH)).unwrap(), EDITED.as_bytes());
    assert_eq!(fs::read(sample.join(SIX_PATH)).unwrap(), OTHER.as_bytes());
}

fn run_edit_process(test: &str, sample: &Path, phase: &str, backend: Backend) {
    let binary = env::current_exe().unwrap();
    let module = module_path!().split_once("::").unwrap().1;
    let test_name = format!("{module}::{test}");
    let mut command = Command::new(binary);
    command
        .args(["--exact", &test_name, "--nocapture"])
        .env(SAMPLE_ENV, sample)
        .env(PHASE_ENV, phase);
    match backend {
        Backend::Command => {}
        #[cfg(feature = "git2-package-trial")]
        Backend::Embedded => {
            command.env_remove("PATH");
        }
    }
    let child = command.output().unwrap();
    let stdout = String::from_utf8_lossy(&child.stdout);
    let stderr = String::from_utf8_lossy(&child.stderr);
    assert!(
        child.status.success() && stdout.contains("1 passed"),
        "{phase}: {stdout}\n{stderr}"
    );
}

#[cfg(feature = "git2-package-trial")]
#[test]
fn embedded_edit_saves_reopens_and_recovers_without_git_on_path() {
    const TEST: &str = "embedded_edit_saves_reopens_and_recovers_without_git_on_path";
    if let Some(sample) = env::var_os(SAMPLE_ENV) {
        assert!(env::var_os("PATH").is_none());
        assert!(objects::git_program().is_err());
        let sample = PathBuf::from(sample);
        let phase = env::var(PHASE_ENV).unwrap();
        run_embedded_edit_phase(&sample, &phase);
        return;
    }

    let parent = tempfile::tempdir().unwrap();
    let (sample, base) = fixture(parent.path());
    for phase in ["save", "reopen"] {
        run_edit_process(TEST, &sample, phase, Backend::Embedded);
    }
    assert_eq!(git(&sample, &["rev-parse", "main^1"]), base);
    assert_eq!(
        git(&sample, &["write-tree"]),
        git(&sample, &["rev-parse", "HEAD^{tree}"])
    );
    assert_eq!(
        git(
            &sample,
            &["status", "--porcelain", "--", FIVE_PATH, SIX_PATH, MANIFEST]
        ),
        ""
    );

    let saved = git(&sample, &["rev-parse", "main"]);
    fs::write(sample.join(FIVE_PATH), OTHER).unwrap();
    git(&sample, &["add", "--", FIVE_PATH]);
    // Restore the saved file so only the staging index contains an outside edit.
    fs::write(sample.join(FIVE_PATH), EDITED).unwrap();
    let index_path = sample.join(".git/index");
    let staged_index = fs::read(&index_path).unwrap();
    run_edit_process(TEST, &sample, "staged", Backend::Embedded);
    assert_eq!(fs::read(index_path).unwrap(), staged_index);
    assert_eq!(git(&sample, &["rev-parse", "main"]), saved);
    assert_eq!(git(&sample, &["show", &format!(":{FIVE_PATH}")]), OTHER);
    assert_eq!(fs::read(sample.join(FIVE_PATH)).unwrap(), EDITED.as_bytes());
    assert!(!sample.join(".git/index.lock").exists());

    for phase in ["visible-failure", "index-failure"] {
        let parent = tempfile::tempdir().unwrap();
        let (sample, base) = fixture(parent.path());
        run_edit_process(TEST, &sample, phase, Backend::Embedded);
        assert_eq!(git(&sample, &["rev-parse", "main^1"]), base);
        let saved_manifest = git(&sample, &["show", &format!("main:{MANIFEST}")]);
        let copy = parent.path().join(COPY_FOLDER);
        let copied_manifest = fs::read_to_string(copy.join(MANIFEST)).unwrap();
        assert_eq!(copied_manifest.trim_end(), saved_manifest);
    }
}

#[cfg(feature = "git2-package-trial")]
#[test]
fn embedded_open_recovers_from_a_visible_mismatch_and_keeps_writer_admission() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, base) = fixture(parent.path());
    fs::write(sample.join(FIVE_PATH), EDITED).unwrap();
    let (opened, report) = Editable::open_workspace(&sample, Backend::Embedded).unwrap();
    assert!(matches!(opened, Opened::Recovery { .. }));
    assert_eq!(report.commit, base);
    assert_eq!(report.chapter_five, FIRST);
    assert_eq!(report.differences.len(), 1);
    assert!(report.recovery.unwrap().locks.is_empty());
    assert_eq!(fs::read(sample.join(FIVE_PATH)).unwrap(), EDITED.as_bytes());
    assert_eq!(
        Editable::open_workspace(&sample, Backend::Command)
            .err()
            .unwrap()
            .to_string(),
        DIRTY
    );

    fs::write(sample.join(FIVE_PATH), FIRST).unwrap();
    let (writer, report) = Editable::open_workspace(&sample, Backend::Embedded).unwrap();
    assert!(matches!(writer, Opened::Editable(_)));
    assert!(report.recovery.is_none());
    assert_eq!(
        Editable::open_workspace(&sample, Backend::Embedded)
            .err()
            .unwrap()
            .to_string(),
        WRITER_BUSY_MESSAGE
    );
    drop(writer);
}

#[cfg(feature = "git2-package-trial")]
fn run_embedded_edit_phase(sample: &Path, phase: &str) {
    let (mut editable, report) = Editable::open(sample, Backend::Embedded).unwrap();
    match phase {
        "save" => {
            assert_eq!(report.outline, ORIGINAL_ORDER);
            assert_eq!(report.chapter_five, FIRST);
            let saved = editable
                .save(&report.commit, MOVED_ORDER, EDITED, OTHER)
                .unwrap();
            assert_ne!(saved.commit, report.commit);
            assert!(saved.visible_files_current && saved.index_current);
            assert!(!sample.join(".git/index.lock").exists());
        }
        "reopen" => {
            let main = fs::read_to_string(sample.join(MAIN_PATH)).unwrap();
            assert_eq!(report.commit, main.trim_end());
            assert_eq!(report.outline, MOVED_ORDER);
            assert_eq!(report.chapter_five, EDITED);
            assert_eq!(report.chapter_six, OTHER);
            assert!(report.differences.is_empty());
        }
        "staged" => {
            assert!(report.differences.is_empty());
            let refusal = editable
                .save(&report.commit, ORIGINAL_ORDER, FIRST, OTHER)
                .err()
                .unwrap();
            assert_eq!(
                refusal.to_string(),
                "The Git staging index differs from the saved revision. Nothing was replaced."
            );
        }
        "visible-failure" | "index-failure" => {
            check_embedded_refresh_failure(sample, &mut editable, &report.commit, phase);
        }
        _ => panic!("unexpected embedded Git test phase: {phase}"),
    }
}

#[cfg(feature = "git2-package-trial")]
fn check_embedded_refresh_failure(sample: &Path, editable: &mut Editable, base: &str, phase: &str) {
    let index = fs::read(sample.join(".git/index")).unwrap();
    let visible_failure = phase == "visible-failure";
    editable.before_refresh = Some(if visible_failure {
        |root| {
            let lock = format!("{MANIFEST}.wide-save.lock");
            super::super::write_new(root, &lock, b"existing file").unwrap();
        }
    } else {
        |root| {
            let git = open_dir(root, ".git").unwrap();
            git.remove_file("index.lock").unwrap();
        }
    });
    let saved = editable
        .save_attempt(
            "refresh-failure".into(),
            base.into(),
            MOVED_ORDER,
            EDITED,
            OTHER,
        )
        .unwrap();
    let before_check = source_files(sample);
    assert_eq!(
        editable.check_save("refresh-failure", base).unwrap(),
        Some(saved.clone())
    );
    assert_eq!(source_files(sample), before_check);
    assert_ne!(saved.commit, base);
    assert_eq!(saved.visible_files_current, !visible_failure);
    assert!(!saved.index_current);
    assert_eq!(fs::read(sample.join(".git/index")).unwrap(), index);
    assert!(!sample.join(".git/index.lock").exists());
    let refusal = editable
        .save(&saved.commit, ORIGINAL_ORDER, FIRST, OTHER)
        .err()
        .unwrap();
    assert_eq!(refusal.to_string(), REFRESH_FAILED);

    let parent = sample.parent().unwrap();
    editable.copy_to(parent).unwrap();
    let copy = parent.join(COPY_FOLDER);
    assert_eq!(
        fs::read(copy.join(MANIFEST)).unwrap(),
        encode_manifest(MOVED_ORDER).unwrap()
    );
    assert_eq!(fs::read(copy.join(FIVE_PATH)).unwrap(), EDITED.as_bytes());
    assert_eq!(fs::read(copy.join(SIX_PATH)).unwrap(), OTHER.as_bytes());
    if visible_failure {
        assert_eq!(
            fs::read(sample.join(MANIFEST)).unwrap(),
            encode_manifest(ORIGINAL_ORDER).unwrap()
        );
    }
}

#[test]
fn refuses_dirty_busy_invalid_stale_and_locked_saves_without_replacing_files() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, base) = fixture(parent.path());
    let original_ref = format!("{base}\n");
    fs::write(sample.join(FIVE_PATH), EDITED).unwrap();
    let refusal = Editable::open(&sample, Backend::Command).err().unwrap();
    assert_eq!(refusal.to_string(), DIRTY);
    assert_eq!(fs::read(sample.join(FIVE_PATH)).unwrap(), EDITED.as_bytes());
    fs::write(sample.join(FIVE_PATH), FIRST).unwrap();

    let (mut editable, _) = Editable::open(&sample, Backend::Command).unwrap();
    let refusal = Editable::open(&sample, Backend::Command).err().unwrap();
    assert_eq!(refusal.to_string(), WRITER_BUSY_MESSAGE);
    assert!(editable.save("main", MOVED_ORDER, EDITED, OTHER).is_err());
    assert!(editable
        .save(&base, r#"["chapter-five","other"]"#, EDITED, OTHER)
        .is_err());
    assert!(editable
        .save(&base, MOVED_ORDER, "not JSON", OTHER)
        .is_err());
    let stale = "f".repeat(40);
    let current = editable
        .save(&stale, MOVED_ORDER, EDITED, OTHER)
        .err()
        .unwrap();
    assert_eq!(current.to_string(), STALE);

    fs::write(sample.join(FIVE_PATH), b"changed outside the session").unwrap();
    let refusal = editable
        .save(&base, MOVED_ORDER, EDITED, OTHER)
        .err()
        .unwrap();
    assert_eq!(refusal.to_string(), DIRTY);
    assert_eq!(
        fs::read(sample.join(FIVE_PATH)).unwrap(),
        b"changed outside the session"
    );
    fs::write(sample.join(FIVE_PATH), FIRST).unwrap();

    fs::write(sample.join(LOCK_PATH), b"another process owns this").unwrap();
    assert!(editable.save(&base, MOVED_ORDER, EDITED, OTHER).is_err());
    assert_eq!(
        fs::read(sample.join(LOCK_PATH)).unwrap(),
        b"another process owns this"
    );
    assert_eq!(
        fs::read(sample.join(MAIN_PATH)).unwrap(),
        original_ref.as_bytes()
    );
    fs::remove_file(sample.join(LOCK_PATH)).unwrap();

    let new_ref = format!("{stale}\n");
    fs::write(sample.join(MAIN_PATH), &new_ref).unwrap();
    let refusal = editable
        .save(&base, MOVED_ORDER, EDITED, OTHER)
        .err()
        .unwrap();
    assert_eq!(refusal.to_string(), STALE);
    assert_eq!(
        fs::read(sample.join(MAIN_PATH)).unwrap(),
        new_ref.as_bytes()
    );
    assert_eq!(fs::read(sample.join(FIVE_PATH)).unwrap(), FIRST.as_bytes());
}

#[test]
fn refuses_missing_or_linked_writer_lock_and_linked_visible_file() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, _) = fixture(parent.path());
    let lock = sample.join(".git").join(WRITER_LOCK);
    fs::remove_file(&lock).unwrap();
    assert!(Editable::open(&sample, Backend::Command).is_err());
    assert!(!lock.exists());
    let external = parent.path().join("external-lock");
    fs::write(&external, b"external").unwrap();
    fs::hard_link(&external, &lock).unwrap();
    assert!(Editable::open(&sample, Backend::Command).is_err());
    assert_eq!(fs::read(&external).unwrap(), b"external");
    fs::remove_file(&lock).unwrap();
    fs::write(&lock, []).unwrap();

    let external = parent.path().join("external-five");
    fs::hard_link(sample.join(FIVE_PATH), external).unwrap();
    assert!(Editable::open(&sample, Backend::Command).is_err());
}

#[test]
fn check_save_confirms_only_the_session_attempt_at_the_current_tip() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, base) = fixture(parent.path());
    let (mut editable, _) = Editable::open(&sample, Backend::Command).unwrap();
    let lock = sample.join(".git/index.lock");
    fs::write(&lock, b"outside lock").unwrap();
    assert!(editable
        .save_attempt("refused".into(), base.clone(), MOVED_ORDER, EDITED, OTHER)
        .is_err());
    assert_eq!(editable.check_save("refused", &base).unwrap(), None);
    assert_eq!(fs::read(&lock).unwrap(), b"outside lock");
    fs::remove_file(lock).unwrap();

    let saved = editable
        .save_attempt("retry".into(), base.clone(), MOVED_ORDER, EDITED, OTHER)
        .unwrap();
    assert_eq!(
        editable.check_save("retry", &base).unwrap(),
        Some(saved.clone())
    );
    assert!(editable.check_save("refused", &base).is_err());

    let outside = git(
        &sample,
        &[
            "commit-tree",
            "HEAD^{tree}",
            "-p",
            &saved.commit,
            "-m",
            "Outside save",
        ],
    );
    git(&sample, &["update-ref", "refs/heads/main", &outside]);
    assert!(editable.check_save("retry", &base).is_err());
    assert_eq!(git(&sample, &["rev-parse", "main"]), outside);
}

#[test]
fn refuses_staged_changes_and_a_busy_index_without_changing_the_commit_or_index() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, base) = fixture(parent.path());
    let (mut editable, _) = Editable::open(&sample, Backend::Command).unwrap();
    let index_path = sample.join(".git/index");
    let index_lock = sample.join(".git/index.lock");
    fs::write(sample.join(FIVE_PATH), EDITED).unwrap();
    git(&sample, &["add", "--", FIVE_PATH]);
    // Leave only a staged edit. Visible-file checks alone would accept this save.
    fs::write(sample.join(FIVE_PATH), FIRST).unwrap();
    let staged_index = fs::read(&index_path).unwrap();
    let error = editable
        .save(&base, MOVED_ORDER, EDITED, OTHER)
        .err()
        .unwrap();
    assert_eq!(
        error.to_string(),
        "The Git staging index differs from the saved revision. Nothing was replaced."
    );
    assert_eq!(fs::read(&index_path).unwrap(), staged_index);
    assert_eq!(
        git(&sample, &["show", ":chapters/chapter-five.json"]),
        EDITED
    );
    assert_eq!(fs::read(sample.join(FIVE_PATH)).unwrap(), FIRST.as_bytes());
    assert_eq!(git(&sample, &["rev-parse", "main"]), base);
    assert!(!index_lock.exists());

    git(&sample, &["read-tree", "HEAD"]);
    let clean_index = fs::read(&index_path).unwrap();
    fs::write(&index_lock, b"Another process holds the lock").unwrap();
    let error = editable
        .save(&base, MOVED_ORDER, EDITED, OTHER)
        .err()
        .unwrap();
    assert_eq!(error.to_string(), INDEX_BUSY);
    assert_eq!(fs::read(&index_path).unwrap(), clean_index);
    assert_eq!(
        fs::read(&index_lock).unwrap(),
        b"Another process holds the lock"
    );
    assert_eq!(git(&sample, &["rev-parse", "main"]), base);
    fs::remove_file(index_lock).unwrap();

    let saved = editable.save(&base, MOVED_ORDER, EDITED, OTHER).unwrap();
    assert!(saved.visible_files_current && saved.index_current);
}

#[test]
fn index_refresh_failure_reports_the_saved_commit_and_leaves_it_copyable() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, base) = fixture(parent.path());
    let (mut editable, _) = Editable::open(&sample, Backend::Command).unwrap();
    let index = fs::read(sample.join(".git/index")).unwrap();
    editable.before_refresh = Some(|root| {
        let git = open_dir(root, ".git").unwrap();
        git.remove_file("index.lock").unwrap();
    });
    let saved = editable.save(&base, MOVED_ORDER, EDITED, OTHER).unwrap();
    assert!(saved.visible_files_current);
    assert!(!saved.index_current);
    assert_eq!(git(&sample, &["rev-parse", "main"]), saved.commit);
    assert_eq!(fs::read(sample.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read(sample.join(FIVE_PATH)).unwrap(), EDITED.as_bytes());
    let error = editable
        .save(&saved.commit, ORIGINAL_ORDER, FIRST, OTHER)
        .err()
        .unwrap();
    assert_eq!(error.to_string(), REFRESH_FAILED);
    editable.copy_to(parent.path()).unwrap();
    let copy = parent.path().join(COPY_FOLDER);
    assert_eq!(fs::read(copy.join(FIVE_PATH)).unwrap(), EDITED.as_bytes());
    assert_eq!(
        fs::read(copy.join(MANIFEST)).unwrap(),
        encode_manifest(MOVED_ORDER).unwrap()
    );
}

#[test]
fn refresh_failure_keeps_the_new_commit_copyable_and_blocks_more_saves() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, base) = fixture(parent.path());
    let (mut editable, _) = Editable::open(&sample, Backend::Command).unwrap();
    let index = fs::read(sample.join(".git/index")).unwrap();
    // Force the manifest refresh to fail after Chapter Five has been refreshed.
    editable.before_refresh = Some(|root| {
        let lock = format!("{MANIFEST}.wide-save.lock");
        super::super::write_new(root, &lock, b"existing file").unwrap();
    });
    let saved = editable.save(&base, MOVED_ORDER, EDITED, OTHER).unwrap();
    assert!(!saved.visible_files_current && !saved.index_current);
    assert_eq!(fs::read(sample.join(".git/index")).unwrap(), index);
    assert!(!sample.join(".git/index.lock").exists());
    assert_eq!(git(&sample, &["rev-parse", "main"]), saved.commit);
    assert_eq!(fs::read(sample.join(FIVE_PATH)).unwrap(), EDITED.as_bytes());
    assert_eq!(
        fs::read(sample.join(MANIFEST)).unwrap(),
        encode_manifest(ORIGINAL_ORDER).unwrap()
    );
    assert_eq!(
        fs::read(sample.join("project.json.wide-save.lock")).unwrap(),
        b"existing file"
    );

    let refusal = editable
        .save(&saved.commit, ORIGINAL_ORDER, FIRST, OTHER)
        .err()
        .unwrap();
    assert_eq!(refusal.to_string(), REFRESH_FAILED);
    let (committed, report) = inspect(&sample).unwrap();
    assert_eq!(report.commit, saved.commit);
    assert_eq!(report.outline, MOVED_ORDER);
    assert_eq!(report.differences.len(), 1);
    editable.copy_to(parent.path()).unwrap();
    let copy = parent.path().join(COPY_FOLDER);
    assert_eq!(fs::read(copy.join(MANIFEST)).unwrap(), committed.manifest);
    assert_eq!(
        fs::read(copy.join(FIVE_PATH)).unwrap(),
        committed.chapter_five.as_bytes()
    );
    assert_eq!(
        fs::read(copy.join(SIX_PATH)).unwrap(),
        committed.chapter_six.as_bytes()
    );
    drop(editable);
    assert_eq!(
        Editable::open(&sample, Backend::Command)
            .err()
            .unwrap()
            .to_string(),
        DIRTY
    );
}

#[test]
fn refresh_does_not_replace_a_visible_file_changed_after_publication() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, base) = fixture(parent.path());
    let (mut editable, _) = Editable::open(&sample, Backend::Command).unwrap();
    editable.before_refresh = Some(|root| {
        let chapters = open_dir(root, CHAPTERS).unwrap();
        chapters.write(FIVE, b"outside edit").unwrap();
    });

    let saved = editable.save(&base, MOVED_ORDER, EDITED, OTHER).unwrap();
    assert!(!saved.visible_files_current);
    assert_eq!(git(&sample, &["rev-parse", "main"]), saved.commit);
    assert_eq!(fs::read(sample.join(FIVE_PATH)).unwrap(), b"outside edit");
    assert_eq!(
        fs::read(sample.join(MANIFEST)).unwrap(),
        encode_manifest(ORIGINAL_ORDER).unwrap()
    );
}
