use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread;
use std::time::{Duration, Instant};

use rusqlite::{Connection, OpenFlags};

use super::{store, Action, Body, Catalog, IncrementalFixture, SaveRequest, Seed};
use crate::project_session::CHAPTER_ID;

const CHILD_TEST: &str = "incremental_session::restart_tests::restart_writer_subprocess";
const ROOT_ENV: &str = "INCREMENTAL_RESTART_TEST_ROOT";
const MODE_ENV: &str = "INCREMENTAL_RESTART_TEST_MODE";
const PROCESS_DEADLINE: Duration = Duration::from_secs(15);
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const OWNER_READY: &str = "owner-ready";
const OWNER_RELEASE: &str = "owner-release";

// Use non-ASCII prose and intentional whitespace to check byte preservation, not just JSON equality.
const FIRST_EDIT: &str = r#"[
  {"type":"paragraph", "content":[{"type":"text", "text":"Le phare s’allume."}]}
]"#;
const SECOND_EDIT: &str = r#"[
  {"type":"paragraph", "content":[{"type":"text", "text":"Le phare s’allume."}]},
  {"type":"paragraph", "content":[{"type":"text", "text":"A ship answers. ⚓"}]}
]"#;

#[test]
fn idle_writer_refuses_contender_and_next_process_appends() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("project");
    fs::create_dir(&root).unwrap();
    let mut owner = WriterChild::spawn(&root, "owner");
    owner.wait_for_marker(&folder.path().join(OWNER_READY));

    assert_stored_edits(&root, 3);
    WriterChild::spawn(&root, "busy").assert_success();
    assert_stored_edits(&root, 3);
    owner.assert_running();

    fs::write(folder.path().join(OWNER_RELEASE), []).unwrap();
    owner.assert_success();
    assert!(root.join(store::RESTART_LOCK_NAME).is_file());
    WriterChild::spawn(&root, "append").assert_success();
    assert_stored_edits(&root, 4);
    assert!(root.join(store::RESTART_LOCK_NAME).is_file());
}

#[test]
fn create_does_not_reseed_an_existing_project() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    WriterChild::spawn(root, "create").assert_success();
    let before = folder_bytes(root);
    WriterChild::spawn(root, "already-created").assert_success();
    assert_eq!(folder_bytes(root), before);
}

#[test]
fn missing_database_is_not_created_on_reopen() {
    assert_reopen_leaves_folder_unchanged("missing-database", |root| {
        fs::remove_file(root.join(store::DB_NAME)).unwrap();
    });
}

#[test]
fn unsupported_schema_is_not_modified_on_reopen() {
    assert_reopen_leaves_folder_unchanged("unsupported-schema", |root| {
        let connection = open_existing_database(root);
        connection
            .pragma_update(None, "user_version", i32::MAX)
            .unwrap();
    });
}

#[test]
fn wrong_identity_is_not_modified_on_reopen() {
    assert_reopen_leaves_folder_unchanged("wrong-identity", |root| {
        let connection = open_existing_database(root);
        connection.pragma_update(None, "application_id", 0).unwrap();
    });
}

#[test]
fn missing_writer_lock_is_not_created_on_reopen() {
    assert_reopen_leaves_folder_unchanged("missing-lock", |root| {
        fs::remove_file(root.join(store::RESTART_LOCK_NAME)).unwrap();
    });
}

#[test]
#[ignore = "subprocess helper for incremental folder restart tests"]
fn restart_writer_subprocess() {
    let Some(mode) = std::env::var_os(MODE_ENV) else {
        return;
    };
    let root = PathBuf::from(std::env::var_os(ROOT_ENV).unwrap());
    let error = match mode.to_str().unwrap() {
        "owner" => return save_and_hold(&root),
        "append" => return reopen_and_append(&root),
        "create" => {
            IncrementalFixture::create_restart_fixture(&root).unwrap();
            return;
        }
        "already-created" => {
            let cause = IncrementalFixture::create_restart_fixture(&root)
                .err()
                .expect("subprocess unexpectedly re-created the fixture");
            assert!(cause.contains("incremental restart fixture needs an empty folder"));
            return;
        }
        "busy" => "project is busy",
        "missing-database" => "missing incremental fixture database",
        "unsupported-schema" => "unsupported incremental fixture schema version",
        "wrong-identity" => "not an incremental restart fixture",
        "missing-lock" => "missing incremental fixture writer lock",
        _ => panic!("unexpected restart subprocess mode: {mode:?}"),
    };
    let cause = IncrementalFixture::reopen_restart_fixture(&root)
        .err()
        .expect("subprocess unexpectedly reopened the fixture");
    assert!(cause.contains(error), "expected {error:?}, got {cause:?}");
}

fn save_and_hold(root: &Path) {
    let fixture = IncrementalFixture::create_restart_fixture(root).unwrap();
    let reader = fixture.reader().unwrap();
    assert_catalog(&reader.catalog(None).unwrap(), 2, 2, 2, 1);
    save_edit(&fixture, 2, FIRST_EDIT);

    // The receipt confirms commit. Keep the fixture alive without any save in flight.
    let control = root.parent().unwrap();
    fs::write(control.join(OWNER_READY), []).unwrap();
    let release = control.join(OWNER_RELEASE);
    let deadline = Instant::now() + PROCESS_DEADLINE * 3;
    while !release.try_exists().unwrap() {
        assert!(Instant::now() < deadline, "parent did not release owner");
        thread::sleep(POLL_INTERVAL);
    }
    drop(reader);
    drop(fixture);
}

fn reopen_and_append(root: &Path) {
    let fixture = IncrementalFixture::reopen_restart_fixture(root).unwrap();
    let reader = fixture.reader().unwrap();
    let head = reader.catalog(None).unwrap();
    assert_catalog(&head, 3, 3, 3, 2);
    assert_body(reader.body(head.point, CHAPTER_ID).unwrap(), 3, FIRST_EDIT);
    let parent = reader.catalog(head.parent).unwrap();
    assert_catalog(&parent, 3, 3, 2, 1);
    let parent_chapter = reader.body(parent.point, CHAPTER_ID).unwrap();
    let seed = store::linked_chapter_blocks().unwrap().to_string();
    assert_body(parent_chapter, 2, &seed);
    save_edit(&fixture, head.point, SECOND_EDIT);
    assert_catalog(&reader.catalog(None).unwrap(), 4, 4, 4, 3);
    assert_body(reader.body(4, CHAPTER_ID).unwrap(), 4, SECOND_EDIT);
    assert_body(reader.body(3, CHAPTER_ID).unwrap(), 3, FIRST_EDIT);
}

fn save_edit(fixture: &IncrementalFixture, base: i64, chapter: &str) {
    let request = SaveRequest {
        expected_revision: base,
        expected_point: base,
        action: Action::Append {
            chapter: Some(chapter.to_owned()),
            note: None,
            move_to: None,
        },
    };
    let reply = fixture.submit(request, false, false).unwrap();
    let receipt = reply.blocking_recv().unwrap().unwrap();
    assert_eq!(
        (receipt.revision, receipt.point, receipt.parent),
        (base + 1, base + 1, Some(base))
    );
}

fn assert_stored_edits(root: &Path, head: i64) {
    let item_count = store::item_count(Seed::Small);
    let current = store::read_catalog(root, None, item_count).unwrap();
    assert_catalog(&current, head, head, head, head - 1);
    let first = store::read_catalog(root, Some(3), item_count).unwrap();
    assert_catalog(&first, head, head, 3, 2);
    assert_body(
        store::read_body(root, 3, CHAPTER_ID).unwrap(),
        3,
        FIRST_EDIT,
    );
    if head == 4 {
        assert_body(
            store::read_body(root, 4, CHAPTER_ID).unwrap(),
            4,
            SECOND_EDIT,
        );
    }
}

fn assert_catalog(catalog: &Catalog, revision: i64, saved_point: i64, point: i64, parent: i64) {
    assert_eq!(
        (
            catalog.revision,
            catalog.saved_point,
            catalog.point,
            catalog.parent
        ),
        (revision, saved_point, point, Some(parent))
    );
}

fn assert_body(body: Body, version: i64, chapter: &str) {
    assert_eq!(body.version, version);
    assert_eq!(
        body.text, chapter,
        "chapter bytes differ at version {version}"
    );
}

fn open_existing_database(root: &Path) -> Connection {
    Connection::open_with_flags(root.join(store::DB_NAME), OpenFlags::SQLITE_OPEN_READ_WRITE)
        .unwrap()
}

fn assert_reopen_leaves_folder_unchanged(mode: &str, change: impl FnOnce(&Path)) {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    WriterChild::spawn(root, "create").assert_success();
    change(root);
    let before = folder_bytes(root);
    WriterChild::spawn(root, mode).assert_success();
    let after = folder_bytes(root);
    assert!(
        before.keys().eq(after.keys()),
        "{mode}: folder entries changed"
    );
    for (name, bytes) in before {
        assert!(bytes == after[&name], "{mode}: {name:?} bytes changed");
    }
}

fn folder_bytes(root: &Path) -> BTreeMap<OsString, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let bytes = fs::read(entry.path()).unwrap();
        files.insert(entry.file_name(), bytes);
    }
    files
}

struct WriterChild {
    process: Child,
    mode: String,
}

impl WriterChild {
    fn spawn(root: &Path, mode: &str) -> Self {
        let process = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", CHILD_TEST])
            .env(ROOT_ENV, root)
            .env(MODE_ENV, mode)
            .spawn()
            .unwrap();
        Self {
            process,
            mode: mode.to_owned(),
        }
    }

    fn assert_running(&mut self) {
        let status = self.process.try_wait().unwrap();
        assert!(
            status.is_none(),
            "{} subprocess exited early: {status:?}",
            self.mode
        );
    }

    fn wait_for_marker(&mut self, marker: &Path) {
        let deadline = Instant::now() + PROCESS_DEADLINE;
        loop {
            self.assert_running();
            if marker.try_exists().unwrap() {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {marker:?}"
            );
            thread::sleep(POLL_INTERVAL);
        }
    }

    fn assert_success(mut self) {
        let deadline = Instant::now() + PROCESS_DEADLINE;
        loop {
            let status = self.process.try_wait().unwrap();
            if let Some(status) = status {
                assert!(
                    status.success(),
                    "{} subprocess failed: {status}",
                    self.mode
                );
                return;
            }
            assert!(
                Instant::now() < deadline,
                "{} subprocess timed out",
                self.mode
            );
            thread::sleep(POLL_INTERVAL);
        }
    }
}

impl Drop for WriterChild {
    fn drop(&mut self) {
        if !matches!(self.process.try_wait(), Ok(Some(_))) {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }
}
