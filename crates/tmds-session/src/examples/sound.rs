//! Sound and effects.

use serde_json::json;

use super::Area;
use crate::sounds::{Effect, ForWhom};

pub fn area() -> Area {
    Area {
        before: vec![],
        examples: vec![
            ("sound.set", json!({ "on": true, "volume": 0.5 }), |r, s| {
                r["on"] == true && s.stage.sound.volume == 0.5
            }),
            (
                "effects.set",
                json!({ "preset": "quiet", "skid": { "on": true, "whose": "all" } }),
                |_, s| {
                    let skid = s.doc.effect(Effect::Skid);
                    skid.on && skid.whose == ForWhom::All && !s.doc.effect(Effect::Engine).on
                },
            ),
            ("sound.horn", json!({}), |_, s| s.stage.horns == 1),
            ("effects.get", json!({}), |r, _| {
                // Gold has no buttons.
                r["preset"].is_null()
                    && r["skid"] == json!({ "on": true, "whose": "all", "how": "worked_out" })
                    && r["countdown_beeps"]["whose"].is_null()
                    && r["start_lamps"] == json!({ "on": true, "whose": null, "how": "exact" })
            }),
        ],
    }
}
