use super::{
    model::{encoded, Revision},
    Access, Code, Host, Mode, Reservation, Work,
};
use serde::Serialize;
use std::{
    collections::{BTreeSet, HashMap},
    rc::Rc,
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Change {
    pub version: String,
    pub outline_changed: bool,
    pub changed_chapter_ids: Option<BTreeSet<String>>,
}

impl Change {
    pub fn full() -> Self {
        Self {
            version: String::new(),
            outline_changed: true,
            changed_chapter_ids: None,
        }
    }

    pub fn body(id: &str) -> Self {
        Self {
            version: String::new(),
            outline_changed: false,
            changed_chapter_ids: Some(BTreeSet::from([id.to_owned()])),
        }
    }

    pub fn between(old: &Revision, new: &Revision) -> Self {
        let mut remaining: HashMap<_, _> = old
            .chapters
            .iter()
            .map(|c| (&c.summary.id, &c.summary))
            .collect();
        let mut ids = BTreeSet::new();
        let mut outline = old.title != new.title || old.chapters.len() != new.chapters.len();
        for (index, chapter) in new.chapters.iter().enumerate() {
            let summary = &chapter.summary;
            let prior = remaining.remove(&summary.id);
            outline |= old
                .chapters
                .get(index)
                .is_none_or(|c| c.summary.id != summary.id || c.summary.title != summary.title);
            if prior.is_none_or(|s| s.content_version != summary.content_version) {
                ids.insert(summary.id.clone());
            }
        }
        ids.extend(remaining.into_keys().cloned());
        Self {
            version: String::new(),
            outline_changed: outline,
            changed_chapter_ids: Some(ids),
        }
    }

    fn limit(&mut self) {
        if self
            .changed_chapter_ids
            .as_ref()
            .is_some_and(|ids| ids.len() > 256)
            || encoded(self) > 16 * 1024
        {
            self.changed_chapter_ids = None;
        }
    }

    fn combine(&mut self, newer: &Self) {
        self.version.clone_from(&newer.version);
        self.outline_changed |= newer.outline_changed;
        match (&mut self.changed_chapter_ids, &newer.changed_chapter_ids) {
            (Some(ids), Some(more)) => ids.extend(more.iter().cloned()),
            _ => self.changed_chapter_ids = None,
        }
        self.limit();
    }
}

#[derive(Clone)]
pub(super) struct Subscription(Rc<()>);

pub(super) struct Listener {
    pub access: Access,
    pub work: Work,
    key: Subscription,
    mode: Mode,
    outstanding: bool,
    pending: Option<Change>,
}

impl Host {
    pub fn notify(&mut self, mode: Mode, mut change: Change) {
        self.versions[mode as usize] += 1;
        change.version = self.version(mode);
        change.limit();
        self.poll();
        for listener in self.listeners.iter_mut().filter(|l| l.mode == mode) {
            if let Some(pending) = &mut listener.pending {
                pending.combine(&change);
            } else {
                listener.pending = Some(change.clone());
            }
        }
    }

    pub fn subscribe(
        &mut self,
        access: &Access,
        mode: Mode,
    ) -> Result<(Subscription, Change), Code> {
        self.poll();
        self.check(access)?;
        let work = self
            .requests
            .reserve(&access.lease, Reservation::Subscription, self.now)?;
        let key = Subscription(Rc::new(()));
        self.listeners.push(Listener {
            access: access.clone(),
            work: work.clone(),
            key: key.clone(),
            mode,
            outstanding: false,
            pending: None,
        });
        let mut initial = Change::full();
        initial.version = self.version(mode);
        self.elapse_setup();
        if let Err(code) = self.requests.established(&work, self.now) {
            self.unsubscribe(&key);
            return Err(code);
        }
        Ok((key, initial))
    }

    fn listener(&mut self, key: &Subscription) -> Result<&mut Listener, Code> {
        self.poll();
        self.listeners
            .iter_mut()
            .find(|l| Rc::ptr_eq(&l.key.0, &key.0))
            .ok_or(Code::Revoked)
    }

    pub fn take(&mut self, key: &Subscription) -> Result<Option<Change>, Code> {
        let listener = self.listener(key)?;
        if listener.outstanding {
            return Ok(None);
        }
        let next = listener.pending.take();
        listener.outstanding = next.is_some();
        Ok(next)
    }

    pub fn ack(&mut self, key: &Subscription) -> Result<(), Code> {
        let listener = self.listener(key)?;
        if !listener.outstanding {
            return Err(Code::InvalidInput);
        }
        listener.outstanding = false;
        Ok(())
    }

    pub fn unsubscribe(&mut self, key: &Subscription) {
        if let Some(index) = self
            .listeners
            .iter()
            .position(|l| Rc::ptr_eq(&l.key.0, &key.0))
        {
            let listener = self.listeners.swap_remove(index);
            let _ = self.requests.finish(&listener.work, self.now);
        }
    }
}
