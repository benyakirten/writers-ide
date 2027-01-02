use super::*;
use std::future::Future;

fn run(test: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(test);
}

fn covered(fixture: &Fixture, snapshot: &EnablementSnapshot) -> bool {
    let reader = fixture.component(snapshot).unwrap();
    permission_covered(
        snapshot.permission_mode,
        reader.id,
        NativePermission::ProjectContentRead,
        Some(fixture.project()),
        &reader.decisions,
    )
}

#[test]
fn same_bytes_under_a_new_artifact_id_require_a_fresh_selection() {
    run(async {
        let fixture = Fixture::new().await;
        let before = fixture.read().await;
        fixture.replace_reader().await.unwrap();
        let after = fixture.read().await;
        assert_eq!(
            after.stamp.revision(),
            before.stamp.revision().next().unwrap()
        );
        let replacement = after
            .packages
            .iter()
            .find(|p| p.canonical_id == fixture.reader.canonical_id)
            .unwrap();
        assert_eq!(
            replacement.artifact.fingerprint,
            fixture.reader.artifact.fingerprint
        );
        assert_ne!(replacement.artifact.id, fixture.reader.artifact.id);
        assert!(fixture.component(&after).is_none());
        assert!(matches!(
            fixture.approve(&before).await,
            Err(RegistryError::Conflict(_))
        ));
        fixture.shutdown().await;
    });
}

#[test]
fn service_replacement_invalidates_even_the_original_snapshot() {
    run(async {
        let fixture = Fixture::new().await;
        let snapshot = fixture.read().await;
        fixture.invalidate().await.unwrap();
        assert!(!fixture.valid());
        assert!(fixture.component(&snapshot).is_none());
        assert!(fixture.try_read().await.is_err());
        fixture.shutdown().await;
    });
}

#[test]
fn automatic_approval_requires_trust_at_save_and_use() {
    run(async {
        let fixture = Fixture::new().await;
        let initial = fixture.read().await;
        let coverage = Coverage::Project(fixture.project());
        let automatic = PermissionEffect::ApproveAutomatic;
        assert!(matches!(
            fixture.review(&initial, coverage, automatic).await,
            Err(RegistryError::Conflict(_))
        ));
        fixture
            .set_mode(&initial, PermissionMode::Trust)
            .await
            .unwrap();
        let trust = fixture.read().await;
        assert!(!covered(&fixture, &trust));
        fixture.review(&trust, coverage, automatic).await.unwrap();
        let approved = fixture.read().await;
        assert!(covered(&fixture, &approved));
        fixture
            .set_mode(&approved, PermissionMode::Secure)
            .await
            .unwrap();
        assert!(!covered(&fixture, &fixture.read().await));
        fixture.shutdown().await;
    });
}

#[test]
fn selection_requires_both_verified_artifacts_and_reviewed_project_scope() {
    run(async {
        let fixture = Fixture::new().await;
        let snapshot = fixture.read().await;
        assert!(!covered(&fixture, &snapshot));
        let mut changed = snapshot.clone();
        changed.namespace[0] ^= 1;
        assert!(fixture.component(&changed).is_none());
        let mut changed = snapshot.clone();
        changed.projects.retain(|p| p.id != fixture.project);
        assert!(fixture.component(&changed).is_none());
        for i in 0..snapshot.packages.len() {
            let mutations: &[fn(&mut EnablementPackage)] = &[
                |p| p.canonical_id.push('x'),
                |p| p.artifact.package.0 += 1,
                |p| p.artifact.id.0[0] ^= 1,
                |p| p.artifact.version.push('0'),
                |p| p.artifact.fingerprint[0] ^= 1,
                |p| p.components[0].id.0 += 1,
                |p| p.components[0].local_id.push('x'),
                |p| p.components[0].scope = ActivationScope::Application,
                |p| p.components[0].baseline = None,
                |p| p.components[0].blocker = Some(ScopeBlocker::ScopeChange),
                |p| p.components[0].application_choice = None,
                |p| p.components[0].requirements = vec![NativePermission::ProjectFilesRead],
            ];
            for mutate in mutations {
                let mut changed = snapshot.clone();
                mutate(&mut changed.packages[i]);
                let package = &snapshot.packages[i];
                for client in Client::ALL {
                    let required = package.artifact == fixture.package(client).artifact
                        || (client == Client::Scanner
                            && package.artifact == fixture.provider.artifact);
                    assert_eq!(
                        fixture
                            .selected(&changed, fixture.project, client)
                            .is_none(),
                        required
                    );
                }
            }
        }
        fixture.shutdown().await;
    });
}

#[test]
fn losing_required_provider_blocks_reader_without_erasing_approval() {
    run(async {
        let fixture = Fixture::new().await;
        fixture.approve(&fixture.read().await).await.unwrap();
        let approved = fixture.read().await;
        assert!(covered(&fixture, &approved));
        fixture.disable_provider(&approved).await.unwrap();
        let disabled = fixture.read().await;
        assert!(fixture.component(&disabled).is_none());
        assert_eq!(
            fixture.reader.enabled(&disabled, fixture.project),
            fixture.reader.enabled(&approved, fixture.project)
        );
        assert!(fixture.provider.enabled(&disabled, fixture.other).is_some());
        fixture.shutdown().await;
    });
}

#[test]
fn project_decisions_are_reviewed_not_opening_credentials() {
    run(async {
        let fixture = Fixture::new().await;
        let first = fixture.opening();
        let second = fixture.opening();
        assert!(!first.identity().ptr_eq(&second.identity()));
        assert_eq!(*first.identity().upgrade().unwrap(), fixture.project);
        let initial = fixture.read().await;
        fixture
            .review(
                &initial,
                Coverage::Project(fixture.other_project()),
                PermissionEffect::ApproveExplicit,
            )
            .await
            .unwrap();
        let other = fixture.read().await;
        assert!(!covered(&fixture, &other));
        fixture.approve(&other).await.unwrap();
        let approved = fixture.read().await;
        assert_eq!(
            approved.stamp.revision(),
            other.stamp.revision().next().unwrap()
        );
        assert!(covered(&fixture, &approved));
        assert!(matches!(
            fixture.deny(&other).await,
            Err(RegistryError::Conflict(_))
        ));
        fixture.revoke(&approved).await.unwrap();
        let revoked = fixture.read().await;
        assert!(!covered(&fixture, &revoked));
        fixture
            .review(
                &revoked,
                Coverage::Application,
                PermissionEffect::ApproveExplicit,
            )
            .await
            .unwrap();
        let global = fixture.read().await;
        assert!(covered(&fixture, &global));
        fixture.deny(&global).await.unwrap();
        assert!(!covered(&fixture, &fixture.read().await));
        fixture.shutdown().await;
    });
}
