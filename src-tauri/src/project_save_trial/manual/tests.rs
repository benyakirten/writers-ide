use std::fs;

use super::super::{tests::folder_snapshot, Phase, WRITER_BUSY_MESSAGE};
use super::*;

const FIRST: &str = r#"{"type":"doc","content":[{"type":"paragraph"}]}"#;
const SECOND: &str = r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Changed"}]}]}"#;
const FIVE_FIRST: &str = r#"["chapter-five","chapter-six"]"#;
const SIX_FIRST: &str = r#"["chapter-six","chapter-five"]"#;

fn seed() -> SavedProject {
    SavedProject {
        revision: 0,
        outline: FIVE_FIRST.into(),
        chapter_five: FIRST.into(),
        chapter_six: SECOND.into(),
    }
}

#[test]
fn creates_revision_zero_saves_a_later_snapshot_and_reopens_without_reseeding() {
    let parent = tempfile::tempdir().unwrap();
    let directory = parent.path().join(SAMPLE_FOLDER);
    let seed = seed();
    let mut writer = create_sample(parent.path(), &seed).unwrap();
    assert_eq!(read_sample(&writer.connection).unwrap(), seed);
    assert_eq!(
        read_header_marker(&directory.join(DATABASE)).unwrap(),
        (USER_VERSION, APPLICATION_ID)
    );
    let captured = SavedProject {
        revision: 7,
        outline: SIX_FIRST.into(),
        chapter_five: SECOND.into(),
        chapter_six: FIRST.into(),
    };
    assert_eq!(save_sample(&mut writer, 0, &captured).unwrap(), 7);
    drop(writer);
    let before = folder_snapshot(&directory);
    let (_writer, reopened) = open_sample(&directory).unwrap();
    assert_eq!(reopened, captured);
    assert_eq!(folder_snapshot(&directory), before);
}

#[test]
fn check_save_confirms_only_the_session_attempt_still_on_disk() {
    let parent = tempfile::tempdir().unwrap();
    let original = seed();
    let writer = create_sample(parent.path(), &original).unwrap();
    let mut sample = ActiveSample {
        writer,
        saved: original.clone(),
        last_save: None,
    };
    let mut captured = original;
    captured.revision = 1;
    captured.outline = SIX_FIRST.into();
    let mut invalid = captured.clone();
    invalid.outline = "not JSON".into();
    assert!(sample.save("refused".into(), 0, invalid).is_err());
    assert_eq!(sample.check_save("refused", 0).unwrap(), None);

    sample.save("retry".into(), 0, captured.clone()).unwrap();
    let directory = parent.path().join(SAMPLE_FOLDER);
    let before = folder_snapshot(&directory);
    assert_eq!(sample.check_save("retry", 0).unwrap(), Some(1));
    assert_eq!(sample.check_save("retry", 0).unwrap(), Some(1));
    assert!(sample.check_save("refused", 0).is_err());
    assert_eq!(folder_snapshot(&directory), before);

    // Even the same revision number cannot confirm a different saved capture.
    let outside = Connection::open(directory.join(DATABASE)).unwrap();
    outside
        .execute("UPDATE project SET outline = ?1", [FIVE_FIRST])
        .unwrap();
    let changed = folder_snapshot(&directory);
    assert!(sample.check_save("retry", 0).is_err());
    assert_eq!(folder_snapshot(&directory), changed);
}

#[test]
fn cancellation_allows_retry_but_only_one_selection_or_session_is_admitted() {
    let parent = tempfile::tempdir().unwrap();
    let ignored = parent.path().join("ignored");
    let mode = TrialMode::start(Phase::Manual, Some(ignored.clone())).unwrap();
    let session = mode.manual().unwrap();
    assert!(!ignored.exists());
    let pending = session.begin_selection().unwrap();
    assert!(session.begin_selection().is_err());
    assert!(session.try_access().is_err());
    assert_eq!(Selection::Open.finish(pending, None).unwrap(), None);
    let pending = session.begin_selection().unwrap();
    let seed = seed();
    assert_eq!(
        Selection::Create(seed.clone())
            .finish(pending, None)
            .unwrap(),
        None
    );
    assert_eq!(parent.path().read_dir().unwrap().count(), 0);
    let pending = session.begin_selection().unwrap();
    let selected_parent = Some(parent.path().to_owned());
    assert_eq!(
        Selection::Create(seed.clone())
            .finish(pending, selected_parent)
            .unwrap(),
        Some(seed)
    );
    assert!(session.begin_selection().is_err());
    assert!(session.try_access().unwrap().is_some());
    assert!(mode.writer().is_err());
    assert!(mode.load().is_err());
    assert!(mode.writer_busy_line().is_err());
    assert!(mode.reopen().is_err());
    let scripted = TrialMode::start(Phase::Resume, None).unwrap();
    assert!(scripted.manual().is_err());
}

#[test]
fn create_never_replaces_an_existing_folder_file_or_database() {
    let parent = tempfile::tempdir().unwrap();
    let directory = parent.path().join(SAMPLE_FOLDER);
    fs::write(&directory, "keep me").unwrap();
    let error = create_sample(parent.path(), &seed()).err().unwrap();
    assert!(error.to_string().contains("already exists"));
    assert_eq!(fs::read(&directory).unwrap(), b"keep me");
    fs::remove_file(&directory).unwrap();
    fs::create_dir(&directory).unwrap();
    let database = directory.join(DATABASE);
    fs::write(&database, b"unrecognized data").unwrap();
    let before = folder_snapshot(&directory);
    let error = create_sample(parent.path(), &seed()).err().unwrap();
    assert!(error.to_string().contains("already exists"));
    assert_eq!(folder_snapshot(&directory), before);

    // A competing entry appears after directory creation, before SQLite initialization.
    assert!(initialize_sample(&directory, &seed()).is_err());
    assert_eq!(fs::read(&database).unwrap(), b"unrecognized data");
    assert!(directory.join(WRITER_LOCK).is_file());
}

#[cfg(unix)]
#[test]
fn refuses_a_symlinked_picker_folder_and_never_replaces_a_dangling_child_link() {
    let parent = tempfile::tempdir().unwrap();
    let target = parent.path().join("real");
    fs::create_dir(&target).unwrap();
    let link = parent.path().join("link");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(create_sample(&link, &seed()).is_err());
    assert!(open_sample(&link).is_err());
    assert_eq!(target.read_dir().unwrap().count(), 0);
    let missing = parent.path().join("missing");
    let child = target.join(SAMPLE_FOLDER);
    std::os::unix::fs::symlink(&missing, &child).unwrap();
    assert!(create_sample(&target, &seed()).is_err());
    assert_eq!(fs::read_link(&child).unwrap(), missing);
    assert!(!missing.exists());
}

#[test]
fn open_refuses_unknown_folders_and_invalid_marked_storage_without_changes() {
    let parent = tempfile::tempdir().unwrap();
    let directory = parent.path().join(SAMPLE_FOLDER);
    assert!(open_sample(parent.path()).is_err());
    assert_eq!(parent.path().read_dir().unwrap().count(), 0);

    for (alteration, message) in [
        ("PRAGMA application_id = 0;", NOT_MARKED),
        ("PRAGMA user_version = 2;", NOT_MARKED),
        ("CREATE TABLE unrelated(a);", "expected save trial schema"),
        ("DELETE FROM project;", "has no saved project"),
        (
            "UPDATE project SET outline = '[]';",
            "outline must be a permutation",
        ),
    ] {
        drop(create_sample(parent.path(), &seed()).unwrap());
        let connection = Connection::open(directory.join(DATABASE)).unwrap();
        connection.execute_batch(alteration).unwrap();
        drop(connection);
        let before = folder_snapshot(&directory);
        let error = open_sample(&directory).err().unwrap().to_string();
        assert!(error.contains(message), "unexpected error: {error}");
        assert_eq!(folder_snapshot(&directory), before);
        fs::remove_dir_all(&directory).unwrap();
    }
}

#[test]
fn busy_open_refuses_before_inspecting_sidecars_and_scripted_resume_cannot_take_over() {
    let parent = tempfile::tempdir().unwrap();
    let directory = parent.path().join(SAMPLE_FOLDER);
    let mut writer = create_sample(parent.path(), &seed()).unwrap();
    let scripted_baseline = SavedProject {
        revision: 2,
        ..seed()
    };
    save_sample(&mut writer, 0, &scripted_baseline).unwrap();
    let sidecar = directory.join(super::super::SIDECARS[0]);
    fs::write(&sidecar, b"simulated journal").unwrap();
    let before_busy = folder_snapshot(&directory);
    let error = open_sample(&directory).err().unwrap();
    assert_eq!(error.to_string(), WRITER_BUSY_MESSAGE);
    assert_eq!(folder_snapshot(&directory), before_busy);
    fs::remove_file(&sidecar).unwrap();
    drop(writer);

    let before = folder_snapshot(&directory);
    let resume = TrialMode::start(Phase::Resume, Some(directory.clone())).unwrap();
    assert!(resume.load().unwrap_err().contains("manual phase"));
    assert_eq!(folder_snapshot(&directory), before);
    let (_writer, project) = open_sample(&directory).unwrap();
    assert_eq!(project, scripted_baseline);
}

#[test]
fn stale_base_is_checked_against_disk_and_leaves_all_fields_unchanged() {
    let parent = tempfile::tempdir().unwrap();
    let directory = parent.path().join(SAMPLE_FOLDER);
    let mut writer = create_sample(parent.path(), &seed()).unwrap();
    let external = Connection::open(directory.join(DATABASE)).unwrap();
    external
        .execute("UPDATE project SET revision = 3", [])
        .unwrap();
    drop(external);
    let before = folder_snapshot(&directory);
    let edited = SavedProject {
        revision: 5,
        outline: SIX_FIRST.into(),
        ..seed()
    };
    let error = save_sample(&mut writer, 0, &edited).unwrap_err();
    assert!(error.to_string().contains("base revision"));
    let not_advanced = SavedProject {
        revision: 3,
        ..edited
    };
    let error = save_sample(&mut writer, 3, &not_advanced).unwrap_err();
    assert!(error.to_string().contains("must advance"));
    assert_eq!(folder_snapshot(&directory), before);
}
