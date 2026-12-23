//! Many ghosts by commands: looks, locks, selecting, order, copies, comparing, and the table.

use serde_json::{Value as Json, json};

use crate::made_up::{self, finish_jobs, open_crowd};
use crate::*;

const ME: Caller = Caller::Person;

fn call(s: &mut Session, name: &str, params: Json) -> Json {
    let r = s.call(ME, name, params.clone());
    r.unwrap_or_else(|e| panic!("{name} {params}: {e}"))
}

fn refused(s: &mut Session, name: &str, params: Json) -> Error {
    let before = s.state().doc.clone();
    let e = s.call(ME, name, params).expect_err("refused");
    assert!(s.state().doc == before, "nothing has changed: {e}");
    e
}

/// The medals and `g1` to so many, each read.
fn with(own: u32) -> Session {
    let mut s = Session::default();
    open_crowd(&mut s, own);
    finish_jobs(&mut s);
    s
}

fn list(s: &Session) -> Vec<String> {
    let all = s.state().race.iter().flat_map(|r| &r.ghosts);
    all.map(|e| e.key.to_string()).collect()
}

fn own(n: u32) -> Whose {
    Whose::Own(n)
}

fn table(text: &str) -> Json {
    json!({ "from": { "bytes": crate::own::to_base64(text.as_bytes()) } })
}

#[test]
fn one_change_of_many_is_one_step() {
    let mut s = with(5);
    let steps = s.history().len();
    let before = s.state().doc.clone();
    let set = json!({ "ghosts": "own", "skin": 4, "colour": "#FF8800", "opacity": 0.5, "name_tag": false,
        "add_tags": ["Wet", "wet", "late"], "offset_steps": 30, "offset_each_steps": 10 });
    call(&mut s, "ghosts.set", set);
    assert_eq!(s.history().len(), steps + 1);
    let doc = &s.state().doc;
    let offsets: Vec<i32> = (1..=5).map(|n| doc.offset(own(n))).collect();
    assert_eq!(offsets, [30, 40, 50, 60, 70]);
    assert_eq!((doc.solid(own(3)), doc.name_tag(own(3))), (50, false));
    assert_eq!(doc.colour(own(3)), Some(Rgb([255, 136, 0])));
    let tags: Vec<&str> = doc.tags(own(3)).iter().map(|t| &**t).collect();
    assert_eq!(tags, ["late", "Wet"], "each once");
    // From where each is.
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": ["g1", "g5"], "offset_by_steps": -5, "remove_tags": ["WET"] }),
    );
    let doc = &s.state().doc;
    assert_eq!([1, 2, 5].map(|n| doc.offset(own(n))), [25, 40, 65]);
    assert_eq!([1, 2].map(|n| doc.tags(own(n)).len()), [1, 2]);
    // Nobody is moved twice who is named twice.
    let twice = json!({ "ghosts": ["g1", "own", "g1"], "offset_by_steps": 1 });
    call(&mut s, "ghosts.set", twice);
    assert_eq!(s.state().doc.offset(own(1)), 26);
    for _ in 0..3 {
        call(&mut s, "edit.undo", json!({}));
    }
    assert!(s.state().doc == before);
    for (bad, kind) in [
        (json!({ "ghosts": "own", "opacity": 0.01 }), Kind::Invalid),
        (
            json!({ "ghosts": "own", "add_tags": ["two words"] }),
            Kind::Invalid,
        ),
        (
            json!({ "ghosts": "own", "tags": ["a", "b", "c", "d", "e", "f", "g", "h", "i"] }),
            Kind::TooLarge,
        ),
        (
            json!({ "ghosts": "own", "offset_each_steps": 100_000 }),
            Kind::Invalid,
        ),
        (json!({ "ghosts": "own", "colour": "red" }), Kind::Invalid),
        (
            json!({ "ghosts": { "kin": "run" }, "skin": 1 }),
            Kind::Invalid,
        ),
        (json!({ "ghosts": {}, "skin": 1 }), Kind::Invalid),
        (json!({ "ghosts": "selected", "skin": 1 }), Kind::NotNow),
    ] {
        let e = refused(&mut s, "ghosts.set", bad.clone());
        assert_eq!(e.kind, kind, "{bad}: {e}");
    }
}

/// A lock holds against every command that would change the ghost, and it is said whose.
#[test]
fn a_locked_ghost_takes_no_edit() {
    let mut s = with(3);
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": ["g2", "gold"], "locked": true }),
    );
    for (name, params) in [
        ("ghosts.set", json!({ "ghosts": "own", "skin": 9 })),
        ("ghosts.set", json!({ "ghosts": "g2", "name": "Other" })),
        ("ghosts.set", json!({ "ghosts": "gold", "offset_steps": 9 })),
        ("ghosts.remove", json!({ "ghosts": "own" })),
        ("lines.set", json!({ "ghosts": ["g1", "g2"], "width": 9 })),
        (
            "ghosts.set",
            json!({ "ghosts": "g2", "locked": true, "skin": 9 }),
        ),
    ] {
        let e = refused(&mut s, name, params.clone());
        assert!(e.message.contains("is locked"), "{name} {params}: {e}");
        assert_eq!(e.kind, Kind::NotNow);
    }
    // It can be looked at, copied and moved; the copy is free.
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": ["g2", "gold"], "shown": false }),
    );
    call(
        &mut s,
        "ghosts.move",
        json!({ "ghosts": "g2", "before": "g1" }),
    );
    call(&mut s, "ghosts.duplicate", json!({ "ghosts": "g2" }));
    call(&mut s, "ghosts.set", json!({ "ghosts": "g4", "skin": 9 }));
    call(&mut s, "lines.set", json!({ "width": 9 }));
    // Unlocked and changed in one go.
    let set = json!({ "ghosts": "g2", "locked": false, "skin": 9 });
    call(&mut s, "ghosts.set", set);
    assert_eq!(s.state().doc.skin(own(2)), Some(9));
    call(&mut s, "edit.undo", json!({}));
    assert!(s.state().doc.locked(own(2)));
    // How things begin is nobody's edit.
    let set = json!({ "ghosts": "g2", "name": "From the library" });
    s.call(Caller::Start, "ghosts.set", set).expect("sets");
    // A run, too.
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    call(&mut s, "drive.start", json!({}));
    s.advance(0.001, made_up::SEEN);
    s.advance(0.001, made_up::SEEN);
    s.start_jobs();
    call(&mut s, "drive.hold", json!({ "accelerate": true }));
    call(&mut s, "playback.step", json!({ "steps": 400 }));
    call(&mut s, "drive.stop", json!({ "keep": true }));
    finish_jobs(&mut s);
    call(&mut s, "runs.add", json!({ "of": "g1", "open": true }));
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": "g2", "locked": true }),
    );
    let press = json!([{ "button": "left", "from_step": 10, "to_step": 20 }]);
    let set = json!({ "run": "g2", "from_step": 0, "to_step": 50, "presses": press });
    for (name, params) in [
        ("runs.set_presses", set),
        ("runs.keep", json!({ "run": "g2" })),
        ("runs.discard", json!({ "run": "g2" })),
    ] {
        assert!(refused(&mut s, name, params).message.contains("locked"));
    }
}

#[test]
fn ghosts_are_selected_and_named_together() {
    let mut s = with(6);
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": ["g2", "g4"], "add_tags": ["wet"] }),
    );
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": "g4", "name": "Anna" }),
    );
    let before = (s.state().doc.clone(), s.history().len());
    let mut select = |params: Json| call(&mut s, "ghosts.select", params)["selected"].clone();
    assert_eq!(
        select(json!({ "ghosts": ["g5", "g1"] })),
        json!(["g1", "g5"])
    );
    assert_eq!(
        select(json!({ "ghosts": "g3", "how": "add" })),
        json!(["g1", "g3", "g5"])
    );
    assert_eq!(
        select(json!({ "ghosts": "g1", "how": "remove" })),
        json!(["g3", "g5"])
    );
    assert_eq!(
        select(json!({ "ghosts": { "tag": "WET" } })),
        json!(["g2", "g4"])
    );
    assert_eq!(
        select(json!({ "ghosts": { "tag": "wet", "name": "ANN" } })),
        json!(["g4"])
    );
    assert_eq!(
        select(json!({ "ghosts": { "kind": "medal" } })),
        json!(["gold", "silver", "bronze"])
    );
    assert_eq!(select(json!({ "ghosts": { "kind": "run" } })), json!([]));
    assert_eq!(
        (s.state().doc.clone(), s.history().len()),
        before,
        "no edit"
    );
    // Together, and without those that go.
    call(&mut s, "ghosts.select", json!({ "ghosts": ["g1", "g2"] }));
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": "selected", "shown": false }),
    );
    assert!(!s.state().doc.shown(1) && !s.state().doc.shown(2));
    call(&mut s, "ghosts.remove", json!({ "ghosts": "g1" }));
    assert_eq!(s.state().stage.selected.len(), 1);
    call(&mut s, "ghosts.select", json!({}));
    assert!(s.state().stage.selected.is_empty());
    call(&mut s, "ghosts.select", json!({ "ghosts": "all" }));
    s.open_race(None);
    assert!(s.state().stage.selected.is_empty());
}

#[test]
fn the_order_is_the_persons() {
    let mut s = with(5);
    assert_eq!(list(&s).join(" "), "gold silver bronze g1 g2 g3 g4 g5");
    let mut go = |params: Json, want: &str| {
        call(&mut s, "ghosts.move", params);
        assert_eq!(list(&s).join(" "), want);
    };
    go(
        json!({ "ghosts": "g5", "before": "gold" }),
        "g5 gold silver bronze g1 g2 g3 g4",
    );
    go(
        json!({ "ghosts": ["gold", "g2"], "after": "g4" }),
        "g5 silver bronze g1 g3 g4 gold g2",
    );
    go(
        json!({ "ghosts": ["g4", "g3", "g1"], "after": "silver" }),
        "g5 silver g4 g3 g1 bronze gold g2",
    );
    // Whoever comes later is the last one all the same.
    let copy = call(&mut s, "ghosts.duplicate", json!({ "ghosts": "g3" }));
    assert_eq!(copy["ghosts"], json!(["g6"]));
    assert_eq!(list(&s).last().map(String::as_str), Some("g6"));
    // As often between the same two as anybody likes.
    for i in 0..60 {
        let who = ["g1", "g2"][i % 2];
        call(
            &mut s,
            "ghosts.move",
            json!({ "ghosts": who, "after": "g5" }),
        );
        assert_eq!(list(&s)[1], who, "{i}");
        let mut all = list(&s);
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 9);
    }
    for bad in [
        json!({ "ghosts": "g1" }),
        json!({ "ghosts": "g1", "before": "g2", "after": "g3" }),
        json!({ "ghosts": "own", "before": "g2" }),
    ] {
        assert_eq!(refused(&mut s, "ghosts.move", bad).kind, Kind::Invalid);
    }
    let steps = s.history().len();
    for _ in 0..steps {
        call(&mut s, "edit.undo", json!({}));
    }
    assert_eq!(list(&s).join(" "), "gold silver bronze g1 g2 g3 g4 g5");
}

/// A copy has everything but the lock; that of a medal has nothing of the game's in it.
#[test]
fn a_copy_of_a_medal_is_a_reference() {
    let mut s = with(1);
    call(
        &mut s,
        "lines.set",
        json!({ "ghosts": "gold", "opacity": 0.4 }),
    );
    let set = json!({ "ghosts": "gold", "colour": "#010203", "offset_steps": 12, "locked": true });
    call(&mut s, "ghosts.set", set);
    let r = call(
        &mut s,
        "ghosts.duplicate",
        json!({ "ghosts": ["gold", "g1"] }),
    );
    assert_eq!(r["ghosts"], json!(["g2", "g3"]));
    let state = s.state();
    let race = state.race.as_ref().expect("a race");
    let gold = GhostKey::Medal(tmds_core::ghosts::Medal::Gold);
    let two = GhostKey::Number(2);
    let same = |a: GhostKey, b: GhostKey| {
        let [a, b] = [a, b].map(|k| race.driver(k).expect("at once"));
        std::sync::Arc::ptr_eq(a, b)
    };
    assert!(same(gold, two) && same(GhostKey::Number(1), GhostKey::Number(3)));
    assert_eq!(state.doc.name(two), Some("Gold, copy"));
    assert_eq!(
        (state.doc.offset(own(2)), state.doc.locked(own(2))),
        (12, false)
    );
    assert_eq!(state.line(two).opacity, 0.4);
    assert_eq!(
        race.entry(two).map(|e| e.skin),
        race.entry(gold).map(|e| e.skin)
    );
    assert!(state.doc.file(2).is_none() && state.file_of(2).is_none());
    let to = json!({ "ghost": "g2", "to": "return" });
    assert_eq!(refused(&mut s, "ghosts.export", to).kind, Kind::Invalid);
    let is = call(&mut s, "ghosts.get", json!({ "ghost": "g2" }));
    assert_eq!(is["buttons"]["state"], "medal");
    call(&mut s, "edit.undo", json!({}));
    assert_eq!(list(&s).len(), 4);
    call(&mut s, "edit.redo", json!({}));
    finish_jobs(&mut s);
    assert_eq!(list(&s).len(), 6);
    // Its number is never given again, and a copy of a copy is no longer called.
    let r = call(&mut s, "ghosts.duplicate", json!({ "ghosts": "g3" }));
    assert_eq!(r["ghosts"], json!(["g4"]));
    let name = |s: &Session| s.state().doc.name(GhostKey::Number(4)).map(str::to_owned);
    assert_eq!(name(&s).as_deref(), Some("g1, copy 2"));
}

/// Two that start at different moments have two differences, and it is said which is meant.
#[test]
fn a_gap_says_what_it_is_counted_in() {
    let mut s = with(0);
    let ask = |s: &mut Session, by: &str| {
        let ask = json!({ "ghost": "silver", "against": "gold", "by": by });
        let r = call(s, "ghosts.get_gaps", ask);
        assert_eq!(r["by"], by);
        let gaps = r["gaps"].as_array().expect("a list").clone();
        gaps.iter()
            .map(|g| g["gap_raw"].as_i64().expect("a number"))
            .collect::<Vec<_>>()
    };
    let race = ask(&mut s, "race");
    assert_eq!(ask(&mut s, "timeline"), race, "they start together");
    let tick = i64::from(tmds_core::ghosts::TICK);
    for (silver, gold) in [(10, 0), (0, 10), (-7, 20)] {
        call(
            &mut s,
            "ghosts.set",
            json!({ "ghosts": "silver", "offset_steps": silver }),
        );
        call(
            &mut s,
            "ghosts.set",
            json!({ "ghosts": "gold", "offset_steps": gold }),
        );
        assert_eq!(ask(&mut s, "race"), race);
        let want: Vec<i64> = race.iter().map(|g| g + (silver - gold) * tick).collect();
        assert_eq!(ask(&mut s, "timeline"), want, "{silver} {gold}");
    }
}

/// Out and in again changes nothing, whatever the ghosts look like and are called.
#[test]
fn a_table_that_comes_back_changes_nothing() {
    let mut s = with(4);
    let names = ["=1+1", "Anna; \"B\", c", "'quoted'", "-5"];
    for (i, name) in names.iter().enumerate() {
        let set = json!({ "ghosts": format!("g{}", i + 1), "name": name });
        call(&mut s, "ghosts.set", set);
    }
    let set = json!({ "ghosts": ["g1", "gold"], "skin": 3, "colour": "#ff8800", "opacity": 0.35, "tags": ["=x", "b"],
        "offset_steps": -30, "locked": true, "name_tag": false });
    call(&mut s, "ghosts.set", set);
    call(
        &mut s,
        "lines.set",
        json!({ "ghosts": "g2", "colour": "#112233", "shown": true }),
    );
    call(
        &mut s,
        "lines.set",
        json!({ "ghosts": "g3", "colour": { "by": "speed" } }),
    );
    let text = call(&mut s, "ghosts.export_csv", json!({ "to": "return" }))["text"].clone();
    let text = text.as_str().expect("a text").to_owned();
    assert!(text.starts_with("\u{feff}ghost,name,kind,time,"));
    assert!(
        text.contains("\"'=1+1\"") && text.contains(",-30,"),
        "{text}"
    );
    let is = call(&mut s, "ghosts.preview_csv", table(&text));
    assert_eq!(
        (&is["rows"], &is["changing"], &is["wrong"]),
        (&json!(7), &json!(0), &json!(0)),
        "{is}"
    );
    let before = (s.state().doc.clone(), s.history().len());
    call(&mut s, "ghosts.import_csv", table(&text));
    assert_eq!((s.state().doc.clone(), s.history().len()), before);
    // The same through another spreadsheet, and with things put back.
    let other = text
        .replace(',', ";")
        .replace("\u{feff}", "")
        .replace("Anna; \"\"B\"\"; c", "Anna");
    let is = call(&mut s, "ghosts.preview_csv", table(&other));
    assert_eq!(
        (&is["changing"], &is["list"][0]["changes"]),
        (&json!(1), &json!(["name"])),
        "{is}"
    );
}

#[test]
fn a_table_is_taken_whole_or_not_at_all() {
    let mut s = with(3);
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": "g3", "locked": true }),
    );
    let good = "ghost,name,skin,start_steps,line_colour\ng1,Anna,5,-10,#00FF00\ng2,,default,,\ngold,gold,2,60,own\n";
    let is = call(&mut s, "ghosts.preview_csv", table(good));
    assert_eq!(
        (&is["rows"], &is["changing"], &is["wrong"]),
        (&json!(3), &json!(2), &json!(0)),
        "{is}"
    );
    let steps = s.history().len();
    call(&mut s, "ghosts.import_csv", table(good));
    assert_eq!(s.history().len(), steps + 1);
    assert_eq!(s.state().doc.name(GhostKey::Number(1)), Some("Anna"));
    call(&mut s, "edit.undo", json!({}));
    // Each bad row says where and what, and never what was typed.
    let bad = "ghost,name,skin,start_steps,opacity,shown,colour,tags,line_colour\n\
        g1,Anna,5,,,,,,\n\
        g9,SECRET,,,,,,,\n\
        g2,,SECRET,,,,,,\n\
        gold,SECRET,,,,,,,\n\
        silver,,,1.5,,,,,\n\
        bronze,,,,3,,,,\n\
        g1,,,,,,,,\n\
        g3,,4,,,,,,\n";
    let is = call(&mut s, "ghosts.preview_csv", table(bad));
    assert_eq!(
        (&is["changing"], &is["wrong"]),
        (&json!(1), &json!(7)),
        "{is}"
    );
    let list = is["list"].as_array().expect("a list");
    let wrong: Vec<(u64, &str)> = list[1..]
        .iter()
        .map(|r| {
            (
                r["line"].as_u64().expect("a line"),
                r["column"].as_str().expect("a column"),
            )
        })
        .collect();
    assert_eq!(
        wrong,
        [
            (3, "ghost"),
            (4, "skin"),
            (5, "name"),
            (6, "start_steps"),
            (7, "opacity"),
            (8, "ghost"),
            (9, "skin")
        ]
    );
    assert!(!is.to_string().contains("SECRET"));
    let e = refused(&mut s, "ghosts.import_csv", table(bad));
    assert!(e.message.starts_with("Nothing was changed. Line 3"), "{e}");
    for (text, kind) in [
        ("", Kind::RefusedFile),
        ("name,skin\nAnna,1\n", Kind::RefusedFile),
        ("ghost,paint\ng1,1\n", Kind::RefusedFile),
        ("ghost,skin,skin\ng1,1,2\n", Kind::RefusedFile),
        ("PK\u{3}\u{4}\0\0", Kind::RefusedFile),
    ] {
        assert_eq!(
            refused(&mut s, "ghosts.preview_csv", table(text)).kind,
            kind,
            "{text:?}"
        );
    }
    let latin1 = json!({ "from": { "bytes": crate::own::to_base64(b"ghost,name\ng1,\xe4\n") } });
    assert!(
        refused(&mut s, "ghosts.preview_csv", latin1)
            .message
            .contains("UTF-8")
    );
    // A limit of the whole project holds here as well: nothing half done.
    let long = format!("ghost,name\n{}", "g1,x\n".repeat(2001));
    assert_eq!(
        refused(&mut s, "ghosts.import_csv", table(&long)).kind,
        Kind::TooLarge
    );
}

/// What the host keeps of a look is the same look again, and whatever else is in it does no harm.
#[test]
fn a_look_can_be_kept_by_the_host() {
    let mut s = with(2);
    assert_eq!(s.state().look_of(1), GhostLook::default());
    let set = json!({ "ghosts": "g1", "skin": 3, "colour": "#ff8800", "opacity": 0.35, "tags": ["a", "b"],
        "offset_steps": -30, "locked": true, "name_tag": false });
    call(
        &mut s,
        "lines.set",
        json!({ "ghosts": "g1", "shown": true, "colour": "#112233" }),
    );
    call(&mut s, "ghosts.set", set);
    let look = s.state().look_of(1);
    let written = serde_json::to_value(&look).expect("JSON");
    let steps = s.history().len();
    s.bring_look(2, &serde_json::from_value(written).expect("reads"));
    assert_eq!((s.state().look_of(2), s.history().len()), (look, steps));
    // From a file that somebody has edited.
    let mut s = with(1);
    let bad = json!({ "skin": 200, "opacity": 1, "offset_steps": i32::MAX, "tags": ["two words"], "colour": "#010101" });
    s.bring_look(1, &serde_json::from_value(bad).expect("reads"));
    let want = GhostLook {
        colour: Some(Rgb([1, 1, 1])),
        ..GhostLook::default()
    };
    assert_eq!(s.state().look_of(1), want);
    assert_eq!(
        serde_json::to_value(GhostLook::default()).ok(),
        Some(json!({}))
    );
}

/// Everything about five hundred at once, as a slider sends it in every frame.
#[test]
#[ignore = "prints times, checks nothing"]
fn what_five_hundred_cost() {
    let mut s = with(500);
    for (name, params) in [
        (
            "ghosts.set",
            json!({ "ghosts": "own", "add_tags": ["a", "b"], "colour": "#112233", "opacity": 0.5 }),
        ),
        ("ghosts.select", json!({ "ghosts": "own" })),
        (
            "ghosts.select",
            json!({ "ghosts": { "name": "g1", "finished": true } }),
        ),
        (
            "ghosts.set",
            json!({ "ghosts": "own", "offset_each_steps": 8 }),
        ),
        ("ghosts.move", json!({ "ghosts": "own", "before": "gold" })),
        ("ghosts.set", json!({ "ghosts": "g7", "opacity": 0.7 })),
        ("ghosts.list", json!({})),
        ("ghosts.export_csv", json!({ "to": "return" })),
        ("edit.undo", json!({})),
    ] {
        let start = std::time::Instant::now();
        call(&mut s, name, params);
        println!("{name}: {:?}", start.elapsed());
    }
    let text = s.state().csv().expect("a table").replace(",50,", ",60,");
    let start = std::time::Instant::now();
    let is = s.state().preview_csv(text.as_bytes()).expect("a table");
    println!("a preview of {}: {:?}", is.changing, start.elapsed());
}
