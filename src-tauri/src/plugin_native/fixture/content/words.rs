//! Reference consumer. Each step yields after at most one chapter.
use super::{
    model::{Block, Summary},
    notices::Subscription,
    Access, Code, Host, Mode, Snapshot,
};
use std::collections::HashMap;

// Whitespace is a fixture rule, not a production language policy.
pub(super) fn count(body: &[Block]) -> usize {
    let mut total = 0;
    for block in body {
        let runs = match block {
            Block::Paragraph { runs } | Block::Heading { runs, .. } => runs,
            Block::PageBreak => continue,
        };
        let mut inside = false;
        for run in runs {
            for ch in run.text.chars() {
                let word = !ch.is_whitespace();
                if word && !inside {
                    total += 1;
                }
                inside = word;
            }
        }
    }
    total
}

type Cache = HashMap<String, (String, usize)>;

struct Pass {
    key: Snapshot,
    chapters: std::vec::IntoIter<Summary>,
    next: Cache,
    total: usize,
}

pub(super) struct Counter {
    access: Access,
    mode: Mode,
    subscription: Subscription,
    refresh: bool,
    cache: Cache,
    pass: Option<Pass>,
}

impl Counter {
    pub fn start(host: &mut Host, access: &Access, mode: Mode) -> Result<Self, Code> {
        let (subscription, initial) = host.subscribe(access, mode)?;
        Ok(Self {
            access: access.clone(),
            mode,
            subscription,
            refresh: initial.outline_changed,
            cache: Cache::new(),
            pass: None,
        })
    }

    pub fn refresh(&mut self) {
        self.refresh = true;
    }

    pub fn busy(&self) -> bool {
        self.refresh || self.pass.is_some()
    }

    fn release(&mut self, host: &mut Host) {
        if let Some(pass) = self.pass.take() {
            host.dispose(&pass.key);
        }
    }

    pub fn stop(&mut self, host: &mut Host) {
        self.release(host);
        host.unsubscribe(&self.subscription);
        self.cache.clear();
        self.refresh = false;
    }

    pub fn step(&mut self, host: &mut Host) -> Result<Option<usize>, Code> {
        let result = self.advance(host);
        if let Err(code) = result {
            self.release(host);
            self.refresh = false;
            if code == Code::Revoked {
                self.stop(host);
            }
        }
        result
    }

    fn advance(&mut self, host: &mut Host) -> Result<Option<usize>, Code> {
        if host.take(&self.subscription)?.is_some() {
            self.refresh();
            host.ack(&self.subscription)?;
        }
        if self.pass.is_none() && self.refresh {
            self.refresh = false;
            let key = host.capture(&self.access, self.mode)?;
            let chapters = host.summaries(&self.access, &key)?.into_iter();
            self.pass = Some(Pass {
                key,
                chapters,
                next: Cache::new(),
                total: 0,
            });
        }
        let Some(pass) = &mut self.pass else {
            return Ok(None);
        };
        host.slot(&self.access, &pass.key)?;
        if let Some(chapter) = pass.chapters.next() {
            let words = match self.cache.get(&chapter.id) {
                Some((version, n)) if *version == chapter.content_version => *n,
                _ => {
                    let body = host.read(&self.access, &pass.key, &chapter.id)?;
                    count(&body)
                }
            };
            pass.total += words;
            pass.next
                .insert(chapter.id, (chapter.content_version, words));
            return Ok(None);
        }
        // The serialized owner checks freshness at publication, even after a missed notice.
        let current = host.current_at_delivery(&self.access, &pass.key, self.mode)?;
        let total = pass.total;
        self.cache = std::mem::take(&mut pass.next);
        self.release(host);
        if !current {
            self.refresh();
            return Ok(None);
        }
        Ok(Some(total))
    }
}
