//! These tests interrupt a process, not the OS or its storage.

use std::{
    process::{Child, ExitStatus},
    thread,
    time::{Duration, Instant},
};

use super::super::super::{Difference, DifferenceKind, FRESH_HISTORY_FOLDER, RECOVERED_FOLDER};
use super::*;

const BOUNDARY_ENV: &str = "WIDE_GIT_EDIT_TEST_BOUNDARY";
const EXPECTED_COMMIT_ENV: &str = "WIDE_GIT_EDIT_TEST_EXPECTED_COMMIT";
const INDEX_PATH: &str = ".git/index";
const INDEX_LOCK_PATH: &str = ".git/index.lock";
const READY: &str = "save-boundary-reached";
const TIMEOUT: Duration = Duration::from_secs(20);
const POLL_INTERVAL: Duration = Duration::from_millis(10);

#[test]
fn embedded_save_interruption_preserves_the_published_revision() {
    if let Some(sample) = env::var_os(SAMPLE_ENV) {
        assert!(env::var_os("PATH").is_none());
        assert!(objects::git_program().is_err());
        let sample = PathBuf::from(sample);
        let boundary = requested_boundary();
        match env::var(PHASE_ENV).unwrap().as_str() {
            "interrupt" => interrupt_save(&sample),
            "reopen" => inspect_copy_and_reopen(&sample, boundary),
            phase => panic!("unexpected interruption test phase: {phase}"),
        }
        return;
    }

    for (boundary, status) in [
        (SaveBoundary::BeforeCommit, None),
        (SaveBoundary::AfterCommit, Some("M ")),
        (SaveBoundary::BeforeIndex, Some("MM")),
    ] {
        check_interruption(boundary, status);
    }
}

fn boundary_name(boundary: SaveBoundary) -> &'static str {
    match boundary {
        SaveBoundary::BeforeCommit => "before-commit",
        SaveBoundary::AfterCommit => "after-commit",
        SaveBoundary::BeforeIndex => "before-index",
    }
}

fn requested_boundary() -> SaveBoundary {
    match env::var(BOUNDARY_ENV).unwrap().as_str() {
        "before-commit" => SaveBoundary::BeforeCommit,
        "after-commit" => SaveBoundary::AfterCommit,
        "before-index" => SaveBoundary::BeforeIndex,
        boundary => panic!("unexpected Save boundary: {boundary}"),
    }
}

fn interrupt_save(sample: &Path) {
    let (mut editable, report) = Editable::open(sample, Backend::Embedded).unwrap();
    editable.interrupt_at = Some(pause_at_boundary);
    let result = editable.save(&report.commit, MOVED_ORDER, EDITED, OTHER);
    panic!(
        "Save returned without stopping at the requested boundary: {:?}",
        result.err()
    );
}

fn pause_at_boundary(boundary: SaveBoundary) {
    if boundary != requested_boundary() {
        return;
    }
    let sample = PathBuf::from(env::var_os(SAMPLE_ENV).unwrap());
    fs::File::create_new(sample.with_file_name(READY)).unwrap();
    // Never return to Save, even if park wakes spuriously. The parent must kill us.
    loop {
        thread::park();
    }
}

fn check_interruption(boundary: SaveBoundary, expected_status: Option<&str>) {
    let parent = tempfile::tempdir().unwrap();
    let scratch = parent.path().join("child-scratch");
    fs::create_dir(&scratch).unwrap();
    let (sample, base) = fixture(parent.path());
    let old_index = fs::read(sample.join(INDEX_PATH)).unwrap();

    let mut writer = TestChild::spawn(&mut child_command(&sample, &scratch, boundary, "interrupt"));
    writer.wait_at_boundary(&parent.path().join(READY), boundary);
    writer.0.kill().unwrap();
    let exit = writer.wait_for_exit("terminated Save child");
    assert!(
        !exit.success(),
        "{boundary:?}: Save child was not terminated"
    );

    assert_eq!(fs::read(sample.join(INDEX_PATH)).unwrap(), old_index);
    assert!(sample.join(INDEX_LOCK_PATH).is_file(), "{boundary:?}");
    assert_eq!(
        sample.join(LOCK_PATH).try_exists().unwrap(),
        boundary == SaveBoundary::BeforeCommit,
        "{boundary:?}"
    );
    assert_project_files(&sample, boundary == SaveBoundary::BeforeIndex);
    let interrupted = source_files(&sample);

    let head = git(&sample, &["rev-parse", "refs/heads/main"]);
    if boundary == SaveBoundary::BeforeCommit {
        assert_eq!(head, base);
    } else {
        assert_ne!(head, base);
        assert_eq!(git(&sample, &["rev-parse", "main^1"]), base);
    }
    let status = git(
        &sample,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "--",
            FIVE_PATH,
            SIX_PATH,
            MANIFEST,
        ],
    );
    let expected = expected_status
        .map(|xy| format!("{xy} {FIVE_PATH}\n{xy} {MANIFEST}"))
        .unwrap_or_default();
    assert_eq!(status, expected, "{boundary:?}");

    let mut command = child_command(&sample, &scratch, boundary, "reopen");
    command.env(EXPECTED_COMMIT_ENV, &head);
    let mut reader = TestChild::spawn(&mut command);
    let exit = reader.wait_for_exit("inspect/copy/reopen child");
    assert!(
        exit.success(),
        "{boundary:?}: inspect/copy/reopen child: {exit}"
    );
    assert_project_files(&parent.path().join(COPY_FOLDER), head != base);
    let recovered = parent.path().join(RECOVERED_FOLDER);
    assert_eq!(git(&recovered, &["rev-parse", "main^1"]), head);
    assert_eq!(
        git(&recovered, &["rev-parse", "main^{tree}"]),
        git(&recovered, &["write-tree"])
    );
    assert_eq!(git(&recovered, &["status", "--porcelain"]), "");
    let original_history = git(&sample, &["rev-list", &head]);
    let recovered_history = git(&recovered, &["rev-list", "main^1"]);
    assert_eq!(original_history, recovered_history);
    let fresh_copy = parent.path().join(FRESH_HISTORY_FOLDER);
    assert_eq!(git(&fresh_copy, &["rev-list", "--count", "main"]), "1");
    assert_eq!(
        git(&fresh_copy, &["rev-parse", "main^{tree}"]),
        git(&sample, &["rev-parse", "main^{tree}"])
    );
    assert_eq!(git(&fresh_copy, &["status", "--porcelain"]), "");
    assert_eq!(source_files(&sample), interrupted, "{boundary:?}");
}

fn inspect_copy_and_reopen(sample: &Path, boundary: SaveBoundary) {
    let committed = boundary != SaveBoundary::BeforeCommit;
    let (order, chapter_five) = project_content(committed);
    let (opened, report) = Editable::open_workspace(sample, Backend::Embedded).unwrap();
    assert!(matches!(opened, Opened::Recovery { .. }));
    let recovery = report
        .recovery
        .as_ref()
        .expect("expected a read-only recovery report");
    let locks = if boundary == SaveBoundary::BeforeCommit {
        vec![RecoveryLock::Branch, RecoveryLock::Index]
    } else {
        vec![RecoveryLock::Index]
    };
    assert_eq!(recovery.locks, locks);
    assert_eq!(report.commit, env::var(EXPECTED_COMMIT_ENV).unwrap());
    assert_eq!(report.outline, order);
    assert_eq!(report.chapter_five, chapter_five);
    assert_eq!(report.chapter_six, OTHER);
    let copy_parent = sample.parent().unwrap();
    opened.copy_to(copy_parent).unwrap();
    assert_project_files(&copy_parent.join(COPY_FOLDER), committed);

    opened.copy_without_history_to(copy_parent).unwrap();
    let fresh_copy = copy_parent.join(FRESH_HISTORY_FOLDER);
    assert_project_files(&fresh_copy, committed);
    let (_, fresh_report) = Editable::open(&fresh_copy, Backend::Embedded).unwrap();
    assert_ne!(fresh_report.commit, report.commit);
    assert!(fresh_report.differences.is_empty());

    if boundary == SaveBoundary::AfterCommit {
        assert_eq!(
            report.differences,
            [FIVE_PATH, MANIFEST].map(|path| Difference {
                path,
                kind: DifferenceKind::Changed,
            })
        );
    } else {
        assert!(report.differences.is_empty());
    }

    // The read-only view does not reserve the WIDE writer lease for its lifetime.
    let root = Dir::open_ambient_dir(sample, ambient_authority()).unwrap();
    let git = open_dir(&root, ".git").unwrap();
    assert!(acquire_writer(&git).is_ok());

    opened.recover_to(copy_parent).unwrap();
    let recovered = copy_parent.join(RECOVERED_FOLDER);
    assert_project_files(&recovered, committed);
    let (mut editable, recovered_report) = Editable::open(&recovered, Backend::Embedded).unwrap();
    assert_eq!(recovered_report.commit, report.commit);
    assert!(recovered_report.differences.is_empty());
    let (next_order, next_chapter) = project_content(!committed);
    let saved = editable
        .save(&recovered_report.commit, next_order, next_chapter, OTHER)
        .unwrap();
    assert!(saved.visible_files_current && saved.index_current);
    assert_project_files(&recovered, !committed);
}

fn project_content(edited: bool) -> (&'static str, &'static str) {
    if edited {
        (MOVED_ORDER, EDITED)
    } else {
        (ORIGINAL_ORDER, FIRST)
    }
}

fn assert_project_files(folder: &Path, edited: bool) {
    let (order, chapter_five) = project_content(edited);
    assert_eq!(
        fs::read(folder.join(MANIFEST)).unwrap(),
        encode_manifest(order).unwrap()
    );
    assert_eq!(
        fs::read(folder.join(FIVE_PATH)).unwrap(),
        chapter_five.as_bytes()
    );
    assert_eq!(fs::read(folder.join(SIX_PATH)).unwrap(), OTHER.as_bytes());
}

type SourceFile = (&'static str, Option<(FileId, Vec<u8>)>);

fn source_files(sample: &Path) -> Vec<SourceFile> {
    let root = Dir::open_ambient_dir(sample, ambient_authority()).unwrap();
    let writer_lock = format!(".git/{WRITER_LOCK}");
    let mut files = Vec::new();
    for path in [
        MARKER,
        MANIFEST,
        FIVE_PATH,
        SIX_PATH,
        ".git/HEAD",
        MAIN_PATH,
        INDEX_PATH,
        INDEX_LOCK_PATH,
        LOCK_PATH,
    ] {
        files.push((path, source_file(&root, sample, path)));
    }
    // The writer lease file persists even though terminating the process releases its lease.
    let writer_lock_state = source_file(&root, sample, &writer_lock);
    assert!(writer_lock_state.is_some());
    files.push((WRITER_LOCK, writer_lock_state));
    files
}

fn source_file(root: &Dir, sample: &Path, path: &str) -> Option<(FileId, Vec<u8>)> {
    match root.symlink_metadata(path) {
        Ok(metadata) => {
            assert!(metadata.is_file() && !is_link(&metadata), "{path}");
            let bytes = fs::read(sample.join(path)).unwrap();
            Some(((metadata.dev(), metadata.ino()), bytes))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound && path == LOCK_PATH => None,
        Err(error) => panic!("could not snapshot {path}: {error}"),
    }
}

fn child_command(sample: &Path, scratch: &Path, boundary: SaveBoundary, phase: &str) -> Command {
    let module = module_path!().split_once("::").unwrap().1;
    let test = format!("{module}::embedded_save_interruption_preserves_the_published_revision");
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(["--exact", &test, "--nocapture"])
        .env(SAMPLE_ENV, sample)
        .env(PHASE_ENV, phase)
        .env(BOUNDARY_ENV, boundary_name(boundary))
        .env_remove("PATH")
        .env("TMPDIR", scratch)
        .env("TEMP", scratch)
        .env("TMP", scratch)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    command
}

struct TestChild(Child);

impl TestChild {
    fn spawn(command: &mut Command) -> Self {
        Self(command.spawn().unwrap())
    }

    fn wait_at_boundary(&mut self, marker: &Path, boundary: SaveBoundary) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let exit = self.0.try_wait().unwrap();
            assert!(
                exit.is_none(),
                "Save child exited before {boundary:?}: {exit:?}"
            );
            if marker.try_exists().unwrap() {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "Save child did not reach {boundary:?}"
            );
            thread::sleep(POLL_INTERVAL);
        }
    }

    fn wait_for_exit(&mut self, description: &str) -> ExitStatus {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(exit) = self.0.try_wait().unwrap() {
                return exit;
            }
            assert!(Instant::now() < deadline, "{description} timed out");
            thread::sleep(POLL_INTERVAL);
        }
    }
}

impl Drop for TestChild {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}
