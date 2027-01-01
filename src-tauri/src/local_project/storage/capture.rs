use std::{
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use super::super::pinned::{pending_blob, Objects, Pin};
use super::*;

#[derive(Clone)]
struct Position {
    opening: Weak<Objects>,
    commit: Oid,
    generation: u64,
}

// One simulated capture attempt. The test drives the native setup deadline
// independently of the workspace, including when no cancellation arrives.
struct PendingPin {
    deadline: Instant,
    pin: Option<Pin>,
}

impl PendingPin {
    fn start(opening: &Opening, expected: &Position, admitted: Instant) -> Result<Self> {
        Ok(Self {
            deadline: admitted + Duration::from_secs(10),
            pin: Some(opening.pin(expected)?),
        })
    }

    fn expire(&mut self, now: Instant) {
        if now >= self.deadline {
            self.pin = None;
        }
    }
}

// The writer takes the project for the entire operation. Returning it does not
// mean the workspace has received and applied the outcome yet.
struct Opening {
    objects: Arc<Objects>,
    project: Option<Project>,
    generation: u64,
    confirmation: Confirmation,
}

enum Confirmation {
    Confirmed,
    Pending,
    Lost,
}

impl Opening {
    fn new(project: Project) -> Self {
        Self {
            objects: project.analysis_objects().unwrap(),
            project: Some(project),
            generation: 0,
            confirmation: Confirmation::Confirmed,
        }
    }

    fn project(&self) -> &Project {
        self.project.as_ref().unwrap()
    }

    fn position(&self) -> Position {
        assert!(matches!(self.confirmation, Confirmation::Confirmed));
        Position {
            opening: Arc::downgrade(&self.objects),
            commit: self.project().current().commit,
            generation: self.generation,
        }
    }

    fn pin(&self, expected: &Position) -> Result<Pin> {
        let project = self.project.as_ref().ok_or("Writer busy")?;
        let active = project.current();
        if !matches!(self.confirmation, Confirmation::Confirmed)
            || !expected.opening.ptr_eq(&Arc::downgrade(&self.objects))
            || expected.generation != self.generation
            || expected.commit != active.commit
        {
            return Err("Unavailable".into());
        }
        project.pin(&self.objects, expected.commit)
    }

    fn begin(&mut self) -> Project {
        assert!(matches!(self.confirmation, Confirmation::Confirmed));
        self.confirmation = Confirmation::Pending;
        self.project.take().unwrap()
    }

    fn settle(&mut self, confirmed: bool) {
        assert!(matches!(self.confirmation, Confirmation::Pending));
        assert!(self.project.is_some());
        self.confirmation = if confirmed {
            self.generation += 1;
            Confirmation::Confirmed
        } else {
            Confirmation::Lost
        };
    }

    fn navigate(&mut self, direction: HistoryMove) {
        let base = self.position().commit.to_string();
        let mut writer = self.begin();
        let visit = writer.move_history(&base, direction, vec![]).unwrap();
        assert!(visit.is_some());
        self.project = Some(writer);
        self.settle(true);
    }
}

fn record_second(project: &mut Project, body: &str) -> Result<HistoryRevision> {
    let mut summary = project.history_summary();
    summary.chapters[1].title = "Revised".into();
    let edit = ChapterEdit {
        id: SECOND.into(),
        document: body.into(),
    };
    project.record_history(summary.commit, summary.chapters, vec![edit], &[])
}

fn assert_body(pin: &Pin, document: &str) {
    let expected = format::encode_document(document.as_bytes()).unwrap();
    assert_eq!(pin.chapter(SECOND).unwrap().as_bytes(), expected);
}

#[derive(Debug, PartialEq)]
struct State {
    current: Oid,
    redo: BTreeMap<Oid, Oid>,
    main: Vec<u8>,
    index: Vec<u8>,
    manifest: Vec<u8>,
    history: BTreeMap<PathBuf, Vec<u8>>,
    chapters: BTreeMap<PathBuf, Vec<u8>>,
}

fn state(project: &Project) -> State {
    fn files(dir: PathBuf) -> BTreeMap<PathBuf, Vec<u8>> {
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                let bytes = fs::read(&path).unwrap();
                (path, bytes)
            })
            .collect()
    }
    let root = &project.path;
    State {
        current: project.current().commit,
        redo: project.redo.clone(),
        main: fs::read(root.join(".git/refs/heads/main")).unwrap(),
        index: fs::read(root.join(".git/index")).unwrap(),
        manifest: fs::read(root.join(MANIFEST)).unwrap(),
        history: files(root.join(".git/refs").join(git::HISTORY_REFS)),
        chapters: files(root.join(CHAPTERS)),
    }
}

#[test]
fn lazy_reads_follow_the_pin_across_undo_redo_and_visit() {
    let (_temp, folder, mut project) = merge_fixture();
    let published = project.summary();
    record_second(&mut project, FIRST_BODY).unwrap();
    drop(project);
    let mut opening = Opening::new(Project::open_history(&folder).unwrap());
    let recorded = opening.position();
    let before = state(opening.project());
    let mut stale = recorded.clone();
    stale.commit = opening.project().saved.commit;
    assert!(opening.pin(&stale).is_err());
    let pin = opening.pin(&recorded).unwrap();
    assert_eq!(state(opening.project()), before);
    assert_eq!(pin.outline[1].title, "Revised");

    opening.navigate(HistoryMove::Undo);
    let before = state(opening.project());
    let reverted = opening.pin(&opening.position()).unwrap();
    assert_eq!(reverted.outline, published.chapters);
    assert_body(&pin, FIRST_BODY);
    assert!(pin.chapter("../outside").is_err());
    assert_eq!(state(opening.project()), before);

    opening.navigate(HistoryMove::Redo);
    assert_eq!(opening.position().commit, recorded.commit);
    assert!(opening.pin(&recorded).is_err());
    assert_body(&reverted, DOCUMENT);
    opening.navigate(HistoryMove::Visit {
        commit: published.commit,
    });
    assert_body(&pin, FIRST_BODY);
    assert_body(&opening.pin(&opening.position()).unwrap(), DOCUMENT);
}

fn body_version(scope: [u8; 16], mode: &str, chapter: &str, object: Oid) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::new()
        .chain_update(scope)
        .chain_update(mode)
        .chain_update(chapter)
        .chain_update(object.as_bytes())
        .finalize();
    format!("{digest:x}")
}

#[test]
fn pending_identity_matches_the_recorded_blob_and_survives_navigation() {
    let (_temp, _folder, mut project) = merge_fixture();
    record_second(&mut project, FIRST_BODY).unwrap();
    let original = project.current().files.chapters[SECOND];
    let draft = merged_document();
    let before = state(&project);
    let predicted = pending_blob(draft.as_bytes()).unwrap();
    let live = body_version([1; 16], "live", SECOND, predicted);
    assert_ne!(original, predicted);
    assert_ne!(live, body_version([1; 16], "recorded", SECOND, predicted));
    assert_ne!(live, body_version([2; 16], "live", SECOND, predicted));
    assert_ne!(live, body_version([1; 16], "live", SECOND, original));
    assert!(pending_blob(b"{}").is_err());
    assert_eq!(state(&project), before);

    record_second(&mut project, &draft).unwrap();
    let mut opening = Opening::new(project);
    let pin = opening.pin(&opening.position()).unwrap();
    let actual = pin.chapters[SECOND];
    assert_eq!(predicted, actual);
    assert_eq!(live, body_version([1; 16], "live", SECOND, actual));
    let stored = pin.chapter(SECOND).unwrap();
    assert_ne!(stored, draft);
    assert_eq!(
        stored.as_bytes(),
        format::encode_document(draft.as_bytes()).unwrap()
    );
    assert_eq!(pending_blob(stored.as_bytes()).unwrap(), predicted);

    opening.navigate(HistoryMove::Undo);
    let prior = opening.pin(&opening.position()).unwrap();
    assert_eq!(prior.chapters[SECOND], original);
    opening.navigate(HistoryMove::Redo);
    let restored = opening.pin(&opening.position()).unwrap();
    assert_eq!(restored.chapters[SECOND], predicted);
}

#[test]
fn disposable_pass_rechecks_source_and_never_owns_the_opening() {
    let (_temp, folder, mut project) = merge_fixture();
    record_second(&mut project, FIRST_BODY).unwrap();
    let opening = Opening::new(project);
    let pin = opening.pin(&opening.position()).unwrap();
    let oid = pin.chapters[SECOND].to_string();
    let (prefix, name) = oid.split_at(2);
    let mut pass = super::super::pinned::ReadPass::default();
    assert_eq!(
        pass.chapter(&pin, SECOND).unwrap(),
        pin.chapter(SECOND).unwrap()
    );
    let path = pass.path().unwrap().to_owned();
    assert!(path.is_dir());
    assert!(!path
        .join("objects")
        .join(prefix)
        .join(name)
        .try_exists()
        .unwrap());
    let blob = folder.join(".git/objects").join(prefix).join(name);
    let bytes = fs::read(&blob).unwrap();
    fs::remove_file(&blob).unwrap();
    assert!(pass.chapter(&pin, SECOND).is_err());
    fs::write(blob, bytes).unwrap();
    assert!(pass.chapter(&pin, SECOND).is_ok());
    drop(opening);
    assert!(pass.chapter(&pin, SECOND).is_err());
    pass.close().unwrap().unwrap();
    assert!(!path.try_exists().unwrap());
}

#[test]
fn missing_blob_is_detected_only_on_read_and_never_falls_back_to_files() {
    let (_temp, folder, mut project) = merge_fixture();
    record_second(&mut project, FIRST_BODY).unwrap();
    let predicted = pending_blob(FIRST_BODY.as_bytes()).unwrap();
    let expected = body_version([1; 16], "live", SECOND, predicted);
    let oid = project.current().files.chapters[SECOND].to_string();
    let (prefix, name) = oid.split_at(2);
    let blob = folder.join(".git/objects").join(prefix).join(name);
    let compressed = fs::read(&blob).unwrap();
    fs::remove_file(&blob).unwrap();
    let opening = Opening::new(project);
    let pin = opening.pin(&opening.position()).unwrap();
    let versions: BTreeMap<_, _> = pin
        .chapters
        .iter()
        .map(|(id, oid)| (id.as_str(), body_version([1; 16], "live", id, *oid)))
        .collect();
    assert_eq!(versions[SECOND], expected);
    assert!(pin.chapter(SECOND).is_err());
    fs::write(blob, compressed).unwrap();
    assert_body(&pin, FIRST_BODY);
}

#[test]
fn outside_edit_and_failed_file_update_do_not_block_capture() {
    let (_temp, folder, mut project) = merge_fixture();
    let published = project.summary().commit;
    record_second(&mut project, FIRST_BODY).unwrap();
    fs::write(
        folder.join(CHAPTERS).join(format!("{SECOND}.json")),
        b"external",
    )
    .unwrap();
    let active = project.history_summary().commit;
    assert!(project
        .save_history("update".into(), published, active)
        .is_err());
    let opening = Opening::new(project);
    let before = state(opening.project());
    assert_body(&opening.pin(&opening.position()).unwrap(), FIRST_BODY);
    assert_eq!(state(opening.project()), before);
}

#[test]
fn writer_takes_priority_and_noop_requires_confirmation() {
    let (_temp, _folder, project) = merge_fixture();
    let mut opening = Opening::new(project);
    let initial = opening.position();
    let old = opening.pin(&initial).unwrap();
    let mut writer = opening.begin();
    let worker = std::thread::spawn(move || {
        record_second(&mut writer, FIRST_BODY).unwrap();
        writer
    });
    assert!(opening.pin(&initial).is_err());
    assert_body(&old, DOCUMENT);
    opening.project = Some(worker.join().unwrap());
    assert!(opening.pin(&initial).is_err());
    opening.settle(true);
    let recorded = opening.position();
    assert_ne!(initial.commit, recorded.commit);
    let before = state(opening.project());
    let mut writer = opening.begin();
    record_second(&mut writer, FIRST_BODY).unwrap();
    opening.project = Some(writer);
    assert!(opening.pin(&recorded).is_err());
    opening.settle(true);
    assert_eq!(opening.position().commit, recorded.commit);
    assert_body(&opening.pin(&opening.position()).unwrap(), FIRST_BODY);
    assert_eq!(state(opening.project()), before);
}

#[test]
fn unclaimed_pin_expires_without_waiting_for_cancellation_or_blocking_writes() {
    let (_temp, _folder, project) = merge_fixture();
    let mut opening = Opening::new(project);
    let admitted = Instant::now();
    let mut attempt = PendingPin::start(&opening, &opening.position(), admitted).unwrap();
    let mut writer = opening.begin();
    record_second(&mut writer, FIRST_BODY).unwrap();
    opening.project = Some(writer);
    opening.settle(true);
    let before = state(opening.project());
    attempt.expire(admitted + Duration::from_secs(9));
    assert!(attempt.pin.is_some());
    attempt.expire(admitted + Duration::from_secs(10));
    assert!(attempt.pin.is_none());
    assert_eq!(Arc::weak_count(&opening.objects), 0);
    assert_body(&opening.pin(&opening.position()).unwrap(), FIRST_BODY);
    assert_eq!(state(opening.project()), before);
}

#[test]
fn lost_outcome_requires_reopen_and_old_pins_do_not_hold_the_lease() {
    for fault in [
        None,
        Some(Boundary::BeforeSelectHistory),
        Some(Boundary::AfterSelectHistory),
    ] {
        let (_temp, folder, project) = merge_fixture();
        let mut opening = Opening::new(project);
        let initial = opening.position();
        let old = opening.pin(&initial).unwrap();
        let mut writer = opening.begin();
        writer.fault = fault;
        let reply = record_second(&mut writer, FIRST_BODY);
        assert_eq!(reply.is_err(), fault.is_some());
        opening.project = Some(writer);
        opening.settle(false);
        assert!(opening.pin(&initial).is_err());
        assert_body(&old, DOCUMENT);
        drop(opening);
        let reopened = Opening::new(Project::open_history(&folder).unwrap());
        assert!(reopened.pin(&initial).is_err());
        assert!(old.chapter(SECOND).is_err());
        let expected = if fault == Some(Boundary::BeforeSelectHistory) {
            DOCUMENT
        } else {
            FIRST_BODY
        };
        assert_body(&reopened.pin(&reopened.position()).unwrap(), expected);
    }
}
