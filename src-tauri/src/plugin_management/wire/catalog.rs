use super::List;
use serde::{de, Deserialize, Deserializer, Serialize};

const SOURCE: &str = include_str!("../../../../src/lib/plugins/bundled/bundled-catalog.json");

// Registry descriptor types are private. Reuse their source, not a second catalog constant.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub(crate) struct Catalog(Descriptor);
impl Catalog {
    pub(crate) fn compiled() -> Self {
        Self(serde_json::from_str(SOURCE).expect("compiled bundled descriptor"))
    }
}
impl<'de> Deserialize<'de> for Catalog {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let descriptor = Descriptor::deserialize(d)?;
        let mut actual = descriptor.clone();
        let mut expected = Self::compiled().0;
        actual.normalize();
        expected.normalize();
        if actual != expected {
            return Err(de::Error::custom("catalog mismatch"));
        }
        Ok(Self(descriptor))
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Descriptor {
    catalog_id: String,
    supported_profiles: List<String, 1>,
    packages: List<Package, 2>,
    components: List<Component, 2>,
}
impl Descriptor {
    fn normalize(&mut self) {
        self.packages
            .0
            .sort_by(|a, b| a.package_id.cmp(&b.package_id));
        self.components.0.sort_by(|a, b| {
            (&a.package_id, &a.component_id).cmp(&(&b.package_id, &b.component_id))
        });
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Package {
    package_id: String,
    version: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Component {
    package_id: String,
    component_id: String,
    scope: String,
    entry: String,
    styles: List<Forbidden, 0>,
    runtime_profile: String,
    default_enabled: bool,
    capabilities: List<String, 1>,
    permissions: List<Forbidden, 0>,
    provides: List<Api, 1>,
    commands: List<Forbidden, 0>,
    dependencies: List<Dependency, 1>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum Forbidden {}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Api {
    id: String,
    major: u32,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Provider {
    package_id: String,
    component_id: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Dependency {
    alias: String,
    provider: Provider,
    version: String,
    optional: bool,
    binding: String,
    apis: List<Api, 1>,
    commands: List<Forbidden, 0>,
}
