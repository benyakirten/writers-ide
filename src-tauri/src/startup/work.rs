//! Owned native work for the opt-in Linux exit verification.
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Counts {
    closed: bool,
    entered: usize,
}

#[derive(Default)]
pub(super) struct WorkGate(Arc<Mutex<Counts>>);

pub(super) type Ticket = Arc<Work>;

pub(super) struct Work(Arc<Mutex<Counts>>);

impl WorkGate {
    pub(super) fn enter(&self) -> Option<Ticket> {
        let mut counts = self.0.lock().expect("native work serialization");
        if counts.closed {
            return None;
        }
        counts.entered += 1;
        Some(Arc::new(Work(self.0.clone())))
    }

    pub(super) fn close(&self) -> bool {
        let mut counts = self.0.lock().expect("native work serialization");
        !std::mem::replace(&mut counts.closed, true)
    }

    pub(super) fn settled(&self) -> bool {
        let counts = self.0.lock().expect("native work serialization");
        counts.closed && counts.entered == 0
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        self.0.lock().expect("native work serialization").entered -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::WorkGate;

    #[test]
    fn host_completion_does_not_settle_its_own_call_or_other_entered_work() {
        let gate = WorkGate::default();
        assert!(!gate.settled());
        let command = gate.enter().unwrap();
        let callback = command.clone();
        let other = gate.enter().unwrap();
        assert!(gate.close());
        assert!(!gate.close());
        assert!(gate.enter().is_none());
        drop(callback);
        assert!(!gate.settled());
        drop(command);
        assert!(!gate.settled());
        drop(other);
        assert!(gate.settled());
    }

    #[test]
    fn cancelling_the_command_wait_does_not_settle_queued_native_work() {
        let gate = WorkGate::default();
        let command = gate.enter().unwrap();
        let queued = command.clone();
        assert!(gate.close());
        drop(command);
        assert!(!gate.settled());
        drop(queued);
        assert!(gate.settled());
    }
}
