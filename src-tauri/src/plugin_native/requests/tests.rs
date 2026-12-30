use super::*;
use crate::plugin_native::{
    activation::Window,
    fixture::{component, link, read, Start},
};
use crate::plugin_registry::{NativePermission::*, PermissionMode::Secure};

struct Client {
    run: Start,
    token: String,
}

fn query() -> Service {
    Service::QueryIndex {
        directory: ".".into(),
        after: None,
    }
}

fn subscribe() -> Service {
    Service::SubscribeIndex
}

impl Client {
    fn new(window: &Window, now: Instant) -> Self {
        let selected = component(&[ProjectFilesRead, ProjectFilesList, ExternalOpen]);
        let mut run = Start::in_document(&selected, Secure, window.document(), now);
        let token = run.attach_groups(true, true);
        Self { run, token }
    }

    fn confirm(&mut self) {
        self.run.send(self.run.confirm(&self.token)).unwrap();
    }

    fn admit(
        &mut self,
        requests: &mut Requests,
        id: usize,
        operation: Service,
    ) -> Result<Work, Code> {
        let request = Request::Service {
            credential: self.token.clone(),
            request_id: id.to_string(),
            operation,
        };
        requests.admit(
            &mut self.run.activation,
            &self.run.document,
            self.run.opening.as_ref(),
            request,
            self.run.now,
        )
    }

    fn control(
        &mut self,
        requests: &mut Requests,
        id: usize,
        operation: Control,
    ) -> Result<(), Code> {
        let request = Request::Control {
            credential: self.token.clone(),
            request_id: id.to_string(),
            operation,
        };
        requests.control(
            &mut self.run.activation,
            &self.run.document,
            request,
            self.run.now,
        )
    }
}

#[test]
fn all_scopes_apply_during_setup_and_controls_need_no_free_slot() {
    // Each document is distinct, including those sharing a window. Every client
    // starts at the same request ID. Keep all three scopes saturated at once.
    for (service, per_activation, per_window, per_process) in [
        (query as fn() -> Service, 8, 32, 64),
        (subscribe, 4, 16, 32),
        (link, 2, 8, 16),
        (read, 2, 2, 4),
    ] {
        let mut requests = Requests::default();
        let now = Instant::now();
        let mut clients = Vec::new();
        for _ in 0..per_process / per_window {
            let window = Window::default();
            for _ in 0..per_window / per_activation {
                let mut client = Client::new(&window, now);
                for id in 1..=per_activation {
                    client.admit(&mut requests, id, service()).unwrap();
                }
                assert_eq!(
                    client
                        .admit(&mut requests, per_activation + 1, service())
                        .err(),
                    Some(Code::LimitExceeded)
                );
                clients.push(client);
            }
            let mut extra = Client::new(&window, now);
            assert_eq!(
                extra.admit(&mut requests, 1, service()).err(),
                Some(Code::LimitExceeded)
            );
        }
        let mut extra = Client::new(&Window::default(), now);
        assert_eq!(
            extra.admit(&mut requests, 1, service()).err(),
            Some(Code::LimitExceeded)
        );
        assert_eq!(requests.live.len(), per_process);
        clients[0]
            .control(&mut requests, 1, Control::Cancel)
            .unwrap();
        extra.admit(&mut requests, 2, service()).unwrap();
        assert_eq!(requests.live.len(), per_process);
    }
}

#[test]
fn only_validated_controls_can_stop_the_corresponding_request() {
    let now = Instant::now();
    let mut requests = Requests::default();
    let window = Window::default();
    let mut a = Client::new(&window, now);
    let mut b = Client::new(&window, now);
    a.control(&mut requests, 9, Control::Cancel).unwrap();
    let first = a.admit(&mut requests, 9, query()).unwrap();
    let second = b.admit(&mut requests, 9, query()).unwrap();
    assert_eq!(
        a.admit(&mut requests, 9, read()).err(),
        Some(Code::InvalidInput)
    );
    let foreign = Request::Control {
        credential: a.token.clone(),
        request_id: "9".into(),
        operation: Control::Cancel,
    };
    assert_eq!(
        requests.control(&mut a.run.activation, &b.run.document, foreign, now),
        Err(Code::Revoked)
    );
    let invalid = Request::Control {
        credential: b.token.clone(),
        request_id: "404".into(),
        operation: Control::Cancel,
    };
    assert_eq!(
        requests.control(&mut a.run.activation, &a.run.document, invalid, now),
        Err(Code::Revoked)
    );
    a.control(&mut requests, 9, Control::Dispose).unwrap();
    assert_eq!(first.check(), Ok(()));
    for _ in 0..2 {
        a.control(&mut requests, 9, Control::Cancel).unwrap();
    }
    assert_eq!(first.check(), Err(Code::Cancelled));
    assert_eq!(second.check(), Ok(()));
    assert_eq!(requests.live.len(), 1);
    drop(requests);
    assert_eq!(second.check(), Err(Code::Revoked));
}

#[test]
fn waiting_time_counts_and_confirmation_cannot_restart_deadlines() {
    let now = Instant::now();
    let mut client = Client::new(&Window::default(), now);
    let mut requests = Requests::default();
    let short = client.admit(&mut requests, 1, query()).unwrap();
    let long = client.admit(&mut requests, 2, read()).unwrap();
    assert!(requests.start(&short, now).unwrap().is_none());
    client.run.now += Duration::from_secs(10);
    client.confirm();
    client.confirm();
    assert_eq!(
        requests.start(&short, client.run.now).err(),
        Some(Code::DeadlineExceeded)
    );
    assert!(requests.start(&long, client.run.now).unwrap().is_some());
    assert_eq!(
        requests.start(&long, client.run.now).err(),
        Some(Code::InvalidInput)
    );
    assert_eq!(
        requests.checkpoint(&long, now + Duration::from_secs(29)),
        Ok(())
    );
    assert_eq!(
        requests.finish(&long, now + Duration::from_secs(30)),
        Err(Code::DeadlineExceeded)
    );
    assert!(requests.live.is_empty());
}

#[test]
fn abandoned_setup_cannot_release_waiting_work_on_recovery() {
    let now = Instant::now();
    let mut client = Client::new(&Window::default(), now);
    let mut requests = Requests::default();
    let stale = client.admit(&mut requests, 1, read()).unwrap();
    client.run.abandon().unwrap();
    let run = &mut client.run;
    let offer = run.activation.recover(&run.document, now).unwrap();
    run.offer = crate::plugin_native::fixture::parse(offer);
    client.token = run.attach_groups(true, true);
    client.confirm();
    let current = client.admit(&mut requests, 1, read()).unwrap();
    assert_eq!(requests.start(&stale, now).err(), Some(Code::Revoked));
    assert!(requests.start(&current, now).unwrap().is_some());
    requests.checkpoint(&current, now).unwrap();
    requests.finish(&current, now).unwrap();
    assert!(requests.live.is_empty());
    client.control(&mut requests, 1, Control::Cancel).unwrap();
    assert_eq!(current.check(), Ok(()));
}

#[test]
fn cancellation_and_timeout_keep_running_read_bytes_until_cleanup() {
    let now = Instant::now();
    let window = Window::default();
    let mut client = Client::new(&window, now);
    client.confirm();
    let mut requests = Requests::default();
    let cancelled = client.admit(&mut requests, 1, read()).unwrap();
    let expired = client.admit(&mut requests, 2, read()).unwrap();
    for work in [&cancelled, &expired] {
        assert!(requests.start(work, now).unwrap().is_some());
    }
    client.control(&mut requests, 1, Control::Cancel).unwrap();
    client.run.now += Duration::from_secs(30);
    requests.poll(client.run.now);
    assert_eq!(cancelled.check(), Err(Code::Cancelled));
    assert_eq!(expired.check(), Err(Code::DeadlineExceeded));
    let mut other = Client::new(&window, client.run.now);
    assert_eq!(
        other.admit(&mut requests, 1, read()).err(),
        Some(Code::LimitExceeded)
    );
    assert_eq!(
        requests.finish(&cancelled, client.run.now),
        Err(Code::Cancelled)
    );
    other.admit(&mut requests, 2, read()).unwrap();
    assert_eq!(
        requests.finish(&cancelled, client.run.now),
        Err(Code::InvalidInput)
    );
    assert_eq!(
        other.admit(&mut requests, 3, read()).err(),
        Some(Code::LimitExceeded)
    );
    assert_eq!(
        requests.finish(&expired, client.run.now),
        Err(Code::DeadlineExceeded)
    );
    other.admit(&mut requests, 4, read()).unwrap();
}

#[test]
fn subscriptions_keep_their_id_and_capacity_but_not_the_setup_deadline() {
    let now = Instant::now();
    let mut client = Client::new(&Window::default(), now);
    client.confirm();
    let mut requests = Requests::default();
    let mut subscriptions = Vec::new();
    for id in 1..=4 {
        let work = client.admit(&mut requests, id, subscribe()).unwrap();
        requests.start(&work, now).unwrap().unwrap();
        requests.established(&work, now).unwrap();
        subscriptions.push(work);
    }
    client.run.now += Duration::from_secs(60);
    let later = client.run.now;
    requests.checkpoint(&subscriptions[0], later).unwrap();
    assert_eq!(
        client.admit(&mut requests, 1, query()).err(),
        Some(Code::InvalidInput)
    );
    assert_eq!(
        client.admit(&mut requests, 5, subscribe()).err(),
        Some(Code::LimitExceeded)
    );
    for id in 6..=13 {
        client.admit(&mut requests, id, query()).unwrap();
    }
    for _ in 0..2 {
        client.control(&mut requests, 1, Control::Dispose).unwrap();
    }
    client.control(&mut requests, 6, Control::Cancel).unwrap();
    assert_eq!(
        client.admit(&mut requests, 14, subscribe()).err(),
        Some(Code::LimitExceeded)
    );
    assert_eq!(
        requests.checkpoint(&subscriptions[0], later),
        Err(Code::Cancelled)
    );
    assert_eq!(
        requests.finish(&subscriptions[0], later),
        Err(Code::Cancelled)
    );
    client.admit(&mut requests, 15, subscribe()).unwrap();
}

#[test]
fn late_subscription_setup_cannot_publish_after_timeout_or_cancellation() {
    let now = Instant::now();
    let mut client = Client::new(&Window::default(), now);
    client.confirm();
    let mut requests = Requests::default();
    let cancelled = client.admit(&mut requests, 1, subscribe()).unwrap();
    let expired = client.admit(&mut requests, 2, subscribe()).unwrap();
    requests.start(&cancelled, now).unwrap().unwrap();
    requests.start(&expired, now).unwrap().unwrap();
    client.control(&mut requests, 1, Control::Cancel).unwrap();
    let later = now + Duration::from_secs(10);
    for (work, reason) in [
        (cancelled, Code::Cancelled),
        (expired, Code::DeadlineExceeded),
    ] {
        assert_eq!(requests.established(&work, later), Err(reason));
        assert_eq!(requests.finish(&work, later), Err(reason));
    }
    assert!(requests.live.is_empty());
}

#[test]
fn revocation_stops_waiting_running_and_subscribed_work_without_frontend_cleanup() {
    let now = Instant::now();
    for revoke in [
        (|client: &mut Client| client.run.activation.revoke()) as fn(&mut Client),
        |client| client.run.opening = None,
        |client| client.run.document = Document::default(),
        |client| {
            client
                .run
                .authorization
                .revalidate(Secure, &[])
                .unwrap_err();
        },
    ] {
        let mut client = Client::new(&Window::default(), now);
        client.confirm();
        let mut requests = Requests::default();
        let pending = client.admit(&mut requests, 1, query()).unwrap();
        let running = client.admit(&mut requests, 2, link()).unwrap();
        let subscribed = client.admit(&mut requests, 3, subscribe()).unwrap();
        requests.start(&running, now).unwrap().unwrap();
        requests.start(&subscribed, now).unwrap().unwrap();
        requests.established(&subscribed, now).unwrap();
        revoke(&mut client);
        requests.poll(now);
        assert_eq!(requests.live.len(), 2);
        assert_eq!(requests.start(&pending, now).err(), Some(Code::Revoked));
        for work in [running, subscribed] {
            assert_eq!(requests.checkpoint(&work, now), Err(Code::Revoked));
            assert_eq!(requests.finish(&work, now), Err(Code::Revoked));
        }
        assert!(requests.live.is_empty());
    }
}
