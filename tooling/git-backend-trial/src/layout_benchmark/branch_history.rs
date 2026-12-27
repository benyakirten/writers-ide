use std::{fs, path::Path, time::Instant};

use git2::{Oid, Repository, Tree};

use super::{
    CHAPTERS, Chapter, MANIFEST, Result, chapter_body, manifest, milliseconds,
    prepare_chapter_commit, read_blob, seed_commit,
};

const SAVED: &str = "refs/wide/saved";
const ALTERNATES: &str = "refs/wide/undo";
const SAMPLES: usize = 51;

struct Workload {
    name: &'static str,
    chapters: usize,
    paragraphs: usize,
    history: usize,
    mounted: usize,
}

#[derive(Default)]
struct Timings {
    retain: Vec<f64>,
    undo: Vec<f64>,
    publish: Vec<f64>,
    reopen: Vec<f64>,
    first_body: Vec<f64>,
    branch: Vec<f64>,
}

#[derive(Default, PartialEq, Eq, Debug)]
struct Reads {
    bodies: usize,
    bytes: usize,
}

struct LoadedChapter<'a> {
    chapter: &'a Chapter,
    blob: Oid,
    body: Vec<u8>,
}

fn chapters_at(repo: &Repository, id: Oid) -> Result<Tree<'_>> {
    let tree = repo.find_commit(id)?.tree()?;
    Ok(tree
        .get_path(Path::new(CHAPTERS))?
        .to_object(repo)?
        .peel_to_tree()?)
}

fn chapter_blob(tree: &Tree, chapter: &Chapter) -> Result<Oid> {
    let entry = tree
        .get_name(&chapter.name)
        .ok_or("missing chapter entry")?;
    Ok(entry.id())
}

fn load<'a>(
    repo: &Repository,
    revision: Oid,
    mounted: &[&'a Chapter],
) -> Result<Vec<LoadedChapter<'a>>> {
    let tree = chapters_at(repo, revision)?;
    mounted
        .iter()
        .map(|&chapter| {
            let blob = chapter_blob(&tree, chapter)?;
            let body = repo.find_blob(blob)?.content().to_vec();
            Ok(LoadedChapter {
                chapter,
                blob,
                body,
            })
        })
        .collect()
}

fn switch(repo: &Repository, target: Oid, mounted: &mut [LoadedChapter<'_>]) -> Result<Reads> {
    let tree = chapters_at(repo, target)?;
    let mut reads = Reads::default();
    let mut replacements = Vec::new();
    for (index, entry) in mounted.iter().enumerate() {
        let blob = chapter_blob(&tree, entry.chapter)?;
        if blob != entry.blob {
            let body = repo.find_blob(blob)?.content().to_vec();
            reads.bodies += 1;
            reads.bytes += body.len();
            replacements.push((index, blob, body));
        }
    }
    for (index, blob, body) in replacements {
        mounted[index].blob = blob;
        mounted[index].body = body;
    }
    Ok(reads)
}

fn reference_target(repo: &Repository, name: &str) -> Result<Oid> {
    Ok(repo.find_reference(name)?.peel_to_commit()?.id())
}

fn retain(
    repo: &Repository,
    parent: Oid,
    chapter: &Chapter,
    body: &[u8],
    catalog: &[u8],
    name: &str,
) -> Result<Oid> {
    let id = prepare_chapter_commit(repo, parent, chapter, body, catalog)?;
    repo.reference(name, id, false, "retain generated history branch")?;
    Ok(id)
}

fn file_bytes(path: &Path) -> Result<u64> {
    let mut bytes = 0;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            bytes += file_bytes(&entry.path())?;
        } else {
            bytes += entry.metadata()?.len();
        }
    }
    Ok(bytes)
}

fn run_case(case: &Workload, samples: usize, report: bool) -> Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let seed_repo = Repository::init_bare(root)?;
    let mut chapters: Vec<_> = (0..case.chapters)
        .map(|index| Chapter::generate(index, case.paragraphs))
        .collect();
    let catalog = manifest(&chapters, 0);
    let mut a = seed_commit(&seed_repo, &chapters, &catalog)?;
    let seed_bytes = file_bytes(root)?;
    for revision in 1..=case.history {
        let body = chapter_body(0, revision, case.paragraphs);
        a = prepare_chapter_commit(&seed_repo, a, &chapters[0], &body, &catalog)?;
        chapters[0].bytes = body;
    }
    seed_repo.reference(SAVED, a, false, "publish generated baseline")?;
    let baseline_bytes = file_bytes(root)?;
    drop(seed_repo);

    let first = &chapters[0];
    let last = chapters.last().unwrap();
    let mounted: Vec<_> = chapters[..case.mounted - 1].iter().chain([last]).collect();
    let mut timings = Timings::default();
    let mut first_fork = None;
    for sample in 0..samples {
        let repo = Repository::open_bare(root)?;
        let base = case.history + 1 + sample;
        let b_body = chapter_body(0, base, case.paragraphs);
        let c_body = chapter_body(chapters.len() - 1, base, case.paragraphs);
        let b_ref = format!("{ALTERNATES}/fork-{sample:03}-b");
        let c_ref = format!("{ALTERNATES}/fork-{sample:03}-c");

        let start = Instant::now();
        let b = retain(&repo, a, first, &b_body, &catalog, &b_ref)?;
        timings.retain.push(milliseconds(start));
        let mut loaded = load(&repo, b, &mounted)?;
        let start = Instant::now();
        let back_to_a = switch(&repo, a, &mut loaded)?;
        timings.undo.push(milliseconds(start));
        assert_eq!(
            back_to_a,
            Reads {
                bodies: 1,
                bytes: first.bytes.len()
            }
        );
        assert_eq!(loaded[0].body, first.bytes);

        let start = Instant::now();
        let c = retain(&repo, a, last, &c_body, &catalog, &c_ref)?;
        timings.retain.push(milliseconds(start));
        switch(&repo, c, &mut loaded)?;
        assert_eq!(loaded.last().unwrap().body, c_body);
        switch(&repo, b, &mut loaded)?;
        assert_eq!(loaded[0].body, b_body);
        assert_eq!(loaded.last().unwrap().body, last.bytes);
        let start = Instant::now();
        repo.reference(SAVED, b, true, "save selected generated revision")?;
        timings.publish.push(milliseconds(start));
        if first_fork.is_none() {
            first_fork = Some((b_ref.clone(), c_ref.clone(), b, c));
        }
        drop(loaded);
        drop(repo);

        let start = Instant::now();
        let reopened = Repository::open_bare(root)?;
        let saved = reference_target(&reopened, SAVED)?;
        let saved_tree = reopened.find_commit(saved)?.tree()?;
        let saved_catalog = read_blob(&reopened, &saved_tree, Path::new(MANIFEST))?;
        timings.reopen.push(milliseconds(start));
        let start = Instant::now();
        let first_body = read_blob(&reopened, &saved_tree, &first.path)?;
        timings.first_body.push(milliseconds(start));
        assert_eq!(saved, b);
        assert_eq!(saved_catalog, catalog);
        assert_eq!(first_body, b_body);

        let reopened_b = reference_target(&reopened, &b_ref)?;
        let reopened_c = reference_target(&reopened, &c_ref)?;
        let reopened_a = reopened.find_commit(reopened_b)?.parent_id(0)?;
        assert_eq!((reopened_a, reopened_b, reopened_c), (a, b, c));
        assert_eq!(reopened.find_commit(reopened_c)?.parent_id(0)?, reopened_a);

        // Prime the already-loaded chapter set separately from the selective switch timing.
        let mut loaded = load(&reopened, saved, &mounted)?;
        let start = Instant::now();
        let to_c = switch(&reopened, reopened_c, &mut loaded)?;
        timings.branch.push(milliseconds(start));
        assert_eq!(
            to_c,
            Reads {
                bodies: 2,
                bytes: first.bytes.len() + c_body.len()
            }
        );
        for entry in &loaded {
            let expected = if entry.chapter.id == last.id {
                &c_body
            } else {
                &entry.chapter.bytes
            };
            assert_eq!(&entry.body, expected);
        }
        let to_a = switch(&reopened, reopened_a, &mut loaded)?;
        assert_eq!(
            to_a,
            Reads {
                bodies: 1,
                bytes: last.bytes.len()
            }
        );
        assert_eq!(loaded.last().unwrap().body, last.bytes);
        let to_b = switch(&reopened, reopened_b, &mut loaded)?;
        assert_eq!(
            to_b,
            Reads {
                bodies: 1,
                bytes: b_body.len()
            }
        );
        assert_eq!(loaded[0].body, b_body);
        assert_eq!(reference_target(&reopened, SAVED)?, b);
        verify_unchanged_entries(&reopened, a, b, first, &chapters)?;
        verify_unchanged_entries(&reopened, a, c, last, &chapters)?;
    }

    let repo = Repository::open_bare(root)?;
    let (first_b_ref, first_c_ref, first_b, first_c) = first_fork.unwrap();
    assert_eq!(reference_target(&repo, &first_b_ref)?, first_b);
    assert_eq!(reference_target(&repo, &first_c_ref)?, first_c);
    assert_eq!(
        repo.references_glob(&format!("{ALTERNATES}/*"))?.count(),
        samples * 2
    );
    if report {
        let history_bytes = (baseline_bytes - seed_bytes) as f64 / case.history as f64;
        let fork_bytes = (file_bytes(root)? - baseline_bytes) as f64 / (samples * 2) as f64;
        print!(
            "{},{},{},{},{},{samples}",
            case.name,
            case.chapters,
            case.mounted,
            first.bytes.len(),
            case.history
        );
        for values in [
            &mut timings.retain,
            &mut timings.undo,
            &mut timings.publish,
            &mut timings.reopen,
            &mut timings.first_body,
            &mut timings.branch,
        ] {
            values.sort_by(f64::total_cmp);
            let p50 = values[(values.len() * 50).div_ceil(100) - 1];
            let p95 = values[(values.len() * 95).div_ceil(100) - 1];
            print!(",{p50:.3},{p95:.3}");
        }
        println!(",{history_bytes:.0},{fork_bytes:.0}");
    }
    Ok(())
}

fn verify_unchanged_entries(
    repo: &Repository,
    base: Oid,
    next: Oid,
    edited: &Chapter,
    chapters: &[Chapter],
) -> Result<()> {
    let base_tree = chapters_at(repo, base)?;
    let next_tree = chapters_at(repo, next)?;
    for chapter in chapters {
        let changed = chapter_blob(&base_tree, chapter)? != chapter_blob(&next_tree, chapter)?;
        assert_eq!(changed, chapter.id == edited.id);
    }
    Ok(())
}

#[test]
fn branching_history_keeps_both_alternates_after_save_and_selective_reopen() -> Result<()> {
    run_case(
        &Workload {
            name: "smoke",
            chapters: 5,
            paragraphs: 2,
            history: 3,
            mounted: 2,
        },
        2,
        false,
    )
}

#[test]
#[ignore = "run explicitly to measure branching history on generated manuscripts"]
fn benchmark_branching_undo_git_objects() -> Result<()> {
    println!(
        "case,chapters,mounted,chapter_bytes,initial_edits,samples,retain_p50_ms,retain_p95_ms,undo_p50_ms,undo_p95_ms,publish_p50_ms,publish_p95_ms,reopen_catalog_p50_ms,reopen_catalog_p95_ms,first_body_p50_ms,first_body_p95_ms,b_to_c_p50_ms,b_to_c_p95_ms,bytes_per_linear_edit,bytes_per_fork_edit"
    );
    for case in [
        Workload {
            name: "novel-nearby",
            chapters: 64,
            paragraphs: 72,
            history: 60,
            mounted: 4,
        },
        Workload {
            name: "novel-retained",
            chapters: 64,
            paragraphs: 72,
            history: 60,
            mounted: 64,
        },
        Workload {
            name: "novel-deep-history",
            chapters: 64,
            paragraphs: 72,
            history: 600,
            mounted: 64,
        },
        Workload {
            name: "large-manuscript",
            chapters: 128,
            paragraphs: 180,
            history: 600,
            mounted: 128,
        },
    ] {
        run_case(&case, SAMPLES, true)?;
    }
    Ok(())
}
