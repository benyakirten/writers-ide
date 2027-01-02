use super::*;
use crate::plugin_native::capture::tests::Harness;

fn attached(window: &Window, now: Instant) -> (fixture::Start, String, Lease) {
    let component = fixture::component(&[ProjectFilesRead]);
    let mut start = fixture::Start::in_document(&component, Secure, window.document(), now);
    let credential = start.attach();
    let lease = start
        .activation
        .control(&start.document, &credential, now)
        .unwrap();
    (start, credential, lease)
}

fn confirmed(window: &Window, now: Instant) -> (fixture::Start, Lease) {
    let (mut start, credential, lease) = attached(window, now);
    start.send(start.confirm(&credential)).unwrap();
    (start, lease)
}

#[test]
fn setup_counts_across_openings_and_revocation_does_not_answer_a_notice() {
    let pool = Pool::default();
    let now = Instant::now();
    let editor = Window::default();
    let first = Window::default();
    let second = Window::default();
    let (mut a, a_lease) = confirmed(&first, now);
    let (_b, b) = confirmed(&first, now);
    let (_c, c) = confirmed(&first, now);
    let (_d, d) = confirmed(&second, now);
    let (_e, e) = confirmed(&second, now);
    let (_f, f) = confirmed(&Window::default(), now);
    let mut openings = Vec::new();
    let admit = |lease: &Lease| -> Result<(Owner, Setup)> {
        let mut owner = Owner::shared(pool.clone(), &editor, 1)?;
        let setup = owner.start(lease.clone(), token()?, false, now)?;
        Ok((owner, setup))
    };
    for lease in [&a_lease, &a_lease, &b, &b, &d, &d, &e, &e] {
        openings.push(admit(lease).unwrap());
        let blocked = match openings.len() {
            2 => &a_lease,
            4 => &c,
            8 => &f,
            _ => continue,
        };
        assert_eq!(admit(blocked).err(), Some(Code::LimitExceeded));
    }
    a.activation.revoke();
    let (owner, setup) = &mut openings[0];
    owner.poll(now);
    assert_eq!(setup.ready.try_recv(), Ok(Err(Code::Revoked)));
    assert_eq!(
        owner.start(c.clone(), "next".into(), false, now).err(),
        Some(Code::LimitExceeded)
    );
    let replacement = admit(&f).unwrap();
    drop(replacement);
    owner.abort(&setup.id, now);
    owner.start(c, "next".into(), false, now).unwrap();
    drop(openings);
    assert!(pool.idle());
}

#[test]
fn waiting_for_confirmation_uses_one_snapshot_through_the_original_deadline() {
    let now = Instant::now();
    let pool = Pool::default();
    let editor = Window::default();
    let (mut start, credential, lease) = attached(&editor, now);
    let mut owner = Owner::shared(pool.clone(), &editor, 1).unwrap();
    let work = owner
        .wait_capture(lease.clone(), "setup".into(), now)
        .unwrap();
    assert!(!pool.idle());
    let other = pool.reserve(&lease, &editor.identity()).unwrap();
    assert_eq!(
        pool.reserve(&lease, &editor.identity()).err(),
        Some(Code::LimitExceeded)
    );
    start.send(start.confirm(&credential)).unwrap();
    let mut setup = owner
        .release_capture(
            lease,
            "setup".into(),
            false,
            now + Duration::from_secs(9),
            work,
        )
        .unwrap();
    drop(other);
    owner.poll(now + Duration::from_secs(10));
    assert_eq!(setup.ready.try_recv(), Ok(Err(Code::DeadlineExceeded)));
    assert!(pool.idle());
    assert!(!owner.idle());
}

#[test]
fn retained_bytes_fit_each_scope_exactly_and_refusal_does_not_consume_capacity() {
    let now = Instant::now();
    let pool = Pool::default();
    let editor = Window::default();
    let first = Window::default();
    let second = Window::default();
    let (_a, a) = confirmed(&first, now);
    let (_b, b) = confirmed(&first, now);
    let (_c, c) = confirmed(&first, now);
    let (_d, d) = confirmed(&second, now);
    let (_e, e) = confirmed(&second, now);
    let (_f, f) = confirmed(&Window::default(), now);
    let key = editor.identity();
    let reserve = |lease| pool.reserve(lease, &key).unwrap();
    let charges = [&a, &a, &b, &c, &d, &e, &f].map(reserve);
    let [one, two, three, four, five, six, seven] = &charges;
    one.retain(RETAINED - 1).unwrap();
    assert_eq!(two.retain(2), Err(Code::LimitExceeded));
    two.retain(1).unwrap();
    three.retain(RETAINED).unwrap();
    assert_eq!(four.retain(1), Err(Code::LimitExceeded));
    five.retain(RETAINED).unwrap();
    six.retain(RETAINED).unwrap();
    assert_eq!(seven.retain(1), Err(Code::LimitExceeded));
    six.retain(RETAINED - 1).unwrap();
    seven.retain(1).unwrap();
    drop(charges);
    assert!(pool.idle());
}

fn shared(pool: &Pool, editor: &Window) -> Harness {
    let mut h = Harness::new(true);
    h.owner = Owner::shared(pool.clone(), editor, 100).unwrap();
    h
}

fn pinned(h: &mut Harness, request: &str, live: bool) -> Setup {
    let setup = h.start(request, live).unwrap();
    let position = h.owner.position.clone();
    h.owner
        .pin(&setup.id, &position, live.then_some(1), h.now)
        .unwrap();
    setup
}

fn stage(h: &mut Harness, total: u32) -> Result<Setup> {
    let setup = pinned(h, "stage", true);
    h.upload(
        &setup,
        0,
        br#"{"edits":["00000000000000000000000000000001"]}"#,
    )?;
    let mut frame = vec![1, 2];
    frame.extend(u128::from_str_radix(&setup.id, 16).unwrap().to_be_bytes());
    frame.extend(1u16.to_be_bytes());
    frame.extend(0u32.to_be_bytes());
    frame.extend(total.to_be_bytes());
    frame.extend(65504u32.to_be_bytes());
    frame.resize(65536, b'x');
    let outcome = h.owner.begin(&setup.id, h.now)?.run(Some(frame));
    h.owner.complete(outcome, h.now)?;
    Ok(setup)
}

#[test]
fn staging_follows_editor_windows_and_cancelled_workers_until_cleanup() {
    const MAX: u32 = 8 * 1024 * 1024;
    let pool = Pool::default();
    let editor = Window::default();
    let mut a = shared(&pool, &editor);
    let mut b = shared(&pool, &editor);
    let mut c = shared(&pool, &Window::default());
    let mut d = shared(&pool, &Window::default());
    assert_eq!(stage(&mut a, MAX + 1).err(), Some(Code::LimitExceeded));
    let setup = stage(&mut a, MAX).unwrap();
    let worker = a.owner.begin(&setup.id, a.now).unwrap();
    a.revoke();
    assert_eq!(stage(&mut b, MAX).err(), Some(Code::LimitExceeded));
    let other = stage(&mut c, MAX).unwrap();
    assert_eq!(stage(&mut d, MAX).err(), Some(Code::LimitExceeded));
    let result = worker.run(None);
    assert_eq!(a.owner.complete(result, a.now), Err(Code::Revoked));
    let replacement = stage(&mut b, MAX).unwrap();
    b.owner.abort(&replacement.id, b.now);
    c.owner.abort(&other.id, c.now);
    assert!(pool.idle());
}

#[test]
fn live_upload_reserves_the_outline_and_encoded_edit_before_acknowledgement() {
    let pool = Pool::default();
    let editor = Window::default();
    let mut h = shared(&pool, &editor);
    let plan = br#"{"edits":["00000000000000000000000000000001"]}"#;
    let edit = br#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Draft"}]}]}"#;
    let mut setup = pinned(&mut h, "first", true);
    let lease = h.owner.pending.as_ref().unwrap().lease.clone();
    h.upload(&setup, 0, plan).unwrap();
    h.upload(&setup, 1, edit).unwrap();
    let description = h.description(&mut setup);
    let id = description["snapshotId"].as_str().unwrap();
    h.claim("first", id).unwrap();
    let cost = h.owner.claimed("first", id).unwrap().2.bytes();
    h.dispose("first", id);
    let competing = pool.reserve(&lease, &editor.identity()).unwrap();
    competing.retain(RETAINED).unwrap();
    let setup = pinned(&mut h, "outline", true);
    assert_eq!(h.upload(&setup, 0, plan), Err(Code::LimitExceeded));
    competing.retain(RETAINED - cost + 1).unwrap();
    let setup = pinned(&mut h, "edit", true);
    h.upload(&setup, 0, plan).unwrap();
    assert_eq!(h.upload(&setup, 1, edit), Err(Code::LimitExceeded));
    competing.retain(RETAINED - cost).unwrap();
    let setup = pinned(&mut h, "exact", true);
    h.upload(&setup, 0, plan).unwrap();
    h.upload(&setup, 1, edit).unwrap();
    h.owner.abort(&setup.id, h.now);
    drop(competing);
    assert!(pool.idle());
}

#[test]
fn two_readers_can_each_claim_two_snapshots_in_one_opening() {
    let pool = Pool::default();
    let mut first = shared(&pool, &Window::default());
    let mut second = Harness::new(true);
    second.now = first.now;
    let claim_two = |reader: &mut Harness| {
        for request in ["one", "two"] {
            let mut setup = pinned(reader, request, false);
            let description = reader.description(&mut setup);
            let id = description["snapshotId"].as_str().unwrap();
            reader.claim(request, id).unwrap();
        }
        assert_eq!(
            reader.start("third", false).err(),
            Some(Code::LimitExceeded)
        );
    };
    claim_two(&mut first);
    // The next harness supplies a different confirmed reader, not a new opening.
    std::mem::swap(&mut first.owner, &mut second.owner);
    claim_two(&mut second);
    assert_eq!(second.owner.claims, 4);
    second.owner.close_editor(second.now);
    assert!(pool.idle());
}

#[test]
fn immutable_generated_bodies_survive_independent_disposal_and_worker_cleanup() {
    let pool = Pool::default();
    let mut h = shared(&pool, &Window::default());
    let (_reader, foreign) = confirmed(&Window::default(), h.now);
    let mut capture = |request| {
        let setup = pinned(&mut h, request, false);
        let result = h.owner.begin(&setup.id, h.now).unwrap().run(None);
        h.owner.complete(result, h.now).unwrap();
        assert_eq!(
            h.owner.description_for(&foreign, &setup.id, h.now),
            Err(Code::Revoked)
        );
        let lease = &h.owner.pending.as_ref().unwrap().lease.clone();
        let bytes = h.owner.description_for(lease, &setup.id, h.now).unwrap();
        let description = fixture::parse(bytes);
        let id = description["result"]["snapshotId"].as_str().unwrap();
        h.claim(request, id).unwrap();
        id.to_owned()
    };
    let first = capture("one");
    let second = capture("two");
    let chapter = format!("{:032x}", 100);
    let read = h.read_chapter("read", &first, &chapter).unwrap();
    let (_, _, other) = h.owner.claimed("two", &second).unwrap();
    assert!(other.contains(&chapter));
    assert!(!other.contains(&format!("{:032x}", 101)));
    assert!(read.snapshot.same_body(other, &chapter));
    h.dispose("one", &first);
    assert_eq!(h.start("three", false).err(), Some(Code::LimitExceeded));
    let (_, _, remaining) = h.owner.claimed("two", &second).unwrap();
    assert!(remaining.read(&chapter).is_ok());
    h.dispose("two", &second);
    assert!(!pool.idle());
    assert_eq!(
        h.owner.deliver(read, Ok(vec![]), h.now),
        Err(Code::Cancelled)
    );
    assert!(pool.idle());
}
