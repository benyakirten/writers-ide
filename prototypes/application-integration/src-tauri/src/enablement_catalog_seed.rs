//! Raw SQL is confined to preparation of a closed, freshly initialized fixture.
use super::*;
use rusqlite::{params, Connection, OpenFlags};

pub(super) fn seed(path: &Path, limits: RegistryLimits) -> Result<(), String> {
    limits.validate().map_err(|e| e.to_string())?;
    let (verified, manifest) = acquire()?;
    // Recheck the caller's possibly tighter budgets without increasing fixture limits.
    let record = verified
        .integrity_record(&limits.integrity)
        .map_err(|e| e.to_string())?;
    PreparedArtifact::from_verified(&verified, Path::new("unused-closed-fixture"), &limits)
        .map_err(|e| e.to_string())?;
    let mut connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| e.to_string())?;
    connection
        .execute_batch("PRAGMA foreign_keys=ON;")
        .map_err(|e| e.to_string())?;
    let transaction = connection
        .transaction_with_behavior(rusqlite::TransactionBehavior::Exclusive)
        .map_err(|e| e.to_string())?;
    populate(&transaction, &manifest, &record, &limits).map_err(|e| e.to_string())?;
    transaction.commit().map_err(|e| e.to_string())?;
    connection.close().map_err(|(_, e)| e.to_string())
}
fn populate(
    c: &Connection,
    manifest: &PackageManifest,
    record: &IntegrityRecord,
    limits: &RegistryLimits,
) -> Result<(), String> {
    let version: i64 = c
        .query_row(
            "SELECT schema_version FROM registry_metadata WHERE singleton=1",
            [],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if version != crate::plugin_registry::schema::VERSION {
        return Err("enablement seed requires the initialized current schema".into());
    }
    let mut query = c
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'")
        .map_err(|e| e.to_string())?;
    let tables = query
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    for table in &tables {
        if matches!(
            table.as_str(),
            "registry_metadata" | "host_settings" | "native_permissions"
        ) {
            continue;
        }
        let count: i64 = c
            .query_row(
                &format!("SELECT count(*) FROM \"{}\"", table.replace('"', "\"\"")),
                [],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if count != 0 {
            return Err("enablement seed refuses a nonempty registry".into());
        }
    }
    let fresh: bool = c.query_row("SELECT enablement_review_revision=0 AND command_resource_revision=0 AND permission_mode='secure' AND blocked_activation_policy='automatic' FROM host_settings WHERE singleton=1", [], |row| row.get(0))
        .map_err(|e| e.to_string())?;
    if !fresh {
        return Err("enablement seed requires fresh host settings".into());
    }
    insert(c, manifest, record).map_err(|e| e.to_string())?;
    check_budget(c, &tables, limits)?;
    let foreign_key_error = c
        .prepare("PRAGMA foreign_key_check")
        .map_err(|e| e.to_string())?
        .exists([])
        .map_err(|e| e.to_string())?;
    if foreign_key_error {
        return Err("seed foreign key validation failed".into());
    }
    Ok(())
}
fn insert(
    c: &Connection,
    manifest: &PackageManifest,
    record: &IntegrityRecord,
) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO packages(id,namespace,name,installation_revision) VALUES(1,?1,?2,1)",
        params![manifest.package.namespace, manifest.package.name],
    )?;
    c.execute(
        "INSERT INTO package_version_history VALUES(1,?1,?2,?3)",
        params![VERSION, FINGERPRINT_SCHEME, record.fingerprint().as_slice()],
    )?;
    c.execute(
        "INSERT INTO accepted_artifacts VALUES(?1,1,?2,1,?3,?4,?5)",
        params![
            ARTIFACT_ID.0.as_slice(),
            VERSION,
            STORAGE_LAYOUT,
            manifest.package.display_name,
            manifest.package.description
        ],
    )?;
    for entry in record.entries() {
        c.execute(
            "INSERT INTO artifact_files VALUES(?1,?2,?3,?4)",
            params![
                ARTIFACT_ID.0.as_slice(),
                entry.path,
                entry.byte_length as i64,
                entry.sha256.as_slice()
            ],
        )?;
    }
    for (index, component) in manifest.components.iter().enumerate() {
        let id = index as i64 + 1;
        c.execute(
            "INSERT INTO components(id,package_id,local_id) VALUES(?1,1,?2)",
            params![id, component.id],
        )?;
        let scope = scope_sql(component.activation_scope);
        c.execute(
            "INSERT INTO artifact_components VALUES(?1,?2,?3,?4,'frontend',?5,?6)",
            params![
                ARTIFACT_ID.0.as_slice(),
                id,
                component.display_name,
                component.description,
                scope,
                component.default_enabled
            ],
        )?;
        for permission in &component.permissions {
            let native = native_permission(permission);
            let (operation, resource) = native.sql();
            c.execute(
                "INSERT INTO artifact_component_permissions VALUES(?1,?2,?3,?4)",
                params![ARTIFACT_ID.0.as_slice(), id, operation, resource],
            )?;
        }
        // These are explicit developer-reviewed baselines, not startup acknowledgements.
        // The unreviewed case remains blocked even with an acknowledgement record.
        if component.id != "unreviewed" {
            c.execute(
                "INSERT INTO component_scope_state VALUES(?1,?2,1)",
                params![id, scope],
            )?;
        } else {
            c.execute("INSERT INTO component_scope_acknowledgements VALUES(?1,1,?2,'initial',NULL,NULL,?3)",
                params![id, VERSION, scope])?;
        }
        // Explicit runnable defaults; blocked declarations retain Unconfigured.
        if TRUSTED_ENTRIES
            .iter()
            .any(|(local, _)| *local == component.id)
        {
            c.execute(
                "INSERT INTO component_enablement_defaults VALUES(?1,1)",
                [id],
            )?;
        }
    }
    for permission in &manifest.package.permissions {
        let (operation, resource) = native_permission(permission).sql();
        c.execute(
            "INSERT INTO artifact_package_permissions VALUES(?1,?2,?3)",
            params![ARTIFACT_ID.0.as_slice(), operation, resource],
        )?;
    }
    c.execute(
        "INSERT INTO package_installation_state(package_id,selected_artifact_id) VALUES(1,?1)",
        [ARTIFACT_ID.0.as_slice()],
    )?;
    for (id, name) in [(1, "Project A"), (2, "Project B"), (3, "Unopened project")] {
        // Inert fixture associations, never decoded as real native project locations.
        c.execute(
            "INSERT INTO project_registrations VALUES(?1,?2,'fixture',?3,'fixture',?3,1)",
            params![id, name, format!("enablement-project-{id}").as_bytes()],
        )?;
    }
    c.execute_batch(
        "INSERT INTO project_component_overrides VALUES(2,2,0);
        INSERT INTO project_component_overrides VALUES(3,3,1);",
    )?;
    Ok(())
}
fn native_permission(permission: &plugin_manifest::model::Permission) -> NativePermission {
    use plugin_manifest::model::PermissionOperation;
    match permission.operation {
        PermissionOperation::ProjectFilesList => NativePermission::ProjectFilesList,
        PermissionOperation::ProjectFilesRead => NativePermission::ProjectFilesRead,
        PermissionOperation::ExternalOpen => NativePermission::ExternalOpen,
    }
}
fn check_budget(c: &Connection, tables: &[String], limits: &RegistryLimits) -> Result<(), String> {
    let mut rows = 0usize;
    let mut bytes = 0usize;
    for table in tables {
        let escaped = table.replace('"', "\"\"");
        let mut query = c
            .prepare(&format!("SELECT * FROM \"{escaped}\""))
            .map_err(|e| e.to_string())?;
        let columns = query.column_count();
        let mut records = query.query([]).map_err(|e| e.to_string())?;
        loop {
            let row = records.next().map_err(|e| e.to_string())?;
            let Some(row) = row else {
                break;
            };
            rows = rows.checked_add(1).ok_or("seed row overflow")?;
            for index in 0..columns {
                use rusqlite::types::ValueRef;
                let value = row.get_ref(index).map_err(|e| e.to_string())?;
                let size = match value {
                    ValueRef::Text(text) => {
                        if text.len() > limits.max_text_bytes {
                            return Err("seed text limit exceeded".into());
                        }
                        text.len()
                    }
                    ValueRef::Blob(blob) => blob.len(),
                    ValueRef::Integer(_) | ValueRef::Real(_) => 8,
                    ValueRef::Null => 0,
                };
                bytes = bytes.checked_add(size).ok_or("seed byte overflow")?;
            }
        }
    }
    if rows > limits.max_rows || bytes > limits.max_snapshot_bytes {
        return Err("seed registry budget exceeded".into());
    }
    // Location payloads are synthetic ASCII and at most this many bytes.
    if limits.max_location_bytes < "enablement-project-3".len() {
        return Err("seed location limit exceeded".into());
    }
    Ok(())
}
