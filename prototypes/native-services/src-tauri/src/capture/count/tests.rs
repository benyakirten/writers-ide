use super::super::{fixture, Request, Window};
use super::*;
use tauri::ipc::InvokeBody;

const SESSION: &str = "0123456789abcdef0123456789abcdef";
const OTHER: &str = "11111111111111111111111111111111";
const ATTEMPT: &str = "22222222222222222222222222222222";
const SNAPSHOT: &str = "33333333333333333333333333333333";

fn wrapper(raw: &str, channel: bool) -> InvokeBody {
    let mut args = json!({"raw":raw});
    if channel {
        args["channel"] = json!("__CHANNEL__:1");
    }
    InvokeBody::Json(args)
}

fn message(mut data: Value) -> InvokeBody {
    data["v"] = json!(1);
    data["session"] = json!(SESSION);
    wrapper(&data.to_string(), data["op"] == "bind")
}

#[test]
fn roles_have_distinct_shapes_and_bind_is_the_only_channel_operation() {
    let open = message(json!({"op":"open","operationId":"1"}));
    assert!(wire::writer(&open).is_ok());
    let display = message(json!({"op":"bind"}));
    let counter = message(json!({"op":"bind","credential":OTHER}));
    assert!(wire::display(&display, SESSION).is_ok());
    assert!(wire::counter(&counter, SESSION).is_ok());
    assert_eq!(wire::display(&display, OTHER).err(), Some(Code::Revoked));
    assert_eq!(wire::counter(&counter, OTHER).err(), Some(Code::Revoked));
    assert!(wire::counter(&display, SESSION).is_err());
    assert!(wire::display(&counter, SESSION).is_err());
    let bind = json!({"v":1,"op":"bind","session":SESSION}).to_string();
    let writer = json!({"v":1,"op":"open","operationId":"1","session":SESSION}).to_string();
    assert!(wire::writer(&wrapper(&writer, true)).is_err());
    for body in [
        open,
        wrapper(&bind, false),
        InvokeBody::Raw(vec![]),
        InvokeBody::Json(json!({"raw":bind,"channel":null})),
        InvokeBody::Json(json!({"raw":bind,"channel":"bad"})),
        InvokeBody::Json(json!({"raw":bind,"extra":null})),
    ] {
        assert!(wire::display(&body, SESSION).is_err());
        assert!(wire::counter(&body, SESSION).is_err());
    }
}

#[test]
fn enum_tags_must_be_strings_not_serde_unit_objects() {
    let dirty = message(json!({"op":"dirty","modes":[{"live":null}]}));
    assert!(wire::display(&dirty, SESSION).is_err());
    let ack = message(
        json!({"op":"received","deliveryId":OTHER,"passId":ATTEMPT,"outcome":{"shown":null}}),
    );
    assert!(wire::display(&ack, SESSION).is_err());
    let begin = message(
        json!({"op":"begin","credential":OTHER,"requestId":"1","freshness":{"recorded":null}}),
    );
    assert!(wire::counter(&begin, SESSION).is_err());
}

#[test]
fn strict_control_fields_and_bounds() {
    let begin = json!({"v":1,"session":SESSION,"credential":OTHER,"op":"begin","freshness":"live","requestId":"9".repeat(128)});
    let mut raw = begin.to_string();
    raw.push_str(&" ".repeat(4096 - raw.len()));
    assert!(wire::counter(&wrapper(&raw, false), SESSION).is_ok());
    raw.push(' ');
    assert_eq!(
        wire::counter(&wrapper(&raw, false), SESSION).err(),
        Some(Code::LimitExceeded)
    );
    for key in ["op", "session", "credential", "requestId", "freshness", "v"] {
        let duplicate = format!("{{\"{key}\":{},{}", begin[key], &begin.to_string()[1..]);
        assert!(
            wire::counter(&wrapper(&duplicate, false), SESSION).is_err(),
            "{key}"
        );
    }
    for id in [
        json!(1),
        json!("0"),
        json!("01"),
        json!("9".repeat(129)),
        Value::Null,
    ] {
        let mut bad = begin.clone();
        bad["requestId"] = id;
        assert!(wire::counter(&message(bad), SESSION).is_err());
    }
    for modes in [
        json!([]),
        json!(["live", "live"]),
        json!(["recorded", "live"]),
        json!(["unknown"]),
        Value::Null,
    ] {
        assert!(wire::display(&message(json!({"op":"dirty","modes":modes})), SESSION).is_err());
    }
    for total in [json!(-1), json!(1.5), json!("1"), json!(1u64 << 53)] {
        assert!(wire::counter(
            &message(json!({"op":"complete","credential":OTHER,"passId":ATTEMPT,"total":total})),
            SESSION
        )
        .is_err());
    }
    for invalid in [
        json!({"op":"abandon","passId":ATTEMPT,"total":null}),
        json!({"op":"scheduled","deliveryId":"x"}),
        json!({"op":"begin","requestId":"1","freshness":"saved"}),
    ] {
        let mut fields = invalid;
        fields["credential"] = json!(OTHER);
        assert!(wire::counter(&message(fields), SESSION).is_err());
    }
}

struct Harness {
    lane: Lane,
    reader: Reader,
    credential: String,
    now: Instant,
}

impl Harness {
    fn new(granted: bool) -> Self {
        let now = Instant::now();
        let (mut reader, offer) = Reader::new(&Window::default(), granted, now).unwrap();
        let attempt_id = offer["attemptId"].as_str().unwrap().to_owned();
        let attach = Request::Attach {
            attempt_id: attempt_id.clone(),
            ticket: offer["ticket"].as_str().unwrap().to_owned(),
        };
        let bytes = reader
            .activation
            .handle(&reader.document, attach, now)
            .unwrap();
        let credential = fixture::parse(bytes)["result"]["credential"]
            .as_str()
            .unwrap()
            .to_owned();
        let confirm = Request::Confirm {
            attempt_id,
            credential: credential.clone(),
        };
        reader
            .activation
            .handle(&reader.document, confirm, now)
            .unwrap();
        let mut lane = Lane::default();
        lane.display(Display::Bind {}, now).unwrap();
        Self {
            lane,
            reader,
            credential,
            now,
        }
    }
    fn control(&mut self, mut fields: Value) -> Result<Effect> {
        fields["credential"] = json!(self.credential);
        let (credential, op) = wire::counter(&message(fields), SESSION)?;
        self.lane
            .counter(&mut self.reader, &credential, op, self.now)
    }
    fn bound() -> Self {
        let mut h = Self::new(true);
        h.control(json!({"op":"bind"})).unwrap();
        let hint = h.lane.hint(h.now).unwrap().unwrap();
        assert_eq!(hint["modes"], json!(["live", "recorded"]));
        h.control(json!({"op":"scheduled","deliveryId":hint["deliveryId"]}))
            .unwrap();
        h
    }
    fn begin(&mut self) -> String {
        let effect = self
            .control(json!({"op":"begin","requestId":"1","freshness":"live"}))
            .unwrap();
        let Effect::Begun(reply) = effect else {
            panic!()
        };
        reply["result"]["passId"].as_str().unwrap().to_owned()
    }
    fn claimed(&mut self) -> String {
        let id = self.begin();
        let p = self.lane.current(self.now).unwrap();
        p.admitted("1", Mode::Live, ATTEMPT).unwrap();
        p.pinned(ATTEMPT, OTHER, Some(4)).unwrap();
        p.claimed(ATTEMPT, SNAPSHOT, 1, self.now + Duration::from_secs(60))
            .unwrap();
        id
    }
    fn complete(&mut self, id: &str) -> Result<Effect> {
        self.control(json!({"op":"complete","passId":id,"total":12}))
    }
}

#[test]
fn content_grant_and_activation_are_checked_even_after_disposal() {
    let mut files = Harness::new(false);
    assert_eq!(
        files.control(json!({"op":"bind"})).err(),
        Some(Code::PermissionDenied)
    );
    assert!(files.lane.hint(files.now).unwrap().is_none());
    let mut h = Harness::bound();
    let mut other = Harness::new(true);
    assert_eq!(
        h.lane
            .counter(
                &mut other.reader,
                &other.credential,
                Counter::Abandon {
                    pass_id: OTHER.into()
                },
                h.now
            )
            .err(),
        Some(Code::Revoked)
    );
    let id = h.claimed();
    h.lane
        .current(h.now)
        .unwrap()
        .disposed(SNAPSHOT, h.now, Ok(()))
        .unwrap();
    h.reader.activation.revoke();
    assert_eq!(h.complete(&id).err(), Some(Code::Revoked));
    assert!(h.lane.pass.is_none());
}

#[test]
fn hints_coalesce_and_a_stalled_channel_is_never_reused() {
    let mut h = Harness::bound();
    h.lane.dirty(Mode::Recorded);
    let hint = h.lane.hint(h.now).unwrap().unwrap();
    for _ in 0..500 {
        for mode in ["recorded", "live"] {
            let dirty =
                wire::display(&message(json!({"op":"dirty","modes":[mode]})), SESSION).unwrap();
            h.lane.display(dirty, h.now).unwrap();
        }
    }
    assert!(h.lane.hint(h.now).unwrap().is_none());
    assert!(h
        .control(json!({"op":"scheduled","deliveryId":OTHER}))
        .is_err());
    h.control(json!({"op":"scheduled","deliveryId":hint["deliveryId"]}))
        .unwrap();
    let next = h.lane.hint(h.now).unwrap().unwrap();
    assert_eq!(next["modes"], json!(["live", "recorded"]));
    h.now += ACK;
    assert_eq!(h.lane.poll(h.now), Err(Code::DeadlineExceeded));
    assert!(h
        .control(json!({"op":"scheduled","deliveryId":next["deliveryId"]}))
        .is_err());
    assert!(h.lane.hint(h.now).is_err());
}

#[test]
fn setup_is_one_use_and_does_not_restart_the_begin_deadline() {
    let mut h = Harness::bound();
    let id = h.begin();
    h.now += Duration::from_secs(9);
    let p = h.lane.current(h.now).unwrap();
    assert!(p.admitted("2", Mode::Live, ATTEMPT).is_err());
    assert!(p.admitted("1", Mode::Recorded, ATTEMPT).is_err());
    p.admitted("1", Mode::Live, ATTEMPT).unwrap();
    assert!(p.admitted("1", Mode::Live, ATTEMPT).is_err());
    assert!(p.pinned(OTHER, OTHER, Some(4)).is_err());
    p.pinned(ATTEMPT, OTHER, Some(4)).unwrap();
    h.now += Duration::from_secs(1);
    assert_eq!(h.lane.current(h.now).err(), Some(Code::DeadlineExceeded));
    assert!(h.complete(&id).is_err());
}

#[test]
fn only_a_drained_disposed_pass_can_deliver_and_stale_ack_refreshes_once() {
    let mut h = Harness::bound();
    let id = h.claimed();
    assert!(h.complete(&id).is_err());
    let p = h.lane.current(h.now).unwrap();
    p.reading(SNAPSHOT, "2").unwrap();
    assert!(p.read_finished(SNAPSHOT, "3", Ok(())).is_err());
    p.read_finished(SNAPSHOT, "2", Ok(())).unwrap();
    assert!(p.disposed(OTHER, h.now, Ok(())).is_err());
    p.disposed(SNAPSHOT, h.now, Ok(())).unwrap();
    assert!(p.reading(SNAPSHOT, "4").is_err());
    assert!(h.complete(OTHER).is_err());
    assert_eq!(
        h.control(json!({"op":"complete","passId":id,"total":8388609}))
            .err(),
        Some(Code::LimitExceeded)
    );
    let Effect::Deliver(data, mut receipt) = h.complete(&id).unwrap() else {
        panic!()
    };
    assert_eq!(
        data,
        json!({"v":1,"deliveryId":data["deliveryId"],"passId":id,"attemptId":ATTEMPT,"freshness":"live","total":12})
    );
    assert!(h.complete(&id).is_err());
    assert!(receipt.try_recv().is_err());
    let ack = |key: &str| {
        wire::display(&message(json!({"op":"received","passId":key,"deliveryId":data["deliveryId"],"outcome":"stale"})),SESSION).unwrap()
    };
    assert!(h.lane.display(ack(OTHER), h.now).is_err());
    h.lane.dirty(Mode::Live);
    h.lane.display(ack(&id), h.now).unwrap();
    assert_eq!(receipt.try_recv(), Ok(Ok(())));
    assert!(h.lane.display(ack(&id), h.now).is_err());
    assert_eq!(
        h.lane.hint(h.now).unwrap().unwrap()["modes"],
        json!(["live"])
    );
}

#[test]
fn abandonment_expiry_and_close_cannot_resurrect_completion() {
    let mut h = Harness::bound();
    let id = h.claimed();
    for _ in 0..2 {
        h.control(json!({"op":"abandon","passId":id})).unwrap();
    }
    assert!(h.complete(&id).is_err());
    let id = h.claimed();
    h.lane
        .current(h.now)
        .unwrap()
        .disposed(SNAPSHOT, h.now, Ok(()))
        .unwrap();
    h.now += ACK;
    assert_eq!(h.complete(&id).err(), Some(Code::DeadlineExceeded));
    for closing in [false, true] {
        let mut h = Harness::bound();
        let id = h.claimed();
        h.now += Duration::from_secs(59);
        h.lane
            .current(h.now)
            .unwrap()
            .disposed(SNAPSHOT, h.now, Ok(()))
            .unwrap();
        let Effect::Deliver(_, mut receipt) = h.complete(&id).unwrap() else {
            panic!()
        };
        let reason = if closing {
            h.lane.stop(Code::Revoked);
            Code::Revoked
        } else {
            h.now += Duration::from_secs(1);
            h.lane.poll(h.now).unwrap_err()
        };
        assert_eq!(receipt.try_recv(), Ok(Err(reason)));
        assert!(h.complete(&id).is_err());
    }
}

#[test]
fn late_abandon_and_callbacks_cannot_replace_or_stop_a_new_pass() {
    let mut h = Harness::bound();
    let old = h.claimed();
    h.control(json!({"op":"abandon","passId":old})).unwrap();
    let start = json!({"op":"begin","requestId":"5","freshness":"recorded"});
    let Effect::Begun(reply) = h.control(start.clone()).unwrap() else {
        panic!()
    };
    assert_eq!(h.control(start).err(), Some(Code::LimitExceeded));
    h.control(json!({"op":"abandon","passId":old})).unwrap();
    assert!(h.complete(&old).is_err());
    let current = h.lane.current(h.now).unwrap();
    assert_eq!(reply["result"]["passId"], current.id);
    assert!(current.disposed(SNAPSHOT, h.now, Ok(())).is_err());
    current.admitted("5", Mode::Recorded, OTHER).unwrap();
    assert!(current.pinned(ATTEMPT, SESSION, None).is_err());
    assert!(current.pinned(OTHER, SESSION, Some(1)).is_err());
    current.pinned(OTHER, SESSION, None).unwrap();
}

#[test]
fn failed_cancelled_or_unfinished_work_never_creates_a_completion_record() {
    for failure in [Code::Cancelled, Code::Unavailable, Code::DeadlineExceeded] {
        let mut h = Harness::bound();
        let id = h.claimed();
        let pass = h.lane.current(h.now).unwrap();
        pass.reading(SNAPSHOT, "2").unwrap();
        assert_eq!(
            pass.read_finished(SNAPSHOT, "2", Err(failure)),
            Err(failure)
        );
        assert!(pass.read_finished(SNAPSHOT, "2", Ok(())).is_err());
        assert!(pass.disposed(SNAPSHOT, h.now, Ok(())).is_err());
        assert!(h.complete(&id).is_err());
    }
    for pending in [false, true] {
        let mut h = Harness::bound();
        let id = h.claimed();
        let pass = h.lane.current(h.now).unwrap();
        let outcome = if pending {
            pass.reading(SNAPSHOT, "2").unwrap();
            Ok(())
        } else {
            Err(Code::Unavailable)
        };
        assert!(pass.disposed(SNAPSHOT, h.now, outcome).is_err());
        assert!(pass.disposed(SNAPSHOT, h.now, Ok(())).is_err());
        assert!(h.complete(&id).is_err());
    }
}

#[test]
fn recorded_pass_uses_actual_capture_claim_read_and_disposal_before_display() {
    use super::super::{
        owner::Owner,
        wire::{Consumer, Operation},
    };
    let mut h = Harness::bound();
    let mut owner = Owner::new().unwrap();
    let Effect::Begun(reply) = h
        .control(json!({"op":"begin","requestId":"5","freshness":"recorded"}))
        .unwrap()
    else {
        panic!()
    };
    let pass_id = reply["result"]["passId"].as_str().unwrap();
    let lease = h.reader.lease(&h.credential, h.now).unwrap();
    let mut setup = owner
        .start(lease.clone(), "5".into(), false, h.now)
        .unwrap();
    let pass = h.lane.current(h.now).unwrap();
    pass.admitted("5", Mode::Recorded, &setup.id).unwrap();
    let position = owner.position.clone();
    owner.pin(&setup.id, &position, None, h.now).unwrap();
    pass.pinned(&setup.id, &position, None).unwrap();
    let job = owner.begin(&setup.id, h.now).unwrap();
    owner.complete(job.run(None), h.now).unwrap();
    assert_eq!(setup.ready.try_recv(), Ok(Ok(())));
    let description = fixture::parse(owner.description(&setup.id, h.now).unwrap());
    let snapshot = description["result"]["snapshotId"].as_str().unwrap();
    let chapters = description["result"]["chapters"].as_array().unwrap();
    let control = |operation| Consumer {
        credential: h.credential.clone(),
        request_id: "5".into(),
        operation,
    };
    owner
        .control(
            &mut h.reader,
            control(Operation::Claim {
                snapshot_id: snapshot.into(),
            }),
            h.now,
        )
        .unwrap();
    pass.claimed(
        &setup.id,
        snapshot,
        chapters.len() as u64,
        h.now + Duration::from_secs(60),
    )
    .unwrap();
    let chapter = chapters[0]["id"].as_str().unwrap();
    let read = owner
        .read(&lease, "6".into(), snapshot.into(), chapter.into(), h.now)
        .unwrap();
    pass.reading(snapshot, "6").unwrap();
    let result = read.snapshot.read(chapter);
    let delivered = owner.deliver(read, result, h.now);
    pass.read_finished(snapshot, "6", delivered.map(|_| ()))
        .unwrap();
    let disposed = owner.control(
        &mut h.reader,
        control(Operation::Dispose {
            snapshot_id: snapshot.into(),
        }),
        h.now,
    );
    pass.disposed(snapshot, h.now, disposed).unwrap();
    assert!(owner.idle());
    assert!(owner
        .read(&lease, "7".into(), snapshot.into(), chapter.into(), h.now)
        .is_err());
    h.now += Duration::from_millis(1500);
    let Effect::Deliver(notice, mut receipt) = h.complete(pass_id).unwrap() else {
        panic!()
    };
    assert_eq!(notice["freshness"], "recorded");
    assert_eq!(notice["attemptId"], setup.id);
    h.now += Duration::from_millis(1500);
    let received = wire::display(&message(json!({"op":"received","passId":pass_id,"deliveryId":notice["deliveryId"],"outcome":"shown"})),SESSION).unwrap();
    h.lane.display(received, h.now).unwrap();
    assert_eq!(receipt.try_recv(), Ok(Ok(())));
    assert!(h.lane.hint(h.now).unwrap().is_none());
}
