use super::*;
use crate::plugin_integrity::IntegrityLimits;
use crate::plugin_management::{Component, InstanceId, Policy};
use crate::plugin_registry::{BundledComponent, Registry, RegistryCapacity, RegistryLimits};
use serde_json::json;

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}
fn limits() -> RegistryLimits {
    RegistryLimits {
        integrity: IntegrityLimits::default(),
        max_rows: 100,
        max_snapshot_bytes: 1024 * 1024,
        max_text_bytes: 65536,
        max_location_bytes: 4096,
        max_review_items: 100,
    }
}
fn native_read(revision: i64) -> BundledManagementRead {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.sqlite");
    let capacity = RegistryCapacity::with_observers(4, 4, 4).unwrap();
    let session = run(Registry::create(path.clone(), limits(), capacity)).unwrap();
    run(session.handle.ensure_bundled_configuration()).unwrap();
    run(session.owner.shutdown()).unwrap();
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute(
            "UPDATE host_settings SET enablement_review_revision=?1",
            [revision],
        )
        .unwrap();
    drop(connection);
    let capacity = RegistryCapacity::with_observers(4, 4, 4).unwrap();
    let session = run(Registry::open(path, limits(), capacity)).unwrap();
    let read = run(session.handle.read_bundled_management())
        .unwrap()
        .unwrap();
    run(session.owner.shutdown()).unwrap();
    read
}
fn observation(read: &BundledManagementRead) -> wire::Observation {
    let instance = json!({"status":"inactive","activationId":null,
        "history":{"blocked":false,"setup":"not-run"},"unavailableRequiredPublications":[]});
    serde_json::from_value(json!({
        "generation":"0","sourceRevision":read.choices.stamp.revision().value().to_string(),
        "planningCurrent":true,"recorderHealthy":true,"entered":false,
        "executionHighwater":"0","ownedExecution":null,
        "editorIntegration":instance,"basicMenu":instance
    }))
    .unwrap()
}
fn targets() -> wire::InstanceTargets {
    wire::InstanceTargets {
        editor_integration: wire::Nullable(Some(InstanceId::parse(&"1".repeat(32)).unwrap())),
        basic_menu: wire::Nullable(Some(InstanceId::parse(&"2".repeat(32)).unwrap())),
    }
}
fn review(
    read: &BundledManagementRead,
    observation: &wire::Observation,
    request: wire::ReviewRequest,
) -> ReviewPlan {
    preview(
        &wire::Catalog::compiled(),
        read,
        observation,
        &targets(),
        &request,
    )
    .unwrap()
}
fn system(read: &BundledManagementRead, observation: &wire::Observation) -> SystemPlan {
    recheck(&wire::Catalog::compiled(), read, observation, &targets()).unwrap()
}
fn active(instance: &mut wire::InstanceObservation, id: &str) {
    instance.status = wire::InstanceStatus::Active;
    instance.activation_id = wire::Nullable(Some(wire::ActivationId::new(id).unwrap()));
    instance.history.setup = wire::Setup::Succeeded;
}
fn retry(component: Component) -> wire::ReviewRequest {
    let targets = targets();
    let target = match component {
        Component::EditorIntegration => targets.editor_integration.0.unwrap(),
        Component::BasicMenu => targets.basic_menu.0.unwrap(),
    };
    wire::ReviewRequest::Retry { target }
}

#[test]
fn all_saved_choices_and_explicit_choice_combinations() {
    let original = native_read(1);
    for editor_enabled in [false, true] {
        for menu_enabled in [false, true] {
            let mut read = original.clone();
            read.choices.editor_enabled = editor_enabled;
            read.choices.menu_enabled = menu_enabled;
            let observation = observation(&read);
            let startup = system(&read, &observation);
            let expected = match (editor_enabled, menu_enabled) {
                (false, _) => vec![],
                (true, false) => vec![Component::EditorIntegration],
                (true, true) => vec![Component::EditorIntegration, Component::BasicMenu],
            };
            assert_eq!(startup.starts.0, expected);
            assert!(!startup.work.editor_integration.allow_retry);
            assert!(!startup.work.basic_menu.allow_retry);
            assert!(startup.capture.stamp.same_provenance(&read.choices.stamp));
            for component in [Component::EditorIntegration, Component::BasicMenu] {
                for enabled in [false, true] {
                    let request = wire::ReviewRequest::Choice {
                        component: component.clone(),
                        enabled,
                    };
                    let result = review(&read, &observation, request.clone());
                    assert_eq!(result.plan.0.request, request);
                    let WriteIntent::Choices(edits) = &result.write else {
                        panic!("missing choice write")
                    };
                    assert!(!edits.is_empty());
                    assert!(edits.len() <= 2);
                    let provider_enable =
                        component == Component::BasicMenu && enabled && !editor_enabled;
                    assert_eq!(result.plan.0.requires_consent, provider_enable);
                    let editor_after = if component == Component::EditorIntegration {
                        enabled
                    } else {
                        editor_enabled || enabled
                    };
                    let menu_after = if component == Component::BasicMenu {
                        enabled
                    } else {
                        menu_enabled
                    };
                    assert_eq!(
                        result.plan.0.contexts.editor_integration.effective,
                        editor_after
                    );
                    assert_eq!(result.plan.0.contexts.basic_menu.effective, menu_after);
                    assert!(!result.work.editor_integration.allow_retry);
                    assert!(!result.work.basic_menu.allow_retry);
                    let encoded = serde_json::to_value(&result.plan).unwrap();
                    let roundtrip: wire::Plan = serde_json::from_value(encoded.clone()).unwrap();
                    assert_eq!(roundtrip, result.plan);
                    let text = encoded.to_string();
                    assert!(!text.contains("artifact"));
                    assert!(!text.contains("packageId"));
                    assert!(!text.contains("namespace"));
                }
            }
        }
    }
}

#[test]
fn dependent_consent_stop_order_and_choice_preservation() {
    let read = native_read(1);
    let mut observation = observation(&read);
    active(&mut observation.0.editor_integration, "provider");
    active(&mut observation.0.basic_menu, "consumer");
    let result = review(
        &read,
        &observation,
        wire::ReviewRequest::Choice {
            component: Component::EditorIntegration,
            enabled: false,
        },
    );
    assert!(result.plan.0.requires_consent);
    assert_eq!(
        result.plan.0.stops.0,
        vec![Component::BasicMenu, Component::EditorIntegration]
    );
    assert!(result.plan.0.starts.0.is_empty());
    assert_eq!(result.plan.0.changes.0.len(), 1);
    assert!(result.plan.0.contexts.basic_menu.effective);
    assert_eq!(
        result.plan.0.instances.basic_menu.blockers.0,
        vec![wire::BlockerCode::RequiredProvider]
    );
    assert_eq!(
        result.work.editor_integration.activation_id,
        observation.0.editor_integration.activation_id
    );
    assert_eq!(
        result.work.basic_menu.activation_id,
        observation.0.basic_menu.activation_id
    );
    let WriteIntent::Choices(edits) = result.write else {
        panic!("missing choice write")
    };
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].component, BundledComponent::EditorIntegration);
    assert!(edits[0].expected);
    assert!(!edits[0].enabled);
}

#[test]
fn no_op_choices_still_write_and_required_provider_choices_are_included() {
    let mut read = native_read(1);
    let observation = observation(&read);
    let result = review(
        &read,
        &observation,
        wire::ReviewRequest::Choice {
            component: Component::BasicMenu,
            enabled: true,
        },
    );
    assert!(result.plan.0.changes.0.is_empty());
    let WriteIntent::Choices(edits) = result.write else {
        panic!("missing no-op write")
    };
    assert_eq!(
        edits,
        vec![BundledChoiceEdit {
            component: BundledComponent::BasicMenu,
            expected: true,
            enabled: true
        }]
    );
    read.choices.editor_enabled = false;
    let result = review(
        &read,
        &observation,
        wire::ReviewRequest::Choice {
            component: Component::BasicMenu,
            enabled: true,
        },
    );
    assert!(result.plan.0.requires_consent);
    assert_eq!(result.plan.0.changes.0.len(), 1);
    assert_eq!(
        result.plan.0.changes.0[0].component,
        Component::EditorIntegration
    );
    assert_eq!(
        result.plan.0.starts.0,
        vec![Component::EditorIntegration, Component::BasicMenu]
    );
}

#[test]
fn setup_failures_manual_history_and_exact_retry_closure() {
    let mut read = native_read(1);
    let mut observation = observation(&read);
    observation.0.editor_integration.status = wire::InstanceStatus::Failed;
    observation.0.editor_integration.history.setup = wire::Setup::Failed;
    observation.0.basic_menu.history.blocked = true;
    read.blocked_activation_policy = BlockedActivationPolicy::Manual;
    let checked = system(&read, &observation);
    assert!(checked.starts.0.is_empty());
    assert!(checked
        .instances
        .editor_integration
        .blockers
        .0
        .contains(&wire::BlockerCode::ActivationFailed));
    assert!(checked
        .instances
        .basic_menu
        .blockers
        .0
        .contains(&wire::BlockerCode::ManualRetry));
    let provider = review(&read, &observation, retry(Component::EditorIntegration));
    assert_eq!(provider.write, WriteIntent::None);
    assert!(provider.plan.0.changes.0.is_empty());
    assert_eq!(provider.plan.0.starts.0, vec![Component::EditorIntegration]);
    assert!(provider.work.editor_integration.allow_retry);
    assert!(!provider.work.basic_menu.allow_retry);
    let consumer = review(&read, &observation, retry(Component::BasicMenu));
    assert_eq!(
        consumer.plan.0.starts.0,
        vec![Component::EditorIntegration, Component::BasicMenu]
    );
    assert!(consumer.work.editor_integration.allow_retry);
    assert!(consumer.work.basic_menu.allow_retry);
    assert_eq!(consumer.work.basic_menu.target, targets().basic_menu);
    read.choices.editor_enabled = false;
    let disabled = review(&read, &observation, retry(Component::BasicMenu));
    assert!(disabled.plan.0.starts.0.is_empty());
    assert!(!disabled.work.editor_integration.allow_retry);
    read.choices.menu_enabled = false;
    let disabled = review(&read, &observation, retry(Component::BasicMenu));
    assert!(!disabled.work.basic_menu.allow_retry);
    assert_eq!(disabled.write, WriteIntent::None);
}

#[test]
fn required_publication_is_not_cleared_by_retry_and_is_activation_bound() {
    let read = native_read(1);
    let mut observation = observation(&read);
    active(&mut observation.0.editor_integration, "opaque-provider-id");
    observation.0.basic_menu.unavailable_required_publications =
        wire::List(vec![wire::Publication {
            alias: wire::EditorAlias::Editor,
            activation_id: wire::ActivationId::new("opaque-provider-id").unwrap(),
        }]);
    let checked = system(&read, &observation);
    assert!(checked.starts.0.is_empty());
    let result = review(&read, &observation, retry(Component::BasicMenu));
    assert!(result.plan.0.starts.0.is_empty());
    assert!(result
        .plan
        .0
        .instances
        .basic_menu
        .blockers
        .0
        .contains(&wire::BlockerCode::RequiredPublication));
    observation.0.basic_menu.unavailable_required_publications.0[0].activation_id =
        wire::ActivationId::new("old").unwrap();
    assert!(recheck(&wire::Catalog::compiled(), &read, &observation, &targets()).is_err());
}

#[test]
fn policy_review_never_executes_and_following_recheck_uses_new_policy() {
    let mut read = native_read(1);
    read.blocked_activation_policy = BlockedActivationPolicy::Manual;
    let mut observation = observation(&read);
    observation.0.basic_menu.history.blocked = true;
    for requested in [Policy::Automatic, Policy::Manual] {
        let result = review(
            &read,
            &observation,
            wire::ReviewRequest::Policy {
                policy: requested.clone(),
            },
        );
        assert!(result.plan.0.starts.0.is_empty());
        assert!(result.plan.0.stops.0.is_empty());
        assert!(result.plan.0.changes.0.is_empty());
        assert!(!result.plan.0.requires_consent);
        assert_eq!(
            result.work.editor_integration.action,
            wire::RuntimeAction::None
        );
        assert_eq!(result.work.basic_menu.action, wire::RuntimeAction::None);
        assert!(!result.work.editor_integration.allow_retry);
        assert!(!result.work.basic_menu.allow_retry);
        assert_eq!(
            result.write,
            WriteIntent::Policy {
                expected: BlockedActivationPolicy::Manual,
                policy: match requested {
                    Policy::Automatic => BlockedActivationPolicy::Automatic,
                    Policy::Manual => BlockedActivationPolicy::Manual,
                }
            }
        );
    }
    read.blocked_activation_policy = BlockedActivationPolicy::Automatic;
    assert_eq!(
        system(&read, &observation).starts.0,
        vec![Component::EditorIntegration, Component::BasicMenu]
    );
    observation.0.basic_menu.history.setup = wire::Setup::Failed;
    assert_eq!(
        system(&read, &observation).starts.0,
        vec![Component::EditorIntegration]
    );
}

#[test]
fn stale_incomplete_busy_and_malformed_native_inputs_fail_closed() {
    let read = native_read(1);
    let original = observation(&read);
    for case in 0..7 {
        let mut observation = original.clone();
        match case {
            0 => observation.0.source_revision = Counter::ZERO,
            1 => observation.0.planning_current = false,
            2 => observation.0.recorder_healthy = false,
            3 => observation.0.entered = true,
            4 => {
                observation.0.execution_highwater = Counter::new(1).unwrap();
                observation.0.owned_execution = wire::Nullable(Some(wire::OwnedExecution {
                    action: crate::plugin_management::ActionId::parse(&"3".repeat(32)).unwrap(),
                    execution_sequence: Counter::new(1).unwrap(),
                }));
            }
            5 => observation.0.editor_integration.status = wire::InstanceStatus::Active,
            6 => {
                observation.0.editor_integration.activation_id =
                    wire::Nullable(Some(wire::ActivationId::new("unowned").unwrap()))
            }
            _ => unreachable!(),
        }
        assert!(
            recheck(&wire::Catalog::compiled(), &read, &observation, &targets()).is_err(),
            "case {case}"
        );
    }
    let mut bad_targets = targets();
    bad_targets.basic_menu = bad_targets.editor_integration.clone();
    assert!(recheck(&wire::Catalog::compiled(), &read, &original, &bad_targets).is_err());
    for editor_missing in [false, true] {
        let mut bad_targets = targets();
        if editor_missing {
            bad_targets.editor_integration.0 = None;
        } else {
            bad_targets.basic_menu.0 = None;
        }
        assert!(recheck(&wire::Catalog::compiled(), &read, &original, &bad_targets).is_err());
    }
    let unknown = wire::ReviewRequest::Retry {
        target: InstanceId::parse(&"f".repeat(32)).unwrap(),
    };
    assert!(preview(
        &wire::Catalog::compiled(),
        &read,
        &original,
        &targets(),
        &unknown
    )
    .is_err());
    let mut duplicate = original.clone();
    active(&mut duplicate.0.editor_integration, "provider");
    let publication = wire::Publication {
        alias: wire::EditorAlias::Editor,
        activation_id: wire::ActivationId::new("provider").unwrap(),
    };
    duplicate.0.basic_menu.unavailable_required_publications =
        wire::List(vec![publication.clone(), publication]);
    assert!(recheck(&wire::Catalog::compiled(), &read, &duplicate, &targets()).is_err());
}

#[test]
fn capture_compares_original_stamp_generation_observation_and_handles() {
    let read = native_read(1);
    let observation = observation(&read);
    let plan = system(&read, &observation);
    assert!(plan
        .capture
        .validate_current(&read, &observation, &targets())
        .is_ok());
    let other_service = native_read(1);
    assert_eq!(
        plan.capture
            .validate_current(&other_service, &observation, &targets()),
        Err(ProtocolError::Stale)
    );
    let mut changed = observation.clone();
    changed.0.generation = Counter::new(1).unwrap();
    assert_eq!(
        plan.capture.validate_current(&read, &changed, &targets()),
        Err(ProtocolError::Stale)
    );
    let mut changed_targets = targets();
    changed_targets.basic_menu.0 = Some(InstanceId::parse(&"a".repeat(32)).unwrap());
    assert_eq!(
        plan.capture
            .validate_current(&read, &observation, &changed_targets),
        Err(ProtocolError::Stale)
    );
    let mut changed_read = read.clone();
    changed_read.choices.menu_enabled = false;
    assert_eq!(
        plan.capture
            .validate_current(&changed_read, &observation, &targets()),
        Err(ProtocolError::Stale)
    );
}

#[test]
fn no_op_intent_is_accepted_by_registry_and_invalidates_retained_capture() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.sqlite");
    let capacity = RegistryCapacity::with_observers(4, 4, 4).unwrap();
    let session = run(Registry::create(path, limits(), capacity)).unwrap();
    run(session.handle.ensure_bundled_configuration()).unwrap();
    let read = run(session.handle.read_bundled_management())
        .unwrap()
        .unwrap();
    let observation = observation(&read);
    let result = review(
        &read,
        &observation,
        wire::ReviewRequest::Choice {
            component: Component::EditorIntegration,
            enabled: true,
        },
    );
    let WriteIntent::Choices(edits) = result.write else {
        panic!("missing no-op write")
    };
    let saved = run(session
        .handle
        .apply_bundled_choice_batch(result.capture.stamp.clone(), edits))
    .unwrap();
    assert_eq!(
        saved.stamp.revision().value(),
        read.choices.stamp.revision().value() + 1
    );
    let fresh = run(session.handle.read_bundled_management())
        .unwrap()
        .unwrap();
    let mut current_observation = observation.clone();
    current_observation.0.source_revision =
        Counter::new(fresh.choices.stamp.revision().value() as u64).unwrap();
    assert_eq!(
        result
            .capture
            .validate_current(&fresh, &current_observation, &targets()),
        Err(ProtocolError::Stale)
    );
    assert!(fresh.choices.editor_enabled);
    assert!(fresh.choices.menu_enabled);
    run(session.owner.shutdown()).unwrap();
}

#[test]
fn upper_counter_range_is_preserved_without_javascript_number_projection() {
    for revision in [9_007_199_254_740_992, i64::MAX] {
        let read = native_read(revision);
        let mut observation = observation(&read);
        observation.0.generation = Counter::new(i64::MAX as u64).unwrap();
        observation.0.execution_highwater = Counter::new(i64::MAX as u64).unwrap();
        let result = system(&read, &observation);
        assert_eq!(result.capture.source_revision().get(), revision as u64);
        assert_eq!(result.capture.observation, observation);
        assert_eq!(
            result.starts.0,
            vec![Component::EditorIntegration, Component::BasicMenu]
        );
        let result = review(&read, &observation, retry(Component::BasicMenu));
        assert_eq!(result.capture.stamp.revision().value(), revision);
        assert!(result.capture.stamp.same_provenance(&read.choices.stamp));
    }
}
