use git2::Repository;

use super::super::super::{FRESH_HISTORY_FOLDER, RECOVERED_FOLDER};
use super::*;

#[test]
fn recovery_uses_the_opened_commit_without_copying_extra_refs_or_unsaved_files() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, base) = fixture(parent.path());
    let lock = sample.join(LOCK_PATH);
    fs::write(&lock, []).unwrap();
    let (opened, report) = Editable::open_workspace(&sample, Backend::Embedded).unwrap();
    assert!(matches!(opened, Opened::Recovery { .. }));
    assert_eq!(report.commit, base);
    fs::remove_file(lock).unwrap();

    let (mut writer, _) = Editable::open(&sample, Backend::Embedded).unwrap();
    let later = writer.save(&base, MOVED_ORDER, EDITED, OTHER).unwrap();
    assert!(later.visible_files_current && later.index_current);
    assert_ne!(later.commit, base);
    drop(writer);

    let later_ref = format!("{}\n", later.commit);
    fs::write(sample.join(".git/refs/heads/alternate"), &later_ref).unwrap();
    let tags = sample.join(".git/refs/tags");
    fs::create_dir_all(&tags).unwrap();
    fs::write(tags.join("later"), &later_ref).unwrap();
    fs::write(sample.join(SIX_PATH), EDITED).unwrap();
    let unsaved = "unsaved-notes.txt";
    fs::write(sample.join(unsaved), b"Unsaved notes").unwrap();

    opened.recover_to(parent.path()).unwrap();
    let recovered = parent.path().join(RECOVERED_FOLDER);
    assert_eq!(
        git(&sample, &["rev-parse", "refs/heads/main"]),
        later.commit
    );
    assert_eq!(git(&recovered, &["rev-parse", "refs/heads/main"]), base);
    assert_eq!(
        git(&recovered, &["for-each-ref", "--format=%(refname)"]),
        "refs/heads/main"
    );
    assert_eq!(
        fs::read_to_string(recovered.join(FIVE_PATH)).unwrap(),
        FIRST
    );
    assert_eq!(fs::read_to_string(recovered.join(SIX_PATH)).unwrap(), OTHER);
    assert_eq!(fs::read_to_string(sample.join(SIX_PATH)).unwrap(), EDITED);
    assert!(!recovered.join(unsaved).try_exists().unwrap());
    assert_eq!(
        git(
            &recovered,
            &["--no-optional-locks", "status", "--porcelain"]
        ),
        ""
    );
}

#[test]
fn recovery_refuses_destinations_inside_the_source_or_already_present() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, _) = fixture(parent.path());
    fs::write(sample.join(FIVE_PATH), EDITED).unwrap();
    let (opened, _) = Editable::open_workspace(&sample, Backend::Embedded).unwrap();
    assert!(matches!(opened, Opened::Recovery { .. }));

    let inside = sample.join("nested-destination");
    fs::create_dir(&inside).unwrap();
    let error = opened.recover_to(&inside).unwrap_err();
    assert!(error.to_string().contains("outside the Git sample folder"));
    assert!(!inside.join(RECOVERED_FOLDER).try_exists().unwrap());

    let existing = parent.path().join(RECOVERED_FOLDER);
    fs::create_dir(&existing).unwrap();
    // The existing file is at a path recovery would otherwise write.
    let manifest = existing.join(MANIFEST);
    fs::write(&manifest, b"Keep this file").unwrap();
    let error = opened.recover_to(parent.path()).unwrap_err();
    assert!(error.to_string().contains("already exists"));
    assert_eq!(fs::read(&manifest).unwrap(), b"Keep this file");
    assert_eq!(fs::read_dir(&existing).unwrap().count(), 1);
}

#[test]
fn recovery_refuses_a_missing_historical_blob_before_creating_the_output() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, base) = fixture(parent.path());
    let (mut writer, _) = Editable::open(&sample, Backend::Embedded).unwrap();
    let later = writer.save(&base, MOVED_ORDER, EDITED, OTHER).unwrap();
    assert!(later.visible_files_current && later.index_current);
    drop(writer);

    let historical_path = format!("{base}:{FIVE_PATH}");
    let historical_blob = git(&sample, &["rev-parse", &historical_path]);
    let current_path = format!("main:{FIVE_PATH}");
    let current_blob = git(&sample, &["rev-parse", &current_path]);
    assert_ne!(historical_blob, current_blob);
    let (bucket, name) = historical_blob.split_at(2);
    let object = sample.join(".git/objects").join(bucket).join(name);
    let compressed = fs::read(&object).unwrap();
    fs::remove_file(&object).unwrap();

    fs::write(sample.join(FIVE_PATH), FIRST).unwrap();
    let (opened, report) = Editable::open_workspace(&sample, Backend::Embedded).unwrap();
    assert!(matches!(opened, Opened::Recovery { .. }));
    assert_eq!(report.commit, later.commit);
    opened.recover_to(parent.path()).unwrap_err();
    let recovered = parent.path().join(RECOVERED_FOLDER);
    assert!(!recovered.try_exists().unwrap());

    fs::write(object, compressed).unwrap();
    opened.recover_to(parent.path()).unwrap();
    assert_eq!(
        git(&recovered, &["rev-parse", "refs/heads/main"]),
        later.commit
    );
}

#[test]
fn recovery_refuses_more_than_32_reachable_commits_before_creating_the_output() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, tip) = fixture_over_recovery_limit(parent.path());
    assert_eq!(git(&sample, &["rev-list", "--count", "main"]), "33");

    fs::write(sample.join(FIVE_PATH), EDITED).unwrap();
    let (opened, report) = Editable::open_workspace(&sample, Backend::Embedded).unwrap();
    assert!(matches!(opened, Opened::Recovery { .. }));
    assert_eq!(report.commit, tip);
    let error = opened.recover_to(parent.path()).unwrap_err();
    assert!(error.to_string().contains("at most 32 reachable commits"));
    assert!(!parent.path().join(RECOVERED_FOLDER).try_exists().unwrap());
}

#[test]
fn fresh_history_copy_reopens_and_saves_the_pinned_snapshot_without_its_ancestry() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, pinned) = fixture_over_recovery_limit(parent.path());
    let pinned_tree = git(&sample, &["rev-parse", "main^{tree}"]);
    let lock = sample.join(LOCK_PATH);
    fs::write(&lock, []).unwrap();
    let (opened, report) = Editable::open_workspace(&sample, Backend::Embedded).unwrap();
    assert_eq!(report.commit, pinned);
    fs::remove_file(lock).unwrap();

    let (mut writer, _) = Editable::open(&sample, Backend::Embedded).unwrap();
    let later = writer.save(&pinned, MOVED_ORDER, EDITED, OTHER).unwrap();
    assert!(later.visible_files_current && later.index_current);
    drop(writer);
    fs::write(sample.join(SIX_PATH), EDITED).unwrap();
    fs::write(sample.join(".git/index.lock"), []).unwrap();
    fs::write(sample.join("unsaved-notes.txt"), b"Unsaved notes").unwrap();
    let original_files = source_files(&sample);

    let error = opened.recover_to(parent.path()).unwrap_err();
    assert!(error.to_string().contains("at most 32 reachable commits"));
    assert!(!parent.path().join(RECOVERED_FOLDER).try_exists().unwrap());

    assert!(!parent
        .path()
        .join(FRESH_HISTORY_FOLDER)
        .try_exists()
        .unwrap());
    opened.copy_without_history_to(parent.path()).unwrap();
    let copy = parent.path().join(FRESH_HISTORY_FOLDER);
    let path = copy.as_path();
    let root = git(path, &["rev-parse", "main"]);
    assert_ne!(root, pinned);
    assert_eq!(git(path, &["rev-list", "--parents", "main"]), root);
    assert_eq!(git(path, &["rev-parse", "main^{tree}"]), pinned_tree);
    assert!(!path.join("unsaved-notes.txt").try_exists().unwrap());
    assert!(!path.join(".git/index.lock").try_exists().unwrap());
    assert_eq!(
        git(path, &["for-each-ref", "--format=%(refname)"]),
        "refs/heads/main"
    );
    let repo = Repository::open(path).unwrap();
    let odb = repo.odb().unwrap();
    for commit in [&pinned, &later.commit] {
        let id = git2::Oid::from_str(commit).unwrap();
        assert!(!odb.exists(id));
    }
    assert_clean(path);

    let (mut editable, reopened) = Editable::open(path, Backend::Embedded).unwrap();
    assert_eq!(reopened.commit, root);
    assert_eq!(reopened.outline, ORIGINAL_ORDER);
    assert_eq!(reopened.chapter_five, FIRST);
    assert_eq!(reopened.chapter_six, OTHER);
    let saved = editable.save(&root, MOVED_ORDER, EDITED, OTHER).unwrap();
    assert!(saved.visible_files_current && saved.index_current);
    assert_eq!(
        git(path, &["rev-list", "--parents", "main"]),
        format!("{} {root}\n{root}", saved.commit)
    );
    assert_clean(path);
    drop(editable);
    let (_, reopened) = Editable::open(path, Backend::Embedded).unwrap();
    assert_eq!(reopened.commit, saved.commit);
    assert_eq!(reopened.outline, MOVED_ORDER);
    assert_eq!(reopened.chapter_five, EDITED);
    assert_eq!(source_files(&sample), original_files);
}

fn fixture_over_recovery_limit(parent: &Path) -> (PathBuf, String) {
    let (sample, mut tip) = fixture(parent);
    let (mut writer, _) = Editable::open(&sample, Backend::Embedded).unwrap();
    for chapter in [EDITED, FIRST].into_iter().cycle().take(32) {
        let saved = writer.save(&tip, ORIGINAL_ORDER, chapter, OTHER).unwrap();
        assert!(saved.visible_files_current && saved.index_current);
        tip = saved.commit;
    }
    (sample, tip)
}

fn assert_clean(path: &Path) {
    assert_eq!(
        git(path, &["--no-optional-locks", "status", "--porcelain"]),
        ""
    );
}

#[test]
fn fresh_history_copy_requires_recovery_and_refuses_inside_or_existing_destinations() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, _) = fixture(parent.path());
    let (opened, _) = Editable::open_workspace(&sample, Backend::Embedded).unwrap();
    let error = opened.copy_without_history_to(parent.path()).unwrap_err();
    assert!(error.to_string().contains("No read-only recovery sample"));
    assert!(!parent
        .path()
        .join(FRESH_HISTORY_FOLDER)
        .try_exists()
        .unwrap());
    drop(opened);

    fs::write(sample.join(FIVE_PATH), EDITED).unwrap();
    let (opened, _) = Editable::open_workspace(&sample, Backend::Embedded).unwrap();
    let error = opened.copy_without_history_to(&sample).unwrap_err();
    assert!(error.to_string().contains("outside the Git sample folder"));
    assert!(!sample.join(FRESH_HISTORY_FOLDER).try_exists().unwrap());

    let existing = parent.path().join(FRESH_HISTORY_FOLDER);
    fs::create_dir(&existing).unwrap();
    let manifest = existing.join(MANIFEST);
    fs::write(&manifest, b"Keep this file").unwrap();
    let error = opened.copy_without_history_to(parent.path()).unwrap_err();
    assert!(error.to_string().contains("already exists"));
    assert_eq!(fs::read(&manifest).unwrap(), b"Keep this file");
    assert_eq!(fs::read_dir(existing).unwrap().count(), 1);
}
