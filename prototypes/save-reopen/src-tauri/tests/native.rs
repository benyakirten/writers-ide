use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

use rusqlite::Connection;
use save_reopen_fixture::store::{
    read_catalog, read_payload, Catalog, Item, Payload, Reference, SaveRequest, Store,
};
use tempfile::tempdir;

const CHAPTER: &[u8] = br#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","marks":[{"type":"strong"}],"text":"Chapter introduction"}]},{"type":"page_break"},{"type":"paragraph","content":[{"type":"text","text":"After the break"}]}]}"#;
const MAP: &[u8] = &[0, 0xff, b'm', b'a', b'p', 0xfe, 0];
const UPDATED: &[u8] = b"captured replacement chapter bytes";
const PROCESS_DEADLINE: Duration = Duration::from_secs(15);
const POLL_INTERVAL: Duration = Duration::from_millis(10);

fn item(id: &str, parent: Option<&str>, position: u32, format: Option<&str>) -> Item {
    Item {
        id: id.into(),
        parent_id: parent.map(str::to_owned),
        position,
        title: id.into(),
        format: format.map(str::to_owned),
        format_version: format.map(|_| 1),
    }
}

fn reference(source: &str, target: &str) -> Reference {
    Reference {
        source_id: source.into(),
        target_id: target.into(),
    }
}

fn payload(id: &str, bytes: &[u8]) -> Payload {
    Payload {
        id: id.into(),
        bytes: bytes.into(),
    }
}

fn initial_save() -> SaveRequest {
    SaveRequest {
        expected_revision: 0,
        catalog: Catalog {
            revision: 1,
            items: vec![
                item("work-a", None, 0, None),
                item("work-b", None, 1, None),
                item("chapter", Some("work-a"), 0, Some("prosemirror")),
                item("scene-a", Some("chapter"), 0, None),
                item("scene-b", Some("chapter"), 1, None),
                item("map", None, 2, Some("unknown.map")),
            ],
            references: vec![reference("chapter", "map"), reference("scene-a", "map")],
        },
        payloads: vec![payload("chapter", CHAPTER), payload("map", MAP)],
        history: None,
    }
}

fn moved_save(mut catalog: Catalog) -> SaveRequest {
    let expected_revision = catalog.revision;
    // The stored revision tracks the captured edit, not how many saves have completed.
    catalog.revision = 4;
    let chapter = catalog
        .items
        .iter_mut()
        .find(|item| item.id == "chapter")
        .unwrap();
    chapter.parent_id = Some("work-b".into());
    chapter.title = "Renamed chapter".into();
    SaveRequest {
        expected_revision,
        catalog,
        payloads: vec![payload("chapter", UPDATED)],
        history: None,
    }
}

fn assert_payload(root: &Path, id: &str, bytes: &[u8]) {
    assert_eq!(read_payload(root, id).unwrap(), payload(id, bytes));
}

#[test]
fn initializes_empty_and_reopens_captured_state() {
    let root = tempdir().unwrap();
    let mut store = Store::open(root.path()).unwrap();
    let empty = Catalog {
        revision: 0,
        items: vec![],
        references: vec![],
    };
    assert_eq!(read_catalog(root.path()).unwrap(), empty);
    assert!(read_payload(root.path(), "chapter").is_err());

    let initial = initial_save();
    assert_eq!(store.save(initial.clone()).unwrap(), 1);
    assert_eq!(read_catalog(root.path()).unwrap(), initial.catalog);
    assert_payload(root.path(), "chapter", CHAPTER);
    assert_payload(root.path(), "map", MAP);

    let moved = moved_save(initial.catalog);
    assert_eq!(store.save(moved.clone()).unwrap(), 4);
    drop(store);
    assert_eq!(read_catalog(root.path()).unwrap(), moved.catalog);
    assert_payload(root.path(), "chapter", UPDATED);
    assert_payload(root.path(), "map", MAP);

    let mut store = Store::open(root.path()).unwrap();
    let mut catalog = moved.catalog;
    catalog.revision = 5;
    catalog.items.retain(|item| item.id != "map");
    catalog.references.clear();
    let chapter = catalog
        .items
        .iter_mut()
        .find(|item| item.id == "chapter")
        .unwrap();
    chapter.format = None;
    chapter.format_version = None;
    let deletion = SaveRequest {
        catalog: catalog.clone(),
        expected_revision: 4,
        payloads: vec![],
        history: None,
    };
    assert_eq!(store.save(deletion).unwrap(), 5);
    assert_eq!(read_catalog(root.path()).unwrap(), catalog);
    for id in ["map", "chapter"] {
        let error = read_payload(root.path(), id).unwrap_err();
        assert!(error.contains("payload not found"), "{error}");
    }
}

#[test]
fn catalog_read_does_not_query_payload_storage() {
    let root = tempdir().unwrap();
    let mut store = Store::open(root.path()).unwrap();
    let initial = initial_save();
    store.save(initial.clone()).unwrap();
    drop(store);

    let connection = Connection::open(root.path().join("project.sqlite3")).unwrap();
    connection.execute_batch("DROP TABLE payloads").unwrap();
    assert_eq!(read_catalog(root.path()).unwrap(), initial.catalog);
    assert!(read_payload(root.path(), "chapter").is_err());
}

#[test]
fn failed_precommit_and_stale_save_leave_previous_revision_intact() {
    let root = tempdir().unwrap();
    let mut store = Store::open(root.path()).unwrap();
    let initial = initial_save();
    store.save(initial.clone()).unwrap();
    let moved = moved_save(initial.catalog.clone());

    let failure = store.save_with_hook(moved.clone(), || {
        assert_eq!(read_catalog(root.path()).unwrap(), initial.catalog);
        assert_payload(root.path(), "chapter", CHAPTER);
        Err("injected precommit failure".into())
    });
    assert_eq!(failure.unwrap_err(), "injected precommit failure");
    assert_eq!(read_catalog(root.path()).unwrap(), initial.catalog);
    assert_payload(root.path(), "chapter", CHAPTER);
    assert_payload(root.path(), "map", MAP);

    store.save(moved.clone()).unwrap();
    let error = store
        .save_with_hook(moved.clone(), || panic!("stale save reached precommit"))
        .unwrap_err();
    assert!(error.contains("stale save base"), "{error}");
    let mut nonadvancing = moved.clone();
    nonadvancing.expected_revision = 4;
    let error = store.save(nonadvancing).unwrap_err();
    assert!(error.contains("must advance"), "{error}");
    assert_eq!(read_catalog(root.path()).unwrap(), moved.catalog);
    assert_payload(root.path(), "chapter", UPDATED);
}

#[test]
fn rejects_invalid_snapshots_without_changing_the_store() {
    let root = tempdir().unwrap();
    let mut store = Store::open(root.path()).unwrap();
    let initial = initial_save();
    store.save(initial.clone()).unwrap();
    let base = moved_save(initial.catalog.clone());

    let mut cycle = base.clone();
    cycle.catalog.items[2].parent_id = Some("scene-a".into());
    let mut missing_parent = base.clone();
    missing_parent.catalog.items[2].parent_id = Some("absent".into());
    let mut duplicate_position = base.clone();
    duplicate_position.catalog.items[4].position = 0;
    let mut duplicate_item = base.clone();
    duplicate_item.catalog.items[3].id = "chapter".into();
    let mut bad_reference = base.clone();
    bad_reference.catalog.references[0].target_id = "absent".into();
    let mut duplicate_reference = base.clone();
    duplicate_reference
        .catalog
        .references
        .push(reference("chapter", "map"));
    let mut unpaired_metadata = base.clone();
    unpaired_metadata.catalog.items[2].format_version = None;
    let mut missing_payload = base.clone();
    missing_payload.catalog.items[5].format_version = Some(2);
    let mut new_item_missing_payload = base.clone();
    new_item_missing_payload
        .catalog
        .items
        .push(item("new", None, 3, Some("unknown.new")));
    let mut orphan_payload = base.clone();
    orphan_payload
        .payloads
        .push(payload("work-a", b"no format"));
    let mut duplicate_payload = base.clone();
    duplicate_payload
        .payloads
        .push(payload("chapter", b"duplicate"));
    let mut too_large = base;
    too_large.payloads[0].bytes.resize(4 * 1024 * 1024 + 1, 0);

    for (candidate, expected) in [
        (cycle, "cycle"),
        (missing_parent, "unknown parent"),
        (duplicate_position, "duplicate sibling position"),
        (duplicate_item, "duplicate item ID"),
        (bad_reference, "reference names an unknown item"),
        (duplicate_reference, "duplicate reference"),
        (unpaired_metadata, "inconsistent payload metadata"),
        (missing_payload, "missing payload"),
        (new_item_missing_payload, "missing payload"),
        (orphan_payload, "no matching formatted item"),
        (duplicate_payload, "duplicate payload"),
        (too_large, "fixture byte limit"),
    ] {
        let error = store.save(candidate).unwrap_err();
        assert!(
            error.contains(expected),
            "expected {expected:?}, got {error:?}"
        );
    }
    assert_eq!(read_catalog(root.path()).unwrap(), initial.catalog);
    assert_payload(root.path(), "chapter", CHAPTER);
    assert_payload(root.path(), "map", MAP);
}

#[test]
fn refuses_unknown_schema_without_modifying_folder() {
    let root = tempdir().unwrap();
    let store = Store::open(root.path()).unwrap();
    drop(store);
    let database = root.path().join("project.sqlite3");
    let connection = Connection::open(&database).unwrap();
    connection
        .pragma_update(None, "user_version", 9001)
        .unwrap();
    drop(connection);
    // Model an unrecognized folder that does not already have a fixture lock file.
    fs::remove_file(root.path().join("writer.lock")).unwrap();
    let original = fs::read(&database).unwrap();
    let error = Store::open(root.path())
        .err()
        .expect("unknown schema was accepted");
    assert!(error.contains("unsupported fixture schema"), "{error}");
    assert!(read_catalog(root.path()).is_err());
    assert!(read_payload(root.path(), "chapter").is_err());
    assert_eq!(fs::read(&database).unwrap(), original);
    let entries: Vec<_> = fs::read_dir(root.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries, ["project.sqlite3"]);
}

#[test]
fn subprocess_distinguishes_interrupted_write_from_lost_acknowledgment() {
    let root = tempdir().unwrap();
    let mut store = Store::open(root.path()).unwrap();
    let initial = initial_save();
    store.save(initial.clone()).unwrap();
    drop(store);

    let mut interrupted = WriterChild::spawn(root.path(), "precommit");
    interrupted.wait_for_marker(&root.path().join("precommit"));
    WriterChild::spawn(root.path(), "busy").assert_success();
    assert_eq!(read_catalog(root.path()).unwrap(), initial.catalog);
    assert_payload(root.path(), "chapter", CHAPTER);
    interrupted.kill_and_wait();
    WriterChild::spawn(root.path(), "open").assert_success();
    assert_eq!(read_catalog(root.path()).unwrap(), initial.catalog);
    assert_payload(root.path(), "chapter", CHAPTER);
    assert_payload(root.path(), "map", MAP);

    let mut unacknowledged = WriterChild::spawn(root.path(), "committed");
    unacknowledged.wait_for_marker(&root.path().join("committed"));
    unacknowledged.kill_and_wait();
    WriterChild::spawn(root.path(), "open").assert_success();
    let committed = moved_save(initial.catalog);
    assert_eq!(read_catalog(root.path()).unwrap(), committed.catalog);
    assert_payload(root.path(), "chapter", UPDATED);
    assert_payload(root.path(), "map", MAP);

    let mut store = Store::open(root.path()).unwrap();
    let error = store.save(committed).unwrap_err();
    assert!(error.contains("stale save base"), "{error}");
}

#[test]
#[ignore = "subprocess helper; run via subprocess_distinguishes_interrupted_write_from_lost_acknowledgment"]
fn writer_subprocess() {
    let Some(mode) = std::env::var_os("SAVE_REOPEN_TEST_MODE") else {
        return;
    };
    let root = PathBuf::from(std::env::var_os("SAVE_REOPEN_TEST_ROOT").unwrap());
    match mode.to_str().unwrap() {
        "busy" => {
            let error = Store::open(&root)
                .err()
                .expect("second writer acquired the lock");
            assert!(error.contains("busy"), "{error}");
        }
        "open" => {
            let _store = Store::open(&root).unwrap();
        }
        "precommit" => {
            let mut store = Store::open(&root).unwrap();
            let request = moved_save(read_catalog(&root).unwrap());
            let _ = store.save_with_hook(request, || signal_and_wait(&root.join("precommit")));
            panic!("writer was not killed while waiting to commit");
        }
        "committed" => {
            let mut store = Store::open(&root).unwrap();
            let request = moved_save(read_catalog(&root).unwrap());
            assert_eq!(store.save(request).unwrap(), 4);
            signal_and_wait(&root.join("committed"));
        }
        _ => panic!("unexpected subprocess mode"),
    }
}

fn signal_and_wait(marker: &Path) -> ! {
    fs::write(marker, []).unwrap();
    let deadline = Instant::now() + PROCESS_DEADLINE * 4;
    loop {
        assert!(Instant::now() < deadline, "parent did not stop subprocess");
        thread::sleep(POLL_INTERVAL);
    }
}

struct WriterChild(Child);

impl WriterChild {
    fn spawn(root: &Path, mode: &str) -> Self {
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "writer_subprocess"])
            .env("SAVE_REOPEN_TEST_ROOT", root)
            .env("SAVE_REOPEN_TEST_MODE", mode)
            .spawn()
            .unwrap();
        Self(child)
    }

    fn wait_for_marker(&mut self, marker: &Path) {
        let deadline = Instant::now() + PROCESS_DEADLINE;
        loop {
            let status = self.0.try_wait().unwrap();
            assert!(
                status.is_none(),
                "writer exited before {marker:?}: {status:?}"
            );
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
        let status = self.wait_for_exit();
        assert!(status.success(), "writer subprocess failed: {status}");
    }

    fn kill_and_wait(&mut self) {
        self.0.kill().unwrap();
        let status = self.wait_for_exit();
        assert!(
            !status.success(),
            "writer did not exit from forced termination"
        );
    }

    fn wait_for_exit(&mut self) -> ExitStatus {
        let deadline = Instant::now() + PROCESS_DEADLINE;
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for writer subprocess"
            );
            thread::sleep(POLL_INTERVAL);
        }
    }
}

impl Drop for WriterChild {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
