//! Tracks that are built here. A program works on what it has made.

use serde_json::json;
use tmds_core::pieces::Environment;

use super::Area;

/// A track that somebody has given away: a start and a finish.
fn shared_example() -> String {
    let file = json!({ "format": "tmds-track", "version": 1, "needs": 1, "environment": "stadium", "laps": 3,
        "name": "Jo's dash", "blocks": [["sta/0x04", 8, 0, 17, 0], ["sta/0x07", 8, 0, 16, 0]] });
    crate::own::to_base64(file.to_string().as_bytes())
}

/// A track of Nations Forever: a start, a straight, dirt, which there is not here, and a finish.
fn nations_example() -> String {
    let mut made = crate::build::made_up::gbx::Made::default();
    made.blocks[2].0 = "StadiumRoadDirt".to_owned();
    crate::own::to_base64(&made.file())
}

pub fn area() -> Area {
    let curve = json!({ "blocks": [{ "block": "sta/0x01", "cell": [8, 0, 16], "rotation": 1 }], "track": "t1" });
    let there = json!({ "block": "sta/0x01", "cell": [8, 0, 16] });
    let own = crate::build::made_up::hill("Hill", Environment::Stadium, 1, 200);
    let hill = json!({ "blocks": [there], "own": own.json() });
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
            ("build.wear", hill, |_, s| {
                s.doc.built(1).is_some_and(|t| t.layout.has_own())
            }),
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
            (
                "build.export",
                json!({ "track": "t1", "name": true, "to": "return" }),
                |r, _| r["bytes"].is_string() && r["goes_on_from"] == json!([]),
            ),
            (
                "build.import",
                json!({ "from": { "bytes": shared_example() } }),
                |r, _| r["track"] == "t3" && r["is_new"] == true && r["ghosts"] == 0,
            ),
            ("build.list", json!({ "names": true }), |r, _| {
                r["tracks"][1]["name"] == "Hills (copy)"
            }),
            (
                "build.solve",
                json!({ "puzzle": "puz/easy/0", "open": true }),
                |r, s| r["track"] == "t4" && r["is_new"] == true && s.building.open() == Some(4),
            ),
            ("build.clear", json!({ "track": "t1" }), |_, s| {
                s.doc.built(1).is_some_and(|t| t.layout.is_empty())
            }),
            (
                "build.preview_nations",
                json!({ "from": { "bytes": nations_example() } }),
                |r, _| {
                    r["fit"] == 3 && r["left"][0]["kind"] == "dirt" && r["parts"][0]["gaps"] == 1
                },
            ),
            (
                "build.import_nations",
                json!({ "from": { "bytes": nations_example() }, "name": "Theirs" }),
                |r, _| r["track"] == "t5" && r["blocks"] == 3 && r["gaps"] == 1,
            ),
            ("build.gaps", json!({ "track": "t5" }), |r, _| {
                r["gaps"][0]["block"] == "StadiumRoadDirt"
                    && r["gaps"][0]["nearest"]["block"] == "sta/0x02"
            }),
            (
                "build.close_gaps",
                json!({ "track": "t5", "blocks": ["StadiumRoadDirt"] }),
                |r, s| r["open"] == 0 && s.doc.built(5).is_some_and(|t| t.layout.len() == 4),
            ),
            ("build.close", json!({}), |_, s| s.building.open().is_none()),
        ],
    }
}
