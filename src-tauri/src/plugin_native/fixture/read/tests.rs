#[cfg(any(target_os = "macos", target_os = "linux"))]
mod filesystem;

use super::*;
use crate::plugin_native::fixture::{component, parse};
use crate::plugin_registry::{NativePermission::ProjectFilesList, PermissionMode::Secure};
use serde_json::json;
use std::future::Future;
use std::task::Poll;

fn run(test: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let limit = Instant::now() + Duration::from_secs(10);
        let mut test = std::pin::pin!(test);
        loop {
            assert!(Instant::now() < limit, "read fixture timed out");
            let progress = std::future::poll_fn(|cx| Poll::Ready(test.as_mut().poll(cx))).await;
            if progress.is_ready() {
                return;
            }
            tokio::task::yield_now().await;
        }
    });
}

fn message(token: &str, id: u32) -> String {
    json!({"v":1, "op":"read", "credential":token, "requestId":id.to_string(), "path":"fixture.bin"}).to_string()
}

fn confirm(start: &mut Start, token: &str) {
    let raw = json!({"v":1, "op":"confirm", "attemptId":start.id(), "credential":token});
    let request = decode(Route::Activation, &raw.to_string(), false).unwrap();
    assert_eq!(start.send(request).unwrap(), json!({"v":1,"result":null}));
}

fn failure(result: Response, code: &str) {
    assert_eq!(parse(result.unwrap_err()), json!({"v":1,"code":code}));
}

fn pause() -> (Pause, oneshot::Receiver<()>, mpsc::Sender<()>) {
    let (reached, started) = oneshot::channel();
    let (release, resume) = mpsc::channel();
    (
        Pause {
            reached,
            resume,
            observed: None,
        },
        started,
        release,
    )
}

async fn drain(driver: &mut Driver, now: Instant) {
    while !driver.jobs.is_empty() {
        driver.tick(now).await;
        tokio::task::yield_now().await;
    }
}

#[test]
fn setup_gates_binary_delivery_and_replies_follow_invocations() {
    run(async {
        let mut driver = Driver::default();
        let mut start = Start::new();
        let token = start.attach();
        let (pause, mut started, release) = pause();
        let mut first = driver
            .submit(&mut start, &message(&token, 1), Some(pause))
            .await;
        driver.tick(start.now).await;
        assert!(driver.jobs[0].worker.is_none());
        assert!(matches!(
            started.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        confirm(&mut start, &token);
        driver.tick(start.now).await;
        started.await.unwrap();
        let missing = message(&token, 2).replace("fixture.bin", "other.bin");
        let second = driver.submit(&mut start, &missing, None).await;
        while driver.jobs.len() == 2 {
            driver.tick(start.now).await;
            tokio::task::yield_now().await;
        }
        failure(second.await.unwrap(), "not-found");
        assert!(matches!(
            first.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        release.send(()).unwrap();
        drain(&mut driver, start.now).await;
        assert_eq!(first.await.unwrap().unwrap(), CONTENT);
    });
}

#[test]
fn malformed_unauthorized_and_failed_setup_requests_never_start() {
    run(async {
        let mut driver = Driver::default();
        let mut denied = Start::with(&component(&[ProjectFilesList]), Secure);
        let token = denied.attach();
        confirm(&mut denied, &token);
        for (raw, expected) in [
            ("{}".to_owned(), "invalid-input"),
            (message("foreign", 1), "revoked"),
            (message(&token, 2), "permission-denied"),
        ] {
            let response = driver.submit(&mut denied, &raw, None).await;
            assert!(driver.jobs.is_empty());
            failure(response.await.unwrap(), expected);
        }
        let mut start = Start::new();
        let token = start.attach();
        let (pause, started, _release) = pause();
        let response = driver
            .submit(&mut start, &message(&token, 1), Some(pause))
            .await;
        start.send(Request::End { credential: token }).unwrap();
        driver.tick(start.now).await;
        assert!(driver.jobs.is_empty());
        assert!(started.await.is_err());
        failure(response.await.unwrap(), "revoked");
    });
}

#[test]
fn stopped_worker_settles_before_cleanup_but_keeps_its_reservation() {
    run(async {
        for (reason, code) in [
            ("cancelled", Code::Cancelled),
            ("deadline-exceeded", Code::DeadlineExceeded),
            ("revoked", Code::Revoked),
        ] {
            let mut driver = Driver::default();
            let mut start = Start::new();
            let token = start.attach();
            confirm(&mut start, &token);
            let (mut hold, started, release) = pause();
            let (observer, observed) = oneshot::channel();
            hold.observed = Some(observer);
            let response = driver
                .submit(&mut start, &message(&token, 1), Some(hold))
                .await;
            driver.tick(start.now).await;
            started.await.unwrap();
            match reason {
                "cancelled" => {
                    let raw = json!({"v":1,"op":"cancel","credential":token,"requestId":"1"});
                    let ack = driver.control(&mut start, &raw.to_string()).unwrap();
                    assert_eq!(parse(ack), json!({"v":1,"result":null}));
                }
                "deadline-exceeded" => start.now += Duration::from_secs(30),
                _ => {
                    assert_eq!(
                        start.authorization.revalidate(Secure, &[]),
                        Err(Code::PermissionDenied)
                    );
                }
            };
            driver.tick(start.now).await;
            failure(response.await.unwrap(), reason);
            assert_eq!(driver.jobs.len(), 1);
            if reason != "revoked" {
                let (hold, reached, resume) = pause();
                let next = driver
                    .submit(&mut start, &message(&token, 2), Some(hold))
                    .await;
                driver.tick(start.now).await;
                reached.await.unwrap();
                let excess = driver.submit(&mut start, &message(&token, 3), None).await;
                failure(excess.await.unwrap(), "limit-exceeded");
                resume.send(()).unwrap();
                release.send(()).unwrap();
                drain(&mut driver, start.now).await;
                assert_eq!(next.await.unwrap().unwrap(), CONTENT);
            } else {
                release.send(()).unwrap();
                drain(&mut driver, start.now).await;
            }
            assert_eq!(observed.await.unwrap(), Err(code));
        }
    });
}

#[test]
fn completed_bytes_are_suppressed_if_the_opening_closes_before_delivery() {
    run(async {
        let mut driver = Driver::default();
        let mut start = Start::new();
        let token = start.attach();
        confirm(&mut start, &token);
        let response = driver.submit(&mut start, &message(&token, 1), None).await;
        driver.tick(start.now).await;
        while !driver.jobs[0].worker.as_ref().unwrap().is_finished() {
            tokio::task::yield_now().await;
        }
        start.opening = None;
        drain(&mut driver, start.now).await;
        failure(response.await.unwrap(), "revoked");
    });
}

#[test]
fn worker_failure_and_lost_receiver_do_not_leak_read_capacity() {
    run(async {
        let mut driver = Driver::default();
        let mut start = Start::new();
        let token = start.attach();
        confirm(&mut start, &token);
        let (pause, started, release) = pause();
        let failed = driver
            .submit(&mut start, &message(&token, 1), Some(pause))
            .await;
        let lost = driver.submit(&mut start, &message(&token, 2), None).await;
        driver.tick(start.now).await;
        started.await.unwrap();
        drop(lost);
        drop(release);
        drain(&mut driver, start.now).await;
        failure(failed.await.unwrap(), "unavailable");
        let first = driver.submit(&mut start, &message(&token, 3), None).await;
        let second = driver.submit(&mut start, &message(&token, 4), None).await;
        drain(&mut driver, start.now).await;
        assert_eq!(first.await.unwrap().unwrap(), CONTENT);
        assert_eq!(second.await.unwrap().unwrap(), CONTENT);
    });
}
