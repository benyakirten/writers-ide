use super::{
    owner::{Owner, Read, Setup},
    wire::{Consumer, Operation},
    *,
};
use std::time::Duration;

pub(super) struct Harness {
    pub(super) owner: Owner,
    reader: Reader,
    credential: String,
    pub(super) now: Instant,
}

impl Harness {
    pub(super) fn new(granted: bool) -> Self {
        let now = Instant::now();
        let (mut reader, offer) = Reader::new(&Window::default(), granted, now).unwrap();
        let attempt_id = offer["attemptId"].as_str().unwrap().to_owned();
        let attach = Request::Attach {
            attempt_id: attempt_id.clone(),
            ticket: offer["ticket"].as_str().unwrap().into(),
        };
        let reply = reader
            .activation
            .handle(&reader.document, attach, now)
            .unwrap();
        let credential = fixture::parse(reply)["result"]["credential"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(
            reader.lease(&credential, now).err(),
            Some(Code::Unavailable)
        );
        let confirm = Request::Confirm {
            attempt_id,
            credential: credential.clone(),
        };
        reader
            .activation
            .handle(&reader.document, confirm, now)
            .unwrap();
        Self {
            owner: Owner::new().unwrap(),
            reader,
            credential,
            now,
        }
    }
    pub(super) fn revoke(&mut self) {
        self.reader.activation.revoke();
        self.owner.poll(self.now);
    }
    pub(super) fn start(&mut self, request: &str, live: bool) -> Result<Setup> {
        let lease = self.reader.lease(&self.credential, self.now)?;
        self.owner.start(lease, request.into(), live, self.now)
    }
    fn pin(&mut self, setup: &Setup, sequence: Option<u64>) -> Result<()> {
        let position = self.owner.position.clone();
        self.owner.pin(&setup.id, &position, sequence, self.now)
    }
    pub(super) fn upload(&mut self, setup: &Setup, stream: u16, body: &[u8]) -> Result<Value> {
        let mut bytes = vec![1, if stream == 0 { 1 } else { 2 }];
        bytes.extend(u128::from_str_radix(&setup.id, 16).unwrap().to_be_bytes());
        bytes.extend(stream.to_be_bytes());
        bytes.extend(0u32.to_be_bytes());
        bytes.extend((body.len() as u32).to_be_bytes());
        bytes.extend((body.len() as u32).to_be_bytes());
        bytes.extend(body);
        let result = self.owner.begin(&setup.id, self.now)?.run(Some(bytes));
        self.owner.complete(result, self.now)
    }
    fn finish(&mut self, setup: &mut Setup) -> String {
        self.description(setup)["snapshotId"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    pub(super) fn description(&mut self, setup: &mut Setup) -> Value {
        let outcome = self.owner.begin(&setup.id, self.now).unwrap().run(None);
        assert_eq!(self.owner.complete(outcome, self.now), Ok(Value::Null));
        assert_eq!(setup.ready.try_recv(), Ok(Ok(())));
        let bytes = self.owner.description(&setup.id, self.now).unwrap();
        let reply = fixture::parse(bytes);
        assert_eq!(reply["result"]["freshness"], setup.notice["freshness"]);
        reply["result"].clone()
    }
    pub(super) fn control(&mut self, request: &str, operation: Operation) -> Result<()> {
        let msg = Consumer {
            credential: self.credential.clone(),
            request_id: request.into(),
            operation,
        };
        self.owner.control(&mut self.reader, msg, self.now)
    }
    pub(super) fn claim(&mut self, request: &str, id: &str) -> Result<()> {
        self.control(
            request,
            Operation::Claim {
                snapshot_id: id.into(),
            },
        )
    }
    pub(super) fn dispose(&mut self, request: &str, id: &str) {
        self.control(
            request,
            Operation::Dispose {
                snapshot_id: id.into(),
            },
        )
        .unwrap();
    }
    fn read(&mut self, request: &str, id: &str) -> Result<Read> {
        self.read_chapter(request, id, &format!("{:032x}", 3))
    }
    pub(super) fn read_chapter(&mut self, request: &str, id: &str, chapter: &str) -> Result<Read> {
        let lease = self.reader.lease(&self.credential, self.now)?;
        self.owner
            .read(&lease, request.into(), id.into(), chapter.into(), self.now)
    }
    fn recorded(&mut self, request: &str) -> String {
        let mut setup = self.start(request, false).unwrap();
        self.pin(&setup, None).unwrap();
        let id = self.finish(&mut setup);
        self.claim(request, &id).unwrap();
        id
    }
    fn advance(&mut self, seconds: u64) {
        self.now += Duration::from_secs(seconds);
        self.owner.poll(self.now);
    }
}

#[test]
fn content_requires_its_own_grant_and_a_live_confirmed_document() {
    let mut files = Harness::new(false);
    assert_eq!(files.start("1", true).err(), Some(Code::PermissionDenied));
    assert!(files.owner.idle());
    let mut host = Harness::new(true);
    let mut setup = host.start("1", true).unwrap();
    host.pin(&setup, Some(0)).unwrap();
    host.reader.activation.revoke();
    host.owner.poll(host.now);
    assert_eq!(setup.ready.try_recv(), Ok(Err(Code::Revoked)));
    assert!(host.owner.idle());
}

#[test]
fn pin_position_is_checked_once_and_navigation_does_not_retarget_lazy_reads() {
    let mut h = Harness::new(true);
    let stale = h.start("1", false).unwrap();
    let old = h.owner.position.clone();
    h.owner.advance();
    assert_eq!(
        h.owner.pin(&stale.id, &old, None, h.now),
        Err(Code::Unavailable)
    );
    let mut h = Harness::new(true);
    let mut setup = h.start("1", true).unwrap();
    h.pin(&setup, Some(9)).unwrap();
    h.owner.advance();
    let plan = br#"{"edits":[]}"#;
    let ack = h.upload(&setup, 0, plan).unwrap();
    assert_eq!(
        ack,
        json!({"attemptId":setup.id,"stream":0,"nextOffset":plan.len()})
    );
    let id = h.finish(&mut setup);
    h.owner.abort(&setup.id, h.now);
    assert_eq!(h.read("2", &id).err(), Some(Code::Revoked));
    assert_eq!(h.claim("2", &id), Err(Code::InvalidInput));
    h.claim("1", &id).unwrap();
    assert_eq!(h.claim("1", &id), Err(Code::InvalidInput));
    let current = h.recorded("3");
    for (req, key, text) in [("4", &id, "Recorded 3"), ("5", &current, "Revised 3")] {
        let read = h.read(req, key).unwrap();
        let result = read.snapshot.read(&read.chapter);
        let bytes = h.owner.deliver(read, result, h.now).unwrap();
        assert_eq!(fixture::parse(bytes)["result"][0]["runs"][0]["text"], text);
    }
    assert_eq!(h.start("6", true).err(), Some(Code::LimitExceeded));
    h.dispose("1", &id);
    h.dispose("1", &id);
    h.dispose("3", &current);
    let stale = h.start("7", true).unwrap();
    assert_eq!(h.pin(&stale, Some(8)), Err(Code::Unavailable));
    assert!(h.owner.idle());
}

#[test]
fn lost_notice_bounds_backlog_and_a_late_answer_cannot_resume_it() {
    let mut h = Harness::new(true);
    let mut lost = h.start("1", false).unwrap();
    h.advance(10);
    assert_eq!(lost.ready.try_recv(), Ok(Err(Code::DeadlineExceeded)));
    assert_eq!(h.start("2", true).err(), Some(Code::LimitExceeded));
    assert_eq!(h.pin(&lost, None), Err(Code::Unavailable));
    let current = h.start("3", true).unwrap();
    assert_eq!(h.pin(&lost, None), Err(Code::InvalidInput));
    h.pin(&current, Some(1)).unwrap();
    h.owner.abort(&lost.id, h.now);
    assert_eq!(
        h.owner.begin(&lost.id, h.now).err(),
        Some(Code::InvalidInput)
    );
    h.owner.abort(&current.id, h.now);
    assert!(h.owner.idle());
}

#[test]
fn setup_deadline_includes_claim_and_claim_cannot_extend_lifetime() {
    let mut h = Harness::new(true);
    let mut setup = h.start("1", false).unwrap();
    h.advance(9);
    h.pin(&setup, None).unwrap();
    let id = h.finish(&mut setup);
    assert_eq!(h.start("2", true).err(), Some(Code::LimitExceeded));
    h.advance(1);
    assert_eq!(h.claim("1", &id), Err(Code::InvalidInput));
    assert!(h.owner.idle());
    let mut setup = h.start("3", false).unwrap();
    h.pin(&setup, None).unwrap();
    let id = h.finish(&mut setup);
    h.advance(8);
    h.claim("3", &id).unwrap();
    h.advance(51);
    let read = h.read("4", &id).unwrap();
    h.advance(1);
    assert_eq!(
        h.owner.deliver(read, Ok(vec![]), h.now),
        Err(Code::DeadlineExceeded)
    );
    assert!(h.owner.idle());
}

#[test]
fn cancelled_job_holds_staging_until_cleanup_and_late_success_is_suppressed() {
    for closing in [false, true] {
        let mut h = Harness::new(true);
        let mut setup = h.start("1", false).unwrap();
        h.pin(&setup, None).unwrap();
        let job = h.owner.begin(&setup.id, h.now).unwrap();
        let reason = if closing {
            h.owner.close_editor(h.now);
            Code::Revoked
        } else {
            h.control("1", Operation::Cancel).unwrap();
            Code::Cancelled
        };
        assert_eq!(setup.ready.try_recv(), Ok(Err(reason)));
        assert!(!h.owner.idle());
        assert_eq!(h.start("2", false).err(), Some(Code::LimitExceeded));
        assert_eq!(h.owner.complete(job.run(None), h.now), Err(reason));
        assert!(h.owner.idle());
    }
}

#[test]
fn reads_share_capacity_and_disposal_preserves_it_until_cleanup() {
    let mut h = Harness::new(true);
    let id = h.recorded("1");
    let mut foreign = Harness::new(true);
    let lease = foreign
        .reader
        .lease(&foreign.credential, foreign.now)
        .unwrap();
    assert_eq!(
        h.owner
            .read(&lease, "2".into(), id.clone(), "1".into(), h.now)
            .err(),
        Some(Code::Revoked)
    );
    let first = h.read("2", &id).unwrap();
    let second = h.read("3", &id).unwrap();
    assert_eq!(h.read("3", &id).err(), Some(Code::InvalidInput));
    assert_eq!(h.read("4", &id).err(), Some(Code::LimitExceeded));
    h.control("2", Operation::Cancel).unwrap();
    assert_eq!(
        h.owner.deliver(first, Ok(vec![]), h.now),
        Err(Code::Cancelled)
    );
    let third = h.read("5", &id).unwrap();
    h.advance(30);
    assert_eq!(
        h.owner.deliver(second, Ok(vec![]), h.now),
        Err(Code::DeadlineExceeded)
    );
    h.dispose("1", &id);
    assert!(!h.owner.idle());
    assert_eq!(
        h.owner.deliver(third, Ok(vec![]), h.now),
        Err(Code::Cancelled)
    );
    assert!(h.owner.idle());
}

#[test]
fn incomplete_invalid_and_lost_transfers_never_return_a_handle() {
    let mut h = Harness::new(true);
    let mut first = h.start("1", true).unwrap();
    h.pin(&first, Some(1)).unwrap();
    assert_eq!(h.upload(&first, 1, b"{}"), Err(Code::InvalidInput));
    assert_eq!(first.ready.try_recv(), Ok(Err(Code::InvalidInput)));
    let second = h.start("2", true).unwrap();
    h.pin(&second, Some(1)).unwrap();
    let done = h.owner.begin(&second.id, h.now).unwrap().run(None);
    assert_eq!(h.owner.complete(done, h.now), Err(Code::InvalidInput));
    let third = h.start("3", false).unwrap();
    h.pin(&third, None).unwrap();
    drop(third.ready);
    let done = h.owner.begin(&third.id, h.now).unwrap().run(None);
    assert_eq!(h.owner.complete(done, h.now), Err(Code::Unavailable));
    assert!(h.owner.idle());
}
