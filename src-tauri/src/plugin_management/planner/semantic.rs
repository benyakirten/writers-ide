//! Source-neutral enablement semantics for private, adapter-created graphs.
//!
//! The parent adapter validates and bounds the snapshot and request before calling
//! `preview`. This is not a JSON input validator or an IPC entry point. Installed
//! packages must still pass the fixture adapter's strict artifact capture.
//!
//! The snapshot supplies `source`, `catalog.components`,
//! `catalog.resolution.components`, `projects`, `windows`, `applications`,
//! `overrides`, `prerequisites`, `instances` and `retryPolicy`. Declarations carry
//! identity, display name, scope, dependencies, permissions and styles. Resolution
//! rows carry static blockers and dependency bindings/issues. Choices, contexts,
//! windows/openings and instance observations must have complete, unique, coherent
//! coverage. Instances include status, activation identity, required-publication
//! availability and blocked/setup history. The request is an adapter-validated
//! recheck, exact-instance retry, application choice or project choice.
//!
//! Adapters supply normalized safe integers and deterministic ECMAScript UTF-16
//! key ordering, including nested observations. The core preserves that order.
//! Artifact provenance is adapter-owned; this module never reads artifacts.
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
fn ck(value: &Value) -> String {
    key(value, ID)
}
fn ctx(value: &Value) -> String {
    key(value, CONTEXT)
}
fn ik(value: &Value) -> String {
    key(value, INSTANCE)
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

/// Compute the preview from a complete graph already validated by the parent
/// adapter. This performs no I/O, writes, callbacks or authorization.
pub(super) fn preview(snapshot: &Value, request: &Value) -> Result<Value, String> {
    let mut contexts = create_contexts(snapshot)?;
    let (changes, candidates) = compose(snapshot, request, &mut contexts)?;
    populate(snapshot, &mut contexts)?;
    let mut instances = Vec::new();
    for observed in list(snapshot, "instances") {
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
            value["projectName"] = list(snapshot, "projects")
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
            value["windowName"] = list(snapshot, "windows")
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
