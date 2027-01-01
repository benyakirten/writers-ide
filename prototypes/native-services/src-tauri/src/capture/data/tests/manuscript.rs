//! Opt-in checks for the large fixture, independent of the packaged trial protocol.
use super::*;
use crate::local_project::{ReadMetrics, Sample};
use crate::plugin_native::capture::count::writer::{decode, ProjectWriter};
use std::time::{Duration, Instant};

// A chapter-local sequence makes regeneration independent of read order and Git IDs.
struct Prose(u32);

impl Prose {
    fn pick(&mut self, words: &'static [&'static str]) -> &'static str {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        words[(self.0 >> 16) as usize % words.len()]
    }

    fn passage(&mut self) -> String {
        let name = self.pick(&[
            "Ada", "Rowan", "Nell", "Isabel", "Sam", "Tobias", "Lin", "Mira",
        ]);
        let time = self.pick(&["dawn", "noon", "midnight", "sunrise", "dusk", "daybreak"]);
        let color = self.pick(&["red", "silver", "amber", "green", "blue", "violet", "black"]);
        let object = self.pick(&[
            "lamp", "compass", "notebook", "key", "parcel", "violin", "kite",
        ]);
        let from = self.pick(&[
            "orchard", "mill", "pier", "station", "inn", "workshop", "library",
        ]);
        let to = self.pick(&[
            "harbor",
            "bridge",
            "tower",
            "farm",
            "observatory",
            "market",
            "river",
        ]);
        let place = self.pick(&[
            "lighthouse",
            "ferry",
            "barn",
            "chapel",
            "warehouse",
            "school",
        ]);
        let animal = self.pick(&["fox", "hound", "heron", "sparrow", "owl", "cat", "deer"]);
        let sky = self.pick(&["clouds", "mist", "smoke", "leaves", "seeds", "snow"]);
        let land = self.pick(&["valley", "sea", "fields", "rooftops", "lake", "hills"]);
        // Two sentences of 13 and 14 words. Vary the phrasing without changing the budget.
        let first = match self.pick(&["journey", "discovery"]) {
            "journey" => format!(
                "At {time}, {name} carried the {color} {object} from the {from} to the {to}."
            ),
            _ => format!(
                "Leaving the {from} at {time}, {name} found a {color} {object} near the {to}."
            ),
        };
        format!("{first} Behind the old {place}, a patient {animal} watched the {sky} drift across the {land}.")
    }
}

fn document(number: usize, title: &str) -> String {
    let mut prose = Prose(number as u32);
    let paragraph =
        |text: &str| json!({"type":"paragraph","content":[{"type":"text","text":text}]});
    let mut content = vec![paragraph(title)];
    for _ in 0..37 {
        let text = format!("{} {}", prose.passage(), prose.passage());
        content.push(paragraph(&text));
    }
    json!({"type":"doc","content":content}).to_string()
}

fn words(bytes: &[u8]) -> usize {
    let blocks = result(bytes);
    let blocks = blocks.as_array().unwrap();
    assert_eq!(blocks.len(), 38);
    blocks
        .iter()
        .map(|block| {
            assert_eq!(block["kind"], "paragraph");
            let runs = block["runs"].as_array().unwrap();
            assert_eq!(runs.len(), 1);
            runs[0]["text"].as_str().unwrap().split_whitespace().count()
        })
        .sum()
}

#[test]
fn generated_chapter_has_a_stable_edit_target_and_distinct_prose() {
    let chapter = document(42, "Chapter 42");
    assert_eq!(chapter, document(42, "Chapter 42"));
    assert_ne!(chapter, document(43, "Chapter 42"));
    let bytes = authored::body(chapter.as_bytes()).unwrap();
    assert_eq!(words(&bytes), 2000);
    assert_eq!(result(&bytes)[0]["runs"][0]["text"], "Chapter 42");
}

struct Project {
    sample: Arc<Sample>,
    writer: ProjectWriter,
    operation: usize,
}

impl Project {
    fn call(&mut self, mut request: Value) -> Value {
        self.operation += 1;
        request["session"] = json!(HANDLE);
        request["operationId"] = json!(self.operation.to_string());
        request["v"] = json!(1);
        let raw = request.to_string();
        if request["op"] == "record" {
            println!("Record request: {} bytes", raw.len());
        }
        let request = decode(&raw).unwrap();
        let ticket = self.writer.admit(request, Instant::now()).unwrap();
        let work = self.writer.worker(self.sample.clone(), ticket);
        let done = std::thread::spawn(work).join().unwrap();
        result(&self.writer.settle(done, Instant::now()).unwrap())
    }

    fn capture(&mut self, position: &Value, live: bool, edit: Option<&str>) -> (Snapshot, Value) {
        let id = position["positionId"].as_str().unwrap();
        let pin = self.writer.baseline(HANDLE, id).unwrap();
        let mut upload = Upload::new(pin, live, RETAINED_LIMIT);
        if let Some(text) = edit {
            let plan = json!({"edits":[self.sample.initial]}).to_string();
            send(&mut upload, 0, plan.as_bytes()).unwrap();
            send(&mut upload, 1, text.as_bytes()).unwrap();
        } else if live {
            send(&mut upload, 0, EMPTY).unwrap();
        }
        let handle = crate::plugin_native::capture::token().unwrap();
        let (snapshot, description) = upload.finish(&handle).unwrap();
        snapshot.enable_pass(self.sample.clone()).unwrap();
        (snapshot, result(&description)["chapters"].clone())
    }

    fn record(
        &mut self,
        position: &Value,
        commit: &Value,
        chapters: &Value,
        text: &str,
        offset: usize,
    ) -> Value {
        let endpoint = |n: usize| json!({"chapter":self.sample.initial,"block":0,"offset":n,"affinity":"before"});
        self.call(
            json!({"op":"record","positionId":position["positionId"],"baseCommit":commit,
            "chapters":chapters,"edits":[{"id":self.sample.initial,"document":text}],
            "retiredChapterIds":[],"caret":{"before":endpoint(offset),"after":endpoint(offset+6)}}),
        )
    }
}

// Use the supplied versions to decide what to read. Recount each delivered chapter
// independently of the generator's word budget and of the TypeScript counter.
#[derive(Default)]
struct Recount(HashMap<String, (String, usize)>);

impl Recount {
    fn check(
        &mut self,
        (snapshot, chapters): (Snapshot, Value),
        total: usize,
        reads: usize,
        git: usize,
    ) {
        let metrics = ReadMetrics::default();
        snapshot.measure(metrics.clone());
        let chapters = chapters.as_array().unwrap();
        assert_eq!(chapters.len(), 100);
        let mut fetched = 0;
        for (i, chapter) in chapters.iter().enumerate() {
            let id = chapter["id"].as_str().unwrap();
            let version = chapter["contentVersion"].as_str().unwrap();
            if self.0.get(id).is_some_and(|(old, _)| old == version) {
                continue;
            }
            if reads == 1 {
                assert_eq!(i, 41);
            }
            let bytes = snapshot.read(id).unwrap();
            let count = words(&bytes);
            let title = if i == 41 {
                match total {
                    200_000 => "Chapter 42".to_owned(),
                    200_001 => "Chapter 42 extra".to_owned(),
                    200_002 => "Chapter 42 extra again".to_owned(),
                    _ => unreachable!(),
                }
            } else {
                format!("Chapter {}", i + 1)
            };
            let expected = document(i + 1, &title);
            let encoded = authored::body(expected.as_bytes()).unwrap();
            assert!(bytes == encoded, "unexpected body for chapter {}", i + 1);
            assert_eq!(count, if i == 41 { total - 198_000 } else { 2000 });
            self.0.insert(id.to_owned(), (version.to_owned(), count));
            fetched += 1;
        }
        assert_eq!(self.0.len(), 100);
        assert_eq!(self.0.values().map(|(_, n)| n).sum::<usize>(), total);
        assert_eq!((fetched, metrics.reads()), (reads, git));
        let scratch = snapshot.scratch_path();
        assert_eq!(scratch.is_some(), git != 0);
        snapshot.release_storage();
        if let Some(path) = scratch {
            let start = Instant::now();
            while metrics.cleanup().is_none()
                && !metrics.failed()
                && start.elapsed() < Duration::from_secs(5)
            {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(metrics.cleanup().is_some() && !metrics.failed());
            assert!(!path.try_exists().unwrap());
        }
    }
}

#[test]
#[ignore = "opt-in 200,000-word temporary Git project"]
fn manuscript_snapshots() {
    let sample = Arc::new(Sample::seeded(document).unwrap());
    let publication = sample.measured_publication().unwrap();
    let writer = ProjectWriter::new(HANDLE.into(), &sample);
    let mut project = Project {
        sample,
        writer,
        operation: 0,
    };
    let open = project.call(json!({"op":"open"}));
    let chapters = &open["outline"]["chapters"];
    let loaded = project.call(json!({"op":"chapter","positionId":open["positionId"],"chapterId":open["initialChapterId"]}));
    let seed = loaded["document"].as_str().unwrap();
    // Storage pretty-prints the authored JSON. The editor sends compact edits.
    let mut edited: Value = serde_json::from_str(seed).unwrap();
    let expected: Value = serde_json::from_str(&document(42, "Chapter 42")).unwrap();
    assert!(edited == expected);
    println!("Chapter 42 document: {} bytes", seed.len());
    edited["content"][0]["content"][0]["text"] = json!("Chapter 42 extra");
    let first = edited.to_string();
    edited["content"][0]["content"][0]["text"] = json!("Chapter 42 extra again");
    let second = edited.to_string();
    let mut live = Recount::default();
    let mut recorded = Recount::default();
    live.check(project.capture(&open, true, None), 200_000, 100, 100);
    let pinned = project.capture(&open, false, None);
    let a = project.record(&open, &open["outline"]["commit"], chapters, &first, 10);
    recorded.check(pinned, 200_000, 100, 100);
    live.check(project.capture(&a, true, None), 200_001, 1, 1);
    recorded.check(project.capture(&a, false, None), 200_001, 1, 1);
    live.check(project.capture(&a, true, Some(&second)), 200_002, 1, 0);
    recorded.check(project.capture(&a, false, None), 200_001, 0, 0);
    let b = project.record(&a, &a["revision"]["commit"], chapters, &second, 16);
    live.check(project.capture(&b, true, None), 200_002, 0, 0);
    recorded.check(project.capture(&b, false, None), 200_002, 1, 1);
    assert_eq!(project.writer.reads().unwrap(), 203);
    project.call(json!({"op":"close"}));
    assert_eq!(publication, project.sample.measured_publication().unwrap());
    // The cleanup worker reports removal just before releasing its sample reference.
    let start = Instant::now();
    while Arc::strong_count(&project.sample) != 1 {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(1));
    }
    Arc::into_inner(project.sample).unwrap().cleanup().unwrap();
}
