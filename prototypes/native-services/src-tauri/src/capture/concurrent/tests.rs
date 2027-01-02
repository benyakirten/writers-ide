use super::*;
use scheduler::Ticket;
use std::{future::Future, time::Duration};
use Client::*;
use Mode::*;

fn run(test: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(test);
}

fn reply(mut ticket: Ticket) -> Result<Vec<u8>> {
    ticket.reply.try_recv().unwrap()
}

fn text(ticket: Ticket) -> String {
    let result = fixture::parse(reply(ticket).unwrap());
    result["result"][0]["runs"][0]["text"]
        .as_str()
        .unwrap()
        .into()
}

impl Lab {
    async fn readers(count: usize, policy: Policy) -> (Self, [usize; 3]) {
        let mut lab = Self::new().await;
        lab.open(&Window::default(), count, policy);
        let readers =
            Client::ALL.map(|client| lab.turn(0).start(client, &Window::default()).unwrap());
        (lab, readers)
    }

    fn step(&mut self, index: usize) -> usize {
        let worker = self.turn(index).dispatch().unwrap();
        let reader = worker.reader();
        self.now += Duration::from_millis(1);
        let result = worker.run();
        self.turn(index).finish(result);
        reader
    }

    fn scan(&mut self, reader: usize, mode: Mode) -> Claim {
        let claim = self.turn(0).capture(reader, mode).unwrap();
        for chapter in 1..=self.books[0].chapters {
            let ticket = self.turn(0).submit(reader, &claim, chapter).unwrap();
            assert_eq!(self.step(0), reader);
            assert!(reply(ticket).is_ok());
        }
        self.turn(0).dispose(reader, &claim, true).unwrap();
        claim
    }
}

#[test]
fn scanner_backlog_cannot_buy_extra_turns_or_pass_a_writer() {
    run(async {
        for policy in [Policy::Fifo, Policy::Rotate] {
            let (mut lab, [a, b, c]) = Lab::readers(3, policy).await;
            let first = lab.turn(0).capture(a, Recorded).unwrap();
            let short = lab.turn(0).capture(b, Recorded).unwrap();
            let third = lab.turn(0).capture(c, Recorded).unwrap();
            let a1 = lab.turn(0).submit(a, &first, 1).unwrap();
            let running = lab.turn(0).dispatch().unwrap();
            let a2 = lab.turn(0).submit(a, &first, 2).unwrap();
            let b1 = lab.turn(0).submit(b, &short, 3).unwrap();
            let c1 = lab.turn(0).submit(c, &third, 1).unwrap();
            lab.turn(0).edit("replacement");
            lab.turn(0).record();
            lab.now += Duration::from_millis(2);
            lab.turn(0).finish(running.run());
            assert!(lab.turn(0).dispatch().is_none());
            assert_eq!(lab.requests.outstanding(), 3);
            lab.now += Duration::from_millis(5);
            lab.turn(0).confirm();
            lab.turn(0).navigate();
            assert!(lab.turn(0).dispatch().is_none());
            lab.turn(0).applied("after navigation");
            for _ in 0..3 {
                lab.step(0);
            }
            let metrics = &lab.books[0].queue.metrics;
            let expected = if policy == Policy::Fifo {
                [a, a, b, c]
            } else {
                [a, b, c, a]
            };
            assert_eq!(metrics.turns, expected);
            assert_eq!(metrics.wait, Duration::from_millis(24));
            assert_eq!(metrics.worker, Duration::from_millis(5));
            assert_eq!(text(a1), "Recorded 1");
            assert_eq!(text(a2), "Recorded 2");
            assert_eq!(text(b1), "Recorded 3");
            assert_eq!(text(c1), "Recorded 1");
            lab.shutdown().await;
        }
    });
}

#[test]
fn every_continuously_ready_activation_gets_one_of_three_turns() {
    run(async {
        let (mut lab, readers) = Lab::readers(3, Policy::Rotate).await;
        let claims = readers.map(|reader| lab.turn(0).capture(reader, Recorded).unwrap());
        let mut replies: Vec<_> = readers
            .iter()
            .zip(&claims)
            .map(|(&reader, claim)| lab.turn(0).submit(reader, claim, 1).unwrap())
            .collect();
        for round in 0..10 {
            for (i, &reader) in readers.iter().enumerate() {
                let worker = lab.turn(0).dispatch().unwrap();
                assert_eq!(worker.reader(), reader);
                let next = lab.turn(0).submit(reader, &claims[i], 1).unwrap();
                assert_eq!(lab.requests.outstanding(), 4);
                if round % 2 == 0 {
                    lab.turn(0).record();
                }
                lab.turn(0).finish(worker.run());
                if round % 2 == 0 {
                    assert!(lab.turn(0).dispatch().is_none());
                    lab.turn(0).confirm();
                }
                let previous = std::mem::replace(&mut replies[i], next);
                assert!(reply(previous).is_ok());
            }
        }
        for (reader, ticket) in readers.into_iter().zip(replies) {
            assert_eq!(lab.step(0), reader);
            assert!(reply(ticket).is_ok());
        }
        lab.shutdown().await;
    });
}

#[test]
fn hundred_chapter_scan_and_short_reads_progress_independently_of_a_stalled_listener() {
    run(async {
        let (mut lab, [a, b, c]) = Lab::readers(100, Policy::Rotate).await;
        let scanner = lab.turn(0).capture(a, Live).unwrap();
        let short = lab.turn(0).capture(b, Live).unwrap();
        let slow = lab.turn(0).subscribe(c, Live).unwrap();
        let initial = lab.turn(0).next(c, &slow).unwrap().unwrap();
        let buffered = lab.turn(0).take(c, &slow, &initial).unwrap();
        lab.turn(0).ack(c, &slow, &initial).unwrap();
        assert!(buffered.outline_changed);
        lab.turn(0).edit("new draft");
        let held = lab.turn(0).next(c, &slow).unwrap().unwrap();
        lab.turn(0).take(c, &slow, &held).unwrap();
        let mut words = 0;
        let mut repeated = 0;
        for n in 1..=100 {
            let one = lab.turn(0).submit(a, &scanner, n).unwrap();
            let two = lab.turn(0).submit(b, &short, 1).unwrap();
            assert_eq!(lab.step(0), a);
            assert_eq!(lab.step(0), b);
            words += text(one).split_whitespace().count();
            repeated += reply(two).unwrap().len();
            if n % 10 == 0 {
                lab.turn(0).edit("later draft");
            }
        }
        assert_eq!(words, 200);
        let metrics = &lab.books[0].queue.metrics;
        assert_eq!((metrics.reads, metrics.duplicates), (200, 100));
        assert_eq!(metrics.duplicate_bytes, repeated);
        assert!(metrics.bytes > repeated);
        assert_eq!(metrics.refused, 0);
        lab.turn(0).dispose(a, &scanner, true).unwrap();
        assert!(!lab.turn(0).publish(a, &scanner.attempt, words).unwrap());
        assert_eq!(lab.turn(0).next(c, &slow).unwrap(), None);
        lab.turn(0).ack(c, &slow, &held).unwrap();
        let latest = lab.turn(0).next(c, &slow).unwrap().unwrap();
        let combined = lab.turn(0).take(c, &slow, &latest).unwrap();
        assert_eq!(combined.version, 11);
        assert_eq!(combined.changed_chapter_ids.unwrap().len(), 1);
        lab.shutdown().await;
    });
}

#[test]
fn one_editor_exchange_per_opening_and_shared_window_refusal_are_independent_of_control() {
    run(async {
        let mut lab = Lab::new().await;
        let window = Window::default();
        lab.open(&window, 3, Policy::Rotate);
        let [a, b, c] = Client::ALL.map(|client| lab.turn(0).start(client, &window).unwrap());
        let stalled = lab.turn(0).begin_capture(a, "held", Live).unwrap();
        assert_eq!(
            lab.turn(0).capture(b, Recorded).err(),
            Some(Code::LimitExceeded)
        );
        let now = lab.now;
        lab.turn(0).book.owner.abort(&stalled.id, now);
        let first = lab.turn(0).capture(a, Recorded).unwrap();
        let second = lab.turn(0).capture(b, Recorded).unwrap();
        let third = lab.turn(0).capture(c, Recorded).unwrap();
        assert_eq!(lab.turn(0).submit(c, &first, 1).err(), Some(Code::Revoked));
        assert_eq!(lab.turn(0).submit(a, &first, 9).err(), Some(Code::NotFound));
        let one = lab.turn(0).submit(a, &first, 1).unwrap();
        let two = lab.turn(0).submit(b, &second, 1).unwrap();
        assert_eq!(
            lab.turn(0).submit(c, &third, 1).err(),
            Some(Code::LimitExceeded)
        );
        assert_eq!(lab.books[0].queue.metrics.refused, 1);
        lab.turn(0)
            .control(c, &two.request, Operation::Cancel)
            .unwrap();
        assert_eq!(lab.requests.outstanding(), 2);
        lab.turn(0)
            .control(b, &two.request, Operation::Cancel)
            .unwrap();
        assert_eq!(reply(two), Err(Code::Cancelled));
        let three = lab.turn(0).submit(c, &third, 1).unwrap();
        lab.turn(0).dispose(a, &first, false).unwrap();
        assert_eq!(reply(one), Err(Code::Cancelled));
        assert_eq!(lab.step(0), c);
        assert_eq!(text(three), "Recorded 1");
        lab.shutdown().await;
    });
}

#[test]
fn process_table_includes_other_openings_and_file_reads_while_a_writer_is_paused() {
    run(async {
        let (mut lab, [a, b, _]) = Lab::readers(3, Policy::Rotate).await;
        let next = lab.open(&Window::default(), 3, Policy::Rotate);
        let c = lab.turn(next).start(Scanner, &Window::default()).unwrap();
        let one = lab.turn(0).capture(a, Live).unwrap();
        let two = lab.turn(0).capture(b, Live).unwrap();
        let three = lab.turn(next).capture(c, Live).unwrap();
        assert_eq!(lab.turn(0).submit(c, &three, 1).err(), Some(Code::Revoked));
        let mut file = fixture::Start::new();
        let token = file.attach();
        file.send(file.confirm(&token)).unwrap();
        let request = fixture::request(&token, fixture::read());
        let work = lab
            .requests
            .admit(
                &mut file.activation,
                &file.document,
                file.opening.as_ref(),
                request,
                lab.now,
            )
            .unwrap();
        assert!(lab.requests.start(&work, lab.now).unwrap().is_some());
        lab.turn(0).record();
        let waiting = lab.turn(0).submit(a, &one, 1).unwrap();
        let cancelled = lab.turn(0).submit(b, &two, 1).unwrap();
        let free = lab.turn(next).submit(c, &three, 1).unwrap();
        assert_eq!(
            lab.turn(next).submit(c, &three, 2).err(),
            Some(Code::LimitExceeded)
        );
        assert!(lab.turn(0).dispatch().is_none());
        assert_eq!(lab.step(next), c);
        assert_eq!(text(free), "Recorded 1");
        lab.requests.finish(&work, lab.now).unwrap();
        lab.turn(0)
            .control(b, &cancelled.request, Operation::Cancel)
            .unwrap();
        assert_eq!(reply(cancelled), Err(Code::Cancelled));
        lab.now += Duration::from_secs(30);
        let later = lab.turn(next).submit(c, &three, 2).unwrap();
        assert_eq!(reply(waiting), Err(Code::DeadlineExceeded));
        assert_eq!(lab.requests.outstanding(), 1);
        lab.turn(0).confirm();
        assert!(lab.turn(0).dispatch().is_none());
        lab.step(next);
        assert_eq!(text(later), "Recorded 2");
        assert_eq!(lab.requests.outstanding(), 0);
        lab.shutdown().await;
    });
}

#[test]
fn provider_loss_revocation_and_close_drain_only_owned_work() {
    run(async {
        let (mut lab, [a, b, c]) = Lab::readers(3, Policy::Rotate).await;
        let one = lab.turn(0).capture(a, Live).unwrap();
        let two = lab.turn(0).capture(b, Live).unwrap();
        let first = lab.turn(0).submit(a, &one, 1).unwrap();
        let running = lab.turn(0).dispatch().unwrap();
        let second = lab.turn(0).submit(b, &two, 1).unwrap();
        let subscription = lab.turn(0).subscribe(c, Live).unwrap();
        let initial = lab.turn(0).next(c, &subscription).unwrap().unwrap();
        lab.group.disable_provider().await;
        lab.turn(0).poll();
        assert_eq!(lab.requests.outstanding(), 3);
        lab.turn(0).finish(running.run());
        assert_eq!(reply(first), Err(Code::Revoked));
        assert_eq!(lab.step(0), b);
        assert_eq!(text(second), "Recorded 1");
        assert_eq!(
            lab.turn(0).take(b, &subscription, &initial).err(),
            Some(Code::Revoked)
        );
        lab.group.deny(Listener).await;
        assert_eq!(
            lab.turn(0).take(c, &subscription, &initial).err(),
            Some(Code::Revoked)
        );
        let final_read = lab.turn(0).submit(b, &two, 1).unwrap();
        let worker = lab.turn(0).dispatch().unwrap();
        lab.turn(0).close();
        assert!(!lab.pool.idle());
        assert_eq!(lab.requests.outstanding(), 1);
        lab.turn(0).finish(worker.run());
        assert_eq!(reply(final_read), Err(Code::Revoked));
        assert!(lab.pool.idle());
        lab.shutdown().await;
    });
}

#[test]
fn display_checks_the_pinned_generation_even_without_any_notice() {
    run(async {
        let (mut lab, [a, b, _]) = Lab::readers(3, Policy::Rotate).await;
        let old = lab.scan(a, Live);
        lab.turn(0).edit("pending");
        assert_eq!(
            lab.turn(0).publish(b, &old.attempt, 6),
            Err(Code::InvalidInput)
        );
        assert!(!lab.turn(0).publish(a, &old.attempt, 6).unwrap());
        let live = lab.scan(a, Live);
        let recorded = lab.scan(b, Recorded);
        assert!(lab.turn(0).publish(a, &live.attempt, 5).unwrap());
        assert!(lab.turn(0).publish(b, &recorded.attempt, 6).unwrap());
        assert_eq!(
            lab.turn(0).publish(a, &live.attempt, 6),
            Err(Code::InvalidInput)
        );
        lab.turn(0).record();
        assert_eq!(lab.turn(0).shown(b, Recorded), None);
        assert_eq!(lab.turn(0).shown(a, Live), Some(5));
        lab.turn(0).confirm();
        assert_eq!(lab.turn(0).shown(a, Live), Some(5));
        assert_eq!(lab.turn(0).shown(b, Recorded), None);
        let fresh = lab.scan(b, Recorded);
        lab.turn(0).navigate();
        assert_eq!(lab.turn(0).shown(a, Live), None);
        lab.turn(0).applied("Recorded 3");
        lab.turn(0).navigate();
        lab.turn(0).applied("pending");
        assert!(!lab.turn(0).publish(b, &fresh.attempt, 5).unwrap());
        assert_eq!(lab.turn(0).shown(a, Live), None);
        lab.shutdown().await;
    });
}

#[test]
fn incomplete_cancelled_superseded_expired_and_revoked_passes_cannot_publish() {
    run(async {
        let (mut lab, [a, b, _]) = Lab::readers(3, Policy::Rotate).await;
        let partial = lab.turn(0).capture(a, Live).unwrap();
        assert_eq!(
            lab.turn(0).dispose(a, &partial, true),
            Err(Code::InvalidInput)
        );
        let failed = lab.turn(0).capture(a, Live).unwrap();
        let pending = lab.turn(0).submit(a, &failed, 1).unwrap();
        lab.turn(0)
            .control(a, &pending.request, Operation::Cancel)
            .unwrap();
        assert_eq!(reply(pending), Err(Code::Cancelled));
        assert_eq!(
            lab.turn(0).dispose(a, &failed, true),
            Err(Code::InvalidInput)
        );
        let old = lab.scan(a, Live);
        let current = lab.scan(a, Live);
        assert_eq!(
            lab.turn(0).publish(a, &old.attempt, 6),
            Err(Code::InvalidInput)
        );
        assert!(lab.turn(0).publish(a, &current.attempt, 6).unwrap());
        let delayed = lab.scan(b, Recorded);
        lab.now += Duration::from_secs(60);
        assert_eq!(
            lab.turn(0).publish(b, &delayed.attempt, 6),
            Err(Code::InvalidInput)
        );
        lab.turn(0).stop(a);
        assert_eq!(lab.turn(0).shown(a, Live), None);
        let reloaded = lab.turn(0).start(Scanner, &Window::default()).unwrap();
        assert_eq!(
            lab.turn(0).publish(reloaded, &current.attempt, 6),
            Err(Code::InvalidInput)
        );
        let pending = lab.scan(b, Recorded);
        lab.group.invalidate().await;
        assert_eq!(
            lab.turn(0).publish(b, &pending.attempt, 6),
            Err(Code::Revoked)
        );
        assert!(lab.books[0].clients.is_empty());
        lab.shutdown().await;
    });
}

#[test]
fn pending_replacement_remains_live_and_uncertain_history_blocks_only_new_captures() {
    run(async {
        let (mut lab, [a, b, _]) = Lab::readers(3, Policy::Rotate).await;
        lab.turn(0).edit("submitted");
        lab.turn(0).record();
        lab.turn(0).edit("later");
        lab.turn(0).confirm();
        let live = lab.turn(0).capture(a, Live).unwrap();
        let recorded = lab.turn(0).capture(b, Recorded).unwrap();
        lab.turn(0).record();
        lab.turn(0).uncertain();
        for mode in [Live, Recorded] {
            assert_eq!(lab.turn(0).capture(a, mode).err(), Some(Code::Unavailable));
        }
        for (reader, claim, expected) in [(a, &live, "later"), (b, &recorded, "submitted")] {
            let read = lab.turn(0).submit(reader, claim, 3).unwrap();
            lab.step(0);
            assert_eq!(text(read), expected);
        }
        lab.turn(0).close();
        let new = lab.open(&Window::default(), 3, Policy::Rotate);
        let fresh = lab.turn(new).start(Scanner, &Window::default()).unwrap();
        assert_eq!(
            lab.turn(new).submit(fresh, &live, 3).err(),
            Some(Code::Revoked)
        );
        let stalled = lab.turn(new).begin_capture(fresh, "stall", Live).unwrap();
        lab.turn(new).close();
        assert_eq!(stalled.ready.await.unwrap(), Err(Code::Revoked));
        lab.shutdown().await;
    });
}
