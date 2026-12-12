//! Payload accounting only, not a bound on allocator or framework overhead.
use std::cell::RefCell;
use std::rc::Rc;

use super::ProtocolError;

pub(crate) const PAYLOAD_LIMIT: usize = 1024 * 1024;
pub(crate) const CONTROL_RESERVE: usize = 224 * 1024;
pub(crate) const FULL_READ_EXTRA: usize = 64 * 1024;
pub(crate) const ORDINARY_CALLS: usize = 4;
pub(crate) const CONTROL_CALLS: usize = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Lane {
    Ordinary,
    Control,
}

/// Charge both representations while both are owned. A representation transfer
/// moves its reservation; it must not create a second token for the same bytes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Payload {
    pub encoded: usize,
    pub decoded: usize,
}

impl Payload {
    fn total(self) -> Result<usize, ProtocolError> {
        self.encoded
            .checked_add(self.decoded)
            .ok_or(ProtocolError::LimitExceeded)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Usage {
    pub ordinary: Payload,
    pub control: Payload,
    pub ordinary_calls: usize,
    pub control_calls: usize,
    pub full_read_calls: usize,
}

/// All handles share one ledger. No independently resettable counters escape.
#[derive(Clone, Default)]
pub(crate) struct Capacity(Rc<RefCell<Usage>>);

impl Capacity {
    pub(crate) fn usage(&self) -> Usage {
        *self.0.borrow()
    }

    pub(crate) fn reserve(
        &self,
        lane: Lane,
        payload: Payload,
    ) -> Result<Reservation, ProtocolError> {
        self.acquire(lane, payload, false, false)
    }

    /// Reserve a call slot and all of its owned representations atomically.
    /// Reserving a worst-case reply here avoids admitting undeliverable work.
    pub(crate) fn reserve_call(
        &self,
        lane: Lane,
        payload: Payload,
    ) -> Result<Reservation, ProtocolError> {
        self.acquire(lane, payload, true, false)
    }

    /// One of the eight control calls may retain a full status/result reply.
    /// The extra reservation follows the response until transport drops it.
    pub(crate) fn reserve_full_read_call(&self) -> Result<Reservation, ProtocolError> {
        let bytes = 8 * 1024 + FULL_READ_EXTRA / 2;
        self.acquire(
            Lane::Control,
            Payload {
                encoded: bytes,
                decoded: bytes,
            },
            true,
            true,
        )
    }

    fn acquire(
        &self,
        lane: Lane,
        payload: Payload,
        call: bool,
        full_read: bool,
    ) -> Result<Reservation, ProtocolError> {
        let bytes = payload.total()?;
        let mut usage = self.0.borrow_mut();
        let (calls, limit) = match lane {
            Lane::Ordinary => (usage.ordinary_calls, ORDINARY_CALLS),
            Lane::Control => (usage.control_calls, CONTROL_CALLS),
        };
        if (call && calls == limit) || (full_read && usage.full_read_calls != 0) {
            return Err(ProtocolError::Busy);
        }
        let ordinary = usage.ordinary.total()?;
        let control = usage.control.total()?;
        let total = ordinary + control;
        if bytes > PAYLOAD_LIMIT - total {
            return Err(ProtocolError::LimitExceeded);
        }
        if lane == Lane::Ordinary && bytes > PAYLOAD_LIMIT - CONTROL_RESERVE - ordinary {
            return Err(ProtocolError::LimitExceeded);
        }
        let charged = match lane {
            Lane::Ordinary => &mut usage.ordinary,
            Lane::Control => &mut usage.control,
        };
        charged.encoded += payload.encoded;
        charged.decoded += payload.decoded;
        if call {
            match lane {
                Lane::Ordinary => usage.ordinary_calls += 1,
                Lane::Control => usage.control_calls += 1,
            }
        }
        if full_read {
            usage.full_read_calls += 1;
        }
        Ok(Reservation {
            ledger: self.clone(),
            lane,
            payload,
            call,
            full_read,
        })
    }
}

/// Non-cloneable ownership token. Moving it transfers the charge; dropping it
/// releases exactly once. Forgetting it leaks capacity, never creates capacity.
#[must_use]
pub(crate) struct Reservation {
    ledger: Capacity,
    lane: Lane,
    payload: Payload,
    call: bool,
    full_read: bool,
}

impl Reservation {
    pub(crate) fn lane(&self) -> Lane {
        self.lane
    }

    pub(crate) fn is_full_read(&self) -> bool {
        self.full_read
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut usage = self.ledger.0.borrow_mut();
        let charged = match self.lane {
            Lane::Ordinary => &mut usage.ordinary,
            Lane::Control => &mut usage.control,
        };
        charged.encoded -= self.payload.encoded;
        charged.decoded -= self.payload.decoded;
        if self.full_read {
            usage.full_read_calls -= 1;
        }
        if self.call {
            match self.lane {
                Lane::Ordinary => usage.ordinary_calls -= 1,
                Lane::Control => usage.control_calls -= 1,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(encoded: usize, decoded: usize) -> Payload {
        Payload { encoded, decoded }
    }

    #[test]
    fn ordinary_cannot_borrow_protected_bytes() {
        let capacity = Capacity::default();
        let ordinary = capacity
            .reserve(Lane::Ordinary, bytes(PAYLOAD_LIMIT - CONTROL_RESERVE, 0))
            .unwrap();
        assert!(matches!(
            capacity.reserve(Lane::Ordinary, bytes(0, 1)),
            Err(ProtocolError::LimitExceeded)
        ));
        let control = capacity
            .reserve(Lane::Control, bytes(0, CONTROL_RESERVE))
            .unwrap();
        assert!(capacity.reserve(Lane::Control, bytes(1, 0)).is_err());
        drop(ordinary);
        assert_eq!(capacity.usage().control.decoded, CONTROL_RESERVE);
        drop(control);
        assert_eq!(capacity.usage(), Usage::default());
    }

    #[test]
    fn control_also_obeys_aggregate_limit() {
        let capacity = Capacity::default();
        let _control = capacity
            .reserve(Lane::Control, bytes(PAYLOAD_LIMIT, 0))
            .unwrap();
        assert!(capacity.reserve(Lane::Ordinary, bytes(1, 0)).is_err());
        assert!(capacity.reserve(Lane::Control, bytes(0, 1)).is_err());
    }

    #[test]
    fn representations_are_separately_charged_and_overflow_is_atomic() {
        let capacity = Capacity::default();
        let reservation = capacity.reserve(Lane::Ordinary, bytes(17, 29)).unwrap();
        assert_eq!(capacity.usage().ordinary, bytes(17, 29));
        let before = capacity.usage();
        assert!(capacity
            .reserve_call(Lane::Control, bytes(usize::MAX, 1))
            .is_err());
        assert_eq!(capacity.usage(), before);
        let transferred = reservation;
        drop(transferred);
        assert_eq!(capacity.usage(), Usage::default());
    }

    #[test]
    fn independent_call_lanes_and_failed_reservation_release_nothing() {
        let capacity = Capacity::default();
        let ordinary: Vec<_> = (0..ORDINARY_CALLS)
            .map(|_| capacity.reserve_call(Lane::Ordinary, bytes(1, 1)).unwrap())
            .collect();
        assert!(matches!(
            capacity.reserve_call(Lane::Ordinary, bytes(1, 1)),
            Err(ProtocolError::Busy)
        ));
        let mut control: Vec<_> = (0..CONTROL_CALLS)
            .map(|_| capacity.reserve_call(Lane::Control, bytes(1, 1)).unwrap())
            .collect();
        let before = capacity.usage();
        assert!(matches!(
            capacity.reserve_call(Lane::Control, bytes(1, 1)),
            Err(ProtocolError::Busy)
        ));
        assert_eq!(capacity.usage(), before);
        control.pop();
        let replacement = capacity.reserve_call(Lane::Control, bytes(2, 2)).unwrap();
        drop((ordinary, control, replacement));
        assert_eq!(capacity.usage(), Usage::default());
    }

    #[test]
    fn full_read_slot_is_shared_and_released_with_its_delivery() {
        let capacity = Capacity::default();
        let full = capacity.reserve_full_read_call().unwrap();
        assert!(full.is_full_read());
        assert_eq!(full.lane(), Lane::Control);
        assert_eq!(capacity.usage().full_read_calls, 1);
        assert_eq!(capacity.usage().control, bytes(40 * 1024, 40 * 1024));
        let usage = capacity.usage();
        assert!(matches!(
            capacity.reserve_full_read_call(),
            Err(ProtocolError::Busy)
        ));
        assert_eq!(capacity.usage(), usage);
        let small: Vec<_> = (0..7)
            .map(|_| {
                capacity
                    .reserve_call(Lane::Control, bytes(8 * 1024, 8 * 1024))
                    .unwrap()
            })
            .collect();
        assert_eq!(capacity.usage().control_calls, CONTROL_CALLS);
        let delivery = full;
        drop(delivery);
        let next = capacity.reserve_full_read_call().unwrap();
        drop((next, small));
        assert_eq!(capacity.usage(), Usage::default());
    }

    #[test]
    fn full_read_and_small_controls_fit_when_ordinary_capacity_is_full() {
        let capacity = Capacity::default();
        let ordinary = capacity
            .reserve(Lane::Ordinary, bytes(PAYLOAD_LIMIT - CONTROL_RESERVE, 0))
            .unwrap();
        let full = capacity.reserve_full_read_call().unwrap();
        let small: Vec<_> = (0..7)
            .map(|_| {
                capacity
                    .reserve_call(Lane::Control, bytes(8 * 1024, 8 * 1024))
                    .unwrap()
            })
            .collect();
        let terminal = capacity
            .reserve(Lane::Control, bytes(16 * 1024, 16 * 1024))
            .unwrap();
        let usage = capacity.usage();
        assert_eq!(
            usage.ordinary.total().unwrap() + usage.control.total().unwrap(),
            PAYLOAD_LIMIT
        );
        assert_eq!(usage.control.total().unwrap(), CONTROL_RESERVE);
        drop((ordinary, full, small, terminal));
        assert_eq!(capacity.usage(), Usage::default());
    }

    #[test]
    fn failed_full_read_reservation_does_not_consume_a_slot() {
        let capacity = Capacity::default();
        let held = capacity
            .reserve(Lane::Control, bytes(PAYLOAD_LIMIT - 1, 0))
            .unwrap();
        let usage = capacity.usage();
        assert!(matches!(
            capacity.reserve_full_read_call(),
            Err(ProtocolError::LimitExceeded)
        ));
        assert_eq!(capacity.usage(), usage);
        drop(held);
        let full = capacity.reserve_full_read_call().unwrap();
        drop(full);
        assert_eq!(capacity.usage(), Usage::default());
    }

    #[test]
    fn approved_simultaneous_reservations_fit() {
        let capacity = Capacity::default();
        let mut held = Vec::new();
        for _ in 0..4 {
            held.push(
                capacity
                    .reserve_call(Lane::Ordinary, bytes(48 * 1024, 48 * 1024))
                    .unwrap(),
            );
        }
        held.push(capacity.reserve_full_read_call().unwrap());
        for _ in 0..7 {
            held.push(
                capacity
                    .reserve_call(Lane::Control, bytes(8 * 1024, 8 * 1024))
                    .unwrap(),
            );
        }
        // Receipts, review, captures, status/execution and ownership: 368 KiB.
        for kib in [128, 32, 64, 128, 16] {
            held.push(
                capacity
                    .reserve(Lane::Ordinary, bytes(kib * 1024, 0))
                    .unwrap(),
            );
        }
        held.push(
            capacity
                .reserve(Lane::Control, bytes(32 * 1024, 0))
                .unwrap(),
        );
        let usage = capacity.usage();
        assert_eq!(
            usage.ordinary.total().unwrap() + usage.control.total().unwrap(),
            976 * 1024
        );
        assert_eq!(usage.control.total().unwrap(), CONTROL_RESERVE);
        drop(held);
        assert_eq!(capacity.usage(), Usage::default());
    }
}
