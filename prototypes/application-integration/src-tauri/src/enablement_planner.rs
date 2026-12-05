//! Pure fixture planning. Inputs carry observations, not execution authority.
//! Static resolver output is consumed verbatim; this module does not resolve versions.
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::{self, Write};

type Checked<T> = Result<T, String>;
const SAFE_INTEGER: u64 = 9_007_199_254_740_991;
const ID: &[&str] = &["packageId", "componentId"];
const CONTEXT: &[&str] = &["packageId", "componentId", "projectId"];
const INSTANCE: &[&str] = &[
    "packageId",
    "componentId",
    "projectId",
    "windowId",
    "openingId",
];

fn invalid() -> String {
    "invalid-enablement-input".into()
}
fn ensure(ok: bool) -> Checked<()> {
    if ok {
        Ok(())
    } else {
        Err(invalid())
    }
}
fn record(value: &Value, fields: &[&str]) -> Checked<()> {
    let object = value.as_object().ok_or_else(invalid)?;
    ensure(object.len() == fields.len() && fields.iter().all(|field| object.contains_key(*field)))
}
fn rows(value: &Value, max: usize) -> Checked<&Vec<Value>> {
    let values = value.as_array().ok_or_else(invalid)?;
    ensure(values.len() <= max)?;
    Ok(values)
}
fn text(value: &Value, max: usize) -> Checked<&str> {
    let text = value.as_str().ok_or_else(invalid)?;
    // Match ECMAScript trim, including BOM but excluding Unicode NEL (U+0085).
    let trimmed = text.trim_matches(|c: char| {
        matches!(c,
            '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' |
            '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' |
            '\u{205f}' | '\u{3000}' | '\u{feff}'
        )
    });
    ensure(!trimmed.is_empty() && text.len() <= max)?;
    Ok(text)
}
fn enumeration(value: &Value, choices: &[&str]) -> Checked<()> {
    ensure(value.as_str().is_some_and(|value| choices.contains(&value)))
}
fn integer(value: &Value, minimum: u64) -> Checked<()> {
    // Value may come from an adapter using a floating-point JSON number.
    let number = value.as_f64().ok_or_else(invalid)?;
    ensure(
        number.is_finite()
            && number.fract() == 0.0
            && number >= minimum as f64
            && number <= SAFE_INTEGER as f64,
    )
}
fn nullable(value: &Value) -> Checked<()> {
    if !value.is_null() {
        text(value, 256)?;
    }
    Ok(())
}
fn machine(value: &Value) -> Checked<()> {
    let value = text(value, 256)?;
    ensure(value.split('-').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    }))
}
fn package(value: &Value) -> Checked<()> {
    let value = text(value, 514)?;
    let parts: Vec<_> = value
        .strip_prefix('@')
        .unwrap_or(value)
        .split('/')
        .collect();
    ensure(parts.len() == if value.starts_with('@') { 2 } else { 1 })?;
    for part in parts {
        machine(&json!(part))?;
    }
    Ok(())
}
fn identity(value: &Value) -> Value {
    json!({"packageId": value["packageId"], "componentId": value["componentId"]})
}
fn target(value: &Value) -> Value {
    json!({"packageId":value["packageId"], "componentId":value["componentId"], "projectId":value["projectId"]})
}
fn instance_target(value: &Value) -> Value {
    json!({"packageId":value["packageId"], "componentId":value["componentId"], "projectId":value["projectId"], "windowId":value["windowId"], "openingId":value["openingId"]})
}
fn key(value: &Value, fields: &[&str]) -> String {
    let parts: Vec<_> = fields
        .iter()
        .map(|field| normalized_numbers(&value[*field]))
        .collect();
    serde_json::to_string(&parts).expect("JSON Value serialization")
}
// JavaScript has one numeric JSON representation: 1.0 and 1 are the same
// declaration, and JSON.stringify(-0) emits 0. All accepted numeric fields are
// nonnegative safe integers; preserve invalid numbers for ordinary validation.
fn normalized_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => {
            if let Some(number) = number.as_f64() {
                if number >= 0.0 && number <= SAFE_INTEGER as f64 && number.fract() == 0.0 {
                    return json!(number as u64);
                }
            }
            value.clone()
        }
        Value::Array(values) => Value::Array(values.iter().map(normalized_numbers).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(k, v)| (k.clone(), normalized_numbers(v)))
                .collect(),
        ),
        _ => value.clone(),
    }
}
fn canonical_json(value: &Value) -> String {
    normalized_numbers(value).to_string()
}
fn ck(value: &Value) -> String {
    key(value, ID)
}
fn ctx(value: &Value) -> String {
    key(value, CONTEXT)
}
fn ik(value: &Value) -> String {
    key(value, INSTANCE)
}
fn unique(values: &[Value], key: impl Fn(&Value) -> String) -> Checked<()> {
    let keys: BTreeSet<_> = values.iter().map(key).collect();
    ensure(keys.len() == values.len())
}
fn coverage(
    values: &[Value],
    expected: &BTreeSet<String>,
    key: impl Fn(&Value) -> String,
) -> Checked<()> {
    unique(values, &key)?;
    ensure(
        values.len() == expected.len() && values.iter().all(|value| expected.contains(&key(value))),
    )
}
fn js_compare(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}
fn normalize(values: &mut [Value], key: impl Fn(&Value) -> String) -> Checked<()> {
    unique(values, &key)?;
    values.sort_by(|a, b| js_compare(&key(a), &key(b)));
    Ok(())
}
fn validate_identity(value: &Value, catalog: bool) -> Checked<()> {
    if catalog {
        package(&value["packageId"])?;
        machine(&value["componentId"])?;
    } else {
        text(&value["packageId"], 514)?;
        text(&value["componentId"], 256)?;
    }
    Ok(())
}
fn api(value: &Value, command: bool, alias: bool) -> Checked<()> {
    let mut fields = vec!["id", "major"];
    if command {
        fields.push("contractId");
    }
    if alias {
        fields.push("alias");
    }
    record(value, &fields)?;
    text(&value["id"], 256)?;
    integer(&value["major"], 1)?;
    if command {
        text(&value["contractId"], 256)?;
    }
    if alias {
        text(&value["alias"], 256)?;
    }
    Ok(())
}
fn api_list(value: &Value) -> Checked<()> {
    let values = rows(value, 32)?;
    for value in values {
        api(value, false, false)?;
    }
    unique(values, |v| key(v, &["id", "major"]))
}
fn resource(value: &Value, extensions: &[&str]) -> Checked<()> {
    let value = text(value, 1024)?;
    let parts: Vec<_> = value.split('/').collect();
    ensure(
        parts.len() <= 16
            && !value
                .chars()
                .any(|c| c < ' ' || c == '\u{7f}' || "\\:<>\"|?*".contains(c))
            && extensions.iter().any(|ext| value.ends_with(ext)),
    )?;
    for part in parts {
        ensure(!part.is_empty() && part != "." && part != ".." && !part.ends_with(['.', ' ']))?;
        let stem = part.split('.').next().unwrap_or("").to_lowercase();
        let device = ["con", "prn", "aux", "nul"].contains(&stem.as_str())
            || ["com", "lpt"].iter().any(|prefix| {
                stem.strip_prefix(prefix).is_some_and(|suffix| {
                    ["1", "2", "3", "4", "5", "6", "7", "8", "9", "¹", "²", "³"].contains(&suffix)
                })
            });
        ensure(!device)?;
    }
    Ok(())
}

/// Bounded serialization for the trusted-Value boundary and probe output.
/// The broker separately checks raw encoded input before decoding it.
fn serialize_bounded(value: &Value, cap: usize) -> Checked<Vec<u8>> {
    struct Bounded {
        bytes: Vec<u8>,
        cap: usize,
    }
    impl Write for Bounded {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if bytes.len() > self.cap.saturating_sub(self.bytes.len()) {
                return Err(io::Error::other("encoded-limit"));
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut output = Bounded {
        bytes: Vec::new(),
        cap,
    };
    serde_json::to_writer(&mut output, value).map_err(|_| "encoded-limit".to_string())?;
    Ok(output.bytes)
}

fn validate_catalog(catalog: &Value) -> Checked<()> {
    record(
        catalog,
        &[
            "schemaVersion",
            "caseId",
            "supportedProfiles",
            "fingerprints",
            "packages",
            "components",
            "resolution",
        ],
    )?;
    ensure(catalog["schemaVersion"].as_f64() == Some(1.0))?;
    text(&catalog["caseId"], 256)?;
    let profiles = rows(&catalog["supportedProfiles"], 8)?;
    for profile in profiles {
        text(profile, 65_536)?;
    }
    unique(profiles, canonical_json)?;
    let packages = rows(&catalog["packages"], 4)?;
    let fingerprints = rows(&catalog["fingerprints"], 4)?;
    for value in packages {
        record(
            value,
            &["packageId", "version", "displayName", "description"],
        )?;
        package(&value["packageId"])?;
        text(&value["version"], 65_536)?;
        text(&value["displayName"], 1024)?;
        text(&value["description"], 4096)?;
    }
    unique(packages, |v| v["packageId"].to_string())?;
    let package_ids = packages
        .iter()
        .map(|v| v["packageId"].to_string())
        .collect();
    for value in fingerprints {
        record(value, &["packageId", "sha256"])?;
        package(&value["packageId"])?;
        let hash = text(&value["sha256"], 64)?;
        ensure(
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)),
        )?;
    }
    coverage(fingerprints, &package_ids, |v| v["packageId"].to_string())?;
    let components = rows(&catalog["components"], 8)?;
    unique(components, ck)?;
    for component in components {
        record(
            component,
            &[
                "packageId",
                "componentId",
                "displayName",
                "description",
                "scope",
                "entry",
                "styles",
                "runtimeProfile",
                "defaultEnabled",
                "capabilities",
                "permissions",
                "provides",
                "commands",
                "dependencies",
            ],
        )?;
        validate_identity(component, true)?;
        ensure(
            packages
                .iter()
                .any(|v| v["packageId"] == component["packageId"]),
        )?;
        text(&component["displayName"], 1024)?;
        text(&component["description"], 4096)?;
        enumeration(&component["scope"], &["application", "project"])?;
        resource(&component["entry"], &[".js", ".mjs"])?;
        for style in rows(&component["styles"], 16)? {
            resource(style, &[".css"])?;
        }
        text(&component["runtimeProfile"], 65_536)?;
        ensure(component["defaultEnabled"].is_boolean())?;
        let capabilities = rows(&component["capabilities"], 3)?;
        for value in capabilities {
            enumeration(
                value,
                &[
                    "contributions.toolbar",
                    "contributions.view",
                    "contributions.command",
                ],
            )?;
        }
        unique(capabilities, canonical_json)?;
        let permissions = rows(&component["permissions"], 3)?;
        for value in permissions {
            record(value, &["operation", "resource"])?;
            enumeration(
                &value["operation"],
                &["project.files.list", "project.files.read", "external.open"],
            )?;
            enumeration(&value["resource"], &["project", "http-https"])?;
            ensure((value["operation"] == "external.open") == (value["resource"] == "http-https"))?;
            ensure(component["scope"] != "application" || value["resource"] != "project")?;
        }
        unique(permissions, canonical_json)?;
        api_list(&component["provides"])?;
        let commands = rows(&component["commands"], 32)?;
        for value in commands {
            api(value, true, false)?;
        }
        unique(commands, |v| v["id"].to_string())?;
        let dependencies = rows(&component["dependencies"], 64)?;
        unique(dependencies, |v| v["alias"].to_string())?;
        unique(dependencies, |v| key(v, &["provider", "binding"]))?;
        for edge in dependencies {
            record(
                edge,
                &[
                    "alias", "provider", "version", "optional", "binding", "apis", "commands",
                ],
            )?;
            machine(&edge["alias"])?;
            record(&edge["provider"], ID)?;
            validate_identity(&edge["provider"], true)?;
            ensure(ck(&edge["provider"]) != ck(component))?;
            if !edge["version"].is_null() {
                text(&edge["version"], 65_536)?;
            }
            ensure(edge["optional"].is_boolean())?;
            enumeration(&edge["binding"], &["instance", "selected-project"])?;
            ensure(
                edge["binding"] != "selected-project"
                    || (edge["optional"] == true && component["scope"] == "application"),
            )?;
            api_list(&edge["apis"])?;
            let commands = rows(&edge["commands"], 32)?;
            for value in commands {
                api(value, true, true)?;
            }
            unique(commands, |v| v["alias"].to_string())?;
        }
    }
    ensure(
        packages
            .iter()
            .all(|p| components.iter().any(|c| c["packageId"] == p["packageId"])),
    )?;
    let resolution = &catalog["resolution"];
    record(
        resolution,
        &["components", "requiredOrder", "requiredCycles"],
    )?;
    let resolved = rows(&resolution["components"], 8)?;
    let component_keys = components.iter().map(ck).collect();
    coverage(resolved, &component_keys, ck)?;
    let cycles = rows(&resolution["requiredCycles"], 8)?;
    let mut cycle_members = BTreeSet::new();
    for cycle in cycles {
        let members = rows(cycle, 8)?;
        ensure(!members.is_empty())?;
        for member in members {
            record(member, ID)?;
            validate_identity(member, true)?;
            ensure(component_keys.contains(&ck(member)) && cycle_members.insert(ck(member)))?;
        }
    }
    for value in resolved {
        record(
            value,
            &["packageId", "componentId", "blockers", "dependencies"],
        )?;
        validate_identity(value, true)?;
        let declaration = components
            .iter()
            .find(|c| ck(c) == ck(value))
            .ok_or_else(invalid)?;
        let dependencies = rows(&value["dependencies"], 64)?;
        let declared = declaration["dependencies"].as_array().ok_or_else(invalid)?;
        let aliases = declared.iter().map(|v| v["alias"].to_string()).collect();
        coverage(dependencies, &aliases, |v| v["alias"].to_string())?;
        for edge in dependencies {
            record(edge, &["alias", "binding", "issues"])?;
            machine(&edge["alias"])?;
            if !edge["binding"].is_null() {
                enumeration(
                    &edge["binding"],
                    &[
                        "same-window",
                        "same-project-opening",
                        "selected-project-lease",
                    ],
                )?;
            }
            let issues = rows(&edge["issues"], 70)?;
            unique(issues, canonical_json)?;
            for issue in issues {
                match issue["code"].as_str() {
                    Some("missing-api") => {
                        record(issue, &["code", "id", "major"])?;
                        text(&issue["id"], 256)?;
                        integer(&issue["major"], 1)?;
                    }
                    Some("missing-command") => {
                        record(issue, &["code", "id", "contractId", "major"])?;
                        text(&issue["id"], 256)?;
                        text(&issue["contractId"], 256)?;
                        integer(&issue["major"], 1)?;
                    }
                    _ => {
                        record(issue, &["code"])?;
                        enumeration(
                            &issue["code"],
                            &[
                                "missing-package",
                                "missing-component",
                                "self-dependency",
                                "version-mismatch",
                                "invalid-binding",
                                "provider-blocked",
                            ],
                        )?;
                    }
                }
            }
            let source = declared
                .iter()
                .find(|v| v["alias"] == edge["alias"])
                .ok_or_else(invalid)?;
            ensure(
                component_keys.contains(&ck(&source["provider"]))
                    || issues.iter().any(|v| {
                        v["code"] == "missing-package" || v["code"] == "missing-component"
                    }),
            )?;
        }
        let blockers = rows(&value["blockers"], 138)?;
        unique(blockers, canonical_json)?;
        for blocker in blockers {
            match blocker["code"].as_str() {
                Some("unsupported-profile") => {
                    record(blocker, &["code", "profile"])?;
                    text(&blocker["profile"], 65_536)?;
                }
                Some("self-dependency" | "required-dependency") => {
                    record(blocker, &["code", "alias"])?;
                    machine(&blocker["alias"])?;
                    ensure(declared.iter().any(|v| v["alias"] == blocker["alias"]))?;
                }
                Some("required-cycle") => {
                    record(blocker, &["code", "cycleIndex"])?;
                    integer(&blocker["cycleIndex"], 0)?;
                    let index = blocker["cycleIndex"].as_f64().ok_or_else(invalid)? as usize;
                    ensure(
                        cycles
                            .get(index)
                            .and_then(Value::as_array)
                            .is_some_and(|members| members.iter().any(|v| ck(v) == ck(value))),
                    )?;
                }
                _ => return Err(invalid()),
            }
        }
    }
    let eligible = resolved
        .iter()
        .filter(|v| v["blockers"].as_array().is_some_and(Vec::is_empty))
        .map(ck)
        .collect();
    let order = rows(&resolution["requiredOrder"], 8)?;
    for value in order {
        record(value, ID)?;
        validate_identity(value, true)?;
    }
    coverage(order, &eligible, ck)?;
    serialize_bounded(catalog, 2_097_152)?;
    Ok(())
}

fn capture(input: &Value) -> Checked<Value> {
    record(
        input,
        &[
            "complete",
            "source",
            "catalog",
            "artifacts",
            "projects",
            "windows",
            "applications",
            "overrides",
            "prerequisites",
            "instances",
            "retryPolicy",
        ],
    )?;
    ensure(input["complete"] == true)?;
    record(&input["source"], &["association", "revision"])?;
    text(&input["source"]["association"], 256)?;
    integer(&input["source"]["revision"], 0)?;
    validate_catalog(&input["catalog"])?;
    enumeration(&input["retryPolicy"], &["automatic", "manual"])?;
    // Validate count bounds before copying the trusted adapter's graph.
    for (field, cap) in [
        ("artifacts", 4),
        ("projects", 4),
        ("windows", 2),
        ("applications", 8),
        ("overrides", 32),
        ("prerequisites", 32),
        ("instances", 32),
    ] {
        rows(&input[field], cap)?;
    }
    serialize_bounded(input, 8 * 1024 * 1024)?;
    let mut snapshot = input.clone();
    snapshot["source"]["revision"] = normalized_numbers(&snapshot["source"]["revision"]);
    snapshot["catalog"] = normalized_numbers(&snapshot["catalog"]);
    for field in [
        "artifacts",
        "projects",
        "windows",
        "applications",
        "overrides",
        "prerequisites",
        "instances",
    ] {
        let values = snapshot[field].as_array_mut().ok_or_else(invalid)?;
        for value in values.iter_mut() {
            match field {
                "artifacts" => {
                    record(
                        value,
                        &["packageId", "artifactId", "version", "fingerprint"],
                    )?;
                    text(&value["packageId"], 514)?;
                    text(&value["artifactId"], 256)?;
                    text(&value["version"], 65_536)?;
                    text(&value["fingerprint"], 64)?;
                }
                "projects" | "windows" => {
                    record(
                        value,
                        if field == "projects" {
                            &["id", "name"]
                        } else {
                            &["id", "name", "openings"]
                        },
                    )?;
                    text(&value["id"], 256)?;
                    text(&value["name"], 1024)?;
                    if field == "windows" {
                        rows(&value["openings"], 2)?;
                        let openings = value["openings"].as_array_mut().ok_or_else(invalid)?;
                        for opening in openings.iter() {
                            record(opening, &["id", "projectId"])?;
                            text(&opening["id"], 256)?;
                            text(&opening["projectId"], 256)?;
                        }
                        normalize(openings, |v| v["id"].as_str().unwrap_or("").into())?;
                    }
                }
                "applications" | "overrides" => {
                    record(
                        value,
                        if field == "applications" {
                            &["packageId", "componentId", "choice"]
                        } else {
                            &["packageId", "componentId", "projectId", "choice"]
                        },
                    )?;
                    validate_identity(value, false)?;
                    if field == "applications" {
                        enumeration(&value["choice"], &["enabled", "disabled", "unconfigured"])?;
                    } else {
                        text(&value["projectId"], 256)?;
                        enumeration(&value["choice"], &["enabled", "disabled", "inherit"])?;
                    }
                }
                "prerequisites" => {
                    record(
                        value,
                        &["packageId", "componentId", "projectId", "blockers"],
                    )?;
                    validate_identity(value, false)?;
                    nullable(&value["projectId"])?;
                    let blockers = rows(&value["blockers"], 3)?;
                    for blocker in blockers {
                        enumeration(
                            blocker,
                            &["scope-review", "permission", "entry-unavailable"],
                        )?;
                    }
                    normalize(value["blockers"].as_array_mut().ok_or_else(invalid)?, |v| {
                        v.as_str().unwrap_or("").into()
                    })?;
                }
                "instances" => {
                    record(
                        value,
                        &[
                            "packageId",
                            "componentId",
                            "projectId",
                            "windowId",
                            "openingId",
                            "status",
                            "activationId",
                            "unavailableRequiredPublications",
                            "history",
                        ],
                    )?;
                    validate_identity(value, false)?;
                    nullable(&value["projectId"])?;
                    nullable(&value["openingId"])?;
                    text(&value["windowId"], 256)?;
                    nullable(&value["activationId"])?;
                    enumeration(&value["status"], &["inactive", "active", "failed"])?;
                    record(&value["history"], &["blocked", "setup"])?;
                    ensure(value["history"]["blocked"].is_boolean())?;
                    enumeration(
                        &value["history"]["setup"],
                        &["not-run", "succeeded", "failed"],
                    )?;
                    if value["status"] == "active" {
                        ensure(
                            !value["activationId"].is_null()
                                && value["history"]["setup"] == "succeeded",
                        )?;
                    } else {
                        ensure(value["activationId"].is_null())?;
                    }
                    for publication in rows(&value["unavailableRequiredPublications"], 64)? {
                        record(publication, &["alias", "activationId"])?;
                        text(&publication["alias"], 256)?;
                        text(&publication["activationId"], 256)?;
                    }
                    normalize(
                        value["unavailableRequiredPublications"]
                            .as_array_mut()
                            .ok_or_else(invalid)?,
                        |v| v["alias"].as_str().unwrap_or("").into(),
                    )?;
                }
                _ => return Err(invalid()),
            }
        }
        normalize(values, |v| match field {
            "artifacts" => v["packageId"].as_str().unwrap_or("").into(),
            "projects" | "windows" => v["id"].as_str().unwrap_or("").into(),
            "applications" => ck(v),
            "instances" => ik(v),
            _ => ctx(v),
        })?;
    }
    validate_coverage(&snapshot)?;
    Ok(snapshot)
}
fn list<'a>(value: &'a Value, field: &str) -> &'a [Value] {
    value[field].as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn component<'a>(snapshot: &'a Value, value: &Value) -> Checked<&'a Value> {
    list(&snapshot["catalog"], "components")
        .iter()
        .find(|c| ck(c) == ck(value))
        .ok_or_else(invalid)
}
fn resolved<'a>(snapshot: &'a Value, value: &Value) -> Checked<&'a Value> {
    list(&snapshot["catalog"]["resolution"], "components")
        .iter()
        .find(|c| ck(c) == ck(value))
        .ok_or_else(invalid)
}
fn validate_coverage(snapshot: &Value) -> Checked<()> {
    let catalog = &snapshot["catalog"];
    let package_ids = list(catalog, "packages")
        .iter()
        .map(|v| v["packageId"].to_string())
        .collect();
    coverage(list(snapshot, "artifacts"), &package_ids, |v| {
        v["packageId"].to_string()
    })?;
    unique(list(snapshot, "artifacts"), |v| v["artifactId"].to_string())?;
    for artifact in list(snapshot, "artifacts") {
        let metadata = list(catalog, "packages")
            .iter()
            .find(|v| v["packageId"] == artifact["packageId"])
            .ok_or_else(invalid)?;
        let fingerprint = list(catalog, "fingerprints")
            .iter()
            .find(|v| v["packageId"] == artifact["packageId"])
            .ok_or_else(invalid)?;
        ensure(
            artifact["version"] == metadata["version"]
                && artifact["fingerprint"] == fingerprint["sha256"],
        )?;
    }
    let mut opening_ids = BTreeSet::new();
    for window in list(snapshot, "windows") {
        let mut registrations = BTreeSet::new();
        for opening in list(window, "openings") {
            ensure(
                list(snapshot, "projects")
                    .iter()
                    .any(|v| v["id"] == opening["projectId"])
                    && opening_ids.insert(opening["id"].to_string())
                    && registrations.insert(opening["projectId"].to_string()),
            )?;
        }
        ensure(
            list(snapshot, "instances")
                .iter()
                .filter(|v| v["windowId"] == window["id"])
                .count()
                <= 16,
        )?;
    }
    let components = list(catalog, "components");
    let component_keys = components.iter().map(ck).collect();
    coverage(list(snapshot, "applications"), &component_keys, ck)?;
    let mut contexts = BTreeSet::new();
    let mut overrides = BTreeSet::new();
    let mut instances = BTreeSet::new();
    for declaration in components {
        let projects: Vec<Value> = if declaration["scope"] == "application" {
            vec![Value::Null]
        } else {
            list(snapshot, "projects")
                .iter()
                .map(|v| v["id"].clone())
                .collect()
        };
        for project in projects {
            let mut context = target(declaration);
            context["projectId"] = project;
            contexts.insert(ctx(&context));
            if declaration["scope"] == "project" {
                overrides.insert(ctx(&context));
            }
        }
        for window in list(snapshot, "windows") {
            let openings = if declaration["scope"] == "application" {
                vec![json!({"id":null,"projectId":null})]
            } else {
                list(window, "openings").to_vec()
            };
            for opening in openings {
                let mut instance = instance_target(declaration);
                instance["projectId"] = opening["projectId"].clone();
                instance["openingId"] = opening["id"].clone();
                instance["windowId"] = window["id"].clone();
                instances.insert(ik(&instance));
            }
        }
    }
    for value in list(snapshot, "overrides") {
        let declaration = component(snapshot, value)?;
        ensure(
            list(snapshot, "projects")
                .iter()
                .any(|p| p["id"] == value["projectId"]),
        )?;
        if declaration["scope"] == "project" {
            overrides.remove(&ctx(value));
        }
    }
    ensure(overrides.is_empty())?;
    coverage(list(snapshot, "prerequisites"), &contexts, ctx)?;
    coverage(list(snapshot, "instances"), &instances, ik)?;
    for observed in list(snapshot, "instances") {
        let declaration = component(snapshot, observed)?;
        let resolution = resolved(snapshot, observed)?;
        for publication in list(observed, "unavailableRequiredPublications") {
            let edge = list(declaration, "dependencies")
                .iter()
                .find(|v| v["alias"] == publication["alias"])
                .ok_or_else(invalid)?;
            let result = list(resolution, "dependencies")
                .iter()
                .find(|v| v["alias"] == publication["alias"])
                .ok_or_else(invalid)?;
            ensure(
                edge["optional"] == false
                    && list(result, "issues").is_empty()
                    && (result["binding"] == "same-window"
                        || result["binding"] == "same-project-opening"),
            )?;
            let mut provider = instance_target(&edge["provider"]);
            provider["windowId"] = observed["windowId"].clone();
            if result["binding"] != "same-window" {
                provider["projectId"] = observed["projectId"].clone();
                provider["openingId"] = observed["openingId"].clone();
            }
            let active = list(snapshot, "instances")
                .iter()
                .find(|v| ik(v) == ik(&provider))
                .ok_or_else(invalid)?;
            ensure(
                active["status"] == "active"
                    && active["activationId"] == publication["activationId"],
            )?;
        }
    }
    Ok(())
}
fn capture_request(request: &Value, snapshot: &Value) -> Checked<()> {
    match request["kind"].as_str() {
        Some("recheck") => record(request, &["kind"]),
        Some("retry") => {
            record(request, &["kind", "instance"])?;
            let value = &request["instance"];
            record(value, INSTANCE)?;
            validate_identity(value, false)?;
            nullable(&value["projectId"])?;
            nullable(&value["openingId"])?;
            text(&value["windowId"], 256)?;
            ensure(
                list(snapshot, "instances")
                    .iter()
                    .any(|v| ik(v) == ik(value)),
            )
        }
        Some("application-choice" | "project-choice") => {
            let application = request["kind"] == "application-choice";
            record(
                request,
                if application {
                    &["kind", "component", "choice"]
                } else {
                    &["kind", "component", "projectId", "choice"]
                },
            )?;
            record(&request["component"], ID)?;
            validate_identity(&request["component"], false)?;
            let selected = component(snapshot, &request["component"])?;
            if application {
                enumeration(&request["choice"], &["enabled", "disabled"])
            } else {
                text(&request["projectId"], 256)?;
                ensure(
                    selected["scope"] == "project"
                        && list(snapshot, "projects")
                            .iter()
                            .any(|v| v["id"] == request["projectId"]),
                )?;
                enumeration(&request["choice"], &["inherit", "enabled", "disabled"])
            }
        }
        _ => Err(invalid()),
    }
}

#[derive(Clone)]
struct Context {
    target: Value,
    declaration: Value,
    application: Value,
    project: Value,
    before: Value,
    required: Vec<usize>,
    blockers: Vec<Value>,
}
impl Context {
    fn effective(&self) -> Value {
        if self.project.is_null() || self.project == "inherit" {
            self.application.clone()
        } else {
            self.project.clone()
        }
    }
}
struct Instance {
    target: Value,
    observed: Value,
    context: usize,
    required: Vec<usize>,
    blockers: Vec<Value>,
    action: &'static str,
}
fn create_contexts(snapshot: &Value) -> Checked<Vec<Context>> {
    let mut contexts = Vec::new();
    for prerequisite in list(snapshot, "prerequisites") {
        let declaration = component(snapshot, prerequisite)?.clone();
        let application = list(snapshot, "applications")
            .iter()
            .find(|v| ck(v) == ck(prerequisite))
            .ok_or_else(invalid)?["choice"]
            .clone();
        let project = if declaration["scope"] == "application" {
            Value::Null
        } else {
            list(snapshot, "overrides")
                .iter()
                .find(|v| ctx(v) == ctx(prerequisite))
                .ok_or_else(invalid)?["choice"]
                .clone()
        };
        let mut context = Context {
            target: target(prerequisite),
            declaration,
            application,
            project,
            before: Value::Null,
            required: vec![],
            blockers: vec![],
        };
        context.before = context.effective();
        contexts.push(context);
    }
    for index in 0..contexts.len() {
        let resolution = resolved(snapshot, &contexts[index].target)?;
        let mut required = Vec::new();
        for edge in list(&contexts[index].declaration, "dependencies") {
            if edge["optional"] == true {
                continue;
            }
            let result = list(resolution, "dependencies")
                .iter()
                .find(|v| v["alias"] == edge["alias"])
                .ok_or_else(invalid)?;
            if !list(result, "issues").is_empty() {
                continue;
            }
            ensure(
                result["binding"] == "same-window" || result["binding"] == "same-project-opening",
            )?;
            let mut provider = target(&edge["provider"]);
            if result["binding"] != "same-window" {
                provider["projectId"] = contexts[index].target["projectId"].clone();
            }
            let provider_index = contexts
                .iter()
                .position(|c| ctx(&c.target) == ctx(&provider))
                .ok_or_else(invalid)?;
            required.push(provider_index);
        }
        contexts[index].required = required;
    }
    Ok(contexts)
}
fn include_required(
    index: usize,
    contexts: &mut [Context],
    snapshot: &Value,
    visited: &mut BTreeSet<usize>,
    changes: &mut Vec<Value>,
) -> Checked<()> {
    if !visited.insert(index) || contexts[index].effective() != "enabled" {
        return Ok(());
    }
    if !list(resolved(snapshot, &contexts[index].target)?, "blockers").is_empty() {
        return Ok(());
    }
    for provider_index in contexts[index].required.clone() {
        let provider = &mut contexts[provider_index];
        if provider.effective() != "enabled" {
            let application = provider.declaration["scope"] == "application";
            changes.push(json!({"component":identity(&provider.target),"projectId":if application { Value::Null } else { provider.target["projectId"].clone() },"before":if application { provider.application.clone() } else { provider.project.clone() },"after":"enabled","reason":"required-provider"}));
            if application {
                provider.application = json!("enabled");
            } else {
                provider.project = json!("enabled");
            }
        }
        include_required(provider_index, contexts, snapshot, visited, changes)?;
    }
    Ok(())
}
fn compose(
    snapshot: &Value,
    request: &Value,
    contexts: &mut [Context],
) -> Checked<(Vec<Value>, BTreeSet<usize>)> {
    let mut changes = Vec::new();
    let mut candidates = BTreeSet::new();
    if request["kind"] == "retry" || request["kind"] == "recheck" {
        return Ok((changes, candidates));
    }
    let application = request["kind"] == "application-choice";
    let mut roots = Vec::new();
    for (index, context) in contexts.iter_mut().enumerate() {
        if ck(&context.target) != ck(&request["component"]) {
            continue;
        }
        if application {
            context.application = request["choice"].clone();
            if context.project.is_null() || context.project == "inherit" {
                roots.push(index);
            }
        } else if context.target["projectId"] == request["projectId"] {
            context.project = request["choice"].clone();
            roots.push(index);
        }
    }
    let project_id = if application {
        Value::Null
    } else {
        request["projectId"].clone()
    };
    let before = list(
        snapshot,
        if application {
            "applications"
        } else {
            "overrides"
        },
    )
    .iter()
    .find(|v| ck(v) == ck(&request["component"]) && (application || v["projectId"] == project_id))
    .ok_or_else(invalid)?["choice"]
        .clone();
    if before != request["choice"] {
        changes.push(json!({"component":request["component"],"projectId":project_id,"before":before,"after":request["choice"],"reason":"requested"}));
    }
    let mut reviewed = BTreeSet::new();
    for root in roots {
        candidates.insert(root);
        include_required(root, contexts, snapshot, &mut reviewed, &mut changes)?;
    }
    let mut impact = BTreeSet::new();
    for (index, context) in contexts.iter().enumerate() {
        if context.before != context.effective() {
            impact.insert(index);
            candidates.insert(index);
        }
    }
    loop {
        let mut added = false;
        for (index, context) in contexts.iter().enumerate() {
            if !impact.contains(&index) && context.required.iter().any(|p| impact.contains(p)) {
                impact.insert(index);
                candidates.insert(index);
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    Ok((changes, candidates))
}
fn has_provider(blockers: &[Value], provider: &Value) -> bool {
    blockers
        .iter()
        .any(|v| v["code"] == "required-provider" && ctx(&v["provider"]) == ctx(provider))
}
fn populate(snapshot: &Value, contexts: &mut [Context]) -> Checked<()> {
    for context in contexts.iter_mut() {
        let choice = context.effective();
        if choice != "enabled" {
            context.blockers.push(json!({"code":choice}));
        }
        let resolution = resolved(snapshot, &context.target)?;
        if !list(resolution, "blockers").is_empty() {
            context
                .blockers
                .push(json!({"code":"static","reasons":resolution["blockers"]}));
        }
        let prerequisite = list(snapshot, "prerequisites")
            .iter()
            .find(|v| ctx(v) == ctx(&context.target))
            .ok_or_else(invalid)?;
        for code in list(prerequisite, "blockers") {
            context.blockers.push(json!({"code":code}));
        }
        if !list(&context.declaration, "permissions").is_empty() {
            context.blockers.push(json!({"code":"native-unavailable"}));
        }
        if !list(&context.declaration, "styles").is_empty() {
            context.blockers.push(json!({"code":"styles-unavailable"}));
        }
    }
    for _ in 0..contexts.len() {
        for index in 0..contexts.len() {
            for provider in contexts[index].required.clone() {
                if !contexts[provider].blockers.is_empty()
                    && !has_provider(&contexts[index].blockers, &contexts[provider].target)
                {
                    let blocker =
                        json!({"code":"required-provider","provider":contexts[provider].target});
                    contexts[index].blockers.push(blocker);
                }
            }
        }
    }
    Ok(())
}
fn include_instance(
    index: usize,
    instances: &[Instance],
    contexts: &[Context],
    included: &mut BTreeSet<usize>,
) {
    if contexts[instances[index].context].effective() != "enabled" || !included.insert(index) {
        return;
    }
    for provider in &instances[index].required {
        include_instance(*provider, instances, contexts, included);
    }
}
fn visit(
    index: usize,
    instances: &[Instance],
    visiting: &mut BTreeSet<usize>,
    visited: &mut BTreeSet<usize>,
    ordered: &mut Vec<usize>,
) -> Checked<()> {
    if visited.contains(&index) {
        return Ok(());
    }
    if !visiting.insert(index) {
        return ensure(
            instances[index]
                .blockers
                .iter()
                .any(|v| v["code"] == "static"),
        );
    }
    for provider in &instances[index].required {
        visit(*provider, instances, visiting, visited, ordered)?;
    }
    visiting.remove(&index);
    visited.insert(index);
    ordered.push(index);
    Ok(())
}

/// Compute the complete TypeScript EnablementPreview JSON shape from trusted
/// adapter-built data. This performs no I/O, writes, callbacks or authorization.
pub fn preview(snapshot: &Value, request: &Value) -> Result<Value, String> {
    let snapshot = capture(snapshot)?;
    capture_request(request, &snapshot)?;
    let mut contexts = create_contexts(&snapshot)?;
    let (changes, candidates) = compose(&snapshot, request, &mut contexts)?;
    populate(&snapshot, &mut contexts)?;
    let mut instances = Vec::new();
    for observed in list(&snapshot, "instances") {
        let context = contexts
            .iter()
            .position(|c| ctx(&c.target) == ctx(observed))
            .ok_or_else(invalid)?;
        instances.push(Instance {
            target: instance_target(observed),
            observed: observed.clone(),
            context,
            required: vec![],
            blockers: contexts[context].blockers.clone(),
            action: "none",
        });
    }
    for index in 0..instances.len() {
        for provider in &contexts[instances[index].context].required {
            let mut target = instance_target(&contexts[*provider].target);
            target["windowId"] = instances[index].target["windowId"].clone();
            if !target["projectId"].is_null() {
                target["openingId"] = instances[index].target["openingId"].clone();
            }
            let provider_index = instances
                .iter()
                .position(|v| ik(&v.target) == ik(&target))
                .ok_or_else(invalid)?;
            instances[index].required.push(provider_index);
        }
    }
    let mut explicit = BTreeSet::new();
    if request["kind"] == "retry" {
        let index = instances
            .iter()
            .position(|v| ik(&v.target) == ik(&request["instance"]))
            .ok_or_else(invalid)?;
        include_instance(index, &instances, &contexts, &mut explicit);
    }
    let mut selected = BTreeSet::new();
    let mut requirements = BTreeSet::new();
    for (index, instance) in instances.iter().enumerate() {
        if request["kind"] == "recheck" || (request["kind"] == "retry" && explicit.contains(&index))
        {
            selected.insert(index);
        } else if request["kind"] != "retry" && candidates.contains(&instance.context) {
            selected.insert(index);
            include_instance(index, &instances, &contexts, &mut requirements);
        }
    }
    selected.extend(requirements);
    for index in 0..instances.len() {
        let observed = &instances[index].observed;
        let context = &contexts[instances[index].context];
        let mut blockers = instances[index].blockers.clone();
        for publication in list(observed, "unavailableRequiredPublications") {
            let edge = list(&context.declaration, "dependencies")
                .iter()
                .find(|v| v["alias"] == publication["alias"])
                .ok_or_else(invalid)?;
            let provider = instances[index]
                .required
                .iter()
                .find(|p| ck(&instances[**p].target) == ck(&edge["provider"]))
                .ok_or_else(invalid)?;
            blockers.push(json!({"code":"required-publication","alias":publication["alias"],"provider":contexts[instances[*provider].context].target}));
        }
        if observed["status"] != "active" && !explicit.contains(&index) {
            if observed["history"]["setup"] == "failed" {
                blockers.push(json!({"code":"activation-failed"}));
            } else if observed["history"]["blocked"] == true && snapshot["retryPolicy"] == "manual"
            {
                blockers.push(json!({"code":"manual-retry"}));
            }
        }
        instances[index].blockers = blockers;
    }
    for _ in 0..instances.len() {
        for index in 0..instances.len() {
            for provider in instances[index].required.clone() {
                if !instances[provider].blockers.is_empty()
                    && !has_provider(&instances[index].blockers, &instances[provider].target)
                {
                    let blocker = json!({"code":"required-provider","provider":contexts[instances[provider].context].target});
                    instances[index].blockers.push(blocker);
                }
            }
        }
    }
    let mut ordered = Vec::new();
    let mut visited = BTreeSet::new();
    let mut visiting = BTreeSet::new();
    for index in 0..instances.len() {
        visit(index, &instances, &mut visiting, &mut visited, &mut ordered)?;
    }
    let mut starts = Vec::new();
    for index in &ordered {
        let instance = &mut instances[*index];
        if !selected.contains(index) {
            continue;
        }
        if instance.observed["status"] != "active" && instance.blockers.is_empty() {
            instance.action = "start";
            starts.push(instance.target.clone());
        } else if instance.observed["status"] == "active"
            && !instance.blockers.is_empty()
            && request["kind"] != "retry"
        {
            instance.action = "stop";
        }
    }
    for index in &ordered {
        if instances[*index].observed["status"] == "active"
            && instances[*index]
                .required
                .iter()
                .any(|p| instances[*p].action == "stop")
        {
            instances[*index].action = "stop";
        }
    }
    let stops: Vec<_> = ordered
        .iter()
        .rev()
        .filter(|i| instances[**i].action == "stop")
        .map(|i| instances[*i].target.clone())
        .collect();
    let provider_changes = changes.iter().any(|v| v["reason"] == "required-provider");
    let cascade_stops = instances.iter().any(|v| {
        let choice_request =
            request["kind"] == "application-choice" || request["kind"] == "project-choice";
        let direct = choice_request
            && ck(&v.target) == ck(&request["component"])
            && (request["kind"] == "application-choice"
                || v.target["projectId"] == request["projectId"]);
        v.action == "stop" && !direct && v.blockers.iter().any(|b| b["code"] == "required-provider")
    });
    let context_previews: Vec<_> = contexts
        .iter()
        .map(|c| {
            let mut value = c.target.clone();
            value["displayName"] = c.declaration["displayName"].clone();
            value["projectName"] = list(&snapshot, "projects")
                .iter()
                .find(|p| p["id"] == c.target["projectId"])
                .map(|p| p["name"].clone())
                .unwrap_or(Value::Null);
            value["applicationChoice"] = c.application.clone();
            value["projectChoice"] = c.project.clone();
            value["before"] = c.before.clone();
            value["effective"] = c.effective();
            value["blockers"] = json!(c.blockers);
            value["required"] = json!(c
                .required
                .iter()
                .map(|p| contexts[*p].target.clone())
                .collect::<Vec<_>>());
            value
        })
        .collect();
    let instance_previews: Vec<_> = instances
        .iter()
        .map(|i| {
            let mut value = i.target.clone();
            value["windowName"] = list(&snapshot, "windows")
                .iter()
                .find(|w| w["id"] == i.target["windowId"])
                .map(|w| w["name"].clone())
                .unwrap_or(Value::Null);
            value["observed"] = i.observed.clone();
            value["blockers"] = json!(i.blockers);
            value["action"] = json!(i.action);
            value
        })
        .collect();
    ensure(changes.len() <= 40)?;
    let result = json!({"source":snapshot["source"],"request":request,"changes":changes,"contexts":context_previews,"instances":instance_previews,"starts":starts,"stops":stops,"requiresConsent":provider_changes || cascade_stops});
    serialize_bounded(&result, 1024 * 1024)?;
    Ok(result)
}

#[cfg(test)]
#[path = "enablement_planner_tests.rs"]
mod tests;
