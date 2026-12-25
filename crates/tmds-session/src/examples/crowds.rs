use serde_json::json;

use super::Area;
use crate::CrowdBy;
use crate::made_up::{ground, pack_file};

pub fn area() -> Area {
    let file = crate::own::to_base64(&pack_file(&ground(), 12));
    Area {
        before: vec![],
        examples: vec![
            (
                "crowds.open",
                json!({ "from": { "bytes": file } }),
                |r, s| r["crowd"] == 1 && r["tries"] == 12 && &*s.crowds()[0].name == "Made up",
            ),
            (
                "crowds.set",
                json!({ "crowd": 1, "most": 8, "colour": "training", "lines": true, "part": [0.25, 1] }),
                |_, s| {
                    let c = &s.crowds()[0];
                    let look = (c.look().by, c.look().lines);
                    look == (CrowdBy::Training, true) && c.most() == 8 && c.part() == [0.25, 1.0]
                },
            ),
            ("crowds.list", json!({ "best": 3 }), |r, _| {
                let c = &r["crowds"][0];
                c["tries"] == 12
                    && c["best"].as_array().is_some_and(|b| b.len() == 3)
                    && c["best"][0]["try"].as_u64() > Some(3)
            }),
            (
                "+crowds.set",
                json!({ "crowd": 1, "part": [0, 1], "shown": true }),
                |_, _| true,
            ),
            (
                "crowds.keep",
                json!({ "crowd": 1, "number": 4, "name": "The best" }),
                |r, _| r["ghost"] == "g1" && r["job"].is_string(),
            ),
            ("crowds.remove", json!({ "crowd": 1 }), |_, s| {
                s.crowds().is_empty()
            }),
        ],
    }
}
