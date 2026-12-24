#![cfg(feature = "desktop-restart-trial")]

use std::fs;
use std::path::Path;
use std::process::{Child, Command};
use std::thread;
use std::time::{Duration, Instant};

use rusqlite::{params, Connection, OpenFlags};
use serde_json::Value;

const FIXTURE: &str = env!("CARGO_BIN_EXE_save-reopen-fixture");
const ROOT_ENV: &str = "WIDE_INCREMENTAL_DESKTOP_RESTART_ROOT";
const CREATE: &str = "--incremental-desktop-restart-create";
const REOPEN: &str = "--incremental-desktop-restart-reopen";
// Leave time for the fixture's 25-second watchdog to report a failure and exit.
const PROCESS_DEADLINE: Duration = Duration::from_secs(35);
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const CHAPTER_SAMPLE: &str =
    include_str!("../../../../e2e/fixtures/word-processing/authored-preview-chapter.json");

#[test]
#[ignore = "requires a real desktop session and built fixture frontend assets"]
fn incremental_desktop_restart() {
    let folder = tempfile::tempdir().expect("create desktop restart temp directory");
    let root = folder.path().join("project");
    fs::create_dir(&root).expect("create empty desktop restart project directory");

    let sample: Value = serde_json::from_str(CHAPTER_SAMPLE).expect("parse authored sample");
    let seed = &sample["content"];
    assert_eq!(seed[0]["content"][0]["text"], "Harbor approach");
    let seed_text = seed.to_string();
    let mut edited = seed.clone();
    edited[0]["content"][0]["text"] = Value::from("AHarbor approach");
    // The marker codec retains this default attribute on the nested paragraph after editing.
    edited[1]["content"][0]["attrs"]["peer"] = Value::Bool(false);

    FixtureChild::spawn(&root, CREATE).assert_success();
    let before = assert_saved_edit(&root, CREATE, &seed_text, &edited);

    FixtureChild::spawn(&root, REOPEN).assert_success();
    let after = assert_saved_edit(&root, REOPEN, &seed_text, &edited);
    assert_eq!(after, before, "reopen changed the stored edit bytes");
}

fn assert_saved_edit(root: &Path, phase: &str, seed_text: &str, edited: &Value) -> String {
    let path = root.join("incremental.sqlite");
    let mut connection = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|error| panic!("{phase}: open existing {path:?} read-only: {error}"));
    let tx = connection.transaction().expect("begin read snapshot");
    let head: (i64, i64, Option<i64>) = tx
        .query_row(
            "SELECT h.revision, h.point, p.parent
             FROM head h JOIN points p ON p.id = h.point WHERE h.id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap_or_else(|error| panic!("{phase}: read saved head: {error}"));
    assert_eq!(head, (3, 3, Some(2)), "{phase}: unexpected saved head");

    let (version, seed) = chapter_at(&tx, phase, 2);
    assert_eq!(version, 2, "{phase}: unexpected seed body version");
    assert_eq!(seed, seed_text, "{phase}: stored seed bytes differ");

    let (version, text) = chapter_at(&tx, phase, head.1);
    assert_eq!(version, 3, "{phase}: unexpected saved body version");
    let blocks: Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("{phase}: parse saved chapter: {error}"));
    assert_eq!(
        &blocks, edited,
        "{phase}: unexpected saved authored chapter"
    );
    text
}

fn chapter_at(connection: &Connection, phase: &str, point: i64) -> (i64, String) {
    connection
        .query_row(
            "SELECT b.version, b.text
             FROM point_items r JOIN bodies b ON b.item_id = r.item_id AND b.version = r.body_version
             WHERE r.point = ?1 AND r.item_id = ?2",
            params![point, "chapter"],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap_or_else(|error| panic!("{phase}: read Chapter Five at point {point}: {error}"))
}

struct FixtureChild {
    process: Child,
    phase: &'static str,
}

impl FixtureChild {
    fn spawn(root: &Path, phase: &'static str) -> Self {
        let process = Command::new(FIXTURE)
            .arg(phase)
            .env(ROOT_ENV, root)
            .spawn()
            .unwrap_or_else(|error| panic!("{phase}: launch desktop fixture: {error}"));
        Self { process, phase }
    }

    fn assert_success(mut self) {
        let phase = self.phase;
        let deadline = Instant::now() + PROCESS_DEADLINE;
        loop {
            let status = self
                .process
                .try_wait()
                .unwrap_or_else(|error| panic!("{phase}: poll desktop fixture: {error}"));
            if let Some(status) = status {
                assert!(
                    status.success(),
                    "{phase}: desktop fixture failed: {status}"
                );
                return;
            }
            assert!(
                Instant::now() < deadline,
                "{phase}: desktop fixture exceeded {PROCESS_DEADLINE:?} parent timeout"
            );
            thread::sleep(POLL_INTERVAL);
        }
    }
}

impl Drop for FixtureChild {
    fn drop(&mut self) {
        if !matches!(self.process.try_wait(), Ok(Some(_))) {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }
}
