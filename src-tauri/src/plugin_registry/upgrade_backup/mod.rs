//! Bounded, host-owned fixture evidence. This is not production retention policy.
use super::{schema, RegistryError, Result};
use rusqlite::{
    backup::{Backup, StepResult},
    Connection, OpenFlags,
};
use std::{fs, path::PathBuf};

// Copying into a fresh DELETE target journals no original pages. Normalizing
// a copied WAL header can touch page 1 and its sector siblings. Reserve a full
// 512 KiB for the journal, transient WAL/shm and sector/header padding. SQLite's
// maximum page and sector sizes are 64 KiB. No target domain writes run here.
const JOURNAL_RESERVATION: u64 = 512 * 1024;
const DATABASE: &str = "registry.sqlite";

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq)]
enum BackupFault {
    AfterClaim,
    PartialCopy,
    InvalidCopy,
}

#[derive(Clone, Debug)]
pub(crate) struct UpgradeBackupPolicy {
    #[cfg(test)]
    fault: Option<BackupFault>,
    directory: PathBuf,
    max_attempts: usize,
    max_database_bytes: u64,
    max_evidence_bytes: u64,
}
impl UpgradeBackupPolicy {
    /// Explicit fixture limits, never application defaults. The directory belongs
    /// exclusively to the leased host, not to arbitrary concurrent native writers.
    pub(crate) fn new(
        directory: PathBuf,
        max_attempts: usize,
        max_database_bytes: u64,
        max_evidence_bytes: u64,
    ) -> Result<Self> {
        if max_attempts == 0
            || max_attempts > 2
            || max_database_bytes == 0
            || max_database_bytes > 8 * 1024 * 1024
            || max_evidence_bytes == 0
            || max_evidence_bytes > 16 * 1024 * 1024
        {
            return Err(RegistryError::InvalidInput(
                "invalid fixture upgrade backup bounds".into(),
            ));
        }
        Ok(Self {
            #[cfg(test)]
            fault: None,
            directory,
            max_attempts,
            max_database_bytes,
            max_evidence_bytes,
        })
    }

    fn inventory(&self) -> Result<(usize, u64)> {
        match fs::symlink_metadata(&self.directory) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((0, 0)),
            Err(e) => return Err(e.into()),
            Ok(metadata) => require_type(&metadata, true)?,
        }
        let mut count = 0;
        let mut bytes = 0_u64;
        for entry in fs::read_dir(&self.directory)? {
            count += 1;
            if count > self.max_attempts {
                return Err(refuse("retained attempt limit"));
            }
            let entry = entry?;
            let name = entry.file_name();
            if !(1..=self.max_attempts).any(|n| name == format!("attempt-{n}").as_str()) {
                return Err(refuse("unknown evidence entry"));
            }
            require_type(&fs::symlink_metadata(entry.path())?, true)?;
            let mut files = 0;
            for file in fs::read_dir(entry.path())? {
                files += 1;
                if files > 4 {
                    return Err(refuse("too many attempt outputs"));
                }
                let file = file?;
                let metadata = fs::symlink_metadata(file.path())?;
                require_type(&metadata, false)?;
                let cap = match file.file_name().to_str() {
                    Some(DATABASE) => self.max_database_bytes,
                    Some("registry.sqlite-journal") => 256 * 1024,
                    Some("registry.sqlite-wal") => 128 * 1024,
                    Some("registry.sqlite-shm") => 32 * 1024,
                    _ => return Err(refuse("unknown attempt output")),
                };
                if metadata.len() > cap {
                    return Err(refuse("oversized attempt output"));
                }
                bytes = bytes
                    .checked_add(metadata.len())
                    .ok_or_else(|| refuse("evidence size overflow"))?;
                if bytes > self.max_evidence_bytes {
                    return Err(refuse("evidence byte limit"));
                }
            }
        }
        Ok((count, bytes))
    }

    pub(super) fn backup(&self, source: &Connection) -> Result<()> {
        let snapshot = source.unchecked_transaction()?;
        // Validation establishes a read snapshot before the size reservation.
        let version = schema::validate_supported(&snapshot)?;
        let pages: u64 = snapshot.query_row("PRAGMA page_count", [], |r| {
            r.get::<_, u32>(0).map(u64::from)
        })?;
        let page_size: u64 = snapshot.query_row("PRAGMA page_size", [], |r| {
            r.get::<_, u32>(0).map(u64::from)
        })?;
        if !(512..=65_536).contains(&page_size) || !page_size.is_power_of_two() || pages == 0 {
            return Err(refuse("invalid SQLite page geometry"));
        }
        let size = pages
            .checked_mul(page_size)
            .ok_or_else(|| refuse("database size overflow"))?;
        if size > self.max_database_bytes {
            return Err(refuse("database byte limit"));
        }
        let (count, used) = self.inventory()?;
        let reserved = size
            .checked_add(JOURNAL_RESERVATION)
            .and_then(|n| n.checked_add(used))
            .ok_or_else(|| refuse("reservation overflow"))?;
        if count >= self.max_attempts || reserved > self.max_evidence_bytes {
            return Err(refuse("backup evidence reservation does not fit"));
        }
        if !self.directory.exists() {
            fs::create_dir(&self.directory)?;
        }
        // A directory is the retained attempt marker, even if claiming or copying
        // its database fails. Never prune or reuse an empty/partial attempt.
        let attempt = (1..=self.max_attempts)
            .map(|n| self.directory.join(format!("attempt-{n}")))
            .find(|p| !p.exists())
            .ok_or_else(|| refuse("no unused attempt"))?;
        fs::create_dir(&attempt)?;
        let destination = attempt.join(DATABASE);
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)?
            .sync_all()?;
        #[cfg(test)]
        if self.fault == Some(BackupFault::AfterClaim) {
            return Err(RegistryError::Unavailable(
                "injected failure after backup claim".into(),
            ));
        }
        let mut target = Connection::open_with_flags(
            &destination,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        target.busy_timeout(std::time::Duration::ZERO)?;
        // DELETE keeps durable rollback behavior without WAL/shm outputs. The
        // target is empty, so there are no original database pages to journal.
        target.execute_batch(&format!("PRAGMA page_size={page_size}; PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;"))?;
        {
            let backup = Backup::new(&snapshot, &mut target)?;
            loop {
                #[cfg(test)]
                if self.fault == Some(BackupFault::PartialCopy) {
                    assert!(matches!(backup.step(1)?, StepResult::More));
                    return Err(RegistryError::Unavailable("injected partial copy".into()));
                }
                let outcome = backup.step(128)?;
                // Inspect native partial output at every step in regressions,
                // including multi-step copies. Production admission is the
                // reservation above, not these test-only observations.
                #[cfg(test)]
                self.inventory()?;
                match outcome {
                    StepResult::Done => break,
                    StepResult::More => {}
                    _ => {
                        return Err(RegistryError::Unavailable(
                            "bounded upgrade backup is busy or locked".into(),
                        ))
                    }
                }
            }
        }
        // The backup API copies the source WAL header even though this target
        // used a rollback journal. Normalize it before validation or reopening.
        target.execute_batch("PRAGMA journal_mode=DELETE;")?;
        #[cfg(test)]
        if self.fault == Some(BackupFault::InvalidCopy) {
            target.execute(
                "DELETE FROM native_permissions WHERE operation='external.open'",
                [],
            )?;
        }
        if schema::validate_supported(&target)? != version {
            return Err(refuse("backup version differs"));
        }
        target.close().map_err(|(_, e)| e)?;
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&destination)?
            .sync_all()?;
        // Defense in depth, not the write quota: the pinned size and fresh
        // DELETE target above establish the reservation before SQLite writes.
        self.inventory()?;
        snapshot.commit()?;
        Ok(())
    }
}
fn require_type(metadata: &fs::Metadata, directory: bool) -> Result<()> {
    if metadata.file_type().is_symlink()
        || (if directory {
            !metadata.is_dir()
        } else {
            !metadata.is_file()
        })
    {
        return Err(refuse("unsafe evidence file type"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(refuse("evidence reparse point"));
        }
    }
    Ok(())
}
fn refuse(message: &str) -> RegistryError {
    RegistryError::LimitExceeded(format!("upgrade backup refused: {message}"))
}

#[cfg(test)]
mod tests;
