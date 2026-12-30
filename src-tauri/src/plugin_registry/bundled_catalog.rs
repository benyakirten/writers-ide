//! Validation of application-owned bundled metadata, not accepted artifact provenance.
use std::sync::OnceLock;

use serde::Deserialize;

use super::bundled_model::{BundledCatalogId, BundledComponent};
use super::error::{RegistryError, Result};

const SOURCE: &str = include_str!("../../../src/lib/plugins/bundled/bundled-catalog.json");
// Bound allocations before deserialization, including malformed developer/test inputs.
const MAX_DESCRIPTOR_BYTES: usize = 16 * 1024;
const COMPONENTS: [BundledComponent; 2] = [
    BundledComponent::EditorIntegration,
    BundledComponent::BasicMenu,
];

pub(super) fn validate() -> Result<()> {
    static VALIDATION: OnceLock<std::result::Result<(), String>> = OnceLock::new();
    let result =
        VALIDATION.get_or_init(|| validate_source(SOURCE).map_err(|error| error.to_string()));
    result.clone().map_err(RegistryError::InvalidInput)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Descriptor {
    catalog_id: String,
    supported_profiles: Vec<String>,
    packages: Vec<Package>,
    components: Vec<Component>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Package {
    package_id: String,
    version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Component {
    package_id: String,
    component_id: String,
    scope: String,
    entry: String,
    styles: Vec<ForbiddenDeclaration>,
    runtime_profile: String,
    default_enabled: bool,
    capabilities: Vec<String>,
    permissions: Vec<ForbiddenDeclaration>,
    provides: Vec<Api>,
    commands: Vec<ForbiddenDeclaration>,
    dependencies: Vec<Dependency>,
}

// These lists must be present and empty. No declaration shape is supported in this slice.
#[derive(Deserialize)]
enum ForbiddenDeclaration {}

#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Api {
    id: String,
    major: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Provider {
    package_id: String,
    component_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dependency {
    alias: String,
    provider: Provider,
    version: String,
    optional: bool,
    binding: String,
    apis: Vec<Api>,
    commands: Vec<ForbiddenDeclaration>,
}

fn invalid(message: &str) -> RegistryError {
    RegistryError::InvalidInput(format!("invalid compiled bundled catalog: {message}"))
}

fn package_id(component: BundledComponent) -> String {
    format!("@writers-ide/{}", component.package_name())
}

fn identity_matches(package: &str, local_id: &str, component: BundledComponent) -> bool {
    package == package_id(component) && local_id == component.local_id()
}

fn word_processing_api(apis: &[Api]) -> bool {
    matches!(apis, [api] if api.id == "writers-ide.word-processing" && api.major == 1)
}

fn validate_source(source: &str) -> Result<()> {
    if source.len() > MAX_DESCRIPTOR_BYTES {
        return Err(invalid("descriptor byte limit exceeded"));
    }
    let descriptor: Descriptor = serde_json::from_str(source)
        .map_err(|error| invalid(&format!("descriptor decoding failed: {error}")))?;
    if descriptor.catalog_id != BundledCatalogId::V1.as_str()
        || descriptor.supported_profiles != ["bundled"]
    {
        return Err(invalid("unsupported catalog identity or profiles"));
    }
    if descriptor.packages.len() != COMPONENTS.len()
        || descriptor.components.len() != COMPONENTS.len()
    {
        return Err(invalid("expected exactly two packages and components"));
    }
    for role in COMPONENTS {
        let packages: Vec<_> = descriptor
            .packages
            .iter()
            .filter(|package| package.package_id == package_id(role))
            .collect();
        if packages.len() != 1 || packages[0].version != "0.1.0" {
            return Err(invalid("missing, duplicate or incompatible package"));
        }
        let components: Vec<_> = descriptor
            .components
            .iter()
            .filter(|component| {
                identity_matches(&component.package_id, &component.component_id, role)
            })
            .collect();
        if components.len() != 1 {
            return Err(invalid("missing, duplicate or unknown component identity"));
        }
        validate_component(components[0], role)?;
    }
    Ok(())
}

fn validate_component(component: &Component, role: BundledComponent) -> Result<()> {
    if component.scope != "application"
        || component.runtime_profile != "bundled"
        || !component.default_enabled
        || !component.styles.is_empty()
        || !component.permissions.is_empty()
        || !component.commands.is_empty()
    {
        return Err(invalid(
            "unsupported scope, profile, default or declarations",
        ));
    }
    match role {
        BundledComponent::EditorIntegration => {
            if component.entry != "bundled-word-processing"
                || !component.capabilities.is_empty()
                || !word_processing_api(&component.provides)
                || !component.dependencies.is_empty()
            {
                return Err(invalid("incompatible editor provider contract"));
            }
        }
        BundledComponent::BasicMenu => {
            if component.entry != "bundled-basic-menu"
                || component.capabilities != ["contributions.toolbar"]
                || !component.provides.is_empty()
            {
                return Err(invalid("incompatible Basic Menu contract"));
            }
            let [dependency] = component.dependencies.as_slice() else {
                return Err(invalid("Basic Menu requires exactly one editor dependency"));
            };
            if dependency.alias != "editor"
                || !identity_matches(
                    &dependency.provider.package_id,
                    &dependency.provider.component_id,
                    BundledComponent::EditorIntegration,
                )
                || dependency.version != ">=0.1.0 <1.0.0"
                || dependency.optional
                || dependency.binding != "instance"
                || !word_processing_api(&dependency.apis)
                || !dependency.commands.is_empty()
            {
                return Err(invalid("incompatible required editor binding"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn descriptor() -> Value {
        serde_json::from_str(SOURCE).unwrap()
    }

    fn reject(value: &Value) {
        let source = serde_json::to_string(value).unwrap();
        assert!(
            matches!(
                validate_source(&source),
                Err(RegistryError::InvalidInput(_))
            ),
            "accepted incompatible descriptor: {source}"
        );
    }

    #[test]
    fn actual_include_is_valid_and_model_identities_agree() {
        validate_source(SOURCE).unwrap();
        validate().unwrap();
        validate().unwrap();
        let parsed: Descriptor = serde_json::from_str(SOURCE).unwrap();
        assert_eq!(parsed.catalog_id, BundledCatalogId::V1.as_str());
        for role in COMPONENTS {
            let matches = parsed.components.iter().filter(|component| {
                identity_matches(&component.package_id, &component.component_id, role)
            });
            assert_eq!(matches.count(), 1);
            assert!(parsed.packages.iter().any(|package| {
                package.package_id == package_id(role) && package.version == "0.1.0"
            }));
        }
    }

    #[test]
    fn ordering_does_not_define_identity() {
        let mut value = descriptor();
        value["packages"].as_array_mut().unwrap().reverse();
        value["components"].as_array_mut().unwrap().reverse();
        validate_source(&serde_json::to_string(&value).unwrap()).unwrap();
    }

    #[test]
    fn rejects_missing_extra_duplicate_and_unknown_membership() {
        for collection in ["packages", "components"] {
            let mut missing = descriptor();
            missing[collection].as_array_mut().unwrap().pop();
            reject(&missing);
            let mut extra = descriptor();
            let duplicate = extra[collection][0].clone();
            extra[collection].as_array_mut().unwrap().push(duplicate);
            reject(&extra);
            let mut duplicate = descriptor();
            duplicate[collection][1] = duplicate[collection][0].clone();
            reject(&duplicate);
            let mut unknown = descriptor();
            unknown[collection][0]["packageId"] = json!("@writers-ide/unknown");
            reject(&unknown);
        }
        let mut value = descriptor();
        value["components"][0]["componentId"] = json!("unknown");
        reject(&value);
    }

    #[test]
    fn every_object_field_is_required_and_unknown_fields_reject() {
        let original = descriptor();
        for pointer in [
            "",
            "/packages/0",
            "/components/0",
            "/components/1",
            "/components/0/provides/0",
            "/components/1/dependencies/0",
            "/components/1/dependencies/0/provider",
            "/components/1/dependencies/0/apis/0",
        ] {
            let object = original.pointer(pointer).unwrap().as_object().unwrap();
            for field in object.keys() {
                let mut value = original.clone();
                value
                    .pointer_mut(pointer)
                    .unwrap()
                    .as_object_mut()
                    .unwrap()
                    .remove(field);
                reject(&value);
            }
            let mut value = original.clone();
            value.pointer_mut(pointer).unwrap()["unexpected"] = json!(true);
            reject(&value);
        }
    }

    #[test]
    fn duplicate_json_fields_reject_at_every_object_level() {
        let original = descriptor();
        for pointer in [
            "",
            "/packages/0",
            "/components/0",
            "/components/1",
            "/components/0/provides/0",
            "/components/1/dependencies/0",
            "/components/1/dependencies/0/provider",
            "/components/1/dependencies/0/apis/0",
        ] {
            let object = original.pointer(pointer).unwrap();
            let (field, value) = object.as_object().unwrap().iter().next().unwrap();
            let encoded = serde_json::to_string(object).unwrap();
            let duplicate = format!("{{{field:?}:{value},{}", &encoded[1..]);
            let source = serde_json::to_string(&original)
                .unwrap()
                .replacen(&encoded, &duplicate, 1);
            assert!(
                validate_source(&source).is_err(),
                "accepted duplicate at {pointer}"
            );
        }
    }

    #[test]
    fn incompatible_catalog_package_and_component_contracts_reject() {
        for (pointer, replacement) in [
            ("/catalogId", json!("writers-ide.bundled/2")),
            ("/supportedProfiles", json!([])),
            ("/supportedProfiles", json!(["bundled", "bundled"])),
            ("/supportedProfiles", json!(["external"])),
            ("/packages/0/version", json!("0.1.1")),
            ("/packages/1/version", json!("1.0.0")),
            ("/components/0/provides", json!([])),
            ("/components/0/provides/0/id", json!("unknown")),
            ("/components/0/provides/0/major", json!(2)),
            ("/components/0/provides/0/major", json!("1")),
            (
                "/components/1/provides",
                json!([{"id": "unknown", "major": 1}]),
            ),
            (
                "/components/0/capabilities",
                json!(["contributions.toolbar"]),
            ),
            ("/components/1/capabilities", json!([])),
            (
                "/components/1/capabilities",
                json!(["contributions.toolbar", "contributions.toolbar"]),
            ),
            ("/components/1/capabilities", json!(["unknown"])),
        ] {
            let mut value = descriptor();
            *value.pointer_mut(pointer).unwrap() = replacement;
            reject(&value);
        }
        for index in 0..2 {
            for (field, replacement) in [
                ("scope", json!("project")),
                ("defaultEnabled", json!(false)),
                ("defaultEnabled", json!("true")),
                ("entry", json!("unknown")),
                ("runtimeProfile", json!("external")),
                ("styles", json!(["style.css"])),
                ("permissions", json!([{"kind": "projectFiles"}])),
                ("commands", json!([{"id": "unknown"}])),
            ] {
                let mut value = descriptor();
                value["components"][index][field] = replacement;
                reject(&value);
            }
        }
    }

    #[test]
    fn dependency_graph_is_closed_and_exact() {
        for (field, replacement) in [
            ("alias", json!("unknown")),
            (
                "provider",
                json!({"packageId": "@writers-ide/unknown", "componentId": "editor"}),
            ),
            (
                "provider",
                json!({"packageId": "@writers-ide/basic-menu", "componentId": "toolbar"}),
            ),
            (
                "provider",
                json!({"packageId": "@writers-ide/word-processing", "componentId": "unknown"}),
            ),
            ("version", json!(">=0.2.0 <1.0.0")),
            ("optional", json!(true)),
            ("binding", json!("none")),
            ("apis", json!([])),
            ("apis", json!([{"id": "unknown", "major": 1}])),
            (
                "apis",
                json!([{"id": "writers-ide.word-processing", "major": 2}]),
            ),
            ("commands", json!(["unknown"])),
        ] {
            let mut value = descriptor();
            value["components"][1]["dependencies"][0][field] = replacement;
            reject(&value);
        }
        let mut missing = descriptor();
        missing["components"][1]["dependencies"] = json!([]);
        reject(&missing);
        let mut extra = descriptor();
        let dependency = extra["components"][1]["dependencies"][0].clone();
        extra["components"][1]["dependencies"]
            .as_array_mut()
            .unwrap()
            .push(dependency.clone());
        reject(&extra);
        let mut cycle = descriptor();
        cycle["components"][0]["dependencies"] = json!([dependency]);
        reject(&cycle);
    }

    #[test]
    fn descriptor_cannot_declare_artifact_identity_or_native_authority() {
        for pointer in ["", "/packages/0", "/components/0"] {
            for field in ["artifactId", "fingerprint", "nativePath", "credentials"] {
                let mut value = descriptor();
                value.pointer_mut(pointer).unwrap()[field] = json!("not-authority");
                reject(&value);
            }
        }
    }

    #[test]
    fn duplicate_api_declarations_reject() {
        for pointer in [
            "/components/0/provides",
            "/components/1/dependencies/0/apis",
        ] {
            let mut value = descriptor();
            let apis = value.pointer_mut(pointer).unwrap().as_array_mut().unwrap();
            let duplicate = apis[0].clone();
            apis.push(duplicate);
            reject(&value);
        }
    }

    #[test]
    fn malformed_or_oversized_input_has_no_fallback() {
        for source in ["", "null", "{}", "[]", "{", &format!("{SOURCE} trailing")] {
            assert!(validate_source(source).is_err());
        }
        let boundary = format!(
            "{SOURCE}{}",
            " ".repeat(MAX_DESCRIPTOR_BYTES - SOURCE.len())
        );
        assert_eq!(boundary.len(), MAX_DESCRIPTOR_BYTES);
        validate_source(&boundary).unwrap();
        let oversized = format!("{boundary} ");
        let error = validate_source(&oversized).unwrap_err();
        assert!(error.to_string().contains("byte limit exceeded"));
        let invalid_oversized = "x".repeat(MAX_DESCRIPTOR_BYTES + 1);
        let error = validate_source(&invalid_oversized).unwrap_err();
        assert!(error.to_string().contains("byte limit exceeded"));
    }
}
