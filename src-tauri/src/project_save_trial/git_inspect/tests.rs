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

#[cfg(feature = "git2-package-trial")]
#[test]
fn catalog_loads_only_the_requested_body() {
    use super::catalog::{Catalog, Chapter};

    let directory = tempfile::tempdir().unwrap();
    let (folder, commit) = fixture(directory.path());
    let [five, six] = [FIVE_PATH, SIX_PATH].map(|path| {
        let expression = format!("{commit}:{path}");
        let id = git(&folder, &["rev-parse", &expression]);
        let (bucket, name) = id.split_at(2);
        folder.join(".git/objects").join(bucket).join(name)
    });
    let five_bytes = fs::read(&five).unwrap();
    fs::remove_file(&five).unwrap();
    fs::remove_file(&six).unwrap();
    let (catalog, report) = Catalog::open(&folder).unwrap();
    assert_eq!(report.commit, commit);
    assert_eq!(report.outline, r#"["chapter-six","chapter-five"]"#);
    fs::write(&five, five_bytes).unwrap();
    assert_eq!(catalog.read(Chapter::ChapterFive).unwrap().document, FIRST);
    assert!(catalog.read(Chapter::ChapterSix).is_err());
    assert_eq!(fs::read_to_string(folder.join(SIX_PATH)).unwrap(), OTHER);
}

#[cfg(feature = "git2-package-trial")]
#[test]
fn catalog_pins_main_and_does_not_read_or_change_the_working_files() {
    use super::catalog::{Catalog, Chapter};

    let directory = tempfile::tempdir().unwrap();
    let (folder, commit) = fixture(directory.path());
    let (catalog, _) = Catalog::open(&folder).unwrap();
    fs::write(folder.join(FIVE_PATH), SECOND).unwrap();
    let newer_commit = save_fixture(&folder, "later");
    assert_ne!(commit, newer_commit);
    fs::write(folder.join(FIVE_PATH), b"Unsaved visible contents").unwrap();
    let index_lock = folder.join(".git/index.lock");
    fs::write(&index_lock, b"Outside Git lock").unwrap();

    assert_eq!(catalog.read(Chapter::ChapterFive).unwrap().document, FIRST);
    let (fresh, report) = Catalog::open(&folder).unwrap();
    assert_eq!(report.commit, newer_commit);
    assert_eq!(fresh.read(Chapter::ChapterFive).unwrap().document, SECOND);
    assert_eq!(
        fs::read(folder.join(FIVE_PATH)).unwrap(),
        b"Unsaved visible contents"
    );
    assert_eq!(fs::read(index_lock).unwrap(), b"Outside Git lock");
    fs::remove_file(folder.join(MARKER)).unwrap();
    assert!(Catalog::open(&folder).is_err());
}

#[cfg(feature = "git2-package-trial")]
#[test]
fn catalog_verification_reports_visible_and_staged_differences_without_writing() {
    use super::catalog::{Catalog, VerificationOutcome};

    let directory = tempfile::tempdir().unwrap();
    let (folder, commit) = fixture(directory.path());
    let (catalog, _) = Catalog::open(&folder).unwrap();
    let index_path = folder.join(".git/index");
    let original_index = fs::read(&index_path).unwrap();
    let clean = catalog.verification_target().run(|| {});
    assert_eq!(clean.commit, commit);
    assert!(matches!(clean.outcome, VerificationOutcome::Verified));
    assert_eq!(fs::read(&index_path).unwrap(), original_index);

    fs::write(folder.join(FIVE_PATH), SECOND).unwrap();
    let visible = catalog.verification_target().run(|| {});
    let VerificationOutcome::DifferencesFound {
        files,
        index_matches,
    } = visible.outcome
    else {
        panic!("expected visible differences");
    };
    assert!(index_matches);
    assert_eq!(
        files,
        [Difference {
            path: FIVE_PATH,
            kind: DifferenceKind::Changed
        }]
    );

    git(&folder, &["add", "--", FIVE_PATH]);
    let staged_index = fs::read(&index_path).unwrap();
    fs::write(folder.join(FIVE_PATH), FIRST).unwrap();
    let staged = catalog.verification_target().run(|| {});
    let VerificationOutcome::DifferencesFound {
        files,
        index_matches,
    } = staged.outcome
    else {
        panic!("expected staged differences");
    };
    assert!(!index_matches);
    assert!(files.is_empty());
    assert_eq!(fs::read(&index_path).unwrap(), staged_index);
    assert_eq!(fs::read_to_string(folder.join(FIVE_PATH)).unwrap(), FIRST);
    assert_eq!(git(&folder, &["rev-parse", "main"]), commit);
    assert!(!folder.join(".git/index.lock").exists());
    assert!(!folder.join(".git/refs/heads/main.lock").exists());
}

#[cfg(feature = "git2-package-trial")]
#[test]
fn catalog_verification_interrupts_on_lock_or_index_change() {
    use super::catalog::{Catalog, VerificationOutcome};

    let directory = tempfile::tempdir().unwrap();
    let (folder, _) = fixture(directory.path());
    let (catalog, _) = Catalog::open(&folder).unwrap();
    let index_lock = folder.join(".git/index.lock");
    fs::write(&index_lock, b"Outside lock").unwrap();
    let busy = catalog.verification_target().run(|| {});
    assert!(
        matches!(busy.outcome, VerificationOutcome::CheckInterrupted { reason } if reason.contains("index.lock"))
    );
    assert_eq!(fs::read(&index_lock).unwrap(), b"Outside lock");
    fs::remove_file(index_lock).unwrap();

    let changed = catalog.verification_target().run(|| {
        fs::write(folder.join(FIVE_PATH), SECOND).unwrap();
        git(&folder, &["add", "--", FIVE_PATH]);
    });
    assert!(
        matches!(changed.outcome, VerificationOutcome::CheckInterrupted { reason } if reason.contains("staging index changed"))
    );
}

#[cfg(feature = "git2-package-trial")]
#[test]
fn catalog_verification_interrupts_on_visible_file_change() {
    use super::catalog::{Catalog, VerificationOutcome};

    let directory = tempfile::tempdir().unwrap();
    let (folder, _) = fixture(directory.path());
    let (catalog, _) = Catalog::open(&folder).unwrap();
    let changed = catalog.verification_target().run(|| {
        fs::write(folder.join(FIVE_PATH), SECOND).unwrap();
    });
    assert!(
        matches!(changed.outcome, VerificationOutcome::CheckInterrupted { reason } if reason.contains("Visible Git sample files changed"))
    );
}

#[cfg(feature = "git2-package-trial")]
#[test]
fn catalog_verification_interrupts_if_main_advances_during_the_check() {
    use super::catalog::{Catalog, Chapter, VerificationOutcome};

    let directory = tempfile::tempdir().unwrap();
    let (folder, pinned) = fixture(directory.path());
    let (catalog, _) = Catalog::open(&folder).unwrap();
    let report = catalog.verification_target().run(|| {
        fs::write(folder.join(FIVE_PATH), SECOND).unwrap();
        let newer = save_fixture(&folder, "newer during verification");
        assert_ne!(newer, pinned);
        assert_eq!(catalog.read(Chapter::ChapterFive).unwrap().document, FIRST);
    });
    assert_eq!(report.commit, pinned);
    assert!(
        matches!(report.outcome, VerificationOutcome::CheckInterrupted { reason } if reason.contains("Saved main changed"))
    );
    let (reopened, report) = Catalog::open(&folder).unwrap();
    assert_ne!(report.commit, pinned);
    assert!(matches!(
        reopened.verification_target().run(|| {}).outcome,
        VerificationOutcome::Verified
    ));
}

#[cfg(feature = "git2-package-trial")]
#[test]
#[ignore = "run explicitly to compare the native desktop read paths"]
fn measure_desktop_catalog_read() {
    use super::catalog::{Catalog, Chapter, VerificationOutcome};
    use std::time::Instant;

    let directory = tempfile::tempdir().unwrap();
    let (folder, _) = fixture(directory.path());
    let doc = |name: &str| {
        let words = "The harbor lights were visible across the water. ".repeat(4);
        let blocks: Vec<_> = (0..2048)
            .map(|i| serde_json::json!({ "type": "paragraph", "content": [{ "type": "text", "text": format!("{name} {i}: {words}") }] }))
            .collect();
        serde_json::json!({ "type": "doc", "content": blocks }).to_string()
    };
    let five = doc("Chapter Five");
    let six = doc("Chapter Six");
    fs::write(folder.join(FIVE_PATH), &five).unwrap();
    fs::write(folder.join(SIX_PATH), &six).unwrap();
    let tip = save_fixture(&folder, "large chapters");

    println!(
        "chapter_five_bytes={}, chapter_six_bytes={}",
        five.len(),
        six.len()
    );
    println!("run,catalog_ms,selected_ms,eager_inspection_ms,verification_ms");
    for run in 1..=7 {
        let (catalog, report) = Catalog::open(&folder).unwrap();
        let selected = catalog.read(Chapter::ChapterFive).unwrap();
        let start = Instant::now();
        let (_, eager) = inspect_with_backend(&folder, Backend::Embedded).unwrap();
        let eager_ms = start.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(report.commit, tip);
        assert_eq!(selected.document, five);
        assert_eq!(eager.chapter_five, five);
        assert_eq!(eager.chapter_six, six);
        let verification = catalog.verification_target().run(|| {});
        assert!(matches!(
            verification.outcome,
            VerificationOutcome::Verified
        ));
        println!(
            "{run},{:.3},{:.3},{eager_ms:.3},{:.3}",
            report.read_ms, selected.read_ms, verification.elapsed_ms
        );
    }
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
