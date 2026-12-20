use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::Read;
use std::path::Path;

use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use serde::{Deserialize, Serialize};

const DB_FILE: &str = "project.sqlite3";
const LOCK_FILE: &str = "writer.lock";
const APPLICATION_ID: u32 = 0x57535246; // WSRF
const SCHEMA_VERSION: u32 = 1;
const MAX_ITEMS: usize = 2_048;
const MAX_REFERENCES: usize = 8_192;
const MAX_IDENTIFIER_BYTES: usize = 128;
const MAX_TITLE_BYTES: usize = 1_024;
const MAX_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;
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
         CREATE TABLE payloads (id TEXT PRIMARY KEY NOT NULL, bytes BLOB NOT NULL);",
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
