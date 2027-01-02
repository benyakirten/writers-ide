use super::super::wire::Operation;
use super::*;
use crate::{
    plugin_native::wire::request::Service,
    plugin_registry::{
        Coverage,
        PermissionEffect::{self, *},
        PermissionMode, RegistryError,
    },
};
use decisions::{
    Change::{self, *},
    Failure,
};
use std::{future::Future, time::Duration};

const CHAPTER: &str = "00000000000000000000000000000003";

pub(super) fn run(test: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(test);
}

fn claim(id: &str) -> Operation {
    Operation::Claim {
        snapshot_id: id.into(),
    }
}

impl Host {
    fn local(&self, effect: PermissionEffect) -> Change {
        Review(
            Client::Scanner,
            Coverage::Project(self.live.primary.project),
            effect,
        )
    }

    async fn approved() -> Self {
        let mut host = Self::new().await;
        host.change(host.local(ApproveExplicit)).await.unwrap();
        host
    }

    fn attach(&mut self, project: ProjectId) -> (Value, String) {
        let offer = self.offer(project).unwrap();
        let reply = self.lifecycle(project, attach(&offer)).unwrap();
        let result = &reply["result"];
        assert_eq!(result["projectFiles"], false);
        assert_eq!(result["externalLinks"], false);
        (offer, result["credential"].as_str().unwrap().into())
    }

    fn start(&mut self, project: ProjectId) -> String {
        let (offer, credential) = self.attach(project);
        self.lifecycle(project, confirm(&offer, &credential))
            .unwrap();
        credential
    }

    fn upload(&mut self, setup: &Setup, stream: u16, body: Value) {
        let bytes = serde_json::to_vec(&body).unwrap();
        let mut frame = vec![1, if stream == 0 { 1 } else { 2 }];
        frame.extend(u128::from_str_radix(&setup.id, 16).unwrap().to_be_bytes());
        frame.extend(stream.to_be_bytes());
        frame.extend(0u32.to_be_bytes());
        frame.extend((bytes.len() as u32).to_be_bytes());
        frame.extend((bytes.len() as u32).to_be_bytes());
        frame.extend(bytes);
        let outcome = self.job(setup).unwrap().run(Some(frame));
        self.complete(outcome).unwrap();
    }

    fn ready(&mut self, credential: &str, live: bool) -> Setup {
        let mut setup = self.capture(credential, "capture", live).unwrap().unwrap();
        self.pin(&setup).unwrap();
        if live {
            self.upload(&setup, 0, json!({"edits":[CHAPTER]}));
            self.upload(&setup, 1, json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Pending"}]}]}));
        }
        let outcome = self.job(&setup).unwrap().run(None);
        self.complete(outcome).unwrap();
        assert_eq!(setup.ready.try_recv(), Ok(Ok(())));
        setup
    }

    fn snapshot(&mut self, credential: &str, live: bool) -> String {
        let setup = self.ready(credential, live);
        let id = self.outline(credential, &setup).unwrap();
        self.control(credential, "capture", claim(&id)).unwrap();
        id
    }
}

#[test]
fn only_saved_coverage_for_the_selected_project_can_reach_the_editor() {
    run(async {
        let mut host = Host::new().await;
        let project = host.live.primary.project;
        assert_eq!(host.offer(project).err(), Some(Code::PermissionDenied));
        host.change(Review(
            Client::Scanner,
            Coverage::Project(host.live.other.project),
            ApproveExplicit,
        ))
        .await
        .unwrap();
        assert_eq!(host.offer(project).err(), Some(Code::PermissionDenied));
        host.change(Review(Client::Scanner, Coverage::Application, Deny))
            .await
            .unwrap();
        host.change(host.local(ApproveExplicit)).await.unwrap();
        assert_eq!(host.offer(project).err(), Some(Code::PermissionDenied));
        assert_eq!(
            (
                host.live.evidence.offers,
                host.live.evidence.notices,
                host.live.evidence.workers
            ),
            (0, 0, 0)
        );
        host.change(Review(Client::Scanner, Coverage::Application, ClearDenial))
            .await
            .unwrap();
        let selected = host.registry.component(&host.snapshot).unwrap();
        assert_eq!(
            Authorization::new(
                &host.live.primary.document,
                &selected,
                PermissionMode::Secure,
                Some(&host.live.primary.opening)
            )
            .err(),
            Some(Code::Unavailable)
        );
        let credential = host.start(project);
        let foreign = host.registry.opening();
        let access = host.live.primary.access().unwrap();
        assert_eq!(
            access
                .activation
                .content(access.document, &foreign, &credential, host.live.now)
                .err(),
            Some(Code::PermissionDenied)
        );
        assert_eq!(
            access
                .activation
                .content(
                    &Document::default(),
                    access.opening,
                    &credential,
                    host.live.now
                )
                .err(),
            Some(Code::Revoked)
        );
        for operation in [
            fixture::read(),
            Service::SubscribeIndex,
            Service::QueryIndex {
                directory: String::new(),
                after: None,
            },
            fixture::link(),
        ] {
            let request = fixture::request(&credential, operation);
            assert_eq!(
                access
                    .activation
                    .authorize(
                        access.document,
                        Some(access.opening),
                        &request,
                        host.live.now
                    )
                    .err(),
                Some(Code::PermissionDenied)
            );
        }
        let mut files = fixture::Start::new();
        let file_token = files.attach();
        assert_eq!(
            files
                .activation
                .content(
                    &files.document,
                    files.opening.as_ref().unwrap(),
                    &file_token,
                    files.now
                )
                .err(),
            Some(Code::PermissionDenied)
        );
        assert_eq!(host.live.evidence.notices, 0);
        host.shutdown().await;
    });
}

#[test]
fn authorized_exchange_delivers_pending_and_recorded_bodies_and_rejects_foreign_controls() {
    run(async {
        let mut host = Host::approved().await;
        let credential = host.start(host.live.primary.project);
        for (live, expected) in [(true, "Pending"), (false, "Recorded 3")] {
            let setup = host.ready(&credential, live);
            let id = host.outline(&credential, &setup).unwrap();
            assert!(host.control("foreign", "capture", claim(&id)).is_err());
            assert!(host.control(&credential, "foreign", claim(&id)).is_err());
            host.control(&credential, "capture", claim(&id)).unwrap();
            let wrong = host.read(&credential, &id, "absent").unwrap();
            let missing = host.resume(&wrong);
            assert_eq!(host.deliver(wrong, missing), Err(Code::NotFound));
            let read = host.read(&credential, &id, CHAPTER).unwrap();
            let result = host.resume(&read);
            let reply = host.deliver(read, result).unwrap();
            assert_eq!(reply["result"][0]["runs"][0]["text"], expected);
            host.control(
                &credential,
                "capture",
                Operation::Dispose { snapshot_id: id },
            )
            .unwrap();
        }
        assert_eq!(
            (
                host.live.evidence.notices,
                host.live.evidence.outlines,
                host.live.evidence.bodies
            ),
            (2, 2, 2)
        );
        assert!(host.live.primary.owner.idle());
        host.shutdown().await;
    });
}

#[test]
fn setup_wait_is_charged_once_and_confirmation_does_not_reset_the_deadline() {
    run(async {
        let mut host = Host::approved().await;
        let project = host.live.primary.project;
        let (offer, credential) = host.attach(project);
        assert_eq!(
            host.lifecycle(project, attach(&offer)).err(),
            Some(Code::Revoked)
        );
        assert!(host.capture(&credential, "1", true).unwrap().is_none());
        assert_eq!(host.live.primary.owner.outstanding(), 1);
        assert_eq!(host.live.evidence.notices, 0);
        host.live.now += Duration::from_secs(9);
        host.lifecycle(project, confirm(&offer, &credential))
            .unwrap();
        let mut setup = host.release(&credential).unwrap().unwrap();
        host.lifecycle(project, confirm(&offer, &credential))
            .unwrap();
        assert!(host.release(&credential).unwrap().is_none());
        assert_eq!(host.live.evidence.notices, 1);
        host.live.now += Duration::from_secs(1);
        host.live.primary.owner.poll(host.live.now);
        assert_eq!(setup.ready.try_recv(), Ok(Err(Code::DeadlineExceeded)));
        host.shutdown().await;
    });
}

#[test]
fn failed_expired_or_revoked_setup_cannot_send_a_notice() {
    run(async {
        let mut host = Host::approved().await;
        let project = host.live.primary.project;
        for step in 0..3 {
            let (offer, credential) = host.attach(project);
            assert!(host.capture(&credential, "1", false).unwrap().is_none());
            match step {
                0 => {
                    host.lifecycle(
                        project,
                        Request::Abandon {
                            attempt_id: offer["attemptId"].as_str().unwrap().into(),
                        },
                    )
                    .unwrap();
                }
                1 => host.live.now += Duration::from_secs(30),
                _ => host.change(host.local(Deny)).await.unwrap(),
            }
            assert!(host
                .lifecycle(project, confirm(&offer, &credential))
                .is_err());
            assert!(host.release(&credential).is_err());
            assert_eq!(host.live.primary.owner.outstanding(), 0);
            host.reload();
        }
        assert_eq!(host.live.evidence.notices, 0);
        host.shutdown().await;
    });
}

#[test]
fn commit_and_coherent_reread_are_separate_barriers() {
    run(async {
        let mut host = Host::new().await;
        let project = host.live.primary.project;
        let grant = host.local(ApproveExplicit);
        let busy = || RegistryError::Unavailable("busy".into());
        assert_eq!(
            host.fail_before_write(grant, busy()),
            Err(Failure::RetrySave)
        );
        assert_eq!(host.offer(project).err(), Some(Code::PermissionDenied));
        let job = host.begin(grant).unwrap();
        assert_eq!(host.offer(project).err(), Some(Code::Unavailable));
        let completion = job.await;
        host.saved(completion).unwrap();
        let mut observed = host.reread().unwrap().await;
        observed.1 = Err(busy());
        assert_eq!(host.refreshed(observed), Err(Failure::RetryRead));
        assert_eq!(host.offer(project).err(), Some(Code::Unavailable));
        assert_eq!(host.begin(grant).err(), Some(Failure::Busy));
        host.refresh().await.unwrap();
        let token = host.start(project);
        let revision = host.snapshot.stamp.revision();
        host.change(grant).await.unwrap();
        assert_eq!(host.snapshot.stamp.revision(), revision.next().unwrap());
        host.snapshot(&token, false);
        host.shutdown().await;
    });
}

#[test]
fn failed_denial_survives_reload_reopen_and_unrelated_writes_until_verified_retry() {
    run(async {
        let mut host = Host::new().await;
        let project = host.live.primary.project;
        host.change(Review(
            Client::Scanner,
            Coverage::Application,
            ApproveExplicit,
        ))
        .await
        .unwrap();
        let old = host.start(project);
        let other = host.start(host.live.other.project);
        let deny = host.local(Deny);
        let error = RegistryError::Unavailable("write refused".into());
        assert_eq!(host.fail_before_write(deny, error), Err(Failure::RetrySave));
        assert_eq!(host.capture(&old, "1", true).err(), Some(Code::Revoked));
        host.reload();
        assert_eq!(host.offer(project).err(), Some(Code::PermissionDenied));
        host.reopen();
        host.change(host.local(ApproveExplicit)).await.unwrap();
        assert_eq!(host.offer(project).err(), Some(Code::PermissionDenied));
        host.live
            .other
            .access()
            .unwrap()
            .confirmed(&other, host.live.now)
            .unwrap();
        host.change(deny).await.unwrap();
        assert_eq!(host.offer(project).err(), Some(Code::PermissionDenied));
        host.change(host.local(ClearDenial)).await.unwrap();
        let new = host.start(project);
        assert!(host.capture(&old, "2", true).is_err());
        host.snapshot(&new, true);
        host.shutdown().await;
    });
}

#[test]
fn busy_denial_beats_late_approval_and_an_older_denial_completion() {
    run(async {
        let mut host = Host::approved().await;
        let project = host.live.primary.project;
        let credential = host.start(project);
        let save = host.begin(host.local(ApproveExplicit)).unwrap();
        let deny = host.local(Deny);
        assert_eq!(host.begin(deny).err(), Some(Failure::Busy));
        assert!(host.capture(&credential, "1", true).is_err());
        host.reopen();
        host.saved(save.await).unwrap();
        host.refresh().await.unwrap();
        assert_eq!(host.offer(project).err(), Some(Code::PermissionDenied));
        let older = host.begin(deny).unwrap();
        assert_eq!(host.begin(deny).err(), Some(Failure::Busy));
        host.saved(older.await).unwrap();
        host.refresh().await.unwrap();
        host.change(host.local(ClearDenial)).await.unwrap();
        assert_eq!(host.offer(project).err(), Some(Code::PermissionDenied));
        host.change(deny).await.unwrap();
        host.change(host.local(ClearDenial)).await.unwrap();
        host.start(project);
        host.shutdown().await;
    });
}

#[test]
fn revocation_during_upload_or_before_outline_or_claim_stops_the_exchange() {
    run(async {
        for step in 0..3 {
            let mut host = Host::approved().await;
            let credential = host.start(host.live.primary.project);
            let deny = host.local(Deny);
            if step == 0 {
                let mut setup = host.capture(&credential, "capture", true).unwrap().unwrap();
                host.pin(&setup).unwrap();
                host.upload(&setup, 0, json!({"edits":[]}));
                let job = host.job(&setup).unwrap();
                let save = host.begin(deny).unwrap();
                assert_eq!(setup.ready.try_recv(), Ok(Err(Code::Revoked)));
                assert_eq!(host.live.primary.owner.outstanding(), 1);
                assert_eq!(host.complete(job.run(None)), Err(Code::Revoked));
                assert_eq!(host.live.evidence.discarded, 1);
                host.saved(save.await).unwrap();
                host.refresh().await.unwrap();
            } else {
                let setup = host.ready(&credential, false);
                if step == 1 {
                    host.change(deny).await.unwrap();
                    assert!(host.outline(&credential, &setup).is_err());
                } else {
                    let id = host.outline(&credential, &setup).unwrap();
                    host.change(deny).await.unwrap();
                    assert!(host.control(&credential, "capture", claim(&id)).is_err());
                }
            }
            assert_eq!(host.live.primary.owner.claims, 0);
            assert_eq!(host.live.evidence.outlines, usize::from(step == 2));
            assert_eq!(host.live.primary.owner.outstanding(), 0);
            host.shutdown().await;
        }
    });
}

#[test]
fn revocation_at_pause_worker_and_delivery_boundaries_never_releases_capacity_early() {
    run(async {
        for step in 0..4 {
            let mut host = Host::approved().await;
            let credential = host.start(host.live.primary.project);
            let id = host.snapshot(&credential, true);
            let read = host.read(&credential, &id, CHAPTER).unwrap();
            let workers = host.live.evidence.workers;
            let result = if step == 0 {
                host.change(host.local(Deny)).await.unwrap();
                let result = host.resume(&read);
                assert_eq!(host.live.evidence.workers, workers);
                result
            } else {
                let result = host.resume(&read);
                assert!(result.is_ok());
                match step {
                    1 => host.change(host.local(Deny)).await.unwrap(),
                    2 => host.registry.invalidate().await.unwrap(),
                    _ => host.reopen(),
                }
                result
            };
            assert_eq!(host.live.primary.owner.outstanding(), 1);
            assert!(!host.live.primary.owner.idle());
            assert_eq!(host.deliver(read, result), Err(Code::Revoked));
            assert_eq!(
                (host.live.evidence.bodies, host.live.evidence.discarded),
                (0, 1)
            );
            assert!(host.live.primary.owner.idle());
            if step == 3 {
                let fresh = host.start(host.live.primary.project);
                assert_eq!(host.read(&fresh, &id, CHAPTER).err(), Some(Code::Revoked));
            }
            host.shutdown().await;
        }
    });
}

#[test]
fn automatic_coverage_ends_on_secure_and_saved_grants_cannot_survive_dependency_or_identity_loss() {
    run(async {
        for change in [Mode(PermissionMode::Secure), DisableProvider, ReplaceReader] {
            let mut host = Host::new().await;
            let project = host.live.primary.project;
            host.change(Mode(PermissionMode::Trust)).await.unwrap();
            assert_eq!(host.offer(project).err(), Some(Code::PermissionDenied));
            host.change(host.local(ApproveAutomatic)).await.unwrap();
            let credential = host.start(project);
            let id = host.snapshot(&credential, false);
            let read = host.read(&credential, &id, CHAPTER).unwrap();
            let result = host.resume(&read);
            let delivered = host.deliver(read, result).unwrap();
            let save = host.begin(change).unwrap();
            assert_eq!(
                host.read(&credential, &id, CHAPTER).err(),
                Some(Code::Revoked)
            );
            host.saved(save.await).unwrap();
            host.refresh().await.unwrap();
            assert_eq!(host.offer(project).err(), Some(Code::PermissionDenied));
            assert_eq!(delivered["result"][0]["runs"][0]["text"], "Recorded 3");
            host.shutdown().await;
        }
    });
}

#[test]
fn stale_reviews_and_late_observations_cannot_override_an_unsaved_restriction() {
    run(async {
        let mut host = Host::approved().await;
        let project = host.live.primary.project;
        let credential = host.start(project);
        let deny = host.local(Deny);
        let refused = RegistryError::Conflict("stale review".into());
        assert_eq!(host.fail_before_write(deny, refused), Err(Failure::Stale));
        assert!(host.capture(&credential, "1", true).is_err());
        assert_eq!(host.begin(deny).err(), Some(Failure::Stale));
        let delayed = host.reread().unwrap();
        host.refresh().await.unwrap();
        assert_eq!(host.offer(project).err(), Some(Code::PermissionDenied));
        let completion = host.begin(deny).unwrap().await;
        host.saved(completion).unwrap();
        assert_eq!(host.refreshed(delayed.await), Err(Failure::Stale));
        host.refresh().await.unwrap();
        assert_eq!(host.offer(project).err(), Some(Code::PermissionDenied));
        host.shutdown().await;
    });
}

#[test]
fn a_running_worker_keeps_its_charge_but_cannot_deliver_after_revocation() {
    run(async {
        let mut host = Host::approved().await;
        let credential = host.start(host.live.primary.project);
        let id = host.snapshot(&credential, true);
        let read = host.read(&credential, &id, CHAPTER).unwrap();
        let worker = host.dispatch(&read).unwrap();
        let (started, entered) = std::sync::mpsc::channel();
        let (release, paused) = std::sync::mpsc::channel();
        let (save, result) = std::thread::scope(|scope| {
            let task = scope.spawn(move || {
                started.send(()).unwrap();
                paused.recv().unwrap();
                worker()
            });
            entered.recv().unwrap();
            let save = host.begin(host.local(Deny)).unwrap();
            release.send(()).unwrap();
            assert_eq!(host.live.primary.owner.outstanding(), 1);
            (save, task.join().unwrap())
        });
        assert!(result.is_ok());
        assert_eq!(host.deliver(read, result), Err(Code::Revoked));
        assert_eq!(host.live.primary.owner.outstanding(), 0);
        host.saved(save.await).unwrap();
        host.refresh().await.unwrap();
        host.shutdown().await;
    });
}

#[test]
fn only_the_bound_credential_can_cancel_an_active_read() {
    run(async {
        let mut host = Host::approved().await;
        let credential = host.start(host.live.primary.project);
        let id = host.snapshot(&credential, false);
        let read = host.read(&credential, &id, CHAPTER).unwrap();
        assert!(host.control("foreign", "read", Operation::Cancel).is_err());
        let result = host.resume(&read);
        assert!(result.is_ok());
        host.control(&credential, "read", Operation::Cancel)
            .unwrap();
        assert_eq!(host.deliver(read, result), Err(Code::Cancelled));
        assert_eq!(host.live.evidence.bodies, 0);
        host.shutdown().await;
    });
}

#[test]
fn unknown_commit_or_inconsistent_refresh_blocks_every_opening_without_recovery() {
    run(async {
        for unknown in [true, false] {
            let mut host = Host::new().await;
            host.change(Review(
                Client::Scanner,
                Coverage::Application,
                ApproveExplicit,
            ))
            .await
            .unwrap();
            let project = host.live.primary.project;
            let credential = host.start(project);
            host.start(host.live.other.project);
            let mut completion = host.begin(host.local(ApproveExplicit)).unwrap().await;
            let result = if unknown {
                completion.1 = Err(RegistryError::completion_unknown("reply lost".into()));
                host.saved(completion)
            } else {
                host.saved(completion).unwrap();
                let mut observation = host.reread().unwrap().await;
                observation.1 = Ok(host.snapshot.clone());
                host.refreshed(observation)
            };
            assert_eq!(result, Err(Failure::Recovery));
            assert!(host.live.other.reader.is_none());
            assert_eq!(
                host.capture(&credential, "1", true).err(),
                Some(Code::Revoked)
            );
            host.reopen();
            assert_eq!(host.offer(project).err(), Some(Code::Revoked));
            assert_eq!(host.refresh().await, Err(Failure::Recovery));
            host.shutdown().await;
        }
    });
}
