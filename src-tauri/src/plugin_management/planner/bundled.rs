use super::{semantic, Capture, ReviewPlan, SystemPlan, WriteIntent};
use crate::plugin_management::{wire, Component, InstanceId, Policy, ProtocolError};
use crate::plugin_registry::{
    BlockedActivationPolicy, BundledCatalogId, BundledChoiceEdit, BundledComponent,
    BundledManagementRead,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

fn invalid() -> ProtocolError {
    ProtocolError::InvalidInput
}
fn encode<T: serde::Serialize>(value: &T) -> Result<Value, ProtocolError> {
    serde_json::to_value(value).map_err(|_| invalid())
}
fn decode<T: DeserializeOwned>(value: Value) -> Result<T, ProtocolError> {
    serde_json::from_value(value).map_err(|_| invalid())
}
fn registry_component(component: &Component) -> BundledComponent {
    match component {
        Component::EditorIntegration => BundledComponent::EditorIntegration,
        Component::BasicMenu => BundledComponent::BasicMenu,
    }
}
fn policy(policy: &Policy) -> BlockedActivationPolicy {
    match policy {
        Policy::Automatic => BlockedActivationPolicy::Automatic,
        Policy::Manual => BlockedActivationPolicy::Manual,
    }
}
fn identity(component: &Component) -> Value {
    match component {
        Component::EditorIntegration => {
            json!({"packageId":"@writers-ide/word-processing","componentId":"editor"})
        }
        Component::BasicMenu => {
            json!({"packageId":"@writers-ide/basic-menu","componentId":"toolbar"})
        }
    }
}
fn component(value: &Value) -> Result<Component, ProtocolError> {
    for component in [Component::EditorIntegration, Component::BasicMenu] {
        let id = identity(&component);
        if value["packageId"] == id["packageId"] && value["componentId"] == id["componentId"] {
            return Ok(component);
        }
    }
    Err(invalid())
}
fn target(component: &Component) -> Value {
    let mut value = identity(component);
    value["projectId"] = Value::Null;
    value["windowId"] = json!("bundled-workspace");
    value["openingId"] = Value::Null;
    value
}
fn enabled(read: &BundledManagementRead, component: &Component) -> bool {
    match component {
        Component::EditorIntegration => read.choices.editor_enabled,
        Component::BasicMenu => read.choices.menu_enabled,
    }
}
fn choice(enabled: bool) -> &'static str {
    if enabled {
        "enabled"
    } else {
        "disabled"
    }
}
fn observed<'a>(
    observation: &'a wire::Observation,
    component: &Component,
) -> &'a wire::InstanceObservation {
    match component {
        Component::EditorIntegration => &observation.0.editor_integration,
        Component::BasicMenu => &observation.0.basic_menu,
    }
}
fn handle<'a>(targets: &'a wire::InstanceTargets, component: &Component) -> &'a Option<InstanceId> {
    match component {
        Component::EditorIntegration => &targets.editor_integration.0,
        Component::BasicMenu => &targets.basic_menu.0,
    }
}

pub(super) fn capture(
    read: &BundledManagementRead,
    observation: &wire::Observation,
    targets: &wire::InstanceTargets,
) -> Result<Capture, ProtocolError> {
    // Internal Rust constructors can bypass the wire's cross-field and list checks.
    let observation: wire::Observation = decode(encode(observation)?)?;
    if read.choices.catalog != BundledCatalogId::V1 {
        return Err(invalid());
    }
    if observation.0.source_revision.get() != read.choices.stamp.revision().value() as u64
        || !observation.0.planning_current
    {
        return Err(ProtocolError::Stale);
    }
    if !observation.0.recorder_healthy {
        return Err(ProtocolError::Unavailable);
    }
    if observation.0.entered || observation.0.owned_execution.0.is_some() {
        return Err(ProtocolError::Busy);
    }
    // Complete current observations exist for both registered slots. Both handles
    // must therefore have been issued by the native owner, independently of status.
    if targets.editor_integration.0.is_none() || targets.basic_menu.0.is_none() {
        return Err(ProtocolError::Stale);
    }
    if targets.editor_integration == targets.basic_menu {
        return Err(invalid());
    }
    Ok(Capture {
        stamp: read.choices.stamp.clone(),
        observation,
        targets: targets.clone(),
        editor_enabled: read.choices.editor_enabled,
        menu_enabled: read.choices.menu_enabled,
        policy: read.blocked_activation_policy,
    })
}

/// Only this adapter constructs graphs. No artifact identities or native IDs are
/// projected into them. The single window name is a structural semantic key.
fn graph(
    catalog: &wire::Catalog,
    read: &BundledManagementRead,
    capture: &Capture,
) -> Result<Value, ProtocolError> {
    let descriptor: wire::Catalog = decode(encode(catalog)?)?;
    let descriptor = encode(&descriptor)?;
    let mut declarations = descriptor["components"]
        .as_array()
        .ok_or_else(invalid)?
        .clone();
    declarations.sort_by(|a, b| {
        (a["packageId"].as_str(), a["componentId"].as_str())
            .cmp(&(b["packageId"].as_str(), b["componentId"].as_str()))
    });
    let mut resolutions = Vec::new();
    let mut applications = Vec::new();
    let mut prerequisites = Vec::new();
    let mut instances = Vec::new();
    for declaration in &mut declarations {
        let component = component(declaration)?;
        declaration["displayName"] = json!(match component {
            Component::EditorIntegration => "Editor integration",
            Component::BasicMenu => "Basic Menu",
        });
        let dependencies = declaration["dependencies"].as_array().ok_or_else(invalid)?;
        let bindings: Vec<_> = dependencies
            .iter()
            .map(|edge| json!({"alias":edge["alias"],"binding":"same-window","issues":[]}))
            .collect();
        let mut resolution = identity(&component);
        resolution["blockers"] = json!([]);
        resolution["dependencies"] = json!(bindings);
        resolutions.push(resolution);
        let mut application = identity(&component);
        application["choice"] = json!(choice(enabled(read, &component)));
        applications.push(application);
        let mut prerequisite = identity(&component);
        prerequisite["projectId"] = Value::Null;
        prerequisite["blockers"] = json!([]);
        prerequisites.push(prerequisite);
        let mut instance = encode(observed(&capture.observation, &component))?;
        let fields = target(&component);
        instance
            .as_object_mut()
            .ok_or_else(invalid)?
            .extend(fields.as_object().ok_or_else(invalid)?.clone());
        instances.push(instance);
    }
    Ok(json!({
        "source":{"revision":capture.stamp.revision().value().to_string()},
        "catalog":{"components":declarations,"resolution":{"components":resolutions}},
        "projects":[],"windows":[{"id":"bundled-workspace","name":"Workspace","openings":[]}],
        "applications":applications,"overrides":[],"prerequisites":prerequisites,"instances":instances,
        "retryPolicy":match read.blocked_activation_policy {
            BlockedActivationPolicy::Automatic => "automatic",
            BlockedActivationPolicy::Manual => "manual",
        }
    }))
}

fn retry_component(
    target: &InstanceId,
    targets: &wire::InstanceTargets,
) -> Result<Component, ProtocolError> {
    for component in [Component::EditorIntegration, Component::BasicMenu] {
        if handle(targets, &component).as_ref() == Some(target) {
            return Ok(component);
        }
    }
    Err(ProtocolError::Stale)
}
fn blockers(value: &Value) -> Result<wire::List<wire::BlockerCode, 8>, ProtocolError> {
    let rows = value.as_array().ok_or_else(invalid)?;
    let codes: Vec<Value> = rows.iter().map(|row| row["code"].clone()).collect();
    decode(json!(codes))
}
fn row<'a>(result: &'a Value, field: &str, wanted: &Component) -> Result<&'a Value, ProtocolError> {
    result[field]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .find(|value| component(value).as_ref() == Ok(wanted))
        .ok_or_else(invalid)
}
fn components(value: &Value) -> Result<wire::List<Component, 2>, ProtocolError> {
    let rows = value.as_array().ok_or_else(invalid)?;
    let components: Result<Vec<_>, _> = rows.iter().map(component).collect();
    decode(encode(&components?)?)
}
fn context(result: &Value, component: &Component) -> Result<wire::ContextEffect, ProtocolError> {
    let row = row(result, "contexts", component)?;
    let required = components(&row["required"])?;
    Ok(wire::ContextEffect {
        before: row["before"] == "enabled",
        effective: row["effective"] == "enabled",
        blockers: blockers(&row["blockers"])?,
        required: decode(encode(&required)?)?,
    })
}
fn instance(
    result: &Value,
    capture: &Capture,
    component: &Component,
) -> Result<wire::InstanceEffect, ProtocolError> {
    let row = row(result, "instances", component)?;
    Ok(wire::InstanceEffect {
        observed: observed(&capture.observation, component).clone(),
        blockers: blockers(&row["blockers"])?,
        action: decode(row["action"].clone())?,
    })
}
fn work(
    effect: &wire::InstanceEffect,
    capture: &Capture,
    component: &Component,
    retry: bool,
) -> wire::ComponentWork {
    wire::ComponentWork {
        action: effect.action,
        target: wire::Nullable(handle(&capture.targets, component).clone()),
        activation_id: effect.observed.activation_id.clone(),
        allow_retry: retry,
    }
}
fn project(
    result: &Value,
    capture: Capture,
    retry: Option<&Component>,
    read: &BundledManagementRead,
) -> Result<SystemPlan, ProtocolError> {
    let contexts = wire::ContextEffects {
        editor_integration: context(result, &Component::EditorIntegration)?,
        basic_menu: context(result, &Component::BasicMenu)?,
    };
    let instances = wire::InstanceEffects {
        editor_integration: instance(result, &capture, &Component::EditorIntegration)?,
        basic_menu: instance(result, &capture, &Component::BasicMenu)?,
    };
    // Match semantic include_instance exactly: disabled roots/providers cannot
    // enter the explicit Retry closure, and consumer Retry never reaches siblings.
    let menu_retry = retry == Some(&Component::BasicMenu) && read.choices.menu_enabled;
    let editor_retry =
        read.choices.editor_enabled && (retry == Some(&Component::EditorIntegration) || menu_retry);
    let work = wire::Work {
        editor_integration: work(
            &instances.editor_integration,
            &capture,
            &Component::EditorIntegration,
            editor_retry,
        ),
        basic_menu: work(
            &instances.basic_menu,
            &capture,
            &Component::BasicMenu,
            menu_retry,
        ),
    };
    Ok(SystemPlan {
        capture,
        contexts,
        instances,
        work,
        starts: components(&result["starts"])?,
        stops: components(&result["stops"])?,
    })
}

pub(super) fn recheck(
    catalog: &wire::Catalog,
    read: &BundledManagementRead,
    observation: &wire::Observation,
    targets: &wire::InstanceTargets,
) -> Result<SystemPlan, ProtocolError> {
    let capture = capture(read, observation, targets)?;
    let graph = graph(catalog, read, &capture)?;
    let result = semantic::preview(&graph, &json!({"kind":"recheck"})).map_err(|_| invalid())?;
    project(&result, capture, None, read)
}

pub(super) fn preview(
    catalog: &wire::Catalog,
    read: &BundledManagementRead,
    observation: &wire::Observation,
    targets: &wire::InstanceTargets,
    request: &wire::ReviewRequest,
) -> Result<ReviewPlan, ProtocolError> {
    let capture = capture(read, observation, targets)?;
    let graph = graph(catalog, read, &capture)?;
    let retry = match request {
        wire::ReviewRequest::Retry { target } => Some(retry_component(target, targets)?),
        _ => None,
    };
    let semantic_request = match request {
        wire::ReviewRequest::Choice { component, enabled } => json!({
            "kind":"application-choice","component":identity(component),"choice":choice(*enabled)
        }),
        wire::ReviewRequest::Retry { .. } => {
            json!({"kind":"retry","instance":target(retry.as_ref().ok_or_else(invalid)?)})
        }
        wire::ReviewRequest::Policy { .. } => json!({"kind":"recheck"}),
    };
    let mut result = semantic::preview(&graph, &semantic_request).map_err(|_| invalid())?;
    // Policy review describes only the durable policy write. A subsequent system
    // recheck must acquire the saved policy and its new source revision separately.
    if matches!(request, wire::ReviewRequest::Policy { .. }) {
        result["starts"] = json!([]);
        result["stops"] = json!([]);
        for row in result["instances"].as_array_mut().ok_or_else(invalid)? {
            row["action"] = json!("none");
        }
    }
    let projected = project(&result, capture, retry.as_ref(), read)?;
    let mut changes = Vec::new();
    let mut edits = Vec::new();
    for change in result["changes"].as_array().ok_or_else(invalid)? {
        let component = component(&change["component"])?;
        let before = change["before"] == "enabled";
        let after = change["after"] == "enabled";
        edits.push(BundledChoiceEdit {
            component: registry_component(&component),
            expected: before,
            enabled: after,
        });
        changes.push(wire::ChoiceDelta {
            component,
            before,
            after,
        });
    }
    let write = match request {
        wire::ReviewRequest::Choice {
            component,
            enabled: requested,
        } => {
            if edits.is_empty() {
                edits.push(BundledChoiceEdit {
                    component: registry_component(component),
                    expected: enabled(read, component),
                    enabled: *requested,
                });
            }
            WriteIntent::Choices(edits)
        }
        wire::ReviewRequest::Retry { .. } => WriteIntent::None,
        wire::ReviewRequest::Policy { policy: requested } => WriteIntent::Policy {
            expected: read.blocked_activation_policy,
            policy: policy(requested),
        },
    };
    let plan = wire::Plan(wire::PlanFields {
        request: request.clone(),
        changes: wire::List(changes),
        contexts: projected.contexts,
        instances: projected.instances,
        starts: projected.starts,
        stops: projected.stops,
        requires_consent: result["requiresConsent"].as_bool().ok_or_else(invalid)?,
    });
    let plan = decode(encode(&plan)?)?;
    Ok(ReviewPlan {
        capture: projected.capture,
        plan,
        work: projected.work,
        write,
    })
}
