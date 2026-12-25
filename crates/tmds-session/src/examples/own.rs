//! Blocks of the game that are changed here.

use serde_json::json;

use super::Area;

pub fn area() -> Area {
    Area {
        before: vec![],
        examples: vec![
            (
                "own.new",
                json!({ "of": "sta/0x02", "name": "Small hill" }),
                |r, s| r["block"] == "b1" && s.building.blocks.open().is_none(),
            ),
            ("own.open", json!({ "block": "b1" }), |_, s| {
                s.building.blocks.open() == Some(1)
            }),
            (
                "own.shape",
                json!({ "kind": "hill", "height_m": 1.5 }),
                |_, s| s.doc.own_block(1).is_some_and(|b| b.heights[40] == 150),
            ),
            (
                "own.lift",
                json!({ "points": [[4, 4]], "by_m": 0.5 }),
                |_, s| s.doc.own_block(1).is_some_and(|b| b.heights[40] == 200),
            ),
            (
                "own.ground",
                json!({ "ground": "grass", "fields": [[3, 3], [4, 3]] }),
                |_, s| {
                    let b = s.doc.own_block(1);
                    b.is_some_and(|b| b.grounds.iter().flatten().count() == 2)
                },
            ),
            ("own.set", json!({ "name": "A spike" }), |_, s| {
                s.doc.own_block(1).is_some_and(|b| &*b.name == "A spike")
            }),
            ("own.get", json!({ "block": "last" }), |r, _| {
                r["shape"].is_null() && r["heights_cm"][4][4] == 200 && r["way"] == 2
            }),
            ("own.try", json!({}), |r, _| r["too_high"] == false),
            ("own.close", json!({}), |_, s| {
                s.building.blocks.open().is_none()
            }),
            ("own.delete", json!({ "block": "b1" }), |_, s| {
                s.doc.own_block(1).is_none()
            }),
        ],
    }
}
