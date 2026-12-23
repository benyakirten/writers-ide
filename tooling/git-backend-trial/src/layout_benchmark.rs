use std::{fmt::Write as _, path::PathBuf, time::Instant};

use git2::{Commit, FileMode, Oid, Repository, Signature, Tree};

use super::{Backend, MANIFEST, Path, Result, fs, git2_backend::Adapter, refresh_file};

const CHAPTERS: &str = "chapters";
const SAMPLES: usize = 7;

struct Case {
    name: &'static str,
    chapters: usize,
    paragraphs: usize,
    history: usize,
}

struct Chapter {
    id: String,
    name: String,
    path: PathBuf,
    bytes: Vec<u8>,
}

#[derive(Default)]
struct Timings {
    save_ms: Vec<f64>,
    catalog_ms: Vec<f64>,
    selected_ms: Vec<f64>,
    full_ms: Vec<f64>,
}

#[test]
fn visible_git_layout_preserves_saved_bytes_and_ancestry() -> Result<()> {
    run_case(
        &Case {
            name: "smoke",
            chapters: 3,
            paragraphs: 2,
            history: 3,
        },
        2,
    )
}

#[test]
#[ignore = "run explicitly to measure generated manuscripts"]
fn benchmark_visible_git_layout() -> Result<()> {
    let cases = [
        Case {
            name: "baseline",
            chapters: 24,
            paragraphs: 80,
            history: 61,
        },
        Case {
            name: "more-chapters",
            chapters: 96,
            paragraphs: 80,
            history: 61,
        },
        Case {
            name: "larger-chapters",
            chapters: 24,
            paragraphs: 640,
            history: 61,
        },
        Case {
            name: "deeper-history",
            chapters: 24,
            paragraphs: 80,
            history: 601,
        },
    ];
    println!(
        "case,chapters,chapter_bytes,visible_bytes,initial_commits,samples,save_ms,catalog_ms,selected_ms,full_reopen_ms"
    );
    for case in cases {
        run_case(&case, SAMPLES)?;
    }
    Ok(())
}

fn run_case(case: &Case, samples: usize) -> Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    Adapter::init(root)?;
    fs::create_dir(root.join(CHAPTERS))?;
    let chapters: Vec<_> = (0..case.chapters)
        .map(|id| Chapter::generate(id, case.paragraphs))
        .collect();
    let catalog = manifest(&chapters, 0);
    let mut tip = seed(root, &chapters, &catalog)?;
    let first_commit = tip;
    for revision in 1..case.history {
        let body = chapter_body(0, revision, case.paragraphs);
        let catalog = manifest(&chapters, revision);
        tip = save(root, tip, &chapters[0], &body, &catalog)?;
    }

    let mut timings = Timings::default();
    for revision in case.history..case.history + samples {
        let body = chapter_body(0, revision, case.paragraphs);
        let catalog = manifest(&chapters, revision);
        let base = tip;
        let start = Instant::now();
        tip = save(root, base, &chapters[0], &body, &catalog)?;
        timings.save_ms.push(milliseconds(start));
        measure_reopen(root, &chapters, &body, &catalog, tip, base, &mut timings)?;
    }
    verify_history(root, tip, first_commit, case.history + samples)?;

    let chapter_bytes = chapters[0].bytes.len();
    let visible_bytes = catalog.len()
        + chapters
            .iter()
            .map(|chapter| chapter.bytes.len())
            .sum::<usize>();
    println!(
        "{},{},{chapter_bytes},{visible_bytes},{},{samples},{:.3},{:.3},{:.3},{:.3}",
        case.name,
        case.chapters,
        case.history,
        median(&mut timings.save_ms),
        median(&mut timings.catalog_ms),
        median(&mut timings.selected_ms),
        median(&mut timings.full_ms),
    );
    Ok(())
}

impl Chapter {
    fn generate(number: usize, paragraphs: usize) -> Self {
        let id = format!("chapter-{number:03}");
        let name = format!("{id}.json");
        let path = Path::new(CHAPTERS).join(&name);
        let bytes = chapter_body(number, 0, paragraphs);
        Self {
            id,
            name,
            path,
            bytes,
        }
    }
}

fn chapter_body(number: usize, revision: usize, paragraphs: usize) -> Vec<u8> {
    const WORDS: [&str; 8] = [
        "harbor", "candle", "silver", "stream", "forest", "breeze", "bridge", "summer",
    ];
    let mut state = number as u32 + 1;
    let mut document = format!(
        r#"{{"type":"doc","content":[{{"type":"heading","attrs":{{"level":2}},"content":[{{"type":"text","text":"Chapter {number:03}, revision {revision:04}"}}]}}"#
    );
    for _ in 0..paragraphs {
        document.push_str(r#",{"type":"paragraph","content":[{"type":"text","text":""#);
        for word in 0..20 {
            if word > 0 {
                document.push(' ');
            }
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            document.push_str(WORDS[(state >> 29) as usize]);
        }
        document.push_str(r#""}]}"#);
    }
    document.push_str("]}\n");
    document.into_bytes()
}

fn manifest(chapters: &[Chapter], revision: usize) -> Vec<u8> {
    let mut order: Vec<_> = chapters.iter().collect();
    if !revision.is_multiple_of(2) {
        order.swap(0, 1);
    }
    let mut catalog = String::from("{\n  \"chapters\": [\n");
    for (index, chapter) in order.into_iter().enumerate() {
        if index > 0 {
            catalog.push_str(",\n");
        }
        write!(
            catalog,
            "    {{\"id\":\"{}\",\"path\":\"{CHAPTERS}/{}\"}}",
            chapter.id, chapter.name
        )
        .unwrap();
    }
    catalog.push_str("\n  ]\n}\n");
    catalog.into_bytes()
}

fn seed(root: &Path, chapters: &[Chapter], catalog: &[u8]) -> Result<Oid> {
    let repo = Repository::open(root)?;
    let mut directory = repo.treebuilder(None)?;
    for chapter in chapters {
        let blob = repo.blob(&chapter.bytes)?;
        directory.insert(&chapter.name, blob, FileMode::Blob.into())?;
    }
    let directory = directory.write()?;
    let tip = commit(&repo, None, None, directory, catalog)?;
    publish(root, None, tip)?;
    for chapter in chapters {
        refresh_file(root, chapter.path.to_str().unwrap(), &chapter.bytes)?;
    }
    refresh_file(root, MANIFEST, catalog)?;
    Ok(tip)
}

fn save(root: &Path, base: Oid, chapter: &Chapter, body: &[u8], catalog: &[u8]) -> Result<Oid> {
    let repo = Repository::open(root)?;
    let parent = repo.find_commit(base)?;
    let root_tree = parent.tree()?;
    let chapter_tree = root_tree
        .get_name(CHAPTERS)
        .unwrap()
        .to_object(&repo)?
        .peel_to_tree()?;
    let mut directory = repo.treebuilder(Some(&chapter_tree))?;
    let blob = repo.blob(body)?;
    directory.insert(&chapter.name, blob, FileMode::Blob.into())?;
    let directory = directory.write()?;
    let tip = commit(&repo, Some(&parent), Some(&root_tree), directory, catalog)?;
    publish(root, Some(base), tip)?;
    refresh_file(root, chapter.path.to_str().unwrap(), body)?;
    refresh_file(root, MANIFEST, catalog)?;
    Ok(tip)
}

fn commit(
    repo: &Repository,
    parent: Option<&Commit<'_>>,
    base: Option<&Tree<'_>>,
    directory: Oid,
    catalog: &[u8],
) -> Result<Oid> {
    let manifest = repo.blob(catalog)?;
    let mut root = repo.treebuilder(base)?;
    root.insert(MANIFEST, manifest, FileMode::Blob.into())?;
    root.insert(CHAPTERS, directory, FileMode::Tree.into())?;
    let root = root.write()?;
    let tree = repo.find_tree(root)?;
    let signature = Signature::now("Writer's IDE Git Trial", "git-trial@example.invalid")?;
    Ok(repo.commit(
        None,
        &signature,
        &signature,
        "Save generated manuscript",
        &tree,
        parent.as_slice(),
    )?)
}

fn publish(root: &Path, base: Option<Oid>, tip: Oid) -> Result<()> {
    let base = base.map(|oid| oid.to_string());
    Adapter::publish(root, base.as_deref(), &tip.to_string())
}

fn measure_reopen(
    root: &Path,
    chapters: &[Chapter],
    body: &[u8],
    catalog: &[u8],
    tip: Oid,
    base: Oid,
    timings: &mut Timings,
) -> Result<()> {
    let start = Instant::now();
    let repo = Repository::open(root)?;
    let commit = repo.head()?.peel_to_commit()?;
    let tree = commit.tree()?;
    let saved_catalog = read_blob(&repo, &tree, Path::new(MANIFEST))?;
    timings.catalog_ms.push(milliseconds(start));

    let selected_start = Instant::now();
    let saved_body = read_blob(&repo, &tree, &chapters[0].path)?;
    timings.selected_ms.push(milliseconds(selected_start));
    let remaining = chapters[1..]
        .iter()
        .map(|chapter| read_blob(&repo, &tree, &chapter.path));
    let remaining = remaining.collect::<Result<Vec<_>>>()?;
    timings.full_ms.push(milliseconds(start));

    assert_eq!(commit.id(), tip);
    assert_eq!(commit.parent_count(), 1);
    assert_eq!(commit.parent_id(0)?, base);
    assert_eq!(saved_catalog, catalog);
    assert_eq!(saved_body, body);
    assert_eq!(fs::read(root.join(MANIFEST))?, catalog);
    assert_eq!(fs::read(root.join(&chapters[0].path))?, body);
    for (saved, chapter) in remaining.iter().zip(&chapters[1..]) {
        assert_eq!(saved, &chapter.bytes);
        assert_eq!(fs::read(root.join(&chapter.path))?, chapter.bytes);
    }
    Ok(())
}

fn read_blob(repo: &Repository, tree: &Tree<'_>, path: &Path) -> Result<Vec<u8>> {
    let entry = tree.get_path(path)?;
    let blob = repo.find_blob(entry.id())?;
    Ok(blob.content().to_vec())
}

fn verify_history(root: &Path, tip: Oid, first_commit: Oid, count: usize) -> Result<()> {
    let repo = Repository::open(root)?;
    let mut walk = repo.revwalk()?;
    walk.push(tip)?;
    let commits = walk.collect::<std::result::Result<Vec<_>, _>>()?;
    assert_eq!(commits.len(), count);
    assert_eq!(commits.last(), Some(&first_commit));
    Ok(())
}

fn milliseconds(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    if values.len().is_multiple_of(2) {
        (values[middle - 1] + values[middle]) / 2.0
    } else {
        values[middle]
    }
}
