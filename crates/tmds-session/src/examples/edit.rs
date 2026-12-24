//! Undo and jobs.

use serde_json::json;
use tmds_core::ghosts::Medal;

use super::Area;

pub fn area() -> Area {
    let show = json!({ "ghosts": ["silver", "bronze"], "shown": true });
    Area {
        before: vec![("ghosts.set", show)],
        examples: vec![
            ("edit.undo", json!({}), |r, s| {
                r["undone"] == "Show silver, bronze" && !s.doc.medal_shown(Medal::Silver)
            }),
            ("edit.redo", json!({}), |r, s| {
                r["redone"] == "Show silver, bronze" && s.doc.medal_shown(Medal::Silver)
            }),
            ("jobs.get", json!({ "job": "j1" }), |r, _| {
                r["state"] == "done"
            }),
        ],
    }
}
