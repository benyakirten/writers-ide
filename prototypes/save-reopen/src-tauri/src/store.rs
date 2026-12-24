use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::Read;
use std::path::Path;

use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use serde::{Deserialize, Serialize};

const DB_FILE: &str = "project.sqlite3";
const LOCK_FILE: &str = "writer.lock";
const APPLICATION_ID: u32 = 0x57535246; // WSRF
const SCHEMA_VERSION: u32 = 2;
const MAX_ITEMS: usize = 2_048;
const MAX_REFERENCES: usize = 8_192;
const MAX_IDENTIFIER_BYTES: usize = 128;
const MAX_TITLE_BYTES: usize = 1_024;
pub(crate) const MAX_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;
const MAX_SESSION_CATALOG_BYTES: i64 = 4 * 1024;
const MAX_HISTORY_BYTES: usize = 256 * 1024;
const MAX_TOTAL_PAYLOAD_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub revision: u64,
    pub items: Vec<Item>,
    pub references: Vec<Reference>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub parent_id: Option<String>,
    pub position: u32,
    pub title: String,
    pub format: Option<String>,
    pub format_version: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    pub source_id: String,
    pub target_id: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payload {
    pub id: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveRequest {
    pub expected_revision: u64,
    pub catalog: Catalog,
    pub payloads: Vec<Payload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSnapshot {
    pub catalog: Catalog,
    pub payloads: Vec<Payload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<String>,
}

pub struct Store {
    // Rust drops fields in declaration order: close SQLite before releasing the lock.
    connection: Connection,
    _lock: File,
}

impl Store {
    pub fn open(root: &Path) -> Result<Self, String> {
        let database_path = root.join(DB_FILE);
        let lock_path = root.join(LOCK_FILE);
        if database_path.try_exists().map_err(error)? && !lock_path.try_exists().map_err(error)? {
            check_schema(&database_path)?;
        }

        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path)
            .map_err(error)?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err("project is busy: another writer owns it".into());
            }
            Err(TryLockError::Error(cause)) => return Err(format!("cannot lock project: {cause}")),
        }

        let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let initialize = !database_path.try_exists().map_err(error)?;
        if initialize {
            flags |= OpenFlags::SQLITE_OPEN_CREATE;
        } else {
            check_schema(&database_path)?;
        }
        let mut connection = Connection::open_with_flags(database_path, flags).map_err(error)?;
        if initialize {
            initialize_schema(&mut connection)?;
        }
        // Keep readers on the previous revision while the bounded write is staged.
        connection
            .pragma_update(None, "cache_spill", false)
            .map_err(error)?;
        load_catalog(&connection)?;
        Ok(Self {
            connection,
            _lock: lock,
        })
    }

    pub fn save(&mut self, request: SaveRequest) -> Result<u64, String> {
        self.save_with_hook(request, || Ok(()))
    }

    /// Runs the hook after staging the snapshot and before committing. An error rolls back the save.
    pub fn save_with_hook(
        &mut self,
        request: SaveRequest,
        before_commit: impl FnOnce() -> Result<(), String>,
    ) -> Result<u64, String> {
        let items = validate_catalog(&request.catalog)?;
        let changed = validate_payloads(&request.payloads, &items)?;
        let history = request.history.as_deref().map(str::as_bytes);
        if history.is_some_and(|bytes| bytes.len() > MAX_HISTORY_BYTES) {
            return Err("project session history exceeds fixture byte limit".into());
        }
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let previous = load_catalog(&transaction)?;
        if previous.revision != request.expected_revision {
            return Err(format!(
                "stale save base: expected revision {}, found {}",
                request.expected_revision, previous.revision
            ));
        }
        if request.catalog.revision <= previous.revision {
            return Err("saved revision must advance".into());
        }
        let previous_items: HashMap<_, _> = previous
            .items
            .iter()
            .map(|item| (item.id.as_str(), item))
            .collect();
        for item in &request.catalog.items {
            if item.format.is_none() || changed.contains(item.id.as_str()) {
                continue;
            }
            let matches_previous = previous_items
                .get(item.id.as_str())
                .is_some_and(|previous| {
                    previous.format == item.format && previous.format_version == item.format_version
                });
            if !matches_previous {
                return Err(format!(
                    "missing payload for new or changed format on {}",
                    item.id
                ));
            }
        }

        {
            let mut delete = transaction
                .prepare("DELETE FROM payloads WHERE id = ?1")
                .map_err(error)?;
            for item in &previous.items {
                if item.format.is_some()
                    && items
                        .get(item.id.as_str())
                        .is_none_or(|next| next.format.is_none())
                {
                    delete.execute([&item.id]).map_err(error)?;
                }
            }
            let mut upsert = transaction
                .prepare(
                    "INSERT INTO payloads (id, bytes) VALUES (?1, ?2)
                 ON CONFLICT (id) DO UPDATE SET bytes = excluded.bytes",
                )
                .map_err(error)?;
            for payload in &request.payloads {
                upsert
                    .execute(params![payload.id, payload.bytes])
                    .map_err(error)?;
            }
        }
        let total: i64 = transaction
            .query_row(
                "SELECT coalesce(sum(length(bytes)), 0) FROM payloads",
                [],
                |row| row.get(0),
            )
            .map_err(error)?;
        if total > MAX_TOTAL_PAYLOAD_BYTES as i64 {
            return Err("stored payloads exceed fixture byte limit".into());
        }
        let catalog = serde_json::to_vec(&request.catalog).map_err(error)?;
        transaction
            .execute(
                "UPDATE catalog SET snapshot = ?1 WHERE singleton = 1",
                [catalog],
            )
            .map_err(error)?;
        let updated = transaction
            .execute(
                "UPDATE project_history SET bytes = ?1
                                 WHERE singleton = 1 AND (?1 IS NOT NULL OR bytes IS NULL)",
                [history],
            )
            .map_err(error)?;
        if updated != 1 {
            return Err(
                "project session history row is missing or the save omitted existing history"
                    .into(),
            );
        }
        before_commit()?;
        transaction.commit().map_err(error)?;
        Ok(request.catalog.revision)
    }
}

pub fn read_catalog(root: &Path) -> Result<Catalog, String> {
    let connection = open_reader(root)?;
    load_catalog(&connection)
}

pub fn read_payload(root: &Path, id: &str) -> Result<Payload, String> {
    let connection = open_reader(root)?;
    let bytes = connection
        .query_row("SELECT bytes FROM payloads WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .map_err(|cause| match cause {
            rusqlite::Error::QueryReturnedNoRows => format!("payload not found for {id}"),
            cause => error(cause),
        })?;
    Ok(Payload {
        id: id.into(),
        bytes,
    })
}

pub fn read_project_snapshot(root: &Path) -> Result<ProjectSnapshot, String> {
    let mut connection = open_reader(root)?;
    read_project_transaction(&mut connection, || {})
}

fn read_project_transaction(
    connection: &mut Connection,
    after_catalog: impl FnOnce(),
) -> Result<ProjectSnapshot, String> {
    use crate::project_session::{self, CHAPTER_ID, CHAPTER_SIX_ID, NOTE_ID};

    let transaction = connection.transaction().map_err(error)?;
    let catalog_bytes: Option<Vec<u8>> = transaction
        .query_row(
            "SELECT CASE WHEN typeof(snapshot) = 'blob' AND length(snapshot) <= ?1 THEN snapshot END
             FROM catalog WHERE singleton = 1",
            [MAX_SESSION_CATALOG_BYTES],
            |row| row.get(0),
        )
        .map_err(error)?;
    let catalog_bytes = catalog_bytes.ok_or("project session catalog is not a bounded blob")?;
    let catalog = serde_json::from_slice(&catalog_bytes).map_err(error)?;
    let has_note = project_session::validate_catalog(&catalog)?;
    after_catalog();

    let payloads = {
        // Bound both the number of rows and the bytes returned to Rust, even for a malformed store.
        let mut statement = transaction
            .prepare(
                "SELECT CASE id WHEN ?1 THEN ?1 WHEN ?2 THEN ?2 WHEN ?3 THEN ?3 END,
                        CASE WHEN id IN (?1, ?2, ?3) AND typeof(bytes) = 'blob'
                                  AND length(bytes) <= ?4 THEN bytes END
                 FROM payloads ORDER BY id LIMIT 4",
            )
            .map_err(error)?;
        let mut rows = statement
            .query(params![
                CHAPTER_ID,
                CHAPTER_SIX_ID,
                NOTE_ID,
                MAX_PAYLOAD_BYTES as i64
            ])
            .map_err(error)?;
        let mut payloads = Vec::with_capacity(2 + usize::from(has_note));
        while let Some(row) = rows.next().map_err(error)? {
            let id: Option<String> = row.get(0).map_err(error)?;
            let id = id.ok_or("unexpected project session payload ID")?;
            let bytes: Option<Vec<u8>> = row.get(1).map_err(error)?;
            let bytes = bytes.ok_or("project session payload is not a bounded blob")?;
            payloads.push(Payload { id, bytes });
        }
        payloads
    };
    let history = load_history(&transaction)?;
    transaction.commit().map_err(error)?;
    project_session::validate_payloads(&payloads, has_note)?;
    Ok(ProjectSnapshot {
        catalog,
        payloads,
        history,
    })
}

fn load_history(connection: &Connection) -> Result<Option<String>, String> {
    let (absent, bytes): (bool, Option<Vec<u8>>) = connection
        .query_row(
            "SELECT bytes IS NULL,
                    CASE WHEN typeof(bytes) = 'blob' AND length(bytes) <= ?1 THEN bytes END
             FROM project_history WHERE singleton = 1",
            [MAX_HISTORY_BYTES as i64],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(error)?;
    if absent {
        return Ok(None);
    }
    let bytes = bytes.ok_or("project session history is not a bounded blob")?;
    let history = String::from_utf8(bytes).map_err(|_| "project session history is not UTF-8")?;
    Ok(Some(history))
}

fn open_reader(root: &Path) -> Result<Connection, String> {
    let path = root.join(DB_FILE);
    check_schema(&path)?;
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Connection::open_with_flags(path, flags).map_err(error)
}

fn check_schema(path: &Path) -> Result<(), String> {
    // The fixture uses rollback journaling and never changes these header fields after creation.
    // Inspect them before opening SQLite, which can otherwise touch journal files during open.
    let mut file = File::open(path).map_err(error)?;
    let mut header = [0; 100];
    file.read_exact(&mut header)
        .map_err(|cause| format!("cannot read fixture schema header: {cause}"))?;
    if &header[..16] != b"SQLite format 3\0" || header[18..20] != [1, 1] {
        return Err("unsupported fixture database format".into());
    }
    // SQLite stores user_version and application_id as big-endian 32-bit header values.
    if header[60..64] != SCHEMA_VERSION.to_be_bytes()
        || header[68..72] != APPLICATION_ID.to_be_bytes()
    {
        return Err("unsupported fixture schema".into());
    }
    Ok(())
}

fn initialize_schema(connection: &mut Connection) -> Result<(), String> {
    let transaction = connection.transaction().map_err(error)?;
    transaction
        .pragma_update(None, "application_id", APPLICATION_ID)
        .map_err(error)?;
    transaction
        .pragma_update(None, "user_version", SCHEMA_VERSION)
        .map_err(error)?;
    transaction
        .execute_batch(
            "CREATE TABLE catalog (
             singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
             snapshot BLOB NOT NULL
         );
         CREATE TABLE payloads (id TEXT PRIMARY KEY NOT NULL, bytes BLOB NOT NULL);
         CREATE TABLE project_history (
             singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
             bytes BLOB
         );
         INSERT INTO project_history (singleton, bytes) VALUES (1, NULL);",
        )
        .map_err(error)?;
    let empty = Catalog {
        revision: 0,
        items: Vec::new(),
        references: Vec::new(),
    };
    let snapshot = serde_json::to_vec(&empty).map_err(error)?;
    transaction
        .execute(
            "INSERT INTO catalog (singleton, snapshot) VALUES (1, ?1)",
            [snapshot],
        )
        .map_err(error)?;
    transaction.commit().map_err(error)
}

fn load_catalog(connection: &Connection) -> Result<Catalog, String> {
    let snapshot: Vec<u8> = connection
        .query_row(
            "SELECT snapshot FROM catalog WHERE singleton = 1",
            [],
            |row| row.get(0),
        )
        .map_err(error)?;
    serde_json::from_slice(&snapshot).map_err(error)
}

fn validate_catalog(catalog: &Catalog) -> Result<HashMap<&str, &Item>, String> {
    if catalog.items.len() > MAX_ITEMS || catalog.references.len() > MAX_REFERENCES {
        return Err("catalog exceeds fixture entry limit".into());
    }
    let mut items = HashMap::with_capacity(catalog.items.len());
    let mut sibling_positions = HashSet::with_capacity(catalog.items.len());
    for item in &catalog.items {
        if !valid_identifier(&item.id) || item.title.len() > MAX_TITLE_BYTES {
            return Err("invalid item ID or title length".into());
        }
        match (&item.format, item.format_version) {
            (None, None) => {}
            (Some(format), Some(_)) if valid_identifier(format) => {}
            _ => return Err(format!("inconsistent payload metadata for {}", item.id)),
        }
        let previous_item = items.insert(item.id.as_str(), item);
        if previous_item.is_some() {
            return Err(format!("duplicate item ID: {}", item.id));
        }
        let new_position = sibling_positions.insert((item.parent_id.as_deref(), item.position));
        if !new_position {
            return Err("duplicate sibling position".into());
        }
    }
    validate_parents(&items, &catalog.items)?;
    let mut references = HashSet::with_capacity(catalog.references.len());
    for reference in &catalog.references {
        let source = reference.source_id.as_str();
        let target = reference.target_id.as_str();
        if !items.contains_key(source) || !items.contains_key(target) {
            return Err("reference names an unknown item".into());
        }
        let new_reference = references.insert((source, target));
        if !new_reference {
            return Err("duplicate reference".into());
        }
    }
    Ok(items)
}

fn validate_parents<'a>(
    items: &HashMap<&'a str, &'a Item>,
    ordered: &'a [Item],
) -> Result<(), String> {
    let mut visited = HashMap::with_capacity(items.len());
    for (index, item) in ordered.iter().enumerate() {
        let mut current = item;
        loop {
            let earlier_visit = visited.insert(current.id.as_str(), index);
            if let Some(earlier_visit) = earlier_visit {
                if earlier_visit == index {
                    return Err("cycle in item parents".into());
                }
                break;
            }
            let Some(parent) = current.parent_id.as_deref() else {
                break;
            };
            current = items
                .get(parent)
                .ok_or_else(|| format!("unknown parent for {}", current.id))?;
        }
    }
    Ok(())
}

fn validate_payloads<'a>(
    payloads: &'a [Payload],
    items: &HashMap<&str, &Item>,
) -> Result<HashSet<&'a str>, String> {
    if payloads.len() > items.len() {
        return Err("too many changed payloads for catalog".into());
    }
    let mut total = 0;
    let mut changed = HashSet::with_capacity(payloads.len());
    for payload in payloads {
        if !items
            .get(payload.id.as_str())
            .is_some_and(|item| item.format.is_some())
        {
            return Err(format!(
                "payload has no matching formatted item: {}",
                payload.id
            ));
        }
        let new_payload = changed.insert(payload.id.as_str());
        if !new_payload {
            return Err(format!("duplicate payload for {}", payload.id));
        }
        if payload.bytes.len() > MAX_PAYLOAD_BYTES {
            return Err("payload exceeds fixture byte limit".into());
        }
        total += payload.bytes.len();
        if total > MAX_TOTAL_PAYLOAD_BYTES {
            return Err("changed payloads exceed fixture byte limit".into());
        }
    }
    Ok(changed)
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_IDENTIFIER_BYTES
}

fn error(cause: impl std::fmt::Display) -> String {
    cause.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_session::{seed, with_note, CHAPTER_SIX_ID};

    #[test]
    fn project_read_spans_writer_rollback_and_commit_without_mixing_snapshot_parts() {
        let root = tempfile::tempdir().unwrap();
        let mut writer = Store::open(root.path()).unwrap();
        // WAL is only for this test: rollback journaling would block the writer's commit.
        let journal: String = writer
            .connection
            .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
            .unwrap();
        assert_eq!(journal, "wal");
        let mut initial = seed();
        initial.history = Some(r#"{"version":1,"active":0}"#.into());
        writer.save(initial.clone()).unwrap();
        let mut next = with_note();
        let chapter_six = next
            .payloads
            .iter_mut()
            .find(|payload| payload.id == CHAPTER_SIX_ID)
            .unwrap();
        chapter_six.bytes = "Chapter Six begins at the café.".as_bytes().to_vec();
        next.history = Some(r#"{"version":1,"active":1}"#.into());
        let reader = || {
            Connection::open_with_flags(root.path().join(DB_FILE), OpenFlags::SQLITE_OPEN_READ_ONLY)
                .unwrap()
        };
        let rolled_back = read_project_transaction(&mut reader(), || {
            let error = writer
                .save_with_hook(next.clone(), || Err("injected rollback".into()))
                .unwrap_err();
            assert_eq!(error, "injected rollback");
        })
        .unwrap();
        let old = read_project_transaction(&mut reader(), || {
            assert_eq!(writer.save(next.clone()).unwrap(), next.catalog.revision);
        })
        .unwrap();
        assert_eq!(rolled_back, old);
        assert_eq!(old.catalog, initial.catalog);
        assert_eq!(old.payloads, initial.payloads);
        assert_eq!(old.history, initial.history);
        let new = read_project_transaction(&mut reader(), || {}).unwrap();
        assert_eq!(new.catalog, next.catalog);
        assert_eq!(new.payloads, next.payloads);
        assert_eq!(new.history, next.history);
    }

    #[test]
    fn history_is_optional_on_the_wire() {
        let mut request = seed();
        let without_history = serde_json::to_value(&request).unwrap();
        assert!(without_history.get("history").is_none());
        assert_eq!(
            serde_json::from_value::<SaveRequest>(without_history).unwrap(),
            request
        );
        let snapshot = ProjectSnapshot {
            catalog: request.catalog.clone(),
            payloads: request.payloads.clone(),
            history: None,
        };
        let wire = serde_json::to_value(snapshot).unwrap();
        assert!(wire.get("history").is_none());

        request.history = Some("opaque history".into());
        let wire = serde_json::to_value(&request).unwrap();
        assert_eq!(wire["history"], "opaque history");
        assert_eq!(
            serde_json::from_value::<SaveRequest>(wire).unwrap(),
            request
        );
    }

    #[test]
    fn history_byte_limit_applies_on_write_and_read_and_survives_reopen() {
        let root = tempfile::tempdir().unwrap();
        let mut writer = Store::open(root.path()).unwrap();
        let mut initial = seed();
        initial.history = Some("é".repeat(MAX_HISTORY_BYTES / 2));
        writer.save(initial.clone()).unwrap();
        drop(writer);

        let mut writer = Store::open(root.path()).unwrap();
        let reopened = read_project_snapshot(root.path()).unwrap();
        assert_eq!(reopened.history, initial.history);
        let wire = serde_json::to_value(&reopened).unwrap();
        assert_eq!(wire["history"].as_str(), initial.history.as_deref());

        let mut oversized = with_note();
        let mut history = initial.history.unwrap();
        history.push('x');
        oversized.history = Some(history);
        let error = writer.save(oversized).unwrap_err();
        assert_eq!(error, "project session history exceeds fixture byte limit");
        assert_eq!(read_project_snapshot(root.path()).unwrap(), reopened);

        writer
            .connection
            .execute(
                "UPDATE project_history SET bytes = zeroblob(?1)",
                [MAX_HISTORY_BYTES as i64 + 1],
            )
            .unwrap();
        assert_eq!(
            read_project_snapshot(root.path()).unwrap_err(),
            "project session history is not a bounded blob"
        );
        writer
            .connection
            .execute("UPDATE project_history SET bytes = x'ff'", [])
            .unwrap();
        assert_eq!(
            read_project_snapshot(root.path()).unwrap_err(),
            "project session history is not UTF-8"
        );
    }

    #[test]
    fn project_read_refuses_invalid_or_missing_chapter_six_payload() {
        let root = tempfile::tempdir().unwrap();
        let mut writer = Store::open(root.path()).unwrap();
        writer.save(seed()).unwrap();

        writer
            .connection
            .execute(
                "UPDATE payloads SET bytes = x'ff' WHERE id = ?1",
                [CHAPTER_SIX_ID],
            )
            .unwrap();
        assert_eq!(
            read_project_snapshot(root.path()).unwrap_err(),
            "project session Chapter Six payload is not UTF-8"
        );

        writer
            .connection
            .execute("DELETE FROM payloads WHERE id = ?1", [CHAPTER_SIX_ID])
            .unwrap();
        assert_eq!(
            read_project_snapshot(root.path()).unwrap_err(),
            "project session requires a payload for each item"
        );
    }

    #[test]
    fn project_read_refuses_oversized_catalog_and_payload_blobs() {
        let root = tempfile::tempdir().unwrap();
        let mut writer = Store::open(root.path()).unwrap();
        writer.save(seed()).unwrap();
        writer
            .connection
            .execute(
                "UPDATE payloads SET bytes = zeroblob(?1) WHERE id = ?2",
                params![MAX_PAYLOAD_BYTES as i64 + 1, CHAPTER_SIX_ID],
            )
            .unwrap();
        assert_eq!(
            read_project_snapshot(root.path()).unwrap_err(),
            "project session payload is not a bounded blob"
        );
        writer
            .connection
            .execute(
                "UPDATE catalog SET snapshot = zeroblob(?1)",
                [MAX_SESSION_CATALOG_BYTES + 1],
            )
            .unwrap();
        assert_eq!(
            read_project_snapshot(root.path()).unwrap_err(),
            "project session catalog is not a bounded blob"
        );
    }

    #[test]
    fn project_read_refuses_an_orphaned_payload_or_invalid_catalog_relationship() {
        let root = tempfile::tempdir().unwrap();
        let mut writer = Store::open(root.path()).unwrap();
        writer.save(seed()).unwrap();
        writer
            .connection
            .execute("INSERT INTO payloads VALUES ('other', x'00')", [])
            .unwrap();
        assert_eq!(
            read_project_snapshot(root.path()).unwrap_err(),
            "unexpected project session payload ID"
        );
        let mut invalid = with_note();
        invalid.catalog.references.clear();
        writer.save(invalid).unwrap();
        assert_eq!(
            read_project_snapshot(root.path()).unwrap_err(),
            "invalid project session note record or reference"
        );
    }
}
