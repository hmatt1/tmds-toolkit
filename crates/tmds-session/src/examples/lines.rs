use serde_json::json;

use super::Area;

pub fn area() -> Area {
    let by_speed = json!({
        "shown": true, "width": 1.5, "width_in": "world", "opacity": 0.8, "through": "hidden", "part": "next", "next_s": 5,
        "colour": { "by": "speed", "stops": [{ "share": 0, "colour": "#0000ff" }, { "share": 1, "colour": "#FFff00" }],
                    "range": { "min": 80, "max": 250 } },
        "trail_s": 4, "legend": false,
    });
    Area {
        before: vec![],
        examples: vec![
            ("lines.set", by_speed, |_, s| {
                let look = s.doc.line(None);
                s.doc.lines_shown() && !s.doc.legend_shown() && look.width.value() == 1.5
            }),
            ("lines.get", json!({ "ghost": "gold" }), |r, _| {
                r["shown"] == true
                    && r["trail_s"] == 4.0
                    && r["as_all_others"] == true
                    && r["colour"]["range"]["max"] == 250.0
            }),
            ("lines.get_legend", json!({}), |r, _| {
                r["ghost"] == "gold"
                    && r["unit"] == "km/h"
                    && r["stops"][1] == json!({ "value": 250.0, "colour": "#ffff00" })
            }),
        ],
    }
}
