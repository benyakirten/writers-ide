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
fn writing_preview_seed_only_replaces_active_chapter_five() {
    let fixture = IncrementalFixture::start_writing_preview().unwrap();
    let reader = fixture.reader().unwrap();
    let baseline_fixture = IncrementalFixture::start().unwrap();
    let baseline = baseline_fixture.reader().unwrap();
    assert_eq!(active(&reader), (2, 2, Some(1)));
    for point in [1, 2] {
        let catalog = reader.catalog(Some(point)).unwrap();
        assert_eq!(catalog.items, baseline.catalog(Some(point)).unwrap().items);
        for item_id in [CHAPTER_ID, CHAPTER_SIX_ID, NOTE_ID] {
            let body = reader.body(point, item_id).unwrap();
            if (point, item_id) == (2, CHAPTER_ID) {
                let blocks: Value = serde_json::from_str(&body.text).unwrap();
                assert_eq!(body.version, 2);
                assert_eq!(blocks, store::writing_preview_blocks().unwrap());
                assert_eq!(blocks[0]["content"][0]["text"], "Harbor approach");
            } else {
                let original = baseline.body(point, item_id).unwrap();
                assert_eq!((body.version, body.text), (original.version, original.text));
            }
        }
    }
}

#[test]
fn writing_preview_smoke_requires_both_exact_edits_and_saved_head() {
    let fixture = IncrementalFixture::start_writing_preview().unwrap();
    let reader = fixture.reader().unwrap();
    let seed = reader.body(2, CHAPTER_ID).unwrap();
    let mut blocks: Value = serde_json::from_str(&seed.text).unwrap();
    blocks[1]["content"][0]["attrs"]["peer"] = json!(false);
    for (base, prefix) in [(2, 'A'), (3, 'B')] {
        let text = &mut blocks[0]["content"][0]["text"];
        let heading = text.as_str().unwrap();
        *text = json!(format!("{prefix}{heading}"));
        let action = json!({"kind":"append", "chapter":blocks.to_string()});
        let receipt = complete(&fixture, request(base, base, action)).unwrap();
        assert_eq!(
            (receipt.revision, receipt.point, receipt.parent),
            (base + 1, base + 1, Some(base))
        );
        assert_eq!((receipt.body_writes, receipt.placement_writes), (1, 0));
    }
    reader.verify_smoke().unwrap();

    let connection = Connection::open(reader.root.path().join(store::DB_NAME)).unwrap();
    let marked_text = "/1/content/0/content/0";
    let nested_attrs = "/1/content/0/attrs";
    for (point, path, key, value) in [
        (2, marked_text, "marks", json!([])),
        (3, marked_text, "marks", json!([])),
        (4, marked_text, "marks", json!([])),
        (2, nested_attrs, "peer", json!(false)),
        (3, nested_attrs, "peer", json!(true)),
        (4, "/2/attrs", "peer", json!(false)),
    ] {
        let original = reader.body(point, CHAPTER_ID).unwrap().text;
        let mut altered: Value = serde_json::from_str(&original).unwrap();
        altered.pointer_mut(path).unwrap()[key] = value;
        let update = "UPDATE bodies SET text = ?1 WHERE item_id = 'chapter' AND version = ?2";
        connection
            .execute(update, rusqlite::params![altered.to_string(), point])
            .unwrap();
        assert_eq!(
            reader.verify_smoke().unwrap_err(),
            format!("unexpected writing preview Chapter Five at point {point}")
        );
        connection
            .execute(update, rusqlite::params![original, point])
            .unwrap();
    }
    connection
        .execute_batch(
            "UPDATE point_items SET body_version = 1 WHERE point = 4 AND item_id = 'research-1';",
        )
        .unwrap();
    assert_eq!(
        reader.verify_smoke().unwrap_err(),
        "unexpected writing preview catalog at point 4"
    );
    connection
        .execute_batch(
            "UPDATE point_items SET body_version = 2 WHERE point = 4 AND item_id = 'research-1';",
        )
        .unwrap();
    reader.verify_smoke().unwrap();

    complete(&fixture, request(4, 4, json!({"kind":"select", "point":3}))).unwrap();
    assert_eq!(
        reader.verify_smoke().unwrap_err(),
        "writing preview smoke expected saved edit B at revision and point 4"
    );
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
    let fixture = IncrementalFixture::start_seeded(Seed::Small, Duration::from_millis(25)).unwrap();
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

fn assert_benchmark_continuity(connection: &Connection, points: i64, trunk: i64, items: i64) {
    let mut statement = connection.prepare(
        "SELECT p.id, p.parent, COUNT(*),
                SUM(r.body_version IS NOT previous.body_version),
                SUM(r.placement_version IS NOT previous.placement_version)
         FROM points p JOIN point_items r ON r.point = p.id
         LEFT JOIN point_items previous ON previous.point = p.parent AND previous.item_id = r.item_id
         GROUP BY p.id ORDER BY p.id",
    ).unwrap();
    let mut rows = statement.query([]).unwrap();
    let fork = 1 + trunk;
    let branch = trunk * 3;
    for point in 1..=points {
        let row = rows.next().unwrap().unwrap();
        assert_eq!(row.get::<_, i64>(0).unwrap(), point);
        assert_eq!(row.get::<_, i64>(2).unwrap(), items);
        let parent = row.get::<_, Option<i64>>(1).unwrap();
        if point == 1 {
            assert_eq!(parent, None);
            continue;
        }
        let branch_start = point > fork && (point - fork - 1) % branch == 0;
        let expected_parent = if branch_start { fork } else { point - 1 };
        assert_eq!(parent, Some(expected_parent));
        let move_point = point > fork && (point - fork - 1) % branch == branch / 2;
        assert_eq!(row.get::<_, i64>(3).unwrap(), i64::from(!move_point));
        assert_eq!(row.get::<_, i64>(4).unwrap(), i64::from(move_point));
    }
    assert!(rows.next().unwrap().is_none());
    let mut integrity = connection.prepare("PRAGMA foreign_key_check").unwrap();
    assert!(integrity.query([]).unwrap().next().unwrap().is_none());
}

#[test]
fn both_benchmark_sizes_have_manuscript_bodies_and_three_complete_paths() {
    for (size, points, trunk) in [
        (BenchmarkSize::Points61, 61, 6),
        (BenchmarkSize::Points601, 601, 60),
    ] {
        let fixture = IncrementalFixture::start_benchmark(size).unwrap();
        let reader = fixture.reader().unwrap();
        assert_eq!(active(&reader), (points, points, Some(points - 1)));
        assert!(reader.verify_smoke().is_err());
        let connection = Connection::open(reader.root.path().join(store::DB_NAME)).unwrap();
        assert_benchmark_continuity(&connection, points, trunk, 77);

        let root = reader.catalog(Some(1)).unwrap();
        let current = reader.catalog(None).unwrap();
        assert_eq!(root.items.len(), 77);
        assert_eq!(current.items.len(), 77);
        for (kind, count) in [("book", 3), ("chapter", 72), ("note", 2)] {
            assert_eq!(
                root.items.iter().filter(|item| item.kind == kind).count(),
                count
            );
        }
        for book in ["book-a", "book-b", "book-c"] {
            let chapters = root
                .items
                .iter()
                .filter(|item| item.kind == "chapter" && item.parent_id.as_deref() == Some(book));
            assert_eq!(chapters.count(), 24);
        }
        for chapter in [CHAPTER_ID, CHAPTER_SIX_ID] {
            assert_eq!(item(&current, chapter)["parentId"], "book-a");
        }
        assert_eq!(item(&current, CHAPTER_ID)["title"], "Chapter Five");
        for chapter in root.items.iter().filter(|item| item.kind == "chapter") {
            let initial = reader.body(1, &chapter.id).unwrap();
            let head = reader.body(points, &chapter.id).unwrap();
            for body in [&initial, &head] {
                assert!(
                    (8 * 1024..=13 * 1024).contains(&body.text.len()),
                    "{}: {} bytes",
                    chapter.id,
                    body.text.len()
                );
                assert!(!body.text.is_ascii());
                let blocks: Vec<Value> = serde_json::from_str(&body.text).unwrap();
                assert!(blocks.iter().any(|block| block["type"] == "pageEnd"));
            }
            assert_eq!(initial.version, 1);
            assert_eq!(item(&current, &chapter.id)["bodyVersion"], head.version);
        }
        let old = reader.body(1, CHAPTER_ID).unwrap();
        let latest = reader.body(points, CHAPTER_ID).unwrap();
        assert!(old.text.contains(store::OLDER_DRAFT));
        assert!(!latest.text.contains(store::OLDER_DRAFT));
        assert!(latest.text.contains("#research-1"));
        assert_ne!(old.text, latest.text);
        let stats = reader.benchmark_stats().unwrap();
        let result = serde_json::to_value(&stats).unwrap();
        assert_eq!(result.as_object().unwrap().len(), 8);
        assert_eq!(result["points"], points);
        assert_eq!(result["items"], 77);
        assert_eq!(result["references"], points * 77);
        assert_eq!(result["bodies"], 74 + points - 1 - 3);
        assert!(stats.body_bytes > 72 * 8192);
        let mut bodies = connection.prepare("SELECT text FROM bodies").unwrap();
        let texts = bodies.query_map([], |row| row.get::<_, String>(0)).unwrap();
        let utf8_bytes: usize = texts.map(|text| text.unwrap().len()).sum();
        assert_eq!(result["bodyBytes"], utf8_bytes);
        let page_count: i64 = connection
            .query_row("PRAGMA page_count", [], |row| row.get(0))
            .unwrap();
        let page_size: i64 = connection
            .query_row("PRAGMA page_size", [], |row| row.get(0))
            .unwrap();
        assert_eq!(result["pageBytes"], page_count * page_size);
        let db = reader.root.path().join(store::DB_NAME);
        assert_eq!(
            result["databaseBytes"],
            std::fs::metadata(&db).unwrap().len()
        );
        assert_eq!(
            result["walBytes"],
            std::fs::metadata(db.with_extension("sqlite-wal"))
                .unwrap()
                .len()
        );

        // A broken unrelated body cannot affect a selective read. A catalog does not need the
        // bodies table at all, even for the largest history.
        assert!(reader.body(points + 1, CHAPTER_ID).is_err());
        assert!(reader.body(points, "book-a").is_err());
        assert!(reader.body(points, "missing").is_err());
        connection
            .execute_batch(
                "UPDATE bodies SET text = zeroblob(4194305) WHERE item_id = 'research-2';",
            )
            .unwrap();
        assert!(reader.body(points, "research-2").is_err());
        assert_eq!(reader.body(points, CHAPTER_ID).unwrap().text, latest.text);
        assert_eq!(reader.body(1, CHAPTER_ID).unwrap().text, old.text);
        connection
            .execute_batch("PRAGMA foreign_keys = OFF; DROP TABLE bodies;")
            .unwrap();
        assert_eq!(reader.catalog(None).unwrap().items, current.items);
        assert_eq!(reader.catalog(Some(1)).unwrap().items, root.items);
    }
}

#[test]
fn load_profiles_change_only_their_selected_input() {
    use LoadBenchmarkProfile::{Baseline, Chapter, Outline};

    let save = IncrementalFixture::start_benchmark(BenchmarkSize::Points61).unwrap();
    let save_reader = save.reader().unwrap();
    for (profile, count) in [(Baseline, 77), (Chapter, 77), (Outline, 2_077)] {
        let fixture = IncrementalFixture::start_load_benchmark(profile).unwrap();
        let reader = fixture.reader().unwrap();
        reader.verify_smoke().unwrap();
        let connection = store::reader(reader.root.path()).unwrap();
        assert_benchmark_continuity(&connection, 61, 6, count as i64);

        for (requested, point, version) in [(None, 61, 44), (Some(1), 1, 1)] {
            let catalog = reader.catalog(requested).unwrap();
            let reference = save_reader.catalog(requested).unwrap();
            assert_eq!(catalog.point, point);
            assert_eq!(catalog.items.len(), count);
            let original_items: Vec<_> = catalog
                .items
                .iter()
                .filter(|item| !item.id.starts_with("outline-chapter-"))
                .collect();
            assert!(original_items.into_iter().eq(&reference.items));

            for item in catalog.items.iter().filter(|item| item.kind != "book") {
                let body = reader.body(point, &item.id).unwrap();
                assert_eq!(Some(body.version), item.body_version);
                if item.id.starts_with("outline-chapter-") {
                    assert_eq!(item.kind, "chapter");
                    assert_eq!(item.parent_id.as_deref(), Some("book-c"));
                    assert!(item.position >= 24);
                    assert_eq!(body.version, 1);
                    let blocks: Vec<Value> = serde_json::from_str(&body.text).unwrap();
                    assert_eq!(blocks[0]["type"], "paragraph");
                    let text = blocks[0]["content"][0]["text"].as_str().unwrap();
                    assert!(text.starts_with(&item.title));
                    continue;
                }
                let baseline = save_reader.body(point, &item.id).unwrap();
                assert_eq!(body.version, baseline.version);
                if item.id == CHAPTER_ID {
                    assert_eq!(body.version, version);
                    assert!(body.read_ms >= 0.0);
                }
                if profile != Chapter || item.id != CHAPTER_ID {
                    assert_eq!(body.text.as_bytes(), baseline.text.as_bytes());
                    continue;
                }
                assert!(body.text.len() < crate::store::MAX_PAYLOAD_BYTES);
                let mut expanded: Vec<Value> = serde_json::from_str(&body.text).unwrap();
                let normal: Vec<Value> = serde_json::from_str(&baseline.text).unwrap();
                let extra = expanded.drain(normal.len() - 1..expanded.len() - 1);
                let paragraphs: Vec<_> = extra.collect();
                assert_eq!(paragraphs.len(), 2_260);
                assert!(paragraphs.iter().all(|block| block["type"] == "paragraph"));
                assert_eq!(
                    serde_json::to_vec(&expanded).unwrap(),
                    baseline.text.as_bytes()
                );
            }
        }

        let before = row_counts(&reader);
        for action in [
            json!({"kind":"append", "note":"No write."}),
            json!({"kind":"select", "point":60}),
        ] {
            let error = fixture
                .submit(request(61, 61, action), false, false)
                .unwrap_err();
            assert!(error.contains("read-only"));
        }
        assert_eq!(row_counts(&reader), before);
        assert_eq!(active(&reader), (61, 61, Some(60)));
    }
}

#[test]
fn raw_load_returns_exact_active_and_older_chapter_bodies() {
    let fixture = IncrementalFixture::start_load_benchmark(LoadBenchmarkProfile::Chapter).unwrap();
    let reader = fixture.reader().unwrap();
    let active = reader.catalog(None).unwrap();
    for (point, version) in [(active.point, 44), (1, 1)] {
        let body = reader.body(point, CHAPTER_ID).unwrap();
        let raw = reader.load_body_raw(point, CHAPTER_ID).unwrap();
        assert_eq!(
            u64::from_le_bytes(raw[..8].try_into().unwrap()),
            point as u64
        );
        assert_eq!(u64::from_le_bytes(raw[8..16].try_into().unwrap()), version);
        assert_eq!(body.version as u64, version);
        let read_ms = f64::from_le_bytes(raw[16..24].try_into().unwrap());
        assert!(read_ms.is_finite() && read_ms >= 0.0);
        assert_eq!(&raw[24..], body.text.as_bytes());
    }
    for point in [-1, 0, active.point + 1] {
        assert!(reader.load_body_raw(point, CHAPTER_ID).is_err());
    }
    assert!(reader.body(active.point, NOTE_ID).is_ok());
    assert!(reader.load_body_raw(active.point, NOTE_ID).is_err());

    let session = IncrementalFixture::start().unwrap();
    let reader = session.reader().unwrap();
    assert!(reader.body(1, CHAPTER_ID).is_ok());
    assert!(reader.load_body_raw(1, CHAPTER_ID).is_err());
}

#[test]
fn raw_load_header_preserves_le_fields_and_unescaped_utf8() {
    let text = "café 📝\n\"quoted\"";
    let body = Body {
        version: 0x0201,
        text: text.into(),
        read_ms: 1.5,
    };
    let raw = encode_load_body_raw(0x0403, body).unwrap();
    assert_eq!(&raw[..8], &[3, 4, 0, 0, 0, 0, 0, 0]);
    assert_eq!(&raw[8..16], &[1, 2, 0, 0, 0, 0, 0, 0]);
    assert_eq!(&raw[16..24], &[0, 0, 0, 0, 0, 0, 0xf8, 0x3f]);
    assert_eq!(&raw[24..], text.as_bytes());

    let invalid_version = Body {
        version: 0,
        text: text.into(),
        read_ms: 1.5,
    };
    assert!(encode_load_body_raw(1, invalid_version).is_err());
    let oversized = Body {
        version: 1,
        text: "x".repeat(crate::store::MAX_PAYLOAD_BYTES + 1),
        read_ms: 1.5,
    };
    assert!(encode_load_body_raw(1, oversized).is_err());
}

#[test]
fn benchmark_group_append_preserves_all_references_and_older_history() {
    let fixture = IncrementalFixture::start_benchmark(BenchmarkSize::Points601).unwrap();
    let reader = fixture.reader().unwrap();
    let seeded = reader.catalog(None).unwrap();
    let old = reader.body(1, CHAPTER_ID).unwrap();
    let chapter_six = reader.body(seeded.point, CHAPTER_SIX_ID).unwrap();
    let before = row_counts(&reader);
    let new_body =
        json!([{"type":"paragraph", "content":[{"type":"text", "text":"A revised crossing."}]}])
            .to_string();
    let append = request(
        seeded.revision,
        seeded.point,
        json!({
            "kind":"append", "chapter":new_body, "note":"Another tide chart.", "moveTo":"book-b"
        }),
    );
    let receipt = complete(&fixture, append).unwrap();
    assert_eq!((receipt.point, receipt.parent), (602, Some(601)));
    assert_eq!((receipt.body_writes, receipt.placement_writes), (2, 1));
    assert_eq!(
        row_counts(&reader),
        (before.0 + 1, before.1 + 2, before.2 + 1, before.3 + 77)
    );
    let current = reader.catalog(None).unwrap();
    assert_eq!(current.items.len(), 77);
    assert_eq!(reader.body(602, CHAPTER_ID).unwrap().text, new_body);
    assert_eq!(
        reader.body(602, NOTE_ID).unwrap().text,
        "Another tide chart."
    );
    assert_eq!(item(&current, CHAPTER_SIX_ID)["parentId"], "book-b");
    let moved = reader.body(602, CHAPTER_SIX_ID).unwrap();
    assert_eq!(
        (moved.version, moved.text),
        (chapter_six.version, chapter_six.text)
    );
    for other in current
        .items
        .iter()
        .filter(|item| !matches!(item.id.as_str(), CHAPTER_ID | CHAPTER_SIX_ID | NOTE_ID))
    {
        assert_eq!(
            seeded.items.iter().find(|item| item.id == other.id),
            Some(other)
        );
    }
    let select = request(
        receipt.revision,
        receipt.point,
        json!({"kind":"select", "point":seeded.point}),
    );
    let undone = complete(&fixture, select).unwrap();
    assert_eq!((undone.body_writes, undone.placement_writes), (0, 0));
    assert_eq!(reader.catalog(None).unwrap().items, seeded.items);
    assert_eq!(reader.catalog(Some(602)).unwrap().items, current.items);
    assert_eq!(reader.body(1, CHAPTER_ID).unwrap().text, old.text);
    reader.verify_smoke().unwrap();
}

#[test]
fn benchmark_stats_are_refused_in_small_mode() {
    let fixture = IncrementalFixture::start().unwrap();
    let reader = fixture.reader().unwrap();
    assert!(reader
        .benchmark_stats()
        .unwrap_err()
        .contains("benchmark mode is not enabled"));
}

#[test]
fn bulk_undo_adds_one_group_to_the_generated_baseline() {
    let baseline = IncrementalFixture::start_benchmark(BenchmarkSize::Points61).unwrap();
    let baseline = baseline.reader().unwrap();
    let fixture = IncrementalFixture::start_bulk_undo(LoadBenchmarkProfile::Baseline).unwrap();
    let reader = fixture.reader().unwrap();
    let (points, bodies, placements, references) = row_counts(&baseline);
    assert_eq!(
        row_counts(&reader),
        (points + 1, bodies + 72, placements, references + 77)
    );
    assert_eq!(active(&reader), (62, 62, Some(61)));
    assert!(reader.catalog(Some(63)).is_err());

    for point in 1..=61 {
        let expected = baseline.catalog(Some(point)).unwrap();
        let actual = reader.catalog(Some(point)).unwrap();
        assert_eq!(
            (actual.revision, actual.saved_point, actual.point),
            (62, 62, point)
        );
        assert_eq!(actual.parent, expected.parent);
        assert_eq!(actual.items, expected.items);
    }

    let parent = reader.catalog(Some(61)).unwrap();
    let head = reader.catalog(None).unwrap();
    let mut expected_items = parent.items;
    for entry in expected_items
        .iter_mut()
        .filter(|item| item.kind == "chapter")
    {
        entry.body_version = Some(62);
    }
    assert_eq!(head.items, expected_items);
    assert_eq!(item(&head, "book-a-chapter-1")["parentId"], "book-b");

    let marker =
        json!({"type":"paragraph", "content":[{"type":"text", "text":"Bulk edit at point 62."}]});
    for (id, version) in [
        (CHAPTER_ID, 44),
        (CHAPTER_SIX_ID, 1),
        ("book-c-chapter-24", 1),
    ] {
        let expected = baseline.body(61, id).unwrap();
        let before = reader.body(61, id).unwrap();
        let after = reader.body(62, id).unwrap();
        assert_eq!((before.version, after.version), (version, 62));
        assert_eq!(before.text, expected.text);
        let mut expected: Vec<Value> = serde_json::from_str(&before.text).unwrap();
        expected.push(marker.clone());
        let actual: Vec<Value> = serde_json::from_str(&after.text).unwrap();
        assert_eq!(actual, expected);
    }
    for id in [NOTE_ID, "research-2"] {
        let note = baseline.body(61, id).unwrap();
        for point in [61, 62] {
            let actual = reader.body(point, id).unwrap();
            assert_eq!(
                (actual.version, actual.text.as_str()),
                (note.version, note.text.as_str())
            );
        }
    }
    assert!(reader.body(62, "../incremental.sqlite").is_err());
    reader.verify_smoke().unwrap();
}

#[test]
fn bulk_undo_parent_catalog_does_not_require_bodies_or_change_the_head() {
    let fixture = IncrementalFixture::start_bulk_undo(LoadBenchmarkProfile::Baseline).unwrap();
    let reader = fixture.reader().unwrap();
    let head = reader.catalog(None).unwrap();
    let connection = Connection::open(reader.root.path().join(store::DB_NAME)).unwrap();
    connection
        .execute_batch("PRAGMA foreign_keys = OFF; DROP TABLE bodies;")
        .unwrap();

    let parent = reader.catalog(head.parent).unwrap();
    assert_eq!(
        (
            parent.revision,
            parent.saved_point,
            parent.point,
            parent.parent
        ),
        (62, 62, 61, Some(60))
    );
    assert_eq!(parent.items.len(), 77);
    assert_eq!(item(&parent, CHAPTER_ID)["bodyVersion"], 44);
    assert_eq!(item(&parent, CHAPTER_SIX_ID)["bodyVersion"], 1);
    assert_eq!(active(&reader), (62, 62, Some(61)));
}

#[test]
fn bulk_undo_refuses_commands_that_could_write_or_use_raw_mode() {
    let fixture = IncrementalFixture::start_bulk_undo(LoadBenchmarkProfile::Baseline).unwrap();
    let reader = fixture.reader().unwrap();
    for action in [
        json!({"kind":"select", "point":61}),
        json!({"kind":"append", "note":"New note"}),
    ] {
        let request = request(62, 62, action);
        assert_eq!(
            fixture.submit(request, false, false).unwrap_err(),
            "incremental bulk undo fixture is read-only"
        );
    }
    assert!(!fixture.paused());
    assert!(fixture.release().is_err());
    assert!(reader.load_body_raw(62, CHAPTER_ID).is_err());
    assert_eq!(active(&reader), (62, 62, Some(61)));
    reader.verify_smoke().unwrap();
}

#[test]
fn bulk_undo_smoke_detects_a_changed_head_or_note_reference() {
    let fixture = IncrementalFixture::start_bulk_undo(LoadBenchmarkProfile::Baseline).unwrap();
    let reader = fixture.reader().unwrap();
    let connection = Connection::open(reader.root.path().join(store::DB_NAME)).unwrap();
    connection
        .execute_batch("UPDATE head SET point = 61;")
        .unwrap();
    assert!(reader.verify_smoke().unwrap_err().contains("stored head"));
    connection
        .execute_batch(
            "UPDATE head SET point = 62;
         UPDATE point_items SET body_version = 1 WHERE point = 62 AND item_id = 'research-1';",
        )
        .unwrap();
    assert!(reader.verify_smoke().unwrap_err().contains("references"));
}

#[test]
fn bulk_undo_benchmark_profiles_isolate_the_outline_and_selected_body() {
    use LoadBenchmarkProfile::{Baseline, Chapter, Outline};

    let base_fixture = IncrementalFixture::start_bulk_undo(Baseline).unwrap();
    let base = base_fixture.reader().unwrap();
    for profile in [Chapter, Outline] {
        let fixture = IncrementalFixture::start_bulk_undo(profile).unwrap();
        let reader = fixture.reader().unwrap();
        reader.verify_smoke().unwrap();
        for point in [61, 62] {
            let catalog = reader.catalog(Some(point)).unwrap();
            let expected = base.catalog(Some(point)).unwrap();
            assert_eq!(catalog.items.len(), profile.item_count());
            let manuscript = catalog
                .items
                .iter()
                .filter(|entry| !entry.id.starts_with("outline-chapter-"));
            assert!(manuscript.eq(&expected.items));
            for entry in expected
                .items
                .iter()
                .filter(|entry| entry.body_version.is_some())
            {
                let before = base.body(point, &entry.id).unwrap();
                let actual = reader.body(point, &entry.id).unwrap();
                assert_eq!(before.version, actual.version);
                if profile == Chapter && entry.id == CHAPTER_ID {
                    assert!(profile.chapter_byte_range().contains(&actual.text.len()));
                } else {
                    assert_eq!(before.text, actual.text);
                }
            }
        }
    }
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
