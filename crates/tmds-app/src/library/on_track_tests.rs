//! Drives and other ghosts in the whole app: kept, there again the next time, and the same in the library and on their track. There are only
//! tracks with the game, so these need the ROM.

use serde_json::{Value as Json, json};
use tmds_core::ghosts::{Medal, MedalGhost};
use tmds_core::tracks::TrackSource;
use tmds_session::{Caller, Does, GhostKey, GhostsFollow, Stored};

use super::flow_tests::Place;
use super::*;
use crate::library::index::{Edit, GHOST, Item};
use crate::library::store::Trouble;
use crate::test_ui::Patience;

const DRIVEN: &str = "is kept on this device.";

impl App {
    /// A frame with a turn of the session before it, as the real window has them.
    fn turns(&mut self, n: usize) {
        for _ in 0..n {
            self.app.host.turn_by(&self.w.ctx, 0.0);
            self.frames(1);
        }
    }

    fn turn_until(&mut self, what: &str, is_so: impl Fn(&Self) -> bool) {
        let patience = Patience::new();
        while !is_so(self) {
            self.turns(1);
            patience.check(what);
        }
        self.turns(3);
    }

    /// Until the library, the track and its ghosts are at rest.
    fn rest(&mut self) {
        // What has just been done is only noticed in the next turn, and what follows from that in the one after.
        for _ in 0..2 {
            self.turns(2);
            self.settle();
        }
    }

    fn settle(&mut self) {
        self.turn_until("rest", |a| {
            let studio = a.app.host.studio();
            let ready = studio.read().race.is_none() || studio.read().is_ready();
            ready && a.is_idle() && !a.app.host.shell().session().is_busy()
        });
    }

    fn call(&self, name: &str, params: Json) -> Json {
        let r = self
            .app
            .host
            .shell()
            .session()
            .call(Caller::Person, name, params);
        r.unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn track(&mut self, name: &str) {
        let track = TrackSource::parse(name).expect("a track");
        self.app
            .source_views
            .iter_mut()
            .for_each(|v| v.open_track(track));
        self.rest();
    }

    /// Drives with the gas held for so many steps after the "go", and keeps it.
    fn drive(&mut self, steps: usize) {
        self.call("drive.start", json!({}));
        self.turn_until("the wheel", |a| {
            a.app.host.studio().read().drive.wheel().is_some()
        });
        self.call("drive.hold", json!({ "accelerate": true }));
        self.call("playback.step", json!({ "steps": 181 + steps }));
        self.call("drive.stop", json!({ "keep": true }));
        self.rest();
    }

    /// The ghosts of the open track besides the medals: number, name, and whether they are shown.
    fn on_track(&self) -> Vec<(u32, String, bool)> {
        let studio = self.app.host.studio();
        let s = studio.read();
        let all = s.race.iter().flat_map(|r| &r.ghosts);
        let own = all.filter_map(|e| match e.key {
            GhostKey::Number(n) => Some((
                n,
                s.doc.name(e.key).unwrap_or("?").to_owned(),
                s.doc.shown(n),
            )),
            GhostKey::Medal(_) => None,
        });
        own.collect()
    }

    fn names_there(&self) -> Vec<String> {
        self.on_track()
            .into_iter()
            .map(|(_, name, _)| name)
            .collect()
    }

    fn items(&self) -> Vec<Item> {
        let index = self.app.desk.library.index();
        let all = index.into_iter().flat_map(|i| &i.items);
        all.filter(|i| i.kind == GHOST).cloned().collect()
    }

    fn names_kept(&self) -> Vec<String> {
        self.items().into_iter().map(|i| i.name).collect()
    }

    fn unsaved(&self) -> Vec<String> {
        self.app.host.studio().read().unsaved()
    }

    /// The details' other page, from the views.
    fn go_to_ghosts(&mut self) {
        let all = self.on_track().len() + 3;
        self.press(&format!("Ghosts ({all})"));
        self.turns(3);
    }

    fn undo_key(&mut self) {
        self.call("edit.undo", json!({}));
        self.rest();
    }

    fn go_to_library(&mut self) {
        self.app.desk.notices.clear();
        self.frames(1);
        self.press("Library");
        self.turns(3);
    }

    fn watched(&self) -> Option<String> {
        let studio = self.app.host.studio();
        let s = studio.read();
        let (key, _) = s.focus()?;
        s.doc.name(key).map(str::to_owned)
    }

    fn open_race(&self) -> String {
        let studio = self.app.host.studio();
        let s = studio.read();
        s.race.as_ref().expect("a race").source.name()
    }
}

/// With the game in the library, open on the first track.
fn with_game(memory: &Memory) -> App {
    let mut a = App::with([1280, 1000], Box::new(memory.clone()));
    if memory.0.lock().expect("the memory").index.is_some() {
        a.until_the_game();
    } else {
        a.open(&rom_path());
    }
    a.app.desk.notices.clear();
    a.rest();
    a
}

/// A medal's ghost as a file, for one that somebody has got from elsewhere.
fn medal(name: &str, medal: Medal) -> Vec<u8> {
    let source = TrackSource::parse(name).expect("a race");
    let path = MedalGhost { source, medal }.path().expect("a path");
    let read = rom().with_views(|_, vfs| vfs.read_path(&path).expect("reads").into_owned());
    read.expect("its files")
}

/// Keep it, close, come back: it is there, and nobody has been warned of anything.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_drive_is_there_the_next_time() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(300);
    a.says(&format!("Drive 1 {DRIVEN}"));
    assert!(
        a.sees("Don't keep it") && a.app.desk.notices.is_empty(),
        "said once"
    );
    assert_eq!(a.unsaved(), Vec::<String>::new());
    let item = &a.items()[0];
    assert_eq!(
        (item.name.as_str(), item.on.as_deref()),
        ("Drive 1", Some("sta/practice/0"))
    );
    assert!(item.ghost.is_some_and(|g| g.track.is_some() && g.time == 0));
    a.drive(200);
    assert_eq!(a.names_kept(), ["Drive 1", "Drive 2"]);
    // Nothing is asked when the game is closed, and it all comes back.
    a.go_to_library();
    a.says("Stadium A1");
    drop(a);

    let mut a = with_game(&memory);
    assert_eq!(
        a.on_track(),
        [(1, "Drive 1".into(), true), (2, "Drive 2".into(), true)]
    );
    assert!(a.app.desk.notices.is_empty() && !a.w.text.contains(DRIVEN));
    assert_eq!(a.unsaved(), Vec::<String>::new());
    // It is no step of anybody.
    a.undo_key();
    assert_eq!(a.names_there().len(), 2);
    a.drive(100);
    assert_eq!(a.names_kept(), ["Drive 1", "Drive 2", "Drive 3"]);
    // On another track there are others.
    a.track("des/easy/1");
    assert!(a.on_track().is_empty());
    a.drive(150);
    assert_eq!(a.names_there(), ["Drive 4"]);
    a.track("sta/practice/0");
    assert_eq!(a.names_there(), ["Drive 1", "Drive 2", "Drive 3"]);
    a.go_to_library();
    a.says("Desert B2");
    drop(a);

    // Names go on where the library is, not where this visit is.
    let mut a = with_game(&memory);
    a.track("ral/easy/0");
    a.drive(80);
    assert_eq!(a.names_there(), ["Drive 5"]);
}

/// The same on the desktop's own store, with files on the disk.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_drive_is_there_the_next_time_on_the_disk() {
    let place = Place::new("drives");
    let mut a = App::with([1280, 1000], place.open());
    a.open(&rom_path());
    a.rest();
    a.drive(150);
    a.call("drive.set_keys", json!({ "does": "horn", "keys": ["Q"] }));
    a.rest();
    let file = a.app.host.studio().read().file_of(1).expect("a file");
    drop(a);
    assert!(place.files().iter().any(|(_, bytes)| *bytes == file));

    let mut a = App::with([1280, 1000], place.open());
    a.until_the_game();
    a.rest();
    assert_eq!(a.names_there(), ["Drive 1"]);
    let studio = a.app.host.studio();
    assert_eq!(studio.read().file_of(1), Some(file));
    assert_eq!(studio.read().keys.of(Does::Horn), ["Q"]);
}

/// Of many, the newest are there, and the others when they are wanted.
#[test]
#[ignore = "needs TMDS_ROM"]
fn many_drives_do_not_fill_the_track() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    for i in 0..13 {
        a.drive(60 + i);
    }
    let shown = |a: &App| {
        let all = a.on_track().into_iter().filter(|g| g.2);
        all.map(|g| g.1).collect::<Vec<_>>()
    };
    let newest = ["Drive 9", "Drive 10", "Drive 11", "Drive 12", "Drive 13"];
    assert_eq!(shown(&a), newest);
    drop(a);
    let mut a = with_game(&memory);
    assert_eq!((a.on_track().len(), a.names_kept().len()), (5, 13));
    assert_eq!(shown(&a), newest);
    a.go_to_ghosts();
    a.says("8 older ghosts of this track are in the library");
    // One of the oldest is wanted.
    let id = a.items()[0].id.clone();
    a.app
        .act(&pages::Act::Show(pages::Thing::Stored(id)), &a.w.ctx);
    a.rest();
    assert_eq!(a.watched().as_deref(), Some("Drive 1"));
    assert!(a.app.host.studio().read().stage.transport.playing);
    a.says("7 older ghosts");
    // As many as there may be, and not one more by itself.
    a.track("sta/practice/1");
    a.track("sta/practice/0");
    assert_eq!(a.on_track().len(), 6);
}

/// Or all of them at once, from the page of the ghosts.
#[test]
#[ignore = "needs TMDS_ROM"]
fn older_ghosts_come_all_at_once() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    for i in 0..13 {
        a.drive(60 + i);
    }
    drop(a);
    let mut a = with_game(&memory);
    assert_eq!(a.on_track().len(), 5);
    a.go_to_ghosts();
    a.press("Bring all here");
    a.turn_until("all of them", |a| a.on_track().len() == 13);
    a.rest();
    assert!(!a.w.text.contains("older ghost"), "{}", a.w.text);
    assert_eq!(a.names_kept().len(), 13);
}

/// Colours, tags, starts and locks are there again after a reload, and a library without them is as it was.
#[test]
#[ignore = "needs TMDS_ROM"]
fn looks_are_there_the_next_time() {
    let memory = Memory::default();
    let look = |a: &App, n: u32| a.app.host.studio().read().look_of(n);
    let mut a = with_game(&memory);
    a.drive(120);
    a.drive(140);
    a.rest();
    assert!(a.items().iter().all(|i| i.look.is_none()), "nothing chosen");
    a.call(
        "ghosts.set",
        json!({ "ghosts": "g1", "skin": 4, "colour": "#40c0ff", "opacity": 0.5, "name_tag": false,
            "offset_steps": -7, "tags": ["wet", "late"], "shown": true }),
    );
    a.call("lines.set", json!({ "ghosts": "g1", "shown": false }));
    a.call("ghosts.set", json!({ "ghosts": "g1", "locked": true }));
    a.rest();
    let was = look(&a, 1);
    assert!(was.locked && was.tags.len() == 2 && was.offset_steps == Some(-7));
    assert!(a.items()[0].look.is_some() && a.items()[1].look.is_none());
    // At rest, nobody writes any more.
    let generation = |a: &App| a.app.desk.library.index().expect("a list").generation;
    let at = generation(&a);
    a.turns(20);
    assert_eq!(generation(&a), at);
    drop(a);

    let mut a = with_game(&memory);
    assert_eq!(look(&a, 1), was);
    assert_eq!(look(&a, 2), Default::default());
    // It is no step of anybody.
    a.undo_key();
    assert_eq!(look(&a, 1), was);
    // Renamed in the library: a lock is against mistakes on the track, and stays.
    let thing = pages::Thing::Stored(a.items()[0].id.clone());
    a.app.desk.renaming = Some((thing.clone(), "Sunday".into()));
    a.app.act(&pages::Act::Rename(thing.clone()), &a.w.ctx);
    a.rest();
    assert_eq!(a.names_there()[0], "Sunday");
    assert_eq!(look(&a, 1), was);
    // Forgotten there and brought back: the library knows its looks again.
    a.app.forget(&thing);
    a.rest();
    assert_eq!((a.items().len(), a.on_track().len()), (1, 1));
    a.go_to_library();
    a.app.desk.notices.clear();
    a.undo_key();
    assert_eq!((a.items().len(), a.on_track().len()), (2, 2));
    let sunday = |a: &App| a.items().into_iter().find(|i| i.name == "Sunday");
    let stored = sunday(&a)
        .expect("kept again")
        .look
        .expect("with its looks");
    assert_eq!(stored["offset_steps"], json!(-7));
    // As every ghost begins: nothing is written at all.
    a.call("ghosts.set", json!({ "ghosts": "own", "locked": false }));
    let usual = json!({ "ghosts": "own", "skin": null, "colour": null, "opacity": null, "name_tag": null,
        "offset_steps": null, "tags": null });
    a.call("ghosts.set", usual);
    a.call("lines.set", json!({ "ghosts": "own", "shown": null }));
    a.rest();
    assert!(a.items().iter().all(|i| i.look.is_none()));
}

/// The button **Undo** of the message brings back the same ghosts with all they had, however many have gone together and whatever was done since; once,
/// and for the next visit, too.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_messages_undo_brings_looks_along() {
    let memory = Memory::default();
    let look = |a: &App, n: u32| a.app.host.studio().read().look_of(n);
    for (since, locked) in [(false, false), (true, false), (false, true), (true, true)] {
        let what = format!("since {since}, locked {locked}");
        *memory.0.lock().expect("the memory") = Default::default();
        let mut a = with_game(&memory);
        for steps in [120, 140, 160] {
            a.drive(steps);
        }
        for n in 1..=3 {
            let set = json!({ "ghosts": format!("g{n}"), "skin": n, "colour": "#40c0ff", "tags": ["wet"], "offset_steps": -n, "locked": locked && n == 2 });
            a.call("ghosts.set", set);
        }
        a.rest();
        let was = [1, 2, 3].map(|n| look(&a, n));
        assert!(was[1].locked == locked && was[1].tags.len() == 1);
        if locked {
            // In the library a lock is no obstacle.
            a.go_to_library();
            for _ in 0..2 {
                let id = a.items()[0].id.clone();
                a.app.forget(&pages::Thing::Stored(id));
                a.rest();
            }
        } else {
            a.call("ghosts.select", json!({ "ghosts": ["g1", "g2"] }));
            a.call("ghosts.remove", json!({ "ghosts": "selected" }));
            a.rest();
        }
        assert_eq!(
            (a.names_kept(), a.on_track().len()),
            (vec!["Drive 3".into()], 1),
            "{what}"
        );
        if since {
            a.call("ghosts.set", json!({ "ghosts": "gold", "skin": 9 }));
            a.call("ghosts.set", json!({ "ghosts": "g3", "name": "Other" }));
            a.rest();
        }
        a.says("2 ghosts are forgotten.");
        a.press("Undo");
        a.rest();
        let numbers: Vec<u32> = a.on_track().iter().map(|g| g.0).collect();
        assert_eq!(numbers, [1, 2, 3], "{what}");
        assert_eq!([1, 2, 3].map(|n| look(&a, n)), was, "{what}");
        // It is not there a second time, however often somebody undoes.
        for _ in 0..12 {
            a.undo_key();
        }
        assert!(a.on_track().len() <= 3, "{what}: {:?}", a.on_track());
        for _ in 0..12 {
            a.call("edit.redo", json!({}));
        }
        a.rest();
        assert_eq!([1, 2, 3].map(|n| look(&a, n)), was, "{what}");
        drop(a);
        let a = with_game(&memory);
        let mut again = [1, 2, 3].map(|n| look(&a, n));
        again.sort_by_key(|l| l.skin);
        assert_eq!(again, was, "{what}: the next time");
    }
}

/// Ctrl+Z after a locked one was forgotten in the library: it is locked as before.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_lock_survives_the_library() {
    let mut a = with_game(&Memory::default());
    a.drive(120);
    a.call("ghosts.set", json!({ "ghosts": "g1", "locked": true }));
    a.rest();
    let id = a.items()[0].id.clone();
    a.app.forget(&pages::Thing::Stored(id));
    a.rest();
    assert!(a.on_track().is_empty());
    a.undo_key();
    let locked = |a: &App| a.app.host.studio().read().look_of(1).locked;
    assert!(locked(&a) && a.on_track().len() == 1);
    assert_eq!(
        a.items()[0].look,
        Some(json!({ "locked": true })),
        "for the next time"
    );
}

/// One that was never kept has its looks nowhere else.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_closed_ghost_comes_back_as_it_was() {
    let mut a = with_game(&Memory::default());
    a.app.desk.library.choose(false);
    a.rest();
    a.drive(120);
    a.call(
        "ghosts.set",
        json!({ "ghosts": "g1", "skin": 7, "tags": ["wet"] }),
    );
    a.rest();
    let id = a.app.desk.ghosts[0].id();
    a.app
        .act(&pages::Act::Close(pages::Thing::Ghost(id)), &a.w.ctx);
    a.rest();
    assert!(a.on_track().is_empty());
    a.press("Undo");
    a.rest();
    let look = a.app.host.studio().read().look_of(1);
    assert_eq!((look.skin, look.tags.len()), (Some(7), 1));
}

/// Looks that could not be stored are not given up: it is said once, and they are stored as soon as that works.
#[test]
#[ignore = "needs TMDS_ROM"]
fn looks_are_tried_again() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(120);
    let fails = |to| memory.0.lock().expect("the memory").on_forget = to;
    fails(Some(Trouble::Refused));
    a.call("ghosts.set", json!({ "ghosts": "g1", "skin": 7 }));
    a.rest();
    a.says("How your ghosts look could not be kept just now.");
    assert!(a.items()[0].look.is_none());
    a.app.desk.notices.clear();
    a.app.desk.links.try_looks_now();
    a.rest();
    assert!(!a.w.text.contains("could not be kept"), "only once");
    fails(None);
    a.app.desk.links.try_looks_now();
    a.rest();
    assert_eq!(a.items()[0].look, Some(json!({ "skin": 7 })));
}

/// What a newer version has written about a look stays, whatever is changed here.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_newer_look_is_not_written_over() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(120);
    let file = a.items()[0].file.clone();
    drop(a);
    let kept = json!({ "skin": 7, "colour": { "glows": true }, "smoke": "blue" });
    let edit = Edit::Look(vec![(file, Some(kept))]);
    let written = {
        let mut kept = memory.0.lock().expect("the memory");
        kept.index.as_mut().expect("a list").apply(&edit, 1)
    };
    assert_eq!(written, Ok(()));
    let mut a = with_game(&memory);
    let look = a.app.host.studio().read().look_of(1);
    assert_eq!((look.skin, look.colour), (Some(7), None));
    a.call(
        "ghosts.set",
        json!({ "ghosts": "g1", "skin": 5, "tags": ["wet"] }),
    );
    a.rest();
    let want = json!({ "skin": 5, "colour": { "glows": true }, "smoke": "blue", "tags": ["wet"] });
    assert_eq!(a.items()[0].look, Some(want));
}

/// What somebody else has written there does no harm.
#[test]
#[ignore = "needs TMDS_ROM"]
fn strange_looks_do_no_harm() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(120);
    let file = a.items()[0].file.clone();
    for bad in [
        json!({ "skin": 250, "opacity": 0, "offset_steps": 2_000_000_000, "tags": ["=1+1", "x".repeat(5000)] }),
        json!({ "colour": "none", "tags": 5 }),
        json!([1, 2]),
        json!({ "tags": vec!["many"; 10_000] }),
    ] {
        let edit = Edit::Look(vec![(file.clone(), Some(bad.clone()))]);
        a.app.desk.library.change(edit, None);
        a.rest();
        drop(a);
        a = with_game(&memory);
        assert_eq!(a.names_there(), ["Drive 1"], "{bad}");
        let look = a.app.host.studio().read().look_of(1);
        assert!(look.skin.is_none_or(|s| s < 16) && look.opacity != Some(0));
        assert!(look.offset_steps.is_none_or(|o| o.abs() < 100_000));
        assert!(look.tags.len() < 20 && look.tags.iter().all(|t| t.len() < 100));
    }
}

/// Undo, bringing back, forgetting and removing are the same thing in both places.
#[test]
#[ignore = "needs TMDS_ROM"]
fn one_ghost_one_truth() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(120);
    // Ctrl+Z on the track.
    a.undo_key();
    assert!(a.items().is_empty() && a.on_track().is_empty());
    assert!(
        a.app.desk.notices.is_empty(),
        "it is said under the picture"
    );
    a.says("Drive 1 was undone.");
    a.press("Bring it back");
    a.rest();
    assert_eq!(
        (a.names_kept(), a.names_there()),
        (vec!["Drive 1".into()], vec!["Drive 1".into()])
    );
    assert_eq!(a.unsaved(), Vec::<String>::new());

    // Forgotten in the library: off the track, too. Undo brings the same one back.
    a.go_to_library();
    let id = a.items()[0].id.clone();
    a.app.forget(&pages::Thing::Stored(id));
    a.rest();
    assert!(a.items().is_empty() && a.on_track().is_empty());
    a.says("Forgotten.");
    a.press("Undo");
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1"]);
    assert_eq!(
        a.on_track(),
        [(1, "Drive 1".into(), true)],
        "the same number"
    );

    // Removed on the track: out of the library, with a way back in both.
    a.app.desk.page = Page::Views;
    a.app.desk.notices.clear();
    a.app
        .host
        .studio()
        .send(GhostsFollow::of(GhostKey::Number(1)));
    a.turns(3);
    a.go_to_ghosts();
    a.press("Forget it");
    a.rest();
    assert!(a.items().is_empty() && a.on_track().is_empty());
    a.says("Forgotten.");
    a.undo_key();
    assert_eq!(
        (a.names_kept(), a.names_there()),
        (vec!["Drive 1".into()], vec!["Drive 1".into()])
    );
    // After something else has been done, too, and it is the same one.
    a.call("ghosts.set", json!({ "ghosts": "silver", "shown": true }));
    let id = a.items()[0].id.clone();
    a.app.desk.notices.clear();
    a.app.forget(&pages::Thing::Stored(id));
    a.rest();
    a.call("ghosts.set", json!({ "ghosts": "silver", "shown": false }));
    a.press("Undo");
    a.rest();
    assert_eq!(
        (a.names_kept(), a.names_there()),
        (vec!["Drive 1".into()], vec!["Drive 1".into()])
    );
    assert_eq!(a.on_track()[0].0, 1, "the same number");
    // The next time it is there once.
    drop(a);
    let a = with_game(&memory);
    assert_eq!((a.names_kept().len(), a.on_track().len()), (1, 1));
}

/// Ctrl+Z again and again takes nothing away for good: not on this track, not from another one, and not while nobody has said so.
#[test]
#[ignore = "needs TMDS_ROM"]
fn undone_drives_wait_for_an_answer() {
    for is_kept in [true, false] {
        let memory = Memory::default();
        let mut a = with_game(&memory);
        a.app.desk.library.choose(is_kept);
        a.rest();
        for i in 0..3 {
            a.drive(80 + i);
        }
        let file = |a: &App, n| a.app.host.studio().read().file_of(n);
        let files = [1, 2, 3].map(|n| file(&a, n));
        assert_eq!(a.names_kept().len(), if is_kept { 3 } else { 0 });
        // With time in between, so that each has left the library.
        for left in (0..3).rev() {
            a.undo_key();
            assert_eq!(a.on_track().len(), left);
            assert_eq!(a.names_kept().len(), if is_kept { left } else { 0 });
        }
        a.says("Drive 3, Drive 2 and Drive 1 were undone.");
        // What a browser goes by before the page is left.
        assert_eq!(a.unsaved(), ["Drive 3", "Drive 2", "Drive 1"]);
        a.press("Bring them back");
        a.rest();
        assert_eq!(a.names_there(), ["Drive 1", "Drive 2", "Drive 3"]);
        assert_eq!([1, 2, 3].map(|n| file(&a, n)), files);
        assert_eq!(a.unsaved().len(), if is_kept { 0 } else { 3 });
        assert_eq!(a.names_kept().len(), if is_kept { 3 } else { 0 });

        // Two at once are said once: under the picture, and not above it as well.
        a.app.desk.notices.clear();
        a.call("edit.undo", json!({}));
        a.undo_key();
        assert_eq!(a.on_track().len(), 1);
        assert!(a.app.desk.notices.is_empty());
        a.press("Bring them back");
        a.rest();

        // From another track.
        a.track("des/easy/1");
        a.undo_key();
        a.says("(Stadium A1) was undone.");
        a.press("Bring it back");
        a.rest();
        assert!(a.on_track().is_empty(), "it is not of this one");
        a.track("sta/practice/0");
        assert_eq!(a.names_there().len(), 3);

        // The game goes, and what was undone is asked about, and is still there.
        a.undo_key();
        a.go_to_library();
        a.app.act(&pages::Act::Forget(pages::Thing::Game), &a.w.ctx);
        a.turns(2);
        a.says("not kept on this device");
        a.press("Forget anyway");
        a.rest();
        assert!(a.app.desk.game.is_none());
        assert!(!a.app.host.shell().session().unsaved().is_empty());
        a.app.show_game(Rc::new(rom()));
        a.app.desk.page = Page::Views;
        a.rest();
        a.press("Bring it back");
        a.rest();
        assert_eq!(a.names_there().len(), 3);

        // Until somebody lets it go.
        a.undo_key();
        let before = a.unsaved().len();
        a.press("Let it go");
        a.turns(2);
        assert_eq!(a.unsaved().len(), before - 1);
        assert!(!a.w.text.contains("was undone"));
    }
}

/// Ghosts that were forgotten or closed one after the other all come back, whatever has been done in between.
#[test]
#[ignore = "needs TMDS_ROM"]
fn forgotten_ghosts_stay_in_their_message() {
    let dir = Folder::new("gone-ghosts");
    let forget = |a: &mut App, n: usize| {
        for _ in 0..n {
            let id = a.items()[0].id.clone();
            a.app.forget(&pages::Thing::Stored(id));
            a.rest();
        }
    };
    let memory = Memory::default();
    let mut a = with_game(&memory);
    for i in 0..3 {
        a.drive(80 + i);
    }
    let all = ["Drive 1", "Drive 2", "Drive 3"];
    forget(&mut a, 2);
    a.says("2 ghosts are forgotten. If you have them as files, those stay.");
    assert_eq!(
        (a.names_kept(), a.names_there()),
        (vec!["Drive 3".into()], vec!["Drive 3".into()])
    );
    // The dialog opens, whatever comes of it; a file is chosen; one is dropped.
    a.app.act(&pages::Act::Add, &a.w.ctx);
    a.turns(2);
    a.says("2 ghosts are forgotten.");
    a.pick(&dir.file("nothing.txt", b"nothing at all"));
    a.says("2 ghosts are forgotten.");
    a.drop_files(&[dir.file("Dunes.bin", &medal("des/easy/1", Medal::Gold))]);
    a.rest();
    a.says("2 ghosts are forgotten.");
    a.app.desk.notices.retain(|n| n.text.contains("2 ghosts"));
    a.turns(1);
    a.press("Undo");
    a.rest();
    assert_eq!(a.names_there(), all, "with their numbers, so in this order");
    let mut kept = a.names_kept();
    kept.sort();
    assert_eq!(kept, ["Drive 1", "Drive 2", "Drive 3", "Dunes"]);
    assert_eq!(a.unsaved(), Vec::<String>::new());

    // One comes back in another way: the message has the other one, and nothing is there twice.
    a.app.desk.notices.clear();
    let first = a.items()[0].name.clone();
    let file = |a: &App, name: &str| {
        let number = a.on_track().into_iter().find(|g| g.1 == name);
        a.app.host.studio().read().file_of(number?.0)
    };
    let bytes = file(&a, &first).expect("on this track");
    forget(&mut a, 2);
    a.says("2 ghosts are forgotten.");
    a.open(&dir.file("again.ghost", &bytes));
    a.rest();
    a.says("Forgotten. If you have it as a file, that stays.");
    assert!(!a.w.text.contains("2 ghosts are"));
    a.app
        .desk
        .notices
        .retain(|n| n.text.starts_with("Forgotten"));
    a.turns(1);
    a.press("Undo");
    a.rest();
    assert_eq!((a.on_track().len(), a.names_kept().len()), (3, 4));

    // Those that are only open, and both kinds together.
    let mut a = with_game(&Memory::default());
    a.drive(70);
    a.app.desk.library.choose(false);
    a.rest();
    a.drive(71);
    a.drive(72);
    let close = |a: &mut App| {
        let id = a.app.desk.ghosts[0].id();
        a.app
            .act(&pages::Act::Close(pages::Thing::Ghost(id)), &a.w.ctx);
        a.rest();
    };
    close(&mut a);
    a.says("Closed. It was not kept.");
    close(&mut a);
    a.says("2 ghosts are closed. They were not kept.");
    forget(&mut a, 1);
    a.says("3 ghosts are closed or forgotten.");
    assert!(a.on_track().is_empty() && a.items().is_empty());
    a.press("Undo");
    a.rest();
    assert_eq!(a.names_there(), all);
    assert_eq!(
        (a.names_kept(), a.unsaved()),
        (
            vec!["Drive 1".into()],
            vec!["Drive 2".into(), "Drive 3".into()]
        )
    );
}

/// Drives that wait for a game are named like the others.
#[test]
#[ignore = "needs TMDS_ROM"]
fn drives_that_wait_for_a_game_are_named() {
    let mut a = with_game(&Memory::default());
    a.app.desk.library.choose(false);
    a.rest();
    a.drive(90);
    a.app.host.drives_may_go = true;
    a.app.act(&pages::Act::Forget(pages::Thing::Game), &a.w.ctx);
    a.rest();
    assert!(a.app.desk.game.is_none() && a.unsaved().is_empty());
    assert!(a.app.host.shell().session().has_unsaved());
    a.app.act(&pages::Act::ForgetEverything, &a.w.ctx);
    a.turns(2);
    a.says("Drive 1 is not kept on this device. It goes for good.");
    a.press("Forget anyway");
    a.rest();
    a.says("Everything is forgotten.");
    assert!(!a.app.host.shell().session().has_unsaved());
}

/// The window is only kept open for drives that are nowhere else, and only until somebody has said that they may go.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_window_asks_before_drives_go() {
    let closes = |a: &mut App| {
        a.w.closes = true;
        let app = &mut a.app;
        a.w.frame(Vec::new(), |ui| {
            let ctx = ui.ctx().clone();
            app.asks_before_closing(&ctx);
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        let stays = a.w.asked.contains(&egui::ViewportCommand::CancelClose);
        a.turns(1);
        !stays
    };
    let mut a = with_game(&Memory::default());
    assert!(closes(&mut a), "nothing is there");
    a.drive(90);
    assert!(closes(&mut a), "it is kept");
    a.undo_key();
    assert!(!closes(&mut a));
    a.says("Drive 1 is not kept on this device. It goes for good.");
    a.press("Bring it back");
    a.rest();
    assert!(closes(&mut a));
    a.app.desk.library.choose(false);
    a.rest();
    a.drive(80);
    for _ in 0..2 {
        assert!(!closes(&mut a), "however often");
    }
    a.says("Drive 2 is not kept on this device.");
    a.press("Close anyway");
    let last = a.w.asked.clone();
    assert!(closes(&mut a), "{last:?}");
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_name_is_the_same_in_both_places() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(120);
    a.call("ghosts.set", json!({ "ghosts": "g1", "name": "First try" }));
    a.rest();
    assert_eq!(
        (a.names_kept(), a.names_there()),
        (vec!["First try".into()], vec!["First try".into()])
    );
    // In the library, by typing.
    let thing = pages::Thing::Stored(a.items()[0].id.clone());
    a.app.desk.renaming = Some((thing.clone(), "Sunday".into()));
    a.app.act(&pages::Act::Rename(thing), &a.w.ctx);
    a.rest();
    assert_eq!(
        (a.names_kept(), a.names_there()),
        (vec!["Sunday".into()], vec!["Sunday".into()])
    );
    // Undone on the track, and undone in the library with it, as often as one likes.
    a.undo_key();
    assert_eq!(
        (a.names_kept(), a.names_there()),
        (vec!["First try".into()], vec!["First try".into()])
    );
    a.undo_key();
    assert_eq!(
        (a.names_kept(), a.names_there()),
        (vec!["Drive 1".into()], vec!["Drive 1".into()])
    );
    // On the track, by typing: the field is in the details.
    a.go_to_ghosts();
    a.press("Rename");
    a.turns(2);
    let text = |t: &str| egui::Event::Text(t.into());
    let app = &mut a.app;
    a.w.frame(vec![text(" again")], |ui| {
        eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
    });
    a.press("Save name");
    a.rest();
    assert_eq!(a.names_kept(), a.names_there());
    assert!(a.names_kept()[0].contains(" again") && a.names_kept()[0].contains("Drive 1"));
    // A name that is too long for the library stays as it is on the track, and neither side goes on about it.
    let long = "x".repeat(60);
    a.call("ghosts.set", json!({ "ghosts": "g1", "name": long }));
    a.rest();
    a.turns(20);
    assert_eq!(
        (a.names_kept()[0].len(), a.names_there()[0].len()),
        (40, 60)
    );
}

/// The box counts for drives as for saves; and only what is really not stored is warned of.
#[test]
#[ignore = "needs TMDS_ROM"]
fn drives_go_by_the_box() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.app.desk.library.choose(false);
    a.rest();
    a.drive(120);
    assert!(a.items().is_empty());
    a.says("Drive 1 is a ghost now, and not kept on this device.");
    assert_eq!(a.unsaved(), ["Drive 1"]);
    a.go_to_library();
    a.says("only open now");
    a.app.act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx);
    a.turns(2);
    a.says("Drive 1 is not kept on this device.");
    assert!(a.app.desk.game.is_some(), "it is asked first");
    a.app.desk.notices.clear();
    a.app.desk.page = Page::Views;
    a.turns(2);
    a.press("Keep it on this device");
    a.rest();
    assert_eq!(
        (a.names_kept(), a.unsaved()),
        (vec!["Drive 1".into()], vec![])
    );
    a.says(&format!("Drive 1 {DRIVEN}"));
    // And the other way.
    a.press("Don't keep it");
    a.rest();
    assert!(a.items().is_empty() && a.names_there() == ["Drive 1"]);
    assert_eq!(a.unsaved(), ["Drive 1"]);
    assert!(a.app.desk.notices.is_empty(), "said once");
    // Saved as a file, there is nothing to warn of.
    a.app.host.studio().tell_saved(1);
    a.turns(3);
    assert_eq!(a.unsaved(), Vec::<String>::new());
    // Closed on the page, which is not for good.
    a.go_to_library();
    a.press("Close");
    a.rest();
    if a.app.desk.game.is_none() {
        panic!("that was the game's");
    }
}

/// No room, or no storage at all: the drive is there, it is said that it is not kept, and closing asks.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_drive_that_cannot_be_stored_is_spoken_of() {
    for trouble in [Trouble::Full, Trouble::Refused] {
        let memory = Memory::default();
        let mut a = with_game(&memory);
        memory.0.lock().expect("the memory").on_keep = Some(trouble);
        a.drive(120);
        assert!(
            a.items().is_empty() && a.names_there() == ["Drive 1"],
            "{trouble:?}"
        );
        assert_eq!(a.unsaved(), ["Drive 1"]);
        a.says("not kept on this device");
        assert_eq!(a.app.desk.notices.len(), 1, "and why");
        // The game goes and comes back, with the drive.
        a.app.host.drives_may_go = true;
        a.app.act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx);
        a.turns(2);
        memory.0.lock().expect("the memory").on_keep = None;
        a.app.show_game(Rc::new(rom()));
        a.rest();
        assert_eq!(a.names_there(), ["Drive 1"]);
    }
}

/// Another window has forgotten it: here it stays, but nobody says that it is kept. And what another window keeps comes here.
#[test]
#[ignore = "needs TMDS_ROM"]
fn two_windows_with_the_same_drives() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(120);
    let mut b = with_game(&memory);
    assert_eq!(b.names_there(), ["Drive 1"]);
    b.drive(90);
    a.comes_back();
    a.rest();
    assert_eq!(a.names_there(), ["Drive 1", "Drive 2"]);
    let id = b.items()[0].id.clone();
    b.app.forget(&pages::Thing::Stored(id));
    b.rest();
    a.comes_back();
    a.rest();
    assert_eq!(
        (a.names_kept(), a.names_there()),
        (
            vec!["Drive 2".into()],
            vec!["Drive 1".into(), "Drive 2".into()]
        )
    );
    assert_eq!(
        a.app.host.studio().read().stored(1),
        Some(Stored::Open { can: true })
    );
    assert_eq!(a.unsaved(), ["Drive 1"]);
}

/// Files of ghosts: onto the open track if they fit, else with a button that opens theirs; and a question where only a person knows.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_ghost_file_finds_its_track() {
    let dir = Folder::new("on-track");
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.open(&dir.file("Mine.bin", &medal("sta/practice/0", Medal::Silver)));
    a.rest();
    a.says("Your ghost is kept on this device. It fits Stadium A1.");
    assert_eq!(
        (a.names_there(), a.watched().as_deref()),
        (vec!["Mine".into()], Some("Mine"))
    );
    assert_eq!(a.unsaved(), Vec::<String>::new(), "there is a file of it");
    a.go_to_ghosts();
    a.says("This ghost has no buttons in it.");

    a.app.desk.notices.clear();
    a.open(&dir.file("Dunes.bin", &medal("des/easy/1", Medal::Gold)));
    a.rest();
    a.says("It fits Desert B2.");
    assert_eq!(
        a.open_race(),
        "sta/practice/0",
        "nobody is taken elsewhere unasked"
    );
    a.press("Watch it");
    a.rest();
    assert_eq!(
        (a.open_race().as_str(), a.watched().as_deref()),
        ("des/easy/1", Some("Dunes"))
    );
    assert!(a.app.host.studio().read().stage.transport.playing);

    // Two races begin alike.
    a.app.desk.notices.clear();
    a.open(&dir.file("Which.bin", &medal("sta/extreme/4", Medal::Bronze)));
    a.rest();
    a.says("It fits Stadium E4 or Stadium E5.");
    a.press("Watch it");
    a.turns(2);
    a.says("On which one was it driven?");
    a.press("Stadium E5");
    a.rest();
    assert_eq!(
        (a.open_race().as_str(), a.watched().as_deref()),
        ("sta/extreme/4", Some("Which"))
    );
    let which = a
        .items()
        .into_iter()
        .find(|i| i.name == "Which")
        .expect("kept");
    assert_eq!(which.on.as_deref(), Some("sta/extreme/4"));
    // The next time nobody asks, and it is not on the other one.
    drop(a);
    let mut a = with_game(&memory);
    a.track("sta/extreme/3");
    assert!(a.on_track().is_empty());
    a.track("sta/extreme/4");
    assert_eq!(a.names_there(), ["Which"]);

    // Of no race.
    a.app.desk.notices.clear();
    let made_up = tmds_session::made_up::file(tmds_session::made_up::Drive::Circle, 300);
    a.open(&dir.file("Odd.bin", &made_up));
    a.rest();
    a.says("It fits none of the game's 90 races");
    assert!(!a.sees("Watch it"));
}

/// A drive goes through a file into another browser: name, buttons and all, and it says that they give exactly this drive.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_drive_as_a_file_elsewhere() {
    let dir = Folder::new("elsewhere");
    let mut a = with_game(&Memory::default());
    a.drive(240);
    let file = a.app.host.studio().read().file_of(1).expect("a file");
    let mut b = with_game(&Memory::default());
    b.track("ral/hard/2");
    b.open(&dir.file("Anna.ghost", &file));
    b.rest();
    b.says("Your ghost is kept on this device. It was driven on Stadium A1.");
    b.press("Watch it");
    b.rest();
    assert_eq!(
        (b.open_race().as_str(), b.watched().as_deref()),
        ("sta/practice/0", Some("Anna"))
    );
    b.go_to_ghosts();
    b.says("Checked: its buttons give exactly this drive.");
    b.go_to_library();
    b.says("its buttons give exactly this drive");
    // Through an exported library as well.
    b.press("Export my library\u{2026}");
    b.turns(2);
    b.press("Save the file\u{2026}");
    b.rest();
    let (_, zip) = b.app.desk.saver.saved.pop().expect("a file");
    let mut c = with_game(&Memory::default());
    c.open(&dir.file("all.zip", &zip));
    c.rest();
    assert_eq!(
        (c.names_kept(), c.names_there()),
        (vec!["Anna".into()], vec!["Anna".into()])
    );
    assert_eq!(c.items()[0].on, b.items()[0].on);
}

/// The keys and the smoother picture are there the next time, whatever the box says, and after "Forget everything".
#[test]
#[ignore = "needs TMDS_ROM"]
fn chosen_keys_last() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.app.desk.library.choose(false);
    a.call("drive.set_keys", json!({ "does": "horn", "keys": ["Q"] }));
    a.call("playback.set", json!({ "smooth": true }));
    a.rest();
    assert!(a.app.host.studio().read().keys_last);
    a.app.desk.library.clear();
    a.rest();
    let chosen = |a: &App| {
        let studio = a.app.host.studio();
        let s = studio.read();
        (s.keys.of(Does::Horn).to_vec(), s.stage.transport.smooth)
    };
    let mine = (vec!["Q".to_owned()], true);
    assert_eq!(chosen(&a), mine);
    // Another window sees them when it is looked at.
    let mut b = App::with([1280, 800], Box::new(memory.clone()));
    b.rest();
    assert_eq!(chosen(&b), mine);
    b.call("drive.set_keys", json!({ "does": "horn", "keys": null }));
    b.rest();
    a.comes_back();
    a.rest();
    assert_eq!(chosen(&a), (vec!["H".to_owned(), "Space".to_owned()], true));
    // Without storage they last until the end, and the card says so.
    let memory = Memory::default();
    memory.0.lock().expect("the memory").always = Some(Trouble::Refused);
    let mut c = App::with([1280, 800], Box::new(memory));
    c.rest();
    assert!(!c.app.host.studio().read().keys_last);
}

/// "Forget everything" takes the drives along, and nothing of them comes back with the game.
#[test]
#[ignore = "needs TMDS_ROM"]
fn forgetting_everything_takes_the_drives() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(120);
    a.app.desk.library.choose(false);
    a.rest();
    a.drive(90);
    a.app.desk.library.choose(true);
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1"]);
    a.go_to_library();
    a.click("Forget everything");
    a.turns(2);
    a.says("Forget the game and 1 ghost, and close everything?");
    a.says("Drives that you have not saved as files are gone for good then.");
    a.click("Yes, forget everything");
    a.turns(2);
    // The one that is nowhere is asked about by its name.
    a.says("Drive 2 is not kept on this device. It goes for good.");
    assert_eq!(a.names_kept(), ["Drive 1"]);
    a.press("Forget anyway");
    a.rest();
    a.says("Everything is forgotten.");
    assert!(memory.0.lock().expect("the memory").files.is_empty());
    a.open(&rom_path());
    a.rest();
    assert!(a.items().is_empty() && a.on_track().is_empty());
    assert_eq!(a.unsaved(), Vec::<String>::new());
    a.drive(60);
    assert_eq!(a.names_kept(), ["Drive 1"], "counted anew");
}

/// What a ghost is called is for the person's eyes, and not for the log.
#[test]
#[ignore = "needs TMDS_ROM"]
fn no_ghosts_name_is_logged() {
    let read = {
        start_logging();
        logged().len()
    };
    let dir = Folder::new("on-track-log");
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(120);
    a.call("ghosts.set", json!({ "ghosts": "g1", "name": FILE }));
    a.rest();
    a.open(&dir.file(&format!("{FILE}.bin"), &medal("des/easy/1", Medal::Gold)));
    a.rest();
    a.press("Watch it");
    a.rest();
    a.track("sta/practice/0");
    memory.0.lock().expect("the memory").on_keep = Some(Trouble::Full);
    a.drive(70);
    a.call(
        "ghosts.set",
        json!({ "ghosts": "g1", "name": format!("{FILE} 2") }),
    );
    a.rest();
    a.go_to_library();
    let ids: Vec<_> = a.items().into_iter().map(|i| i.id).collect();
    for id in ids {
        a.app.forget(&pages::Thing::Stored(id));
        a.rest();
    }
    drop(a);
    let log = logged();
    let log = &log[read..];
    for word in [FILE, FOLDER, "on-track-log"] {
        assert!(!log.contains(word), "{word}: {log}");
    }
}

/// A run that is kept is stored like a drive, and undoing that takes the copy away again; with other buttons it is another file.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_kept_run_is_stored_like_a_drive() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(300);
    a.call("runs.add", json!({ "of": "g1", "open": true }));
    a.rest();
    let press = |from: i32| {
        json!({ "run": "g2", "from_step": 0, "to_step": 200, "buttons": ["left"],
            "presses": [{ "button": "left", "from_step": from, "to_step": from + 20 }] })
    };
    a.call("runs.set_presses", press(60));
    a.rest();
    let edited = "Drive 1, edited";
    // Changed, it is nowhere but here, and closing the game asks.
    assert_eq!(
        (a.names_kept(), a.unsaved()),
        (vec!["Drive 1".into()], vec![edited.into()])
    );
    a.call("runs.keep", json!({ "run": "g2" }));
    a.rest();
    a.says(&format!("{edited} {DRIVEN}"));
    assert_eq!(a.names_kept(), ["Drive 1", edited]);
    assert_eq!(a.unsaved(), Vec::<String>::new());
    let first = a.items()[1].file.clone();
    // A run again: no copy, nothing that says there is one, and nothing is taken off the track.
    a.undo_key();
    assert_eq!(
        (a.names_kept(), a.unsaved()),
        (vec!["Drive 1".into()], vec![edited.into()])
    );
    assert!(a.app.desk.notices.is_empty() && !a.sees(DRIVEN) && !a.sees("Don't keep it"));
    assert_eq!(a.names_there(), ["Drive 1", edited]);
    // And a ghost again.
    a.call("edit.redo", json!({}));
    a.rest();
    assert_eq!(
        (a.names_kept(), a.unsaved()),
        (vec!["Drive 1".into(), edited.into()], vec![])
    );
    assert_eq!(a.items()[1].file, first);
    // Undone, changed and kept again, all before the library has a turn: only the new one is there.
    a.call("edit.undo", json!({}));
    a.call("runs.set_presses", press(100));
    a.call("runs.keep", json!({ "run": "g2" }));
    a.rest();
    assert_eq!(
        (a.names_kept(), a.unsaved()),
        (vec!["Drive 1".into(), edited.into()], vec![])
    );
    assert_ne!(a.items()[1].file, first);
    assert_eq!(a.names_there(), ["Drive 1", edited]);
    assert!(a.app.desk.notices.is_empty());
    drop(a);
    let a = with_game(&memory);
    assert_eq!(a.names_there(), ["Drive 1", edited]);
}

/// A changed run is asked about before the game is closed, and is there again with it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_changed_run_is_asked_about() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(200);
    a.call("runs.add", json!({ "of": "g1" }));
    let close = pages::Act::Close(pages::Thing::Game);
    let set = json!({ "run": "g2", "from_step": 0, "to_step": 50, "presses": [] });
    a.call("runs.set_presses", set);
    a.rest();
    a.app.act(&close, &a.w.ctx);
    a.turns(3);
    a.says("Drive 1, edited is not kept on this device.");
    assert!(a.app.desk.game.is_some());
    // As a file, it is asked no more.
    let studio = a.app.host.studio();
    let run = studio.read().doc.run(2).cloned().expect("a run");
    studio.tell_run_saved(2, &run);
    a.app.desk.notices.clear();
    a.app.act(&close, &a.w.ctx);
    a.turns(3);
    assert!(a.app.desk.game.is_none());
}
