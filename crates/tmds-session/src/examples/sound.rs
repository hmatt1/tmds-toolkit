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
                json!({ "preset": "quiet", "seen": "nothing", "skid": { "on": true, "whose": "all" } }),
                |_, s| {
                    let skid = s.doc.effect(Effect::Skid);
                    skid.on
                        && skid.whose == ForWhom::All
                        && !s.doc.effect(Effect::Engine).on
                        && !s.doc.effect(Effect::RaceDisplay).on
                },
            ),
            ("sound.horn", json!({}), |_, s| s.stage.horns == 1),
            ("effects.get", json!({}), |r, _| {
                // Gold has no buttons.
                let is = |on: bool, whose: Option<&str>, how: &str, in_the_game: bool| json!({ "on": on, "whose": whose, "how": how, "in_the_game": in_the_game });
                r["preset"].is_null()
                    && r["seen"] == "nothing"
                    && r["skid"] == is(true, Some("all"), "worked_out", false)
                    && r["countdown_beeps"]["whose"].is_null()
                    && r["start_lamps"] == is(true, None, "exact", false)
                    && r["race_display"] == is(false, None, "partly_ours", false)
            }),
        ],
    }
}
