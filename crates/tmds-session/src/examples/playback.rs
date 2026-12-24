use serde_json::json;

use super::Area;

pub fn area() -> Area {
    Area {
        before: vec![],
        examples: vec![
            ("playback.play", json!({}), |_, s| {
                s.stage.transport.playing && s.stage.transport.went_behind == 0
            }),
            ("playback.pause", json!({}), |_, s| {
                !s.stage.transport.playing
            }),
            ("playback.seek", json!({ "at": { "step": 75 } }), |r, s| {
                r["step"] == 75.0 && s.stage.transport.ticks() == 75.0
            }),
            ("playback.step", json!({ "steps": -5 }), |r, _| {
                r["step"] == 70.0
            }),
            ("playback.advance", json!({ "steps": 5 }), |r, _| {
                r["step"] == 75.0
            }),
            ("playback.set", json!({ "speed": 0.5 }), |_, s| {
                s.stage.transport.speed == 0.5
            }),
            ("playback.get", json!({}), |r, _| {
                r["track"] == "sta/practice/0" && r["step"] == 75.0 && r["race_time_s"].is_number()
            }),
        ],
    }
}
