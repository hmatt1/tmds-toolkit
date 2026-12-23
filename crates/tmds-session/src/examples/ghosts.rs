use serde_json::json;
use tmds_core::ghosts::Medal;

use super::Area;
use crate::GhostKey;
use crate::tests::import;

pub fn area() -> Area {
    Area {
        before: vec![],
        examples: vec![
            (
                "ghosts.set",
                json!({ "ghosts": ["silver", "bronze"], "shown": true }),
                |_, s| Medal::ALL.iter().all(|m| s.doc.medal_shown(*m)),
            ),
            ("ghosts.follow", json!({ "ghost": "silver" }), |_, s| {
                s.stage.followed == GhostKey::Medal(Medal::Silver)
            }),
            ("ghosts.import", import("Anna"), |r, _| {
                r["ghost"] == "g1" && r["job"] == "j4"
            }),
            (
                "ghosts.export",
                json!({ "ghost": "g1", "to": "return" }),
                |r, _| r["buttons"] == false && r["bytes"].as_str().is_some_and(|b| b.len() > 1000),
            ),
            ("ghosts.remove", json!({ "ghosts": "own" }), |_, s| {
                !s.doc.has(1)
            }),
            ("ghosts.list", json!({}), |r, _| {
                r["ghosts"][0]["ghost"] == "gold" && r["ghosts"][1]["shown"] == true
            }),
            ("ghosts.get", json!({ "ghost": "gold" }), |r, _| {
                r["splits"][2]["at"] == json!({ "kind": "checkpoint", "number": 1, "lap": 2 })
                    && r["splits"][1]["at"] == json!({ "kind": "lap_end", "lap": 1 })
                    && r["splits"][3]["at"] == json!({ "kind": "finish" })
            }),
        ],
    }
}
