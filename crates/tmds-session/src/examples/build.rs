//! Tracks that are built here. A program works on what it has made.

use serde_json::json;

use super::Area;

pub fn area() -> Area {
    let curve = json!({ "blocks": [{ "block": "sta/0x01", "cell": [8, 0, 16], "rotation": 1 }], "track": "t1" });
    let there = json!({ "block": "sta/0x01", "cell": [8, 0, 16] });
    Area {
        before: vec![],
        examples: vec![
            (
                "build.new",
                json!({ "environment": "stadium", "name": "Hills" }),
                |r, s| r["track"] == "t1" && s.building.open().is_none(),
            ),
            ("build.open", json!({ "track": "t1" }), |_, s| {
                s.building.open() == Some(1)
            }),
            ("build.place", curve, |r, s| {
                r["replaced"] == json!([]) && s.doc.built(1).is_some_and(|t| t.layout.len() == 2)
            }),
            (
                "build.move",
                json!({ "block": there, "rotation": 0 }),
                |r, _| r["track"] == "t1",
            ),
            ("build.ends", json!({}), |r, _| {
                r["ends"].as_array().is_some_and(|e| e.len() == 2)
            }),
            (
                "build.fits",
                json!({ "end": { "cell": [8, 0, 16], "side": "-z" }, "limit": 3 }),
                |r, _| r["fits"].as_array().is_some_and(|f| f.len() == 3) && r["total"] == 7,
            ),
            ("build.set", json!({ "laps": 5 }), |_, s| {
                s.doc.built(1).is_some_and(|t| t.laps == 5)
            }),
            ("build.remove", json!({ "blocks": [there] }), |_, s| {
                s.doc.built(1).is_some_and(|t| t.layout.len() == 1)
            }),
            ("build.get", json!({ "track": "last" }), |r, _| {
                r["missing"] == json!(["finish"]) && r["list"][0]["block"] == "sta/0x04"
            }),
            ("build.go_back", json!({ "when": 60 }), |_, s| {
                s.doc.built(1).is_some_and(|t| t.layout.len() == 2)
            }),
            ("build.copy", json!({ "track": "t1" }), |r, _| {
                r["track"] == "t2"
            }),
            ("build.list", json!({ "names": true }), |r, _| {
                r["tracks"][1]["name"] == "Hills (copy)"
            }),
            (
                "build.solve",
                json!({ "puzzle": "puz/easy/0", "open": true }),
                |r, s| r["track"] == "t3" && r["is_new"] == true && s.building.open() == Some(3),
            ),
            ("build.clear", json!({ "track": "t1" }), |_, s| {
                s.doc.built(1).is_some_and(|t| t.layout.is_empty())
            }),
            ("build.close", json!({}), |_, s| s.building.open().is_none()),
        ],
    }
}
