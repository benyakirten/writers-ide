use super::super::bundled_model::*;
use super::*;

const COMPONENTS: [BundledComponent; 2] = [
    BundledComponent::EditorIntegration,
    BundledComponent::BasicMenu,
];

impl Store {
    pub(crate) fn ensure_bundled_configuration(&mut self) -> Result<BundledConfigurationResult> {
        let association = Arc::clone(&self.enablement_association);
        self.mutate(move |tx, limits| {
            validation::bounds(tx, limits)?;
            let initialized = configuration(tx)?.is_none();
            if initialized {
                let mut ids = [0_i64; 2];
                for (index, component) in COMPONENTS.iter().enumerate() {
                    tx.execute("INSERT INTO packages(namespace,name) VALUES('writers-ide',?1)", [component.package_name()])?;
                    let package = tx.last_insert_rowid();
                    tx.execute("INSERT INTO components(package_id,local_id) VALUES(?1,?2)", params![package, component.local_id()])?;
                    let id = tx.last_insert_rowid();
                    tx.execute("INSERT INTO component_enablement_defaults(component_id,enabled) VALUES(?1,1)", [id])?;
                    ids[index] = id;
                }
                tx.execute("INSERT INTO bundled_catalog_state(singleton,catalog_id,editor_component_id,menu_component_id) VALUES(1,?1,?2,?3)", params![BundledCatalogId::V1.as_str(), ids[0], ids[1]])?;
            }
            validation::bounds(tx, limits)?;
            let mut snapshot = read(tx, limits, &association)?
                .ok_or_else(|| corrupt("bundled initialization did not create configuration"))?;
            snapshot.stamp = EnablementStamp::new(&association, enablement::read_revision(tx)?.next()?);
            Ok(BundledConfigurationResult { initialized, snapshot })
        })
    }

    pub(crate) fn read_bundled_choices(&mut self) -> Result<Option<BundledChoicesSnapshot>> {
        self.ensure_available()?;
        let association = Arc::clone(&self.enablement_association);
        let result = (|| {
            let tx = self.connection.transaction()?;
            let snapshot = read(&tx, &self.limits, &association)?;
            tx.commit()?;
            Ok(snapshot)
        })();
        self.record_live_result(result)
    }

    pub(crate) fn read_bundled_management(&mut self) -> Result<Option<BundledManagementRead>> {
        self.ensure_available()?;
        let association = Arc::clone(&self.enablement_association);
        let result = (|| {
            let tx = self.connection.transaction()?;
            validation::bounds(&tx, &self.limits)?;
            read_settings(&tx)?;
            let blocked_activation_policy = enablement::policy(&tx)?;
            // Validate settings even when the bundled catalog is unconfigured.
            enablement::read_revision(&tx)?;
            let snapshot = read_choices(&tx, &association)?;
            let management = snapshot.map(|choices| BundledManagementRead {
                choices,
                blocked_activation_policy,
            });
            tx.commit()?;
            Ok(management)
        })();
        self.record_live_result(result)
    }

    pub(crate) fn apply_bundled_choice_batch(
        &mut self,
        stamp: EnablementStamp,
        edits: Vec<BundledChoiceEdit>,
    ) -> Result<BundledChoiceBatchResult> {
        self.ensure_available()?;
        validate_bundled_choice_batch(&edits)?;
        let association = Arc::clone(&self.enablement_association);
        self.mutate(move |tx, limits| {
            let current = enablement::read_revision(tx)?;
            stamp.check(&association, current)?;
            validation::bounds(tx, limits)?;
            let (ids, choices) = configuration(tx)?
                .ok_or_else(|| RegistryError::Conflict("bundled catalog is unconfigured".into()))?;
            for edit in &edits {
                let index = component_index(edit.component);
                if choices[index] != edit.expected {
                    return Err(RegistryError::Conflict("bundled choice changed".into()));
                }
            }
            let next = current.next()?;
            for edit in &edits {
                tx.execute(
                    "UPDATE component_enablement_defaults SET enabled=?1 WHERE component_id=?2",
                    params![edit.enabled, ids[component_index(edit.component)]],
                )?;
            }
            validation::bounds(tx, limits)?;
            Ok(BundledChoiceBatchResult {
                stamp: EnablementStamp::new(&association, next),
                edits,
            })
        })
    }
}

fn component_index(component: BundledComponent) -> usize {
    match component {
        BundledComponent::EditorIntegration => 0,
        BundledComponent::BasicMenu => 1,
    }
}

fn read(
    c: &Connection,
    limits: &RegistryLimits,
    association: &Arc<()>,
) -> Result<Option<BundledChoicesSnapshot>> {
    validation::bounds(c, limits)?;
    read_choices(c, association)
}

fn read_choices(c: &Connection, association: &Arc<()>) -> Result<Option<BundledChoicesSnapshot>> {
    let Some((_, choices)) = configuration(c)? else {
        return Ok(None);
    };
    let namespace = c.query_row(
        "SELECT identity_namespace FROM registry_metadata WHERE singleton=1",
        [],
        |row| {
            let value = row.get_ref(0)?.as_blob()?;
            <[u8; 16]>::try_from(value).map_err(|_| rusqlite::Error::InvalidQuery)
        },
    )?;
    Ok(Some(BundledChoicesSnapshot {
        namespace,
        catalog: BundledCatalogId::V1,
        stamp: EnablementStamp::new(association, enablement::read_revision(c)?),
        editor_enabled: choices[0],
        menu_enabled: choices[1],
    }))
}

pub(super) fn reserved_name(canonical: &str) -> bool {
    matches!(
        canonical,
        "@writers-ide/word-processing" | "@writers-ide/basic-menu"
    )
}

pub(super) fn reject_reserved_package(c: &Connection, package: PackageId) -> Result<()> {
    let reserved: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM packages WHERE id=?1 AND namespace='writers-ide' AND name IN ('word-processing','basic-menu'))", [package.0], |r| r.get(0))?;
    if reserved {
        return Err(RegistryError::Conflict(
            "reserved bundled package cannot use installed mutations".into(),
        ));
    }
    Ok(())
}

/// Caller must charge whole-registry bounds before decoding. The only collections
/// here are fixed-size; stored names and catalog text are compared inside SQLite.
pub(super) fn configuration(c: &Connection) -> Result<Option<([i64; 2], [bool; 2])>> {
    super::super::bundled_catalog::validate()?;
    let row = c.query_row("SELECT singleton=1 AND catalog_id=?1,editor_component_id,menu_component_id FROM bundled_catalog_state", [BundledCatalogId::V1.as_str()], |r| Ok((r.get::<_, bool>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))).optional()?;
    let Some((supported, editor, menu)) = row else {
        let reserved: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM packages WHERE namespace='writers-ide' AND name IN ('word-processing','basic-menu'))", [], |r| r.get(0))?;
        if reserved {
            return Err(RegistryError::Conflict(
                "reserved package exists without bundled ownership".into(),
            ));
        }
        return Ok(None);
    };
    let count: i64 = c.query_row("SELECT count(*) FROM bundled_catalog_state", [], |r| {
        r.get(0)
    })?;
    if !supported || count != 1 || editor == menu {
        return Err(corrupt("unsupported bundled catalog membership"));
    }
    let ids = [editor, menu];
    let mut choices = [false; 2];
    for (index, component) in COMPONENTS.iter().enumerate() {
        let id = ids[index];
        let package: Option<i64> = c.query_row("SELECT p.id FROM components c JOIN packages p ON p.id=c.package_id WHERE c.id=?1 AND p.namespace='writers-ide' AND p.name=?2 AND c.local_id=?3", params![id, component.package_name(), component.local_id()], |r| r.get(0)).optional()?;
        let package = package.ok_or_else(|| corrupt("bundled component identity mismatch"))?;
        let component_count: i64 = c.query_row(
            "SELECT count(*) FROM components WHERE package_id=?1",
            [package],
            |r| r.get(0),
        )?;
        if component_count != 1 {
            return Err(corrupt("extra bundled package components"));
        }
        for table in [
            "package_version_history",
            "accepted_artifacts",
            "package_installation_state",
        ] {
            let exists: bool = c.query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE package_id=?1)"),
                [package],
                |r| r.get(0),
            )?;
            if exists {
                return Err(corrupt("bundled package has installed state"));
            }
        }
        for table in [
            "artifact_components",
            "artifact_component_permissions",
            "project_component_overrides",
            "component_scope_state",
            "component_scope_acknowledgements",
            "permission_approvals",
            "permission_denials",
            "recovered_permission_approvals",
        ] {
            let exists: bool = c.query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE component_id=?1)"),
                [id],
                |r| r.get(0),
            )?;
            if exists {
                return Err(corrupt(
                    "bundled component has installed scope or permission state",
                ));
            }
        }
        let choice: Option<i64> = c
            .query_row(
                "SELECT enabled FROM component_enablement_defaults WHERE component_id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        choices[index] = match choice {
            Some(0) => false,
            Some(1) => true,
            _ => return Err(corrupt("missing or invalid bundled choice")),
        };
    }
    Ok(Some((ids, choices)))
}

#[cfg(test)]
#[path = "bundled_tests.rs"]
mod tests;
