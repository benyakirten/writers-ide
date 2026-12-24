use std::fs;
use std::path::{Path, PathBuf};

use super::{IncrementalFixture, ProjectRoot, Seed, Store, PAUSE_TIMEOUT};

impl IncrementalFixture {
    pub fn create_sample_project(path: &Path) -> Result<(Self, PathBuf), String> {
        let root = resolve_entry(path)?;
        fs::create_dir(&root).map_err(|cause| {
            format!(
                "cannot create sample project at {}: {cause}",
                root.display()
            )
        })?;
        let result = Self::start_worker(
            ProjectRoot::Persistent(root.clone()),
            Seed::WritingPreview,
            PAUSE_TIMEOUT,
            |path| Store::create_restart_fixture(path, Seed::WritingPreview),
        );
        let fixture = result.map_err(|cause| {
            format!(
                "sample project creation failed; partial folder left at {}: {cause}",
                root.display()
            )
        })?;
        Ok((fixture, root))
    }

    pub fn open_sample_project(path: &Path) -> Result<(Self, PathBuf), String> {
        let entry = resolve_entry(path)?;
        // Check the reconstructed entry, not the caller's spelling (e.g. `link/.`).
        let metadata = fs::symlink_metadata(&entry).map_err(|cause| {
            format!(
                "cannot inspect sample project at {}: {cause}",
                entry.display()
            )
        })?;
        if !metadata.file_type().is_dir() {
            return Err(format!(
                "sample project must be a real directory: {}",
                entry.display()
            ));
        }
        let root = entry.canonicalize().map_err(|cause| {
            format!(
                "cannot resolve sample project at {}: {cause}",
                entry.display()
            )
        })?;
        let fixture = Self::start_worker(
            ProjectRoot::Persistent(root.clone()),
            Seed::WritingPreview,
            PAUSE_TIMEOUT,
            Store::open_sample_project,
        )?;
        Ok((fixture, root))
    }
}

fn resolve_entry(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err("sample project requires an absolute folder path".into());
    }
    let name = path
        .file_name()
        .ok_or("sample project requires a named folder entry")?;
    let parent = path
        .parent()
        .expect("absolute path with a file name has a parent");
    let parent = parent.canonicalize().map_err(|cause| {
        format!(
            "cannot resolve sample project parent at {}: {cause}",
            parent.display()
        )
    })?;
    Ok(parent.join(name))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::ffi::OsString;
    use std::fs;
    use std::path::{Path, PathBuf};

    use rusqlite::{Connection, OpenFlags};

    use super::super::{store, Action, IncrementalFixture, SaveRequest, CHAPTER_ID};

    const EDIT: &str = r#"[
      {"type":"paragraph", "content":[{"type":"text", "text":"The lantern’s lit. ⚓"}]}
    ]"#;
    const PROJECT_FILES: [&str; 5] = [
        store::RESTART_LOCK_NAME,
        store::DB_NAME,
        "incremental.sqlite-wal",
        "incremental.sqlite-shm",
        "incremental.sqlite-journal",
    ];

    #[test]
    fn create_refuses_existing_entries_and_does_not_create_parents() {
        let folder = tempfile::tempdir().unwrap();
        let existing = folder.path().join("existing");
        fs::create_dir(&existing).unwrap();
        assert_create_refused(&existing);
        assert_eq!(fs::read_dir(&existing).unwrap().count(), 0);

        fs::write(existing.join("keep"), b"original bytes").unwrap();
        let before = folder_bytes(&existing);
        assert_create_refused(&existing);
        assert_eq!(folder_bytes(&existing), before);
        assert_create_refused(&existing.join("keep"));
        assert_eq!(folder_bytes(&existing), before);
        assert_open_refused(&existing.join("keep"), "real directory");

        let missing = folder.path().join("missing");
        assert_create_refused(&missing.join("sample"));
        assert_open_refused(&missing, "cannot inspect");
        assert!(!missing.exists());
        assert_open_refused(Path::new("relative/sample"), "absolute");
        assert_create_refused(Path::new("relative/sample"));
    }

    #[test]
    fn open_refuses_invalid_files_without_changing_the_folder() {
        let folder = tempfile::tempdir().unwrap();
        let (_, root) = create(&folder);
        fs::write(root.join(store::DB_NAME), b"not a database").unwrap();
        assert_unchanged(&root, "database header");
        fs::remove_file(root.join(store::DB_NAME)).unwrap();
        assert_unchanged(&root, store::DB_NAME);
        fs::remove_file(root.join(store::RESTART_LOCK_NAME)).unwrap();
        assert_unchanged(&root, store::RESTART_LOCK_NAME);
    }

    #[test]
    fn open_refuses_nonregular_project_files() {
        for name in PROJECT_FILES {
            let folder = tempfile::tempdir().unwrap();
            let (_, root) = create(&folder);
            let entry = root.join(name);
            if entry.exists() {
                fs::remove_file(&entry).unwrap();
            }
            fs::create_dir(&entry).unwrap();
            assert_open_refused(&root, "regular file");
            assert!(entry.is_dir());
        }
    }

    #[cfg(unix)]
    #[test]
    fn open_refuses_symlinked_project_even_with_trailing_slash_or_dot() {
        use std::os::unix::fs::symlink;

        let folder = tempfile::tempdir().unwrap();
        let (_, root) = create(&folder);
        let link = folder.path().join("link");
        symlink(&root, &link).unwrap();
        let before = folder_bytes(&root);
        assert_create_refused(&link);
        let mut slash = link.as_os_str().to_owned();
        slash.push("/");
        for alias in [link.clone(), PathBuf::from(slash), link.join(".")] {
            assert_open_refused(&alias, "real directory");
        }
        assert_eq!(folder_bytes(&root), before);

        let missing_link = folder.path().join("dangling");
        symlink(folder.path().join("missing-target"), &missing_link).unwrap();
        assert_create_refused(&missing_link);
        assert!(missing_link.is_symlink());
    }

    #[cfg(unix)]
    #[test]
    fn create_and_open_resolve_parent_aliases() {
        use std::os::unix::fs::symlink;

        let folder = tempfile::tempdir().unwrap();
        let real = folder.path().join("real");
        fs::create_dir(&real).unwrap();
        let alias = folder.path().join("alias");
        symlink(&real, &alias).unwrap();
        let path = alias.join("sample");
        let (fixture, resolved) = IncrementalFixture::create_sample_project(&path).unwrap();
        assert_eq!(resolved, real.canonicalize().unwrap().join("sample"));
        drop(fixture);
        let (_, reopened) = IncrementalFixture::open_sample_project(&path.join(".")).unwrap();
        assert_eq!(resolved, reopened);
    }

    #[cfg(unix)]
    #[test]
    fn open_refuses_symlinked_project_files_and_sidecars() {
        use std::os::unix::fs::symlink;

        for name in PROJECT_FILES {
            let folder = tempfile::tempdir().unwrap();
            let (_, root) = create(&folder);
            let entry = root.join(name);
            let target = folder.path().join("target");
            if entry.exists() {
                fs::rename(&entry, &target).unwrap();
            } else {
                fs::write(&target, b"sidecar target").unwrap();
            }
            symlink(&target, &entry).unwrap();
            let before = fs::read(&target).unwrap();
            assert_open_refused(&root, "regular file");
            assert_eq!(fs::read_link(&entry).unwrap(), target);
            assert_eq!(fs::read(&target).unwrap(), before);
        }
    }

    #[test]
    fn open_refuses_unsupported_or_incomplete_databases_without_changes() {
        for (sql, expected) in [
            (
                "PRAGMA application_id = 0",
                "not an incremental restart fixture",
            ),
            (
                "PRAGMA user_version = 999",
                "unsupported incremental fixture schema version",
            ),
            (
                "DELETE FROM point_items WHERE point = 2 AND item_id = 'chapter'",
                "catalog item count",
            ),
            (
                "UPDATE bodies SET text = 'invalid JSON' WHERE item_id = 'chapter' AND version = 2",
                "invalid authored chapter JSON",
            ),
        ] {
            let folder = tempfile::tempdir().unwrap();
            let (_, root) = create(&folder);
            open_db(&root).execute_batch(sql).unwrap();
            assert_unchanged(&root, expected);
        }
    }

    #[test]
    fn open_checks_the_wal_snapshot_without_touching_sidecars_on_refusal() {
        let folder = tempfile::tempdir().unwrap();
        let (_, root) = create(&folder);
        let database = open_db(&root);
        database
            .execute_batch("PRAGMA wal_autocheckpoint = 0; PRAGMA user_version = 999;")
            .unwrap();
        assert!(root.join("incremental.sqlite-wal").is_file());
        assert_unchanged(&root, "unsupported incremental fixture schema version");
        drop(database);
    }

    #[test]
    fn a_held_writer_refuses_open_and_recreate_without_changes() {
        let folder = tempfile::tempdir().unwrap();
        let (fixture, root) = create(&folder);
        assert_unchanged(&root, "project is busy");
        let before = folder_bytes(&root);
        assert_create_refused(&root);
        assert_eq!(folder_bytes(&root), before);
        drop(fixture);
        assert!(IncrementalFixture::open_sample_project(&root).is_ok());
    }

    #[test]
    fn save_and_reopen_preserves_the_authored_chapter_and_parent() {
        let folder = tempfile::tempdir().unwrap();
        let (fixture, root) = create(&folder);
        let reader = fixture.reader().unwrap();
        let head = reader.catalog(None).unwrap();
        assert_eq!((head.revision, head.point), (2, 2));
        let seed = store::writing_preview_blocks().unwrap().to_string();
        assert_eq!(reader.body(2, CHAPTER_ID).unwrap().text, seed);

        let request = SaveRequest {
            expected_revision: head.revision,
            expected_point: head.point,
            action: Action::Append {
                chapter: Some(EDIT.into()),
                note: None,
                move_to: None,
            },
        };
        let reply = fixture.submit(request, false, false).unwrap();
        let receipt = reply.blocking_recv().unwrap().unwrap();
        assert_eq!(
            (receipt.revision, receipt.point, receipt.parent),
            (3, 3, Some(2))
        );
        drop(reader);
        drop(fixture);

        let (reopened, resolved) = IncrementalFixture::open_sample_project(&root).unwrap();
        assert_eq!(resolved, root);
        let reader = reopened.reader().unwrap();
        let head = reader.catalog(None).unwrap();
        assert_eq!((head.revision, head.point, head.parent), (3, 3, Some(2)));
        assert_eq!(reader.body(head.point, CHAPTER_ID).unwrap().text, EDIT);
        assert_eq!(
            reader.body(head.parent.unwrap(), CHAPTER_ID).unwrap().text,
            seed
        );
    }

    fn create(folder: &tempfile::TempDir) -> (IncrementalFixture, PathBuf) {
        IncrementalFixture::create_sample_project(&folder.path().join("sample")).unwrap()
    }

    fn open_db(root: &Path) -> Connection {
        Connection::open_with_flags(root.join(store::DB_NAME), OpenFlags::SQLITE_OPEN_READ_WRITE)
            .unwrap()
    }

    fn assert_create_refused(path: &Path) {
        assert!(
            IncrementalFixture::create_sample_project(path).is_err(),
            "created over {path:?}"
        );
    }

    fn assert_open_refused(path: &Path, expected: &str) {
        let cause = IncrementalFixture::open_sample_project(path)
            .err()
            .expect("unexpectedly opened project");
        assert!(
            cause.contains(expected),
            "expected {expected:?}, got {cause:?}"
        );
    }

    fn assert_unchanged(root: &Path, expected: &str) {
        let before = folder_bytes(root);
        assert_open_refused(root, expected);
        assert_eq!(folder_bytes(root), before);
    }

    fn folder_bytes(root: &Path) -> BTreeMap<OsString, Vec<u8>> {
        fs::read_dir(root)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                (entry.file_name(), fs::read(entry.path()).unwrap())
            })
            .collect()
    }
}
