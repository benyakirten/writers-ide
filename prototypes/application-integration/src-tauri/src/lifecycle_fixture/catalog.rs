//! The packaged native selector uses the same frozen catalog as the runner.
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Catalog {
    pub schema: String,
    pub variants: Vec<Case>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Case {
    pub id: String,
    pub family: String,
    pub platforms: Vec<String>,
    pub manual: bool,
    pub implemented: bool,
    pub expected_disposition: String,
    pub assertions: Vec<String>,
}
pub(super) fn load() -> Result<Catalog, String> {
    let catalog: Catalog = serde_json::from_str(include_str!("../../../lifecycle-cases.json"))
        .map_err(|_| "invalid embedded lifecycle catalog")?;
    if catalog.schema != "writers-ide.bundled-lifecycle-catalog/1" || catalog.variants.len() != 47 {
        return Err("unexpected lifecycle catalog schema or variant count".into());
    }
    let ids: BTreeSet<&str> = catalog
        .variants
        .iter()
        .map(|case| case.id.as_str())
        .collect();
    if ids.len() != catalog.variants.len() {
        return Err("duplicate lifecycle catalog ID".into());
    }
    Ok(catalog)
}
