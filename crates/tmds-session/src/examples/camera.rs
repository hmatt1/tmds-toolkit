use serde_json::json;

use super::Area;
use crate::Habits;

pub fn area() -> Area {
    Area {
        before: vec![],
        examples: vec![
            (
                "camera.set",
                json!({ "of": "behind", "yaw_deg": 90 + 720, "distance": 8 }),
                |r, s| r["distance"] == 8.0 && s.stage.behind.yaw == std::f32::consts::FRAC_PI_2,
            ),
            (
                "camera.choose",
                json!({ "camera": "next", "when": "watching", "loops": true }),
                |r, s| {
                    let c = &s.stage.cameras;
                    r["camera"] == "bumper"
                        && r["watching"]["loops"] == true
                        && c.driving == Habits::DRIVING
                },
            ),
        ],
    }
}
