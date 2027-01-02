use super::{CASE_ID, PROFILE};
use crate::plugin_integrity::VerifiedPackage;
use crate::plugin_manifest::{model::*, resolve::*};
use serde_json::{json, Value};

fn identity(package: &str, component: &str) -> Value {
    json!({ "packageId": package, "componentId": component })
}
fn resolved_identity(value: &ComponentIdentity) -> Value {
    identity(&value.package, &value.component)
}
fn api(value: &ApiContract) -> Value {
    json!({ "id": value.id, "major": value.major })
}
fn command(value: &CommandDeclaration) -> Value {
    json!({ "id": value.id, "contractId": value.contract, "major": value.major })
}
fn capability(value: &Capability) -> &'static str {
    match value {
        Capability::Toolbar => "contributions.toolbar",
        Capability::View => "contributions.view",
        Capability::Command => "contributions.command",
    }
}
fn permission(value: &Permission) -> Value {
    let operation = match value.operation {
        PermissionOperation::ProjectFilesList => "project.files.list",
        PermissionOperation::ProjectFilesRead => "project.files.read",
        PermissionOperation::ExternalOpen => "external.open",
        PermissionOperation::ProjectContentRead => "project.content.read",
    };
    let resource = match value.resource {
        PermissionResource::Project => "project",
        PermissionResource::HttpHttps => "http-https",
    };
    json!({ "operation": operation, "resource": resource })
}
fn issue(value: &DependencyIssue) -> Value {
    match value {
        DependencyIssue::MissingPackage => json!({"code": "missing-package"}),
        DependencyIssue::MissingComponent => json!({"code": "missing-component"}),
        DependencyIssue::SelfDependency => json!({"code": "self-dependency"}),
        DependencyIssue::VersionMismatch => json!({"code": "version-mismatch"}),
        DependencyIssue::InvalidBinding => json!({"code": "invalid-binding"}),
        DependencyIssue::ProviderBlocked => json!({"code": "provider-blocked"}),
        DependencyIssue::MissingApi(value) => {
            json!({"code": "missing-api", "id": value.id, "major": value.major})
        }
        DependencyIssue::MissingCommand {
            id,
            contract,
            major,
        } => json!({"code": "missing-command", "id": id, "contractId": contract, "major": major}),
    }
}
fn blocker(value: &ComponentBlocker) -> Value {
    match value {
        ComponentBlocker::UnsupportedProfile(profile) => {
            json!({"code": "unsupported-profile", "profile": profile})
        }
        ComponentBlocker::SelfDependency(alias) => {
            json!({"code": "self-dependency", "alias": alias})
        }
        ComponentBlocker::RequiredDependency(alias) => {
            json!({"code": "required-dependency", "alias": alias})
        }
        ComponentBlocker::RequiredCycle(index) => {
            json!({"code": "required-cycle", "cycleIndex": index})
        }
    }
}
fn binding(value: Option<ResolvedBinding>) -> Value {
    match value {
        None => Value::Null,
        Some(ResolvedBinding::SameWindow) => json!("same-window"),
        Some(ResolvedBinding::SameProjectOpening) => json!("same-project-opening"),
        Some(ResolvedBinding::SelectedProjectLease) => json!("selected-project-lease"),
    }
}

pub(super) fn handoff(
    catalog: &[PackageManifest],
    snapshots: &[VerifiedPackage],
    result: &Resolution,
) -> Result<Value, String> {
    let mut packages = Vec::new();
    let mut components = Vec::new();
    let mut fingerprints = Vec::new();
    for (manifest, snapshot) in catalog.iter().zip(snapshots) {
        let package_id = manifest.package.canonical_id();
        packages.push(json!({
            "packageId": package_id,
            "version": manifest.package.version.to_string(),
            "displayName": manifest.package.display_name,
            "description": manifest.package.description,
        }));
        let digest: String = snapshot
            .fingerprint()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        fingerprints.push(json!({"packageId": package_id, "sha256": digest}));
        // The parser's comparison representation is private. Preserve its validated
        // source spelling, normalizing whitespace only, rather than adding a range parser.
        let source: toml::Value = toml::from_str(
            std::str::from_utf8(snapshot.file("manifest.toml").ok_or("missing manifest")?)
                .map_err(|_| "invalid UTF-8")?,
        )
        .map_err(|_| "invalid retained TOML")?;
        for (index, component) in manifest.components.iter().enumerate() {
            let dependencies: Vec<_> = component.dependencies.iter().enumerate().map(|(dependency_index, dependency)| {
                let version = source["components"][index].get("dependencies")
                    .and_then(|values| values.get(dependency_index))
                    .and_then(|value| value.get("version"))
                    .and_then(toml::Value::as_str)
                    .map(|value| value.split_whitespace().collect::<Vec<_>>().join(" "));
                json!({
                    "alias": dependency.alias,
                    "provider": identity(&dependency.package, &dependency.component),
                    "version": version,
                    "optional": dependency.optional,
                    "binding": match dependency.binding { DependencyBinding::Instance => "instance", DependencyBinding::SelectedProject => "selected-project" },
                    "apis": dependency.apis.iter().map(api).collect::<Vec<_>>(),
                    "commands": dependency.commands.iter().map(|command| json!({"alias": command.alias, "id": command.id, "contractId": command.contract, "major": command.major})).collect::<Vec<_>>(),
                })
            }).collect();
            components.push(json!({
                "packageId": package_id,
                "componentId": component.id,
                "displayName": component.display_name,
                "description": component.description,
                "scope": match component.activation_scope { ActivationScope::Application => "application", ActivationScope::Project => "project" },
                "entry": component.entry,
                "styles": component.styles,
                "runtimeProfile": component.runtime_profile,
                "defaultEnabled": component.default_enabled,
                "capabilities": component.capabilities.iter().map(capability).collect::<Vec<_>>(),
                "permissions": manifest.effective_permissions(component).iter().map(permission).collect::<Vec<_>>(),
                "provides": component.provides.iter().map(api).collect::<Vec<_>>(),
                "commands": component.commands.iter().map(command).collect::<Vec<_>>(),
                "dependencies": dependencies,
            }));
        }
    }
    Ok(json!({
        "schemaVersion": 1,
        "caseId": CASE_ID,
        "supportedProfiles": [PROFILE],
        "fingerprints": fingerprints,
        "packages": packages,
        "components": components,
        "resolution": {
            "components": result.components.iter().map(|component| json!({
                "packageId": component.identity.package,
                "componentId": component.identity.component,
                "blockers": component.blockers.iter().map(blocker).collect::<Vec<_>>(),
                "dependencies": component.dependencies.iter().map(|dependency| json!({
                    "alias": dependency.declaration.alias,
                    "binding": binding(dependency.binding),
                    "issues": dependency.issues.iter().map(issue).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "requiredOrder": result.required_order.iter().map(resolved_identity).collect::<Vec<_>>(),
            "requiredCycles": result.required_cycles.iter().map(|group| group.iter().map(resolved_identity).collect::<Vec<_>>()).collect::<Vec<_>>(),
        },
    }))
}
