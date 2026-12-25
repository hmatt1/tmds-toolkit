//! A person and programs in one project: whose choices are whose, what is held for the person, and who waits for whom.

use serde_json::{Value as Json, json};

use crate::choices::{Changes, Choices};
use crate::made_up::{self, SEEN};
use crate::tests::import;
use crate::*;

const ME: Caller = Caller::Person;
const SCRIPT: Caller = Caller::Connection(1);
const OTHER: Caller = Caller::Connection(2);

/// With the made-up race, and `g1`, `g2` that the person has brought.
fn shared() -> Session {
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    for name in ["Anna", "Berta"] {
        call(&mut s, ME, "ghosts.import", import(name));
        made_up::finish_jobs(&mut s);
    }
    s
}

fn call(s: &mut Session, who: Caller, name: &str, params: Json) -> Json {
    s.call(who, name, params)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn refused(s: &mut Session, name: &str, params: Json) -> Error {
    let before = (s.state().doc.clone(), s.revision());
    let e = s.call(SCRIPT, name, params).expect_err(name);
    assert!(s.state().doc == before.0 && s.revision() == before.1);
    e
}

fn chosen(of: &[(&str, Json)]) -> Choices {
    of.iter()
        .map(|(n, v)| ((*n).to_owned(), v.clone()))
        .collect()
}

/// Everything a program can choose that a host remembers for the person: the host is told of none of it, and all can be put back.
#[test]
fn what_a_program_chooses_is_not_the_persons_choice() {
    let mut s = shared();
    call(&mut s, ME, "playback.set", json!({ "speed": 0.5 }));
    call(&mut s, ME, "sound.set", json!({ "volume": 0.3 }));
    let mine = chosen(&[("speed", json!(0.5)), ("sound.volume", json!(0.3))]);
    assert_eq!(s.persons_choices(), mine);
    for (name, params, choice) in [
        (
            "playback.set",
            json!({ "speed": 2, "smooth": true, "countdown": true }),
            "speed",
        ),
        ("sound.set", json!({ "on": true, "volume": 1 }), "sound.on"),
        (
            "effects.set",
            json!({ "horn": { "on": false } }),
            "effects.horn.on",
        ),
        (
            "lines.set",
            json!({ "shown": true, "part": "trail", "width": 3 }),
            "lines.shown",
        ),
        ("camera.choose", json!({ "camera": "far" }), "camera.which"),
        (
            "camera.set",
            json!({ "of": "behind", "yaw_deg": 90 }),
            "camera.yaw_deg",
        ),
        (
            "ghosts.set",
            json!({ "ghosts": "silver", "shown": true }),
            "medals.silver",
        ),
        ("physics.open", json!({}), "physics.open"),
    ] {
        call(&mut s, SCRIPT, name, params);
        assert!(s.choices().contains_key(choice), "{name}: it has effect");
        assert_eq!(s.persons_choices(), mine, "{name}");
    }
    // Another one, and undo: the same.
    call(&mut s, OTHER, "playback.set", json!({ "speed": 4 }));
    call(&mut s, SCRIPT, "edit.undo", json!({}));
    assert_eq!(s.persons_choices(), mine);
    assert!(!s.doings().is_empty());
    s.put_back();
    assert_eq!((s.choices(), s.persons_choices()), (mine.clone(), mine));
    assert!(s.doings().is_empty());
}

/// Whoever changes the same thing again has chosen it. And so has whoever says that it may stay so.
#[test]
fn a_choice_is_the_persons_again_when_they_change_it() {
    let mut s = shared();
    call(
        &mut s,
        SCRIPT,
        "playback.set",
        json!({ "speed": 2, "smooth": true }),
    );
    assert_eq!(s.persons_choices(), Choices::new());
    s.run(
        ME,
        PlaybackSet {
            speed: Some(0.25),
            ..PlaybackSet::of()
        }
        .into(),
    )
    .expect("sets");
    assert_eq!(s.persons_choices(), chosen(&[("speed", json!(0.25))]));
    // What comes from another window, or out of the storage, too.
    let new = Changes::from([("smooth".to_owned(), Some(json!(true)))]);
    s.set_choices(&new);
    assert!(s.doings().is_empty());
    assert_eq!(s.persons_choices(), s.choices());
    call(&mut s, SCRIPT, "sound.set", json!({ "volume": 0.1 }));
    s.leave_it_so();
    assert_eq!(s.persons_choices()["sound.volume"], json!(0.1));
    // One that puts it back itself has changed nothing.
    call(&mut s, SCRIPT, "playback.set", json!({ "speed": 4 }));
    call(&mut s, SCRIPT, "playback.set", json!({ "speed": 0.25 }));
    assert!(s.doings().is_empty());
}

/// The music is a choice like any other. Whoever has only the signals left still hears it if only a program has switched it off, also the next time; and whoever
/// chooses "Signals only" then does not.
#[test]
fn a_programs_music_is_not_the_persons() {
    let music = "effects.music.on";
    let off = json!({ "on": false });
    let mut s = shared();
    call(&mut s, SCRIPT, "effects.set", json!({ "music": off }));
    assert_eq!(s.choices(), chosen(&[(music, json!(false))]));
    assert_eq!(s.persons_choices(), Choices::new());
    call(
        &mut s,
        ME,
        "effects.set",
        json!({ "engine": off, "nearest_engine": off, "skid": off, "crash": off, "horn": off, "boost_sound": off }),
    );
    let mine = s.persons_choices();
    assert_eq!(mine[music], json!(true));
    assert!(!choices::without_music(&mut mine.clone()));
    s.put_back();
    assert_eq!((s.choices(), s.persons_choices()), (mine.clone(), mine));

    let mut s = shared();
    let look = json!({ "music": off, "horn": off, "start_lamps": off });
    call(&mut s, SCRIPT, "effects.set", look);
    let quiet = EffectsSet {
        preset: Some(Preset::Quiet),
        ..EffectsSet::of()
    };
    s.run(ME, quiet.into()).expect("sets");
    let mine = s.persons_choices();
    assert_eq!(
        (&mine[music], &mine["effects.horn.on"]),
        (&json!(false), &json!(false))
    );
    assert!(!mine.contains_key("effects.start_lamps.on"));
    s.put_back();
    assert_eq!((s.choices(), s.persons_choices()), (mine.clone(), mine));
}

/// What a program takes off the track is held with all it had, whatever way it was taken, and counts as unsaved.
#[test]
fn what_a_program_takes_away_can_be_put_back() {
    for way in ["ghosts.remove", "again"] {
        let mut s = shared();
        call(
            &mut s,
            ME,
            "ghosts.set",
            json!({ "ghosts": "g1", "opacity": 0.4, "tags": ["wet"], "offset_steps": 7 }),
        );
        let before = s.state().doc.clone();
        let look = s.state().look_of(1);
        call(&mut s, SCRIPT, "ghosts.remove", json!({ "ghosts": "g1" }));
        if way == "again" {
            call(&mut s, SCRIPT, "edit.undo", json!({}));
            assert!(s.doings().is_empty(), "it is there again");
            call(&mut s, SCRIPT, "edit.redo", json!({}));
        }
        assert!(!s.state().doc.has(1) && s.moved_by_a_program(1), "{way}");
        assert_eq!(s.doings().taken, ["Anna"]);
        assert!(s.has_unsaved() && s.unsaved().contains(&"Anna".to_owned()));
        s.put_back();
        assert_eq!(
            (s.state().look_of(1), s.state().doc.numbers()),
            (look, before.numbers())
        );
        assert!(!s.moved_by_a_program(1) && !s.unsaved().contains(&"Anna".to_owned()));
    }
    // Its own things are its own matter.
    let mut s = shared();
    call(&mut s, SCRIPT, "ghosts.import", import("Clara"));
    made_up::finish_jobs(&mut s);
    call(&mut s, SCRIPT, "ghosts.remove", json!({ "ghosts": "last" }));
    assert!(s.doings().is_empty());
    // One that is stored is safe. A closed game has the others when it is open again.
    call(
        &mut s,
        SCRIPT,
        "ghosts.remove",
        json!({ "ghosts": ["g1", "g2"] }),
    );
    s.set_stored(1, Stored::Kept, true);
    assert_eq!(s.unsaved(), ["Berta"]);
    s.close_game();
    s.bring_drives_back();
    assert!(!s.state().doc.has(1) && s.state().doc.has(2));
}

/// A host that stores ghosts asks whose doing it was, thing by thing.
#[test]
fn a_look_is_the_persons_field_by_field() {
    let mut s = shared();
    call(
        &mut s,
        ME,
        "ghosts.set",
        json!({ "ghosts": "g1", "skin": 3 }),
    );
    let kept = s.persons_look_of(1);
    let all = json!({ "ghosts": "g1", "colour": "#102030", "opacity": 0.5, "name_tag": false, "offset_steps": 9, "tags": ["x"], "locked": true, "skin": 5 });
    call(&mut s, SCRIPT, "ghosts.set", all);
    call(
        &mut s,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "g1", "locked": false }),
    );
    call(
        &mut s,
        SCRIPT,
        "lines.set",
        json!({ "ghosts": "g1", "shown": true, "colour": "#ffffff" }),
    );
    assert_ne!(s.state().look_of(1), kept);
    assert_eq!(s.persons_look_of(1), kept, "none of it");
    // The person changes one of them: that one, and no other.
    call(
        &mut s,
        ME,
        "ghosts.set",
        json!({ "ghosts": "g1", "opacity": 0.7 }),
    );
    let now = s.persons_look_of(1);
    assert_eq!(
        now,
        GhostLook {
            opacity: Some(70),
            ..kept
        }
    );
    // Names the same way.
    call(
        &mut s,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "g1", "name": "X" }),
    );
    assert_eq!(s.persons_name_of(1).as_deref(), Some("Anna"));
    call(
        &mut s,
        ME,
        "ghosts.set",
        json!({ "ghosts": "g1", "name": "Mine" }),
    );
    assert_eq!(s.persons_name_of(1).as_deref(), Some("Mine"));
}

fn at_the_wheel(s: &mut Session, who: Caller) {
    call(s, who, "drive.start", json!({}));
    for _ in 0..10 {
        s.advance(1.0 / 60.0, SEEN);
        s.start_jobs();
    }
    assert_eq!(s.state().drive.who(), Some(who));
}

/// Of every command there is: while the person drives, none that is not a question changes what they see, hear or race against.
#[test]
fn nobody_gets_in_the_way_of_the_person_who_drives() {
    let mut s = shared();
    at_the_wheel(&mut s, ME);
    let against = s.state().drive.wheel().expect("drives").against;
    assert_eq!(
        against,
        Some(GhostKey::Medal(tmds_core::ghosts::Medal::Gold))
    );
    for spec in specs().filter(|s| s.kind == CommandKind::View && !s.of_the_host) {
        let e = refused(&mut s, spec.name, json!({}));
        assert_eq!(
            (e.kind, e.why()),
            (Kind::Busy, Some("driving")),
            "{}",
            spec.name
        );
    }
    for (name, params) in [
        ("drive.start", json!({})),
        ("drive.stop", json!({})),
        ("drive.hold", json!({ "left": true })),
        ("ghosts.set", json!({ "ghosts": "gold", "shown": false })),
        ("ghosts.set", json!({ "ghosts": "all", "skin": 4 })),
        ("ghosts.set", json!({ "ghosts": "gold", "opacity": 0.1 })),
        ("lines.set", json!({ "shown": true })),
        ("lines.set", json!({ "ghosts": "gold", "shown": true })),
        ("effects.set", json!({ "race_display": { "on": false } })),
        ("timeline.close", json!({})),
    ] {
        assert_eq!(refused(&mut s, name, params).kind, Kind::Busy, "{name}");
    }
    // Everything else goes on, and what they had done before cannot be used for it.
    call(
        &mut s,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "g1", "skin": 4 }),
    );
    call(&mut s, SCRIPT, "ghosts.list", json!({}));
    call(&mut s, ME, "drive.stop", json!({}));
    call(
        &mut s,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "gold", "opacity": 0.1 }),
    );
    at_the_wheel(&mut s, ME);
    assert_eq!(refused(&mut s, "edit.undo", json!({})).kind, Kind::Busy);
    call(&mut s, ME, "drive.stop", json!({}));
    call(&mut s, SCRIPT, "edit.undo", json!({}));
    at_the_wheel(&mut s, ME);
    assert_eq!(refused(&mut s, "edit.redo", json!({})).kind, Kind::Busy);
    // The person can do all of that.
    call(
        &mut s,
        ME,
        "ghosts.set",
        json!({ "ghosts": "gold", "shown": false }),
    );
}

/// The person can always take the wheel from a program, and when that is gone, nobody is at it.
#[test]
fn a_program_at_the_wheel_can_be_stopped() {
    let mut s = shared();
    at_the_wheel(&mut s, SCRIPT);
    assert_eq!(refused_by(&mut s, OTHER, "drive.start"), Kind::Busy);
    at_the_wheel(&mut s, ME);
    call(&mut s, ME, "drive.stop", json!({}));
    at_the_wheel(&mut s, SCRIPT);
    s.caller_left(OTHER);
    assert!(s.state().drive.is_on());
    s.caller_left(SCRIPT);
    assert!(!s.state().drive.is_on());
}

fn refused_by(s: &mut Session, who: Caller, name: &str) -> Kind {
    s.call(who, name, json!({})).expect_err(name).kind
}

/// What is about the person's own drives, and their hand on the clock.
#[test]
fn some_things_are_the_persons_alone() {
    let mut s = shared();
    made_up::hold_drives(&mut s);
    for name in ["drive.keep_last", "drive.bring_back"] {
        assert_eq!(
            refused(&mut s, name, json!({})).kind,
            Kind::NotAllowed,
            "{name}"
        );
        call(&mut s, ME, name, json!({}));
    }
    let keys = json!({ "does": "left", "keys": ["A"] });
    assert_eq!(
        refused(&mut s, "drive.set_keys", keys).kind,
        Kind::NotAllowed
    );
    s.advance(0.01, Report { held: true, ..SEEN });
    let e = refused(&mut s, "playback.seek", json!({ "at": { "step": 5 } }));
    assert_eq!((e.kind, e.why()), (Kind::Busy, Some("held")));
    s.advance(0.01, SEEN);
    call(
        &mut s,
        SCRIPT,
        "playback.seek",
        json!({ "at": { "step": 5 } }),
    );
}

/// The host is told of what a program has made, and whose it is: it can offer it to the person.
#[test]
fn what_a_program_makes_is_told_as_a_programs() {
    let mut s = shared();
    s.take_kept();
    call(&mut s, SCRIPT, "ghosts.import", import("Clara"));
    made_up::finish_jobs(&mut s);
    at_the_wheel(&mut s, SCRIPT);
    call(&mut s, SCRIPT, "drive.hold", json!({ "accelerate": true }));
    call(&mut s, SCRIPT, "drive.step", json!({ "steps": 300 }));
    call(&mut s, SCRIPT, "drive.stop", json!({ "keep": true }));
    let told: Vec<GhostKey> = s.take_kept().into_iter().map(|(k, _)| k).collect();
    assert_eq!(told, [3, 4].map(GhostKey::Number));
    assert!(s.moved_by_a_program(3) && s.moved_by_a_program(4) && !s.moved_by_a_program(1));
}

/// The person's own steps are in reach again, whatever a program has done to the same ghost since, and also if it has removed it.
#[test]
fn after_put_back_the_person_can_undo_their_own() {
    let mut s = shared();
    let set = |s: &mut Session, who, what: Json| call(s, who, "ghosts.set", what);
    set(&mut s, ME, json!({ "ghosts": "g1", "opacity": 0.4 }));
    set(
        &mut s,
        SCRIPT,
        json!({ "ghosts": "g1", "opacity": 0.9, "name": "X", "locked": true }),
    );
    let e = s
        .call(ME, "edit.undo", json!({}))
        .expect_err("a program's is on it");
    assert_eq!(e.kind, Kind::Conflict);
    assert!(e.data.iter().any(|(k, v)| *k == "by" && *v == json!("c1")));
    set(&mut s, SCRIPT, json!({ "ghosts": "g1", "locked": false }));
    call(&mut s, SCRIPT, "ghosts.remove", json!({ "ghosts": "g1" }));
    assert_eq!(s.doings().taken, ["Anna"]);
    s.put_back();
    assert_eq!(
        (
            s.state().doc.name(GhostKey::Number(1)),
            s.state().look_of(1).opacity
        ),
        (Some("Anna"), Some(40))
    );
    assert!(s.doings().is_empty());
    for what in ["the opacity", "Berta", "Anna"] {
        assert!(
            call(&mut s, ME, "edit.undo", json!({}))["undone"].is_string(),
            "{what}"
        );
    }
    assert!(s.state().doc.numbers().is_empty());
    // The program is told that there is nothing of its own any more, and why.
    let none = call(&mut s, SCRIPT, "edit.undo", json!({}));
    assert!(
        none["undone"].is_null() && none["why"].is_string(),
        "{none}"
    );
}

/// A lock of the person's that a program has opened is closed again, and one that it has set is open.
#[test]
fn put_back_is_about_locks_too() {
    let mut s = shared();
    let lock = |s: &mut Session, who, ghost: &str, on: bool| {
        call(
            s,
            who,
            "ghosts.set",
            json!({ "ghosts": ghost, "locked": on }),
        )
    };
    lock(&mut s, ME, "g1", true);
    lock(&mut s, SCRIPT, "g1", false);
    lock(&mut s, SCRIPT, "g2", true);
    call(
        &mut s,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "g1", "name": "X", "opacity": 0.1 }),
    );
    s.put_back();
    let locked = |s: &Session, n| s.state().look_of(n).locked;
    assert_eq!((locked(&s, 1), locked(&s, 2)), (true, false));
    assert_eq!(s.state().doc.name(GhostKey::Number(1)), Some("Anna"));
}

/// "Leave it so" is about the settings. What would be gone for good by it is named, and is there until the person says so.
#[test]
fn leaving_it_so_deletes_nothing_by_itself() {
    let mut s = shared();
    call(&mut s, SCRIPT, "playback.set", json!({ "speed": 2 }));
    call(&mut s, SCRIPT, "ghosts.remove", json!({ "ghosts": "g1" }));
    assert!(!s.leave_it_so());
    assert_eq!(s.left_to_ask().gone, ["Anna"]);
    assert_eq!(s.persons_choices()["speed"], json!(2.0), "that is settled");
    assert!(s.unsaved().contains(&"Anna".to_owned()));
    assert_eq!(
        (s.doings().taken, s.doings().settings.len()),
        (vec!["Anna".to_owned()], 0)
    );
    s.put_back();
    assert!(s.state().doc.has(1));
    assert_eq!(s.choices()["speed"], json!(2.0));
    // One that is stored: nothing to ask.
    call(&mut s, SCRIPT, "ghosts.remove", json!({ "ghosts": "g1" }));
    s.set_stored(1, Stored::Kept, true);
    assert!(s.leave_it_so());
    assert!(s.doings().is_empty() && !s.state().doc.has(1));
    // And if they say so, it is gone; their own steps before it are not in the way.
    call(&mut s, SCRIPT, "ghosts.remove", json!({ "ghosts": "g2" }));
    assert!(!s.leave_it_so());
    assert_eq!(s.left_to_ask().gone, ["Berta"]);
    s.leave_all_of_it_so();
    assert!(s.doings().is_empty() && s.unsaved().is_empty());
    assert_eq!(
        s.call(ME, "edit.undo", json!({}))
            .expect("nothing in the way")["undone"],
        Json::Null
    );
}

/// What a program has made waits for the person, however long: also when the game was closed and opened, and whoever made it has gone.
#[test]
fn what_a_program_has_made_waits_for_the_person() {
    let mut s = shared();
    at_the_wheel(&mut s, SCRIPT);
    call(&mut s, SCRIPT, "drive.step", json!({ "steps": 300 }));
    call(&mut s, SCRIPT, "drive.stop", json!({ "keep": true }));
    assert!(s.waits_for_the_person(3) && !s.waits_for_the_person(1));
    s.caller_left(SCRIPT);
    s.close_game();
    s.open_race(Some(made_up::race()));
    s.bring_drives_back();
    assert!(
        s.state().doc.has(3) && !s.moved_by_a_program(3),
        "nobody's step"
    );
    assert!(s.waits_for_the_person(3));
    // Working on it is no keeping.
    call(
        &mut s,
        ME,
        "ghosts.set",
        json!({ "ghosts": "g3", "name": "Good" }),
    );
    assert!(s.waits_for_the_person(3));
    s.take_on(3);
    assert!(!s.waits_for_the_person(3));
}

/// What a closed game sets aside still knows what is the person's in it.
#[test]
fn put_back_works_after_a_closed_game() {
    let mut s = shared();
    at_the_wheel(&mut s, ME);
    call(&mut s, ME, "drive.step", json!({ "steps": 300 }));
    call(
        &mut s,
        ME,
        "drive.stop",
        json!({ "keep": true, "name": "Mine" }),
    );
    call(
        &mut s,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "g3", "name": "X", "skin": 5 }),
    );
    s.close_game();
    s.open_race(Some(made_up::race()));
    s.bring_drives_back();
    assert_eq!(s.persons_name_of(3).as_deref(), Some("Mine"));
    assert_eq!(s.doings().edited, 1);
    s.put_back();
    assert_eq!(s.state().doc.name(GhostKey::Number(3)), Some("Mine"));
}

/// A ghost that somebody has brought only for as long as they are here goes with them, unless there is any use for it.
#[test]
fn a_visiting_ghost_goes_with_whoever_brought_it() {
    let bring = |s: &mut Session| {
        let mut params = import("Visit");
        params["while_you_are_here"] = json!(true);
        call(s, SCRIPT, "ghosts.import", params);
        made_up::finish_jobs(s);
        assert!(s.state().doc.has(3));
    };
    for (case, stays) in [
        ("nothing", false),
        ("another leaves", true),
        ("its own changes", false),
        ("the person's", true),
        ("kept", true),
        // The same recording is in the host's storage, as another ghost.
        ("stored", false),
    ] {
        let mut s = shared();
        bring(&mut s);
        let mut leaves = SCRIPT;
        match case {
            "another leaves" => leaves = OTHER,
            "its own changes" => drop(call(
                &mut s,
                SCRIPT,
                "ghosts.set",
                json!({ "ghosts": "g3", "skin": 5 }),
            )),
            "the person's" => drop(call(
                &mut s,
                ME,
                "ghosts.set",
                json!({ "ghosts": "g3", "skin": 5 }),
            )),
            "kept" => s.take_on(3),
            "stored" => s.set_stored(3, Stored::Kept, true),
            _ => {}
        }
        s.caller_left(leaves);
        assert_eq!(s.state().doc.has(3), stays, "{case}");
        assert!(s.state().doc.has(1) && s.state().doc.has(2));
        // It is in nobody's way.
        call(&mut s, ME, "edit.undo", json!({}));
    }
    // Without the word, everything stays.
    let mut s = shared();
    call(&mut s, SCRIPT, "ghosts.import", import("Clara"));
    made_up::finish_jobs(&mut s);
    s.caller_left(SCRIPT);
    assert!(s.state().doc.has(3));
}

/// An import that has begun and is not done is called off when its caller is stopped.
#[test]
fn an_import_ends_with_its_caller() {
    let mut s = shared();
    call(&mut s, SCRIPT, "ghosts.import", import("Clara"));
    call(&mut s, ME, "ghosts.import", import("Dora"));
    assert!(s.works_for(SCRIPT) && s.works_for(ME) && !s.works_for(OTHER));
    s.caller_left(SCRIPT);
    assert!(!s.works_for(SCRIPT));
    made_up::finish_jobs(&mut s);
    let names = s.state().doc.numbers();
    let names: Vec<_> = names
        .keys()
        .map(|n| s.state().doc.name(GhostKey::Number(*n)))
        .collect();
    assert_eq!(names, [Some("Anna"), Some("Berta"), Some("Dora")]);
}

/// What takes long is not asked for while the person drives. Everybody else, and everything short, goes on.
#[test]
fn nothing_heavy_runs_beside_the_person_who_drives() {
    let mut s = shared();
    let heavy = [
        ("runs.try", json!({})),
        ("ghosts.get_path", json!({})),
        ("ghosts.export_csv", json!({})),
        ("runs.set_presses", json!({})),
        ("physics.explain", json!({})),
    ];
    at_the_wheel(&mut s, ME);
    for (name, params) in &heavy {
        let e = refused(&mut s, name, params.clone());
        assert_eq!((e.kind, e.why()), (Kind::Busy, Some("driving")), "{name}");
        let mine = s.call(ME, name, params.clone());
        assert!(
            mine.is_ok() || mine.is_err_and(|e| e.kind != Kind::Busy),
            "{name}"
        );
    }
    for name in ["ghosts.list", "drive.get", "playback.get"] {
        call(&mut s, SCRIPT, name, json!({}));
    }
    call(&mut s, ME, "drive.stop", json!({}));
    for (name, params) in heavy {
        let r = s.call(SCRIPT, name, params);
        assert!(
            r.is_ok() || r.is_err_and(|e| e.kind != Kind::Busy),
            "{name}"
        );
    }
}

/// Whoever lets it play hears whether it does.
#[test]
fn playing_says_whether_anybody_sees_it() {
    let mut s = shared();
    s.advance(0.01, SEEN);
    let plays = call(&mut s, SCRIPT, "playback.play", json!({}));
    assert_eq!(
        (&plays["waiting"], &plays["shown"]),
        (&Json::Null, &json!(true))
    );
    call(&mut s, SCRIPT, "playback.pause", json!({}));
    s.advance(
        0.01,
        Report {
            picture: None,
            ..SEEN
        },
    );
    for (when, waiting) in [("run", Json::Null), ("wait", json!("hidden"))] {
        let plays = call(
            &mut s,
            SCRIPT,
            "playback.play",
            json!({ "when_hidden": when }),
        );
        assert_eq!(
            (&plays["waiting"], &plays["shown"]),
            (&waiting, &json!(false))
        );
    }
}

/// How stored ghosts are called and look is the host's to change, and that is asked about. The settings are settled all the same.
#[test]
fn leaving_it_so_asks_about_stored_ghosts() {
    let mut s = shared();
    s.set_stored(1, Stored::Kept, true);
    s.set_stored(2, Stored::Kept, true);
    call(&mut s, SCRIPT, "playback.set", json!({ "speed": 2 }));
    call(
        &mut s,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "g1", "name": "X", "tags": ["wet"] }),
    );
    call(
        &mut s,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "g2", "locked": true }),
    );
    assert!(!s.leave_it_so());
    let left = s.left_to_ask();
    assert_eq!(
        (&left.renamed[..], &left.look_otherwise[..]),
        (
            &["Anna".to_owned()][..],
            &["Anna".to_owned(), "Berta".into()][..]
        )
    );
    assert_eq!((left.stored.clone(), left.gone.len()), (vec![1, 2], 0));
    assert_eq!(s.persons_choices()["speed"], json!(2.0));
    assert_eq!(
        s.persons_name_of(1).as_deref(),
        Some("Anna"),
        "until they say so"
    );
    s.leave_ghosts_so(&left.stored);
    assert!(s.left_to_ask().is_empty() && s.leave_it_so());
    assert_eq!(s.persons_name_of(1).as_deref(), Some("X"));
    assert!(s.persons_look_of(2).locked);
    // One that is only here is nobody's storage: nothing to ask.
    let mut s = shared();
    call(
        &mut s,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "g1", "name": "X" }),
    );
    assert!(s.leave_it_so() && s.doings().is_empty());
}

/// What the person has kept is theirs: no program takes it away again, by undo, by doing again, or as it has gone.
#[test]
fn a_kept_ghost_cannot_be_undone_away() {
    for way in ["undo", "undone before", "the visit ends"] {
        let mut s = shared();
        let mut params = import("Clara");
        params["while_you_are_here"] = json!(true);
        call(&mut s, SCRIPT, "ghosts.import", params);
        made_up::finish_jobs(&mut s);
        call(
            &mut s,
            SCRIPT,
            "ghosts.set",
            json!({ "ghosts": "g3", "skin": 5 }),
        );
        if way == "undone before" {
            call(&mut s, SCRIPT, "edit.undo", json!({}));
        }
        s.take_on(3);
        let kept = s.state().doc.clone();
        for name in ["edit.undo", "edit.undo", "edit.redo"] {
            let _ = s.call(SCRIPT, name, json!({}));
        }
        if way == "the visit ends" {
            s.caller_left(SCRIPT);
        }
        assert!(s.state().doc == kept, "{way}");
        // Removed as such, it is held for the person.
        if way != "the visit ends" {
            call(&mut s, SCRIPT, "ghosts.remove", json!({ "ghosts": "g3" }));
            assert_eq!(s.doings().taken, ["Clara"], "{way}");
        }
    }
}

/// Nobody's ghost disappears in the middle of their race: it goes when nobody races, follows or has selected it any more.
#[test]
fn a_visiting_ghost_stays_while_it_is_in_use() {
    for case in ["raced", "followed", "selected"] {
        let mut s = shared();
        let mut params = import("Visit");
        params["while_you_are_here"] = json!(true);
        call(&mut s, SCRIPT, "ghosts.import", params);
        made_up::finish_jobs(&mut s);
        let free = match case {
            "raced" => {
                call(&mut s, ME, "drive.start", json!({ "against": "g3" }));
                for _ in 0..10 {
                    s.advance(1.0 / 60.0, SEEN);
                    s.start_jobs();
                }
                ("drive.stop", json!({}))
            }
            "followed" => {
                call(&mut s, ME, "ghosts.follow", json!({ "ghost": "g3" }));
                ("ghosts.follow", json!({ "ghost": "gold" }))
            }
            _ => {
                call(&mut s, ME, "ghosts.select", json!({ "ghosts": "g3" }));
                ("ghosts.select", json!({ "ghosts": "g1" }))
            }
        };
        s.caller_left(SCRIPT);
        s.advance(0.01, SEEN);
        assert!(s.state().doc.has(3), "{case}");
        call(&mut s, ME, free.0, free.1);
        call(&mut s, ME, "ghosts.follow", json!({ "ghost": "gold" }));
        s.advance(0.01, SEEN);
        assert!(!s.state().doc.has(3), "{case}: nobody needs it any more");
        assert!(s.unsaved().iter().all(|n| n != "Visit"));
    }
}

/// There is no room for a ghost that was taken away: everything else is back, and that one is named and held on.
#[test]
fn put_back_does_what_it_can() {
    let mut s = shared();
    call(
        &mut s,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "g2", "name": "X" }),
    );
    call(&mut s, SCRIPT, "playback.set", json!({ "speed": 2 }));
    call(&mut s, SCRIPT, "ghosts.remove", json!({ "ghosts": "g1" }));
    // Until no more can be shown on one track.
    call(
        &mut s,
        ME,
        "ghosts.set",
        json!({ "ghosts": "gold", "shown": true }),
    );
    while s
        .call(SCRIPT, "ghosts.duplicate", json!({ "ghosts": "gold" }))
        .is_ok()
    {}
    s.take_troubles();
    s.put_back();
    assert_eq!(s.choices().get("speed"), None, "the settings are back");
    assert_eq!(s.state().doc.name(GhostKey::Number(2)), Some("Berta"));
    let told = s.take_troubles();
    assert!(
        told.len() == 1 && told[0].message.starts_with("Anna could not be put back: "),
        "{told:?}"
    );
    assert_eq!(s.doings().taken, ["Anna"]);
    call(&mut s, ME, "ghosts.remove", json!({ "ghosts": "last" }));
    s.put_back();
    assert!(s.state().doc.has(1) && s.doings().is_empty());
}

/// A program stops what it has begun itself, also while the person drives, and nothing of anybody else's.
#[test]
fn an_import_can_be_called_off() {
    let mut s = shared();
    let mut begin = |who| {
        let job = call(&mut s, who, "ghosts.import", import("Late"))["job"].clone();
        serde_json::from_value::<JobId>(job).expect("a job")
    };
    let (mine, theirs) = (begin(ME), begin(SCRIPT));
    call(&mut s, ME, "drive.start", json!({}));
    let e = s.cancel_job(SCRIPT, mine).expect_err("the person's");
    assert_eq!((e.kind, e.why()), (Kind::NotAllowed, Some("not_yours")));
    s.cancel_job(OTHER, theirs).expect_err("another one's");
    s.cancel_job(SCRIPT, theirs).expect("their own");
    let is = |s: &Session, job| s.job(job).cloned();
    assert!(matches!(is(&s, theirs), Some(JobState::Failed(e)) if e.kind == Kind::Cancelled));
    call(&mut s, ME, "drive.stop", json!({}));
    made_up::finish_jobs(&mut s);
    assert_eq!(is(&s, mine), Some(JobState::Done));
    assert_eq!(s.state().doc.numbers().len(), 3, "one of the two came");
    // Too late: it stays.
    s.cancel_job(ME, mine).expect("nothing to do");
    assert_eq!(is(&s, mine), Some(JobState::Done));
    let e = s.cancel_job(SCRIPT, JobId(999)).expect_err("none");
    assert_eq!(e.kind, Kind::NotFound);
}

/// `jobs.wait` waits until a program can go on with its ghosts: a drive that it has just kept is there, but no run can be made of it before its
/// buttons are tried; and one that comes back is read again.
#[test]
fn a_programs_ghosts_are_its_work_until_they_are_ready() {
    let mut s = shared();
    call(&mut s, SCRIPT, "drive.start", json!({}));
    made_up::finish_jobs(&mut s);
    call(&mut s, SCRIPT, "drive.step", json!({ "steps": 300 }));
    assert!(!s.works_for(SCRIPT));
    call(&mut s, SCRIPT, "drive.stop", json!({ "keep": true }));
    for (name, ask) in [
        ("runs.add", json!({ "of": "g3" })),
        ("ghosts.get_path", json!({ "ghost": "g3" })),
    ] {
        if name == "ghosts.get_path" {
            call(&mut s, SCRIPT, "ghosts.remove", json!({ "ghosts": "g3" }));
            assert!(!s.works_for(SCRIPT));
            call(&mut s, SCRIPT, "edit.undo", json!({}));
        }
        assert_eq!(refused(&mut s, name, ask.clone()).kind, Kind::NotReady);
        let is_theirs = [SCRIPT, ME, OTHER].map(|who| s.works_for(who));
        assert_eq!(is_theirs, [true, false, false], "{name}");
        made_up::finish_jobs(&mut s);
        assert!(!s.works_for(SCRIPT));
        call(&mut s, SCRIPT, name, ask);
        made_up::finish_jobs(&mut s);
    }
}

/// While the person builds a track nothing is opened, turned or driven under their hands. Questions are answered, and ghosts can be edited.
#[test]
fn nobody_gets_in_the_way_of_the_person_who_builds() {
    let mut s = shared();
    s.set_blocks(Some(std::sync::Arc::new(build::made_up::kit())));
    let new = json!({ "environment": "stadium", "open": true });
    call(&mut s, ME, "build.new", new);
    for (name, params) in [
        ("playback.play", json!({})),
        ("camera.choose", json!({ "camera": "far" })),
        ("drive.start", json!({})),
    ] {
        let e = refused(&mut s, name, params);
        assert_eq!((e.kind, e.why()), (Kind::Busy, Some("building")), "{name}");
    }
    call(&mut s, SCRIPT, "ghosts.list", json!({}));
    let set = json!({ "ghosts": "g1", "opacity": 0.5 });
    call(&mut s, SCRIPT, "ghosts.set", set);
    call(&mut s, ME, "build.close", json!({}));
    call(&mut s, SCRIPT, "camera.choose", json!({ "camera": "far" }));
}

/// The host remembers which ghosts the person has switched on or off. What a program switches is not among them.
#[test]
fn a_programs_ticks_are_not_the_persons() {
    let mut s = shared();
    let file = made_up::file(made_up::Drive::Straight, 200);
    let n = s.bring_ghost("Carla", &file).expect("a ghost");
    let tick = |s: &mut Session, who, on: bool| {
        let set = json!({ "ghosts": format!("g{n}"), "shown": on });
        call(s, who, "ghosts.set", set);
    };
    tick(&mut s, SCRIPT, false);
    assert_eq!((s.ticked(n), s.state().doc.shown(n)), (None, false));
    tick(&mut s, ME, true);
    assert_eq!(s.ticked(n), Some(true));
    tick(&mut s, SCRIPT, false);
    assert_eq!((s.ticked(n), s.state().doc.shown(n)), (Some(true), false));
}
