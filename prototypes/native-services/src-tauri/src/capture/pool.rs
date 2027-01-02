use super::{data::RETAINED_LIMIT as RETAINED, Code, Lease, Result};
use std::sync::Arc;
use std::sync::{Mutex, Weak};

#[derive(Clone, Default)]
pub(super) struct Pool(Arc<Mutex<Vec<Entry>>>);

struct Entry {
    key: Arc<()>,
    reader: Lease,
    editor: Weak<()>,
    staged: usize,
    retained: usize,
}

// Setup and its worker share one reservation. After claim the last snapshot
// reference (including a stopped read) releases it, even if the owner is gone.
pub(super) struct Charge {
    pool: Pool,
    key: Arc<()>,
}

impl Pool {
    pub(super) fn idle(&self) -> bool {
        self.0.lock().unwrap().is_empty()
    }

    pub(super) fn reserve(&self, reader: &Lease, editor: &Weak<()>) -> Result<Arc<Charge>> {
        let mut entries = self.0.lock().unwrap();
        let activation = entries
            .iter()
            .filter(|e| reader.same_activation(&e.reader))
            .count();
        let window = entries
            .iter()
            .filter(|e| reader.same_window(&e.reader))
            .count();
        if activation >= 2 || window >= 4 || entries.len() >= 8 {
            return Err(Code::LimitExceeded);
        }
        let key = Arc::new(());
        entries.push(Entry {
            key: key.clone(),
            reader: reader.clone(),
            editor: editor.clone(),
            staged: 0,
            retained: 0,
        });
        Ok(Arc::new(Charge {
            pool: self.clone(),
            key,
        }))
    }
}

impl Charge {
    // Recount at most eight reservations under one lock. Never hold it while
    // allocating a stream, parsing input or encoding the description.
    fn update(&self, change: impl FnOnce(&mut Entry)) -> Result<()> {
        let mut entries = self.pool.0.lock().unwrap();
        let index = entries
            .iter()
            .position(|e| Arc::ptr_eq(&e.key, &self.key))
            .unwrap();
        let current = &entries[index];
        let mut activation = 0;
        let mut window = 0;
        let mut process = 0;
        let mut staged_window = 0;
        let mut staged_process = 0;
        for (i, entry) in entries.iter().enumerate() {
            if i == index {
                continue;
            }
            process += entry.retained;
            staged_process += entry.staged;
            if current.reader.same_activation(&entry.reader) {
                activation += entry.retained;
            }
            if current.reader.same_window(&entry.reader) {
                window += entry.retained;
            }
            if current.editor.ptr_eq(&entry.editor) {
                staged_window += entry.staged;
            }
        }
        let current = &mut entries[index];
        let previous = (current.staged, current.retained);
        change(current);
        if activation + current.retained > RETAINED
            || window + current.retained > 2 * RETAINED
            || process + current.retained > 4 * RETAINED
            || staged_window + current.staged > 8 * 1024 * 1024
            || staged_process + current.staged > 16 * 1024 * 1024
        {
            (current.staged, current.retained) = previous;
            return Err(Code::LimitExceeded);
        }
        Ok(())
    }

    pub(super) fn stage(&self, bytes: usize) -> Result<()> {
        self.update(|entry| entry.staged = bytes)
    }

    pub(super) fn retain(&self, bytes: usize) -> Result<()> {
        self.update(|entry| entry.retained = bytes)
    }
}

impl Drop for Charge {
    fn drop(&mut self) {
        let mut entries = self.pool.0.lock().unwrap();
        entries.retain(|e| !Arc::ptr_eq(&e.key, &self.key));
    }
}
