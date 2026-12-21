use std::path::Path;

use rusqlite::{params, Transaction};
use serde_json::{json, Value};

use crate::project_session::{CHAPTER_ID, CHAPTER_SIX_ID};

use super::{benchmark, message, store, BenchmarkSize, LoadBenchmarkProfile};

pub(super) const PARENT: i64 = BenchmarkSize::Points61.points();
pub(super) const POINT: i64 = PARENT + 1;
const PARAGRAPH: &str = "Bulk edit at point 62.";

pub(super) fn seed(tx: &Transaction<'_>, profile: LoadBenchmarkProfile) -> Result<(), String> {
    benchmark::seed(tx, BenchmarkSize::Points61, Some(profile))?;
    tx.execute("INSERT INTO points VALUES (?1, ?2)", params![POINT, PARENT])
        .map_err(message)?;
    let edited = tx
        .execute(
            "INSERT INTO bodies (item_id, version, text)
             SELECT r.item_id, ?1, json_insert(b.text, '$[#]', json_object(
                 'type', 'paragraph', 'content', json_array(json_object('type', 'text', 'text', ?3))))
             FROM point_items r JOIN items i ON i.id = r.item_id
             JOIN bodies b ON b.item_id = r.item_id AND b.version = r.body_version
             WHERE r.point = ?2 AND i.kind = 'chapter' AND i.id NOT GLOB 'outline-chapter-*'",
            params![POINT, PARENT, PARAGRAPH],
        )
        .map_err(message)?;
    let copied = tx
        .execute(
            "INSERT INTO point_items (point, item_id, placement_version, body_version)
             SELECT ?1, r.item_id, r.placement_version,
                    COALESCE(b.version, r.body_version)
             FROM point_items r
             LEFT JOIN bodies b ON b.item_id = r.item_id AND b.version = ?1
             WHERE r.point = ?2",
            params![POINT, PARENT],
        )
        .map_err(message)?;
    if (edited, copied) != (benchmark::CHAPTERS, profile.item_count()) {
        return Err("unexpected incremental bulk undo seed item count".into());
    }
    tx.execute(
        "UPDATE head SET revision = ?1, point = ?1 WHERE id = 1",
        [POINT],
    )
    .map_err(message)?;
    Ok(())
}

pub(super) fn verify(root: &Path, profile: LoadBenchmarkProfile) -> Result<(), String> {
    let mut connection = store::reader(root)?;
    let tx = connection.transaction().map_err(message)?;
    if store::head(&tx)? != (POINT, POINT) || store::parent(&tx, POINT)? != Some(PARENT) {
        return Err("incremental bulk undo changed the stored head or parent".into());
    }
    verify_references(&tx, profile.item_count())?;

    let parent_items = store::catalog_items(&tx, PARENT, profile.item_count())?;
    let paragraph = json!({"type":"paragraph", "content":[{"type":"text", "text":PARAGRAPH}]});
    let changed = parent_items
        .iter()
        .filter(|item| item.kind == "chapter" && !item.id.starts_with("outline-chapter-"));
    for item in changed {
        let (before_version, before) = store::body_at(&tx, PARENT, &item.id)?;
        let (after_version, after) = store::body_at(&tx, POINT, &item.id)?;
        let expected_version = match item.id.as_str() {
            CHAPTER_ID => Some(benchmark::ACTIVE_CHAPTER_VERSION),
            CHAPTER_SIX_ID => Some(1),
            _ => item.body_version,
        };
        let mut expected: Vec<Value> = serde_json::from_str(&before).map_err(message)?;
        let actual: Vec<Value> = serde_json::from_str(&after).map_err(message)?;
        let already_present = before.contains(PARAGRAPH);
        expected.push(paragraph.clone());
        if Some(before_version) != expected_version
            || after_version != POINT
            || already_present
            || actual != expected
        {
            return Err(format!(
                "unexpected incremental bulk undo body for {}",
                item.id
            ));
        }
    }
    tx.commit().map_err(message)
}

fn verify_references(tx: &Transaction<'_>, item_count: usize) -> Result<(), String> {
    let items = item_count as i64;
    let chapters = benchmark::CHAPTERS as i64;
    let valid: bool = tx
        .query_row(
            "SELECT (SELECT COUNT(*) FROM points) = ?1
                AND (SELECT COUNT(*) FROM items) = ?3
                AND (SELECT COUNT(*) FROM items WHERE kind = 'chapter' AND id NOT GLOB 'outline-chapter-*') = ?4
                AND (SELECT COUNT(*) FROM point_items) = ?1 * ?3
                AND (SELECT COUNT(*) FROM point_items WHERE point = ?1) = ?3
                AND (SELECT COUNT(*) FROM bodies WHERE version = ?1) = ?4
                AND NOT EXISTS (SELECT 1 FROM placements WHERE version = ?1)
                AND NOT EXISTS (
                    SELECT 1 FROM point_items after JOIN items i ON i.id = after.item_id
                    LEFT JOIN point_items before ON before.point = ?2 AND before.item_id = after.item_id
                    WHERE after.point = ?1 AND (
                        before.item_id IS NULL OR after.placement_version IS NOT before.placement_version
                        OR after.body_version IS NOT CASE
                            WHEN i.kind = 'chapter' AND i.id NOT GLOB 'outline-chapter-*' THEN ?1
                            ELSE before.body_version END
                    )
                )",
            params![POINT, PARENT, items, chapters],
            |row| row.get(0),
        )
        .map_err(message)?;
    if !valid {
        return Err("unexpected incremental bulk undo history or references".into());
    }
    Ok(())
}
