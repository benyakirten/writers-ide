//! Ordered native schema migrations, beginning with the full initial schema.
//! Plans are static definitions, never caller-provided SQL or plugin data.
use super::{
    error::{RegistryError, Result},
    model::RegistryLimits,
    recovery, schema, store,
};
use rusqlite::Connection;
use std::path::Path;

struct Migration {
    from: i64,
    to: i64,
    sql: &'static str,
}

const MIGRATIONS: [Migration; 3] = [
    Migration {
        from: 0,
        to: 1,
        sql: include_str!("20261205122619_create_registry.sql"),
    },
    Migration {
        from: 1,
        to: 2,
        sql: include_str!("20261206065512_add_bundled_catalog_state.sql"),
    },
    Migration {
        from: 2,
        to: 3,
        sql: include_str!("20270102000906_add_project_content_read.sql"),
    },
];

/// Build current definitions from the production migration sequence. The caller
/// owns the transaction. Namespace and required settings rows are seeded by Rust
/// initialization, not by this definition-only runner.
pub(super) fn create_schema(connection: &Connection) -> Result<()> {
    create_schema_version(connection, schema::VERSION)
}

/// Build only a recognized definition set for source validation.
pub(super) fn create_schema_version(connection: &Connection, target: i64) -> Result<()> {
    if !(1..=schema::VERSION).contains(&target) {
        return Err(RegistryError::RecoveryRequired(
            "unsupported schema definitions".into(),
        ));
    }
    let mut version = 0_i64;
    for step in &MIGRATIONS {
        if step.from != version || version.checked_add(1) != Some(step.to) {
            return Err(RegistryError::InvalidInput(
                "invalid schema migration order".into(),
            ));
        }
        version = step.to;
    }
    if version != schema::VERSION {
        return Err(RegistryError::InvalidInput(
            "schema migration target mismatch".into(),
        ));
    }
    for step in &MIGRATIONS {
        if step.to > target {
            break;
        }
        connection.execute_batch(step.sql)?;
    }
    Ok(())
}

fn supported_chain(original: i64) -> Result<&'static [Migration]> {
    let start = MIGRATIONS.iter().position(|step| step.from == original);
    match start {
        Some(start) => Ok(&MIGRATIONS[start..]),
        None => Err(RegistryError::RecoveryRequired(
            "no recognized migration chain".into(),
        )),
    }
}

/// The caller supplies an explicit non-overwriting pre-upgrade backup destination.
/// A validated current database needs no backup or mutation.
pub(super) fn upgrade_to_current(
    connection: &mut Connection,
    backup: &Path,
    limits: &RegistryLimits,
) -> Result<()> {
    upgrade(connection, limits, |source| {
        recovery::backup_database_supported(source, backup)
    })
}

/// Bounded opening retains a validated pre-upgrade snapshot before mutation.
pub(super) fn upgrade_to_current_bounded(
    connection: &mut Connection,
    backup: &super::upgrade_backup::UpgradeBackupPolicy,
    limits: &RegistryLimits,
) -> Result<()> {
    upgrade(connection, limits, |source| backup.backup(source))
}

fn upgrade(
    connection: &mut Connection,
    limits: &RegistryLimits,
    backup: impl FnOnce(&Connection) -> Result<()>,
) -> Result<()> {
    prepare_upgrade(connection, limits)?;
    let snapshot = connection.transaction()?;
    let original = store::validate_supported_snapshot(&snapshot, limits)?;
    if original == schema::VERSION {
        snapshot.commit()?;
        return Ok(());
    }
    let steps = supported_chain(original)?;
    validate_chain(original, steps, limits)?;
    schema::check_upgrade_capacity(&snapshot, limits, original)?;
    snapshot.commit()?;
    backup(connection)?;
    apply_chain(
        connection,
        steps,
        original,
        limits,
        store::validate_snapshot,
    )
}

/// Validate a current-schema restore working copy without upgrading older backups.
pub(super) fn upgrade_restore_copy(
    connection: &mut Connection,
    limits: &RegistryLimits,
) -> Result<()> {
    prepare_upgrade(connection, limits)?;
    store::validate_snapshot(connection, limits)
}

fn prepare_upgrade(connection: &Connection, limits: &RegistryLimits) -> Result<()> {
    limits.validate()?;
    if !connection.is_autocommit() {
        return Err(RegistryError::InvalidInput(
            "migration cannot nest a transaction".into(),
        ));
    }
    Ok(())
}

fn validate_chain(original: i64, steps: &[Migration], limits: &RegistryLimits) -> Result<()> {
    if steps.is_empty() || steps.len() > limits.max_review_items {
        return Err(RegistryError::InvalidInput(
            "migration requires a bounded supported chain".into(),
        ));
    }
    let mut expected = original;
    for step in steps {
        if step.from != expected
            || step.to
                != step
                    .from
                    .checked_add(1)
                    .ok_or_else(|| RegistryError::InvalidInput("schema version exhausted".into()))?
            || step.sql.len() > limits.max_snapshot_bytes
        {
            return Err(RegistryError::InvalidInput(
                "unsupported migration chain".into(),
            ));
        }
        expected = step.to;
    }
    Ok(())
}

fn apply_chain(
    connection: &mut Connection,
    steps: &[Migration],
    original: i64,
    limits: &RegistryLimits,
    validate_target: fn(&Connection, &RegistryLimits) -> Result<()>,
) -> Result<()> {
    connection.execute_batch("BEGIN IMMEDIATE")?;
    let result = (|| {
        let current = store::validate_supported_snapshot(connection, limits)?;
        if current != original {
            return Err(RegistryError::Conflict(
                "schema changed after backup".into(),
            ));
        }
        for step in steps {
            connection.execute_batch(step.sql)?;
            let updated = connection.execute(
                "UPDATE registry_metadata SET schema_version=?1 WHERE singleton=1 AND schema_version=?2",
                rusqlite::params![step.to, step.from],
            )?;
            if updated != 1 {
                return Err(RegistryError::RecoveryRequired(
                    "migration version row changed unexpectedly".into(),
                ));
            }
        }
        validate_target(connection, limits)
    })();
    if let Err(error) = result {
        if connection.is_autocommit() {
            return Err(RegistryError::transaction_unknown(format!(
                "migration ended before rollback; cause: {error}"
            )));
        }
        connection.execute_batch("ROLLBACK").map_err(|rollback| {
            RegistryError::transaction_unknown(format!(
                "migration rollback not established: {rollback}; cause: {error}"
            ))
        })?;
        return Err(error);
    }
    connection.execute_batch("COMMIT").map_err(|error| {
        let _ = connection.execute_batch("ROLLBACK");
        RegistryError::transaction_unknown(format!("migration commit outcome unknown: {error}"))
    })?;
    Ok(())
}

#[cfg(test)]
pub(super) fn seed_version(connection: &Connection, version: i64) {
    connection.execute_batch("PRAGMA foreign_keys=ON").unwrap();
    create_schema_version(connection, version).unwrap();
    connection
        .execute(
            "INSERT INTO registry_metadata VALUES (1,?1,randomblob(16))",
            [version],
        )
        .unwrap();
    connection
        .execute("INSERT INTO host_settings(singleton) VALUES (1)", [])
        .unwrap();
}

#[cfg(test)]
mod tests;
