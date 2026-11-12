//! A block reference clipped to a boundary (`InsertEntity::clip`, applied) is
//! drawn only inside it, and this crate does not cut a block's curves at a
//! boundary. So each answer that follows block references -- the extent, the
//! signature, the search for what is at a point, the relations of a drawing --
//! counts such a reference instead of following it, and says so; a clip that
//! is switched off leaves the block whole and is read as before. (`contours`
//! does the same: see `contours_blocks`.)

use iron_scout_cad::{hit_test, relate, signature, summarize, NotSearchedReason};
use serde_json::{json, Value};
use uncad_model::tables::BlockRecord;
use uncad_model::{CadDatabase, Point2D};

fn common(id: u64) -> Value {
    json!({
        "id": id.to_string(), "origin": "VECTOR", "confidence": "HIGH",
        "source_handle": {"type": "ABSENT"}, "layer": {"type": "RESOLVED", "data": "0"},
        "color_index": 256, "true_color": null, "invisible": false,
        "linetype": {"type": "BY_LAYER"}, "linetype_scale": 1.0,
        "lineweight": -1, "transparency": 0
    })
}

fn entity(kind: &str, id: u64, fields: Value) -> Value {
    let mut e = fields;
    e["type"] = json!(kind);
    e["common"] = common(id);
    e
}

fn xyz(x: f64, y: f64) -> Value {
    json!({"x": x, "y": y, "z": 0.0})
}

fn clipped_insert(id: u64, block: &str, enabled: bool) -> Value {
    let mut v = entity(
        "INSERT",
        id,
        json!({
            "block_name": {"type": "RESOLVED", "data": block},
            "insertion_point": xyz(0.0, 0.0),
            "scale": {"x": 1.0, "y": 1.0, "z": 1.0}, "rotation": 0.0,
            "attribs": []
        }),
    );
    v["clip"] = json!({
        "boundary": [{"x": 0.0, "y": 0.0}, {"x": 1.0, "y": 1.0}],
        "extrusion": {"x": 0.0, "y": 0.0, "z": 1.0},
        "origin": {"x": 0.0, "y": 0.0, "z": 0.0},
        "enabled": enabled,
        "inverse_insert_matrix": [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        "clip_matrix": [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
    });
    v
}

fn circle(id: u64, at: (f64, f64), radius: f64) -> Value {
    entity(
        "CIRCLE",
        id,
        json!({"center": xyz(at.0, at.1), "radius": radius}),
    )
}

/// A drawing whose model space holds `model`, with the named blocks beside it.
fn drawing(model: Vec<Value>, blocks: Vec<(&str, Vec<Value>)>) -> CadDatabase {
    let mut db = CadDatabase {
        entities: Vec::new(),
        tables: Default::default(),
        header: Default::default(),
        read_diagnostics: Default::default(),
    };
    let model: Vec<uncad_model::model::Entity> =
        serde_json::from_value(Value::Array(model)).expect("the entities deserialize");
    db.entities.extend(model.iter().cloned());
    for (name, entities) in std::iter::once(("*Model_Space", model)).chain(blocks.into_iter().map(
        |(name, entities)| {
            let entities = serde_json::from_value(Value::Array(entities))
                .expect("the block's entities deserialize");
            (name, entities)
        },
    )) {
        db.tables.block_records.insert(
            name.to_string(),
            BlockRecord {
                base_point: Default::default(),
                name: name.to_string(),
                entities,
                external_reference: None,
            },
        );
    }
    db
}

fn with(enabled: bool) -> CadDatabase {
    drawing(
        vec![clipped_insert(5, "B", enabled)],
        vec![("B", vec![circle(1, (0.0, 0.0), 1.0)])],
    )
}

#[test]
fn a_clipped_reference_is_counted_by_the_signature_and_the_extent_not_followed() {
    let db = with(true);
    assert_eq!(signature(&db).not_measured.get("INSERT_CLIPPED"), Some(&1));
    assert!(summarize(&db).extents[0]
        .not_measured
        .iter()
        .any(|n| n == "INSERT_CLIPPED"));
}

#[test]
fn a_clipped_reference_is_not_searched_for_what_is_at_a_point_or_related() {
    let db = with(true);
    // a point on the circle the block draws, which the clip may cut away
    let found = hit_test(&db, Point2D { x: 1.0, y: 0.0 }, 0.1);
    assert!(
        found
            .not_searched
            .iter()
            .any(|n| n.reason == NotSearchedReason::BlockReferenceClipped),
        "{:?}",
        found.not_searched
    );
    assert!(
        found.hits.iter().all(|h| h.entity_type != "CIRCLE"),
        "{:?}",
        found.hits
    );
    let related = relate(&db, None).unwrap();
    assert!(related
        .not_searched
        .iter()
        .any(|n| n.reason == NotSearchedReason::BlockReferenceClipped));
}

#[test]
fn a_clip_switched_off_leaves_the_block_followed_as_before() {
    let db = with(false);
    assert_eq!(signature(&db).not_measured.get("INSERT_CLIPPED"), None);
    assert!(!summarize(&db).extents[0]
        .not_measured
        .iter()
        .any(|n| n == "INSERT_CLIPPED"));
    let found = hit_test(&db, Point2D { x: 1.0, y: 0.0 }, 0.1);
    assert!(
        found
            .not_searched
            .iter()
            .all(|n| n.reason != NotSearchedReason::BlockReferenceClipped),
        "{:?}",
        found.not_searched
    );
    assert!(
        found.hits.iter().any(|h| h.entity_type == "CIRCLE"),
        "{:?}",
        found.hits
    );
}
