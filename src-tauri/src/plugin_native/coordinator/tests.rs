use super::shutdown::{Exit, Startup};
use super::*;
use crate::plugin_native::fixture::component;
use crate::plugin_registry::NativePermission::ProjectContentRead;

fn allowed() -> EnablementComponent {
    component(&[ProjectContentRead])
}

fn ready() -> Coordinator {
    let mut host = Coordinator::new();
    let attempt = host.services.opening.clone();
    host.startup_finished(&attempt, Startup::Ready);
    host
}

fn active() -> (Coordinator, String) {
    let mut host = ready();
    assert!(host.open());
    host.enroll();
    let token = host.attach(&allowed()).unwrap();
    (host, token)
}

fn close(host: &mut Coordinator) -> Attempt {
    let attempt = host.prompt().unwrap();
    host.decide_close(&attempt, true);
    attempt
}

fn cleanup(host: &Coordinator) -> Attempt {
    let Exit::Cleaning(attempt) = &host.services.exit else {
        panic!("registry cleanup has not started");
    };
    assert!(host.services.location.is_some());
    attempt.clone()
}

#[test]
fn writer_does_not_depend_on_startup_or_a_grant() {
    for outcome in [
        Startup::InitializationBlocked,
        Startup::SettingsUnavailable,
        Startup::Ready,
    ] {
        let mut host = Coordinator::new();
        assert!(host.open());
        host.enroll();
        assert_eq!(host.attach(&allowed()), Err(Code::Unavailable));
        let opening = host.services.opening.clone();
        host.startup_finished(&opening, outcome);
        let mut denied = allowed();
        denied.decisions.clear();
        let error = if host.services.ready() {
            Code::PermissionDenied
        } else {
            Code::Unavailable
        };
        assert_eq!(host.attach(&denied), Err(error));
        assert!(host.admit("unbound", Reservation::Chapter).is_err());
        assert_eq!(host.requests.outstanding(), 0);
        let attempt = close(&mut host);
        host.writer_finished(&attempt, true);
        assert!(host.project.is_none());
    }
}

#[test]
fn loss_before_dispatch_during_work_or_after_body_completion_blocks_delivery() {
    for stage in 0..3 {
        let (mut host, token) = active();
        let mut task = host.admit(&token, Reservation::Chapter).unwrap();
        if stage > 0 {
            host.dispatch(&task).unwrap();
        }
        if stage == 2 {
            host.release_dependency(&mut task);
        }
        host.registry_lost();
        assert_eq!(task.work.check(), Err(Code::Revoked));
        assert_eq!(host.attach(&allowed()), Err(Code::Unavailable));
        host.recovered();
        assert!(host.admit(&token, Reservation::Chapter).is_err());
        let fresh = host.attach(&allowed()).unwrap();
        if stage == 0 {
            assert_eq!(host.dispatch(&task), Err(Code::Revoked));
        }
        let mut current = host.admit(&fresh, Reservation::Chapter).unwrap();
        assert_eq!(host.requests.outstanding(), 2);
        assert_eq!(host.finish(&mut task), Err(Code::Revoked));
        assert_eq!(host.finish(&mut task), Err(Code::InvalidInput));
        assert_eq!(host.requests.outstanding(), 1);
        host.dispatch(&current).unwrap();
        host.finish(&mut current).unwrap();
    }
}

#[test]
fn replacing_the_document_requires_new_enrollment_and_attachment() {
    let (mut host, token) = active();
    let mut capture = host.admit(&token, Reservation::Capture).unwrap();
    host.lose_document();
    assert_eq!(host.attach(&allowed()), Err(Code::Revoked));
    host.enroll();
    let fresh = host.attach(&allowed()).unwrap();
    assert!(host.admit(&token, Reservation::Chapter).is_err());
    assert_eq!(host.finish(&mut capture), Err(Code::Revoked));
    let mut current = host.admit(&fresh, Reservation::Capture).unwrap();
    host.finish(&mut current).unwrap();
}

#[test]
fn cancelling_a_prompt_cannot_restore_revoked_access() {
    for denied in [false, true] {
        let (mut host, token) = active();
        let mut read = host.admit(&token, Reservation::Chapter).unwrap();
        let prompt = host.prompt().unwrap();
        if denied {
            host.invalidate();
        }
        host.decide_close(&prompt, false);
        host.decide_close(&prompt, true);
        assert_eq!(host.project.as_ref().unwrap().writer, Writer::Editing);
        let result = host.finish(&mut read);
        if denied {
            assert_eq!(result, Err(Code::Revoked));
            assert!(host.admit(&token, Reservation::Capture).is_err());
        } else {
            result.unwrap();
            let mut next = host.admit(&token, Reservation::Capture).unwrap();
            host.finish(&mut next).unwrap();
        }
    }
}

#[test]
fn opening_release_needs_both_writer_success_and_worker_release() {
    for writer_first in [false, true] {
        let (mut host, token) = active();
        let mut capture = host.admit(&token, Reservation::Capture).unwrap();
        let mut read = host.admit(&token, Reservation::Chapter).unwrap();
        host.dispatch(&read).unwrap();
        let opening = host.project.as_ref().unwrap().opening.identity();
        let attempt = close(&mut host);
        assert!(host.admit(&token, Reservation::Capture).is_err());
        assert_eq!(read.work.check(), Err(Code::Revoked));
        assert_eq!(capture.work.check(), Err(Code::Revoked));
        host.quit();
        assert_eq!(host.services.exit, Exit::Running);
        if writer_first {
            host.writer_finished(&attempt, true);
        }
        assert_eq!(host.finish(&mut capture), Err(Code::Revoked));
        assert!(opening.upgrade().is_some());
        host.release_dependency(&mut read);
        if !writer_first {
            assert!(opening.upgrade().is_some());
            host.writer_finished(&attempt, true);
        }
        assert!(opening.upgrade().is_none());
        assert_eq!(host.requests.outstanding(), 1);
        host.quit();
        assert_eq!(host.services.exit, Exit::Draining);
        assert_eq!(host.finish(&mut read), Err(Code::Revoked));
        let drain = cleanup(&host);
        host.cleanup_finished(&drain, true);
        assert_eq!(host.services.exit, Exit::Stopped);
    }
}

#[test]
fn failed_close_retains_writer_but_old_completions_cannot_close_a_reopened_project() {
    let (mut host, token) = active();
    let original = host.project.as_ref().unwrap().opening.identity();
    let mut old = host.admit(&token, Reservation::Chapter).unwrap();
    let failed = close(&mut host);
    host.writer_finished(&failed, false);
    assert!(original.upgrade().is_some());
    assert_eq!(host.attach(&allowed()), Err(Code::Unavailable));
    host.reconcile();
    assert!(host.admit(&token, Reservation::Chapter).is_err());
    let retry_token = host.attach(&allowed()).unwrap();
    let retry = close(&mut host);
    host.writer_finished(&failed, true);
    host.release_dependency(&mut old);
    assert!(original.upgrade().is_some());
    host.writer_finished(&retry, true);
    assert!(original.upgrade().is_none());
    assert!(host.open());
    let fresh = host.attach(&allowed()).unwrap();
    assert!(host.admit(&retry_token, Reservation::Capture).is_err());
    let mut current = host.admit(&fresh, Reservation::Chapter).unwrap();
    host.writer_finished(&retry, true);
    assert_eq!(host.finish(&mut old), Err(Code::Revoked));
    assert_eq!(host.finish(&mut old), Err(Code::InvalidInput));
    assert_eq!(host.project.as_ref().unwrap().dependent, 1);
    host.finish(&mut current).unwrap();
}

#[test]
fn quit_during_startup_or_settings_waits_for_the_exact_attempt_and_drains_once() {
    for starting in [false, true] {
        let mut host = if starting {
            Coordinator::new()
        } else {
            ready()
        };
        let opening = host.services.opening.clone();
        let settings = host.begin_settings();
        host.quit();
        host.quit();
        host.startup_finished(&Attempt::default(), Startup::Ready);
        host.settings_finished(&Attempt::default());
        assert_eq!(host.services.exit, Exit::Draining);
        assert!(host.services.location.is_some());
        assert!(!host.open());
        if starting {
            host.startup_finished(&opening, Startup::Ready);
        } else {
            host.settings_finished(&settings.unwrap());
        }
        assert!(!host.services.ready());
        assert!(host.begin_settings().is_none());
        let drain = cleanup(&host);
        host.quit();
        host.cleanup_finished(&Attempt::default(), true);
        assert_eq!(cleanup(&host), drain);
        host.cleanup_finished(&drain, true);
        host.cleanup_finished(&drain, false);
        assert_eq!(host.services.exit, Exit::Stopped);
        assert!(host.services.location.is_none());
    }
}

#[test]
fn a_foreign_or_dropped_task_cannot_acknowledge_cleanup() {
    let (mut host, token) = active();
    let (mut other, other_token) = active();
    let read = host.admit(&token, Reservation::Chapter).unwrap();
    let mut foreign = other.admit(&other_token, Reservation::Chapter).unwrap();
    let attempt = close(&mut host);
    host.writer_finished(&attempt, true);
    drop(read);
    host.release_dependency(&mut foreign);
    assert_eq!(host.finish(&mut foreign), Err(Code::InvalidInput));
    assert_eq!(host.project.as_ref().unwrap().dependent, 1);
    assert_eq!(host.requests.outstanding(), 1);
    other.finish(&mut foreign).unwrap();
    assert_eq!(other.project.as_ref().unwrap().dependent, 0);
}

#[test]
fn failed_startup_remains_distinct_from_its_cleanup_outcome() {
    for success in [false, true] {
        let mut host = Coordinator::new();
        let opening = host.services.opening.clone();
        host.startup_finished(&opening, Startup::RecoveryRequired);
        host.quit();
        let drain = cleanup(&host);
        host.startup_finished(&opening, Startup::Ready);
        host.cleanup_finished(&drain, success);
        assert_eq!(host.services.startup, Some(Startup::RecoveryRequired));
        if success {
            assert_eq!(host.services.exit, Exit::Stopped);
            assert!(host.services.location.is_none());
        } else {
            host.cleanup_finished(&drain, true);
            assert_eq!(host.services.exit, Exit::Failed);
            assert!(host.services.location.is_some());
        }
    }
}
