#[cfg(any(test, feature = "desktop-sample-project"))]
use std::fs;
#[cfg(any(
    test,
    feature = "desktop-restart-trial",
    feature = "desktop-sample-project"
))]
use std::fs::{File, OpenOptions, TryLockError};
#[cfg(any(
    test,
    feature = "desktop-restart-trial",
    feature = "desktop-sample-project"
))]
use std::io::{ErrorKind, Read};
use std::path::Path;
use std::time::{Duration, Instant};

use rusqlite::{
    params, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior,
};
use serde::Serialize;
use serde_json::{json, Value};

use crate::project_session::{self, CHAPTER_ID, CHAPTER_SIX_ID, NOTE_ID};
use crate::store::MAX_PAYLOAD_BYTES;

use super::{benchmark, bulk_undo, message, ms, Action, BenchmarkSize, SaveRequest, Seed};

pub(super) const DB_NAME: &str = "incremental.sqlite";
#[cfg(any(
    test,
    feature = "desktop-restart-trial",
    feature = "desktop-sample-project"
))]
pub(super) const RESTART_LOCK_NAME: &str = "writer.lock";
#[cfg(any(
    test,
    feature = "desktop-restart-trial",
    feature = "desktop-sample-project"
))]
const RESTART_APPLICATION_ID: u32 = 0x5749_5254; // WIRT
#[cfg(any(
    test,
    feature = "desktop-restart-trial",
    feature = "desktop-sample-project"
))]
const RESTART_SCHEMA_VERSION: u32 = 1;
const MAX_ITEMS: usize = 5;
const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub revision: i64,
    pub saved_point: i64,
    pub point: i64,
    pub parent: Option<i64>,
    pub items: Vec<Item>,
    pub read_ms: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub title: String,
    pub parent_id: Option<String>,
    pub position: u32,
    pub kind: String,
    pub body_version: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Body {
    pub version: i64,
    pub text: String,
    pub read_ms: f64,
}

pub(super) struct Changes {
    pub revision: i64,
    pub point: i64,
    pub parent: Option<i64>,
    pub body_writes: usize,
    pub placement_writes: usize,
}

pub(super) struct Store {
    connection: Connection,
    item_count: usize,
    // Rust drops fields in declaration order. Release the lock after closing SQLite.
    #[cfg(any(
        test,
        feature = "desktop-restart-trial",
        feature = "desktop-sample-project"
    ))]
    _restart_lock: Option<WriterLock>,
}

pub(super) fn item_count(seed: Seed) -> usize {
    match seed {
        Seed::Small | Seed::WritingPreview => MAX_ITEMS,
        Seed::Save(_) => benchmark::ITEM_COUNT,
        Seed::Load(profile) | Seed::BulkUndo(profile) => profile.item_count(),
    }
}

impl Store {
    pub(super) fn seed(root: &Path, seed: Seed) -> Result<Self, String> {
        let connection = Connection::open(root.join(DB_NAME)).map_err(message)?;
        Self::seed_connection(connection, seed)
    }

    fn seed_connection(mut connection: Connection, seed: Seed) -> Result<Self, String> {
        connection
            .busy_timeout(Duration::from_secs(2))
            .map_err(message)?;
        connection
            .execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
            .map_err(message)?;
        let tx = connection.transaction().map_err(message)?;
        tx.execute_batch(SCHEMA).map_err(message)?;
        match seed {
            Seed::Small | Seed::WritingPreview => {
                tx.execute_batch(SMALL_SEED_METADATA).map_err(message)?;
                seed_bodies(&tx, seed)?;
                tx.execute_batch(SEED_REFS).map_err(message)?;
            }
            Seed::Save(size) => benchmark::seed(&tx, size, None)?,
            Seed::Load(profile) => benchmark::seed(&tx, BenchmarkSize::Points61, Some(profile))?,
            Seed::BulkUndo(profile) => bulk_undo::seed(&tx, profile)?,
        }
        tx.commit().map_err(message)?;
        Ok(Self {
            connection,
            item_count: item_count(seed),
            #[cfg(any(
                test,
                feature = "desktop-restart-trial",
                feature = "desktop-sample-project"
            ))]
            _restart_lock: None,
        })
    }

    #[cfg(any(
        test,
        feature = "desktop-restart-trial",
        feature = "desktop-sample-project"
    ))]
    pub(super) fn create_restart_fixture(root: &Path, seed: Seed) -> Result<Self, String> {
        let mut entries = root.read_dir().map_err(message)?;
        if entries.next().transpose().map_err(message)?.is_some() {
            return Err("incremental restart fixture needs an empty folder".into());
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(root.join(RESTART_LOCK_NAME))
            .map_err(message)?;
        let lock = lock_restart_writer(lock)?;

        let path = root.join(DB_NAME);
        let database = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(message)?;
        drop(database);
        let connection = open_restart_database(&path)?;
        // Initialize the fixed header fields before switching this database to WAL mode.
        connection
            .pragma_update(None, "application_id", RESTART_APPLICATION_ID)
            .map_err(message)?;
        connection
            .pragma_update(None, "user_version", RESTART_SCHEMA_VERSION)
            .map_err(message)?;
        let mut store = Self::seed_connection(connection, seed)?;
        store._restart_lock = Some(lock);
        Ok(store)
    }

    #[cfg(any(test, feature = "desktop-restart-trial"))]
    pub(super) fn reopen_restart_fixture(root: &Path, seed: Seed) -> Result<Self, String> {
        let lock = open_writer_lock(root)?;
        let path = root.join(DB_NAME);
        check_restart_header(&path)?;
        let store = Self::open_locked_writer(&path, seed, lock)?;
        let (_, point) = head(&store.connection)?;
        parent(&store.connection, point)?;
        Ok(store)
    }

    #[cfg(any(test, feature = "desktop-sample-project"))]
    pub(super) fn open_sample_project(root: &Path) -> Result<Self, String> {
        check_sample_file(&root.join(RESTART_LOCK_NAME), true)?;
        let lock = open_writer_lock(root)?;
        let path = root.join(DB_NAME);
        check_sample_file(&path, true)?;
        let wal = format!("{DB_NAME}-wal");
        let shm = format!("{DB_NAME}-shm");
        let journal = format!("{DB_NAME}-journal");
        let has_wal = check_sample_file(&root.join(&wal), false)?;
        check_sample_file(&root.join(shm), false)?;
        let has_journal = check_sample_file(&root.join(&journal), false)?;
        check_restart_header(&path)?;

        // Even a read-only SQLite connection can create or update WAL sidecars.
        // Validate a private copy while holding the writer lock. SQLite rebuilds its WAL index.
        let snapshot = tempfile::tempdir().map_err(message)?;
        fs::copy(&path, snapshot.path().join(DB_NAME)).map_err(message)?;
        for name in [has_wal.then_some(wal), has_journal.then_some(journal)]
            .into_iter()
            .flatten()
        {
            fs::copy(root.join(&name), snapshot.path().join(&name)).map_err(message)?;
        }
        verify_sample_project(snapshot.path())?;
        let store = Self::open_locked_writer(&path, Seed::WritingPreview, lock)?;
        if store.connection.is_readonly("main").map_err(message)? {
            return Err("sample project database is read-only".into());
        }
        Ok(store)
    }

    #[cfg(any(
        test,
        feature = "desktop-restart-trial",
        feature = "desktop-sample-project"
    ))]
    fn open_locked_writer(path: &Path, seed: Seed, lock: WriterLock) -> Result<Self, String> {
        let connection = open_restart_database(path)?;
        connection
            .busy_timeout(Duration::from_secs(2))
            .map_err(message)?;
        connection
            .pragma_update(None, "foreign_keys", true)
            .map_err(message)?;
        Ok(Self {
            connection,
            item_count: item_count(seed),
            _restart_lock: Some(lock),
        })
    }

    pub(super) fn stage(
        &mut self,
        request: SaveRequest,
    ) -> Result<(Transaction<'_>, Changes), String> {
        validate_action(&request.action)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(message)?;
        let (revision, active) = head(&tx)?;
        if (revision, active) != (request.expected_revision, request.expected_point) {
            return Err("stale incremental session revision or base point".into());
        }
        let revision = next_number(revision)?;
        let changes = match request.action {
            Action::Append {
                chapter,
                note,
                move_to,
            } => stage_append(
                &tx,
                self.item_count,
                revision,
                active,
                chapter,
                note,
                move_to,
            )?,
            Action::Select { point } => {
                if parent(&tx, active)? != Some(point) {
                    return Err("select must target the active point's parent".into());
                }
                Changes {
                    revision,
                    point,
                    parent: parent(&tx, point)?,
                    body_writes: 0,
                    placement_writes: 0,
                }
            }
        };
        tx.execute(
            "UPDATE head SET revision = ?1, point = ?2 WHERE id = 1",
            params![revision, changes.point],
        )
        .map_err(message)?;
        Ok((tx, changes))
    }
}

#[cfg(any(
    test,
    feature = "desktop-restart-trial",
    feature = "desktop-sample-project"
))]
fn open_writer_lock(root: &Path) -> Result<WriterLock, String> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join(RESTART_LOCK_NAME))
        .map_err(|cause| match cause.kind() {
            ErrorKind::NotFound => "missing incremental fixture writer lock".into(),
            _ => message(cause),
        })?;
    lock_restart_writer(lock)
}

#[cfg(any(
    test,
    feature = "desktop-restart-trial",
    feature = "desktop-sample-project"
))]
struct WriterLock(File);

#[cfg(any(
    test,
    feature = "desktop-restart-trial",
    feature = "desktop-sample-project"
))]
impl Drop for WriterLock {
    fn drop(&mut self) {
        // Don't wait for another process to close a descriptor inherited before exec.
        let _ = self.0.unlock();
    }
}

#[cfg(any(
    test,
    feature = "desktop-restart-trial",
    feature = "desktop-sample-project"
))]
fn lock_restart_writer(lock: File) -> Result<WriterLock, String> {
    match lock.try_lock() {
        Ok(()) => Ok(WriterLock(lock)),
        Err(TryLockError::WouldBlock) => Err("project is busy: another writer owns it".into()),
        Err(TryLockError::Error(cause)) => Err(format!("cannot lock incremental fixture: {cause}")),
    }
}

#[cfg(any(
    test,
    feature = "desktop-restart-trial",
    feature = "desktop-sample-project"
))]
fn check_restart_header(path: &Path) -> Result<(), String> {
    // Read the fixed header fields without involving SQLite or touching its WAL sidecars.
    let mut database = File::open(path).map_err(|cause| match cause.kind() {
        ErrorKind::NotFound => "missing incremental fixture database".into(),
        _ => message(cause),
    })?;
    let mut header = [0; 100];
    database
        .read_exact(&mut header)
        .map_err(|cause| format!("cannot read incremental fixture database header: {cause}"))?;
    if &header[..16] != b"SQLite format 3\0"
        || header[68..72] != RESTART_APPLICATION_ID.to_be_bytes()
    {
        return Err("not an incremental restart fixture".into());
    }
    if header[60..64] != RESTART_SCHEMA_VERSION.to_be_bytes() {
        return Err("unsupported incremental fixture schema version".into());
    }
    Ok(())
}

#[cfg(any(
    test,
    feature = "desktop-restart-trial",
    feature = "desktop-sample-project"
))]
fn open_restart_database(path: &Path) -> Result<Connection, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Connection::open_with_flags(path, flags).map_err(message)
}

#[cfg(any(test, feature = "desktop-sample-project"))]
fn check_sample_file(path: &Path, required: bool) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => Ok(true),
        Ok(_) => Err(format!(
            "sample project entry must be a regular file: {}",
            path.display()
        )),
        Err(cause) if !required && cause.kind() == ErrorKind::NotFound => Ok(false),
        Err(cause) => Err(format!(
            "cannot inspect sample project file {}: {cause}",
            path.display()
        )),
    }
}

#[cfg(any(test, feature = "desktop-sample-project"))]
fn verify_sample_project(root: &Path) -> Result<(), String> {
    let mut connection = reader(root)?;
    let tx = connection.transaction().map_err(message)?;
    // SQLite can see a newer page-one image in the WAL than in the fixed file header.
    let application_id: u32 = tx
        .pragma_query_value(None, "application_id", |row| row.get(0))
        .map_err(message)?;
    if application_id != RESTART_APPLICATION_ID {
        return Err("not an incremental restart fixture".into());
    }
    let version: u32 = tx
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(message)?;
    if version != RESTART_SCHEMA_VERSION {
        return Err("unsupported incremental fixture schema version".into());
    }

    let (revision, point) = head(&tx)?;
    if !(1..=MAX_SAFE_INTEGER).contains(&revision) || !(1..=revision).contains(&point) {
        return Err("invalid sample project head".into());
    }
    if let Some(previous) = parent(&tx, point)? {
        if !(1..point).contains(&previous) {
            return Err("invalid sample project parent point".into());
        }
        parent(&tx, previous)?;
    }
    let items = catalog_items(&tx, point, MAX_ITEMS)?;
    let expected = [
        ("book-a", "book"),
        ("book-b", "book"),
        (CHAPTER_ID, "chapter"),
        (CHAPTER_SIX_ID, "chapter"),
        (NOTE_ID, "note"),
    ];
    for (id, kind) in expected {
        let found = items.iter().any(|item| {
            item.id == id && item.kind == kind && (item.body_version.is_some() == (kind != "book"))
        });
        if !found {
            return Err(format!(
                "missing or invalid sample project catalog item: {id}"
            ));
        }
    }
    let (_, chapter) = body_at(&tx, point, CHAPTER_ID)?;
    validate_chapter(&chapter)?;
    tx.commit().map_err(message)
}

fn next_number(value: i64) -> Result<i64, String> {
    if value >= MAX_SAFE_INTEGER {
        return Err("incremental session number limit reached".into());
    }
    Ok(value + 1)
}

fn validate_action(action: &Action) -> Result<(), String> {
    let Action::Append {
        chapter,
        note,
        move_to,
    } = action
    else {
        return Ok(());
    };
    if chapter.is_none() && note.is_none() && move_to.is_none() {
        return Err("append requires at least one change".into());
    }
    for text in [chapter, note].into_iter().flatten() {
        if text.len() > MAX_PAYLOAD_BYTES {
            return Err("incremental session body exceeds fixture byte limit".into());
        }
    }
    if let Some(chapter) = chapter {
        validate_chapter(chapter)?;
    }
    if let Some(destination) = move_to {
        if !matches!(destination.as_str(), "book-a" | "book-b") {
            return Err("move destination must be a fixture book".into());
        }
    }
    Ok(())
}

fn validate_chapter(chapter: &str) -> Result<(), String> {
    let blocks: Vec<Value> = serde_json::from_str(chapter)
        .map_err(|cause| format!("invalid authored chapter JSON: {cause}"))?;
    if blocks.is_empty() || blocks.iter().any(|block| {
        !matches!(block["type"].as_str(), Some(kind) if !matches!(kind, "doc" | "page" | "text"))
    }) {
        return Err("expected authored chapter blocks without page wrappers".into());
    }
    Ok(())
}

pub(super) fn head(connection: &Connection) -> Result<(i64, i64), String> {
    connection
        .query_row("SELECT revision, point FROM head WHERE id = 1", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .map_err(message)
}

pub(super) fn parent(connection: &Connection, point: i64) -> Result<Option<i64>, String> {
    connection
        .query_row("SELECT parent FROM points WHERE id = ?1", [point], |row| {
            row.get(0)
        })
        .optional()
        .map_err(message)?
        .ok_or_else(|| format!("no incremental history point {point}"))
}

fn stage_append(
    tx: &Transaction<'_>,
    item_count: usize,
    revision: i64,
    active: i64,
    chapter: Option<String>,
    note: Option<String>,
    move_to: Option<String>,
) -> Result<Changes, String> {
    let latest = tx
        .query_row("SELECT MAX(id) FROM points", [], |row| row.get(0))
        .map_err(message)?;
    let point = next_number(latest)?;
    tx.execute(
        "INSERT INTO points (id, parent) VALUES (?1, ?2)",
        params![point, active],
    )
    .map_err(message)?;

    let mut body_writes = 0;
    for (id, text) in [(CHAPTER_ID, &chapter), (NOTE_ID, &note)] {
        if let Some(text) = text {
            body_writes += insert_body(tx, id, point, text)?;
        }
    }
    if let Some(destination) = &move_to {
        insert_placement(tx, CHAPTER_SIX_ID, active, point, destination)?;
    }
    let copied = tx.execute(
        "INSERT INTO point_items (point, item_id, placement_version, body_version)
         SELECT ?1, item_id,
                CASE WHEN item_id = ?2 AND ?3 THEN ?1 ELSE placement_version END,
                CASE WHEN (item_id = ?4 AND ?5) OR (item_id = ?6 AND ?7) THEN ?1 ELSE body_version END
         FROM point_items WHERE point = ?8",
        params![point, CHAPTER_SIX_ID, move_to.is_some(), CHAPTER_ID, chapter.is_some(), NOTE_ID, note.is_some(), active],
    ).map_err(message)?;
    if copied != item_count {
        return Err("unexpected incremental base item count".into());
    }
    Ok(Changes {
        revision,
        point,
        parent: Some(active),
        body_writes,
        placement_writes: usize::from(move_to.is_some()),
    })
}

pub(super) fn insert_body(
    tx: &Transaction<'_>,
    id: &str,
    version: i64,
    text: &str,
) -> Result<usize, String> {
    tx.execute(
        "INSERT INTO bodies (item_id, version, text) VALUES (?1, ?2, ?3)",
        params![id, version, text],
    )
    .map_err(message)
}

pub(super) fn insert_placement(
    tx: &Transaction<'_>,
    id: &str,
    active: i64,
    version: i64,
    destination: &str,
) -> Result<(), String> {
    let previous: String = tx
        .query_row(
            "SELECT p.parent_id FROM point_items r JOIN placements p
         ON p.item_id = r.item_id AND p.version = r.placement_version
         WHERE r.point = ?1 AND r.item_id = ?2",
            params![active, id],
            |row| row.get(0),
        )
        .map_err(message)?;
    if previous == destination {
        return Err("move must change the chapter parent".into());
    }
    tx.execute(
        "INSERT INTO placements (item_id, version, parent_id, position)
         SELECT ?1, ?2, ?3, COALESCE(MAX(p.position) + 1, 0)
         FROM point_items r JOIN placements p
         ON p.item_id = r.item_id AND p.version = r.placement_version
         WHERE r.point = ?4 AND p.parent_id = ?3",
        params![id, version, destination, active],
    )
    .map_err(message)?;
    Ok(())
}

pub(super) fn reader(root: &Path) -> Result<Connection, String> {
    let connection =
        Connection::open_with_flags(root.join(DB_NAME), OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(message)?;
    connection
        .busy_timeout(Duration::from_secs(2))
        .map_err(message)?;
    Ok(connection)
}

pub(super) fn read_catalog(
    root: &Path,
    point: Option<i64>,
    item_count: usize,
) -> Result<Catalog, String> {
    let started = Instant::now();
    let mut connection = reader(root)?;
    // Pin the head and selected refs to the same committed snapshot.
    let tx = connection.transaction().map_err(message)?;
    let (revision, saved_point) = head(&tx)?;
    let point = point.unwrap_or(saved_point);
    let parent = parent(&tx, point)?;
    let items = catalog_items(&tx, point, item_count)?;
    tx.commit().map_err(message)?;
    Ok(Catalog {
        revision,
        saved_point,
        point,
        parent,
        items,
        read_ms: ms(started.elapsed()),
    })
}

pub(super) fn catalog_items(
    tx: &Transaction<'_>,
    point: i64,
    item_count: usize,
) -> Result<Vec<Item>, String> {
    let mut statement = tx
        .prepare(
            "SELECT i.id, i.title, p.parent_id, p.position, i.kind, r.body_version
         FROM point_items r
         JOIN items i ON i.id = r.item_id
         JOIN placements p ON p.item_id = r.item_id AND p.version = r.placement_version
         WHERE r.point = ?1 ORDER BY p.parent_id, p.position, i.id LIMIT ?2",
        )
        .map_err(message)?;
    let rows = statement
        .query_map(params![point, item_count as i64 + 1], |row| {
            Ok(Item {
                id: row.get(0)?,
                title: row.get(1)?,
                parent_id: row.get(2)?,
                position: row.get(3)?,
                kind: row.get(4)?,
                body_version: row.get(5)?,
            })
        })
        .map_err(message)?;
    let items = rows
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(message)?;
    if items.len() != item_count {
        return Err("unexpected incremental catalog item count".into());
    }
    Ok(items)
}

#[cfg(feature = "desktop-restart-trial")]
pub(super) fn verify_desktop_restart_refs(tx: &Transaction<'_>) -> Result<(), String> {
    let mut statement = tx
        .prepare(
            "SELECT item_id, placement_version, body_version
             FROM point_items WHERE point = ?1 ORDER BY item_id LIMIT ?2",
        )
        .map_err(message)?;
    for point in [2, 3] {
        let expected = [
            ("book-a", 1, None),
            ("book-b", 1, None),
            (CHAPTER_ID, 1, Some(point)),
            (CHAPTER_SIX_ID, 1, Some(1)),
            (NOTE_ID, 1, Some(2)),
        ];
        let rows = statement
            .query_map(params![point, MAX_ITEMS as i64 + 1], |row| {
                Ok((row.get::<_, String>(0)?, row.get(1)?, row.get(2)?))
            })
            .map_err(message)?;
        let refs = rows
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(message)?;
        let refs = refs
            .iter()
            .map(|(id, placement, body)| (id.as_str(), *placement, *body));
        if !refs.eq(expected) {
            return Err(format!(
                "unexpected desktop restart item references at point {point}"
            ));
        }
    }
    Ok(())
}

pub(super) fn read_body(root: &Path, point: i64, item_id: &str) -> Result<Body, String> {
    let started = Instant::now();
    let connection = reader(root)?;
    let (version, text) = body_at(&connection, point, item_id)?;
    Ok(Body {
        version,
        text,
        read_ms: ms(started.elapsed()),
    })
}

pub(super) fn body_at(
    connection: &Connection,
    point: i64,
    item_id: &str,
) -> Result<(i64, String), String> {
    connection
        .query_row(
            "SELECT b.version, b.text FROM point_items r JOIN bodies b
         ON b.item_id = r.item_id AND b.version = r.body_version
         WHERE r.point = ?1 AND r.item_id = ?2 AND length(CAST(b.text AS BLOB)) <= ?3",
            params![point, item_id, MAX_PAYLOAD_BYTES as i64],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(message)?
        .ok_or_else(|| "missing or oversized body at requested point".into())
}

pub(super) const OLDER_DRAFT: &str = "An earlier draft ends here, after the explicit page break.";

pub(super) fn linked_chapter_blocks() -> Result<Value, String> {
    let seed = project_session::seed();
    let chapter = &seed.payloads[0].bytes;
    let mut blocks: Value = serde_json::from_slice(chapter).map_err(message)?;
    blocks[0]["content"].as_array_mut().expect("seed paragraph has inline content").push(json!({
        "type":"text", "text":" Research note", "marks":[{"type":"link", "attrs":{"href":"#research-1"}}]
    }));
    Ok(blocks)
}

pub(super) fn writing_preview_blocks() -> Result<Value, String> {
    let mut sample: Value = serde_json::from_str(include_str!(
        "../../../../../e2e/fixtures/word-processing/authored-preview-chapter.json"
    ))
    .map_err(message)?;
    sample
        .get_mut("content")
        .filter(|blocks| blocks.is_array())
        .map(Value::take)
        .ok_or_else(|| "writing preview sample is missing its authored block array".into())
}

fn seed_bodies(tx: &Transaction<'_>, seed: Seed) -> Result<(), String> {
    let mut blocks = linked_chapter_blocks()?;
    let active = if matches!(seed, Seed::WritingPreview) {
        writing_preview_blocks()?.to_string()
    } else {
        blocks.to_string()
    };
    insert_body(tx, CHAPTER_ID, 2, &active)?;
    blocks[2]["content"][0]["text"] = json!(OLDER_DRAFT);
    insert_body(tx, CHAPTER_ID, 1, &blocks.to_string())?;
    blocks[0]["content"] = json!([{"type":"text", "text":"Chapter Six begins on the far shore.", "marks":[{"type":"bold"}]}]);
    blocks[2]["content"][0]["text"] = json!("The ferry returns after the explicit page break.");
    insert_body(tx, CHAPTER_SIX_ID, 1, &blocks.to_string())?;
    insert_body(tx, NOTE_ID, 1, "Check the earlier ferry schedule.")?;
    insert_body(tx, NOTE_ID, 2, "Check the ferry schedule for Chapter Five.")?;
    Ok(())
}

const SCHEMA: &str = "
CREATE TABLE points (id INTEGER PRIMARY KEY, parent INTEGER REFERENCES points(id));
CREATE TABLE head (
    id INTEGER PRIMARY KEY CHECK (id = 1), revision INTEGER NOT NULL,
    point INTEGER NOT NULL REFERENCES points(id)
);
CREATE TABLE items (
    id TEXT PRIMARY KEY, title TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('book', 'chapter', 'note'))
) WITHOUT ROWID;
CREATE TABLE placements (
    item_id TEXT NOT NULL REFERENCES items(id), version INTEGER NOT NULL REFERENCES points(id),
    parent_id TEXT REFERENCES items(id), position INTEGER NOT NULL,
    PRIMARY KEY (item_id, version)
) WITHOUT ROWID;
CREATE TABLE bodies (
    item_id TEXT NOT NULL REFERENCES items(id), version INTEGER NOT NULL REFERENCES points(id),
    text TEXT NOT NULL, PRIMARY KEY (item_id, version)
) WITHOUT ROWID;
CREATE TABLE point_items (
    point INTEGER NOT NULL REFERENCES points(id), item_id TEXT NOT NULL REFERENCES items(id),
    placement_version INTEGER NOT NULL, body_version INTEGER,
    PRIMARY KEY (point, item_id),
    FOREIGN KEY (item_id, placement_version) REFERENCES placements(item_id, version),
    FOREIGN KEY (item_id, body_version) REFERENCES bodies(item_id, version)
) WITHOUT ROWID;
";

const SMALL_SEED_METADATA: &str = "
INSERT INTO points VALUES (1, NULL), (2, 1);
INSERT INTO items VALUES
    ('book-a', 'Book One', 'book'), ('book-b', 'Book Two', 'book'),
    ('chapter', 'Chapter Five', 'chapter'), ('chapter-6', 'Chapter Six', 'chapter'),
    ('research-1', 'Research note', 'note');
INSERT INTO placements VALUES
    ('book-a', 1, NULL, 0), ('book-b', 1, NULL, 1),
    ('chapter', 1, 'book-a', 0), ('chapter-6', 1, 'book-a', 1),
    ('research-1', 1, NULL, 2);
";

const SEED_REFS: &str = "
INSERT INTO point_items VALUES
    (1, 'book-a', 1, NULL), (1, 'book-b', 1, NULL), (1, 'chapter', 1, 1),
    (1, 'chapter-6', 1, 1), (1, 'research-1', 1, 1),
    (2, 'book-a', 1, NULL), (2, 'book-b', 1, NULL), (2, 'chapter', 1, 2),
    (2, 'chapter-6', 1, 1), (2, 'research-1', 1, 2);
INSERT INTO head VALUES (1, 2, 2);
";
