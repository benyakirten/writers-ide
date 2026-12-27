use std::{fmt::Write as _, path::PathBuf, time::Instant};

use git2::{Commit, FileMode, Oid, Repository, Signature, Tree};

use super::{Backend, MANIFEST, Path, Result, fs, git2_backend::Adapter, refresh_file};

mod branch_history;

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
fn catalog_first_open_does_not_require_unselected_chapter_bodies() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    let chapters = small_manuscript(root)?;
    let catalog = manifest(&chapters, 0);
    let tip = seed(root, &chapters, &catalog)?;
    let withheld = withhold_chapters(root, tip, &chapters)?;

    let opened = PinnedRevision::open(root)?;
    assert_eq!(opened.commit, tip);
    assert_eq!(opened.catalog, catalog);

    // Only the selected body is available. The other committed paths still exist in the tree.
    let (object, hidden) = &withheld[1];
    fs::rename(hidden, object)?;
    let selected = opened.read_chapter(&chapters[1].path)?;
    assert_eq!(selected, chapters[1].bytes);
    for chapter in [&chapters[0], &chapters[2]] {
        let error = opened.read_chapter(&chapter.path).unwrap_err();
        let error = error.downcast_ref::<git2::Error>().unwrap();
        assert_eq!(error.code(), git2::ErrorCode::NotFound);
    }
    Ok(())
}

#[test]
fn selecting_chapters_keeps_the_open_commit_when_main_advances() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    let chapters = small_manuscript(root)?;
    let catalog = manifest(&chapters, 0);
    let tip = seed(root, &chapters, &catalog)?;
    let opened = PinnedRevision::open(root)?;
    assert_eq!(opened.commit, tip);
    assert_eq!(opened.catalog, catalog);
    let first_selection = opened.read_chapter(&chapters[1].path)?;
    assert_eq!(first_selection, chapters[1].bytes);

    let newer_body = chapter_body(0, 1, 2);
    let newer_catalog = manifest(&chapters, 1);
    let newer_tip = save(root, tip, &chapters[0], &newer_body, &newer_catalog)?;
    assert_ne!(newer_tip, tip);
    fs::write(root.join(&chapters[0].path), b"Unsaved visible chapter")?;

    // This is the first request for the chapter that changed after Open.
    let second_selection = opened.read_chapter(&chapters[0].path)?;
    assert_eq!(second_selection, chapters[0].bytes);
    assert_eq!(opened.catalog, catalog);

    let reopened = PinnedRevision::open(root)?;
    assert_eq!(reopened.commit, newer_tip);
    assert_eq!(reopened.catalog, newer_catalog);
    let reopened_chapter = reopened.read_chapter(&chapters[0].path)?;
    assert_eq!(reopened_chapter, newer_body);
    assert_eq!(
        fs::read(root.join(&chapters[0].path))?,
        b"Unsaved visible chapter"
    );
    Ok(())
}

#[test]
fn saving_from_a_stale_pin_leaves_the_newer_save_and_local_draft_intact() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    let chapters = small_manuscript(root)?;
    let base_catalog = manifest(&chapters, 0);
    let base = seed(root, &chapters, &base_catalog)?;
    let editing = PinnedRevision::open(root)?;
    let competing = PinnedRevision::open(root)?;
    assert_eq!(editing.commit, base);
    assert_eq!(competing.commit, base);

    let edited = &chapters[0];
    let base_body = editing.read_chapter(&edited.path)?;
    let base_text = String::from_utf8(base_body)?;
    let draft_body = base_text
        .replace("revision 0000", "revision 0002")
        .into_bytes();
    assert_ne!(draft_body, base_text.as_bytes());
    let draft_catalog = editing.catalog.clone();
    let captured_body = draft_body.clone();
    let captured_catalog = draft_catalog.clone();

    let newer_body = chapter_body(0, 1, 2);
    let newer_catalog = manifest(&chapters, 1);
    let newer_tip = competing.save_chapter(edited, &newer_body, &newer_catalog)?;
    assert_ne!(draft_body, newer_body);
    assert_ne!(draft_catalog, newer_catalog);

    let error = editing
        .save_chapter(edited, &draft_body, &draft_catalog)
        .unwrap_err();
    let error = error.downcast_ref::<git2::Error>().unwrap();
    assert_eq!(error.code(), git2::ErrorCode::Modified);
    assert_eq!(draft_body, captured_body);
    assert_eq!(draft_catalog, captured_catalog);
    assert_eq!(editing.commit, base);
    assert_eq!(editing.read_chapter(&edited.path)?, base_text.as_bytes());

    let reopened = PinnedRevision::open(root)?;
    assert_eq!(reopened.commit, newer_tip);
    assert_eq!(reopened.catalog, newer_catalog);
    let saved_body = reopened.read_chapter(&edited.path)?;
    assert_eq!(saved_body, newer_body);
    assert_eq!(fs::read(root.join(MANIFEST))?, newer_catalog);
    assert_eq!(fs::read(root.join(&edited.path))?, newer_body);
    for chapter in &chapters[1..] {
        assert_eq!(fs::read(root.join(&chapter.path))?, chapter.bytes);
    }
    verify_history(root, newer_tip, base, 2)?;
    Ok(())
}

fn small_manuscript(root: &Path) -> Result<Vec<Chapter>> {
    Adapter::init(root)?;
    fs::create_dir(root.join(CHAPTERS))?;
    let chapters = (0..3).map(|id| Chapter::generate(id, 2)).collect();
    Ok(chapters)
}

fn withhold_chapters(
    root: &Path,
    tip: Oid,
    chapters: &[Chapter],
) -> Result<Vec<(PathBuf, PathBuf)>> {
    let repo = Repository::open(root)?;
    let tree = repo.find_commit(tip)?.tree()?;
    let mut withheld = Vec::new();
    for chapter in chapters {
        let entry = tree.get_path(&chapter.path)?;
        let id = entry.id().to_string();
        let (bucket, name) = id.split_at(2);
        let object = repo.path().join("objects").join(bucket).join(name);
        let hidden = object.with_extension("withheld");
        fs::rename(&object, &hidden)?;
        withheld.push((object, hidden));
    }
    Ok(withheld)
}

struct PinnedRevision {
    repo: Repository,
    commit: Oid,
    tree: Oid,
    catalog: Vec<u8>,
}

impl PinnedRevision {
    fn open(root: &Path) -> Result<Self> {
        let repo = Repository::open(root)?;
        let (commit, tree, catalog) = {
            let saved = repo.find_reference("refs/heads/main")?;
            let commit = saved.peel_to_commit()?;
            let tree = commit.tree()?;
            let catalog = read_blob(&repo, &tree, Path::new(MANIFEST))?;
            (commit.id(), tree.id(), catalog)
        };
        Ok(Self {
            repo,
            commit,
            tree,
            catalog,
        })
    }

    fn read_chapter(&self, path: &Path) -> Result<Vec<u8>> {
        let tree = self.repo.find_tree(self.tree)?;
        read_blob(&self.repo, &tree, path)
    }

    fn save_chapter(&self, chapter: &Chapter, body: &[u8], catalog: &[u8]) -> Result<Oid> {
        let root = self
            .repo
            .workdir()
            .ok_or("expected a generated working directory")?;
        save(root, self.commit, chapter, body, catalog)
    }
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

fn seed_commit(repo: &Repository, chapters: &[Chapter], catalog: &[u8]) -> Result<Oid> {
    let mut directory = repo.treebuilder(None)?;
    for chapter in chapters {
        let blob = repo.blob(&chapter.bytes)?;
        directory.insert(&chapter.name, blob, FileMode::Blob.into())?;
    }
    let directory = directory.write()?;
    commit(repo, None, None, directory, catalog)
}

fn seed(root: &Path, chapters: &[Chapter], catalog: &[u8]) -> Result<Oid> {
    let repo = Repository::open(root)?;
    let tip = seed_commit(&repo, chapters, catalog)?;
    publish(root, None, tip)?;
    for chapter in chapters {
        refresh_file(root, chapter.path.to_str().unwrap(), &chapter.bytes)?;
    }
    refresh_file(root, MANIFEST, catalog)?;
    Ok(tip)
}

fn prepare_chapter_commit(
    repo: &Repository,
    base: Oid,
    chapter: &Chapter,
    body: &[u8],
    catalog: &[u8],
) -> Result<Oid> {
    let parent = repo.find_commit(base)?;
    let root_tree = parent.tree()?;
    let chapter_tree = root_tree
        .get_name(CHAPTERS)
        .unwrap()
        .to_object(repo)?
        .peel_to_tree()?;
    let mut directory = repo.treebuilder(Some(&chapter_tree))?;
    let blob = repo.blob(body)?;
    directory.insert(&chapter.name, blob, FileMode::Blob.into())?;
    let directory = directory.write()?;
    commit(repo, Some(&parent), Some(&root_tree), directory, catalog)
}

fn save(root: &Path, base: Oid, chapter: &Chapter, body: &[u8], catalog: &[u8]) -> Result<Oid> {
    let repo = Repository::open(root)?;
    let tip = prepare_chapter_commit(&repo, base, chapter, body, catalog)?;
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
