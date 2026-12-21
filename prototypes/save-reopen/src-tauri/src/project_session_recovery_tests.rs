use std::path::{Path, PathBuf};
use std::process::{self, Command, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::{expected_paste, paste_seed, verify_paste_smoke};
use crate::store::{read_project_snapshot, SaveRequest, Store};

const PRECOMMIT_EXIT: i32 = 31;
const COMMITTED_EXIT: i32 = 32;

fn paste_requests() -> (SaveRequest, SaveRequest) {
    let mut initial = paste_seed();
    let original: Value = serde_json::from_slice(&initial.payloads[0].bytes).unwrap();
    let edited = expected_paste(&original).unwrap();
    let second = std::str::from_utf8(&initial.payloads[1].bytes).unwrap();
    let selection = json!({"anchor": 2, "head": 2});
    let root = json!({
        "key": "00000000-0000-4000-8000-000000000001",
        "parent": null,
        "chapter": original.to_string(),
        "secondChapter": second,
        "note": null,
        "selection": selection,
        "undoSelection": null,
    });
    let child = json!({
        "key": "00000000-0000-4000-8000-000000000002",
        "parent": 0,
        "chapter": edited.to_string(),
        "secondChapter": second,
        "note": null,
        "selection": selection,
        "undoSelection": selection,
    });
    let mut history = json!({
        "version": 3,
        "projectId": "00000000-0000-4000-8000-000000000000",
        "active": 0,
        "nodes": [root],
    });
    initial.history = Some(history.to_string());
    let mut pasted = initial.clone();
    pasted.expected_revision = 1;
    pasted.catalog.revision = 2;
    pasted.payloads[0].bytes = edited.to_string().into_bytes();
    history["active"] = json!(1);
    history["nodes"].as_array_mut().unwrap().push(child);
    pasted.history = Some(history.to_string());
    (initial, pasted)
}

fn assert_reopened(root: &Path, expected: &SaveRequest) {
    let snapshot = read_project_snapshot(root).unwrap();
    assert_eq!(snapshot.catalog, expected.catalog);
    assert_eq!(snapshot.payloads, expected.payloads);
    assert_eq!(snapshot.history, expected.history);
}

fn child_status(root: &Path, stage: &str) -> ExitStatus {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "project_session::recovery_tests::paste_worker_subprocess",
        ])
        .env("WIDE_PASTE_RECOVERY_TEST_ROOT", root)
        .env("WIDE_PASTE_RECOVERY_TEST_STAGE", stage)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("paste process stage timed out: {stage}");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn paste_snapshot_and_history_reopen_together_after_writer_exit() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let (initial, _) = paste_requests();
    let mut store = Store::open(root).unwrap();
    assert_eq!(store.save(initial).unwrap(), 1);
    drop(store);

    assert_eq!(
        child_status(root, "before-commit").code(),
        Some(PRECOMMIT_EXIT)
    );
    assert!(child_status(root, "reopen-original").success());

    assert_eq!(
        child_status(root, "after-commit").code(),
        Some(COMMITTED_EXIT)
    );
    assert!(child_status(root, "reopen-paste").success());
}

#[test]
#[ignore = "subprocess helper for paste snapshot recovery"]
fn paste_worker_subprocess() {
    let Some(stage) = std::env::var_os("WIDE_PASTE_RECOVERY_TEST_STAGE") else {
        return;
    };
    let root = PathBuf::from(std::env::var_os("WIDE_PASTE_RECOVERY_TEST_ROOT").unwrap());
    let (initial, pasted) = paste_requests();
    let mut store = Store::open(&root).unwrap();
    match stage.to_str().unwrap() {
        "before-commit" => {
            store
                .save_with_hook(pasted, || process::exit(PRECOMMIT_EXIT))
                .unwrap();
            panic!("precommit exit did not run");
        }
        "after-commit" => {
            assert_eq!(store.save(pasted).unwrap(), 2);
            process::exit(COMMITTED_EXIT);
        }
        "reopen-original" => assert_reopened(&root, &initial),
        "reopen-paste" => {
            assert_reopened(&root, &pasted);
            verify_paste_smoke(&root).unwrap();
        }
        _ => panic!("unexpected paste subprocess stage"),
    }
}
