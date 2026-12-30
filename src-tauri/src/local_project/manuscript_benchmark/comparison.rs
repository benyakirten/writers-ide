use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

use git2::{FileMode, Oid, Repository, Signature};
use rusqlite::{params, Connection};
use serde::Serialize;
use tempfile::TempDir;

use super::{branching::Operation, generate_body_with_break, CHAPTERS};
use crate::local_project::storage::Result;

const LOADED: usize = 8;
const PRIOR: usize = 60;
const SAVED: &str = "saved";
const A: &str = "a";
const B: &str = "b";
const C: &str = "c";

pub(super) enum Backend {
    Git,
    Sqlite,
}

struct Edit {
    chapter: usize,
    body: String,
}

trait Store: Send {
    fn append(&mut self, parent: Option<&str>, edits: &[Edit]) -> Result<String>;
    fn set_ref(&mut self, name: &str, revision: &str) -> Result<()>;
    fn resolve(&self, name: &str) -> Result<String>;
    fn parent(&self, revision: &str) -> Result<String>;
    fn versions(&self, revision: &str) -> Result<Vec<String>>;
    fn read(&self, version: &str) -> Result<String>;
    fn read_catalog(&self) -> Result<String>;
    fn checkpoint(&self) -> Result<()>;
}

fn open_store(path: &Path, backend: &Backend) -> Result<Box<dyn Store>> {
    let store: Box<dyn Store> = match backend {
        Backend::Git => Box::new(Git(Repository::open_bare(path)?)),
        Backend::Sqlite => {
            let db = Connection::open(path.join("history.sqlite"))?;
            db.pragma_update(None, "synchronous", "FULL")?;
            Box::new(Sqlite(db))
        }
    };
    Ok(store)
}

fn title(chapter: usize) -> String {
    format!("Chapter {}", chapter + 1)
}

fn edit(chapter: usize, suffix: &str) -> Edit {
    let mut body = generate_body_with_break(&title(chapter), 1);
    if !suffix.is_empty() {
        body["content"][0]["content"][0]["text"] = format!("{} {suffix}", title(chapter)).into();
    }
    Edit {
        chapter,
        body: body.to_string(),
    }
}

pub(super) struct Comparison {
    store: Option<Box<dyn Store>>,
    directory: TempDir,
    backend: Backend,
    active: String,
    loaded: Vec<String>,
    seed_bytes: u64,
    edits_b: Vec<Edit>,
    edits_c: Vec<Edit>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Update {
    chapter: usize,
    body: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Reply {
    commit: String,
    updates: Vec<Update>,
    catalog: Option<String>,
    native_ms: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Footprint {
    seed_bytes: u64,
    retained_bytes: u64,
    prior_revisions: usize,
}

impl Comparison {
    pub(super) fn create(backend: Backend) -> Result<Self> {
        let directory = tempfile::Builder::new()
            .prefix("wide-history-comparison-")
            .tempdir_in("/private/tmp")?;
        let path = directory.path();
        let catalog: Vec<_> = (0..CHAPTERS).map(title).collect();
        let manifest = serde_json::to_string(&catalog)?;
        match backend {
            Backend::Git => {
                fs::write(path.join("catalog.json"), &manifest)?;
                Repository::init_bare(path)?;
            }
            Backend::Sqlite => Sqlite::init(path.join("history.sqlite"), &manifest)?,
        }
        let mut store = open_store(path, &backend)?;
        let bodies: Vec<_> = (0..CHAPTERS).map(|chapter| edit(chapter, "")).collect();
        let mut active = store.append(None, &bodies)?;
        store.set_ref(SAVED, &active)?;
        store.checkpoint()?;
        let seed_bytes = file_bytes(path)?;
        for step in 1..=PRIOR {
            // Seed both stores with identical edits outside the measured viewport.
            let edits = [
                edit(LOADED, &format!("revision {step:03}")),
                edit(LOADED + 1, &format!("revision {step:03}")),
            ];
            active = store.append(Some(&active), &edits)?;
        }
        store.set_ref(A, &active)?;
        store.set_ref(SAVED, &active)?;
        let edits_b = (0..2).map(|chapter| edit(chapter, "B")).collect();
        let edits_c = (2..4).map(|chapter| edit(chapter, "C")).collect();
        Ok(Self {
            store: Some(store),
            directory,
            backend,
            active,
            loaded: Vec::new(),
            seed_bytes,
            edits_b,
            edits_c,
        })
    }

    pub(super) fn footprint(&self) -> Result<Footprint> {
        let store = self.store.as_ref().ok_or("History store is closed")?;
        store.checkpoint()?;
        let retained_bytes = file_bytes(self.directory.path())?;
        Ok(Footprint {
            seed_bytes: self.seed_bytes,
            retained_bytes,
            prior_revisions: PRIOR,
        })
    }

    pub(super) fn run(&mut self, operation: Operation) -> Result<Reply> {
        let started = Instant::now();
        if matches!(operation, Operation::Reopen) {
            drop(self.store.take());
            self.store = Some(open_store(self.directory.path(), &self.backend)?);
            self.loaded.clear();
        }
        let store = self.store.as_mut().ok_or("History store is closed")?;
        let mut catalog = None;
        let mut updates = Vec::new();
        let next = match operation {
            Operation::Open | Operation::Reopen => {
                catalog = Some(store.read_catalog()?);
                store.resolve(SAVED)?
            }
            Operation::EditB | Operation::EditC => {
                let (edits, reference) = if matches!(operation, Operation::EditB) {
                    (&self.edits_b, B)
                } else {
                    (&self.edits_c, C)
                };
                let next = store.append(Some(&self.active), edits)?;
                store.set_ref(reference, &next)?;
                next
            }
            Operation::Undo => store.parent(&self.active)?,
            Operation::VisitB => store.resolve(B)?,
            Operation::VisitC => store.resolve(C)?,
            Operation::Save => {
                store.set_ref(SAVED, &self.active)?;
                self.active.clone()
            }
        };
        if !matches!(operation, Operation::Save) {
            let versions = store.versions(&next)?;
            for (chapter, version) in versions.iter().enumerate() {
                if self.loaded.get(chapter) != Some(version) {
                    let body = store.read(version)?;
                    updates.push(Update { chapter, body });
                }
            }
            self.loaded = versions;
        }
        self.active = next;
        let native_ms = started.elapsed().as_secs_f64() * 1_000.0;
        Ok(Reply {
            commit: self.active.clone(),
            updates,
            catalog,
            native_ms,
        })
    }
}

fn file_bytes(path: &Path) -> Result<u64> {
    let mut total = 0;
    for item in fs::read_dir(path)? {
        let item = item?;
        if item.file_type()?.is_dir() {
            total += file_bytes(&item.path())?;
        } else {
            total += item.metadata()?.len();
        }
    }
    Ok(total)
}

struct Git(Repository);
impl Store for Git {
    fn append(&mut self, parent: Option<&str>, edits: &[Edit]) -> Result<String> {
        let parent = parent
            .map(|id| self.0.find_commit(Oid::from_str(id)?))
            .transpose()?;
        let original = parent.as_ref().map(|commit| commit.tree()).transpose()?;
        let mut builder = self.0.treebuilder(original.as_ref())?;
        if original.is_none() {
            let path = self.0.path().join("catalog.json");
            let catalog = fs::read(&path)?;
            let blob = self.0.blob(&catalog)?;
            builder.insert("catalog.json", blob, FileMode::Blob.into())?;
            fs::remove_file(path)?;
        }
        for edit in edits {
            let blob = self.0.blob(edit.body.as_bytes())?;
            builder.insert(edit.chapter.to_string(), blob, FileMode::Blob.into())?;
        }
        let tree = self.0.find_tree(builder.write()?)?;
        let sig = Signature::now("WIDE benchmark", "benchmark@example.invalid")?;
        let parents: Vec<_> = parent.iter().collect();
        let id = self
            .0
            .commit(None, &sig, &sig, "generated revision", &tree, &parents)?;
        Ok(id.to_string())
    }
    fn set_ref(&mut self, name: &str, revision: &str) -> Result<()> {
        let id = Oid::from_str(revision)?;
        self.0
            .reference(&format!("refs/wide/{name}"), id, true, "benchmark pointer")?;
        Ok(())
    }
    fn resolve(&self, name: &str) -> Result<String> {
        Ok(self
            .0
            .refname_to_id(&format!("refs/wide/{name}"))?
            .to_string())
    }
    fn parent(&self, revision: &str) -> Result<String> {
        let commit = self.0.find_commit(Oid::from_str(revision)?)?;
        Ok(commit.parent_id(0)?.to_string())
    }
    fn versions(&self, revision: &str) -> Result<Vec<String>> {
        let tree = self.0.find_commit(Oid::from_str(revision)?)?.tree()?;
        let versions = (0..LOADED)
            .map(|chapter| {
                let entry = tree
                    .get_name(&chapter.to_string())
                    .ok_or("Missing chapter")?;
                Ok(entry.id().to_string())
            })
            .collect::<Result<_>>()?;
        Ok(versions)
    }
    fn read(&self, version: &str) -> Result<String> {
        let blob = self.0.find_blob(Oid::from_str(version)?)?;
        Ok(std::str::from_utf8(blob.content())?.to_owned())
    }
    fn read_catalog(&self) -> Result<String> {
        let saved = self.0.refname_to_id("refs/wide/saved")?;
        let tree = self.0.find_commit(saved)?.tree()?;
        let entry = tree.get_name("catalog.json").ok_or("Missing catalog")?;
        self.read(&entry.id().to_string())
    }
    fn checkpoint(&self) -> Result<()> {
        Ok(())
    }
}

struct Sqlite(Connection);
impl Sqlite {
    fn init(path: PathBuf, manifest: &str) -> Result<()> {
        let db = Connection::open(path)?;
        db.execute_batch("PRAGMA journal_mode=WAL;
            CREATE TABLE catalog (json TEXT NOT NULL);
            CREATE TABLE revision (id INTEGER PRIMARY KEY, parent INTEGER);
            CREATE TABLE body (id INTEGER PRIMARY KEY, json TEXT NOT NULL);
            CREATE TABLE entry (revision INTEGER, chapter INTEGER, body INTEGER NOT NULL, PRIMARY KEY (revision, chapter)) WITHOUT ROWID;
            CREATE TABLE pointer (name TEXT PRIMARY KEY, revision INTEGER NOT NULL) WITHOUT ROWID;")?;
        db.execute("INSERT INTO catalog VALUES (?)", [manifest])?;
        Ok(())
    }
}
impl Store for Sqlite {
    fn append(&mut self, parent: Option<&str>, edits: &[Edit]) -> Result<String> {
        let tx = self.0.transaction()?;
        tx.execute("INSERT INTO revision(parent) VALUES (?)", [parent])?;
        let id = tx.last_insert_rowid();
        if let Some(parent) = parent {
            tx.execute(
                "INSERT INTO entry SELECT ?1, chapter, body FROM entry WHERE revision = ?2",
                params![id, parent],
            )?;
        }
        for edit in edits {
            tx.execute("INSERT INTO body(json) VALUES (?)", [&edit.body])?;
            let body = tx.last_insert_rowid();
            tx.execute(
                "INSERT OR REPLACE INTO entry VALUES (?1, ?2, ?3)",
                params![id, edit.chapter as i64, body],
            )?;
        }
        tx.commit()?;
        Ok(id.to_string())
    }
    fn set_ref(&mut self, name: &str, revision: &str) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO pointer VALUES (?1, ?2)",
            params![name, revision],
        )?;
        Ok(())
    }
    fn resolve(&self, name: &str) -> Result<String> {
        let id: i64 = self.0.query_row(
            "SELECT revision FROM pointer WHERE name = ?",
            [name],
            |row| row.get(0),
        )?;
        Ok(id.to_string())
    }
    fn parent(&self, revision: &str) -> Result<String> {
        let id: i64 = self.0.query_row(
            "SELECT parent FROM revision WHERE id = ?",
            [revision],
            |row| row.get(0),
        )?;
        Ok(id.to_string())
    }
    fn versions(&self, revision: &str) -> Result<Vec<String>> {
        let mut statement = self.0.prepare(
            "SELECT body FROM entry WHERE revision = ?1 AND chapter < ?2 ORDER BY chapter",
        )?;
        let rows =
            statement.query_map(params![revision, LOADED as i64], |row| row.get::<_, i64>(0))?;
        let ids = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        if ids.len() != LOADED {
            return Err("Missing chapter versions".into());
        }
        Ok(ids.into_iter().map(|id| id.to_string()).collect())
    }
    fn read(&self, version: &str) -> Result<String> {
        let mut statement = self.0.prepare("SELECT json FROM body WHERE id = ?")?;
        Ok(statement.query_row([version], |row| row.get(0))?)
    }
    fn read_catalog(&self) -> Result<String> {
        Ok(self
            .0
            .query_row("SELECT json FROM catalog", [], |row| row.get(0))?)
    }
    fn checkpoint(&self) -> Result<()> {
        self.0.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Operation::*;

    const SCENARIO: [(Operation, usize); 10] = [
        (Open, 8),
        (EditB, 2),
        (Undo, 2),
        (EditC, 2),
        (VisitB, 4),
        (Save, 0),
        (Reopen, 8),
        (VisitC, 4),
        (Undo, 2),
        (VisitB, 2),
    ];

    #[test]
    fn both_backends_restore_identical_chapters_and_keep_the_fork_after_reopen() {
        let mut git = Comparison::create(Backend::Git).unwrap();
        let mut sqlite = Comparison::create(Backend::Sqlite).unwrap();
        let mut git_ids = Vec::new();
        let mut sqlite_ids = Vec::new();
        for (operation, changed) in SCENARIO {
            let left = git.run(operation).unwrap();
            let right = sqlite.run(operation).unwrap();
            assert_eq!(left.catalog, right.catalog);
            assert_eq!(left.updates.len(), changed);
            assert_eq!(right.updates.len(), changed);
            for (a, b) in left.updates.iter().zip(right.updates.iter()) {
                assert_eq!(a.chapter, b.chapter);
                assert_eq!(a.body, b.body);
            }
            git_ids.push(left.commit);
            sqlite_ids.push(right.commit);
        }
        verify_revisions(&git_ids);
        verify_revisions(&sqlite_ids);
        for fixture in [git, sqlite] {
            let footprint = fixture.footprint().unwrap();
            assert!(footprint.retained_bytes > footprint.seed_bytes);
            assert_eq!(footprint.prior_revisions, PRIOR);
        }
    }

    fn verify_revisions(ids: &[String]) {
        let (a, b, c) = (&ids[0], &ids[1], &ids[3]);
        assert_eq!((&ids[2], &ids[8]), (a, a));
        assert_eq!((&ids[4], &ids[5], &ids[6], &ids[9]), (b, b, b, b));
        assert_eq!(&ids[7], c);
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_ne!(b, c);
    }

    #[test]
    #[ignore = "run explicitly to measure the same stores without a WebView"]
    fn benchmark_matched_history_storage() {
        let mut samples = [const { [const { Vec::new() }; SCENARIO.len()] }; 2];
        let names = ["git", "sqlite"];
        let phases = [
            "open_a",
            "write_b",
            "undo_b_to_a",
            "write_c",
            "return_to_b",
            "mark_b_saved",
            "reopen_b",
            "switch_b_to_c",
            "return_c_to_a",
            "return_a_to_b",
        ];
        println!("store,seed_bytes,retained_bytes,history_growth_bytes");
        for round in 0..10 {
            for index in [round % 2, (round + 1) % 2] {
                let backend = if index == 0 {
                    Backend::Git
                } else {
                    Backend::Sqlite
                };
                let mut fixture = Comparison::create(backend).unwrap();
                let mut ids = Vec::new();
                for (phase, (operation, changed)) in SCENARIO.into_iter().enumerate() {
                    let reply = fixture.run(operation).unwrap();
                    assert_eq!(reply.updates.len(), changed);
                    ids.push(reply.commit);
                    samples[index][phase].push(reply.native_ms);
                }
                verify_revisions(&ids);
                let size = fixture.footprint().unwrap();
                let growth = size.retained_bytes - size.seed_bytes;
                println!(
                    "{},{},{},{growth}",
                    names[index], size.seed_bytes, size.retained_bytes
                );
            }
        }
        println!("store,phase,min_ms,median_ms,max_ms");
        for (index, values) in samples.iter_mut().enumerate() {
            for (phase, sorted) in values.iter_mut().enumerate() {
                sorted.sort_by(f64::total_cmp);
                let median = (sorted[4] + sorted[5]) / 2.0;
                println!(
                    "{},{},{:.3},{median:.3},{:.3}",
                    names[index], phases[phase], sorted[0], sorted[9]
                );
            }
        }
    }
}
