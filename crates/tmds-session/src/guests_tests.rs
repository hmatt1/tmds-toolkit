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
    assert!(s.state().has_guests_changes());
    s.put_back();
    assert_eq!((s.choices(), s.persons_choices()), (mine.clone(), mine));
    assert!(!s.state().has_guests_changes());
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
    assert!(!s.state().has_guests_changes());
    assert_eq!(s.persons_choices(), s.choices());
    call(&mut s, SCRIPT, "sound.set", json!({ "volume": 0.1 }));
    s.leave_it_so();
    assert_eq!(s.persons_choices()["sound.volume"], json!(0.1));
    // One that puts it back itself has changed nothing.
    call(&mut s, SCRIPT, "playback.set", json!({ "speed": 4 }));
    call(&mut s, SCRIPT, "playback.set", json!({ "speed": 0.25 }));
    assert!(!s.state().has_guests_changes());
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
            assert!(!s.state().has_guests_changes(), "it is there again");
            call(&mut s, SCRIPT, "edit.redo", json!({}));
        }
        assert!(!s.state().doc.has(1) && s.moved_by_a_program(1), "{way}");
        assert_eq!(s.state().taken_by_programs().collect::<Vec<_>>(), ["Anna"]);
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
    assert!(!s.state().has_guests_changes());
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
    let kept = s.persons_look_of(1, &GhostLook::default());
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
    assert_eq!(s.persons_look_of(1, &kept), kept, "none of it");
    // The person changes one of them: that one, and no other.
    call(
        &mut s,
        ME,
        "ghosts.set",
        json!({ "ghosts": "g1", "opacity": 0.7 }),
    );
    let now = s.persons_look_of(1, &kept);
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
    assert!(s.named_by_a_program(1));
    call(
        &mut s,
        ME,
        "ghosts.set",
        json!({ "ghosts": "g1", "name": "Mine" }),
    );
    assert!(!s.named_by_a_program(1));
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
