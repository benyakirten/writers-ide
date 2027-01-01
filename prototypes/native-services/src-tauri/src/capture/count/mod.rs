//! One private refresh and delivery lane for the isolated word-count fixture.
mod benchmark;
mod pass;
mod runtime;
pub(super) use runtime::{Delivery, DiagnosticState, Runtime};
#[cfg(test)]
mod tests;
mod wire;
pub(super) mod writer;

use super::{data, measurement::Trial, token, Code, Gate, Lease, Reader, Result};
use benchmark::Benchmark;
use pass::{Pass, Phase};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
use wire::{Counter, Display, Mode, Outcome};

const ACK: Duration = Duration::from_secs(2);

enum Effect {
    Ack,
    Begun(Value),
    Deliver(Value, oneshot::Receiver<Result<()>>),
}

// One instance belongs to a fixed editor and consumer document pair. A new
// opening or replacement document gets a new instance, never a reset lane.
#[derive(Default)]
struct Lane {
    display: bool,
    lease: Option<Lease>,
    pending: Vec<Mode>,
    outstanding: Option<(String, Instant)>,
    pass: Option<Pass>,
    stopped: Option<Code>,
}

impl Lane {
    fn stop(&mut self, code: Code) {
        self.stopped.get_or_insert(code);
        self.pending.clear();
        self.outstanding = None;
        self.lease = None;
        if let Some(Pass {
            phase: Phase::Sent { reply, .. },
            ..
        }) = self.pass.take()
        {
            let _ = reply.send(Err(code));
        }
    }

    fn poll(&mut self, now: Instant) -> Result<()> {
        if let Some(code) = self.stopped {
            return Err(code);
        }
        if self
            .lease
            .as_ref()
            .is_some_and(|lease| lease.gate(now) != Ok(Gate::Confirmed))
        {
            self.stop(Code::Revoked);
            return Err(Code::Revoked);
        }
        if self
            .outstanding
            .as_ref()
            .is_some_and(|(_, until)| now >= *until)
        {
            self.stop(Code::DeadlineExceeded);
            return Err(Code::DeadlineExceeded);
        }
        if let Some(pass) = &self.pass {
            if now >= pass.until {
                if matches!(pass.phase, Phase::Sent { .. }) {
                    self.stop(Code::DeadlineExceeded);
                } else {
                    self.pass = None;
                }
                return Err(Code::DeadlineExceeded);
            }
        }
        Ok(())
    }

    fn current(&mut self, now: Instant) -> Result<&mut Pass> {
        self.poll(now)?;
        self.pass.as_mut().ok_or(Code::InvalidInput)
    }

    fn dirty(&mut self, mode: Mode) {
        if !self.pending.contains(&mode) {
            if mode == Mode::Live {
                self.pending.insert(0, mode);
            } else {
                self.pending.push(mode);
            }
        }
    }

    fn hint(&mut self, now: Instant) -> Result<Option<Value>> {
        self.poll(now)?;
        if self.lease.is_none() || self.pending.is_empty() || self.outstanding.is_some() {
            return Ok(None);
        }
        let id = token()?;
        let message = json!({"v":1,"deliveryId":id,"modes":self.pending});
        self.pending.clear();
        self.outstanding = Some((id, now + ACK));
        Ok(Some(message))
    }

    #[cfg(test)]
    fn display(&mut self, op: Display, now: Instant) -> Result<()> {
        self.handle_display(op, now, None, 0)
    }

    fn handle_display(
        &mut self,
        op: Display,
        now: Instant,
        mut measure: Option<&mut Benchmark>,
        mutations: usize,
    ) -> Result<()> {
        self.poll(now)?;
        let refresh = measure.as_ref().is_none_or(|m| m.trial == Trial::Active);
        match op {
            Display::Bind {} if !self.display => self.display = true,
            Display::Dirty { modes } if self.display => {
                if refresh {
                    for mode in modes {
                        if let Some(benchmark) = measure.as_deref_mut() {
                            let cause = if mode == Mode::Live {
                                "edit"
                            } else {
                                "confirmation"
                            };
                            benchmark.refresh(mode, cause);
                        }
                        self.dirty(mode);
                    }
                }
            }
            Display::Received {
                delivery_id,
                pass_id,
                outcome,
            } => {
                let pass = self.current(now)?;
                if pass.id != pass_id
                    || !matches!(&pass.phase, Phase::Sent {delivery,..} if delivery == &delivery_id)
                {
                    return Err(Code::InvalidInput);
                }
                let stale = matches!(outcome, Outcome::Stale);
                if let Some(measure) = measure {
                    if let Err(code) = measure.receipt(stale, mutations) {
                        self.stop(code);
                        return Err(code);
                    }
                }
                let pass = self.pass.take().unwrap();
                let Phase::Sent { reply, .. } = pass.phase else {
                    unreachable!()
                };
                if stale && refresh {
                    self.dirty(pass.mode);
                }
                let _ = reply.send(Ok(()));
            }
            _ => return Err(Code::InvalidInput),
        }
        Ok(())
    }

    #[cfg(test)]
    fn counter(
        &mut self,
        reader: &mut Reader,
        credential: &str,
        op: Counter,
        now: Instant,
    ) -> Result<Effect> {
        self.handle_counter(reader, credential, op, now, None)
    }

    fn handle_counter(
        &mut self,
        reader: &mut Reader,
        credential: &str,
        op: Counter,
        now: Instant,
        measure: Option<&mut Benchmark>,
    ) -> Result<Effect> {
        self.poll(now)?;
        let lease = reader.lease(credential, now)?;
        if matches!(op, Counter::Bind {}) {
            if !self.display || self.lease.is_some() {
                return Err(Code::InvalidInput);
            }
            self.lease = Some(lease);
            if let Some(idle) = measure.filter(|m| m.trial == Trial::Idle) {
                idle.start();
            } else {
                self.pending = vec![Mode::Live, Mode::Recorded];
            }
            return Ok(Effect::Ack);
        }
        if !self
            .lease
            .as_ref()
            .is_some_and(|bound| bound.same_activation(&lease))
        {
            return Err(Code::Revoked);
        }
        match op {
            Counter::Bind {} => unreachable!(),
            Counter::Scheduled { delivery_id } => {
                if self
                    .outstanding
                    .as_ref()
                    .is_none_or(|(id, _)| *id != delivery_id)
                {
                    return Err(Code::InvalidInput);
                }
                self.outstanding = None;
            }
            Counter::Begin {
                request_id,
                freshness,
            } => {
                if self.pass.is_some() {
                    return Err(Code::LimitExceeded);
                }
                let pass = Pass::reserve(request_id, freshness, now)?;
                if let Some(benchmark) = measure {
                    benchmark.begin(freshness)?;
                }
                let reply = json!({"v":1,"result":{"passId":pass.id}});
                self.pass = Some(pass);
                return Ok(Effect::Begun(reply));
            }
            Counter::Complete { pass_id, total } => {
                let effect = self.current(now)?.send(&pass_id, total, now)?;
                if let Some(measure) = measure {
                    if let Err(code) = measure.total(total) {
                        self.stop(code);
                        return Err(code);
                    }
                }
                return Ok(effect);
            }
            Counter::Abandon { pass_id } => {
                if let Some(pass) = &self.pass {
                    if pass.id == pass_id {
                        if matches!(pass.phase, Phase::Sent { .. }) {
                            self.stop(Code::Cancelled);
                        } else {
                            if let Some(measure) = measure {
                                measure.abandon()?;
                            }
                            self.pass = None;
                        }
                    }
                }
            }
        }
        Ok(Effect::Ack)
    }
}
