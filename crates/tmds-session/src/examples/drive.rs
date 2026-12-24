use serde_json::json;

use super::Area;
use crate::Does;

pub fn area() -> Area {
    Area {
        before: vec![],
        examples: vec![
            ("drive.start", json!({ "skin": 3 }), |r, s| {
                r["job"] == "j4" && s.drive.skin() == Some(3)
            }),
            (
                "drive.hold",
                json!({ "accelerate": true, "left": false }),
                |_, s| s.drive.is_on(),
            ),
            ("drive.pause", json!({}), |_, s| {
                s.drive.wheel().is_some_and(|w| !w.is_running())
            }),
            ("drive.resume", json!({}), |_, s| s.drive.is_on()),
            ("drive.step", json!({ "steps": 60 }), |r, _| {
                r["driven"] == 60 && r["step"] == -121 && r["state"] == "paused"
            }),
            ("drive.back", json!({ "steps": 120 }), |_, s| {
                s.drive.wheel().map(|w| w.step_now()) == Some(-181)
            }),
            ("drive.restart", json!({}), |r, _| r["ghost"].is_null()),
            ("drive.get", json!({}), |r, _| {
                r["who"] == "c1" && r["step"] == -181 && r["won"].is_null()
            }),
            ("drive.stop", json!({}), |r, s| {
                r["ghost"].is_null() && !s.drive.is_on()
            }),
            (
                "drive.set_keys",
                json!({ "does": "horn", "keys": ["Q"] }),
                |_, s| s.keys.does("Q") == Some(Does::Horn),
            ),
        ],
    }
}

/// With a drive that has been kept.
pub fn over_area() -> Area {
    Area {
        before: vec![
            ("drive.start", json!({})),
            ("drive.hold", json!({ "accelerate": true })),
            ("drive.step", json!({ "steps": 300 })),
            ("drive.stop", json!({ "keep": true })),
        ],
        examples: vec![(
            "drive.take_over",
            json!({ "ghost": "g1", "at": { "step": 60 } }),
            |r, s| r["job"].is_string() && s.drive.is_on(),
        )],
    }
}

/// With a finished drive of the person's that they have not kept, and a kept one that they have undone.
pub fn last_area() -> Area {
    Area {
        before: vec![
            ("drive.start", json!({})),
            ("drive.hold", json!({ "accelerate": true })),
            ("drive.step", json!({ "steps": 300 })),
            ("drive.stop", json!({ "keep": true })),
        ],
        examples: vec![
            ("ghosts.get_buttons", json!({ "ghost": "g1" }), |r, _| {
                r["presses"][0]["button"] == "accelerate" && r["first_step"] == -181
            }),
            ("drive.keep_last", json!({ "name": "Nearly" }), |r, s| {
                r["ghost"] == "g2" && s.last.is_none()
            }),
            ("drive.bring_back", json!({}), |r, s| {
                r["ghost"] == "g3" && s.undone.is_empty()
            }),
        ],
    }
}
