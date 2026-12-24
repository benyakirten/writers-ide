use super::super::super::catalog::{Catalog, Chapter, VerificationOutcome};
use super::*;

fn verified_catalog(sample: &Path) -> Catalog {
    let (catalog, _) = Catalog::open(sample).unwrap();
    let result = catalog.verification_target().run(|| {});
    assert!(matches!(result.outcome, VerificationOutcome::Verified));
    catalog
}

#[test]
fn catalog_handoff_takes_the_writer_lease_and_saves_from_the_pin() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, pinned) = fixture(parent.path());
    let catalog = verified_catalog(&sample);
    let target = catalog.verification_target();
    let (competing, _) = Editable::open(&sample, Backend::Embedded).unwrap();
    let error = target.enable_editing().err().unwrap();
    assert_eq!(error.to_string(), WRITER_BUSY_MESSAGE);
    drop(competing);

    let before = source_files(&sample);
    let (opened, report) = target.enable_editing().unwrap();
    assert_eq!(report.commit, pinned);
    assert_eq!(report.chapter_five, FIRST);
    assert_eq!(source_files(&sample), before);
    let Opened::Editable(mut writer) = opened else {
        panic!("expected writable handoff");
    };
    let error = Editable::open(&sample, Backend::Embedded).err().unwrap();
    assert_eq!(error.to_string(), WRITER_BUSY_MESSAGE);

    let saved = writer.save(&pinned, MOVED_ORDER, EDITED, OTHER).unwrap();
    assert!(saved.visible_files_current && saved.index_current);
    assert_eq!(git(&sample, &["rev-parse", "main^1"]), pinned);
    assert_eq!(
        git(
            &sample,
            &[
                "--no-optional-locks",
                "status",
                "--short",
                "--",
                FIVE_PATH,
                SIX_PATH,
                MANIFEST
            ]
        ),
        ""
    );
    drop(writer);
    let (_, reopened) = Editable::open(&sample, Backend::Embedded).unwrap();
    assert_eq!(reopened.commit, saved.commit);
    assert_eq!(reopened.outline, MOVED_ORDER);
    assert_eq!(reopened.chapter_five, EDITED);
}

#[test]
fn catalog_handoff_refuses_a_later_commit_without_switching_chapters() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, pinned) = fixture(parent.path());
    let catalog = verified_catalog(&sample);
    let (mut other, _) = Editable::open(&sample, Backend::Embedded).unwrap();
    let newer = other.save(&pinned, MOVED_ORDER, EDITED, OTHER).unwrap();
    assert!(newer.visible_files_current && newer.index_current);
    drop(other);

    let before = source_files(&sample);
    let error = catalog
        .verification_target()
        .enable_editing()
        .err()
        .unwrap();
    assert!(error.to_string().contains("saved commit changed"));
    assert_eq!(catalog.read(Chapter::ChapterFive).unwrap().document, FIRST);
    assert_eq!(source_files(&sample), before);
    let (reopened, report) = Catalog::open(&sample).unwrap();
    assert_eq!(report.commit, newer.commit);
    // Refusing the stale pin must have released the lease.
    assert!(reopened.verification_target().enable_editing().is_ok());
}

#[test]
fn catalog_handoff_rechecks_visible_files_index_and_locks_after_verification() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, _) = fixture(parent.path());
    let catalog = verified_catalog(&sample);
    let target = catalog.verification_target();
    let five = sample.join(FIVE_PATH);
    let index = sample.join(".git/index");
    let original_index = fs::read(&index).unwrap();
    fs::write(&five, EDITED).unwrap();
    let before = source_files(&sample);
    let error = target.enable_editing().err().unwrap();
    assert!(error
        .to_string()
        .contains("Visible Git sample files differ"));
    assert_eq!(source_files(&sample), before);

    git(&sample, &["add", "--", FIVE_PATH]);
    fs::write(&five, FIRST).unwrap();
    let before = source_files(&sample);
    let error = target.enable_editing().err().unwrap();
    assert!(error.to_string().contains("staging index differs"));
    assert_eq!(source_files(&sample), before);
    // Restore the exact verified fixture index before testing the separate lock cases.
    fs::write(&index, original_index).unwrap();

    for (path, text) in [
        (".git/index.lock", "index is locked"),
        (LOCK_PATH, "branch is locked"),
    ] {
        let lock = sample.join(path);
        fs::write(&lock, b"Outside lock").unwrap();
        let before = source_files(&sample);
        let error = target.enable_editing().err().unwrap();
        assert!(error.to_string().contains(text));
        assert_eq!(source_files(&sample), before);
        fs::remove_file(lock).unwrap();
    }
    assert!(target.enable_editing().is_ok());
}
