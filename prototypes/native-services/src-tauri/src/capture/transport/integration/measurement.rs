//! Controlled measurement scripts against the temporary Git project, without WebViews.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scenario {
    Idle,
    Active,
    Cancel,
    LateCancel,
    FailureAfterCancel,
    Extra,
    Early,
    ShowStale,
}

fn diagnostic(state: &State) -> Value {
    state
        .count
        .as_ref()
        .unwrap()
        .diagnostic(state.paused.is_some())
}

#[test]
fn diagnostic_preserves_the_unpinned_pass_before_expiry_erases_it() {
    let (host, consumer, _, _, _) = connect(Some(Trial::Active), Profile::Diagnostic);
    let mut state = host.lock();
    let mut pass = consumer.request_pass(&mut state, true);
    let before = diagnostic(&state);
    let expired = Instant::now() + Duration::from_secs(11);
    state.notice_sent("capture");
    state.poll_trial(expired, expired + Duration::from_secs(1));
    state.poll_trial(
        expired + Duration::from_secs(2),
        expired + Duration::from_secs(1),
    );
    assert_eq!(diagnostic(&state)["phase"], "idle");
    assert_eq!(
        before,
        json!({"phase":"offered","pass":1,"mode":"live",
        "ordinal":null,"writer":"idle","hintPending":false})
    );
    assert_eq!(pass.setup.ready.try_recv(), Ok(Err(Code::DeadlineExceeded)));
    assert!(!state.passed());
    // Expiring the setup does not answer the editor notice. Retirement does.
    assert!(!state.owner.idle());
    let trace = state.diagnostic.as_ref().unwrap();
    let line = trace.line(false, false, None).unwrap();
    let value: Value =
        serde_json::from_str(line.strip_prefix("WIDE_DIAGNOSTIC_V1 ").unwrap()).unwrap();
    assert_eq!(value["failure"], "operationDeadline");
    assert_eq!(value["native"]["phase"], "offered");
    assert_eq!(value["native"]["lastStep"], "fixture_counter");
    assert_eq!(value["native"]["lastNotice"], "capture");
    assert_eq!(value["roles"]["consumer"]["phase"], "bind");
    assert!(value["roles"]["editor"].is_null());
    assert!(value["cleaned"].is_null());
    for private in [&consumer.session, &consumer.credential, &pass.setup.id] {
        assert!(!line.contains(private));
    }
    drop(state);
    assert!(!counting::finish(&host, 1));
    assert!(host.lock().owner.idle());
}

#[test]
fn diagnostic_rejected_terminal_report_precedes_later_deadline_and_retirement() {
    let (host, consumer, editor, _, _) = connect(Some(Trial::Active), Profile::Diagnostic);
    let mut state = host.lock();
    let marker = json!({"v":1,"session":editor,"progress":{
        "step":1,"phase":"start","pass":null,"ordinal":null}});
    assert_eq!(
        state.receive_report(Role::Editor, &marker.to_string()),
        Ok(None)
    );
    let early = report(
        &consumer.session,
        json!({"passes":[],"abortUs":null,"rejectUs":null}),
    );
    assert_eq!(
        state.receive_report(Role::Consumer, &early),
        Err(Code::InvalidInput)
    );
    let now = Instant::now();
    assert_eq!(state.poll_trial(now, now), (false, true));
    drop(state);
    host.reset(Role::Consumer, false);
    let state = host.lock();
    let trace = state.diagnostic.as_ref().unwrap();
    let line = trace.line(false, true, Some(false)).unwrap();
    let value: Value =
        serde_json::from_str(line.strip_prefix("WIDE_DIAGNOSTIC_V1 ").unwrap()).unwrap();
    assert_eq!(value["failure"], "rejectedReport");
    assert_eq!(value["roles"]["editor"]["phase"], "start");
    assert_eq!(value["cleaned"], false);
    assert_eq!(value["native"]["reported"]["consumer"], false);
    drop(state);
    assert!(!counting::finish(&host, 1));
}

#[test]
fn diagnostic_distinguishes_role_failure_from_an_unanswered_scenario() {
    for expected in ["roleFailure", "scenarioDeadline", "retirement", "transport"] {
        let mut state = State::new().unwrap();
        state
            .start_count(Some((Trial::Active, Profile::Diagnostic)))
            .unwrap();
        let host = Host(Mutex::new(state));
        host.reset(Role::Probe, true);
        let probe = host.lock().session(Role::Probe).unwrap().unwrap();
        match expected {
            "roleFailure" => {
                let raw =
                    json!({"v":1,"session":probe["session"],"passed":false,"reason":"timeout"});
                assert_eq!(
                    host.lock().receive_report(Role::Probe, &raw.to_string()),
                    Ok(Some(false))
                );
            }
            "scenarioDeadline" => {
                let now = Instant::now();
                assert_eq!(host.lock().poll_trial(now, now), (false, true));
            }
            "retirement" => host.reset(Role::Probe, false),
            "transport" => host.lock().observed_reply(
                Role::Editor,
                "fixture_display",
                Some(&failure(Code::Unavailable)),
            ),
            _ => unreachable!(),
        }
        let mut state = host.lock();
        state.freeze(Some(Failure::Retirement));
        let line = state
            .diagnostic
            .as_ref()
            .unwrap()
            .line(false, true, Some(true))
            .unwrap();
        let value: Value =
            serde_json::from_str(line.strip_prefix("WIDE_DIAGNOSTIC_V1 ").unwrap()).unwrap();
        assert_eq!(value["failure"], expected);
        assert_eq!(
            value["roles"],
            json!({"editor":null,"consumer":null,"probe":null})
        );
        assert!(!state.passed());
        drop(state);
        assert!(!counting::finish(&host, 1));
    }
}

#[test]
fn timing_session_rejects_diagnostic_progress() {
    let (host, _, editor, _, _) = connected_trial(Trial::Active);
    let marker = json!({"v":1,"session":editor,"progress":{
        "step":1,"phase":"start","pass":null,"ordinal":null}});
    assert_eq!(
        host.lock()
            .receive_report(Role::Editor, &marker.to_string()),
        Err(Code::InvalidInput)
    );
    let mut state = host.lock();
    state.freeze(Some(Failure::ScenarioDeadline));
    let evidence = timing_failure(&state);
    assert_eq!(evidence["failure"], "rejectedReport");
    assert_eq!(evidence["native"]["reported"]["editor"], false);
    drop(state);
    assert!(!counting::finish(&host, 1));
}

fn manuscript(state: &State) -> bool {
    state
        .count
        .as_ref()
        .unwrap()
        .measure
        .as_ref()
        .unwrap()
        .manuscript()
}

fn initial_words(state: &State) -> usize {
    if manuscript(state) {
        200_000
    } else {
        200
    }
}

fn evidence_json(state: &State, line: &str, kind: &str, limit: usize) -> Value {
    let version = if manuscript(state) { 2 } else { 1 };
    let prefix = format!("{kind}_V{version} ");
    let json = line.strip_prefix(&prefix).unwrap();
    assert!(json.len() <= limit);
    let value: Value = serde_json::from_str(json).unwrap();
    assert_eq!(value["v"], version);
    if version == 2 {
        assert_eq!(value["workload"], "manuscript");
    } else {
        assert!(value.get("workload").is_none());
    }
    value
}

fn timing_failure(state: &State) -> Value {
    let trace = state.diagnostic.as_ref().unwrap();
    assert!(!trace.frontend());
    assert!(trace.consumer.is_none());
    let line = trace.output(false, false, None).unwrap().unwrap();
    let value = evidence_json(state, &line, "WIDE_MEASURE_FAILURE", 4096);
    assert!(value.get("roles").is_none());
    assert!(value["native"]["lastNotice"].is_null());
    assert!(value["cleaned"].is_null());
    value
}

#[test]
fn timing_expiry_preserves_the_offer_without_progress_or_notice_tracking() {
    let (host, consumer, _, _, _) = connected_trial(Trial::Active);
    let mut state = host.lock();
    let pass = consumer.request_pass(&mut state, true);
    assert!(!state.record_notice(Role::Editor, "editor_capture", &pass.setup.notice));
    state.notice_sent("capture");
    let expired = Instant::now() + Duration::from_secs(11);
    state.poll_trial(expired, expired);
    let evidence = timing_failure(&state);
    assert_eq!(evidence["failure"], "operationDeadline");
    assert_eq!(evidence["native"]["phase"], "offered");
    assert_eq!(evidence["native"]["pass"], 1);
    drop(state);
    assert!(!counting::finish(&host, 1));
}

#[test]
fn idle_timing_preserves_scenario_deadline_through_retirement() {
    let (host, _, _, _, _) = connected_trial(Trial::Idle);
    let now = Instant::now();
    host.lock().poll_trial(now, now);
    host.reset(Role::Probe, false);
    let evidence = timing_failure(&host.lock());
    assert_eq!(evidence["trial"], "idle");
    assert_eq!(evidence["failure"], "scenarioDeadline");
    assert!(!counting::finish(&host, 1));
}

fn signal(state: &mut State, expected: Value) {
    let (_, notice) = state.take_signal().unwrap();
    assert_eq!(notice, expected);
    assert!(state.take_signal().is_none());
}

fn git_reads(state: &mut State) -> usize {
    let runtime = state.count.as_mut().unwrap();
    assert!(!runtime.failed);
    runtime.writer().unwrap().reads().unwrap()
}

fn report(session: &str, metrics: Value) -> String {
    json!({"v":1,"session":session,"passed":true,"metrics":metrics}).to_string()
}

fn consumer_report(state: &mut State, consumer: &Consumer, rows: &[(&str, usize)], cancel: bool) {
    assert!(state.owner.idle());
    assert!(state.paused.is_none());
    assert_eq!(state.owner.claims, rows.len());
    let passes: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, (mode, reads))| {
            let interrupted = cancel && i == 1;
            json!({"pass":i+1,"mode":mode,"reads":reads,"disposeUs":10,
                "receiptUs":(!interrupted).then_some(12)})
        })
        .collect();
    let metrics =
        json!({"passes":passes,"abortUs":cancel.then_some(1),"rejectUs":cancel.then_some(2)});
    assert!(state.take_signal().is_none());
    state
        .submit(Role::Consumer, &report(&consumer.session, metrics))
        .unwrap();
    signal(state, json!({"v":1,"measure":"drained"}));
    assert!(!state.passed());
}

fn editor_metrics(scenario: Scenario, passes: usize, large: bool) -> Value {
    let gesture = |caret: usize| {
        let mut value = json!({"acceptUs":1,"secondFrameUs":4,"sendUs":2,"applyUs":3,
            "focused":true,"visible":true,"caret":caret});
        if large {
            value["firstFrameUs"] = json!(2);
            value["frameGapUs"] = json!(2);
        }
        value
    };
    let mut gestures = vec![gesture(16)];
    if !matches!(
        scenario,
        Scenario::Cancel | Scenario::LateCancel | Scenario::FailureAfterCancel
    ) {
        gestures.push(gesture(22));
    }
    let frames: Vec<_> = (1..=passes)
        .map(|pass| json!({"pass":pass,"maxGapUs":null}))
        .collect();
    let order = if matches!(scenario, Scenario::Active | Scenario::Extra) {
        "afterApply"
    } else {
        "none"
    };
    json!({"gestures":gestures,"frames":frames,"focusChanges":0,"visibilityChanges":0,"staleOrder":order})
}

fn admit_record(
    state: &mut State,
    editor: &str,
    open: &Value,
    previous: &Value,
    document: &str,
    operation: usize,
) -> impl FnOnce() -> count::writer::Completion + Send + 'static {
    let runtime = state.count.as_mut().unwrap();
    let sample = runtime.sample.clone();
    let caret = |offset: usize| json!({"chapter":sample.initial,"block":0,"offset":offset,"affinity":"before"});
    let (base, offset) = match operation {
        3 => (json!(sample.seed), 10),
        4 => (previous["revision"]["commit"].clone(), 16),
        _ => unreachable!(),
    };
    let fields = json!({
        "op":"record","operationId":operation.to_string(),"positionId":previous["positionId"],
        "baseCommit":base,"chapters":open["outline"]["chapters"],"retiredChapterIds":[],
        "edits":[{"id":sample.initial,"document":document}],
        "caret":{"before":caret(offset),"after":caret(offset+6)}
    });
    let ticket = runtime
        .admit(&envelope(editor, fields), Instant::now())
        .unwrap();
    runtime.writer().unwrap().worker(sample, ticket)
}

fn settle_record(
    state: &mut State,
    worker: impl FnOnce() -> count::writer::Completion + Send + 'static,
) -> Value {
    let (done, elapsed) = std::thread::spawn(move || {
        let start = Instant::now();
        let done = worker();
        (done, start.elapsed())
    })
    .join()
    .unwrap();
    state.worker_time(elapsed);
    let bytes = state.settle_writer(done, Instant::now()).unwrap();
    assert!(!state.count.as_ref().unwrap().failed);
    fixture::parse(bytes)["result"].clone()
}

fn suppressed_dirty(state: &mut State, editor: &str, mode: &str) {
    let body = envelope(editor, json!({"op":"dirty","modes":[mode]}));
    let runtime = state.count.as_mut().unwrap();
    let delivery = runtime
        .display(editor, &body, None, Instant::now())
        .unwrap();
    assert!(delivery.notice.is_none());
}

fn read_original(state: &mut State, dispatch: Dispatch, chapter: &Value, number: usize) -> usize {
    let Dispatch::Read(read, key, request) = dispatch else {
        panic!("expected an admitted chapter read")
    };
    assert_eq!(read.chapter, chapter["id"].as_str().unwrap());
    let body = read.snapshot.read(&read.chapter);
    assert!(read.snapshot.scratch_path().unwrap().is_dir());
    let bytes = state
        .finish_read(read, &key, &request, body, Instant::now())
        .unwrap();
    let reply = fixture::parse(bytes);
    let text = reply["result"][0]["runs"][0]["text"].as_str().unwrap();
    assert_eq!(text, format!("Chapter {number}"));
    recount(&reply)
}

fn stale_receipt(
    state: &mut State,
    consumer: &Consumer,
    editor: &str,
    pass: RequestedPass,
    total: usize,
    show_stale: bool,
) {
    assert_eq!(total, initial_words(state));
    assert!(state.owner.idle());
    let complete = json!({"op":"complete","passId":pass.pass,"total":total});
    let delivery = consumer.counter(state, complete).unwrap();
    let (_, notice) = delivery.notice.unwrap();
    assert_eq!(notice["attemptId"], pass.setup.id);
    assert_eq!(notice["passId"], pass.pass);
    assert_eq!(notice["freshness"], "recorded");
    assert_eq!(notice["total"], total);
    let mut receipt = delivery.receipt.unwrap();
    assert_eq!(
        receipt.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    );
    assert_eq!(
        diagnostic(state),
        json!({"phase":"receipt","pass":2,"mode":"recorded",
        "ordinal":null,"writer":"idle","hintPending":false})
    );
    let outcome = if show_stale { "shown" } else { "stale" };
    let ack = envelope(
        editor,
        json!({"op":"received","passId":pass.pass,
        "deliveryId":notice["deliveryId"],"outcome":outcome}),
    );
    let runtime = state.count.as_mut().unwrap();
    let result = runtime.display(editor, &ack, None, Instant::now());
    if show_stale {
        assert_eq!(result.err(), Some(Code::InvalidInput));
        assert!(!state.passed());
        return;
    }
    let refresh = result.unwrap();
    assert_eq!(receipt.try_recv(), Ok(Ok(())));
    let (_, hint) = refresh.notice.unwrap();
    assert_eq!(hint["modes"], json!(["recorded"]));
    consumer
        .counter(
            state,
            json!({"op":"scheduled","deliveryId":hint["deliveryId"]}),
        )
        .unwrap();
}

fn overlap(
    state: &mut State,
    consumer: &Consumer,
    editor: &str,
    open: &Value,
    document: &str,
    scenario: Scenario,
) -> Value {
    let cancel = matches!(
        scenario,
        Scenario::Cancel | Scenario::LateCancel | Scenario::FailureAfterCancel
    );
    let position = open["positionId"].as_str().unwrap();
    let base = initial_words(state);
    consumer.pass(state, editor, position, Some(0), None, base);
    assert_eq!(git_reads(state), 100);
    if scenario == Scenario::Early {
        // The consumer finishes before the editor handles the queued start notice.
        consumer.pass(state, editor, position, None, None, base);
        assert_eq!(git_reads(state), 200);
        signal(state, json!({"v":1,"measure":"start"}));
        consumer.dirty(state, editor, json!(["live"]));
        let worker = admit_record(state, editor, open, open, document, 3);
        let record = settle_record(state, worker);
        consumer.dirty(state, editor, json!(["recorded"]));
        return record;
    }
    let mut pass = consumer.request_pass(state, false);
    let data = consumer.claim(state, editor, &mut pass, position, (None, None));
    let snapshot = data["snapshotId"].as_str().unwrap();
    let chapters = data["chapters"].as_array().unwrap();
    assert_eq!(chapters.len(), 100);
    assert!(state.take_signal().is_none());
    let request = pass.request;
    let read = |i: usize| {
        consumer.message(
            request + i + 1,
            Operation::Read {
                snapshot_id: snapshot.into(),
                chapter_id: chapters[i]["id"].as_str().unwrap().into(),
            },
        )
    };
    let first = state.dispatch(read(0), Instant::now()).unwrap();
    let words = read_original(state, first, &chapters[0], 1);
    assert_eq!(git_reads(state), 101);
    signal(state, json!({"v":1,"measure":"start"}));
    if cancel {
        suppressed_dirty(state, editor, "live");
    } else {
        consumer.dirty(state, editor, json!(["live"]));
    }
    let worker = admit_record(state, editor, open, open, document, 3);
    let now = Instant::now();
    let Dispatch::Paused(mut wait, key, id) = state.dispatch(read(1), now).unwrap() else {
        panic!("recording must pause the second recorded read")
    };
    assert_eq!(key, snapshot);
    assert_eq!(id, (request + 2).to_string());
    let paused = diagnostic(state);
    assert_eq!(
        paused,
        json!({"phase":"paused","pass":2,"mode":"recorded",
        "ordinal":2,"writer":"recording","hintPending":false})
    );
    assert!(matches!(
        wait.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    ));
    let dispose = Operation::Dispose {
        snapshot_id: snapshot.into(),
    };
    if cancel {
        signal(state, json!({"v":1,"measure":"cancel","ordinal":2}));
        let mut foreign = consumer.message(request + 2, Operation::Cancel);
        foreign.credential = token().unwrap();
        assert!(state.control(foreign, Instant::now()).is_err());
        assert!(state.paused.is_some());
        let record = if scenario == Scenario::LateCancel {
            let record = settle_record(state, worker);
            let resumed = wait.try_recv().unwrap().unwrap();
            let bytes = resumed.snapshot.read(&resumed.chapter);
            consumer.control(state, request + 2, Operation::Cancel);
            assert_eq!(
                state.finish_read(resumed, &key, &id, bytes, Instant::now()),
                Err(Code::Cancelled)
            );
            record
        } else {
            consumer.control(state, request + 2, Operation::Cancel);
            assert_eq!(wait.try_recv().unwrap().err(), Some(Code::Cancelled));
            settle_record(state, worker)
        };
        state.observed_reply(
            Role::Consumer,
            "plugin_request",
            Some(&failure(Code::Cancelled)),
        );
        assert!(state.snapshot().is_some());
        assert!(state.paused.is_none());
        suppressed_dirty(state, editor, "recorded");
        let result = state.control(consumer.message(request, dispose), Instant::now());
        assert!(matches!(result, Ok(()) | Err(Code::InvalidInput)));
        state.observed_reply(
            Role::Consumer,
            "plugin_control",
            result.err().map(failure).as_ref(),
        );
        assert!(state.snapshot().is_some());
        assert!(state.owner.idle());
        let abandon = json!({"op":"abandon","passId":pass.pass});
        assert!(consumer.counter(state, abandon).unwrap().notice.is_none());
        assert_eq!(
            git_reads(state),
            101 + usize::from(scenario == Scenario::LateCancel)
        );
        return record;
    }

    assert!(state.take_signal().is_none());
    let record = settle_record(state, worker);
    let resumed = wait.try_recv().unwrap().unwrap();
    assert_eq!(resumed.until, now + Duration::from_secs(30));
    assert_eq!(
        diagnostic(state),
        json!({"phase":"reading","pass":2,"mode":"recorded",
        "ordinal":2,"writer":"idle","hintPending":false})
    );
    assert_eq!(paused["phase"], "paused");
    assert_eq!(git_reads(state), 101);
    consumer.dirty(state, editor, json!(["recorded"]));
    let mut counts = Counts::new();
    let mut second = Some(Dispatch::Read(resumed, key, id));
    for (i, chapter) in chapters.iter().enumerate() {
        let count = if i == 0 {
            words
        } else {
            let dispatch = second
                .take()
                .unwrap_or_else(|| state.dispatch(read(i), Instant::now()).unwrap());
            read_original(state, dispatch, chapter, i + 1)
        };
        let id = chapter["id"].as_str().unwrap();
        let version = chapter["contentVersion"].as_str().unwrap();
        counts.insert(id.into(), (version.into(), count));
    }
    assert_eq!(counts.len(), 100);
    assert_eq!(git_reads(state), 200);
    let total = counts.values().map(|(_, words)| words).sum();
    consumer.recorded.replace(counts);
    consumer.control(state, request, dispose);
    stale_receipt(
        state,
        consumer,
        editor,
        pass,
        total,
        scenario == Scenario::ShowStale,
    );
    record
}

fn drain_scratch(sample: &Arc<Sample>) {
    // Each asynchronous scratch cleanup holds a sample reference until removal finishes.
    let deadline = Instant::now() + Duration::from_secs(10);
    while Arc::strong_count(sample) > 1 {
        assert!(Instant::now() < deadline, "scratch cleanup did not drain");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn check_evidence(state: &State, scenario: Scenario) {
    let runtime = state.count.as_ref().unwrap();
    drain_scratch(&runtime.sample);
    let benchmark = runtime.measure.as_ref().unwrap();
    let line = benchmark.output(vec![], 0, 0).unwrap();
    let evidence = evidence_json(state, &line, "WIDE_MEASURE", 32768);
    if manuscript(state) {
        for gesture in evidence["roles"]["editor"]["gestures"].as_array().unwrap() {
            assert_eq!(gesture["firstFrameUs"], 2);
            assert_eq!(gesture["frameGapUs"], 2);
        }
    }
    let waits = evidence["waits"].as_array().unwrap();
    let overlap = matches!(
        scenario,
        Scenario::Active | Scenario::Cancel | Scenario::Extra
    );
    assert_eq!(evidence["checks"]["overlap"], overlap);
    assert_eq!(evidence["checks"]["counts"], scenario != Scenario::Extra);
    assert_eq!(
        waits.len(),
        usize::from(overlap || scenario == Scenario::LateCancel)
    );
    if overlap {
        assert_eq!(waits[0]["write"], 1);
        assert_eq!(waits[0]["pass"], 2);
        assert_eq!(waits[0]["ordinal"], 2);
    }
    let passes = evidence["passes"].as_array().unwrap();
    match scenario {
        Scenario::Idle => assert!(passes.is_empty()),
        Scenario::Cancel => {
            assert_eq!(waits[0]["end"], "cancelled");
            assert_eq!(passes[1]["outcome"], "abandoned");
            assert_eq!(passes[1]["gitReads"], 1);
            assert!(evidence["cancel"]["releaseUs"].is_number());
            assert!(evidence["cancel"]["cleanupUs"].is_number());
        }
        Scenario::LateCancel => {
            assert_eq!(waits[0]["end"], "admitted");
            assert!(evidence["cancel"]["releaseUs"].is_null());
            assert_eq!(passes[1]["gitReads"], 2);
            assert_eq!(passes[1]["outcome"], "abandoned");
        }
        Scenario::Extra => {
            assert_eq!(passes.len(), 7);
            assert_eq!(passes[3]["gitReads"], 0);
            assert_eq!(passes[3]["trigger"], "coalesced");
        }
        Scenario::Active | Scenario::Early => {
            if overlap {
                assert_eq!(waits[0]["end"], "admitted");
                assert_eq!(passes[1]["outcome"], "stale");
            } else {
                assert_eq!(passes[1]["outcome"], "shown");
            }
            assert_eq!(passes[4]["uploads"], 2);
            assert_eq!(passes[4]["gitReads"], 0);
        }
        Scenario::ShowStale | Scenario::FailureAfterCancel => unreachable!(),
    }
}

fn script(scenario: Scenario) {
    run_script(scenario, Profile::Small);
}

#[test]
fn diagnostic_active_preserves_the_full_workload() {
    run_script(Scenario::Active, Profile::Diagnostic);
}

#[test]
#[ignore = "generates five 200,000-word Git projects"]
fn manuscript_trials_and_failure_evidence() {
    for scenario in [
        Scenario::Idle,
        Scenario::Active,
        Scenario::Cancel,
        Scenario::LateCancel,
        Scenario::Extra,
    ] {
        run_script(scenario, Profile::Manuscript);
    }
}

fn run_script(scenario: Scenario, profile: Profile) {
    let diagnostics = profile == Profile::Diagnostic;
    let trial = match scenario {
        Scenario::Idle => Trial::Idle,
        Scenario::Cancel | Scenario::LateCancel | Scenario::FailureAfterCancel => Trial::Cancel,
        Scenario::Active | Scenario::Early | Scenario::ShowStale | Scenario::Extra => Trial::Active,
    };
    let (name, rows): (_, &[(&str, usize)]) = match trial {
        Trial::Idle => ("idle", &[]),
        Trial::Active => (
            "active",
            &[
                ("live", 100),
                ("recorded", 100),
                ("live", 1),
                ("recorded", 1),
                ("live", 1),
                ("recorded", 1),
            ],
        ),
        Trial::Cancel => ("cancel", &[("live", 100), ("recorded", 1)]),
    };
    let mut rows = rows.to_vec();
    if scenario == Scenario::Extra {
        rows.insert(3, ("live", 0));
    }
    let rows = rows.as_slice();
    let idle = matches!(trial, Trial::Idle);
    let cancel = matches!(trial, Trial::Cancel);
    let metrics = editor_metrics(scenario, rows.len(), profile == Profile::Manuscript);
    let (host, consumer, editor, open, first) = connect(Some(trial), profile);
    let mut state = host.lock();
    let base = initial_words(&state);
    let sample = state.count.as_ref().unwrap().sample.clone();
    let probe = state.session(Role::Probe).unwrap().unwrap();
    check_trial(&state, &probe);
    assert_eq!(probe["measurement"]["trial"], name);
    let probe_report = report(probe["session"].as_str().unwrap(), json!({}));
    assert_eq!(
        state.submit(Role::Probe, &report(&editor, json!({}))),
        Err(Code::Revoked)
    );
    assert_eq!(
        state.receive_report(Role::Probe, &probe_report),
        Ok(Some(true))
    );
    if diagnostics {
        let late = json!({"v":1,"session":probe["session"],"progress":{
        "step":1,"phase":"denials","pass":null,"ordinal":null}});
        assert!(state
            .receive_report(Role::Probe, &late.to_string())
            .is_err());
    }
    assert!(state.submit(Role::Probe, &probe_report).is_err());
    assert_eq!(git_reads(&mut state), 0);
    let document = first["document"]
        .as_str()
        .unwrap()
        .replace("Chapter 42", "Chapter 42 extra");
    let a = if idle {
        signal(&mut state, json!({"v":1,"measure":"start"}));
        let begin = json!({"op":"begin","freshness":"live","requestId":"1"});
        assert_eq!(
            consumer.counter(&mut state, begin).err(),
            Some(Code::InvalidInput)
        );
        let msg = consumer.message(1, Operation::Snapshot { live: true });
        assert!(state.dispatch(msg, Instant::now()).is_err());
        consumer_report(&mut state, &consumer, rows, false);
        suppressed_dirty(&mut state, &editor, "live");
        let worker = admit_record(&mut state, &editor, &open, &open, &document, 3);
        let record = settle_record(&mut state, worker);
        suppressed_dirty(&mut state, &editor, "recorded");
        record
    } else {
        overlap(&mut state, &consumer, &editor, &open, &document, scenario)
    };
    if scenario == Scenario::FailureAfterCancel {
        state.observed_reply(
            Role::Consumer,
            "plugin_request",
            Some(&failure(Code::Cancelled)),
        );
        state.freeze(Some(Failure::Retirement));
        assert_eq!(timing_failure(&state)["failure"], "transport");
        drop(state);
        drop(sample);
        assert!(!counting::finish(&host, 1));
        return;
    }
    if scenario == Scenario::ShowStale {
        drop(state.retire());
        assert!(state.owner.idle());
        drop(state);
        drop(host);
        drain_scratch(&sample);
        Arc::into_inner(sample).unwrap().cleanup().unwrap();
        return;
    }
    assert_eq!(a["revision"]["parent"], sample.seed);
    assert_ne!(a["revision"]["commit"], sample.seed);
    assert_ne!(a["positionId"], open["positionId"]);
    assert!(sample.publication_unchanged());
    if !cancel {
        let position = a["positionId"].as_str().unwrap();
        let second = document.replace("Chapter 42 extra", "Chapter 42 extra again");
        if idle {
            suppressed_dirty(&mut state, &editor, "live");
        } else {
            consumer.pass(&mut state, &editor, position, Some(1), None, base + 1);
            assert_eq!(git_reads(&mut state), 201);
            if scenario == Scenario::Extra {
                consumer.dirty(&mut state, &editor, json!(["live"]));
                consumer.dirty(&mut state, &editor, json!(["live"]));
                consumer.pass(&mut state, &editor, position, Some(1), None, base + 1);
            }
            consumer.pass(&mut state, &editor, position, None, None, base + 1);
            assert_eq!(git_reads(&mut state), 202);
            consumer.dirty(&mut state, &editor, json!(["live"]));
            consumer.pass(
                &mut state,
                &editor,
                position,
                Some(2),
                Some(&second),
                base + 2,
            );
            assert_eq!(git_reads(&mut state), 202);
        }
        let worker = admit_record(&mut state, &editor, &open, &a, &second, 4);
        let b = settle_record(&mut state, worker);
        assert_eq!(b["revision"]["parent"], a["revision"]["commit"]);
        assert_ne!(b["revision"]["commit"], a["revision"]["commit"]);
        assert_ne!(b["positionId"], a["positionId"]);
        if idle {
            suppressed_dirty(&mut state, &editor, "recorded");
            assert_eq!(git_reads(&mut state), 0);
        } else {
            consumer.dirty(&mut state, &editor, json!(["recorded"]));
            let position = b["positionId"].as_str().unwrap();
            consumer.pass(&mut state, &editor, position, None, None, base + 2);
            assert_eq!(git_reads(&mut state), 203);
        }
    }
    if !idle {
        consumer_report(&mut state, &consumer, rows, cancel);
    }
    assert!(sample.publication_unchanged());
    let close = if cancel { "4" } else { "5" };
    writer(
        &mut state,
        &editor,
        json!({"op":"close","operationId":close}),
    );
    assert!(state.reader.is_none());
    assert!(!state.passed());
    state
        .submit(Role::Editor, &report(&editor, metrics))
        .unwrap();
    assert!(state.take_signal().is_none());
    assert!(state.passed());
    let now = Instant::now();
    assert_eq!(
        state.poll_trial(now, now + Duration::from_secs(1)),
        (true, false)
    );
    if !diagnostics {
        let trace = state.diagnostic.as_ref().unwrap();
        assert!(trace.output(true, true, Some(true)).unwrap().is_none());
        assert_eq!(timing_failure(&state)["failure"], "finalization");
    }
    drop(state);
    let reopened = sample.open().unwrap();
    let saved = reopened.chapter(&sample.initial).unwrap();
    let expected = if cancel {
        document
    } else {
        document.replace("Chapter 42 extra", "Chapter 42 extra again")
    };
    assert_eq!(saved, expected);
    drop(reopened);
    drop(sample);
    check_evidence(&host.lock(), scenario);
    assert_eq!(counting::finish(&host, 0), scenario != Scenario::Extra);
}

#[test]
fn late_cancel_after_worker_read_is_a_miss() {
    script(Scenario::LateCancel);
}

#[test]
fn redundant_refresh_is_retained_but_fails_the_workload() {
    script(Scenario::Extra);
}

#[test]
fn idle_drains_before_both_records_without_starting_analysis() {
    script(Scenario::Idle);
}

#[test]
fn active_resumes_the_original_revision_and_refreshes_after_stale_delivery() {
    script(Scenario::Active);
}

#[test]
fn cancel_releases_the_wait_without_reading_or_publishing_a_partial_count() {
    script(Scenario::Cancel);
}

#[test]
fn current_recorded_result_before_first_edit_is_a_clean_overlap_miss() {
    script(Scenario::Early);
}

#[test]
fn superseded_recorded_result_cannot_be_acknowledged_as_shown() {
    script(Scenario::ShowStale);
}

#[test]
fn an_unrelated_rejection_after_authenticated_cancellation_still_fails() {
    script(Scenario::FailureAfterCancel);
}
