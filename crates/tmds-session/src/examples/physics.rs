//! The physics lab, with a drive that has been kept: its buttons are known.

use serde_json::json;

use super::Area;

pub fn area() -> Area {
    Area {
        before: vec![
            ("drive.start", json!({})),
            ("drive.hold", json!({ "accelerate": true })),
            ("playback.step", json!({ "steps": 300 })),
            ("drive.stop", json!({ "keep": true })),
        ],
        examples: vec![
            ("+ghosts.follow", json!({ "ghost": "g1" }), |_, _| true),
            ("+playback.seek", json!({ "at": { "step": 60 } }), |_, _| {
                true
            }),
            ("physics.open", json!({}), |_, s| s.stage.lab.is_open),
            (
                "physics.set_overlays",
                json!({ "surface": true, "grip": false }),
                |_, s| s.stage.lab.overlays.surface && !s.stage.lab.overlays.grip,
            ),
            // The first stage of step 61.
            ("physics.step_stages", json!({ "stages": 1 }), |r, _| {
                r["step"] == 61.0 && r["stage"] == "input"
            }),
            ("physics.get_step", json!({ "ghost": "g1" }), |r, _| {
                r["how"] == "exact" && r["step"] == 61 && r["accelerator"] == true
            }),
            (
                "physics.explain",
                json!({ "at": { "step": 60 }, "stage": "engine" }),
                |r, _| {
                    let engine = &r["stages"][0];
                    engine["equations"][0]["rule"] == "steering"
                        && r["sentences"][0] == "The engine pulls in gear 1."
                },
            ),
            ("physics.step", json!({ "steps": -30 }), |r, _| {
                r["step"] == 31.0 && r["waits_at_step"].is_null()
            }),
            ("physics.close", json!({}), |_, s| !s.stage.lab.is_open),
        ],
    }
}

/// At the wheel, and looking back.
pub fn look_area() -> Area {
    Area {
        before: vec![
            ("drive.start", json!({})),
            ("drive.hold", json!({ "accelerate": true })),
            ("playback.step", json!({ "steps": 300 })),
        ],
        examples: vec![
            ("+physics.step", json!({ "steps": -50 }), |_, _| true),
            // Step 119 was the last one.
            ("drive.from_here", json!({}), |_, s| {
                s.drive.wheel().map(|w| (w.step_now(), w.looks_back())) == Some((69, None))
            }),
        ],
    }
}
