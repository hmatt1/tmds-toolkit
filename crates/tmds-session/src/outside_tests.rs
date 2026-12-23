//! What programs get: answers when a job is done, what a call would do, `last`, revisions, and names that mean the same everywhere.

use serde_json::{Value as Json, json};

use crate::commands::{spec, specs};
use crate::made_up;
use crate::tests::{import, started};
use crate::*;

const ME: Caller = Caller::Connection(1);
const OTHER: Caller = Caller::Connection(2);

/// With the made-up race, read to its end.
fn studio() -> Session {
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    s
}

fn call(s: &mut Session, name: &str, params: Json) -> Json {
    s.call(ME, name, params)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// As a host does it that finishes its jobs before it answers.
fn ask(s: &mut Session, name: &str, params: Json, options: Json) -> Result<Json, Error> {
    let options = Options::read(options).expect("options");
    match s.call_from_outside(ME, name, params, &options) {
        Answer::Now(a) => a,
        Answer::Later(w) => {
            made_up::finish_jobs(s);
            s.answer_of(&w).expect("it is done")
        }
    }
}

/// `g1` from a drive with the gas held for 300 steps, and `g2`, a run of it.
fn with_a_run() -> Session {
    let mut s = studio();
    call(&mut s, "drive.start", json!({}));
    call(&mut s, "drive.hold", json!({ "accelerate": true }));
    call(&mut s, "drive.step", json!({ "steps": 300 }));
    call(&mut s, "drive.stop", json!({ "keep": true }));
    made_up::finish_jobs(&mut s);
    call(&mut s, "runs.add", json!({ "of": "last" }));
    s
}

#[test]
fn a_call_is_answered_when_its_job_is_done() {
    let mut s = studio();
    let first = ask(&mut s, "ghosts.import", import("Anna"), json!({})).expect("comes");
    assert_eq!(
        (&first["state"], &first["ghost"]),
        (&json!("done"), &json!("g1"))
    );
    assert!(first["job"].is_string() && first["revision"].as_u64() > Some(0));
    let start = ask(&mut s, "drive.start", json!({}), json!({})).expect("starts");
    assert_eq!(start["state"], "done", "the same shape");
    call(&mut s, "drive.stop", json!({}));
    // Whoever does not want to wait gets the job.
    let now = ask(
        &mut s,
        "ghosts.import",
        import("Bea"),
        json!({ "wait": false }),
    )
    .expect("begins");
    assert_eq!(now["state"], "running");
    made_up::finish_jobs(&mut s);
    let is = call(&mut s, "jobs.get", json!({ "job": now["job"] }));
    assert_eq!(
        (&is["state"], &is["ghost"]),
        (
            &now["state"].as_str().map_or(Json::Null, |_| json!("done")),
            &json!("g2")
        )
    );
    // What goes wrong in a job is the call's error.
    let junk = json!({ "from": { "bytes": to_base64(b"no ghost at all") } });
    let e = ask(&mut s, "ghosts.import", junk, json!({})).expect_err("refused");
    assert_eq!(e.kind, Kind::RefusedFile);
    assert!(e.data.iter().any(|(k, _)| *k == "job"));
    // A question is no job, also if its answer names one.
    let get = ask(&mut s, "jobs.get", json!({ "job": now["job"] }), json!({})).expect("known");
    assert!(get.get("revision").is_none());
}

#[test]
fn last_is_everybodys_own() {
    let mut s = studio();
    let none = s
        .call(ME, "ghosts.get", json!({ "ghost": "last" }))
        .expect_err("nothing yet");
    assert_eq!((none.kind, none.why()), (Kind::NotNow, Some("no_last")));
    ask(&mut s, "ghosts.import", import("Mine"), json!({})).expect("comes");
    let copy = s
        .call(OTHER, "ghosts.duplicate", json!({ "ghosts": "gold" }))
        .expect("copies");
    assert_eq!(copy["ghosts"], json!(["g2"]));
    assert_eq!(
        call(&mut s, "ghosts.get", json!({ "ghost": "last" }))["ghost"],
        "g1"
    );
    let theirs = s
        .call(OTHER, "ghosts.get", json!({ "ghost": "last" }))
        .expect("there");
    assert_eq!(theirs["ghost"], "g2");
    // Only where a ghost is named.
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": ["last"], "name": "last" }),
    );
    assert_eq!(s.state().doc.name(GhostKey::Number(1)), Some("last"));
}

#[test]
fn what_is_tried_changes_nothing() {
    let mut s = studio();
    let before = (s.state().doc.clone(), s.revision());
    let hide = json!({ "ghosts": "gold", "shown": false });
    let would = ask(
        &mut s,
        "ghosts.set",
        hide.clone(),
        json!({ "dry_run": true }),
    )
    .expect("could");
    assert_eq!(
        would,
        json!({ "count": 1, "dry_run": true, "would_change": true })
    );
    let same = json!({ "ghosts": { "tag": "nobody" }, "shown": true });
    let would = ask(&mut s, "ghosts.set", same, json!({ "dry_run": true })).expect("could");
    assert_eq!(would["would_change"], false);
    let bad = json!({ "ghosts": "gold", "opacity": 7 });
    ask(&mut s, "ghosts.set", bad, json!({ "dry_run": true })).expect_err("says why");
    assert!(s.state().doc == before.0 && s.revision() == before.1);
    // The next one is meant.
    ask(&mut s, "ghosts.set", hide, json!({})).expect("hides");
    assert!(s.revision() > before.1);
    let e = ask(
        &mut s,
        "playback.pause",
        json!({}),
        json!({ "dry_run": true }),
    )
    .expect_err("not that");
    assert_eq!((e.kind, e.why()), (Kind::Unavailable, Some("no_dry_run")));
}

#[test]
fn a_revision_is_that_of_the_project() {
    let mut s = studio();
    let hide = |on: bool| json!({ "ghosts": "gold", "shown": on });
    let done = ask(&mut s, "ghosts.set", hide(false), json!({})).expect("hides");
    let mine = done["revision"].clone();
    // Looking at it is no change.
    call(&mut s, "playback.seek", json!({ "at": { "step": 5 } }));
    ask(
        &mut s,
        "ghosts.set",
        hide(true),
        json!({ "if_revision": mine }),
    )
    .expect("still so");
    s.call(
        OTHER,
        "ghosts.set",
        json!({ "ghosts": "silver", "skin": 3 }),
    )
    .expect("sets");
    let e = ask(
        &mut s,
        "ghosts.set",
        hide(false),
        json!({ "if_revision": mine }),
    )
    .expect_err("not any more");
    assert_eq!((e.kind, e.why()), (Kind::Conflict, Some("revision")));
    let now = s.revision();
    call(&mut s, "edit.undo", json!({}));
    assert!(s.revision() > now, "undo is a change, too");
}

#[test]
fn without_a_window_no_time_goes_by() {
    let mut s = studio();
    s.without_window();
    for name in ["playback.play", "drive.resume"] {
        let e = s
            .call(ME, name, json!({}))
            .expect_err("would wait for ever");
        assert_eq!((e.kind, e.why()), (Kind::Unavailable, Some("no_window")));
        assert!(e.data.contains(&("instead", json!("playback.advance"))));
    }
    assert_eq!(
        call(&mut s, "playback.advance", json!({ "steps": 90 }))["step"],
        90.0
    );
    call(&mut s, "drive.start", json!({}));
    call(&mut s, "drive.hold", json!({ "accelerate": true }));
    assert_eq!(
        call(&mut s, "playback.advance", json!({ "steps": 200 }))["step"],
        19.0
    );
    let e = s
        .call(ME, "playback.step", json!({ "steps": 1 }))
        .expect_err("they drive");
    assert!(e.data.contains(&("instead", json!("drive.step"))));
}

/// What a session cannot do itself is not done by accident.
#[test]
fn files_are_for_whoever_has_them() {
    let mut s = studio();
    let path = json!({ "path": "x/PRIVATE.ghost" });
    for (name, params) in [
        ("ghosts.import", json!({ "from": path })),
        ("ghosts.import", json!({ "from": { "stored": "f1" } })),
        ("ghosts.import_csv", json!({ "from": path })),
        ("ghosts.preview_csv", json!({ "from": path })),
        ("ghosts.export", json!({ "ghost": "gold", "to": path })),
        ("ghosts.export_csv", json!({ "to": path })),
    ] {
        let e = s
            .call(Caller::Person, name, params)
            .expect_err("no files here");
        assert_eq!(
            (e.kind, e.why()),
            (Kind::Unavailable, Some("no_files")),
            "{name}"
        );
        assert!(!e.message.contains("PRIVATE"));
    }
}

/// Whatever takes a file or writes one says so by its type; and every command that writes can also say what it would do.
#[test]
fn every_from_and_to_is_seen() {
    let mut seen = 0;
    for s in specs() {
        for f in s.fields {
            let is_file = matches!(f.name, "from" | "to");
            let mut params = json!({ f.name: { "path": "a/b" } });
            let needs = s.needs(&mut params);
            let found = needs.reads_file.is_some() || needs.writes_file.is_some();
            assert_eq!(found, is_file, "{} {}", s.name, f.name);
            if needs.writes_file.is_some() {
                assert!(s.has_dry_run(), "{}", s.name);
                assert!(s.fields.iter().any(|f| f.name == "overwrite"), "{}", s.name);
            }
            let overwrites = s.needs(&mut json!({ f.name: true })).overwrites;
            assert_eq!(overwrites, f.name == "overwrite", "{} {}", s.name, f.name);
            seen += usize::from(is_file);
        }
    }
    assert_eq!(seen, 5, "ghosts.import, two for tables, two for writing");
}

#[test]
fn schemas_name_every_field() {
    for s in specs() {
        let schema = s.schema();
        let all = schema["properties"].as_object().expect("an object");
        assert_eq!(all.len(), s.fields.len(), "{}", s.name);
        for f in s.fields {
            let words = all[f.name]["description"].as_str().unwrap_or_default();
            assert!(
                words.len() > 5 && !words.contains("  "),
                "{} {}",
                s.name,
                f.name
            );
        }
        assert_eq!(schema["additionalProperties"], false);
    }
    let set = spec("ghosts.set").expect("there").schema();
    assert_eq!(set["required"], json!(["ghosts"]));
}

/// Every `not_now` has a `why`: a script cannot read sentences.
#[test]
fn no_not_now_without_a_reason() {
    let sources =
        std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).expect("our sources");
    let new = ["Error::new(Kind::", "NotNow"].concat();
    for file in sources.flatten().filter(|f| f.path().is_file()) {
        let text = std::fs::read_to_string(file.path()).expect("text");
        let flat = text.split_whitespace().collect::<String>();
        assert!(
            !flat.contains(&new),
            "{:?}: Error::not_now has the reason",
            file.file_name()
        );
    }
}

#[test]
fn a_gap_says_where_it_was_lost() {
    let mut s = studio();
    let r = call(
        &mut s,
        "ghosts.get_gaps",
        json!({ "ghost": "bronze", "against": "gold" }),
    );
    let gaps = r["gaps"].as_array().expect("a list");
    let of = |g: &Json, name: &str| g[name].as_i64().expect("a number");
    let sum: i64 = gaps.iter().map(|g| of(g, "section_gap_raw")).sum();
    let last = gaps.last().expect("a finish");
    assert_eq!(
        (sum, last["place"]["kind"].as_str()),
        (of(last, "gap_raw"), Some("finish"))
    );
    let s_of = last["gap_s"].as_f64().expect("a number");
    assert_eq!(s_of * 4096.0, of(last, "gap_raw") as f64);
    // On the timeline whoever starts later has not lost that in the first section.
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": "bronze", "offset_steps": 100 }),
    );
    let ask = json!({ "ghost": "bronze", "against": "gold", "by": "timeline" });
    let later = call(&mut s, "ghosts.get_gaps", ask);
    assert_eq!(
        later["gaps"][0]["section_gap_raw"],
        gaps[0]["section_gap_raw"]
    );
    assert!(of(&later["gaps"][0], "gap_raw") > of(&gaps[0], "gap_raw"));
}

#[test]
fn variants_can_be_ranked_before_the_finish() {
    let mut s = with_a_run();
    let without = |from: i32| json!({ "changes": [{ "from_step": from, "to_step": 119, "presses": [], "buttons": ["accelerate"] }] });
    let ask = json!({ "run": "last", "until_step": 119, "variants": [without(30), { "changes": [] }, without(80)] });
    let r = call(&mut s, "runs.try", ask);
    let far: Vec<f64> = (0..3)
        .map(|i| r["results"][i]["progress_m"].as_f64().expect("a number"))
        .collect();
    assert!(
        far[0] < far[2] && far[2] < far[1] && far[0] > 0.0,
        "{far:?}"
    );
    // The whole way of the ghost it is a copy of, which it drives to the end.
    let path = call(&mut s, "ghosts.get_path", json!({ "ghost": "g1" }));
    let end = path["points"]
        .as_array()
        .and_then(|p| p.last()?["distance_m"].as_f64());
    assert!(
        (far[1] - end.expect("a way")).abs() < 0.5,
        "{far:?} {end:?}"
    );
}

#[test]
fn a_change_of_buttons_says_how_the_run_ends() {
    let mut s = with_a_run();
    let set = json!({ "run": "last", "from_step": 119, "to_step": 3000,
        "presses": [{ "button": "accelerate", "from_step": 119, "to_step": 3000 }] });
    let r = call(&mut s, "runs.set_presses", set.clone());
    let is = call(&mut s, "runs.get", json!({ "run": "last" }));
    assert_eq!(r["state"], "finished");
    for name in [
        "finish_time_raw",
        "finish_time_s",
        "finish_gap_raw",
        "driven_to_step",
    ] {
        assert_eq!(r[name], is[name], "{name}");
    }
    call(&mut s, "edit.undo", json!({}));
    // Only tried, nobody has driven it.
    let would = ask(&mut s, "runs.set_presses", set, json!({ "dry_run": true })).expect("could");
    assert!(would["state"].is_null() && would["would_change"] == true);
}

/// A table with the ghosts of all tracks changes those of the open one.
#[test]
fn a_table_of_all_tracks() {
    let mut s = studio();
    ask(&mut s, "ghosts.import", import("Here"), json!({})).expect("comes");
    let (mut other, slices) = started();
    drop(slices);
    // Nothing is open: only the project's.
    let empty = call(
        &mut other,
        "ghosts.export_csv",
        json!({ "to": "return", "all_tracks": true }),
    );
    assert_eq!(empty["rows"], 3, "the open one's medals");
    let race = Race {
        source: tmds_core::tracks::TrackSource::parse("des/easy/1").expect("a track"),
        ..made_up::race()
    };
    s.open_race(Some(race));
    let all = call(
        &mut s,
        "ghosts.export_csv",
        json!({ "to": "return", "all_tracks": true }),
    );
    let text = all["text"].as_str().expect("a text").to_owned();
    assert_eq!(all["rows"], 4);
    assert!(
        text.contains("\r\ng1,sta/practice/0,x") && text.contains("\r\ngold,des/easy/1,x"),
        "{text}"
    );
    let changed = text.replace(",Here,", ",There,");
    let from = json!({ "from": { "bytes": to_base64(changed.as_bytes()) } });
    let p = call(&mut s, "ghosts.preview_csv", from.clone());
    assert_eq!(
        (&p["elsewhere"], &p["changing"], &p["wrong"]),
        (&json!(1), &json!(0), &json!(0)),
        "{p}"
    );
    s.open_race(Some(made_up::race()));
    made_up::finish_jobs(&mut s);
    let p = call(&mut s, "ghosts.preview_csv", from);
    assert_eq!(
        (&p["elsewhere"], &p["changing"]),
        (&json!(3), &json!(1)),
        "{p}"
    );
    // The field's name in `ghosts.set` is one for its column, too.
    let table = to_base64(b"ghost,offset_steps\ng1,30\n");
    call(
        &mut s,
        "ghosts.import_csv",
        json!({ "from": { "bytes": table } }),
    );
    assert_eq!(s.state().doc.offset(Whose::Own(1)), 30);
}

/// What cannot be seen gets into no name, no tag and no preview.
#[test]
fn hidden_letters_stay_out() {
    let mut s = studio();
    ask(&mut s, "ghosts.import", import("Anna"), json!({})).expect("comes");
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": "last", "name": "An\u{200b}na\u{e0041}", "tags": ["w\u{2060}et"] }),
    );
    let whose = Whose::Own(1);
    assert_eq!(s.state().doc.name(GhostKey::Number(1)), Some("Anna"));
    assert_eq!(&*s.state().doc.tags(whose)[0], "wet");
    let table = to_base64("ghost,name,tags\ng1,Be\u{feff}a\u{e0020},d\u{200b}ry\n".as_bytes());
    let p = call(
        &mut s,
        "ghosts.preview_csv",
        json!({ "from": { "bytes": table } }),
    );
    let to = |i: usize| p["list"][0]["changes"][i]["to"].clone();
    assert_eq!((to(0), to(1)), (json!("Bea"), json!("dry")));
}

/// Undo brings back what `ghosts.remove` has taken off the track, as the owner's rule wants it: nothing here is the end of a ghost.
#[test]
fn removing_is_not_the_end() {
    let mut s = studio();
    ask(&mut s, "ghosts.import", import("Anna"), json!({})).expect("comes");
    let before = s.state().doc.clone();
    call(&mut s, "ghosts.remove", json!({ "ghosts": "last" }));
    call(&mut s, "edit.undo", json!({}));
    assert!(s.state().doc == before);
    let words = spec("ghosts.remove").expect("there").words();
    assert!(
        words.contains("edit.undo")
            && words.contains("No file is deleted")
            && words.contains("library"),
        "{words}"
    );
}
