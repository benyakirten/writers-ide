use rusqlite::Connection;
use serde_json::{json, Value};

use super::*;
use crate::project_session::{CHAPTER_ID, CHAPTER_SIX_ID, NOTE_ID};

fn request(revision: i64, point: i64, action: Value) -> SaveRequest {
    serde_json::from_value(
        json!({"expectedRevision": revision, "expectedPoint": point, "action": action}),
    )
    .unwrap()
}

fn grouped(chapter: &str) -> SaveRequest {
    request(
        2,
        2,
        json!({"kind":"append", "chapter":chapter, "note":"Nouveau repère 📝", "moveTo":"book-b"}),
    )
}

fn changed_chapter(reader: &Reader) -> String {
    let body = reader.body(2, CHAPTER_ID).unwrap();
    let mut blocks: Vec<Value> = serde_json::from_str(&body.text).unwrap();
    blocks.push(json!({"type":"paragraph", "content":[{"type":"text", "text":"Captured prose."}]}));
    serde_json::to_string(&blocks).unwrap()
}

fn wait_for_pause(fixture: &IncrementalFixture) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !fixture.paused() {
        assert!(Instant::now() < deadline, "native write never paused");
        thread::sleep(Duration::from_millis(2));
    }
}

fn active(reader: &Reader) -> (i64, i64, Option<i64>) {
    let catalog = reader.catalog(None).unwrap();
    assert_eq!(catalog.point, catalog.saved_point);
    (catalog.revision, catalog.point, catalog.parent)
}

fn item(catalog: &Catalog, id: &str) -> Value {
    let item = catalog.items.iter().find(|item| item.id == id).unwrap();
    serde_json::to_value(item).unwrap()
}

fn row_counts(reader: &Reader) -> (i64, i64, i64, i64) {
    let connection = Connection::open(reader.root.path().join(store::DB_NAME)).unwrap();
    connection
        .query_row(
            "SELECT (SELECT COUNT(*) FROM points), (SELECT COUNT(*) FROM bodies),
                (SELECT COUNT(*) FROM placements), (SELECT COUNT(*) FROM point_items)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap()
}

fn complete(fixture: &IncrementalFixture, request: SaveRequest) -> Result<SaveReceipt, String> {
    fixture
        .submit(request, false, false)
        .unwrap()
        .blocking_recv()
        .unwrap()
}

#[test]
fn catalog_is_body_independent_and_body_lookup_is_exact() {
    let fixture = IncrementalFixture::start().unwrap();
    let reader = fixture.reader().unwrap();
    assert_eq!(active(&reader), (2, 2, Some(1)));
    let historic = reader.catalog(Some(1)).unwrap();
    let value = serde_json::to_value(&historic).unwrap();
    assert_eq!(value.as_object().unwrap().len(), 6);
    assert_eq!(value["revision"], 2);
    assert_eq!(value["savedPoint"], 2);
    assert_eq!(value["point"], 1);
    assert!(value["parent"].is_null());
    assert!(value["readMs"].as_f64().unwrap() >= 0.0);
    assert_eq!(historic.items.len(), 5);
    assert_eq!(
        item(&historic, "book-a"),
        json!({"id":"book-a", "title":"Book One", "parentId":null, "position":0, "kind":"book", "bodyVersion":null})
    );
    assert_eq!(item(&historic, CHAPTER_ID)["parentId"], "book-a");
    assert_eq!(item(&historic, CHAPTER_SIX_ID)["parentId"], "book-a");
    let first = reader.body(1, CHAPTER_ID).unwrap();
    let latest = reader.body(2, CHAPTER_ID).unwrap();
    assert_eq!((first.version, latest.version), (1, 2));
    assert_ne!(first.text, latest.text);
    assert!(latest.text.contains("\"type\":\"bold\""));
    assert!(latest.text.contains("\"type\":\"pageEnd\""));
    assert!(latest.text.contains("#research-1"));
    assert!(reader.body(3, CHAPTER_ID).is_err());
    assert!(reader.body(2, "book-a").is_err());

    let connection = Connection::open(reader.root.path().join(store::DB_NAME)).unwrap();
    connection.execute_batch("PRAGMA foreign_keys = OFF; UPDATE bodies SET text = zeroblob(4194305) WHERE item_id = 'research-1' AND version = 2;").unwrap();
    assert!(reader.body(2, NOTE_ID).is_err());
    assert_eq!(reader.body(2, CHAPTER_ID).unwrap().text, latest.text);
    assert!(reader.body(1, NOTE_ID).is_ok());
    connection.execute_batch("DROP TABLE bodies;").unwrap();
    assert_eq!(reader.catalog(Some(1)).unwrap().items, historic.items);
    assert_eq!(active(&reader), (2, 2, Some(1)));
}

#[test]
fn grouped_save_is_invisible_until_commit_and_undo_only_moves_the_pointer() {
    let fixture = IncrementalFixture::start().unwrap();
    let reader = fixture.reader().unwrap();
    let chapter = changed_chapter(&reader);
    let old_catalog = reader.catalog(None).unwrap();
    let old_chapter = reader.body(2, CHAPTER_ID).unwrap();
    let old_note = reader.body(2, NOTE_ID).unwrap();
    let six = reader.body(2, CHAPTER_SIX_ID).unwrap();
    let initial_counts = row_counts(&reader);
    assert!(reader.verify_smoke().is_err());
    let pending = fixture.submit(grouped(&chapter), true, false).unwrap();
    wait_for_pause(&fixture);
    assert_eq!(active(&reader), (2, 2, Some(1)));
    assert_eq!(row_counts(&reader), initial_counts);
    assert!(reader.catalog(Some(3)).is_err());
    assert!(reader.body(3, CHAPTER_ID).is_err());
    assert_eq!(reader.body(2, NOTE_ID).unwrap().text, old_note.text);
    assert!(fixture
        .submit(grouped(&chapter), false, false)
        .unwrap_err()
        .contains("busy"));
    fixture.release().unwrap();
    let receipt = pending.blocking_recv().unwrap().unwrap();
    let serialized = serde_json::to_value(&receipt).unwrap();
    assert_eq!(serialized.as_object().unwrap().len(), 9);
    assert_eq!(serialized["commitMs"].as_f64(), Some(receipt.commit_ms));
    assert_eq!(
        (receipt.revision, receipt.point, receipt.parent),
        (3, 3, Some(2))
    );
    assert_eq!(serialized["bodyWrites"], 2);
    assert_eq!(serialized["placementWrites"], 1);
    assert!(receipt.commit_ms > 0.0 && receipt.commit_ms <= receipt.write_ms);
    assert!(receipt.pause_ms > 0.0);
    assert!(receipt.native_ms >= receipt.write_ms + receipt.pause_ms);
    assert_eq!(active(&reader), (3, 3, Some(2)));
    assert_eq!(reader.body(3, CHAPTER_ID).unwrap().text, chapter);
    assert_eq!(reader.body(3, NOTE_ID).unwrap().text, "Nouveau repère 📝");
    let moved = reader.body(3, CHAPTER_SIX_ID).unwrap();
    assert_eq!((moved.version, moved.text), (six.version, six.text));
    let new_catalog = reader.catalog(None).unwrap();
    assert_eq!(item(&new_catalog, CHAPTER_SIX_ID)["parentId"], "book-b");
    assert_eq!(item(&new_catalog, CHAPTER_SIX_ID)["position"], 0);
    let committed_counts = row_counts(&reader);
    assert_eq!(committed_counts, (3, 7, 6, 15));

    let undo = complete(&fixture, request(3, 3, json!({"kind":"select", "point":2}))).unwrap();
    assert_eq!((undo.revision, undo.point, undo.parent), (4, 2, Some(1)));
    assert_eq!((undo.body_writes, undo.placement_writes), (0, 0));
    assert_eq!(active(&reader), (4, 2, Some(1)));
    assert_eq!(reader.catalog(None).unwrap().items, old_catalog.items);
    assert_eq!(reader.body(2, CHAPTER_ID).unwrap().text, old_chapter.text);
    assert_eq!(reader.body(2, NOTE_ID).unwrap().text, old_note.text);
    assert_eq!(reader.catalog(Some(3)).unwrap().items, new_catalog.items);
    assert_eq!(reader.body(3, CHAPTER_ID).unwrap().text, chapter);
    assert!(reader.catalog(Some(1)).is_ok());
    assert_eq!(row_counts(&reader), committed_counts);
    reader.verify_smoke().unwrap();

    let fork = complete(
        &fixture,
        request(4, 2, json!({"kind":"append", "note":"Another draft"})),
    )
    .unwrap();
    assert_eq!((fork.revision, fork.point, fork.parent), (5, 4, Some(2)));
    assert_eq!((fork.body_writes, fork.placement_writes), (1, 0));
    assert_eq!(
        reader.body(4, CHAPTER_ID).unwrap().version,
        old_chapter.version
    );
    assert_eq!(reader.body(4, NOTE_ID).unwrap().version, 4);
    assert_eq!(reader.catalog(Some(3)).unwrap().items, new_catalog.items);
}

#[test]
fn rollback_and_stale_or_invalid_requests_leave_history_unchanged() {
    let fixture = IncrementalFixture::start().unwrap();
    let reader = fixture.reader().unwrap();
    let chapter = changed_chapter(&reader);
    let initial_counts = row_counts(&reader);
    let failed = fixture.submit(grouped(&chapter), true, true).unwrap();
    wait_for_pause(&fixture);
    fixture.release().unwrap();
    assert!(failed
        .blocking_recv()
        .unwrap()
        .unwrap_err()
        .contains("injected"));
    for (revision, point) in [(1, 2), (2, 1)] {
        let append = request(revision, point, json!({"kind":"append", "note":"stale"}));
        assert!(complete(&fixture, append).unwrap_err().contains("stale"));
    }
    for action in [
        json!({"kind":"select", "point":2}),
        json!({"kind":"append", "moveTo":"book-a", "note":"not committed"}),
        json!({"kind":"append", "moveTo":"chapter"}),
        json!({"kind":"append", "chapter":"{\"type\":\"doc\"}"}),
        json!({"kind":"append"}),
    ] {
        assert!(complete(&fixture, request(2, 2, action)).is_err());
    }
    assert_eq!(row_counts(&reader), initial_counts);
    assert_eq!(active(&reader), (2, 2, Some(1)));
    let retry = complete(
        &fixture,
        request(2, 2, json!({"kind":"append", "chapter":chapter})),
    )
    .unwrap();
    assert_eq!(
        (retry.point, retry.body_writes, retry.placement_writes),
        (3, 1, 0)
    );
    assert_eq!(reader.body(3, NOTE_ID).unwrap().version, 2);
    assert!(complete(&fixture, request(3, 3, json!({"kind":"select", "point":1}))).is_err());
    let move_only = complete(
        &fixture,
        request(3, 3, json!({"kind":"append", "moveTo":"book-b"})),
    )
    .unwrap();
    assert_eq!(
        (
            move_only.point,
            move_only.body_writes,
            move_only.placement_writes
        ),
        (4, 0, 1)
    );
    assert_eq!(reader.body(4, CHAPTER_SIX_ID).unwrap().version, 1);
}

#[test]
fn timeout_and_close_cancel_a_staged_transaction() {
    let fixture = IncrementalFixture::start_with_timeout(Duration::from_millis(25)).unwrap();
    let reader = fixture.reader().unwrap();
    let chapter = changed_chapter(&reader);
    let pending = fixture.submit(grouped(&chapter), true, false).unwrap();
    assert!(pending
        .blocking_recv()
        .unwrap()
        .unwrap_err()
        .contains("timed out"));
    assert!(!fixture.paused());
    assert_eq!(active(&reader), (2, 2, Some(1)));
    assert!(reader.catalog(Some(3)).is_err());
    assert_eq!(complete(&fixture, grouped(&chapter)).unwrap().point, 3);

    let fixture = IncrementalFixture::start().unwrap();
    let reader = fixture.reader().unwrap();
    let pending = fixture.submit(grouped(&chapter), true, false).unwrap();
    wait_for_pause(&fixture);
    drop(fixture);
    assert!(pending
        .blocking_recv()
        .unwrap()
        .unwrap_err()
        .contains("closed"));
    assert_eq!(active(&reader), (2, 2, Some(1)));
    assert!(reader.catalog(Some(3)).is_err());
}

#[test]
fn reader_admission_is_bounded() {
    let fixture = IncrementalFixture::start().unwrap();
    let mut readers: Vec<_> = (0..MAX_READERS)
        .map(|_| fixture.reader().unwrap())
        .collect();
    assert!(fixture.reader().is_err());
    assert!(readers.pop().is_some());
    assert!(fixture.reader().is_ok());
}
