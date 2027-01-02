pub(super) mod authored;
mod frame;
pub(super) mod manuscript;
#[cfg(test)]
mod tests;

#[cfg(test)]
use super::pool::Charge;
use crate::plugin_native::wire::Code;
use authored::Chapter;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, io, sync::Arc};

const PLAN_LIMIT: usize = 2 * 1024 * 1024;
const BODY_LIMIT: usize = 8 * 1024 * 1024;
pub(super) const RETAINED_LIMIT: usize = 16 * 1024 * 1024;
const TITLE: &str = "Manuscript";
type Bodies = HashMap<String, Arc<[u8]>>;

#[derive(Clone)]
pub(super) struct Baseline {
    chapters: Vec<Chapter>,
    bodies: Bodies,
    scope: Option<[u8; 16]>,
    git: Option<crate::local_project::Pin>,
    edits: HashMap<String, Vec<u8>>,
}

impl Default for Baseline {
    fn default() -> Self {
        Self::generated(3)
    }
}

impl Baseline {
    pub(super) fn generated(count: usize) -> Self {
        let mut chapters = Vec::new();
        let mut bodies = Bodies::new();
        for n in 1..=count {
            let id = format!("{n:032x}");
            let body = authored::generated(format!("Recorded {n}"));
            bodies.insert(id.clone(), body.into());
            chapters.push(Chapter {
                id,
                title: format!("Chapter {n}"),
            });
        }
        let mut scope = [0; 16];
        let scope = getrandom::fill(&mut scope).ok().map(|()| scope);
        Self {
            chapters,
            bodies,
            scope,
            git: None,
            edits: HashMap::new(),
        }
    }

    pub(super) fn pinned(pin: crate::local_project::Pin) -> Result<Self, Code> {
        let chapters = pin.chapters().map_err(|_| Code::Unavailable)?;
        Ok(Self {
            chapters,
            bodies: HashMap::new(),
            scope: Some(pin.scope),
            git: Some(pin),
            edits: HashMap::new(),
        })
    }

    #[cfg(test)]
    pub(super) fn advance(&mut self) {
        self.record_generated("Revised 3");
    }

    #[cfg(test)]
    pub(super) fn record_generated(&mut self, text: &str) {
        let body = authored::generated(text.into());
        self.bodies.insert(self.chapters[2].id.clone(), body.into());
    }
}

pub(super) struct Upload {
    pin: Baseline,
    live: bool,
    limit: usize,
    stream: frame::Stream,
    next: u16,
    targets: Vec<usize>,
    supplied_outline: bool,
    pending: usize,
    outline_bytes: usize,
    failed: bool,
    #[cfg(test)]
    reservation: Option<Arc<Charge>>,
}

impl Upload {
    pub(super) fn new(baseline: Baseline, live: bool, retained_limit: usize) -> Self {
        Self {
            pin: baseline,
            live,
            limit: retained_limit.min(RETAINED_LIMIT),
            stream: frame::Stream::default(),
            next: 0,
            targets: Vec::new(),
            supplied_outline: false,
            pending: 0,
            outline_bytes: 0,
            failed: false,
            #[cfg(test)]
            reservation: None,
        }
    }

    #[cfg(test)]
    pub(super) fn charged(mut self, reservation: Arc<Charge>) -> Result<Self, Code> {
        if !self.live {
            let size = reserve_outline(&self.pin.chapters, "recorded", self.limit)?;
            reservation.retain(size)?;
        }
        self.reservation = Some(reservation);
        Ok(self)
    }

    pub(super) fn staged_bytes(&self) -> usize {
        self.stream.reserved()
    }

    pub(super) fn frame(&mut self, attempt: &[u8; 16], bytes: &[u8]) -> Result<(u16, usize), Code> {
        // A late frame for another attempt must not poison the current one.
        if bytes.get(2..18).is_some_and(|id| id != attempt) {
            return Err(Code::InvalidInput);
        }
        if self.failed {
            return Err(Code::InvalidInput);
        }
        let result = self.accept(attempt, bytes);
        if result.is_err() {
            self.failed = true;
            self.stream = frame::Stream::default();
            self.pin.bodies.clear();
            self.pin.chapters.clear();
        }
        result
    }

    fn accept(&mut self, attempt: &[u8; 16], bytes: &[u8]) -> Result<(u16, usize), Code> {
        let stream = self.next;
        if !self.live || usize::from(stream) > self.targets.len() {
            return Err(Code::InvalidInput);
        }
        let (offset, complete) = self.stream.push(
            attempt,
            stream,
            bytes,
            #[cfg(test)]
            self.reservation.as_deref(),
        )?;
        if let Some(input) = complete {
            if stream == 0 {
                let (chapters, targets, supplied) = authored::plan(&input, &self.pin.chapters)?;
                self.supplied_outline = supplied;
                self.outline_bytes = reserve_outline(&chapters, "live", self.limit)?;
                #[cfg(test)]
                if let Some(charge) = &self.reservation {
                    charge.retain(self.outline_bytes)?;
                }
                self.pin
                    .bodies
                    .retain(|id, _| chapters.iter().any(|c| c.id == *id));
                self.pin.chapters = chapters;
                self.targets = targets;
            } else {
                let index = self.targets[usize::from(stream) - 1];
                let id = &self.pin.chapters[index].id;
                let reply = authored::body(&input)?;
                if self.pin.git.is_some() {
                    let identity = crate::local_project::pending_identity(&input)
                        .map_err(|_| Code::InvalidInput)?;
                    self.pin.edits.insert(id.clone(), identity);
                }
                if self.pin.bodies.get(id).map(AsRef::as_ref) != Some(reply.as_slice()) {
                    self.pending += reply.len();
                    if self.pending > self.limit - self.outline_bytes {
                        return Err(Code::LimitExceeded);
                    }
                    #[cfg(test)]
                    if let Some(charge) = &self.reservation {
                        charge.retain(self.outline_bytes + self.pending)?;
                    }
                    self.pin.bodies.insert(id.clone(), reply.into());
                }
            }
            #[cfg(test)]
            if let Some(charge) = &self.reservation {
                drop(input);
                charge.stage(0)?;
            }
            self.next += 1;
        }
        Ok((stream, offset))
    }

    pub(super) fn finish(self, snapshot_id: &str) -> Result<(Snapshot, Vec<u8>), Code> {
        let expected = if self.live { self.targets.len() + 1 } else { 0 };
        if self.failed
            || self.staged_bytes() != 0
            || usize::from(self.next) != expected
            || !authored::valid_id(snapshot_id)
        {
            return Err(Code::InvalidInput);
        }
        let freshness = if self.live { "live" } else { "recorded" };
        let scope = self.pin.scope.ok_or(Code::Unavailable)?;
        let seed = Sha256::new().chain_update(scope).chain_update(freshness);
        let mut version = seed.clone().chain_update(TITLE);
        let mut chapters = Vec::with_capacity(self.pin.chapters.len());
        for chapter in &self.pin.chapters {
            let body = self.pin.bodies.get(&chapter.id).map(AsRef::as_ref);
            // For Git captures, use the recording encoder's identity for edits and
            // the pinned tree for everything else. Setup never reads a Git body.
            let body = match &self.pin.git {
                Some(pin) => self
                    .pin
                    .edits
                    .get(&chapter.id)
                    .map(Vec::as_slice)
                    .or_else(|| pin.identity(&chapter.id)),
                None => body,
            };
            let body = body.ok_or(Code::InvalidInput)?;
            let digest = seed
                .clone()
                .chain_update(&chapter.id)
                .chain_update(body)
                .finalize();
            version.update((chapter.title.len() as u32).to_be_bytes());
            version.update(&chapter.title);
            version.update(digest);
            chapters.push(Summary {
                id: &chapter.id,
                title: &chapter.title,
                content_version: format!("{digest:x}"),
            });
        }
        let description = Description {
            snapshot_id,
            freshness,
            version: format!("{:x}", version.finalize()),
            title: TITLE,
            chapters,
        };
        let bytes = encode(&description, PLAN_LIMIT.min(self.limit - self.pending))?;
        let snapshot = Snapshot {
            git: self.pin.git.map(|pin| GitSnapshot {
                pin,
                members: self.pin.chapters.iter().map(|c| c.id.clone()).collect(),
                reader: Default::default(),
                supplied_outline: self.supplied_outline,
                outline: self.pin.chapters,
            }),
            bodies: self.pin.bodies,
            charge: self.pending + bytes.len(),
            #[cfg(test)]
            _reservation: self.reservation,
        };
        Ok((snapshot, bytes))
    }
}

// Created only for a claimed word-count snapshot. Holding the sample through
// asynchronous destruction also makes the fixture drain wait for cleanup.
struct PrivateReader {
    sample: Arc<crate::local_project::Sample>,
    storage: std::sync::Mutex<Option<crate::local_project::ReadPass>>,
    metrics: std::sync::OnceLock<crate::local_project::ReadMetrics>,
}

impl PrivateReader {
    fn release(&self) {
        // A worker still reading owns the copy until it returns. Never wait for
        // it under the host lock. The last snapshot reference also runs Drop.
        let Ok(mut slot) = self.storage.try_lock() else {
            return;
        };
        if let Some(storage) = slot.take() {
            let cleanup = storage.release();
            let sample = self.sample.clone();
            tauri::async_runtime::spawn_blocking(move || {
                cleanup();
                drop(sample);
            });
        }
    }
}

impl Drop for PrivateReader {
    fn drop(&mut self) {
        self.storage.clear_poison();
        self.release();
    }
}

struct GitSnapshot {
    reader: std::sync::OnceLock<PrivateReader>,
    pin: crate::local_project::Pin,
    members: std::collections::HashSet<String>,
    supplied_outline: bool,
    outline: Vec<Chapter>,
}

pub(super) struct Snapshot {
    git: Option<GitSnapshot>,
    bodies: Bodies,
    charge: usize,
    #[cfg(test)]
    _reservation: Option<Arc<Charge>>,
}
impl Snapshot {
    #[cfg(test)]
    pub(super) fn contains(&self, chapter: &str) -> bool {
        match &self.git {
            Some(git) => git.members.contains(chapter),
            None => self.bodies.contains_key(chapter),
        }
    }

    #[cfg(test)]
    pub(super) fn same_body(&self, other: &Self, chapter: &str) -> bool {
        let pair = self.bodies.get(chapter).zip(other.bodies.get(chapter));
        pair.is_some_and(|(left, right)| Arc::ptr_eq(left, right))
    }

    pub(super) fn enable_pass(
        &self,
        sample: Arc<crate::local_project::Sample>,
    ) -> Result<(), Code> {
        let git = self.git.as_ref().ok_or(Code::Unavailable)?;
        git.reader
            .set(PrivateReader {
                sample,
                storage: Default::default(),
                metrics: Default::default(),
            })
            .map_err(|_| Code::InvalidInput)
    }

    pub(super) fn measure(&self, metrics: crate::local_project::ReadMetrics) {
        let reader = self
            .git
            .as_ref()
            .and_then(|git| git.reader.get())
            .expect("enabled pass");
        let attached = reader.metrics.set(metrics);
        assert!(attached.is_ok(), "measure once per pass");
    }

    pub(super) fn release_storage(&self) {
        if let Some(reader) = self.git.as_ref().and_then(|git| git.reader.get()) {
            reader.release();
        }
    }

    #[cfg(test)]
    pub(super) fn scratch_path(&self) -> Option<std::path::PathBuf> {
        let reader = self.git.as_ref()?.reader.get()?;
        let slot = reader.storage.lock().unwrap();
        Some(slot.as_ref()?.path()?.to_owned())
    }

    pub(super) fn git_outline(&self) -> Option<&[Chapter]> {
        Some(&self.git.as_ref()?.outline)
    }

    pub(super) fn matches_overlay(&self, pending: Option<&str>) -> bool {
        self.git.as_ref().is_some_and(|git| !git.supplied_outline)
            && self.bodies.keys().map(String::as_str).eq(pending)
    }

    pub(super) fn bytes(&self) -> usize {
        self.charge
    }
    pub(super) fn read(&self, id: &str) -> Result<Vec<u8>, Code> {
        let Some(reader) = self.git.as_ref().and_then(|git| git.reader.get()) else {
            return self.read_with(id, crate::local_project::Pin::read);
        };
        self.read_with(id, |pin, chapter| {
            let mut storage = reader.storage.try_lock().map_err(|_| Code::Unavailable)?;
            storage
                .get_or_insert_with(|| {
                    crate::local_project::ReadPass::new(reader.metrics.get().cloned())
                })
                .read(pin, chapter)
                .map_err(|_| Code::Unavailable)
        })
    }

    pub(super) fn read_with<E>(
        &self,
        id: &str,
        read: impl FnOnce(&crate::local_project::Pin, &str) -> Result<String, E>,
    ) -> Result<Vec<u8>, Code> {
        if let Some(git) = &self.git {
            if !git.pin.valid() {
                return Err(Code::Revoked);
            }
            if !git.members.contains(id) {
                return Err(Code::NotFound);
            }
            if let Some(bytes) = self.bodies.get(id) {
                return Ok(bytes.to_vec());
            }
            let document = read(&git.pin, id).map_err(|_| Code::Unavailable)?;
            return authored::body(document.as_bytes());
        }
        self.bodies
            .get(id)
            .map(|bytes| bytes.to_vec())
            .ok_or(Code::NotFound)
    }
}

#[test]
fn measured_snapshot_releases_scratch_before_disposal() {
    use crate::local_project::{ReadMetrics, Sample};
    use std::time::{Duration, Instant};

    let sample = Arc::new(Sample::create().unwrap());
    let opening = sample.open().unwrap();
    let pin = opening.pin(&sample.seed).unwrap();
    let upload = Upload::new(Baseline::pinned(pin).unwrap(), false, RETAINED_LIMIT);
    let (snapshot, _) = upload.finish("abcdef1234567890abcdef1234567890").unwrap();
    snapshot.enable_pass(sample.clone()).unwrap();
    let metrics = ReadMetrics::default();
    snapshot.measure(metrics.clone());
    assert!(snapshot.scratch_path().is_none());
    snapshot.read(&sample.initial).unwrap();
    let path = snapshot.scratch_path().unwrap();
    assert!(metrics.peak() > 0);
    assert!(metrics.cleanup().is_none());
    let start = Instant::now();
    snapshot.release_storage();
    while metrics.cleanup().is_none()
        && !metrics.failed()
        && start.elapsed() < Duration::from_secs(5)
    {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!metrics.failed());
    let (released, removed) = metrics.cleanup().unwrap();
    assert!(start <= released && released <= removed);
    assert!(!path.try_exists().unwrap());
    drop(snapshot);
    assert_eq!(metrics.cleanup(), Some((released, removed)));
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Description<'a> {
    snapshot_id: &'a str,
    freshness: &'a str,
    version: String,
    title: &'a str,
    chapters: Vec<Summary<'a>>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Summary<'a> {
    id: &'a str,
    title: &'a str,
    content_version: String,
}

// All versions and handle IDs are fixed-width hex. Account for the exact
// escaped description before acknowledging the plan or retaining edits.
fn reserve_outline(outline: &[Chapter], freshness: &str, limit: usize) -> Result<usize, Code> {
    let chapters = outline
        .iter()
        .map(|chapter| Summary {
            id: &chapter.id,
            title: &chapter.title,
            content_version: "0".repeat(64),
        })
        .collect();
    let description = Description {
        snapshot_id: &"0".repeat(32),
        freshness,
        version: "0".repeat(64),
        title: TITLE,
        chapters,
    };
    let bytes = encode(&description, limit.min(PLAN_LIMIT))?;
    Ok(bytes.len())
}

struct Bounded {
    bytes: Vec<u8>,
    limit: usize,
}
impl io::Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit - self.bytes.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn encode(result: &impl Serialize, limit: usize) -> Result<Vec<u8>, Code> {
    #[derive(Serialize)]
    struct Envelope<T> {
        v: u8,
        result: T,
    }
    let mut output = Bounded {
        bytes: Vec::new(),
        limit,
    };
    serde_json::to_writer(&mut output, &Envelope { v: 1, result })
        .map_err(|_| Code::LimitExceeded)?;
    Ok(output.bytes)
}
