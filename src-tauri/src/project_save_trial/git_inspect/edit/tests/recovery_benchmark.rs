use std::time::Instant;

use super::super::super::{
    objects::{RecoveryHistory, BYTE_BUDGET_EXCEEDED},
    RECOVERED_FOLDER,
};
use super::*;

const BUDGETS: [usize; 2] = [16 * 1024 * 1024, 32 * 1024 * 1024];

struct Case {
    label: &'static str,
    commits: usize,
    paragraphs: usize,
    fits: [bool; 2],
}

#[test]
fn recovery_byte_budget_counts_repeat_reads_and_accepts_exact_total() {
    let parent = tempfile::tempdir().unwrap();
    let (sample, tip, _) = seed_history(parent.path(), 2, 1);
    let root = Dir::open_ambient_dir(&sample, ambient_authority()).unwrap();
    let source_id = directory_id(&root).unwrap();

    // The trees differ, so both snapshots read the unchanged manifest and Chapter Six.
    let mut total = 0;
    for revision in ["main", "main^1"] {
        for suffix in [
            "",
            "^{tree}",
            ":chapters",
            ":project.json",
            ":chapters/chapter-five.json",
            ":chapters/chapter-six.json",
        ] {
            let object = format!("{revision}{suffix}");
            let size = git(&sample, &["cat-file", "-s", &object]);
            total += size.parse::<usize>().unwrap();
        }
    }

    let exact = RecoveryHistory::prepare_benchmark(&root, source_id, &tip, total).unwrap();
    assert_eq!(exact.verified_bytes(), total);
    let refused = RecoveryHistory::prepare_benchmark(&root, source_id, &tip, total - 1);
    assert_eq!(refused.err().unwrap().to_string(), BYTE_BUDGET_EXCEEDED);
}

#[test]
#[ignore = "run explicitly to measure disposable recovery samples"]
fn benchmark_embedded_editable_recovery() {
    let cases = [
        Case {
            label: "small",
            commits: 32,
            paragraphs: 1,
            fits: [true, true],
        },
        Case {
            label: "deep",
            commits: 512,
            paragraphs: 1,
            fits: [true, true],
        },
        Case {
            label: "large",
            commits: 32,
            paragraphs: 4096,
            fits: [false, true],
        },
        Case {
            label: "large-deeper",
            commits: 64,
            paragraphs: 4096,
            fits: [false, false],
        },
    ];
    println!("case,commits,chapter_bytes,run,verified_bytes,prepare_ms,publish_ms,scratch_bytes,destination_bytes,reopen_ms,save_ms");
    for case in cases {
        measure_case(case);
    }
}

fn measure_case(case: Case) {
    let parent = tempfile::tempdir().unwrap();
    let (sample, tip, chapter_bytes) = seed_history(parent.path(), case.commits, case.paragraphs);
    let original_history = git(&sample, &["rev-list", &tip]);
    assert_eq!(original_history.lines().count(), case.commits);
    let root = Dir::open_ambient_dir(&sample, ambient_authority()).unwrap();
    let source_id = directory_id(&root).unwrap();
    let (snapshot, report) = inspect_with_backend(&sample, Backend::Embedded).unwrap();
    assert_eq!(report.commit, tip);

    let original_files = source_files(&sample);
    let mut verified_bytes = 0;
    for run in 1..=3 {
        let output = tempfile::tempdir_in(parent.path()).unwrap();
        let destination = Dir::open_ambient_dir(output.path(), ambient_authority()).unwrap();
        let start = Instant::now();
        let history =
            RecoveryHistory::prepare_benchmark(&root, source_id, &tip, usize::MAX).unwrap();
        let prepare = start.elapsed();
        if run == 1 {
            verified_bytes = history.verified_bytes();
        }
        assert_eq!(history.verified_bytes(), verified_bytes);
        assert_eq!(history.files.manifest, snapshot.manifest);
        assert_eq!(history.files.chapter_five, snapshot.chapter_five.as_bytes());
        assert_eq!(history.files.chapter_six, snapshot.chapter_six.as_bytes());

        let start = Instant::now();
        Inspected::fresh_folder(&destination, RECOVERED_FOLDER).unwrap();
        snapshot.write_recovered(&destination, &history).unwrap();
        let publish = start.elapsed();
        let recovered = output.path().join(RECOVERED_FOLDER);
        let scratch_bytes = file_bytes(history.scratch_path());
        let destination_bytes = file_bytes(&recovered);
        drop(history);

        let start = Instant::now();
        let (mut editable, reopened) = Editable::open(&recovered, Backend::Embedded).unwrap();
        let reopen = start.elapsed();
        assert_eq!(reopened.commit, tip);
        assert_eq!(reopened.chapter_five, snapshot.chapter_five);
        assert_eq!(reopened.chapter_six, snapshot.chapter_six);
        assert_eq!(reopened.outline, ORIGINAL_ORDER);

        let start = Instant::now();
        let saved = editable
            .save(
                &tip,
                MOVED_ORDER,
                &reopened.chapter_five,
                &reopened.chapter_six,
            )
            .unwrap();
        let save = start.elapsed();
        assert!(saved.visible_files_current && saved.index_current);
        assert_eq!(git(&recovered, &["rev-list", "main^1"]), original_history);
        assert_eq!(
            git(
                &recovered,
                &[
                    "--no-optional-locks",
                    "status",
                    "--porcelain",
                    "--",
                    FIVE_PATH,
                    SIX_PATH,
                    MANIFEST
                ]
            ),
            ""
        );
        println!(
            "{},{},{},{run},{verified_bytes},{:.2},{:.2},{scratch_bytes},{destination_bytes},{:.2},{:.2}",
            case.label,
            case.commits,
            chapter_bytes,
            prepare.as_secs_f64() * 1000.0,
            publish.as_secs_f64() * 1000.0,
            reopen.as_secs_f64() * 1000.0,
            save.as_secs_f64() * 1000.0
        );
    }
    for (budget, fits) in BUDGETS.into_iter().zip(case.fits) {
        assert_eq!(verified_bytes <= budget, fits);
        let output = tempfile::tempdir_in(parent.path()).unwrap();
        let destination = Dir::open_ambient_dir(output.path(), ambient_authority()).unwrap();
        let recovered = output.path().join(RECOVERED_FOLDER);
        let history = RecoveryHistory::prepare_benchmark(&root, source_id, &tip, budget);
        let outcome = match history {
            Ok(history) => {
                assert!(fits, "{} unexpectedly fit {budget} bytes", case.label);
                assert_eq!(history.verified_bytes(), verified_bytes);
                Inspected::fresh_folder(&destination, RECOVERED_FOLDER).unwrap();
                snapshot.write_recovered(&destination, &history).unwrap();
                assert_eq!(git(&recovered, &["rev-list", "main"]), original_history);
                "accepted"
            }
            Err(error) => {
                assert!(!fits, "{} unexpectedly refused: {error}", case.label);
                assert_eq!(error.to_string(), BYTE_BUDGET_EXCEEDED);
                assert_eq!(fs::read_dir(output.path()).unwrap().count(), 0);
                "refused"
            }
        };
        assert_eq!(source_files(&sample), original_files);
        println!("budget: {},{budget},{outcome}", case.label);
    }
}

fn source_files(folder: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut files = std::collections::BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            files.extend(source_files(&path));
        } else {
            let bytes = fs::read(&path).unwrap();
            files.insert(path, bytes);
        }
    }
    files
}

fn seed_history(parent: &Path, commits: usize, paragraphs: usize) -> (PathBuf, String, usize) {
    let (sample, mut tip) = fixture(parent);
    let (mut writer, _) = Editable::open(&sample, Backend::Embedded).unwrap();
    let mut chapter_bytes = 0;
    for revision in 1..commits {
        let chapter = generated_chapter(revision, paragraphs);
        chapter_bytes = chapter.len();
        let saved = writer.save(&tip, ORIGINAL_ORDER, &chapter, OTHER).unwrap();
        assert!(saved.visible_files_current && saved.index_current);
        tip = saved.commit;
    }
    (sample, tip, chapter_bytes)
}

fn generated_chapter(revision: usize, paragraphs: usize) -> String {
    const WORDS: [&str; 16] = [
        "harbor", "lantern", "dawn", "quiet", "mist", "silver", "water", "distant", "birds",
        "shore", "current", "stone", "wind", "bridge", "trail", "moon",
    ];
    let mut state = 1_u32;
    let mut chapter = String::from(r#"{"type":"doc","content":["#);
    for paragraph in 0..paragraphs {
        if paragraph > 0 {
            chapter.push(',');
        }
        chapter.push_str(r#"{"type":"paragraph","content":[{"type":"text","text":""#);
        if paragraph == 0 {
            chapter.push_str(&format!("Revision {revision}. "));
        }
        for _ in 0..24 {
            // Stable synthetic text gives successive chapter blobs one small change each.
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            chapter.push_str(WORDS[(state >> 28) as usize]);
            chapter.push(' ');
        }
        chapter.push_str(r#""}]}"#);
    }
    chapter.push_str("]}");
    chapter
}

fn file_bytes(folder: &Path) -> u64 {
    let mut bytes = 0;
    for entry in fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        let metadata = entry.metadata().unwrap();
        if metadata.is_dir() {
            bytes += file_bytes(&entry.path());
        } else {
            bytes += metadata.len();
        }
    }
    bytes
}
