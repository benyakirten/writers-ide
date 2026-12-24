use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use rusqlite::{params, Transaction};
use serde::Serialize;
use serde_json::{json, Value};

use crate::project_session::{CHAPTER_ID, CHAPTER_SIX_ID, NOTE_ID};

use super::{message, store};

const BOOKS: [(&str, &str); 3] = [
    ("book-a", "Book One"),
    ("book-b", "Book Two"),
    ("book-c", "The Unmapped Shore"),
];
const CHAPTERS_PER_BOOK: usize = 24;
const PARAGRAPHS: usize = 24;
pub(super) const CHAPTERS: usize = BOOKS.len() * CHAPTERS_PER_BOOK;
pub(super) const ITEM_COUNT: usize = BOOKS.len() + CHAPTERS + 2;
const OUTLINE_CHAPTERS: usize = 2_000;
const EXTRA_PARAGRAPHS: usize = 2_260;
pub(super) const CURRENT_ENDING: &str = "After the explicit page break.";
// The first edit on the active 61-point branch is its last Chapter Five edit.
pub(super) const ACTIVE_CHAPTER_VERSION: i64 = 44;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BenchmarkSize {
    Points61,
    Points601,
}

impl BenchmarkSize {
    pub const fn points(self) -> i64 {
        match self {
            Self::Points61 => 61,
            Self::Points601 => 601,
        }
    }

    fn trunk_edits(self) -> usize {
        (self.points() as usize - 1) / 10
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadBenchmarkProfile {
    Baseline,
    Chapter,
    Outline,
}

impl LoadBenchmarkProfile {
    #[cfg(feature = "desktop")]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "baseline" => Some(Self::Baseline),
            "chapter" => Some(Self::Chapter),
            "outline" => Some(Self::Outline),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::Chapter => "chapter",
            Self::Outline => "outline",
        }
    }

    pub(super) fn item_count(self) -> usize {
        match self {
            Self::Baseline | Self::Chapter => ITEM_COUNT,
            Self::Outline => ITEM_COUNT + OUTLINE_CHAPTERS,
        }
    }

    pub(super) fn chapter_byte_range(self) -> std::ops::RangeInclusive<usize> {
        match self {
            Self::Baseline | Self::Outline => 8 * 1024..=13 * 1024,
            Self::Chapter => 960 * 1024..=1088 * 1024,
        }
    }
}

pub(super) fn seed(
    tx: &Transaction<'_>,
    size: BenchmarkSize,
    profile: Option<LoadBenchmarkProfile>,
) -> Result<(), String> {
    tx.execute("INSERT INTO points VALUES (1, NULL)", [])
        .map_err(message)?;
    for (position, (id, title)) in BOOKS.into_iter().enumerate() {
        insert_root_item(tx, id, title, "book", None, position, None)?;
    }
    insert_root_item(
        tx,
        NOTE_ID,
        "Research note",
        "note",
        None,
        BOOKS.len(),
        Some("Check whether Inés can cross from the café to the quay at low tide."),
    )?;
    insert_root_item(
        tx,
        "research-2",
        "Ferry ledger",
        "note",
        Some("book-a"),
        CHAPTERS_PER_BOOK,
        Some("Maël buys a return ticket on Thursday. Keep the dated stub for the last scene."),
    )?;
    let mut prose = Prose(0x6a09_e667);
    for slot in 0..CHAPTERS {
        let id = chapter_id(slot);
        let position = slot % CHAPTERS_PER_BOOK;
        let title = match id.as_str() {
            CHAPTER_ID => "Chapter Five".into(),
            CHAPTER_SIX_ID => "Chapter Six".into(),
            _ => format!("Chapter {}: {}", position + 1, prose.sample(&PLACES)),
        };
        let parent = BOOKS[slot / CHAPTERS_PER_BOOK].0;
        let expand = profile == Some(LoadBenchmarkProfile::Chapter) && id == CHAPTER_ID;
        let body = initial_chapter(&id, &title, &mut prose, expand)?;
        insert_root_item(
            tx,
            &id,
            &title,
            "chapter",
            Some(parent),
            position,
            Some(&body),
        )?;
    }

    if profile == Some(LoadBenchmarkProfile::Outline) {
        seed_outline(tx)?;
    }

    let item_count = profile.map_or(ITEM_COUNT, LoadBenchmarkProfile::item_count);
    let trunk = size.trunk_edits();
    let mut point = 1;
    let fork = seed_path(tx, &mut point, 1, 0, trunk, item_count)?;
    for branch in 1..=3 {
        seed_path(tx, &mut point, fork, branch, trunk * 3, item_count)?;
    }
    tx.execute("INSERT INTO head VALUES (1, ?1, ?1)", [point])
        .map_err(message)?;
    Ok(())
}

fn seed_outline(tx: &Transaction<'_>) -> Result<(), String> {
    for index in 0..OUTLINE_CHAPTERS {
        let id = format!("outline-chapter-{:04}", index + 1);
        let title = format!("Shore journal {}", index + 1);
        let text = format!("{title}. The harbor watch records another tide.");
        let body = json!([{"type":"paragraph", "content":[{"type":"text", "text":text}]}]);
        insert_root_item(
            tx,
            &id,
            &title,
            "chapter",
            Some("book-c"),
            CHAPTERS_PER_BOOK + index,
            Some(&body.to_string()),
        )?;
    }
    Ok(())
}

fn insert_root_item(
    tx: &Transaction<'_>,
    id: &str,
    title: &str,
    kind: &str,
    parent: Option<&str>,
    position: usize,
    body: Option<&str>,
) -> Result<(), String> {
    tx.execute(
        "INSERT INTO items VALUES (?1, ?2, ?3)",
        params![id, title, kind],
    )
    .map_err(message)?;
    tx.execute(
        "INSERT INTO placements VALUES (?1, 1, ?2, ?3)",
        params![id, parent, position as i64],
    )
    .map_err(message)?;
    if let Some(text) = body {
        store::insert_body(tx, id, 1, text)?;
    }
    let version = body.map(|_| 1);
    tx.execute(
        "INSERT INTO point_items VALUES (1, ?1, 1, ?2)",
        params![id, version],
    )
    .map_err(message)?;
    Ok(())
}

fn chapter_id(slot: usize) -> String {
    match slot {
        4 => CHAPTER_ID.into(),
        5 => CHAPTER_SIX_ID.into(),
        _ => format!(
            "{}-chapter-{}",
            BOOKS[slot / CHAPTERS_PER_BOOK].0,
            slot % CHAPTERS_PER_BOOK + 1
        ),
    }
}

fn initial_chapter(
    id: &str,
    title: &str,
    prose: &mut Prose,
    expand: bool,
) -> Result<String, String> {
    let (opening, page_break, ending) = if id == CHAPTER_ID {
        let mut seed = store::linked_chapter_blocks()?;
        seed[2]["content"][0]["text"] = json!(store::OLDER_DRAFT);
        (seed[0].take(), seed[1].take(), seed[2].take())
    } else {
        let opening = json!({"type":"paragraph", "content":[
            {"type":"text", "text":title, "marks":[{"type":"bold"}]}
        ]});
        let ending = json!({"type":"paragraph", "content":[
            {"type":"text", "text":"The ferry returns after the explicit page break."}
        ]});
        (opening, json!({"type":"pageEnd"}), ending)
    };
    let mut blocks = vec![opening];
    for index in 0..PARAGRAPHS {
        if index == PARAGRAPHS / 2 {
            blocks.push(page_break.clone());
        }
        blocks.push(prose.paragraph(index));
    }
    if expand {
        // Keep the original edit positions and the generator for other chapters unchanged.
        let mut extra_prose = Prose(0xbb67_ae85);
        for index in 0..EXTRA_PARAGRAPHS {
            blocks.push(extra_prose.paragraph(index));
        }
    }
    blocks.push(ending);
    Ok(Value::Array(blocks).to_string())
}

fn seed_path(
    tx: &Transaction<'_>,
    next: &mut i64,
    mut parent: i64,
    branch: usize,
    length: usize,
    item_count: usize,
) -> Result<i64, String> {
    for step in 0..length {
        *next += 1;
        let point = *next;
        tx.execute("INSERT INTO points VALUES (?1, ?2)", params![point, parent])
            .map_err(message)?;
        // Like the Node workload, each path changes a chapter, a note, or a placement.
        let (placement, body) = if branch != 0 && step == length / 2 {
            let id = chapter_id(0);
            store::insert_placement(tx, &id, parent, point, "book-b")?;
            (Some(id), None)
        } else {
            (None, Some(seed_body_edit(tx, parent, point, branch, step)?))
        };
        let copied = tx
            .execute(
                "INSERT INTO point_items (point, item_id, placement_version, body_version)
             SELECT ?1, item_id,
                    CASE WHEN item_id = ?2 THEN ?1 ELSE placement_version END,
                    CASE WHEN item_id = ?3 THEN ?1 ELSE body_version END
             FROM point_items WHERE point = ?4",
                params![point, placement, body, parent],
            )
            .map_err(message)?;
        if copied != item_count {
            return Err("unexpected benchmark base item count".into());
        }
        parent = point;
    }
    Ok(parent)
}

fn seed_body_edit(
    tx: &Transaction<'_>,
    parent: i64,
    point: i64,
    branch: usize,
    step: usize,
) -> Result<String, String> {
    let id = if step % 7 == 4 {
        NOTE_ID.into()
    } else if step == 0 {
        CHAPTER_ID.into()
    } else {
        chapter_id((step * 13 + branch * 7) % CHAPTERS)
    };
    let (_, mut text) = store::body_at(tx, parent, &id)?;
    if id == NOTE_ID {
        text.push_str(" Check the stairs above the quay after the evening bell.");
    } else {
        let mut blocks: Vec<Value> = serde_json::from_str(&text).map_err(message)?;
        if point == 2 {
            let ending = blocks.last_mut().expect("seeded chapter has an ending");
            ending["content"][0]["text"] = json!(CURRENT_ENDING);
        }
        let index = step * 5 % PARAGRAPHS;
        let offset = usize::from(index >= PARAGRAPHS / 2);
        let run = &mut blocks[1 + index + offset]["content"][0]["text"];
        let prose = run.as_str().expect("seeded paragraph starts with text");
        *run = json!(format!("{prose} {}", REVISIONS[branch]));
        text = serde_json::to_string(&blocks).map_err(message)?;
    }
    store::insert_body(tx, &id, point, &text)?;
    Ok(id)
}

struct Prose(u32);

impl Prose {
    fn sample<'a>(&mut self, choices: &[&'a str]) -> &'a str {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let index = (u64::from(self.0) * choices.len() as u64) >> 32;
        choices[index as usize]
    }

    fn paragraph(&mut self, index: usize) -> Value {
        let name = self.sample(&PEOPLE);
        let place = self.sample(&PLACES);
        let detail = self.sample(&DETAILS);
        let object = self.sample(&OBJECTS);
        let dialogue = self.sample(&DIALOGUE);
        let ending = self.sample(&ENDINGS);
        let opening = format!("By the time {name} reached {place}, {detail}. Inside, {object} lay beside the empty cup. {name} drew the door to but left it unlatched. ");
        let runs = if index.is_multiple_of(4) {
            let mark = if index.is_multiple_of(8) {
                "italic"
            } else {
                "bold"
            };
            json!([
                {"type":"text", "text":opening},
                {"type":"text", "text":dialogue, "marks":[{"type":mark}]},
                {"type":"text", "text":format!(" {ending}")}
            ])
        } else {
            json!([{"type":"text", "text":format!("{opening}{dialogue} {ending}")}])
        };
        json!({"type":"paragraph", "content":runs})
    }
}

const PEOPLE: [&str; 5] = ["Inés", "Maël", "Noor", "Sofía", "Aïcha"];
const PLACES: [&str; 5] = [
    "the shuttered ferry office",
    "the arcade beneath the Hôtel du Port",
    "the path along the old seawall",
    "the steps behind the glasshouse",
    "the café at the end of the quay",
];
const DETAILS: [&str; 5] = [
    "rain was ticking against the copper awnings",
    "the tide had left a fringe of pale weed on the stones",
    "someone was playing a waltz on an upright piano",
    "wind from the estuary smelled of oranges and coal smoke",
    "a loose shutter knocked twice and fell still",
];
const OBJECTS: [&str; 5] = [
    "a paper key folded into the map",
    "a silver button with a chipped rim",
    "a ferry ticket dated for the wrong year",
    "a receipt from a shop that no longer existed",
    "a photograph with the names scratched out",
];
const DIALOGUE: [&str; 5] = [
    "« On verra demain. »",
    "“The bell hasn’t rung for us yet.”",
    "“Leave the window open a little.”",
    "“That’s not the name she gave me.”",
    "“Listen — there it is again.”",
];
const ENDINGS: [&str; 5] = [
    "The road back would be under water by dawn, but the ferryman had promised to wait until the last light went out.",
    "Across the water a kitchen window went dark. It was the only sign that anyone on the other shore had heard them.",
    "The clock above the bakery was running slow again. There was still time to cross the square before the shop closed.",
    "Beyond the wall the sea kept its own time, and the thin line of wet sand was already narrowing toward the steps.",
    "A light moved behind the curtains upstairs. Whoever lived there still hadn’t learned which boards creaked on the landing.",
];
const REVISIONS: [&str; 4] = [
    "For a moment the whole room smelled of wet wool.",
    "By then the ferry had already slipped its mooring.",
    "This time the light in the upstairs room stayed on.",
    "She waited for an answer, but the steps outside were empty.",
];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkStats {
    pub points: i64,
    pub items: i64,
    pub bodies: i64,
    pub references: i64,
    pub body_bytes: i64,
    pub database_bytes: u64,
    pub wal_bytes: u64,
    pub page_bytes: i64,
}

pub(super) fn stats(root: &Path) -> Result<BenchmarkStats, String> {
    let mut connection = store::reader(root)?;
    let tx = connection.transaction().map_err(message)?;
    let (points, items, bodies, references, body_bytes) = tx
        .query_row(
            "SELECT (SELECT COUNT(*) FROM points), (SELECT COUNT(*) FROM items),
                (SELECT COUNT(*) FROM bodies), (SELECT COUNT(*) FROM point_items),
                (SELECT SUM(length(CAST(text AS BLOB))) FROM bodies)",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .map_err(message)?;
    let page_count: i64 = tx
        .query_row("PRAGMA page_count", [], |row| row.get(0))
        .map_err(message)?;
    let page_size: i64 = tx
        .query_row("PRAGMA page_size", [], |row| row.get(0))
        .map_err(message)?;
    tx.commit().map_err(message)?;
    let database_bytes = fs::metadata(root.join(store::DB_NAME))
        .map_err(message)?
        .len();
    let wal_path = root.join(format!("{}-wal", store::DB_NAME));
    let wal_bytes = match fs::metadata(wal_path) {
        Ok(metadata) => metadata.len(),
        Err(cause) if cause.kind() == ErrorKind::NotFound => 0,
        Err(cause) => return Err(message(cause)),
    };
    Ok(BenchmarkStats {
        points,
        items,
        bodies,
        references,
        body_bytes,
        database_bytes,
        wal_bytes,
        page_bytes: page_count * page_size,
    })
}
