//! What a program does in the app that is open stays on the track: the library, its files and the stored settings are the person's
//! (`docs/studio/scripting.md` 8.1). Each of these has the person do the same thing as well, and then the library follows.

use super::*;

const SCRIPT: Caller = Caller::Connection(1);

impl App {
    fn program(&self, name: &str, params: Json) -> Json {
        let session = self.app.host.shell();
        let r = session.session().call(SCRIPT, name, params);
        r.unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// The game is closed, whatever goes with it, and opened again on the same track.
    fn close_and_open(&mut self) {
        let track = |a: &Self| a.app.host.studio().read().race.as_ref().map(|r| r.source);
        let before = track(self);
        self.app.host.drives_may_go = true;
        let ctx = self.w.ctx.clone();
        self.app.act(&pages::Act::Close(pages::Thing::Game), &ctx);
        assert!(self.app.desk.game.is_none(), "it is closed");
        assert!(track(self).is_none());
        // One that is kept can open by itself.
        self.rest();
        if self.app.desk.game.is_none() {
            self.app.show_game(Rc::new(rom()));
        }
        self.app.desk.page = Page::Views;
        self.rest();
        assert!(before.is_some() && track(self) == before);
    }
}

/// Everything that is stored: the list, the settings and the files, byte for byte.
fn everything(place: &Place) -> Vec<(String, Vec<u8>)> {
    let mut all = place.files();
    all.sort();
    all
}

/// The game with two drives of the person's, on the disk.
fn with_two(label: &str) -> (Place, App) {
    let place = Place::new(label);
    let mut a = App::with([1280, 1000], place.open());
    a.open(&rom_path());
    a.rest();
    a.drive(120);
    a.drive(140);
    a.app.desk.notices.clear();
    assert_eq!(a.names_kept(), ["Drive 1", "Drive 2"]);
    (place, a)
}

fn table(text: &str) -> Json {
    json!({ "from": { "bytes": tmds_session::to_base64(text.as_bytes()) } })
}

fn gold() -> Json {
    let bytes = medal("sta/practice/0", Medal::Gold);
    json!({ "bytes": tmds_session::to_base64(&bytes) })
}

/// Every way in which a program can make one of the person's ghosts go, come or look otherwise.
#[test]
#[ignore = "needs TMDS_ROM"]
fn nothing_a_program_does_reaches_the_library() {
    let (place, mut a) = with_two("programs-ghosts");
    let before = everything(&place);
    let step = |a: &mut App, what: &str, name: &str, params: Json| {
        a.program(name, params);
        a.rest();
        assert!(
            everything(&place) == before,
            "{what}: something was written"
        );
        assert!(a.app.desk.notices.is_empty(), "{what}");
    };
    step(
        &mut a,
        "looks",
        "ghosts.set",
        json!({ "ghosts": "own", "skin": 4, "colour": "#40c0ff", "opacity": 0.5, "name_tag": false, "offset_steps": -7, "tags": ["wet"] }),
    );
    step(
        &mut a,
        "a lock",
        "ghosts.set",
        json!({ "ghosts": "g2", "locked": true }),
    );
    step(
        &mut a,
        "open",
        "ghosts.set",
        json!({ "ghosts": "g2", "locked": false }),
    );
    step(
        &mut a,
        "a line",
        "lines.set",
        json!({ "ghosts": "g1", "shown": true, "colour": "#ffffff" }),
    );
    step(
        &mut a,
        "a name",
        "ghosts.set",
        json!({ "ghosts": "g1", "name": "X" }),
    );
    step(
        &mut a,
        "a table",
        "ghosts.import_csv",
        table("ghost,name\ng1,Y\ng2,Z\n"),
    );
    assert_eq!(a.names_there(), ["Y", "Z"]);
    step(&mut a, "undo", "edit.undo", json!({}));
    step(
        &mut a,
        "removed",
        "ghosts.remove",
        json!({ "ghosts": "own" }),
    );
    assert!(a.on_track().is_empty());
    step(&mut a, "undone", "edit.undo", json!({}));
    assert_eq!(a.on_track().len(), 2);
    step(&mut a, "done again", "edit.redo", json!({}));
    // They do not come again by themselves, and are spoken of to the person.
    a.turns(20);
    assert!(a.on_track().is_empty());
    {
        let held = a.app.host.shell().session().doings().taken;
        assert_eq!(held, ["Drive 1", "Drive 2"], "as the person calls them");
        let studio = a.app.host.studio();
        assert_eq!(
            studio.read().unsaved(),
            Vec::<String>::new(),
            "they are in the library"
        );
    }
    a.app.host.shell().session().put_back();
    a.rest();
    assert_eq!(a.on_track().len(), 2);
    assert!(everything(&place) == before, "put back");

    // The person: as ever. Of what the program has set, only what they have set themselves.
    a.call("ghosts.set", json!({ "ghosts": "g1", "skin": 2 }));
    a.call("ghosts.set", json!({ "ghosts": "g1", "name": "Mine" }));
    a.rest();
    assert_eq!(a.names_kept(), ["Mine", "Drive 2"]);
    assert_eq!(a.items()[0].look, Some(json!({ "skin": 2 })));
    assert_eq!(a.items()[1].look, None);
    a.call("ghosts.remove", json!({ "ghosts": "g2" }));
    a.rest();
    assert_eq!(a.names_kept(), ["Mine"]);
}

/// What is not stored either: looks that are held when the game is closed.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_programs_looks_are_not_held_for_the_library() {
    let (place, mut a) = with_two("programs-close");
    let before = everything(&place);
    a.program("ghosts.set", json!({ "ghosts": "own", "skin": 4 }));
    a.app.act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx);
    a.rest();
    assert!(everything(&place) == before);
}

/// What it makes or brings is on the track and only open, with the box ticked too. The person can keep it, as they see it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_a_program_makes_is_kept_by_the_person() {
    let (place, mut a) = with_two("programs-makes");
    let before = everything(&place);
    a.program(
        "ghosts.import",
        json!({ "from": gold(), "name": "Brought" }),
    );
    a.rest();
    a.program("drive.start", json!({}));
    a.turn_until("the wheel", |a| {
        a.app.host.studio().read().drive.wheel().is_some()
    });
    a.program("drive.step", json!({ "steps": 300 }));
    a.program("drive.stop", json!({ "keep": true }));
    a.rest();
    a.program(
        "ghosts.set",
        json!({ "ghosts": "g3", "skin": 6, "name": "Fast" }),
    );
    a.rest();
    assert_eq!(a.on_track().len(), 4);
    assert!(everything(&place) == before, "nothing is kept by itself");
    let stored = |a: &App, n| a.app.host.studio().read().stored(n);
    assert_eq!(
        [3, 4].map(|n| stored(&a, n)),
        [Some(Stored::Open { can: true }); 2]
    );
    a.app.host.studio().wish(tmds_session::Wish::Keep(3));
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1", "Drive 2", "Fast"]);
    assert_eq!(a.items()[2].look, Some(json!({ "skin": 6 })));
    // It is the person's now: a program can take it away here, and not there.
    let before = everything(&place);
    a.program("ghosts.remove", json!({ "ghosts": ["g3", "g4"] }));
    a.rest();
    assert!(everything(&place) == before);
    assert_eq!(a.app.host.shell().session().doings().taken, ["Fast"]);
}

/// A run that is kept again takes the place of what it was kept as. The library loses nothing by that, if a program does it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_program_that_keeps_a_run_again_takes_no_stored_one() {
    let (place, mut a) = with_two("programs-runs");
    let press = |from: i32| {
        json!({ "run": "g3", "from_step": 0, "to_step": 100, "buttons": ["left"],
            "presses": [{ "button": "left", "from_step": from, "to_step": from + 20 }] })
    };
    a.program("runs.add", json!({ "of": "g1" }));
    a.program("runs.set_presses", press(20));
    a.program("runs.keep", json!({ "run": "g3" }));
    a.rest();
    assert_eq!(a.items().len(), 2);
    a.app.host.studio().wish(tmds_session::Wish::Keep(3));
    a.rest();
    assert_eq!(a.items().len(), 3);
    let before = everything(&place);
    a.program("edit.undo", json!({}));
    a.rest();
    a.program("runs.set_presses", press(50));
    a.program("runs.keep", json!({ "run": "g3" }));
    a.rest();
    a.turns(20);
    assert!(everything(&place) == before);
    let there = a.on_track().len();
    assert_eq!(there, 3, "the other one does not come back beside it");
}

/// No choice of a program is there the next time, in the settings or in another window.
#[test]
fn a_programs_choices_are_not_stored() {
    let memory = Memory::default();
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    choose_some(&mut a);
    let (mine, before) = (chosen(&a), stored(&memory));
    for (name, params) in [
        (
            "playback.set",
            json!({ "speed": 2, "smooth": false, "countdown": false }),
        ),
        ("sound.set", json!({ "on": false, "volume": 1 })),
        (
            "effects.set",
            json!({ "horn": { "on": false }, "skid": { "on": false }, "start_lamps": { "on": true } }),
        ),
        (
            "lines.set",
            json!({ "shown": false, "width": 1, "part": "trail", "colour": { "by": "height" } }),
        ),
        (
            "camera.choose",
            json!({ "camera": "far", "when": "watching", "loops": false }),
        ),
        ("camera.set", json!({ "of": "behind", "yaw_deg": 90 })),
    ] {
        a.program(name, params);
        a.rest();
        assert_eq!(stored(&memory), before, "{name}");
    }
    assert!(chosen(&a) != mine);
    #[cfg(not(target_arch = "wasm32"))]
    a.app.store_the_last();
    a.rest();
    assert_eq!(stored(&memory), before, "as the window closes");
    let mut b = App::with(SMALL, Box::new(memory.clone()));
    b.rest();
    assert_eq!(chosen(&b), mine);
    // The person chooses the same thing: that is stored, and only that.
    a.call("sound.set", json!({ "volume": 0.75 }));
    a.rest();
    let sound = json!({ "on": true, "volume": 0.75 });
    assert_eq!(stored(&memory).expect("settings")["sound"], sound);
    a.app.host.shell().session().put_back();
    a.rest();
    let mut now = mine;
    now.insert("sound.volume".into(), json!(0.75));
    assert_eq!(chosen(&a), now);
    // "Usual settings" is about everything that can be seen.
    a.program("playback.set", json!({ "speed": 2 }));
    a.app.act(&pages::Act::UsualSettings, &a.w.ctx);
    a.rest();
    assert_eq!(chosen(&a), Choices::new());
    assert!(a.app.host.shell().session().doings().is_empty());
}

/// What a program has kept is not stored by itself, also when the game was closed and opened since. Nor what it has made of the person's run.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_a_program_makes_is_not_stored_after_a_closed_game() {
    let (place, mut a) = with_two("programs-reopen");
    let before = everything(&place);
    a.program("drive.start", json!({}));
    a.turn_until("the wheel", |a| {
        a.app.host.studio().read().drive.wheel().is_some()
    });
    a.program("drive.step", json!({ "steps": 300 }));
    a.program("drive.stop", json!({ "keep": true, "name": "Its own" }));
    a.program(
        "ghosts.import",
        json!({ "from": gold(), "name": "Brought" }),
    );
    a.rest();
    assert!(everything(&place) == before);
    for _ in 0..2 {
        a.close_and_open();
        a.turns(20);
        assert!(everything(&place) == before, "nothing is kept by itself");
        assert_eq!(a.on_track().len(), 4, "and all of it is there");
    }
    let number = {
        let studio = a.app.host.studio();
        let s = studio.read();
        let mut own = s.doc.own_ghosts();
        let is_it = |n: &u32| s.doc.name(GhostKey::Number(*n)) == Some("Its own");
        own.find_map(|(n, _)| is_it(&n).then_some(n))
            .expect("there")
    };
    a.app.host.studio().wish(tmds_session::Wish::Keep(number));
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1", "Drive 2", "Its own"]);
    // From here on it is the person's.
    let before = everything(&place);
    a.close_and_open();
    assert!(everything(&place) == before);
}

/// Programs can make ghosts and take them away again for days: nothing of them stays, beyond what undo needs for as long as they are here.
#[test]
#[ignore = "needs TMDS_ROM"]
fn ghosts_that_come_and_go_leave_nothing_behind() {
    let (place, mut a) = with_two("programs-memory");
    let before = everything(&place);
    let mut most = (0, 0);
    let (rounds, each) = (4, 80);
    for round in 0..rounds {
        let who = Caller::Connection(10 + round);
        let call = |a: &App, name: &str, params: Json| {
            let r = a.app.host.shell().session().call(who, name, params);
            r.unwrap_or_else(|e| panic!("{name}: {e}"))
        };
        for i in 0..each {
            // Each is another recording, and so another file: the left button for as long as nobody else has held it.
            let long = 2 + i + each * round;
            call(&a, "runs.add", json!({ "of": "g1" }));
            let press = json!([{ "button": "left", "from_step": 1, "to_step": 1 + long }]);
            call(
                &a,
                "runs.set_presses",
                json!({ "run": "last", "from_step": 0, "to_step": 400, "buttons": ["left"], "presses": press }),
            );
            a.rest();
            call(&a, "runs.keep", json!({ "run": "last" }));
            a.turns(2);
            if i % 2 == 0 {
                // Kept again with other buttons.
                call(&a, "edit.undo", json!({}));
                a.turns(1);
            }
            call(&a, "ghosts.remove", json!({ "ghosts": "last" }));
            a.turns(1);
            let now = (a.app.desk.ghosts.len(), a.app.desk.links.count());
            most = (most.0.max(now.0), most.1.max(now.1));
        }
        if round + 1 < rounds {
            a.app.host.shell().session().caller_left(who);
            continue;
        }
        // Whoever is still here can bring back what they have taken away, with its file.
        let there = a.on_track().len();
        call(&a, "edit.undo", json!({}));
        a.rest();
        assert_eq!(a.on_track().len(), there + 1);
    }
    assert!(everything(&place) == before);
    assert!(most.0 <= 4, "{} ghosts are held open", most.0);
    let all = rounds * each;
    assert!(most.1 < all as usize / 2, "{} links of {all}", most.1);
}

/// The person's run that a program has kept again, with other buttons: put back, it is the recording that it was, and the library has never lost it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_run_that_was_kept_again_can_be_put_back() {
    let (place, mut a) = with_two("programs-kept-again");
    let press = |from: i32| {
        json!({ "run": "g3", "from_step": 0, "to_step": 100, "buttons": ["left"],
            "presses": [{ "button": "left", "from_step": from, "to_step": from + 20 }] })
    };
    a.call("runs.add", json!({ "of": "g1" }));
    a.call("runs.set_presses", press(20));
    a.rest();
    a.call("runs.keep", json!({ "run": "g3" }));
    a.rest();
    assert_eq!(a.items().len(), 3);
    let before = everything(&place);
    let file = |a: &App| a.app.host.studio().read().file_of(3);
    let mine = file(&a);
    a.program("edit.undo", json!({}));
    a.program("runs.add", json!({ "of": "g3" }));
    a.program("ghosts.set", json!({ "ghosts": "g3", "name": "X" }));
    a.program("ghosts.remove", json!({ "ghosts": "g3" }));
    a.rest();
    assert!(everything(&place) == before);
    a.app.host.shell().session().put_back();
    a.rest();
    assert_eq!(file(&a), mine);
    assert!(everything(&place) == before, "it was never away");
    a.turns(20);
    assert!(everything(&place) == before);
}

/// A ghost that a program has taken off the track, and that the person forgets in the library, or keeps there, before they have answered: what would be lost
/// goes by how it is then.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_would_be_lost_goes_by_the_library() {
    let (_place, mut a) = with_two("programs-lost");
    let gone = |a: &App| a.app.host.shell().session().would_be_gone();
    a.program("ghosts.remove", json!({ "ghosts": "g1" }));
    a.rest();
    assert_eq!(gone(&a), Vec::<String>::new(), "the library has it");
    let id = a.items()[0].id.clone();
    a.app
        .act(&pages::Act::Forget(pages::Thing::Stored(id)), &a.w.ctx);
    a.rest();
    a.turns(5);
    assert_eq!(a.names_kept(), ["Drive 2"]);
    assert_eq!(gone(&a), ["Drive 1"], "nobody has it now but this window");
    a.app.host.shell().session().put_back();
    a.rest();
    assert_eq!(a.on_track().len(), 2);
}
