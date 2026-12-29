use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum PriorScratchSync {
    #[default]
    Sync,
    SkipForBenchmark,
}

#[derive(Default)]
struct Profile {
    phases: Vec<(&'static str, Duration)>,
    prior_details: Vec<(&'static str, Duration)>,
    measuring_prior: bool,
    prior_scratch_sync: PriorScratchSync,
}

thread_local! {
    static PROFILE: RefCell<Option<Profile>> = const { RefCell::new(None) };
}

// The storage call runs synchronously on this thread. Separate calls get separate samples.
pub(super) fn collect<T>(run: impl FnOnce() -> T) -> (T, Vec<(&'static str, Duration)>) {
    collect_with_prior_scratch_sync(PriorScratchSync::Sync, run)
}

pub(super) fn collect_with_prior_scratch_sync<T>(
    prior_scratch_sync: PriorScratchSync,
    run: impl FnOnce() -> T,
) -> (T, Vec<(&'static str, Duration)>) {
    PROFILE.with_borrow_mut(|profile| {
        assert!(profile.is_none(), "write profiles cannot be nested");
        *profile = Some(Profile {
            prior_scratch_sync,
            ..Profile::default()
        });
    });
    let _reset = Reset;
    let result = run();
    let Profile {
        mut phases,
        prior_details,
        ..
    } = PROFILE.with_borrow_mut(|profile| profile.take().unwrap());
    phases.extend(prior_details);
    (result, phases)
}

pub(super) fn skip_prior_scratch_sync() -> bool {
    PROFILE.with_borrow(|profile| {
        profile.as_ref().is_some_and(|profile| {
            profile.measuring_prior
                && profile.prior_scratch_sync == PriorScratchSync::SkipForBenchmark
        })
    })
}

struct Reset;

impl Drop for Reset {
    fn drop(&mut self) {
        PROFILE.with_borrow_mut(|profile| *profile = None);
    }
}

// Scratch reads and chapter validation are shared. Enable their detail timers only here.
pub(super) struct PriorDetails {
    was_enabled: bool,
}

impl PriorDetails {
    pub(super) fn enter() -> Self {
        let was_enabled = PROFILE.with_borrow_mut(|profile| match profile {
            Some(profile) => std::mem::replace(&mut profile.measuring_prior, true),
            None => false,
        });
        Self { was_enabled }
    }
}

impl Drop for PriorDetails {
    fn drop(&mut self) {
        PROFILE.with_borrow_mut(|profile| {
            if let Some(profile) = profile {
                profile.measuring_prior = self.was_enabled;
            }
        });
    }
}

#[derive(Clone, Copy)]
enum PhaseKind {
    Primary,
    PriorDetail,
}

// Phases within each tier are disjoint. Prior details overlap their primary phase.
// Drop also records the phase on an early return.
pub(super) struct Phase {
    label: &'static str,
    kind: PhaseKind,
    start: Option<Instant>,
}

impl Phase {
    pub(super) fn start(label: &'static str) -> Self {
        Self::start_kind(label, PhaseKind::Primary)
    }

    pub(super) fn prior_detail(label: &'static str) -> Self {
        Self::start_kind(label, PhaseKind::PriorDetail)
    }

    fn start_kind(label: &'static str, kind: PhaseKind) -> Self {
        let enabled = PROFILE.with_borrow(|profile| match kind {
            PhaseKind::Primary => profile.is_some(),
            PhaseKind::PriorDetail => profile
                .as_ref()
                .is_some_and(|profile| profile.measuring_prior),
        });
        Self {
            label,
            kind,
            start: enabled.then(Instant::now),
        }
    }
}

impl Drop for Phase {
    fn drop(&mut self) {
        if let Some(start) = self.start {
            let elapsed = start.elapsed();
            PROFILE.with_borrow_mut(|profile| {
                let Some(profile) = profile else {
                    return;
                };
                match self.kind {
                    PhaseKind::Primary => profile.phases.push((self.label, elapsed)),
                    PhaseKind::PriorDetail => {
                        let existing = profile
                            .prior_details
                            .iter_mut()
                            .find(|(label, _)| *label == self.label);
                        if let Some((_, total)) = existing {
                            *total += elapsed;
                        } else {
                            profile.prior_details.push((self.label, elapsed));
                        }
                    }
                }
            });
        }
    }
}

#[test]
fn record_and_save_report_separate_ordered_phases() {
    use super::{ChapterEdit, Project};

    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path().canonicalize().unwrap();
    let mut project = Project::create(&parent, "Profile").unwrap();
    let summary = project.summary();
    let edit = ChapterEdit {
        id: summary.chapters[0].id.clone(),
        document: r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Edited"}]}]}"#.into(),
    };
    let (record, record_phases) = collect(|| {
        project.record_history(summary.commit.clone(), summary.chapters, vec![edit], &[])
    });
    record.unwrap();
    let selected = project.current().commit.to_string();
    let (saved, save_phases) =
        collect(|| project.save_history("profile".into(), summary.commit, selected.clone()));
    let receipt = saved.unwrap();
    assert_eq!(receipt.commit, selected);
    assert!(receipt.visible_files_current && receipt.index_current);

    let record_labels: Vec<_> = record_phases.into_iter().map(|(label, _)| label).collect();
    assert_eq!(
        record_labels,
        [
            "prepare_recorded_catalog_and_bodies",
            "open_layout_and_check_main",
            "store_recorded_blobs_and_commit",
            "retain_history_revision",
        ]
    );
    let labels: Vec<_> = save_phases.into_iter().map(|(label, _)| label).collect();
    let first_detail = labels
        .iter()
        .position(|label| label.starts_with("prior_detail_"))
        .unwrap();
    let (save_labels, detail_labels) = labels.split_at(first_detail);
    assert_eq!(
        save_labels,
        [
            "open_scratch_for_selected_revision",
            "prepare_selected_catalog_and_changed_bodies",
            "open_layout_and_check_main",
            "prepare_next_index_and_lock",
            "verify_previous_index",
            "verify_prior_git_snapshot",
            "scan_visible_before_publish",
            "store_blobs_and_resolve_commit",
            "stage_main_ref",
            "recheck_layout_before_publish",
            "retain_history_revisions",
            "rescan_visible_before_publish",
            "recheck_previous_index_and_lock",
            "publish_main_ref",
            "check_layout_and_main_before_refresh",
            "scan_visible_after_publish",
            "refresh_changed_files_and_guards",
            "scan_visible_after_refresh",
            "check_layout_and_main_before_index",
            "replace_index",
        ]
    );
    assert_eq!(
        detail_labels,
        [
            "prior_detail_read_source_loose_object",
            "prior_detail_prepare_scratch_bucket",
            "prior_detail_create_and_write_scratch_object",
            "prior_detail_sync_scratch_object",
            "prior_detail_open_scratch_repo_and_odb",
            "prior_detail_read_object_header",
            "prior_detail_read_object",
            "prior_detail_verify_object_and_hash",
            "prior_detail_validate_authored_json",
        ]
    );
}
