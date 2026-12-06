use super::*;
use rusqlite::{types::ValueRef, Row};
use std::{collections::BTreeSet, sync::Arc};

const MAX_PACKAGES: usize = 4;
const MAX_COMPONENTS: usize = 8;
const MAX_PROJECTS: usize = 4;
const MAX_OVERRIDES: usize = 32;
const MAX_ROWS: usize = 1024;
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_BATCH: usize = 40;

fn limit(what: &str) -> RegistryError {
    RegistryError::LimitExceeded(format!("enablement {what}"))
}

// Charge logical field payload, not Rust allocation sizes. Enums, booleans and
// Option tags use one byte; integer identities/revisions use eight bytes.
struct Budget {
    rows: usize,
    bytes: usize,
    text_limit: usize,
}
impl Budget {
    fn new(limits: &RegistryLimits) -> Self {
        Self {
            rows: 0,
            bytes: 0,
            text_limit: limits.max_text_bytes,
        }
    }
    fn reserve(&mut self, rows: usize, bytes: usize) -> Result<()> {
        let next_rows = self.rows.checked_add(rows).ok_or_else(|| limit("rows"))?;
        let next_bytes = self
            .bytes
            .checked_add(bytes)
            .ok_or_else(|| limit("payload"))?;
        if next_rows > MAX_ROWS || next_bytes > MAX_BYTES {
            return Err(limit("snapshot budget"));
        }
        self.rows = next_rows;
        self.bytes = next_bytes;
        Ok(())
    }
    fn text(&mut self, row: &Row<'_>, index: usize) -> Result<String> {
        let value = bounded_text(row, index, self.text_limit)?;
        self.reserve(0, value.len())?;
        Ok(value.to_owned())
    }
}
fn bounded_text<'a>(row: &'a Row<'_>, index: usize, maximum: usize) -> Result<&'a str> {
    match row.get_ref(index)? {
        ValueRef::Text(bytes) => {
            if bytes.len() > maximum {
                return Err(limit("stored text"));
            }
            std::str::from_utf8(bytes).map_err(|_| corrupt("invalid enablement UTF-8"))
        }
        _ => Err(corrupt("invalid enablement text type")),
    }
}
fn fixed_blob<const N: usize>(row: &Row<'_>, index: usize) -> Result<[u8; N]> {
    match row.get_ref(index)? {
        ValueRef::Blob(bytes) => bytes
            .try_into()
            .map_err(|_| corrupt("enablement blob length")),
        _ => Err(corrupt("invalid enablement blob type")),
    }
}
fn integer(row: &Row<'_>, index: usize) -> Result<i64> {
    match row.get_ref(index)? {
        ValueRef::Integer(value) => Ok(value),
        _ => Err(corrupt("invalid enablement integer type")),
    }
}
fn boolean(row: &Row<'_>, index: usize) -> Result<bool> {
    match integer(row, index)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(corrupt("invalid enablement boolean")),
    }
}

pub(super) fn read_revision(c: &Connection) -> Result<EnablementRevision> {
    let value = c
        .query_row(
            "SELECT enablement_review_revision FROM host_settings WHERE singleton=1",
            [],
            |row| Ok(integer(row, 0)),
        )
        .optional()?
        .ok_or_else(|| corrupt("missing enablement revision"))??;
    EnablementRevision::new(value).map_err(|_| corrupt("invalid enablement revision"))
}
pub(super) fn advance_revision(c: &Connection) -> Result<()> {
    let revision = read_revision(c)?.next()?;
    let changed = c.execute(
        "UPDATE host_settings SET enablement_review_revision=?1 WHERE singleton=1",
        [revision.value()],
    )?;
    if changed != 1 {
        return Err(corrupt("missing enablement revision"));
    }
    Ok(())
}
pub(super) fn policy(c: &Connection) -> Result<BlockedActivationPolicy> {
    c.query_row(
        "SELECT blocked_activation_policy FROM host_settings WHERE singleton=1",
        [],
        |row| Ok(bounded_text(row, 0, 9).and_then(BlockedActivationPolicy::parse)),
    )
    .optional()?
    .ok_or_else(|| corrupt("missing blocked activation policy"))?
}

impl Store {
    pub(crate) fn read_enablement(&mut self) -> Result<EnablementSnapshot> {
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
    pub(crate) fn apply_enablement_batch(
        &mut self,
        stamp: EnablementStamp,
        edits: Vec<EnablementEdit>,
    ) -> Result<EnablementBatchResult> {
        self.ensure_available()?;
        if edits.is_empty() {
            return Err(RegistryError::InvalidInput("empty enablement batch".into()));
        }
        if edits.len() > MAX_BATCH {
            return Err(limit("batch edits"));
        }
        let association = Arc::clone(&self.enablement_association);
        self.mutate(move |tx, limits| {
            let current = read_revision(tx)?;
            stamp.check(&association, current)?;
            let mut keys = BTreeSet::new();
            for edit in &edits {
                if !keys.insert((edit.component, edit.project)) {
                    return Err(RegistryError::InvalidInput(
                        "duplicate enablement scope key".into(),
                    ));
                }
                validate_edit(tx, edit, limits)?;
            }
            let next = current.next()?;
            for edit in &edits {
                save_edit(tx, edit)?;
            }
            validation::bounds(tx, limits)?;
            // The shared mutation boundary advances once, after this callback.
            Ok(EnablementBatchResult {
                stamp: EnablementStamp::new(&association, next),
                edits,
            })
        })
    }
    pub(crate) fn set_blocked_activation_policy(
        &mut self,
        stamp: EnablementStamp,
        expected: BlockedActivationPolicy,
        desired: BlockedActivationPolicy,
    ) -> Result<BlockedActivationPolicyResult> {
        self.ensure_available()?;
        let association = Arc::clone(&self.enablement_association);
        self.mutate(move |tx, limits| {
            let current = read_revision(tx)?;
            stamp.check(&association, current)?;
            if policy(tx)? != expected {
                return Err(RegistryError::Conflict(
                    "blocked activation policy changed".into(),
                ));
            }
            let next = current.next()?;
            let changed = tx.execute(
                "UPDATE host_settings SET blocked_activation_policy=?1 WHERE singleton=1",
                [desired.sql()],
            )?;
            if changed != 1 {
                return Err(corrupt("missing blocked activation policy"));
            }
            validation::bounds(tx, limits)?;
            Ok(BlockedActivationPolicyResult {
                stamp: EnablementStamp::new(&association, next),
                policy: desired,
            })
        })
    }
}

fn validate_edit(c: &Connection, edit: &EnablementEdit, limits: &RegistryLimits) -> Result<()> {
    bundled::reject_reserved_package(c, edit.package)?;
    let scope = c.query_row("SELECT ac.activation_scope FROM package_installation_state s JOIN accepted_artifacts a ON a.id=s.selected_artifact_id AND a.package_id=s.package_id JOIN artifact_components ac ON ac.artifact_id=a.id JOIN components component ON component.id=ac.component_id AND component.package_id=a.package_id WHERE s.package_id=?1 AND a.id=?2 AND component.id=?3", params![edit.package.0, edit.target.0.as_slice(), edit.component.0], |row| {
        Ok(bounded_text(row, 0, limits.max_text_bytes).and_then(parse_scope))
    }).optional()?.ok_or_else(|| RegistryError::Conflict("enablement target is not an exact selected declaration".into()))??;
    if let Some(project) = edit.project {
        if scope != ActivationScope::Project {
            return Err(RegistryError::InvalidInput(
                "application component cannot have a project override".into(),
            ));
        }
        let exists: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_registrations WHERE id=?1)",
            [project.0],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(RegistryError::NotFound("project registration".into()));
        }
    } else if edit.enabled.is_none() {
        return Err(RegistryError::InvalidInput(
            "application choice cannot be unconfigured".into(),
        ));
    }
    if raw_choice(c, edit.component, edit.project)? != edit.expected {
        return Err(RegistryError::Conflict(
            "raw enablement choice changed".into(),
        ));
    }
    Ok(())
}
fn raw_choice(
    c: &Connection,
    component: ComponentId,
    project: Option<ProjectId>,
) -> Result<Option<bool>> {
    let value = match project {
        Some(project) => c.query_row("SELECT enabled FROM project_component_overrides WHERE component_id=?1 AND project_registration_id=?2", params![component.0, project.0], |row| Ok(boolean(row, 0))).optional()?,
        None => c.query_row("SELECT enabled FROM component_enablement_defaults WHERE component_id=?1", [component.0], |row| Ok(boolean(row, 0))).optional()?,
    };
    value.transpose()
}
fn save_edit(c: &Connection, edit: &EnablementEdit) -> Result<()> {
    match (edit.project, edit.enabled) {
        (Some(project), Some(enabled)) => {
            c.execute("INSERT INTO project_component_overrides(project_registration_id,component_id,enabled) VALUES(?1,?2,?3) ON CONFLICT(project_registration_id,component_id) DO UPDATE SET enabled=excluded.enabled", params![project.0, edit.component.0, enabled])?;
        }
        (Some(project), None) => {
            c.execute("DELETE FROM project_component_overrides WHERE project_registration_id=?1 AND component_id=?2", params![project.0, edit.component.0])?;
        }
        (None, Some(enabled)) => {
            c.execute("INSERT INTO component_enablement_defaults(component_id,enabled) VALUES(?1,?2) ON CONFLICT(component_id) DO UPDATE SET enabled=excluded.enabled", params![edit.component.0, enabled])?;
        }
        (None, None) => {
            return Err(RegistryError::InvalidInput(
                "application choice cannot be unconfigured".into(),
            ))
        }
    }
    Ok(())
}

fn read(
    c: &Connection,
    limits: &RegistryLimits,
    association: &Arc<()>,
) -> Result<EnablementSnapshot> {
    // Projection caps do not bound retained, unselected registry records. Check
    // the existing scalar population/payload budgets before querying the slice.
    validation::bounds(c, limits)?;
    check_selected_relations(c)?;
    let mut budget = Budget::new(limits);
    budget.reserve(0, 16 + 8 + 1 + 1)?;
    let revision = read_revision(c)?;
    let namespace = c
        .query_row(
            "SELECT identity_namespace FROM registry_metadata WHERE singleton=1",
            [],
            |row| Ok(fixed_blob::<16>(row, 0)),
        )
        .optional()?
        .ok_or_else(|| corrupt("missing registry namespace"))??;
    let permission_mode = c
        .query_row(
            "SELECT permission_mode FROM host_settings WHERE singleton=1",
            [],
            |row| {
                Ok(bounded_text(row, 0, 6).and_then(|value| match value {
                    "secure" => Ok(PermissionMode::Secure),
                    "trust" => Ok(PermissionMode::Trust),
                    _ => Err(corrupt("invalid permission mode")),
                }))
            },
        )
        .optional()?
        .ok_or_else(|| corrupt("missing permission mode"))??;
    let blocked_activation_policy = policy(c)?;
    let projects = read_projects(c, namespace, &mut budget)?;
    let mut query = c.prepare("SELECT p.canonical_id,a.package_id,a.id,a.version,h.fingerprint FROM package_installation_state s JOIN packages p ON p.id=s.package_id JOIN accepted_artifacts a ON a.id=s.selected_artifact_id AND a.package_id=p.id JOIN package_version_history h ON h.package_id=a.package_id AND h.version=a.version ORDER BY p.id LIMIT 5")?;
    let mut rows = query.query([])?;
    let mut packages = Vec::new();
    let mut component_count = 0;
    let mut override_count = 0;
    loop {
        let row = rows.next()?;
        let Some(row) = row else {
            break;
        };
        if packages.len() == MAX_PACKAGES {
            return Err(limit("selected packages"));
        }
        budget.reserve(1, 8 + 16 + 32)?;
        let canonical_id = budget.text(row, 0)?;
        let artifact = ArtifactFacts {
            package: PackageId(integer(row, 1)?),
            id: ArtifactId(fixed_blob(row, 2)?),
            version: budget.text(row, 3)?,
            fingerprint: fixed_blob(row, 4)?,
        };
        let components = read_components(
            c,
            &artifact,
            &projects,
            &mut budget,
            &mut component_count,
            &mut override_count,
        )?;
        packages.push(EnablementPackage {
            canonical_id,
            artifact,
            components,
        });
    }
    Ok(EnablementSnapshot {
        namespace,
        stamp: EnablementStamp::new(association, revision),
        packages,
        projects,
        permission_mode,
        blocked_activation_policy,
    })
}
// Inner projection joins must not silently omit selected records when a live
// database has lost a referenced row or an artifact/component ownership link.
// These scalar checks do not reconstruct file sets or materialize integrity data.
fn check_selected_relations(c: &Connection) -> Result<()> {
    let missing: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM package_installation_state s
         LEFT JOIN packages p ON p.id=s.package_id
         LEFT JOIN accepted_artifacts a ON a.id=s.selected_artifact_id
         LEFT JOIN package_version_history h ON h.package_id=a.package_id AND h.version=a.version
         WHERE s.selected_artifact_id IS NOT NULL AND
         (p.id IS NULL OR a.id IS NULL OR a.package_id<>s.package_id OR h.package_id IS NULL
          OR EXISTS(SELECT 1 FROM artifact_components ac
                    LEFT JOIN components component ON component.id=ac.component_id
                    WHERE ac.artifact_id=s.selected_artifact_id
                    AND (component.id IS NULL OR component.package_id<>s.package_id))))",
        [],
        |row| row.get(0),
    )?;
    if missing {
        return Err(corrupt(
            "selected enablement relationship is missing or has the wrong owner",
        ));
    }
    Ok(())
}

fn read_projects(
    c: &Connection,
    namespace: [u8; 16],
    budget: &mut Budget,
) -> Result<Vec<EnablementProject>> {
    let mut query =
        c.prepare("SELECT id,display_name FROM project_registrations ORDER BY id LIMIT 5")?;
    let mut rows = query.query([])?;
    let mut projects = Vec::new();
    loop {
        let row = rows.next()?;
        let Some(row) = row else {
            break;
        };
        if projects.len() == MAX_PROJECTS {
            return Err(limit("project registrations"));
        }
        budget.reserve(1, 8 + 16 + 8)?;
        let id = ProjectId(integer(row, 0)?);
        projects.push(EnablementProject {
            id,
            public_id: PublicProjectId::new(namespace, id),
            display_name: budget.text(row, 1)?,
        });
    }
    Ok(projects)
}
fn read_components(
    c: &Connection,
    artifact: &ArtifactFacts,
    projects: &[EnablementProject],
    budget: &mut Budget,
    component_count: &mut usize,
    override_count: &mut usize,
) -> Result<Vec<EnablementComponent>> {
    let remaining = MAX_COMPONENTS - *component_count;
    let mut query = c.prepare("SELECT ac.component_id,component.local_id,ac.activation_scope FROM artifact_components ac JOIN components component ON component.id=ac.component_id AND component.package_id=?2 WHERE ac.artifact_id=?1 ORDER BY component.id LIMIT ?3")?;
    let mut rows = query.query(params![
        artifact.id.0.as_slice(),
        artifact.package.0,
        remaining as i64 + 1
    ])?;
    let mut components = Vec::new();
    loop {
        let row = rows.next()?;
        let Some(row) = row else {
            break;
        };
        if *component_count == MAX_COMPONENTS {
            return Err(limit("selected components"));
        }
        *component_count += 1;
        // Component, raw application-choice record, and optional-field tags.
        budget.reserve(2, 8 + 1 + 1 + 1 + 1 + 1)?;
        let id = ComponentId(integer(row, 0)?);
        let local_id = budget.text(row, 1)?;
        let scope = parse_scope(bounded_text(row, 2, budget.text_limit)?)?;
        let application_choice = raw_choice(c, id, None)?;
        if application_choice.is_some() {
            budget.reserve(0, 1)?;
        }
        let baseline = read_baseline(c, id, budget)?;
        let blocker = scope_blocker(scope, baseline.as_ref());
        if blocker.is_some() {
            budget.reserve(0, 1)?;
        }
        let acknowledgement =
            read_acknowledgement(c, artifact, id, scope, baseline.as_ref(), budget)?;
        let requirements = read_requirements(c, artifact.id, id, budget)?;
        let project_overrides = if scope == ActivationScope::Project {
            let expanded = override_count
                .checked_add(projects.len())
                .ok_or_else(|| limit("overrides"))?;
            if expanded > MAX_OVERRIDES {
                return Err(limit("overrides"));
            }
            // Reserve the entire expansion before allocating any of it.
            budget.reserve(projects.len(), projects.len() * (8 + 1))?;
            *override_count = expanded;
            let mut overrides = Vec::with_capacity(projects.len());
            for project in projects {
                let enabled = raw_choice(c, id, Some(project.id))?;
                if enabled.is_some() {
                    budget.reserve(0, 1)?;
                }
                overrides.push(EnablementOverride {
                    project: project.id,
                    enabled,
                });
            }
            overrides
        } else {
            Vec::new()
        };
        let coverage_count = if scope == ActivationScope::Project {
            1 + projects.len()
        } else {
            1
        };
        let decision_count = requirements.len() * coverage_count;
        // Reserve every expanded record before allocating the collection. Charge
        // present variant payloads as each fixed-size decision is acquired.
        budget.reserve(decision_count, decision_count * (8 + 1 + 1 + 1 + 1 + 1))?;
        let mut decisions = Vec::with_capacity(decision_count);
        for permission in &requirements {
            decisions.push(read_decision(
                c,
                DecisionKey {
                    component: id,
                    permission: *permission,
                    coverage: Coverage::Application,
                },
                budget,
            )?);
            if scope == ActivationScope::Project {
                for project in projects {
                    decisions.push(read_decision(
                        c,
                        DecisionKey {
                            component: id,
                            permission: *permission,
                            coverage: Coverage::Project(project.id),
                        },
                        budget,
                    )?);
                }
            }
        }
        components.push(EnablementComponent {
            id,
            local_id,
            scope,
            requirements,
            application_choice,
            project_overrides,
            baseline,
            blocker,
            acknowledgement,
            decisions,
        });
    }
    if components.is_empty() {
        return Err(corrupt("selected artifact has no components"));
    }
    Ok(components)
}
fn read_baseline(
    c: &Connection,
    component: ComponentId,
    budget: &mut Budget,
) -> Result<Option<ScopeBaseline>> {
    c.query_row("SELECT last_reviewed_scope,scope_revision FROM component_scope_state WHERE component_id=?1", [component.0], |row| {
        Ok((|| {
            budget.reserve(1, 1 + 8)?;
            let scope = parse_scope(bounded_text(row, 0, budget.text_limit)?)?;
            let revision = integer(row, 1)?;
            if revision < 1 { return Err(corrupt("invalid scope baseline revision")); }
            Ok(ScopeBaseline { scope, revision: Revision(revision) })
        })())
    }).optional()?.transpose()
}
fn read_acknowledgement(
    c: &Connection,
    artifact: &ArtifactFacts,
    component: ComponentId,
    scope: ActivationScope,
    baseline: Option<&ScopeBaseline>,
    budget: &mut Budget,
) -> Result<Option<ScopeAcknowledgement>> {
    let kind = if baseline.is_some() {
        "scope-change"
    } else {
        "initial"
    };
    let previous = baseline.map(|b| scope_sql(b.scope));
    let revision = baseline.map(|b| b.revision.0);
    c.query_row("SELECT target_version FROM component_scope_acknowledgements WHERE component_id=?1 AND target_version=?2 AND target_scope=?3 AND review_kind=?4 AND previous_scope IS ?5 AND expected_scope_revision IS ?6", params![component.0, artifact.version, scope_sql(scope), kind, previous, revision], |row| {
        Ok((|| {
            budget.reserve(1, 8 + 1 + 1)?;
            if baseline.is_some() { budget.reserve(1, 1 + 8)?; }
            Ok(ScopeAcknowledgement { component, target_version: budget.text(row, 0)?, target_scope: scope, baseline: baseline.cloned() })
        })())
    }).optional()?.transpose()
}
fn read_requirements(
    c: &Connection,
    artifact: ArtifactId,
    component: ComponentId,
    budget: &mut Budget,
) -> Result<Vec<NativePermission>> {
    let mut query = c.prepare("SELECT operation,resource FROM artifact_package_permissions WHERE artifact_id=?1 UNION SELECT operation,resource FROM artifact_component_permissions WHERE artifact_id=?1 AND component_id=?2 ORDER BY operation,resource LIMIT 4")?;
    let mut rows = query.query(params![artifact.0.as_slice(), component.0])?;
    let mut requirements = Vec::new();
    loop {
        let row = rows.next()?;
        let Some(row) = row else {
            break;
        };
        if requirements.len() == 3 {
            return Err(corrupt("too many native requirements"));
        }
        budget.reserve(1, 1)?;
        let permission = NativePermission::parse(
            bounded_text(row, 0, budget.text_limit)?,
            bounded_text(row, 1, budget.text_limit)?,
        )?;
        requirements.push(permission);
    }
    Ok(requirements)
}
fn read_decision(
    c: &Connection,
    key: DecisionKey,
    budget: &mut Budget,
) -> Result<PermissionDecision> {
    let (operation, resource) = key.permission.sql();
    let (scope, project) = key.coverage.sql();
    let args = params![key.component.0, operation, resource, scope, project];
    let predicate = "component_id=?1 AND operation=?2 AND resource=?3 AND coverage_scope=?4 AND project_registration_id IS ?5";
    let approval = c
        .query_row(
            &format!("SELECT source FROM permission_approvals WHERE {predicate}"),
            args,
            |row| {
                Ok(bounded_text(row, 0, 9).and_then(|value| match value {
                    "explicit" => Ok(ApprovalSource::Explicit),
                    "automatic" => Ok(ApprovalSource::Automatic),
                    _ => Err(corrupt("invalid approval source")),
                }))
            },
        )
        .optional()?
        .transpose()?;
    let denied: bool = c.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM permission_denials WHERE {predicate})"),
        args,
        |row| row.get(0),
    )?;
    let recovered = c.query_row(&format!("SELECT had_explicit_approval,had_automatic_approval FROM recovered_permission_approvals WHERE {predicate}"), args, |row| {
        Ok((|| -> Result<(bool, bool)> { Ok((boolean(row, 0)?, boolean(row, 1)?)) })())
    }).optional()?.transpose()?;
    let project_bytes = if matches!(key.coverage, Coverage::Project(_)) {
        8
    } else {
        0
    };
    let approval_bytes = usize::from(approval.is_some());
    let recovered_bytes = if recovered.is_some() { 2 } else { 0 };
    budget.reserve(0, project_bytes + approval_bytes + recovered_bytes)?;
    Ok(PermissionDecision {
        key,
        approval,
        denied,
        recovered,
    })
}

#[cfg(test)]
#[path = "enablement_tests.rs"]
mod tests;
