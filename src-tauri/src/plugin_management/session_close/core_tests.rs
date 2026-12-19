use std::{cell::Cell, rc::Rc};

use super::*;
use crate::plugin_management::{CleanupAttemptId, CloseRequestId, FenceId, ServiceId};

#[derive(Clone, Default)]
struct TestClock(Rc<Cell<u64>>);

impl Clock for TestClock {
    fn now_ms(&self) -> u64 {
        self.0.get()
    }
}

struct Driver {
    core: Core<TestClock>,
    workspace: NativeBinding,
    owner: Owner,
    clock: TestClock,
}

fn id(value: u64) -> String {
    format!("{value:032x}")
}

fn generation(value: u64) -> Counter {
    Counter::new(value).unwrap()
}

impl Driver {
    fn new(platform: Platform) -> Self {
        let owner = Owner {
            service: ServiceId::parse(&id(1)).unwrap(),
            document: DocumentId::parse(&id(2)).unwrap(),
        };
        let clock = TestClock::default();
        let (core, workspace) = Core::new(clock.clone(), platform, owner.clone(), Counter::ZERO);
        Self {
            core,
            workspace,
            owner,
            clock,
        }
    }

    fn tag(&self, value: u64) -> CloseTag {
        CloseTag {
            owner: self.owner.clone(),
            request: CloseRequestId::parse(&id(value)).unwrap(),
            attempt: CleanupAttemptId::parse(&id(value)).unwrap(),
            fence: FenceId::parse(&id(value)).unwrap(),
            generation: self.core.state().generation,
        }
    }

    fn workspace(&mut self, operation: WorkspaceOperation) -> Result<(Reply, Vec<Effect>)> {
        let owner = (!matches!(operation, WorkspaceOperation::Attach)).then(|| self.owner.clone());
        self.core.workspace(
            &self.workspace,
            &self.owner.document,
            WorkspaceRequest { owner, operation },
        )
    }

    fn start(&mut self) -> CloseTag {
        let tag = self.tag(10);
        assert_eq!(
            self.core
                .native_close(&self.workspace, tag.clone())
                .unwrap()
                .len(),
            2
        );
        tag
    }

    fn accept(&mut self) -> CloseTag {
        let tag = self.start();
        let capture = WorkspaceOperation::Fenced {
            tag: tag.clone(),
            generation: tag.generation,
        };
        assert!(self.workspace(capture).unwrap().1.is_empty());
        let (_, effects) = self
            .workspace(WorkspaceOperation::Accept { tag: tag.clone() })
            .unwrap();
        assert!(matches!(
            effects.as_slice(),
            [
                Effect {
                    action: NativeAction::Lifecycle(ModelEffect::Hide { .. }),
                    ..
                },
                Effect {
                    action: NativeAction::Lifecycle(ModelEffect::CleanupHost { .. }),
                    ..
                }
            ]
        ));
        tag
    }

    fn present(&mut self) -> (NativeBinding, Presentation) {
        self.clock.0.set(5000);
        let effects = self.core.tick();
        self.register_status_effect(effects)
    }

    fn register_status_effect(
        &mut self,
        mut effects: Vec<Effect>,
    ) -> (NativeBinding, Presentation) {
        assert_eq!(effects.len(), 1);
        let action = self.core.dispatch(effects.pop().unwrap()).unwrap();
        let NativeAction::ShowStatus {
            presentation,
            binding: None,
            ..
        } = action
        else {
            panic!("expected first status presentation: {action:?}");
        };
        let document = DocumentId::parse(&id(3)).unwrap();
        let binding = self.core.register_status(&presentation, document).unwrap();
        (binding, presentation)
    }

    fn status(
        &mut self,
        binding: &NativeBinding,
        operation: StatusOperation,
        token: Option<ForceToken>,
    ) -> Result<(Reply, Vec<Effect>)> {
        let document =
            (!matches!(operation, StatusOperation::Connect)).then(|| binding.document().clone());
        self.core.status(
            binding,
            binding.document(),
            StatusRequest {
                document,
                operation,
            },
            token,
        )
    }

    fn destroyed(&mut self) -> Result<Vec<Effect>> {
        self.core.native_evidence(
            &self.workspace,
            NativeEvidence::Destroyed {
                owner: self.owner.clone(),
            },
        )
    }
}

#[test]
fn registration_checks_role_and_actual_lifetime_even_with_identical_document() {
    let mut driver = Driver::new(Platform::MacOs);
    let foreign = Driver::new(Platform::MacOs);
    assert_eq!(foreign.workspace.document(), driver.workspace.document());
    let request = WorkspaceRequest {
        owner: None,
        operation: WorkspaceOperation::Attach,
    };
    assert!(matches!(
        driver
            .core
            .workspace(&foreign.workspace, &driver.owner.document, request.clone()),
        Err(ProtocolError::Unavailable)
    ));
    let first = driver.workspace(WorkspaceOperation::Attach).unwrap().0;
    assert_eq!(
        first,
        driver.workspace(WorkspaceOperation::Attach).unwrap().0
    );
    driver.accept();
    let (status, _) = driver.present();
    assert!(matches!(
        driver
            .core
            .workspace(&status, &driver.owner.document, request),
        Err(ProtocolError::Unavailable)
    ));
    let connect = StatusRequest {
        document: None,
        operation: StatusOperation::Connect,
    };
    assert!(matches!(
        driver
            .core
            .status(&driver.workspace, status.document(), connect, None),
        Err(ProtocolError::Unavailable)
    ));
    assert!(matches!(
        driver
            .status(&status, StatusOperation::Connect, None)
            .unwrap()
            .0,
        Reply::Connected { .. }
    ));
    driver.core.revoke_status(&status).unwrap();
    assert!(matches!(
        driver.status(&status, StatusOperation::Connect, None),
        Err(ProtocolError::Unavailable)
    ));
}

#[test]
fn fenced_sync_is_exact_and_read_recovers_lost_acceptance_without_replaying_effects() {
    let mut driver = Driver::new(Platform::MacOs);
    let tag = driver.start();
    assert!(matches!(
        driver.workspace(WorkspaceOperation::Accept { tag: tag.clone() }),
        Err(ProtocolError::Unavailable)
    ));
    let capture = WorkspaceOperation::Fenced {
        tag: tag.clone(),
        generation: generation(4),
    };
    let (first, effects) = driver.workspace(capture.clone()).unwrap();
    assert!(effects.is_empty());
    assert_eq!(first, driver.workspace(capture).unwrap().0);
    let state = driver.core.state();
    assert!(state.fenced);
    let current = state.close.unwrap().tag;
    assert_eq!(current.generation, generation(4));
    assert!(matches!(
        driver.workspace(WorkspaceOperation::Fenced {
            tag: current.clone(),
            generation: generation(5)
        }),
        Err(ProtocolError::Stale)
    ));
    assert_eq!(driver.core.state().generation, generation(4));
    assert_eq!(driver.core.state().close.unwrap().tag, current);

    assert!(matches!(
        driver.workspace(WorkspaceOperation::Fenced {
            tag: current.clone(),
            generation: generation(3)
        }),
        Err(ProtocolError::Stale)
    ));
    assert!(matches!(
        driver.workspace(WorkspaceOperation::Cancel {
            tag: current.clone()
        }),
        Err(ProtocolError::Busy)
    ));
    assert!(matches!(
        driver.workspace(WorkspaceOperation::Accept { tag }),
        Err(ProtocolError::Stale)
    ));
    let accept = WorkspaceOperation::Accept { tag: current };
    assert_eq!(driver.workspace(accept.clone()).unwrap().1.len(), 2);
    assert!(driver.workspace(accept).unwrap().1.is_empty());
    let (reply, effects) = driver.workspace(WorkspaceOperation::Read).unwrap();
    assert!(effects.is_empty());
    assert_eq!(reply, Reply::State(driver.core.state()));
    assert_eq!(
        driver.core.state().close.unwrap().outcome,
        CloseOutcome::Accepted
    );
}

#[test]
fn host_success_without_drain_execution_retains_pending_close() {
    let mut driver = Driver::new(Platform::Linux);
    let tag = driver.accept();
    assert!(driver
        .core
        .complete(ModelCompletion::Hidden {
            tag: tag.clone(),
            success: true
        })
        .unwrap()
        .is_empty());
    let (reply, effects) = driver
        .workspace(WorkspaceOperation::HostComplete {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    assert_eq!(effects.len(), 1);
    drop(effects);
    let (read, effects) = driver.workspace(WorkspaceOperation::Read).unwrap();
    assert_eq!(read, reply);
    assert!(effects.is_empty());
    let state = driver.core.state();
    assert!(state.fenced);
    assert!(!state.managed_starts_allowed);
    assert!(!state.native_finalization_pending);
    let close = state.close.unwrap();
    assert_eq!(close.tag, tag);
    assert_eq!(close.host, Barrier::Complete);
    assert_eq!(close.drain, Barrier::Pending);
    assert!(!close.destroyed);
}

#[test]
fn resume_requires_exact_cancel_release_and_current_observation() {
    let mut driver = Driver::new(Platform::MacOs);
    let tag = driver.start();
    driver
        .workspace(WorkspaceOperation::Cancel { tag: tag.clone() })
        .unwrap();
    assert_eq!(driver.core.state().release, Some(tag.clone()));
    assert!(!driver.core.state().managed_starts_allowed);
    let mut wrong = tag.clone();
    wrong.generation = generation(1);
    assert!(matches!(
        driver.workspace(WorkspaceOperation::ResumeReady {
            tag: wrong,
            generation: generation(10)
        }),
        Err(ProtocolError::Stale)
    ));
    assert_eq!(driver.core.state().generation, Counter::ZERO);
    for value in [2, 2, 3] {
        driver
            .workspace(WorkspaceOperation::ResumeReady {
                tag: tag.clone(),
                generation: generation(value),
            })
            .unwrap();
    }
    assert_eq!(driver.core.state().generation, generation(3));
    assert!(driver.core.state().managed_starts_allowed);
    let newer = driver.tag(11);
    driver
        .core
        .native_close(&driver.workspace, newer.clone())
        .unwrap();
    assert!(driver.core.state().release.is_none());
    assert!(matches!(
        driver.workspace(WorkspaceOperation::ResumeReady {
            tag,
            generation: generation(4)
        }),
        Err(ProtocolError::Stale)
    ));
    driver
        .workspace(WorkspaceOperation::Cancel { tag: newer.clone() })
        .unwrap();
    driver
        .core
        .native_evidence(
            &driver.workspace,
            NativeEvidence::RegistryInvalidated {
                owner: driver.owner.clone(),
                generation: generation(3),
            },
        )
        .unwrap();
    assert!(driver.core.state().release.is_none());
    assert!(matches!(
        driver.workspace(WorkspaceOperation::ResumeReady {
            tag: newer,
            generation: generation(4)
        }),
        Err(ProtocolError::Stale)
    ));
    assert_eq!(driver.core.state().generation, generation(3));
    assert!(!driver.core.state().managed_starts_allowed);
}

#[test]
fn injected_native_host_completion_requests_status_without_a_timer() {
    let mut driver = Driver::new(Platform::Linux);
    let tag = driver.accept();
    let effects = driver
        .core
        .complete(ModelCompletion::HostCleanup {
            tag: tag.clone(),
            success: false,
        })
        .unwrap();
    let (status, presentation) = driver.register_status_effect(effects);
    assert!(driver
        .core
        .status_presented(&presentation, &status, true)
        .unwrap()
        .is_empty());
    assert_eq!(driver.clock.now_ms(), 0);
    let before = driver.core.state();
    let close = before.close.as_ref().unwrap();
    assert_eq!(close.host, Barrier::Failed);
    assert_eq!(close.drain, Barrier::NotRequested);
    let (reply, effects) = driver
        .status(&status, StatusOperation::Read { tag }, None)
        .unwrap();
    assert_eq!(reply, Reply::State(before.clone()));
    assert!(effects.is_empty());
    assert_eq!(driver.core.state(), before);
}

#[test]
fn host_completion_failure_is_monotonic_and_does_not_reissue_status() {
    let mut driver = Driver::new(Platform::Linux);
    let tag = driver.accept();
    let failed = WorkspaceOperation::HostComplete {
        tag: tag.clone(),
        success: false,
    };
    let (_, effects) = driver.workspace(failed.clone()).unwrap();
    let (status, presentation) = driver.register_status_effect(effects);
    driver
        .core
        .status_presented(&presentation, &status, true)
        .unwrap();
    assert_eq!(
        driver.clock.now_ms(),
        0,
        "failure must not wait for the timer"
    );
    let before = driver.core.state();
    let (reply, effects) = driver
        .status(&status, StatusOperation::Read { tag: tag.clone() }, None)
        .unwrap();
    assert_eq!(reply, Reply::State(before.clone()));
    assert!(effects.is_empty());
    assert_eq!(driver.core.state(), before);
    assert!(driver.workspace(failed).unwrap().1.is_empty());
    driver.clock.0.set(5_000);
    assert!(driver.core.tick().is_empty());
    assert!(!driver.core.consume_exit_permit(&ExitPermit {
        tag: tag.clone(),
        unfinished_cleanup: false,
    }));
    assert!(matches!(
        driver.workspace(WorkspaceOperation::HostComplete { tag, success: true }),
        Err(ProtocolError::Stale)
    ));
    let close = driver.core.state().close.unwrap();
    assert_eq!(close.host, Barrier::Failed);
    assert_eq!(close.drain, Barrier::NotRequested);
    assert_eq!(close.phase, Phase::CleanupFailed);
}

#[test]
fn verification_status_transport_only_connects_and_reads_the_exact_registration() {
    use crate::plugin_management::{capacity::Capacity, session_close::transport::ControlCalls};

    let mut driver = Driver::new(Platform::Linux);
    driver.accept();
    let (status, presentation) = driver.present();
    driver
        .core
        .check_status_presentation(&presentation, &status)
        .unwrap();
    let calls = ControlCalls::new(Capacity::default());
    let connect = br#"{"version":1,"operation":{"kind":"connect"}}"#;
    let imposter = NativeBinding::issue(status.document().clone());
    assert!(matches!(
        calls.read_only_status(&mut driver.core, &imposter, connect),
        Err(ProtocolError::Unavailable)
    ));
    let request = StatusRequest {
        document: None,
        operation: StatusOperation::Connect,
    };
    let delivery = calls
        .deliver_read_only_status(&mut driver.core, &status, request)
        .unwrap();
    driver
        .core
        .status_presented(&presentation, &status, true)
        .unwrap();
    assert!(driver
        .core
        .check_status_presentation(&presentation, &status)
        .is_err());
    let reply: serde_json::Value = serde_json::from_slice(delivery.bytes()).unwrap();
    assert_eq!(reply["body"]["kind"], "connected");
    let tag = &reply["body"]["state"]["close"]["tag"];
    let request = |kind| {
        serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "document": reply["body"]["document"],
            "operation": {"kind": kind, "tag": tag},
        }))
        .unwrap()
    };
    let before = driver.core.state();
    let read = request("read");
    assert!(calls
        .read_only_status(&mut driver.core, &status, &read)
        .is_ok());
    for kind in ["keepWaiting", "cancelForce", "prepareForce"] {
        assert!(matches!(
            calls.read_only_status(&mut driver.core, &status, &request(kind)),
            Err(ProtocolError::InvalidInput)
        ));
    }
    assert_eq!(driver.core.state(), before);
    driver.core.revoke_status(&status).unwrap();
    assert!(matches!(
        calls.read_only_status(&mut driver.core, &status, &read),
        Err(ProtocolError::Unavailable)
    ));
}

#[test]
fn graceful_terminal_effect_waits_for_exact_status_destruction() {
    use crate::{
        startup_evidence::{withhold_host_release, StatusClose},
        startup_exit::dispatch_exit,
    };

    for (platform, requested) in [
        (Platform::MacOs, false),
        (Platform::Linux, false),
        (Platform::Linux, true),
    ] {
        let mut driver = Driver::new(platform);
        driver.clock.0.set(10_000);
        let tag = driver.accept();
        driver.clock.0.set(14_999);
        assert!(driver.core.tick().is_empty());
        driver.clock.0.set(15_000);
        let effects = driver.core.tick();
        let (status, presentation) = driver.register_status_effect(effects);
        driver
            .core
            .status_presented(&presentation, &status, true)
            .unwrap();
        let effects = driver
            .core
            .native_close(&driver.workspace, tag.clone())
            .unwrap();
        assert!(matches!(
            effects.as_slice(),
            [Effect {
                action: NativeAction::ShowStatus {
                    binding: Some(_),
                    ..
                },
                ..
            }]
        ));
        assert!(matches!(
            driver.core.status_presented(&presentation, &status, false),
            Err(ProtocolError::Stale)
        ));
        assert!(driver.core.tick().is_empty());
        let (pending, _) = driver.workspace(WorkspaceOperation::Read).unwrap();
        let mut hidden = StatusClose::default();
        hidden.presented();
        hidden.closed(Some((false, true)));
        assert!(!hidden.hidden(Some((false, false))));
        assert!(withhold_host_release(&pending, None));
        hidden.closed(Some((false, false)));
        assert!(hidden.hidden(Some((false, false))));
        assert!(!withhold_host_release(&pending, Some(&tag)));
        let complete = WorkspaceOperation::HostComplete {
            tag: tag.clone(),
            success: true,
        };
        assert!(matches!(
            driver.workspace(complete.clone()).unwrap().1.as_slice(),
            [Effect {
                action: NativeAction::Lifecycle(ModelEffect::DrainNative { .. }),
                ..
            }]
        ));
        assert!(driver.workspace(complete).unwrap().1.is_empty());
        assert!(matches!(
            driver
                .core
                .complete(ModelCompletion::NativeDrain {
                    tag: tag.clone(),
                    success: true
                })
                .unwrap()
                .as_slice(),
            [Effect {
                action: NativeAction::Lifecycle(ModelEffect::Destroy { .. }),
                ..
            }]
        ));
        driver
            .core
            .complete(ModelCompletion::DestroyRequested {
                tag: tag.clone(),
                success: true,
            })
            .unwrap();
        assert!(!driver.core.state().close.unwrap().destroyed);
        assert!(driver.core.matches_live_status(Some(&status)));
        assert!(!driver.core.matches_live_status(None));
        let mut effects = driver.destroyed().unwrap();
        assert_eq!(effects.len(), 1);
        assert!(matches!(
            driver.core.dispatch(effects.pop().unwrap()),
            Ok(NativeAction::DestroyStatus { binding }) if binding.matches(&status, status.document())
        ));
        assert!(driver.core.state().native_finalization_pending);
        assert_eq!(driver.core.state().close.unwrap().phase, Phase::Finalizing);
        let permit = ExitPermit {
            tag,
            unfinished_cleanup: false,
        };
        assert!(!driver.core.consume_exit_permit(&permit));
        let imposter = NativeBinding::issue(status.document().clone());
        assert!(!driver.core.matches_live_status(Some(&imposter)));
        assert!(matches!(
            driver.core.status_destroyed(&imposter),
            Err(ProtocolError::Stale)
        ));
        assert!(matches!(
            driver.status(&status, StatusOperation::Connect, None),
            Err(ProtocolError::Unavailable)
        ));
        driver
            .core
            .status_destroy_requested(&status, requested)
            .unwrap();
        assert!(driver.core.state().native_finalization_pending);
        assert!(dispatch_exit(&mut driver.core, Vec::new(), &permit.tag).is_err());
        assert!(!driver.core.consume_exit_permit(&permit));
        let mut effects = driver.core.status_destroyed(&status).unwrap();
        assert!(!driver.core.matches_live_status(Some(&status)));
        assert!(!driver.core.consume_exit_permit(&permit));
        if platform == Platform::Linux {
            assert_eq!(
                dispatch_exit(&mut driver.core, effects, &permit.tag),
                Ok(permit.clone())
            );
            assert!(driver.core.consume_exit_permit(&permit));
            assert!(!driver.core.consume_exit_permit(&permit));
        } else {
            assert_eq!(effects.len(), 1);
            assert!(matches!(
                driver.core.dispatch(effects.pop().unwrap()),
                Ok(NativeAction::Lifecycle(ModelEffect::EnterIdle { .. }))
            ));
        }
        assert!(!driver.core.state().native_finalization_pending);
        assert!(driver.core.status_destroyed(&status).unwrap().is_empty());
    }
}

#[test]
fn force_expiry_and_confirmation_use_native_warning_and_leave_workspace_unfinished() {
    let mut driver = Driver::new(Platform::Linux);
    let tag = driver.accept();
    let (status, _) = driver.present();
    let prepare = StatusOperation::PrepareForce { tag: tag.clone() };
    let token = ForceToken::parse(&id(4)).unwrap();
    let (Reply::ForceWarning(first), _) = driver
        .status(&status, prepare.clone(), Some(token.clone()))
        .unwrap()
    else {
        panic!("missing warning");
    };
    let confirm_first = StatusOperation::ConfirmForce {
        tag: tag.clone(),
        token: token.clone(),
        warning_version: first.version,
    };
    driver.clock.0.set(first.expires_at_ms);
    assert!(matches!(
        driver.status(&status, confirm_first.clone(), None),
        Err(ProtocolError::Expired)
    ));
    let (Reply::ForceWarning(second), _) = driver
        .status(&status, prepare, Some(token.clone()))
        .unwrap()
    else {
        panic!("missing warning");
    };
    assert!(matches!(
        driver.status(&status, confirm_first, None),
        Err(ProtocolError::Stale)
    ));
    let confirm = StatusOperation::ConfirmForce {
        tag: tag.clone(),
        token,
        warning_version: second.version,
    };
    let (_, effects) = driver.status(&status, confirm, None).unwrap();
    assert!(matches!(
        effects.as_slice(),
        [Effect {
            action: NativeAction::DestroyStatus { .. },
            ..
        }]
    ));
    let close = driver.core.state().close.unwrap();
    assert!(close.unfinished_termination);
    assert!(!close.destroyed);
    assert_eq!(close.host, Barrier::Pending);
    let permit = ExitPermit {
        tag,
        unfinished_cleanup: true,
    };
    assert!(!driver.core.consume_exit_permit(&permit));
    let mut effects = driver.core.status_destroyed(&status).unwrap();
    assert!(!driver.core.consume_exit_permit(&permit));
    assert_eq!(effects.len(), 1);
    let action = driver.core.dispatch(effects.pop().unwrap()).unwrap();
    assert!(
        matches!(action, NativeAction::Lifecycle(ModelEffect::Exit { permit: issued }) if issued == permit)
    );
    assert!(driver.core.consume_exit_permit(&permit));
}

#[test]
fn registered_show_failure_revokes_connected_reads_and_retains_both_obligations() {
    let mut driver = Driver::new(Platform::Linux);
    let tag = driver.accept();
    driver
        .core
        .complete(ModelCompletion::Hidden {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    let (status, presentation) = driver.present();
    driver
        .status(&status, StatusOperation::Connect, None)
        .unwrap();
    let read = StatusOperation::Read { tag: tag.clone() };
    driver.status(&status, read.clone(), None).unwrap();
    let mut effects = driver
        .core
        .status_presented(&presentation, &status, false)
        .unwrap();
    assert_eq!(effects.len(), 1);
    let action = driver.core.dispatch(effects.pop().unwrap()).unwrap();
    assert!(matches!(action, NativeAction::ShowReadOnlyFallback { tag: issued } if issued == tag));
    assert!(matches!(
        driver.status(&status, read, None),
        Err(ProtocolError::Unavailable)
    ));
    assert!(driver.core.matches_live_status(Some(&status)));
    assert!(driver.core.tick().is_empty());
    let state = driver.core.state();
    assert!(state.fenced);
    let close = state.close.unwrap();
    assert_eq!(close.host, Barrier::Pending);
    assert_eq!(close.drain, Barrier::NotRequested);
    assert!(!close.destroyed);
    for unfinished_cleanup in [false, true] {
        assert!(!driver.core.consume_exit_permit(&ExitPermit {
            tag: tag.clone(),
            unfinished_cleanup
        }));
    }
}

#[test]
fn uncertain_status_creation_falls_back_without_erasing_retirement_obligation() {
    let mut driver = Driver::new(Platform::MacOs);
    let tag = driver.accept();
    let (status, presentation) = driver.present();
    assert!(matches!(
        driver.core.status_not_created(&presentation),
        Err(ProtocolError::Busy)
    ));
    assert!(driver.core.matches_live_status(Some(&status)));
    assert!(
        matches!(driver.core.status_presented(&presentation, &status, false).unwrap().as_slice(), [Effect { action: NativeAction::ShowReadOnlyFallback { tag: captured }, .. }] if captured == &tag)
    );
    assert!(matches!(
        driver.status(&status, StatusOperation::Connect, None),
        Err(ProtocolError::Unavailable)
    ));
    assert!(driver
        .core
        .native_close(&driver.workspace, tag.clone())
        .unwrap()
        .is_empty());
    driver
        .workspace(WorkspaceOperation::HostComplete {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    driver
        .core
        .complete(ModelCompletion::NativeDrain { tag, success: true })
        .unwrap();
    assert!(matches!(
        driver.destroyed().unwrap().as_slice(),
        [Effect {
            action: NativeAction::DestroyStatus { .. },
            ..
        }]
    ));
    assert!(driver.core.state().native_finalization_pending);
}

#[test]
fn linux_without_status_requires_exact_destruction_before_consuming_exit() {
    let mut driver = Driver::new(Platform::Linux);
    let tag = driver.accept();
    let (_, mut effects) = driver
        .workspace(WorkspaceOperation::HostComplete {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    assert_eq!(effects.len(), 1);
    assert!(matches!(
        driver.core.dispatch(effects.pop().unwrap()),
        Ok(NativeAction::Lifecycle(ModelEffect::DrainNative { tag: issued })) if issued == tag
    ));
    let mut effects = driver
        .core
        .complete(ModelCompletion::NativeDrain {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    assert_eq!(effects.len(), 1);
    assert!(matches!(
        driver.core.dispatch(effects.pop().unwrap()),
        Ok(NativeAction::Lifecycle(ModelEffect::Destroy { tag: issued })) if issued == tag
    ));
    assert!(driver
        .core
        .complete(ModelCompletion::DestroyRequested {
            tag: tag.clone(),
            success: true,
        })
        .unwrap()
        .is_empty());
    let expected = ExitPermit {
        tag,
        unfinished_cleanup: false,
    };
    assert!(!driver.core.consume_exit_permit(&expected));
    let foreign = NativeBinding::issue(driver.owner.document.clone());
    assert!(matches!(
        driver.core.native_evidence(
            &foreign,
            NativeEvidence::Destroyed {
                owner: driver.owner.clone(),
            }
        ),
        Err(ProtocolError::Stale)
    ));
    assert!(!driver.core.state().close.unwrap().destroyed);
    assert!(driver.core.matches_live_status(None));
    let effects = driver.destroyed().unwrap();
    assert!(!driver.core.consume_exit_permit(&expected));
    assert_eq!(
        crate::startup_exit::dispatch_exit(&mut driver.core, effects, &expected.tag),
        Ok(expected.clone())
    );
    assert!(driver.core.consume_exit_permit(&expected));
    assert!(!driver.core.consume_exit_permit(&expected));
    assert!(driver.destroyed().unwrap().is_empty());
}

#[test]
fn queued_effects_lose_authority_as_evidence_arrives() {
    let mut driver = Driver::new(Platform::Linux);
    let tag = driver.accept();
    let (status, shown) = driver.present();
    driver.core.status_presented(&shown, &status, true).unwrap();
    let show = driver
        .core
        .native_close(&driver.workspace, tag.clone())
        .unwrap()
        .pop()
        .unwrap();
    assert!(driver.core.effect_is_current(&show));
    let operation = WorkspaceOperation::HostComplete {
        tag: tag.clone(),
        success: true,
    };
    let drain = driver.workspace(operation).unwrap().1.pop().unwrap();
    assert!(driver.core.effect_is_current(&drain));
    let completion = ModelCompletion::NativeDrain { tag, success: true };
    let destroy = driver
        .core
        .complete(completion.clone())
        .unwrap()
        .pop()
        .unwrap();
    assert!(driver.core.effect_is_current(&destroy));
    assert!(!driver.core.effect_is_current(&drain));
    assert!(driver.core.complete(completion).unwrap().is_empty());
    let retire = driver.destroyed().unwrap().pop().unwrap();
    assert!(driver.core.effect_is_current(&retire));
    assert!(!driver.core.effect_is_current(&destroy));
    assert!(!driver.core.effect_is_current(&show));
    let terminal = driver
        .core
        .status_destroyed(&status)
        .unwrap()
        .pop()
        .unwrap();
    assert!(matches!(
        driver.core.dispatch(retire),
        Err(ProtocolError::Stale)
    ));
    assert!(matches!(
        driver.core.dispatch(destroy),
        Err(ProtocolError::Stale)
    ));
    assert!(matches!(
        driver.core.dispatch(show),
        Err(ProtocolError::Stale)
    ));
    let action = driver.core.dispatch(terminal).unwrap();
    let NativeAction::Lifecycle(ModelEffect::Exit { permit }) = &action else {
        panic!("expected exact exit permit");
    };
    assert!(driver.core.consume_exit_permit(permit));
    assert!(!driver.core.consume_exit_permit(permit));
}

#[test]
fn native_evidence_checks_current_observation_not_cancelled_tag_generation() {
    let mut driver = Driver::new(Platform::MacOs);
    let tag = driver.start();
    driver
        .workspace(WorkspaceOperation::Cancel { tag: tag.clone() })
        .unwrap();
    driver
        .workspace(WorkspaceOperation::ResumeReady {
            tag: tag.clone(),
            generation: generation(2),
        })
        .unwrap();
    for value in [0, 3] {
        let evidence = NativeEvidence::DocumentUncertain {
            owner: driver.owner.clone(),
            generation: generation(value),
        };
        assert!(matches!(
            driver.core.native_evidence(&driver.workspace, evidence),
            Err(ProtocolError::Stale)
        ));
        assert!(driver.core.state().managed_starts_allowed);
        assert_eq!(driver.core.state().release.as_ref(), Some(&tag));
    }
    let evidence = NativeEvidence::DocumentUncertain {
        owner: driver.owner.clone(),
        generation: generation(2),
    };
    driver
        .core
        .native_evidence(&driver.workspace, evidence)
        .unwrap();
    assert!(!driver.core.state().managed_starts_allowed);
    assert!(driver.core.state().release.is_none());
    assert!(matches!(
        driver.workspace(WorkspaceOperation::ResumeReady {
            tag,
            generation: generation(2)
        }),
        Err(ProtocolError::Unavailable)
    ));
}

#[test]
fn status_preflight_failure_falls_back_without_inventing_a_destruction_obligation() {
    let mut driver = Driver::new(Platform::MacOs);
    let tag = driver.accept();
    driver.clock.0.set(5000);
    let effect = driver.core.tick().pop().unwrap();
    let NativeAction::ShowStatus {
        presentation,
        binding: None,
        ..
    } = driver.core.dispatch(effect).unwrap()
    else {
        panic!("expected unregistered status presentation");
    };
    let effect = driver
        .core
        .status_not_created(&presentation)
        .unwrap()
        .pop()
        .unwrap();
    assert!(matches!(
        driver.core.dispatch(effect),
        Ok(NativeAction::ShowReadOnlyFallback { .. })
    ));
    assert!(matches!(
        driver.core.status_not_created(&presentation),
        Err(ProtocolError::Stale)
    ));
    assert!(driver.core.tick().is_empty());
    assert!(driver.core.matches_live_status(None));
    assert!(driver
        .core
        .native_close(&driver.workspace, tag.clone())
        .unwrap()
        .is_empty());
    let state = driver.core.state();
    assert!(state.fenced);
    let close = state.close.unwrap();
    assert_eq!(close.host, Barrier::Pending);
    assert_eq!(close.drain, Barrier::NotRequested);
    assert!(!driver.core.consume_exit_permit(&ExitPermit {
        tag: tag.clone(),
        unfinished_cleanup: false,
    }));
    driver
        .workspace(WorkspaceOperation::HostComplete {
            tag: tag.clone(),
            success: true,
        })
        .unwrap();
    driver
        .core
        .complete(ModelCompletion::NativeDrain { tag, success: true })
        .unwrap();
    let effect = driver.destroyed().unwrap().pop().unwrap();
    assert!(matches!(
        driver.core.dispatch(effect),
        Ok(NativeAction::Lifecycle(ModelEffect::EnterIdle { .. }))
    ));
    assert!(!driver.core.state().native_finalization_pending);
}

#[test]
fn dispatch_refuses_effect_from_another_core_with_identical_wire_ids() {
    let mut source = Driver::new(Platform::MacOs);
    let mut destination = Driver::new(Platform::MacOs);
    let tag = source.tag(10);
    let effect = source
        .core
        .native_close(&source.workspace, tag.clone())
        .unwrap()
        .pop()
        .unwrap();
    destination.start();
    assert!(matches!(
        destination.core.dispatch(effect),
        Err(ProtocolError::Stale)
    ));
}

#[test]
fn startup_read_cannot_authorize_host_release_before_exact_hide_confirmation() {
    use crate::{
        plugin_management::lifecycle::{Completion, Failure},
        startup_evidence::withhold_host_release,
    };

    let mut driver = Driver::new(Platform::Linux);
    let tag = driver.accept();
    let wrong_tag = driver.tag(11);
    let (pending, effects) = driver.workspace(WorkspaceOperation::Read).unwrap();
    assert!(effects.is_empty());
    assert!(withhold_host_release(&pending, None));
    assert!(withhold_host_release(&pending, Some(&wrong_tag)));
    let (duplicate, effects) = driver
        .workspace(WorkspaceOperation::Accept { tag: tag.clone() })
        .unwrap();
    assert!(effects.is_empty());
    assert!(withhold_host_release(&duplicate, None));
    assert!(driver
        .core
        .complete(Completion::Hidden {
            tag: tag.clone(),
            success: true
        })
        .unwrap()
        .is_empty());
    let (hidden, _) = driver.workspace(WorkspaceOperation::Read).unwrap();
    assert!(!withhold_host_release(&hidden, Some(&tag)));

    let mut driver = Driver::new(Platform::Linux);
    let tag = driver.accept();
    let _undispatched = driver
        .core
        .complete(Completion::Hidden {
            tag,
            success: false,
        })
        .unwrap();
    let (failed, effects) = driver.workspace(WorkspaceOperation::Read).unwrap();
    assert!(effects.is_empty());
    assert!(!withhold_host_release(&failed, None));
    assert!(
        matches!(failed, Reply::State(state) if state.close.as_ref().unwrap().failure == Some(Failure::Hide))
    );
}
