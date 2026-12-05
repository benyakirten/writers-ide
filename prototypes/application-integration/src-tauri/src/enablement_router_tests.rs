//! Router ownership regressions using real registry workers and broker lifetimes.
//! These checks do not create WebViews or replace packaged destruction evidence.
use super::*;
use crate::{
    campaign, enablement_catalog,
    plugin_registry::{
        command_resource_settings::{SettingsOwner, SettingsWriteAuthority, SettingsWriteExecutor},
        Registry, RegistryCapacity, RegistrySession,
    },
    policy::Host,
};
use std::{future::Future, time::Duration};

fn run(future: impl Future<Output = ()> + Send + 'static) {
    let (send, receive) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(future)
        }));
        send.send(result).unwrap();
    });
    let result = receive
        .recv_timeout(Duration::from_secs(30))
        .expect("enablement router watchdog");
    thread.join().unwrap();
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    session: RegistrySession,
    settings: SettingsOwner,
    broker: Arc<EnablementBroker>,
}
impl Fixture {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("registry.sqlite");
        let session = Registry::create(
            path.clone(),
            campaign::registry_limits(),
            RegistryCapacity::with_observers(16, 8, 8).unwrap(),
        )
        .await
        .unwrap();
        session.owner.shutdown().await.unwrap();
        enablement_catalog::seed(&path, campaign::registry_limits()).unwrap();
        let session = Registry::open(
            path,
            campaign::registry_limits(),
            RegistryCapacity::with_observers(16, 8, 8).unwrap(),
        )
        .await
        .unwrap();
        let authority = SettingsWriteAuthority::new();
        let registry = session.handle.clone();
        let executor: SettingsWriteExecutor = Arc::new(move |revision, settings| {
            let registry = registry.clone();
            Box::pin(async move {
                registry
                    .set_command_resource_settings(revision, settings)
                    .await
            })
        });
        let settings =
            SettingsOwner::start_guarded(session.handle.clone(), 4, 4, authority.clone(), executor)
                .await
                .unwrap();
        let host = Host::new(settings.operations(), settings.association());
        let broker = EnablementBroker::start(session.handle.clone(), host, authority)
            .await
            .unwrap();
        Self {
            _dir: dir,
            session,
            settings,
            broker,
        }
    }
    async fn stop(self) {
        self.broker.shutdown().await;
        assert!(self.broker.cleanup_succeeded());
        self.settings.shutdown().await;
        self.session.owner.shutdown().await.unwrap();
    }
}

#[test]
fn replacement_requires_the_exact_current_broker() {
    run(async {
        let old = Fixture::start().await;
        let foreign = Fixture::start().await;
        let fresh = Fixture::start().await;
        let router = EnablementRouter::new(old.broker.clone());
        old.broker.shutdown().await;
        foreign.broker.shutdown().await;

        let refusal = router
            .replace(&foreign.broker, fresh.broker.clone())
            .unwrap_err();
        assert_eq!(refusal["code"], "closed");
        assert!(Arc::ptr_eq(&router.capture(), &old.broker));
        let refusal = router
            .begin_controlled_replacement(&foreign.broker)
            .err()
            .expect("a drained foreign broker cannot authorize the transition");
        assert_eq!(refusal["code"], "closed");
        assert!(!router.state.lock().unwrap().controlled_replacement);

        router.replace(&old.broker, fresh.broker.clone()).unwrap();
        assert!(Arc::ptr_eq(&router.capture(), &fresh.broker));
        assert_eq!(
            router
                .replace(&old.broker, foreign.broker.clone())
                .unwrap_err()["code"],
            "closed"
        );
        assert!(Arc::ptr_eq(&router.capture(), &fresh.broker));
        old.stop().await;
        foreign.stop().await;
        fresh.stop().await;
    });
}

#[test]
fn closing_admission_is_not_a_completed_broker_drain() {
    run(async {
        let old = Fixture::start().await;
        let fresh = Fixture::start().await;
        let router = EnablementRouter::new(old.broker.clone());
        assert_eq!(
            router
                .replace(&old.broker, fresh.broker.clone())
                .unwrap_err()["code"],
            "denied"
        );
        assert!(router.begin_controlled_replacement(&old.broker).is_err());

        // This current-thread runtime cannot advance the watcher/scheduler
        // between the cutoff and these synchronous checks.
        old.broker.stop_admission();
        assert!(!old.broker.cleanup_succeeded());
        assert_eq!(
            router
                .replace(&old.broker, fresh.broker.clone())
                .unwrap_err()["code"],
            "denied"
        );
        assert!(router.begin_controlled_replacement(&old.broker).is_err());
        assert!(Arc::ptr_eq(&router.capture(), &old.broker));

        old.broker.shutdown().await;
        assert!(old.broker.cleanup_succeeded());
        let scope = router.begin_controlled_replacement(&old.broker).unwrap();
        router.replace(&old.broker, fresh.broker.clone()).unwrap();
        drop(scope);
        old.stop().await;
        fresh.stop().await;
    });
}

#[test]
fn in_flight_capture_keeps_the_retired_broker_across_an_await() {
    run(async {
        let old = Fixture::start().await;
        let fresh = Fixture::start().await;
        let router = EnablementRouter::new(old.broker.clone());
        let request_router = router.clone();
        let (captured, ready) = tokio::sync::oneshot::channel();
        let (release, released) = tokio::sync::oneshot::channel();
        let request = tokio::spawn(async move {
            let broker = request_router.capture();
            captured.send(()).unwrap();
            released.await.unwrap();
            broker
        });
        ready.await.unwrap();
        old.broker.shutdown().await;
        router.replace(&old.broker, fresh.broker.clone()).unwrap();
        assert!(Arc::ptr_eq(&router.capture(), &fresh.broker));
        release.send(()).unwrap();
        let retained = request.await.unwrap();
        assert!(Arc::ptr_eq(&retained, &old.broker));
        assert!(!Arc::ptr_eq(&retained, &router.capture()));
        drop(retained);
        old.stop().await;
        fresh.stop().await;
    });
}

fn fail_during_replacement(
    router: &Arc<EnablementRouter>,
    retired: &Arc<EnablementBroker>,
) -> Result<(), &'static str> {
    let _scope = router.begin_controlled_replacement(retired).unwrap();
    Err("fixture transition failed")
}

#[test]
fn failed_transition_resets_its_scope_and_allows_a_new_scope() {
    run(async {
        let old = Fixture::start().await;
        old.broker.shutdown().await;
        let router = EnablementRouter::new(old.broker.clone());
        assert_eq!(
            fail_during_replacement(&router, &old.broker),
            Err("fixture transition failed")
        );
        {
            let state = router.state.lock().unwrap();
            assert!(!state.controlled_replacement);
            assert!(!state.stopping);
        }
        let scope = router.begin_controlled_replacement(&old.broker).unwrap();
        assert!(router.begin_controlled_replacement(&old.broker).is_err());
        assert!(router.state.lock().unwrap().controlled_replacement);
        drop(scope);
        assert!(!router.state.lock().unwrap().controlled_replacement);
        old.stop().await;
    });
}

#[test]
fn automatic_windowless_exit_is_exempt_only_inside_the_scope() {
    run(async {
        let old = Fixture::start().await;
        let fresh = Fixture::start().await;
        old.broker.shutdown().await;
        let router = EnablementRouter::new(old.broker.clone());
        let scope = router.begin_controlled_replacement(&old.broker).unwrap();
        router.stop_for_exit(None, true);
        assert!(!router.state.lock().unwrap().stopping);
        router.replace(&old.broker, fresh.broker.clone()).unwrap();
        router.stop_for_exit(None, true);
        assert!(!router.state.lock().unwrap().stopping);
        drop(scope);
        router.stop_for_exit(None, true);
        assert!(router.state.lock().unwrap().stopping);
        assert!(!router.state.lock().unwrap().controlled_replacement);
        fresh.broker.shutdown().await;
        assert_eq!(
            router
                .replace(&fresh.broker, old.broker.clone())
                .unwrap_err()["code"],
            "closed"
        );
        old.stop().await;
        fresh.stop().await;
    });
}

#[test]
fn explicit_or_nonwindowless_exit_stops_even_inside_the_scope() {
    run(async {
        for (code, windowless) in [(Some(0), true), (Some(7), true), (None, false)] {
            let old = Fixture::start().await;
            let fresh = Fixture::start().await;
            old.broker.shutdown().await;
            let router = EnablementRouter::new(old.broker.clone());
            let scope = router.begin_controlled_replacement(&old.broker).unwrap();
            router.stop_for_exit(code, windowless);
            assert!(router.state.lock().unwrap().stopping);
            drop(scope);
            {
                let state = router.state.lock().unwrap();
                assert!(!state.controlled_replacement);
                assert!(state.stopping);
            }
            assert!(router.begin_controlled_replacement(&old.broker).is_err());
            assert_eq!(
                router
                    .replace(&old.broker, fresh.broker.clone())
                    .unwrap_err()["code"],
                "closed"
            );
            assert!(Arc::ptr_eq(&router.capture(), &old.broker));
            old.stop().await;
            fresh.stop().await;
        }
    });
}

#[test]
fn dropping_a_scope_after_replacement_preserves_the_fresh_route_stop() {
    run(async {
        let old = Fixture::start().await;
        let fresh = Fixture::start().await;
        old.broker.shutdown().await;
        let router = EnablementRouter::new(old.broker.clone());
        let scope = router.begin_controlled_replacement(&old.broker).unwrap();
        router.replace(&old.broker, fresh.broker.clone()).unwrap();
        router.stop_admission();
        drop(scope);
        {
            let state = router.state.lock().unwrap();
            assert!(!state.controlled_replacement);
            assert!(state.stopping);
        }
        assert!(Arc::ptr_eq(&router.capture(), &fresh.broker));
        fresh.broker.shutdown().await;
        assert!(router.begin_controlled_replacement(&fresh.broker).is_err());
        assert_eq!(
            router
                .replace(&fresh.broker, old.broker.clone())
                .unwrap_err()["code"],
            "closed"
        );
        old.stop().await;
        fresh.stop().await;
    });
}
