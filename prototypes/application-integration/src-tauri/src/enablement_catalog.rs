//! Closed B2 fixture adapter. This is not acceptance, publication or an external loader.
//! Package marker bytes do not prove the separately compiled callbacks' provenance.
use crate::plugin_integrity::{
    self, IntegrityEntry, IntegrityLimits, IntegrityRecord, VerifiedPackage,
};
use crate::plugin_manifest::{self, model::PackageManifest};
use crate::plugin_registry::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::result::Result;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[path = "enablement_catalog_seed.rs"]
mod seed_data;
#[path = "enablement_catalog_wire.rs"]
mod wire;

pub(crate) const CASE_ID: &str = "application-integration-enablement-b2-v1";
/// Frontend compiled entry tables pin this identity as well as PACKAGE_ID and entry paths.
pub(crate) const TRUSTED_CATALOG_ID: &str = "application-integration-enablement-b2-v1:1718103934b71d42ffb58ceff53f4252083911e4a6f27906b148c01d2234ee31";
pub(crate) const PACKAGE_ID: &str = "@enablement/fixture";
pub(crate) const ARTIFACT_ID: ArtifactId = ArtifactId([0xb2; 16]);
pub(crate) const VERSION: &str = "1.0.0";
const PROFILE: &str = "writers-ide.frontend/1";
/// Each frontend static import must match catalog ID, package, component and path.
/// This table promises only trusted fixture implementations, not byte-loaded code.
pub(crate) const TRUSTED_ENTRIES: [(&str, &str); 4] = [
    ("provider", "provider.js"),
    ("required", "required.js"),
    ("optional", "optional.js"),
    ("editor", "editor.js"),
];
const FILES: [(&str, &[u8]); 7] = [
    (
        "manifest.toml",
        include_bytes!("../../enablement-packages/fixture/manifest.toml"),
    ),
    (
        "provider.js",
        include_bytes!("../../enablement-packages/fixture/provider.js"),
    ),
    (
        "required.js",
        include_bytes!("../../enablement-packages/fixture/required.js"),
    ),
    (
        "optional.js",
        include_bytes!("../../enablement-packages/fixture/optional.js"),
    ),
    (
        "editor.js",
        include_bytes!("../../enablement-packages/fixture/editor.js"),
    ),
    (
        "blocked.js",
        include_bytes!("../../enablement-packages/fixture/blocked.js"),
    ),
    (
        "blocked.css",
        include_bytes!("../../enablement-packages/fixture/blocked.css"),
    ),
];

fn integrity_limits() -> IntegrityLimits {
    IntegrityLimits {
        max_files: 16,
        max_file_bytes: 4096,
        max_total_bytes: 65536,
        max_path_bytes: 256,
        max_depth: 8,
    }
}
fn source_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../enablement-packages/fixture")
}
fn trusted_record() -> Result<IntegrityRecord, String> {
    let entries = FILES.iter().map(|(path, bytes)| {
        Ok::<_, String>(IntegrityEntry {
            path: (*path).into(),
            byte_length: bytes.len() as u64,
            sha256: Sha256::digest(bytes).into(),
        })
    });
    IntegrityRecord::from_entries(1, entries, &integrity_limits()).map_err(|e| e.to_string())
}
fn acquire_at(path: &Path) -> Result<VerifiedPackage, String> {
    plugin_integrity::verify_package(path, &trusted_record()?, &integrity_limits())
        .map_err(|e| e.to_string())
}
fn acquire() -> Result<(VerifiedPackage, PackageManifest), String> {
    let verified = acquire_at(&source_path())?;
    let manifest = plugin_manifest::parse::parse_verified(&verified, &integrity_limits())
        .map_err(|e| e.to_string())?;
    if manifest.package.canonical_id() != PACKAGE_ID
        || manifest.package.version.to_string() != VERSION
    {
        return Err("compiled fixture identity mismatch".into());
    }
    Ok((verified, manifest))
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
pub(crate) fn fixture_catalog_id() -> Result<String, String> {
    let identity = format!("{CASE_ID}:{}", hex(&trusted_record()?.fingerprint()));
    if identity != TRUSTED_CATALOG_ID {
        return Err("compiled fixture bytes differ from the pinned catalog identity".into());
    }
    Ok(identity)
}

/// `path` is the existing, closed SQLite file initialized with the current schema,
/// not its parent, selector root or normal application data directory.
pub(crate) fn seed(path: &Path, limits: RegistryLimits) -> Result<(), String> {
    seed_data::seed(path, limits)
}

pub(crate) struct EnablementCatalog {
    pub planning: Value,
    pub trusted_catalog_id: String,
    pub durable: EnablementSnapshot,
    components: BTreeMap<(String, String), (PackageId, ArtifactId, EnablementComponent)>,
    projects: BTreeMap<String, (ProjectId, PublicProjectId)>,
}
pub(crate) struct CapturedCatalog {
    pub durable: EnablementSnapshot,
    pub planning: Value,
    pub catalog_id: String,
    mapping: EnablementCatalog,
}
impl CapturedCatalog {
    pub(crate) fn edits(
        &self,
        changes: &Value,
        request: &Value,
    ) -> Result<Vec<EnablementEdit>, String> {
        self.mapping.edits(changes, request)
    }
    pub(crate) fn project(&self, id: &str) -> Result<(ProjectId, PublicProjectId), String> {
        self.mapping.project(id)
    }
}

pub(crate) async fn capture(handle: &RegistryHandle) -> Result<CapturedCatalog, String> {
    let mapping = catalog(handle).await?;
    Ok(CapturedCatalog {
        durable: mapping.durable.clone(),
        planning: mapping.planning.clone(),
        catalog_id: mapping.trusted_catalog_id.clone(),
        mapping,
    })
}

pub(crate) async fn catalog(handle: &RegistryHandle) -> Result<EnablementCatalog, String> {
    let durable = handle.read_enablement().await.map_err(|e| e.to_string())?;
    // The fixture is tiny and strictly bounded. No candidate-generated trust record is used.
    let (verified, manifest) = acquire()?;
    check_selected(&durable, &manifest, &verified)?;
    let details = handle
        .package_details(durable.packages[0].artifact.package)
        .await
        .map_err(|e| e.to_string())?;
    check_declarations(&durable, &manifest, &details)?;
    // Details are a separate native read. Shared revision detects any intervening
    // mutation (including ABA/no-ops). The retained stamp comes from the first read.
    let after = handle.read_enablement().await.map_err(|e| e.to_string())?;
    if after.stamp.revision() != durable.stamp.revision() {
        return Err("durable catalog changed during capture".into());
    }
    project(durable, manifest, verified)
}

fn native_permission(permission: &plugin_manifest::model::Permission) -> NativePermission {
    use plugin_manifest::model::PermissionOperation;
    match permission.operation {
        PermissionOperation::ProjectFilesList => NativePermission::ProjectFilesList,
        PermissionOperation::ProjectFilesRead => NativePermission::ProjectFilesRead,
        PermissionOperation::ExternalOpen => NativePermission::ExternalOpen,
        PermissionOperation::ProjectContentRead => NativePermission::ProjectContentRead,
    }
}
fn native_requirements(
    manifest: &PackageManifest,
    component: &plugin_manifest::model::Component,
) -> Result<Vec<NativePermission>, String> {
    let mut permissions = manifest
        .effective_permissions(component)
        .iter()
        .map(native_permission)
        .collect::<Vec<_>>();
    permissions.sort();
    Ok(permissions)
}
fn check_selected(
    durable: &EnablementSnapshot,
    manifest: &PackageManifest,
    verified: &VerifiedPackage,
) -> Result<(), String> {
    if durable.packages.len() != 1 || durable.projects.len() != 3 {
        return Err("closed fixture selected package/registration population mismatch".into());
    }
    let package = &durable.packages[0];
    if package.canonical_id != PACKAGE_ID
        || package.artifact.id != ARTIFACT_ID
        || package.artifact.version != VERSION
        || package.artifact.fingerprint != verified.fingerprint()
    {
        return Err("selected artifact identity/version/fingerprint mismatch".into());
    }
    if package.components.len() != manifest.components.len() {
        return Err("selected component population mismatch".into());
    }
    let mut seen = BTreeSet::new();
    for component in &package.components {
        if !seen.insert(&component.local_id) {
            return Err("duplicate selected component".into());
        }
        let declaration = manifest
            .components
            .iter()
            .find(|item| item.id == component.local_id)
            .ok_or("selected component declaration mismatch")?;
        let requirements = native_requirements(manifest, declaration)?;
        let mut actual = component.requirements.clone();
        actual.sort();
        if component.scope != declaration.activation_scope || actual != requirements {
            return Err("selected scope/effective requirements mismatch".into());
        }
    }
    Ok(())
}
fn check_declarations(
    durable: &EnablementSnapshot,
    manifest: &PackageManifest,
    details: &PackageDetails,
) -> Result<(), String> {
    let selected = &durable.packages[0];
    if details.canonical_id != PACKAGE_ID
        || details
            .installation
            .pointers
            .as_ref()
            .and_then(|pointers| pointers.selected)
            != Some(ARTIFACT_ID)
    {
        return Err("selected declaration identity mismatch".into());
    }
    let artifact = details
        .artifacts
        .iter()
        .find(|artifact| artifact.facts.id == ARTIFACT_ID)
        .ok_or("missing selected declarations")?;
    if artifact.facts != selected.artifact
        || artifact.integrity != trusted_record()?
        || artifact.display_name != manifest.package.display_name
        || artifact.description != manifest.package.description
        || artifact.components.len() != manifest.components.len()
    {
        return Err("selected artifact declaration mismatch".into());
    }
    for declaration in &manifest.components {
        let component = artifact
            .components
            .iter()
            .find(|component| component.local_id == declaration.id)
            .ok_or("missing selected component declaration")?;
        let native = selected
            .components
            .iter()
            .find(|native| native.local_id == declaration.id)
            .ok_or("missing selected component")?;
        let mut requirements = component.requirements.clone();
        requirements.sort();
        if component.id != native.id
            || component.display_name != declaration.display_name
            || component.description != declaration.description
            || component.scope != declaration.activation_scope
            || component.default_enabled != declaration.default_enabled
            || requirements != native_requirements(manifest, declaration)?
        {
            return Err("selected component declaration mismatch".into());
        }
    }
    Ok(())
}
fn application_choice(choice: Option<bool>) -> &'static str {
    match choice {
        Some(true) => "enabled",
        Some(false) => "disabled",
        None => "unconfigured",
    }
}
fn project_choice(choice: Option<bool>) -> &'static str {
    match choice {
        Some(true) => "enabled",
        Some(false) => "disabled",
        None => "inherit",
    }
}
fn project(
    durable: EnablementSnapshot,
    manifest: PackageManifest,
    verified: VerifiedPackage,
) -> Result<EnablementCatalog, String> {
    let resolution = plugin_manifest::resolve::resolve(std::slice::from_ref(&manifest), &[PROFILE])
        .map_err(|e| format!("{e:?}"))?;
    let runtime = wire::handoff(std::slice::from_ref(&manifest), &[verified], &resolution)?;
    let catalog_id = fixture_catalog_id()?;
    let mut projects = BTreeMap::new();
    let mut project_values = Vec::new();
    for project in &durable.projects {
        let id = format!("project-{}", project.id.0);
        project_values.push(json!({"id": id, "name": project.display_name}));
        projects.insert(id, (project.id, project.public_id.clone()));
    }
    let mut applications = Vec::new();
    let mut overrides = Vec::new();
    let mut prerequisites = Vec::new();
    let mut components = BTreeMap::new();
    let package = &durable.packages[0];
    for component in &package.components {
        applications.push(
            json!({"packageId": PACKAGE_ID, "componentId": component.local_id,
            "choice": application_choice(component.application_choice)}),
        );
        for row in &component.project_overrides {
            overrides.push(json!({"packageId": PACKAGE_ID, "componentId": component.local_id,
                "projectId": format!("project-{}", row.project.0), "choice": project_choice(row.enabled)}));
        }
        let contexts: Vec<_> = if component.scope == ActivationScope::Application {
            vec![None]
        } else {
            durable
                .projects
                .iter()
                .map(|project| Some(project.id))
                .collect()
        };
        for project in contexts {
            let mut blockers = Vec::new();
            if component.blocker.is_some() {
                blockers.push("scope-review");
            }
            let covered = component.requirements.iter().all(|permission| {
                permission_covered(
                    durable.permission_mode,
                    component.id,
                    *permission,
                    project,
                    &component.decisions,
                )
            });
            if !covered {
                blockers.push("permission");
            }
            let entry = manifest
                .components
                .iter()
                .find(|entry| entry.id == component.local_id)
                .ok_or("missing fixture entry")?;
            let available =
                TRUSTED_ENTRIES.contains(&(component.local_id.as_str(), entry.entry.as_str()));
            if !available {
                blockers.push("entry-unavailable");
            }
            prerequisites.push(
                json!({"packageId": PACKAGE_ID, "componentId": component.local_id,
                "projectId": project.map(|id| format!("project-{}", id.0)), "blockers": blockers}),
            );
        }
        components.insert(
            (PACKAGE_ID.into(), component.local_id.clone()),
            (
                package.artifact.package,
                package.artifact.id,
                component.clone(),
            ),
        );
    }
    let planning = json!({"complete": true,
        "source": {"association": catalog_id, "revision": durable.stamp.revision().value().to_string()},
        "catalog": runtime,
        "artifacts": [{"packageId": PACKAGE_ID, "artifactId": hex(&ARTIFACT_ID.0),
            "version": VERSION, "fingerprint": hex(&package.artifact.fingerprint)}],
        "projects": project_values, "windows": [], "instances": [],
        "applications": applications, "overrides": overrides, "prerequisites": prerequisites,
        "retryPolicy": match durable.blocked_activation_policy {
            BlockedActivationPolicy::Automatic => "automatic", BlockedActivationPolicy::Manual => "manual" }
    });
    Ok(EnablementCatalog {
        planning,
        trusted_catalog_id: catalog_id,
        durable,
        components,
        projects,
    })
}

pub(crate) fn policy(value: &Value) -> Result<BlockedActivationPolicy, String> {
    match value.as_str() {
        Some("automatic") => Ok(BlockedActivationPolicy::Automatic),
        Some("manual") => Ok(BlockedActivationPolicy::Manual),
        _ => Err("invalid retry policy".into()),
    }
}
fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing string {key}"))
}
fn raw(value: &str, project: bool, desired: bool) -> Result<Option<bool>, String> {
    match value {
        "enabled" => Ok(Some(true)),
        "disabled" => Ok(Some(false)),
        "inherit" if project => Ok(None),
        "unconfigured" if !project && !desired => Ok(None),
        _ => Err("invalid raw choice for target scope".into()),
    }
}
impl EnablementCatalog {
    pub(crate) fn project(&self, id: &str) -> Result<(ProjectId, PublicProjectId), String> {
        self.projects
            .get(id)
            .cloned()
            .ok_or_else(|| "unknown project identity".into())
    }
    fn edit(
        &self,
        identity: &Value,
        project: Option<&str>,
        before: Option<&str>,
        after: &str,
    ) -> Result<EnablementEdit, String> {
        let key = (
            text(identity, "packageId")?.to_owned(),
            text(identity, "componentId")?.to_owned(),
        );
        let (package, target, component) = self
            .components
            .get(&key)
            .ok_or("unknown component identity")?;
        let project = project
            .map(|id| self.project(id).map(|pair| pair.0))
            .transpose()?;
        let expected = match project {
            None => component.application_choice,
            Some(id) => {
                if component.scope != ActivationScope::Project {
                    return Err("application component has no project choice".into());
                }
                component
                    .project_overrides
                    .iter()
                    .find(|row| row.project == id)
                    .ok_or("missing expanded project choice")?
                    .enabled
            }
        };
        if let Some(before) = before {
            if raw(before, project.is_some(), false)? != expected {
                return Err("raw before choice mismatch".into());
            }
        }
        let enabled = raw(after, project.is_some(), true)?;
        Ok(EnablementEdit {
            package: *package,
            target: *target,
            component: component.id,
            project,
            expected,
            enabled,
        })
    }
    /// Translate a retained native planner result, never an authoritative frontend edit list.
    pub(crate) fn edits(
        &self,
        changes: &Value,
        request: &Value,
    ) -> Result<Vec<EnablementEdit>, String> {
        let changes = changes.as_array().ok_or("expected choice change array")?;
        if changes.len() > 40 {
            return Err("choice edit limit exceeded".into());
        }
        let kind = text(request, "kind")?;
        if !matches!(kind, "application-choice" | "project-choice") {
            if !changes.is_empty() {
                return Err("non-choice request has choice edits".into());
            }
            return match kind {
                "retry" | "recheck" => Ok(Vec::new()),
                _ => Err("unknown request kind".into()),
            };
        }
        let project = if kind == "project-choice" {
            Some(text(request, "projectId")?)
        } else {
            None
        };
        let requested = self.edit(
            &request["component"],
            project,
            None,
            text(request, "choice")?,
        )?;
        if changes.is_empty() {
            if requested.expected != requested.enabled {
                return Err("missing semantic choice change".into());
            }
            return Ok(vec![requested]);
        }
        let mut result = Vec::new();
        let mut seen = BTreeSet::new();
        for change in changes {
            let project = match change.get("projectId") {
                Some(Value::Null) => None,
                Some(Value::String(id)) => Some(id.as_str()),
                _ => return Err("missing project identity".into()),
            };
            if !matches!(text(change, "reason")?, "requested" | "required-provider") {
                return Err("invalid change reason".into());
            }
            let edit = self.edit(
                &change["component"],
                project,
                Some(text(change, "before")?),
                text(change, "after")?,
            )?;
            if !seen.insert((edit.component, edit.project)) {
                return Err("duplicate choice edit".into());
            }
            result.push(edit);
        }
        // The requested target may already have its desired raw value while only
        // providers need edits. Otherwise its exact desired edit must be present.
        if requested.expected != requested.enabled && !result.contains(&requested) {
            return Err("requested choice edit missing".into());
        }
        Ok(result)
    }
}

#[cfg(test)]
#[path = "enablement_catalog_tests.rs"]
mod tests;
