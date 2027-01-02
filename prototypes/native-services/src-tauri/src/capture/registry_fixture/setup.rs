use super::*;
use crate::plugin_integrity::{create_record, verify_package, IntegrityLimits};
use crate::plugin_manifest::{
    model::{PackageManifest, PermissionOperation},
    parse::parse_verified,
    resolve::{resolve, ResolvedBinding},
};
use std::path::Path;

pub(super) fn limits() -> RegistryLimits {
    RegistryLimits {
        integrity: IntegrityLimits::default(),
        max_rows: 512,
        max_snapshot_bytes: 1024 * 1024,
        max_text_bytes: 65536,
        max_location_bytes: 4096,
        max_review_items: 100,
    }
}

pub(super) async fn register(handle: &RegistryHandle, name: &str) -> ProjectId {
    let location = ProjectLocation {
        path_encoding: "fixture".into(),
        path_bytes: name.as_bytes().to_vec(),
        directory_identity_scheme: "fixture".into(),
        directory_identity_bytes: name.as_bytes().to_vec(),
    };
    let project = PreparedProject::for_test(name.into(), location);
    handle.register_project(project).await.unwrap()
}

const CONTENT: &str =
    r#"permissions = [{operation = "project.content.read", resource = "project"}]"#;
const READER: &str = r#"
permissions = [{operation = "project.content.read", resource = "project"}]
[[components.dependencies]]
alias = "provider"
package = "capture-provider"
component = "main"
"#;

fn prepare(
    root: &Path,
    name: &str,
    version: &str,
    extra: &str,
) -> (PackageManifest, PreparedArtifact, [u8; 32]) {
    let source = tempfile::tempdir_in(root).unwrap();
    let manifest = format!(
        r#"manifest_version = 1
[package]
name = "{name}"
display_name = "{name}"
version = "{version}"
description = "Generated test package"
[[components]]
id = "main"
display_name = "Main"
description = "Generated test component"
kind = "frontend"
entry = "main.js"
runtime_profile = "writers-ide.frontend/1"
activation_scope = "project"
capabilities = []
{extra}
"#
    );
    std::fs::write(source.path().join("manifest.toml"), manifest).unwrap();
    std::fs::write(source.path().join("main.js"), b"export {};").unwrap();
    let limits = limits();
    let record = create_record(source.path(), &limits.integrity).unwrap();
    let verified = verify_package(source.path(), &record, &limits.integrity).unwrap();
    let parsed = parse_verified(&verified, &limits.integrity).unwrap();
    let prepared =
        PreparedArtifact::from_verified(&verified, &root.join("artifacts"), &limits).unwrap();
    (parsed, prepared, verified.fingerprint())
}

async fn install(
    handle: &RegistryHandle,
    manifest: &PackageManifest,
    prepared: PreparedArtifact,
    fingerprint: [u8; 32],
) -> Selected {
    let id = prepared.id();
    let receipt = PublicationReceipt::for_test(&prepared);
    let artifact = handle.accept_artifact(prepared, receipt).await.unwrap();
    assert_eq!(artifact.id, id);
    assert_eq!(artifact.fingerprint, fingerprint);
    assert_eq!(artifact.version, manifest.package.version.to_string());
    let details = handle.package_details(artifact.package).await.unwrap();
    let canonical_id = manifest.package.canonical_id();
    assert_eq!(details.canonical_id, canonical_id);
    let [accepted] = details.artifacts.as_slice() else {
        panic!("expected one artifact")
    };
    assert_eq!(accepted.facts, artifact);
    let [component] = accepted.components.as_slice() else {
        panic!("expected one component")
    };
    let declaration = &manifest.components[0];
    assert_eq!(component.local_id, declaration.id);
    assert_eq!(declaration.activation_scope, ActivationScope::Project);
    let requirements = manifest
        .effective_permissions(declaration)
        .iter()
        .map(|permission| match permission.operation {
            PermissionOperation::ProjectContentRead => NativePermission::ProjectContentRead,
            _ => panic!("unexpected fixture permission"),
        })
        .collect();
    let installation = handle
        .change_installation(
            InstallationExpectation::Existing(details.installation),
            InstallationAction::Install { select_now: true },
            Some(ArtifactTarget::Accepted(id)),
            Some(InstallationPrerequisites::for_test([id], true)),
        )
        .await
        .unwrap();
    handle
        .set_enablement(EnablementChange {
            installation: installation.clone(),
            target: id,
            component: component.id,
            project: None,
            expected: Some(false),
            enabled: Some(true),
        })
        .await
        .unwrap();
    handle
        .acknowledge_scope(ScopeReview {
            installation: installation.clone(),
            target: id,
            acknowledgement: ScopeAcknowledgement {
                component: component.id,
                target_version: artifact.version.clone(),
                baseline: None,
                target_scope: declaration.activation_scope,
            },
        })
        .await
        .unwrap();
    Selected {
        canonical_id,
        artifact,
        installation,
        component: component.id,
        local_id: declaration.id.clone(),
        requirements,
    }
}

pub(super) async fn catalog(
    handle: &RegistryHandle,
    root: &Path,
) -> (Selected, Selected, Selected, Selected) {
    let (provider, provider_artifact, provider_hash) =
        prepare(root, "capture-provider", "1.0.0", "");
    let (reader, reader_artifact, reader_hash) = prepare(root, "capture-reader", "1.0.0", READER);
    let (short, short_artifact, short_hash) = prepare(root, "capture-short", "1.0.0", CONTENT);
    let (listener, listener_artifact, listener_hash) =
        prepare(root, "capture-listener", "1.0.0", CONTENT);
    let manifests = [provider, reader, short, listener];
    let resolved = resolve(&manifests, &["writers-ide.frontend/1"]).unwrap();
    assert_eq!(resolved.components.len(), manifests.len());
    let [provider, reader, short, listener] = manifests.each_ref().map(|manifest| {
        let id = manifest.package.canonical_id();
        let component = resolved
            .components
            .iter()
            .find(|c| c.identity.package == id)
            .unwrap();
        assert!(component.eligible());
        component
    });
    for independent in [provider, short, listener] {
        assert!(independent.dependencies.is_empty());
    }
    let [edge] = reader.dependencies.as_slice() else {
        panic!("expected required provider")
    };
    assert!(!edge.declaration.optional && edge.issues.is_empty());
    assert_eq!(edge.provider, provider.identity);
    assert_eq!(edge.binding, Some(ResolvedBinding::SameProjectOpening));
    let provider = install(handle, &manifests[0], provider_artifact, provider_hash).await;
    let mut reader = install(handle, &manifests[1], reader_artifact, reader_hash).await;
    // A byte-identical repair lets one later commit change only the selected identity.
    let (_, repair, fingerprint) = prepare(root, "capture-reader", "1.0.0", READER);
    assert_eq!(fingerprint, reader_hash);
    let receipt = PublicationReceipt::for_test(&repair);
    let prerequisites = InstallationPrerequisites::for_test([repair.id()], true);
    reader.installation = handle
        .change_installation(
            InstallationExpectation::Existing(reader.installation),
            InstallationAction::Repair { keep_update: false },
            Some(ArtifactTarget::Prepared(Box::new((repair, receipt)))),
            Some(prerequisites),
        )
        .await
        .unwrap();
    let short = install(handle, &manifests[2], short_artifact, short_hash).await;
    let listener = install(handle, &manifests[3], listener_artifact, listener_hash).await;
    (provider, reader, short, listener)
}
