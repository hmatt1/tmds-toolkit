use serde_json::json;

use super::Area;
use crate::GhostKey;

const RUN: GhostKey = GhostKey::Number(2);

/// With a drive that has been kept: `g1`, the gas held for 300 steps.
pub fn area() -> Area {
    Area {
        before: vec![
            ("drive.start", json!({})),
            ("drive.hold", json!({ "accelerate": true })),
            ("playback.step", json!({ "steps": 300 })),
            ("drive.stop", json!({ "keep": true })),
        ],
        examples: vec![
            ("runs.add", json!({ "of": "g1", "open": true }), |r, s| {
                r["run"] == "g2" && s.stage.timeline == Some(RUN) && s.start() == -181.0
            }),
            (
                "runs.set_presses",
                json!({ "run": "g2", "from_step": 40, "to_step": 60, "buttons": ["left", "brake"],
                    "presses": [{ "button": "left", "from_step": 45, "to_step": 55 }] }),
                |_, s| s.driven(2).and_then(|d| d.parted()) >= Some(45),
            ),
            (
                "runs.move_presses",
                json!({ "run": "g2", "from_step": 40, "to_step": 60, "by_steps": 20, "buttons": ["left"] }),
                |_, s| s.doc.run(2).and_then(|r| r.changed_from()) == Some(65),
            ),
            (
                "runs.insert_steps",
                json!({ "run": "g2", "at_step": 10, "steps": 30 }),
                |_, s| s.buttons(RUN).map(<[_]>::len) == Some(330),
            ),
            (
                "runs.delete_steps",
                json!({ "run": "g2", "from_step": 0, "to_step": 30 }),
                |_, s| s.buttons(RUN).map(<[_]>::len) == Some(300),
            ),
            (
                "runs.get",
                json!({ "run": "g2", "at_step": 100 }),
                |r, _| {
                    r["state"] == "no_more_buttons"
                        && r["of"] == "g1"
                        && r["last_step"] == 118
                        && r["at"]["kmh"].as_i64() > Some(10)
                },
            ),
            (
                "runs.try",
                json!({ "run": "g2", "at_step": 110, "most_steps": 5000, "variants": [{ "changes": [] },
                    { "changes": [{ "from_step": 80, "to_step": 119, "buttons": ["accelerate"], "presses": [] }] }] }),
                |r, _| {
                    let kmh = |i: usize| r["results"][i]["at"]["kmh"].as_i64();
                    r["tried"] == 2 && kmh(1) < kmh(0)
                },
            ),
            ("runs.hold_last", json!({ "run": "g2" }), |r, s| {
                r["steps"].as_u64() > Some(50)
                    && s.driven(2)
                        .is_some_and(|d| d.result().and_then(|r| r.time_raw()).is_some())
            }),
            (
                "runs.keep",
                json!({ "run": "g2", "name": "Better" }),
                |r, s| r["ghost"] == "g2" && s.doc.file(2).is_some() && s.stage.timeline.is_none(),
            ),
            ("timeline.open", json!({ "ghost": "gold" }), |_, s| {
                s.stage.timeline.is_some() && s.start() == 0.0
            }),
            ("timeline.close", json!({}), |_, s| {
                s.stage.timeline.is_none()
            }),
            // It is a run again.
            ("+edit.undo", json!({}), |_, _| true),
            ("runs.discard", json!({ "run": "g2" }), |_, s| !s.doc.has(2)),
        ],
    }
}
