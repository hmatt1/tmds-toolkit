use serde_json::json;
use tmds_core::ghosts::Medal;

use super::Area;
use crate::GhostKey;
use crate::tests::import;

fn table(text: &str) -> String {
    crate::own::to_base64(text.as_bytes())
}

pub fn area() -> Area {
    Area {
        before: vec![],
        examples: vec![
            (
                "ghosts.set",
                json!({ "ghosts": ["silver", "bronze"], "shown": true }),
                |_, s| Medal::ALL.iter().all(|m| s.doc.medal_shown(*m)),
            ),
            ("ghosts.follow", json!({ "ghost": "silver" }), |_, s| {
                s.stage.followed == GhostKey::Medal(Medal::Silver)
            }),
            ("ghosts.import", import("Anna"), |r, _| {
                r["ghost"] == "g1" && r["job"] == "j4"
            }),
            (
                "ghosts.export",
                json!({ "ghost": "g1", "to": "return" }),
                |r, _| {
                    r["has_buttons"] == false && r["bytes"].as_str().is_some_and(|b| b.len() > 1000)
                },
            ),
            (
                "ghosts.select",
                json!({ "ghosts": { "kind": "file", "name": "ann" } }),
                |r, _| r["selected"] == json!(["g1"]),
            ),
            (
                "ghosts.duplicate",
                json!({ "ghosts": ["gold", "selected"] }),
                |r, s| {
                    r["ghosts"] == json!(["g2", "g3"])
                        && s.doc.name(GhostKey::Number(3)) == Some("Anna, copy")
                },
            ),
            (
                "ghosts.move",
                json!({ "ghosts": ["g3", "g1"], "before": "gold" }),
                |_, s| {
                    let list = s.race.iter().flat_map(|r| &r.ghosts);
                    let first: Vec<String> = list.take(3).map(|e| e.key.to_string()).collect();
                    first == ["g3", "g1", "gold"]
                },
            ),
            (
                "ghosts.get_path",
                json!({ "ghost": "gold", "every_steps": 60 }),
                |r, _| {
                    r["points"][1]["step"] == 60
                        && r["points"][1]["distance_m"].as_f64()
                            > r["points"][0]["distance_m"].as_f64()
                },
            ),
            (
                "ghosts.get_gaps",
                json!({ "ghost": "silver", "against": "gold" }),
                |r, _| {
                    r["by"] == "race"
                        && r["gaps"][3]["gap_raw"].as_i64() > Some(0)
                        && r["gaps"][3]["section_gap_s"].as_f64() < r["gaps"][3]["gap_s"].as_f64()
                },
            ),
            ("ghosts.export_csv", json!({ "to": "return" }), |r, _| {
                let text = r["text"].as_str().unwrap_or_default();
                r["rows"] == 6
                    && text.contains("\r\ng1,sta/practice/0,x")
                    && text.contains(",Anna,file,")
            }),
            (
                "ghosts.preview_csv",
                json!({ "from": { "bytes": table("ghost,skin\ng1,3\ngold,16\n") } }),
                |r, _| {
                    r["changing"] == 1
                        && r["unsure"] == 1
                        && r["list"][0]["changes"][0]
                            == json!({ "column": "skin", "from": "0", "to": "3" })
                        && r["list"][0]["name"] == "Anna"
                        && r["list"][1]["column"] == "skin"
                        && r["list"][1]["line"] == 3
                },
            ),
            (
                "ghosts.import_csv",
                json!({ "from": { "bytes": table("ghost;start_steps;tags\ng1;-10;wet late\ngold;;\n") } }),
                |_, s| {
                    let whose = crate::Whose::Own(1);
                    s.doc.offset(whose) == -10 && s.doc.tags(whose).len() == 2
                },
            ),
            ("ghosts.remove", json!({ "ghosts": "own" }), |_, s| {
                !s.doc.has(1)
            }),
            ("ghosts.list", json!({}), |r, _| {
                r["ghosts"][0]["ghost"] == "gold" && r["ghosts"][1]["shown"] == true
            }),
            ("ghosts.get", json!({ "ghost": "gold" }), |r, _| {
                r["splits"][2]["place"] == json!({ "kind": "checkpoint", "number": 1, "lap": 2 })
                    && r["splits"][1]["place"] == json!({ "kind": "lap_end", "lap": 1 })
                    && r["splits"][3]["place"] == json!({ "kind": "finish" })
            }),
        ],
    }
}
