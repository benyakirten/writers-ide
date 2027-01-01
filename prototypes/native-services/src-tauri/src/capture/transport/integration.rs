//! The actual native role state machine and Git store, without constructing a WebView.
use super::*;
use crate::local_project::Sample;
use crate::plugin_native::capture::measurement::Trial;
use std::{cell::RefCell, collections::HashMap};

mod measurement;
mod priority;

type Counts = HashMap<String, (String, usize)>;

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
    let bytes = state.settle_writer(done, Instant::now()).unwrap();
    assert!(!state.count.as_ref().unwrap().failed);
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

fn upload(state: &mut State, attempt: &str, stream: u16, bytes: &[u8]) {
    let mut frame = vec![1, if stream == 0 { 1 } else { 2 }];
    frame.extend(u128::from_str_radix(attempt, 16).unwrap().to_be_bytes());
    frame.extend(stream.to_be_bytes());
    frame.extend(0u32.to_be_bytes());
    frame.extend((bytes.len() as u32).to_be_bytes());
    frame.extend((bytes.len() as u32).to_be_bytes());
    frame.extend(bytes);
    let job = state.owner.begin(attempt, Instant::now()).unwrap();
    state.frame();
    state
        .owner
        .complete(job.run(Some(frame)), Instant::now())
        .unwrap();
}

struct RequestedPass {
    request: usize,
    pass: Value,
    mode: &'static str,
    setup: Setup,
}

struct Consumer {
    live: RefCell<Counts>,
    recorded: RefCell<Counts>,
    session: String,
    credential: String,
}

impl Consumer {
    fn attach(state: &mut State, round: usize) -> Self {
        let offered = state.session(Role::Consumer).unwrap().unwrap();
        assert_eq!(offered["round"], round);
        check_trial(state, &offered);
        if state.diagnostic.as_ref().is_some_and(Diagnostic::frontend) {
            let marker = json!({"v":1,"session":offered["session"],"progress":{
                "step":1,"phase":"bind","pass":null,"ordinal":null}});
            assert_eq!(
                state.receive_report(Role::Consumer, &marker.to_string()),
                Err(Code::Revoked)
            );
        }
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
            live: RefCell::default(),
            recorded: RefCell::default(),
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
            .control(self.message(request, operation), Instant::now())
            .unwrap();
    }

    fn dirty(&self, state: &mut State, editor: &str, modes: Value) {
        let body = envelope(editor, json!({"op":"dirty","modes":modes}));
        let runtime = state.count.as_mut().unwrap();
        let delivery = runtime
            .display(editor, &body, None, Instant::now())
            .unwrap();
        let (_, hint) = delivery.notice.unwrap();
        assert_eq!(hint["modes"], modes);
        self.counter(
            state,
            json!({"op":"scheduled","deliveryId":hint["deliveryId"]}),
        )
        .unwrap();
    }

    fn pass(
        &self,
        state: &mut State,
        editor: &str,
        position: &str,
        sequence: Option<u64>,
        pending: Option<&str>,
        expected: usize,
    ) {
        let started = self.request_pass(state, sequence.is_some());
        self.finish_pass(
            state,
            editor,
            started,
            position,
            (sequence, pending),
            expected,
        );
    }

    fn request_pass(&self, state: &mut State, live: bool) -> RequestedPass {
        let request = 1 + state.owner.claims * 102;
        let mode = if live { "live" } else { "recorded" };
        let begin = self
            .counter(
                state,
                json!({"op":"begin","freshness":mode,"requestId":request.to_string()}),
            )
            .unwrap();
        let pass = begin.reply["result"]["passId"].clone();
        let msg = self.message(request, Operation::Snapshot { live });
        let Dispatch::Setup(_, setup) = state.dispatch(msg, Instant::now()).unwrap() else {
            panic!()
        };
        RequestedPass {
            request,
            pass,
            mode,
            setup,
        }
    }

    fn claim(
        &self,
        state: &mut State,
        editor: &str,
        started: &mut RequestedPass,
        position: &str,
        draft: (Option<u64>, Option<&str>),
    ) -> Value {
        let (sequence, pending) = draft;
        let setup = &mut started.setup;
        state
            .count
            .as_mut()
            .unwrap()
            .pin(
                &mut state.owner,
                editor,
                &setup.id,
                position,
                sequence,
                Instant::now(),
            )
            .unwrap();
        if sequence.is_some() {
            if let Some(document) = pending {
                let id = &state.count.as_ref().unwrap().sample.initial;
                let plan = json!({"edits":[id]}).to_string();
                upload(state, &setup.id, 0, plan.as_bytes());
                upload(state, &setup.id, 1, document.as_bytes());
            } else {
                upload(state, &setup.id, 0, br#"{"edits":[]}"#);
            }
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
            started.request,
            Operation::Claim {
                snapshot_id: snapshot_id.clone(),
            },
        );
        assert!(!state.count.as_ref().unwrap().failed);
        data.clone()
    }

    fn finish_pass(
        &self,
        state: &mut State,
        editor: &str,
        started: RequestedPass,
        position: &str,
        draft: (Option<u64>, Option<&str>),
        expected: usize,
    ) {
        let mut started = started;
        let checkpoint = state.owner.claims;
        let data = self.claim(state, editor, &mut started, position, draft);
        let RequestedPass {
            request,
            pass,
            mode,
            setup,
        } = started;
        let snapshot_id = data["snapshotId"].as_str().unwrap().to_owned();
        let sequence = draft.0;
        let cache = if sequence.is_some() {
            &self.live
        } else {
            &self.recorded
        };
        let mut next = Counts::new();
        let mut scratch = None;
        let chapters = data["chapters"].as_array().unwrap();
        let added = matches!(checkpoint, 14 | 15 | 18 | 19);
        assert_eq!(chapters.len(), if added { 101 } else { 100 });
        for (i, chapter) in chapters.iter().enumerate() {
            let id = chapter["id"].as_str().unwrap();
            let version = chapter["contentVersion"].as_str().unwrap();
            if let Some(entry) = cache.borrow().get(id).filter(|(old, _)| old == version) {
                next.insert(id.into(), entry.clone());
                continue;
            }
            let op = Operation::Read {
                snapshot_id: snapshot_id.clone(),
                chapter_id: id.into(),
            };
            let Dispatch::Read(read, key, request_id) = state
                .dispatch(self.message(request + i + 1, op), Instant::now())
                .unwrap()
            else {
                panic!()
            };
            assert_eq!(read.snapshot.scratch_path(), scratch);
            let body = read.snapshot.read(&read.chapter);
            let path = read.snapshot.scratch_path();
            if draft.1.is_some() {
                assert!(path.is_none());
            } else {
                assert!(path.as_ref().unwrap().is_dir());
                if scratch.is_some() {
                    assert_eq!(path, scratch);
                }
                scratch = path;
            }
            let reply = state
                .finish_read(read, &key, &request_id, body, Instant::now())
                .unwrap();
            let blocks = fixture::parse(reply);
            if added {
                assert_eq!(i, 43);
                assert_eq!(blocks["result"], json!([{"kind":"paragraph","runs":[]} ]));
                next.insert(id.into(), (version.into(), 0));
                continue;
            }
            let text = blocks["result"][0]["runs"][0]["text"].as_str().unwrap();
            match (i, expected) {
                (41, 201 | 200_001) => assert_eq!(text, "Chapter 42 extra"),
                (41, 202 | 200_002) => assert_eq!(text, "Chapter 42 extra again"),
                _ => assert_eq!(text, format!("Chapter {}", i + 1)),
            }
            next.insert(id.into(), (version.into(), recount(&blocks)));
        }
        assert_eq!(next.len(), chapters.len());
        let total: usize = next.values().map(|(_, words)| words).sum();
        assert_eq!(total, expected);
        cache.replace(next);
        let complete = json!({"op":"complete","passId":pass,"total":total});
        assert_eq!(
            self.counter(state, complete.clone()).err(),
            Some(Code::InvalidInput)
        );
        let claimed = state
            .owner
            .claimed(&request.to_string(), &snapshot_id)
            .unwrap()
            .2;
        assert_eq!(claimed.scratch_path(), scratch);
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
        let runtime = state.count.as_mut().unwrap();
        assert!(
            !runtime.failed,
            "checkpoint {checkpoint}, Git reads {}",
            runtime.writer().unwrap().reads().unwrap()
        );
    }
}

fn recount(reply: &Value) -> usize {
    reply["result"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|block| block["runs"].as_array().unwrap())
        .map(|run| run["text"].as_str().unwrap().split_whitespace().count())
        .sum()
}

fn check_trial(state: &State, session: &Value) {
    let measure = state.count.as_ref().unwrap().measure.as_ref();
    if state.diagnostic.as_ref().is_some_and(Diagnostic::frontend) {
        assert_eq!(
            session["measurement"],
            json!({"v":1,"trial":"active","diagnostic":true})
        );
    } else if let Some(benchmark) = measure {
        let expected = if benchmark.manuscript() {
            json!({"v":2,"trial":benchmark.trial,"workload":"manuscript"})
        } else {
            json!({"v":1,"trial":benchmark.trial})
        };
        assert_eq!(session["measurement"], expected);
    } else {
        assert!(session.get("measurement").is_none());
    }
}

fn connected() -> (Host, Consumer, String, Value, Value) {
    connect(None, Profile::Small)
}

fn connected_trial(trial: Trial) -> (Host, Consumer, String, Value, Value) {
    connect(Some(trial), Profile::Small)
}

fn connect(trial: Option<Trial>, profile: Profile) -> (Host, Consumer, String, Value, Value) {
    let mut state = State::new().unwrap();
    state
        .start_count(trial.map(|trial| (trial, profile)))
        .unwrap();
    let host = Host(Mutex::new(state));
    for role in ROLES {
        host.reset(role, true);
    }
    let mut state = host.lock();
    let session = state.session(Role::Editor).unwrap().unwrap();
    check_trial(&state, &session);
    let editor = session["session"].as_str().unwrap().to_owned();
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
    let first_session = denied.session.clone();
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
    for route in ["plugin_request", "fixture_counter"] {
        state.observed_reply(
            Role::Consumer,
            route,
            Some(&failure(Code::PermissionDenied)),
        );
    }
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
    if profile == Profile::Diagnostic {
        let mut marker = json!({"v":1,"session":first_session,"progress":{
            "step":1,"phase":"bind","pass":null,"ordinal":null}});
        assert_eq!(
            state.receive_report(Role::Consumer, &marker.to_string()),
            Err(Code::Revoked)
        );
        marker["session"] = json!(consumer.session);
        assert_eq!(
            state.receive_report(Role::Consumer, &marker.to_string()),
            Ok(None)
        );
        assert_eq!(
            state.receive_report(Role::Consumer, &marker.to_string()),
            Err(Code::InvalidInput)
        );
        assert!(!state.peers[Role::Consumer as usize].passed);
    }
    let binding = consumer.counter(&mut state, json!({"op":"bind"})).unwrap();
    if trial == Some(Trial::Idle) {
        assert!(binding.notice.is_none());
    } else {
        let (_, hint) = binding.notice.unwrap();
        assert_eq!(hint["modes"], json!(["live", "recorded"]));
        consumer
            .counter(
                &mut state,
                json!({"op":"scheduled","deliveryId":hint["deliveryId"]}),
            )
            .unwrap();
    }
    let unbound = consumer.message(1, Operation::Snapshot { live: true });
    assert!(state.dispatch(unbound, Instant::now()).is_err());
    assert!(state.owner.idle());
    drop(state);
    (host, consumer, editor, open, first)
}

#[test]
fn generated_git_project_requires_denials_overlapping_edits_structure_history_and_cleanup() {
    let (host, consumer, editor, open, first) = connected();
    let position = open["positionId"].as_str().unwrap();
    let mut state = host.lock();
    let sample = state.count.as_ref().unwrap().sample.clone();
    let before = sample.contents().unwrap();
    consumer.pass(&mut state, &editor, position, Some(0), None, 200);
    consumer.pass(&mut state, &editor, position, None, None, 200);
    let document = first["document"]
        .as_str()
        .unwrap()
        .replace("Chapter 42", "Chapter 42 extra");
    consumer.dirty(&mut state, &editor, json!(["live"]));
    consumer.pass(&mut state, &editor, position, Some(1), Some(&document), 201);
    assert!(before == sample.contents().unwrap());

    let record = writer(
        &mut state,
        &editor,
        json!({
            "op":"record","operationId":"3","positionId":position,"baseCommit":sample.seed,
            "chapters":open["outline"]["chapters"],"retiredChapterIds":[],
            "edits":[{"id":sample.initial,"document":document}]
        }),
    );
    // Hold the settled reply at the editor boundary until capture requests the writer.
    let before = sample.contents().unwrap();
    let second = document.replace("Chapter 42 extra", "Chapter 42 extra again");
    consumer.dirty(&mut state, &editor, json!(["live"]));
    let waiting = consumer.request_pass(&mut state, true);
    assert!(matches!(
        state
            .count
            .as_mut()
            .unwrap()
            .writer()
            .unwrap()
            .baseline(&editor, position),
        Err(Code::Unavailable)
    ));
    let a = &record["revision"]["commit"];
    assert_ne!(a, &sample.seed);
    assert_eq!(record["revision"]["parent"], sample.seed);
    let after_a = record["positionId"].as_str().unwrap();
    assert_ne!(after_a, position);
    consumer.finish_pass(
        &mut state,
        &editor,
        waiting,
        after_a,
        (Some(2), Some(&second)),
        202,
    );
    consumer.dirty(&mut state, &editor, json!(["recorded"]));
    consumer.pass(&mut state, &editor, after_a, None, None, 201);
    assert!(before == sample.contents().unwrap());
    assert!(sample.publication_unchanged());

    let record_b = writer(
        &mut state,
        &editor,
        json!({
            "op":"record","operationId":"4","positionId":after_a,"baseCommit":a,
            "chapters":open["outline"]["chapters"],"retiredChapterIds":[],
            "edits":[{"id":sample.initial,"document":second}]
        }),
    );
    let b = &record_b["revision"]["commit"];
    assert_ne!(b, a);
    assert_ne!(b, &sample.seed);
    assert_eq!(&record_b["revision"]["parent"], a);
    let mut position = record_b["positionId"].as_str().unwrap().to_owned();
    assert_ne!(position, after_a);
    let before = sample.contents().unwrap();
    consumer.dirty(&mut state, &editor, json!(["recorded"]));
    consumer.pass(&mut state, &editor, &position, None, None, 202);
    assert!(before == sample.contents().unwrap());
    assert!(sample.publication_unchanged());

    for (kind, sequence, base, target, total) in [("undo", 3, b, a, 201), ("redo", 4, a, b, 202)] {
        let moved = writer(
            &mut state,
            &editor,
            json!({
                "op":"move","operationId":(sequence + 2).to_string(),"baseCommit":base,
                "positionId":position,"direction":{"kind":kind},"loaded":[sample.initial]
            }),
        );
        assert_eq!(&moved["visit"]["current"]["commit"], target);
        assert_ne!(moved["positionId"], position);
        position = moved["positionId"].as_str().unwrap().to_owned();
        let before = sample.contents().unwrap();
        consumer.dirty(&mut state, &editor, json!(["live", "recorded"]));
        consumer.pass(&mut state, &editor, &position, Some(sequence), None, total);
        consumer.pass(&mut state, &editor, &position, None, None, total);
        assert!(before == sample.contents().unwrap());
    }
    assert_eq!(state.owner.claims, 10);
    structural_actions(&mut state, &consumer, &editor, &open, position, b.clone());
    assert_eq!(state.owner.claims, 20);
    assert!(sample.publication_unchanged());
    drop(sample);
    for peer in &mut state.peers {
        peer.passed = true;
    }
    assert!(!state.passed());
    writer(
        &mut state,
        &editor,
        json!({"op":"close","operationId":"12"}),
    );
    assert!(state.reader.is_none());
    assert_eq!(state.session(Role::Probe), Err(Code::Revoked));
    assert!(state.verify(Role::Consumer, &consumer.session).is_ok());
    assert!(state.passed());
    state.completed = true;
    drop(state);
    assert!(counting::finish(&host, 0));
}

fn structural_actions(
    state: &mut State,
    consumer: &Consumer,
    editor: &str,
    open: &Value,
    mut position: String,
    mut base: Value,
) {
    let sample = state.count.as_ref().unwrap().sample.clone();
    let added = super::super::token().unwrap();
    let mut chapters = open["outline"]["chapters"].as_array().unwrap().clone();
    let mut commits = Vec::new();
    let caret = json!({
        "before":{"chapter":sample.initial,"block":0,"offset":22,"affinity":"after"},
        "after":{"chapter":added,"block":0,"offset":0,"affinity":"after"}
    });
    for sequence in 5..=9 {
        let mut fields = json!({"operationId":(sequence + 2).to_string(),"positionId":position,"baseCommit":base});
        let reply = if sequence <= 7 {
            fields["op"] = json!("record");
            fields["edits"] = json!([]);
            fields["retiredChapterIds"] = json!([]);
            match sequence {
                5 => chapters[41]["title"] = json!("Revised chapter"),
                6 => chapters.swap(41, 42),
                7 => {
                    chapters.insert(43, json!({"id":added,"title":"Chapter 101"}));
                    let blank = json!({"type":"doc","content":[{"type":"paragraph"}]}).to_string();
                    fields["edits"] = json!([{"id":added,"document":blank}]);
                    fields["caret"] = caret.clone();
                }
                _ => unreachable!(),
            }
            fields["chapters"] = json!(chapters);
            let reply = writer(state, editor, fields);
            assert_eq!(reply["revision"]["parent"], base);
            base = reply["revision"]["commit"].clone();
            commits.push(base.clone());
            reply
        } else {
            let undo = sequence == 8;
            fields["op"] = json!("move");
            fields["direction"] = json!({"kind":if undo {"undo"} else {"redo"}});
            fields["loaded"] = if undo {
                json!([sample.initial, added])
            } else {
                json!([sample.initial])
            };
            let reply = writer(state, editor, fields);
            let visit = &reply["visit"];
            base = commits[if undo { 1 } else { 2 }].clone();
            assert_eq!(visit["current"]["commit"], base);
            assert_eq!(visit["changed"], json!([added]));
            assert_eq!(visit["bodies"], json!({}));
            assert_eq!(visit["caret"], caret);
            let mut expected = chapters.clone();
            if undo {
                expected.remove(43);
            }
            assert_eq!(visit["current"]["chapters"], json!(expected));
            reply
        };
        assert_ne!(reply["positionId"], position);
        position = reply["positionId"].as_str().unwrap().into();
        let before = sample.contents().unwrap();
        consumer.dirty(state, editor, json!(["live", "recorded"]));
        consumer.pass(state, editor, &position, Some(sequence), None, 202);
        consumer.pass(state, editor, &position, None, None, 202);
        assert!(before == sample.contents().unwrap());
        assert!(sample.publication_unchanged());
    }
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
