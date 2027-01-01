//! Evidence from the host, independent of the WebViews' local timing reports.

use super::*;
use crate::local_project::{ReadMetrics, Sample};
use data::manuscript::Reference;
use std::{collections::BTreeMap, path::PathBuf};

fn require(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Code::InvalidInput)
    }
}

fn micros(d: Duration) -> u128 {
    (d.as_nanos() + 500) / 1000
}

struct Scan {
    mode: Mode,
    version: usize,
    pending: bool,
    redundant: bool,
    reads: usize,
    uploads: u16,
    storage: ReadMetrics,
    disposed: Option<Instant>,
    outcome: Option<&'static str>,
    trigger: &'static str,
}

impl Scan {
    fn git_reads(&self) -> usize {
        self.storage.reads()
    }

    fn text(&self, number: usize) -> String {
        if number == 42 {
            return ["Chapter 42", "Chapter 42 extra", "Chapter 42 extra again"][self.version]
                .into();
        }
        format!("Chapter {number}")
    }

    fn recount(&self) -> u64 {
        (1..=100)
            .map(|i| self.text(i).split_whitespace().count() as u64)
            .sum()
    }
}

pub(in crate::plugin_native::capture) struct Benchmark {
    pub trial: Trial,
    manuscript: Option<Reference>,
    publication: BTreeMap<PathBuf, Vec<u8>>,
    scans: Vec<Scan>,
    triggers: [Option<&'static str>; 2],
    begun: Option<&'static str>,
    writes: Vec<Value>,
    recording: Option<Instant>,
    pub worker: Option<Duration>,
    waits: Vec<Value>,
    waiting: Option<(Instant, usize)>,
    released: Option<Duration>,
    pub signal: Option<Value>,
    started: bool,
    pub roles: Value,
}

impl Benchmark {
    pub fn new(sample: &Sample, trial: Trial, manuscript: bool) -> Result<Self> {
        let manuscript = if manuscript {
            let reference = Reference::new()?;
            let seed = sample.published_chapter().map_err(|_| Code::Unavailable)?;
            let body = data::authored::body(seed.as_bytes())?;
            require(reference.matches(42, 0, &body))?;
            Some(reference)
        } else {
            None
        };
        Ok(Self {
            trial,
            manuscript,
            publication: sample
                .measured_publication()
                .map_err(|_| Code::Unavailable)?,
            scans: vec![],
            triggers: [Some("initial"); 2],
            begun: None,
            writes: vec![],
            recording: None,
            worker: None,
            waits: vec![],
            waiting: None,
            released: None,
            signal: None,
            started: false,
            roles: json!({}),
        })
    }

    pub fn manuscript(&self) -> bool {
        self.manuscript.is_some()
    }

    pub fn records(&self) -> usize {
        if self.trial == Trial::Cancel {
            1
        } else {
            2
        }
    }
    fn limit(&self) -> usize {
        match self.trial {
            Trial::Active => 6,
            Trial::Idle => 0,
            Trial::Cancel => 2,
        }
    }
    fn steps(&self) -> usize {
        self.scans.iter().filter(|s| !s.redundant).count()
    }

    pub fn settled_records(&self) -> usize {
        self.writes.len()
    }

    pub(super) fn diagnostic_pass(&self, active: bool) -> Option<usize> {
        // A reserved pass does not enter scans until the editor pins it.
        active.then_some(self.scans.len() + usize::from(self.begun.is_some()))
    }

    pub fn expected_workload(&self) -> bool {
        self.scans.len() == self.limit()
    }

    fn can_begin(&self) -> bool {
        let capacity = if self.trial == Trial::Active {
            8
        } else {
            self.limit()
        };
        self.roles.get("consumer").is_none()
            && self.scans.len() < capacity
            && self.scans.last().is_none_or(|s| s.outcome.is_some())
    }

    pub(super) fn refresh(&mut self, mode: Mode, cause: &'static str) {
        let pending = &mut self.triggers[mode as usize];
        *pending = Some(if pending.is_some() {
            "coalesced"
        } else {
            cause
        });
    }

    pub(super) fn begin(&mut self, mode: Mode) -> Result<()> {
        require(self.can_begin())?;
        let trigger = self.triggers[mode as usize]
            .take()
            .ok_or(Code::InvalidInput)?;
        self.begun = Some(trigger);
        Ok(())
    }

    pub fn start(&mut self) {
        self.started = true;
        self.signal = Some(json!({"v":1,"measure":"start"}));
    }

    pub fn validate_writer(
        &self,
        request: &writer::Request,
        initial: &str,
        loads: usize,
    ) -> Result<()> {
        if request.is_open() {
            return require(loads == 0);
        }
        if let Some(id) = request.chapter_id() {
            return require(loads == 0 && id == initial);
        }
        require(self.started && loads == 1 && self.signal.is_none())?;
        if request.is_close() {
            return require(
                self.roles.get("consumer").is_some() && self.writes.len() == self.records(),
            );
        }
        if self.trial == Trial::Active && self.writes.len() == 1 {
            require(
                self.steps() == 5
                    && self
                        .scans
                        .last()
                        .is_some_and(|s| s.outcome == Some("shown")),
            )?;
        }
        require(
            self.writes.len() < self.records()
                && request.matches_edit(initial, self.writes.len(), self.manuscript.as_ref()),
        )
    }

    pub fn record(&mut self, now: Instant) {
        self.recording = Some(now);
    }
    pub fn settled(&mut self, now: Instant) -> Result<()> {
        if let Some(start) = self.recording.take() {
            let worker = self.worker.take().ok_or(Code::Unavailable)?;
            let duration = now.max(Instant::now()).saturating_duration_since(start);
            require(worker <= duration && duration <= Duration::from_secs(75))?;
            self.writes
                .push(json!({"workerUs":micros(worker),"settleUs":micros(duration)}));
        }
        Ok(())
    }

    pub fn pin(&mut self, sequence: Option<u64>, mutations: usize) -> Result<()> {
        let mode = if sequence.is_some() {
            Mode::Live
        } else {
            Mode::Recorded
        };
        require(self.can_begin() && mutations == self.writes.len())?;
        let steps = self.steps();
        let current = sequence.unwrap_or(mutations as u64);
        let previous = self.scans.iter().rev().find(|s| s.mode == mode);
        let redundant = steps >= 2 && previous.is_some_and(|s| s.version as u64 == current);
        let trigger = self.begun.take().ok_or(Code::InvalidInput)?;
        let version = match steps {
            _ if redundant => {
                require(
                    self.trial == Trial::Active
                        && self.scans.len() - steps < 2
                        && current >= mutations as u64,
                )?;
                current as usize
            }
            0 if mode == Mode::Live && mutations == 0 => 0,
            1 if mode == Mode::Recorded && mutations == 0 => 0,
            2 | 3 if mutations == 1 && previous.is_some_and(|s| s.version == 0) => 1,
            4 if mode == Mode::Live && mutations == 1 => 2,
            5 if mode == Mode::Recorded && mutations == 2 => 2,
            _ => return Err(Code::InvalidInput),
        };
        require(sequence.is_none_or(|n| n == version as u64))?;
        self.scans.push(Scan {
            mode,
            version,
            pending: version > mutations,
            redundant,
            reads: 0,
            uploads: 0,
            storage: Default::default(),
            disposed: None,
            outcome: None,
            trigger,
        });
        Ok(())
    }

    fn current(&mut self) -> Result<&mut Scan> {
        Self::active(&mut self.scans)
    }

    fn active(scans: &mut [Scan]) -> Result<&mut Scan> {
        scans
            .last_mut()
            .filter(|s| s.outcome.is_none())
            .ok_or(Code::InvalidInput)
    }

    pub fn frame(&mut self) -> Result<()> {
        let scan = self.current()?;
        scan.uploads = scan.uploads.checked_add(1).ok_or(Code::LimitExceeded)?;
        Ok(())
    }

    pub fn claim(&mut self, snapshot: &super::super::data::Snapshot, initial: &str) -> Result<()> {
        let scan = self.current()?;
        let frames = if scan.pending {
            2
        } else {
            u16::from(scan.mode == Mode::Live)
        };
        require(
            scan.uploads == frames && snapshot.matches_overlay(scan.pending.then_some(initial)),
        )?;
        snapshot.measure(scan.storage.clone());
        Ok(())
    }

    pub fn read(&mut self, number: usize, bytes: &[u8]) -> Result<()> {
        let scan = Self::active(&mut self.scans)?;
        let expected = if scan.version == 0 {
            scan.reads + 1
        } else {
            42
        };
        require(number == expected)?;
        require(match &self.manuscript {
            Some(reference) => reference.matches(number, scan.version, bytes),
            None => bytes == data::authored::generated(scan.text(number)),
        })?;
        scan.reads += 1;
        if self.scans.len() == 2 && !self.started {
            self.start();
        }
        Ok(())
    }

    pub fn cancellation_wait(&self) -> bool {
        self.trial == Trial::Cancel
            && self.scans.len() == 2
            && (self.waiting.is_some() || !self.waits.is_empty())
    }

    pub fn cancellation_disposed(&self) -> bool {
        self.cancellation_wait() && self.scans[1].disposed.is_some()
    }

    pub fn disposed(&mut self, now: Instant) -> Result<()> {
        let scan = self.current()?;
        require(scan.disposed.is_none())?;
        scan.disposed = Some(now);
        Ok(())
    }

    pub fn abandon(&mut self) -> Result<()> {
        require(self.trial == Trial::Cancel && self.scans.len() == 2 && !self.waits.is_empty())?;
        let scan = self.current()?;
        require(scan.disposed.is_some())?;
        scan.outcome = Some("abandoned");
        Ok(())
    }

    pub fn total(&mut self, total: u64) -> Result<()> {
        let scan = Self::active(&mut self.scans)?;
        let reads = if scan.redundant {
            0
        } else if scan.version == 0 {
            100
        } else {
            1
        };
        require(scan.disposed.is_some() && scan.reads == reads)?;
        require(match &self.manuscript {
            Some(reference) => reference.total(scan.version) == Some(total),
            None => scan.recount() == total && total == 200 + scan.version as u64,
        })
    }

    pub fn receipt(&mut self, stale: bool, mutations: usize) -> Result<()> {
        let superseded = self.scans.len() == 2 && mutations > 0;
        require(stale == superseded)?;
        self.current()?.outcome = Some(if stale { "stale" } else { "shown" });
        if stale && self.trial == Trial::Active {
            self.refresh(Mode::Recorded, "stale");
        }
        Ok(())
    }

    pub fn pause(&mut self, now: Instant) -> Result<()> {
        require(
            self.started
                && self.scans.len() == 2
                && self.writes.is_empty()
                && self.recording.is_some()
                && self.waits.is_empty()
                && self.waiting.is_none(),
        )?;
        let ordinal = self.current()?.reads + 1;
        require((2..=100).contains(&ordinal))?;
        self.waiting = Some((now, ordinal));
        if self.trial == Trial::Cancel {
            self.signal = Some(json!({"v":1,"measure":"cancel","ordinal":ordinal}));
        }
        Ok(())
    }

    pub fn resume(&mut self, now: Instant, cancel: Option<Instant>) -> Result<()> {
        let (start, ordinal) = self.waiting.take().ok_or(Code::InvalidInput)?;
        let end = if let Some(authenticated) = cancel {
            require(self.trial == Trial::Cancel && self.recording.is_some())?;
            self.released = Some(now.saturating_duration_since(authenticated));
            "cancelled"
        } else {
            require(self.writes.len() == 1 && self.recording.is_none())?;
            "admitted"
        };
        self.waits.push(json!({"write":1,"pass":2,"ordinal":ordinal,"waitUs":micros(now.saturating_duration_since(start)),"end":end}));
        Ok(())
    }

    pub fn validate_consumer(&self, metrics: &Value, claims: usize) -> Result<()> {
        require(
            self.started
                && self.waiting.is_none()
                && self.steps() == self.limit()
                && claims == self.scans.len(),
        )?;
        let rows = metrics["passes"].as_array().ok_or(Code::InvalidInput)?;
        require(rows.len() == self.scans.len())?;
        for (scan, row) in self.scans.iter().zip(rows) {
            let abandoned = scan.outcome == Some("abandoned");
            let late = abandoned && metrics["rejectUs"].is_null() && self.released.is_none();
            require(
                scan.outcome.is_some()
                    && row["mode"] == json!(scan.mode)
                    && row["reads"]
                        .as_u64()
                        .and_then(|n| n.checked_add(u64::from(late)))
                        == Some(scan.reads as u64)
                    && row["receiptUs"].is_null() == abandoned,
            )?;
        }
        if self.trial == Trial::Cancel {
            require(metrics["abortUs"].is_null() == (self.scans[1].outcome != Some("abandoned")))?;
            let abandoned = self.scans[1].outcome == Some("abandoned");
            require(abandoned || metrics["rejectUs"].is_null())?;
            require(self.released.is_none() || (abandoned && !metrics["rejectUs"].is_null()))?;
            if abandoned {
                require(
                    self.waits[0]["ordinal"].as_u64() == rows[1]["reads"].as_u64().map(|n| n + 1),
                )?;
            }
        }
        Ok(())
    }

    pub fn validate_editor(&self, metrics: &Value) -> Result<()> {
        let stale = self
            .scans
            .get(1)
            .is_some_and(|s| s.outcome == Some("stale"));
        require(
            metrics["frames"]
                .as_array()
                .is_some_and(|a| a.len() == self.scans.len())
                && (metrics["staleOrder"] != "none") == stale,
        )
    }

    pub fn counts(&self, claims: usize, reads: usize, git: usize) -> bool {
        self.steps() == self.limit()
            && self.scans.len() == claims
            && self.scans.iter().all(|s| {
                let expected = if s.pending { 0 } else { s.reads };
                // Cancellation after admission may discard a body already read from Git.
                let drained = s.outcome == Some("abandoned")
                    && self.released.is_none()
                    && s.git_reads() == expected + 1;
                s.outcome.is_some() && (s.git_reads() == expected || drained)
            })
            && reads == self.scans.iter().map(|s| s.reads).sum::<usize>()
            && git == self.scans.iter().map(Scan::git_reads).sum::<usize>()
    }

    pub fn verify_project(&self, sample: &Sample) -> bool {
        if !sample
            .measured_publication()
            .is_ok_and(|files| files == self.publication)
        {
            return false;
        }
        let Ok(open) = sample.open() else {
            return false;
        };
        let text = if self.trial == Trial::Cancel {
            "Chapter 42 extra"
        } else {
            "Chapter 42 extra again"
        };
        let Ok(document) = open.chapter(&sample.initial) else {
            return false;
        };
        data::authored::body(document.as_bytes()).is_ok_and(|body| match &self.manuscript {
            Some(reference) => reference.matches(42, self.records(), &body),
            None => body == data::authored::generated(text.into()),
        })
    }

    pub fn output(&self, traffic: Vec<Value>, staged: usize, retained: usize) -> Result<String> {
        require(
            self.writes.len() == self.records()
                && self.roles.as_object().is_some_and(|o| o.len() == 3),
        )?;
        let mut rows = vec![];
        let mut peak = 0;
        for (i, s) in self.scans.iter().enumerate() {
            require(!s.storage.failed() && s.storage.cleanup().is_some() == (s.git_reads() > 0))?;
            peak = peak.max(s.storage.peak());
            rows.push(json!({"pass":i+1,"mode":s.mode,"gitReads":s.git_reads(),"uploads":s.uploads,"outcome":s.outcome,"trigger":s.trigger}));
        }
        let cancel = if self.trial == Trial::Cancel {
            let scan = &self.scans[1];
            let (release, clean) = scan.storage.cleanup().ok_or(Code::Unavailable)?;
            let dispose = scan.disposed.ok_or(Code::Unavailable)?;
            json!({"releaseUs":self.released.map(micros),"cleanupUs":micros(clean-release),"disposedToCleanUs":clean.checked_duration_since(dispose).map(micros),"cleanBeforeDispose":clean<dispose})
        } else {
            Value::Null
        };
        let overlap = if self.trial == Trial::Cancel {
            self.released.is_some()
        } else {
            !self.waits.is_empty()
        };
        let mut value = json!({"v":1,"trial":self.trial,"roles":self.roles,"writes":self.writes,"passes":rows,"waits":self.waits,"traffic":traffic,
            "buffers":{"peakStagedBytes":staged,"peakRetainedBytes":retained,"peakCopyBytes":peak},"cancel":cancel,
            "checks":{"roles":true,"writer":true,"selection":true,"counts":self.expected_workload(),"publication":true,"drained":true,"cleanup":true,"overlap":overlap}});
        let prefix = if self.manuscript() {
            value["v"] = json!(2);
            value["workload"] = json!("manuscript");
            "WIDE_MEASURE_V2 "
        } else {
            "WIDE_MEASURE_V1 "
        };
        let line = format!("{prefix}{value}");
        if line.len() > 32768 + prefix.len() {
            return Err(Code::LimitExceeded);
        }
        Ok(line)
    }
}
