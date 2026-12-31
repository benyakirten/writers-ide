//! The actual native role state machine and Git store, without constructing a WebView.
use super::*;
use crate::local_project::Sample;

fn envelope(session: &str, mut fields: Value) -> InvokeBody {
    fields["v"] = json!(1);
    fields["session"] = json!(session);
    let mut body = json!({"raw":fields.to_string()});
    if fields["op"] == "bind" {
        body["channel"] = json!("__CHANNEL__:1");
    }
    InvokeBody::Json(body)
}

fn channel() -> Channel<Value> {
    Channel::new(|_| Ok(()))
}

fn writer(state: &mut State, session: &str, fields: Value) -> Value {
    let runtime = state.count.as_mut().unwrap();
    let ticket = runtime
        .admit(&envelope(session, fields), Instant::now())
        .unwrap();
    let close = ticket.is_close();
    let sample = runtime.sample.clone();
    let work = runtime.writer().unwrap().worker(sample, ticket);
    if close {
        drop(state.retire());
    }
    let done = std::thread::spawn(work).join().unwrap();
    let runtime = state.count.as_mut().unwrap();
    let bytes = runtime
        .writer()
        .unwrap()
        .settle(done, Instant::now())
        .unwrap();
    runtime.closed = close;
    fixture::parse(bytes)["result"].clone()
}

fn display(state: &mut State, session: &str, fields: Value) {
    let bind = (fields["op"] == "bind").then(channel);
    state
        .count
        .as_mut()
        .unwrap()
        .display(
            session,
            &envelope(session, fields),
            bind.as_ref(),
            Instant::now(),
        )
        .unwrap();
}

struct Consumer {
    session: String,
    credential: String,
}

impl Consumer {
    fn attach(state: &mut State, round: usize) -> Self {
        let offered = state.session(Role::Consumer).unwrap().unwrap();
        assert_eq!(offered["round"], round);
        let offer = &offered["offer"];
        let attempt_id = offer["attemptId"].as_str().unwrap().to_owned();
        let attach = Request::Attach {
            attempt_id: attempt_id.clone(),
            ticket: offer["ticket"].as_str().unwrap().into(),
        };
        let reply = state.activate(attach, Instant::now()).unwrap();
        let credential = fixture::parse(reply)["result"]["credential"]
            .as_str()
            .unwrap()
            .to_owned();
        state
            .activate(
                Request::Confirm {
                    attempt_id,
                    credential: credential.clone(),
                },
                Instant::now(),
            )
            .unwrap();
        Self {
            session: offered["session"].as_str().unwrap().into(),
            credential,
        }
    }

    fn counter(&self, state: &mut State, mut fields: Value) -> Result<count::Delivery> {
        fields["credential"] = json!(self.credential);
        let bind = (fields["op"] == "bind").then(channel);
        state.count.as_mut().unwrap().counter(
            state.reader.as_mut().unwrap(),
            &self.session,
            &envelope(&self.session, fields),
            bind.as_ref(),
            Instant::now(),
        )
    }

    fn message(&self, request: usize, operation: Operation) -> wire::Consumer {
        wire::Consumer {
            credential: self.credential.clone(),
            request_id: request.to_string(),
            operation,
        }
    }

    fn control(&self, state: &mut State, request: usize, operation: Operation) {
        state
            .count
            .as_mut()
            .unwrap()
            .control(
                &mut state.owner,
                state.reader.as_mut().unwrap(),
                self.message(request, operation),
                Instant::now(),
            )
            .unwrap();
    }

    fn pass(&self, state: &mut State, editor: &str, position: &str, live: bool) {
        let request = if live { 1 } else { 102 };
        let mode = if live { "live" } else { "recorded" };
        let begin = self
            .counter(
                state,
                json!({"op":"begin","freshness":mode,"requestId":request.to_string()}),
            )
            .unwrap();
        let pass = &begin.reply["result"]["passId"];
        let msg = self.message(request, Operation::Snapshot { live });
        let Dispatch::Setup(_, mut setup) = state.dispatch(msg, Instant::now()).unwrap() else {
            panic!()
        };
        state
            .count
            .as_mut()
            .unwrap()
            .pin(
                &mut state.owner,
                editor,
                &setup.id,
                position,
                live.then_some(0),
                Instant::now(),
            )
            .unwrap();
        if live {
            let plan = br#"{"edits":[]}"#;
            let mut frame = vec![1, 1];
            frame.extend(u128::from_str_radix(&setup.id, 16).unwrap().to_be_bytes());
            frame.extend([0; 6]);
            frame.extend((plan.len() as u32).to_be_bytes());
            frame.extend((plan.len() as u32).to_be_bytes());
            frame.extend(plan);
            let job = state.owner.begin(&setup.id, Instant::now()).unwrap();
            state
                .owner
                .complete(job.run(Some(frame)), Instant::now())
                .unwrap();
        }
        let job = state.owner.begin(&setup.id, Instant::now()).unwrap();
        state.owner.complete(job.run(None), Instant::now()).unwrap();
        assert_eq!(setup.ready.try_recv(), Ok(Ok(())));
        let description =
            fixture::parse(state.owner.description(&setup.id, Instant::now()).unwrap());
        let data = &description["result"];
        let snapshot_id = data["snapshotId"].as_str().unwrap().to_owned();
        self.control(
            state,
            request,
            Operation::Claim {
                snapshot_id: snapshot_id.clone(),
            },
        );
        let mut total = 0;
        for (i, chapter) in data["chapters"].as_array().unwrap().iter().enumerate() {
            let op = Operation::Read {
                snapshot_id: snapshot_id.clone(),
                chapter_id: chapter["id"].as_str().unwrap().into(),
            };
            let Dispatch::Read(read, key, id) = state
                .dispatch(self.message(request + i + 1, op), Instant::now())
                .unwrap()
            else {
                panic!()
            };
            let body = read.snapshot.read(&read.chapter);
            let reply = state
                .finish_read(read, &key, &id, body, Instant::now())
                .unwrap();
            let blocks = fixture::parse(reply);
            let text = blocks["result"][0]["runs"][0]["text"].as_str().unwrap();
            assert_eq!(text, format!("Chapter {}", i + 1));
            total += text.split_whitespace().count();
        }
        assert_eq!(total, 200);
        let complete = json!({"op":"complete","passId":pass,"total":total});
        assert_eq!(
            self.counter(state, complete.clone()).err(),
            Some(Code::InvalidInput)
        );
        self.control(state, request, Operation::Dispose { snapshot_id });
        assert!(state.owner.idle());
        let delivery = self.counter(state, complete).unwrap();
        let (_, notice) = delivery.notice.unwrap();
        assert_eq!(notice["attemptId"], setup.id);
        assert_eq!(notice["freshness"], mode);
        let mut receipt = delivery.receipt.unwrap();
        assert_eq!(
            receipt.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        );
        display(
            state,
            editor,
            json!({"op":"received","passId":pass,"deliveryId":notice["deliveryId"],"outcome":"shown"}),
        );
        assert_eq!(receipt.try_recv(), Ok(Ok(())));
    }
}

#[test]
fn generated_git_project_requires_both_denials_two_complete_counts_and_cleanup() {
    let mut state = State::new().unwrap();
    state.count = Some(count::Runtime::new(Sample::create().unwrap()));
    let host = Host(Mutex::new(state));
    for role in ROLES {
        host.reset(role, true);
    }
    let mut state = host.lock();
    let editor = state.session(Role::Editor).unwrap().unwrap()["session"]
        .as_str()
        .unwrap()
        .to_owned();
    let open = writer(&mut state, &editor, json!({"op":"open","operationId":"1"}));
    let position = open["positionId"].as_str().unwrap();
    let first = writer(
        &mut state,
        &editor,
        json!({"op":"chapter","operationId":"2","positionId":position,"chapterId":open["initialChapterId"]}),
    );
    assert!(first["document"].as_str().unwrap().contains("Chapter 42"));
    state.editor = Some(channel());
    assert_eq!(state.session(Role::Consumer), Ok(None));
    display(&mut state, &editor, json!({"op":"bind"}));
    let denied = Consumer::attach(&mut state, 1);
    let msg = denied.message(1, Operation::Snapshot { live: true });
    assert_eq!(
        state.dispatch(msg, Instant::now()).err(),
        Some(Code::PermissionDenied)
    );
    assert_eq!(
        denied.counter(&mut state, json!({"op":"bind"})).err(),
        Some(Code::PermissionDenied)
    );
    assert!(state.owner.idle());
    state
        .activate(
            Request::End {
                credential: denied.credential,
            },
            Instant::now(),
        )
        .unwrap();
    drop(state);
    host.reset(Role::Consumer, false);
    host.reset(Role::Consumer, true);
    let mut state = host.lock();
    let consumer = Consumer::attach(&mut state, 2);
    let (_, hint) = consumer
        .counter(&mut state, json!({"op":"bind"}))
        .unwrap()
        .notice
        .unwrap();
    assert_eq!(hint["modes"], json!(["live", "recorded"]));
    consumer
        .counter(
            &mut state,
            json!({"op":"scheduled","deliveryId":hint["deliveryId"]}),
        )
        .unwrap();
    let unbound = consumer.message(1, Operation::Snapshot { live: true });
    assert!(state.dispatch(unbound, Instant::now()).is_err());
    assert!(state.owner.idle());
    let before = state.count.as_ref().unwrap().sample.contents().unwrap();
    consumer.pass(&mut state, &editor, position, true);
    consumer.pass(&mut state, &editor, position, false);
    assert!(before == state.count.as_ref().unwrap().sample.contents().unwrap());
    for peer in &mut state.peers {
        peer.passed = true;
    }
    assert!(!state.passed());
    writer(&mut state, &editor, json!({"op":"close","operationId":"3"}));
    assert!(state.reader.is_none());
    assert_eq!(state.session(Role::Probe), Err(Code::Revoked));
    assert!(state.verify(Role::Consumer, &consumer.session).is_ok());
    assert!(state.passed());
    state.completed = true;
    drop(state);
    assert!(counting::finish(&host, 0));
}

#[test]
fn early_binding_waits_for_chapter_and_unexpected_navigation_revokes_channels() {
    let mut state = State::new().unwrap();
    state.count = Some(count::Runtime::new(Sample::create().unwrap()));
    let host = Host(Mutex::new(state));
    for role in ROLES {
        host.reset(role, true);
    }
    let mut state = host.lock();
    let editor = state.session(Role::Editor).unwrap().unwrap();
    let editor = editor["session"].as_str().unwrap();
    state.session(Role::Probe).unwrap().unwrap();
    state.editor = Some(channel());
    display(&mut state, editor, json!({"op":"bind"}));
    let open = writer(&mut state, editor, json!({"op":"open","operationId":"1"}));
    assert_eq!(state.session(Role::Consumer), Ok(None));
    writer(
        &mut state,
        editor,
        json!({"op":"chapter","operationId":"2","positionId":open["positionId"],"chapterId":open["initialChapterId"]}),
    );
    Consumer::attach(&mut state, 1);
    drop(state);
    host.reset(Role::Probe, false);
    let mut state = host.lock();
    assert!(state.reader.is_none() && state.editor.is_none());
    let runtime = state.count.take().unwrap();
    assert!(runtime.failed);
    drop(state);
    drop(runtime.writer);
    assert!(Arc::try_unwrap(runtime.sample).is_ok_and(|sample| sample.cleanup().is_ok()));
}
