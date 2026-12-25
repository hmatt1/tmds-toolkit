//! Drives and other ghosts in the whole app: kept, there again the next time, and the same in the library and on their track. There are only
//! tracks with the game, so these need the ROM.

use serde_json::{Value as Json, json};
use tmds_core::ghosts::{Medal, MedalGhost};
use tmds_core::tracks::TrackSource;
use tmds_session::choices::{Changes, Choices};
use tmds_session::{Caller, Does, GhostKey, GhostsFollow, Stored};

use super::flow_tests::Place;
use super::*;
use crate::library::index::{Edit, GHOST, Item};
use crate::library::store::Trouble;
use crate::site::{Install, News, Site};
use crate::stays::Stays;
use crate::test_ui::Patience;

#[path = "programs_tests.rs"]
mod programs;

const DRIVEN: &str = "is stored on this device.";

/// The recycle bin.
#[path = "bin_tests.rs"]
mod bin_tests;
/// Ghosts of tracks that somebody has built.
#[path = "own_ghost_tests.rs"]
mod own_ghost_tests;

/// Tracks that are built here.
#[path = "built_tests.rs"]
mod built_tests;
#[path = "built_walk.rs"]
mod built_walk;

/// Those that are changed in the block editor.
#[path = "made_block_tests.rs"]
mod made_block_tests;
/// Blocks of one's own.
#[path = "own_block_tests.rs"]
pub mod own_block_tests;

/// Drives that are stored by themselves.
#[path = "hunting_tests.rs"]
mod hunting_tests;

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
            ready
                && a.is_idle()
                && !a.app.host.shell().session().is_busy()
                && !a.app.is_making_a_block()
        });
    }

    pub(super) fn call(&self, name: &str, params: Json) -> Json {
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
        for v in &mut self.app.source_views {
            v.open_track(track);
        }
        self.rest();
    }

    /// Drives with the gas held for so many steps after the "go", and keeps it.
    fn drive(&mut self, steps: usize) {
        self.call("drive.start", json!({}));
        self.turn_until("the wheel", |a| {
            a.app.host.studio().read().drive.wheel().is_some()
        });
        self.call("drive.hold", json!({ "accelerate": true }));
        self.call("drive.step", json!({ "steps": 181 + steps }));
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
        self.press(&format!("Ghosts and lines ({all})"));
        self.turns(3);
    }

    fn undo_key(&mut self) {
        self.call("edit.undo", json!({}));
        self.rest();
    }

    /// By its buttons, with the question.
    pub(super) fn empty_the_bin(&mut self) {
        self.app.act(&pages::Act::OpenBin, &self.w.ctx);
        self.turns(2);
        self.press("Empty the bin…");
        self.turns(2);
        let sees = |a: &Self, t: &str| a.w.places.iter().any(|p| p.0 == t);
        let one = "Delete it for good";
        let many = "Delete them for good";
        self.press(if sees(self, one) { one } else { many });
        self.rest();
    }

    fn go_to_library(&mut self) {
        self.app.desk.notices.clear();
        self.frames(1);
        self.visit("Library");
        self.turns(3);
    }

    /// The Library page, if there is one: without the game and with nothing kept there is only the start page, which has the messages, too.
    fn go_to_library_or_stay(&mut self) {
        self.app.desk.page = Page::Library;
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
    assert!(
        item.ghost
            .as_ref()
            .is_some_and(|g| g.track.is_some() && g.time == 0)
    );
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
    a.app.remove(&thing);
    a.rest();
    assert_eq!((a.items().len(), a.on_track().len()), (1, 1));
    a.go_to_library();
    a.app.desk.notices.clear();
    a.undo_key();
    assert_eq!((a.items().len(), a.on_track().len()), (2, 2));
    let sunday = |a: &App| a.items().into_iter().find(|i| i.name == "Sunday");
    let stored = sunday(&a)
        .expect("stored again")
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
                a.app.remove(&pages::Thing::Stored(id));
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
        if locked {
            // Two actions: the way back for both is in the bin.
            a.says("\"Drive 2\" is in the recycle bin.");
            a.press("Open the recycle bin");
            a.turns(2);
            a.press("Put all back");
            a.rest();
            a.app.desk.page = Page::Views;
            a.app.desk.notices.clear();
        } else {
            a.says("2 ghosts are in the recycle bin.");
            a.press("Undo");
        }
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
        // As they were set: each a step earlier than the one before.
        again.sort_by_key(|l| std::cmp::Reverse(l.offset_steps));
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
    a.app.remove(&pages::Thing::Stored(id));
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
    a.says("How your ghosts look could not be stored just now.");
    assert!(a.items()[0].look.is_none());
    a.app.desk.notices.clear();
    a.app.desk.links.try_looks_now();
    a.rest();
    assert!(!a.w.text.contains("could not be stored"), "only once");
    fails(None);
    a.app.desk.links.try_looks_now();
    a.rest();
    assert_eq!(a.items()[0].look, Some(json!({ "skin": 7 })));
}

/// Looks that wait to be stored are asked about like drives, and outlive the game.
#[test]
#[ignore = "needs TMDS_ROM"]
fn looks_that_wait_are_asked_about() {
    // Stored while the game is closed, or only when it is open again.
    for before_the_game in [true, false] {
        let memory = Memory::default();
        let mut a = with_game(&memory);
        a.drive(120);
        let none = Vec::<String>::new();
        assert_eq!(a.app.host.unsaved(), none);
        let fails = |to| memory.0.lock().expect("the memory").on_forget = to;
        fails(Some(Trouble::Refused));
        let paint = |a: &App, skin: Json| {
            a.call("ghosts.set", json!({ "ghosts": "g1", "skin": skin }));
        };
        paint(&a, 7.into());
        a.rest();
        assert_eq!(a.app.host.unsaved(), ["how your ghosts look"]);
        // As it was: there is nothing to be stored any more.
        paint(&a, Json::Null);
        a.app.desk.links.try_looks_now();
        a.rest();
        assert_eq!(a.app.host.unsaved(), none);
        paint(&a, 8.into());
        a.rest();
        a.app.act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx);
        a.rest();
        assert!(a.app.desk.game.is_none(), "they stay, so nobody is asked");
        assert_eq!(a.app.host.unsaved(), ["how your ghosts look"]);
        fails(None);
        a.app.desk.library.load();
        if before_the_game {
            a.app.desk.links.try_looks_now();
            a.rest();
            let look = a.items()[0].look.clone();
            assert_eq!(look, Some(json!({ "skin": 8 })), "without the game");
            assert_eq!(a.app.host.unsaved(), none);
        }
        a.app.show_game(Rc::new(rom()));
        a.app.desk.page = Page::Views;
        a.rest();
        let n = a.on_track()[0].0;
        let skin = a.app.host.studio().read().look_of(n).skin;
        assert_eq!(skin, Some(8), "{before_the_game}");
        a.app.desk.links.try_looks_now();
        a.rest();
        assert_eq!(a.items()[0].look, Some(json!({ "skin": 8 })));
        assert_eq!(a.app.host.unsaved(), none);
    }
}

/// Ghosts that are only open look as before when their game is opened again, also those that nobody drove here.
#[test]
#[ignore = "needs TMDS_ROM"]
fn an_open_ghosts_looks_outlive_the_game() {
    let dir = Folder::new("open-looks");
    let mut a = without_the_box(&Memory::default());
    a.open(&dir.file("Theirs.ghost", &medal("sta/practice/0", Medal::Gold)));
    a.rest();
    assert_eq!((a.on_track().len(), a.items().len()), (1, 0));
    let set = json!({ "ghosts": "own", "skin": 7, "tags": ["wet"], "offset_steps": 12 });
    a.call("ghosts.set", set);
    a.rest();
    let look = |a: &App| {
        let n = a.on_track()[0].0;
        a.app.host.studio().read().look_of(n)
    };
    let was = look(&a);
    assert_eq!(was.skin, Some(7));
    let again = |a: &mut App| {
        a.app.host.drives_may_go = true;
        a.app.act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx);
        a.rest();
        a.app.show_game(Rc::new(rom()));
        a.app.desk.page = Page::Views;
        a.rest();
    };
    again(&mut a);
    assert_eq!((a.on_track().len(), look(&a)), (1, was));
    // Taken back they stay taken back.
    let usual = json!({ "ghosts": "own", "skin": null, "tags": null, "offset_steps": null });
    a.call("ghosts.set", usual);
    a.rest();
    again(&mut a);
    assert_eq!(look(&a), Default::default());
}

/// A copy is in no library. It is named once the ghost that it was made of is gone from there.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_last_copy_is_asked_about() {
    let none = Vec::<String>::new();
    let mut a = with_game(&Memory::default());
    a.drive(90);
    a.call("ghosts.duplicate", json!({ "ghosts": "g1" }));
    a.rest();
    assert_eq!(a.app.host.unsaved(), none);
    a.call("ghosts.remove", json!({ "ghosts": "g1" }));
    a.rest();
    assert!(a.items().is_empty());
    // It is in the recycle bin: nothing is lost before that is emptied.
    assert_eq!(a.app.host.unsaved(), none);
    a.empty_the_bin();
    a.app.desk.page = Page::Views;
    a.rest();
    assert_eq!(a.app.host.unsaved(), ["Drive 1, copy"]);
    // It comes back with the game, and the library has not taken it.
    a.app.host.drives_may_go = true;
    a.app.act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx);
    a.rest();
    assert_eq!(a.app.host.unsaved(), ["Drive 1, copy"]);
    a.app.show_game(Rc::new(rom()));
    a.app.desk.page = Page::Views;
    a.rest();
    assert_eq!(a.names_there(), ["Drive 1, copy"]);
    assert_eq!(a.app.host.unsaved(), ["Drive 1, copy"]);
    // Whoever has the same drive as a file loses nothing.
    let file = a.app.host.studio().read().file_of(2).expect("a file");
    let hash = sha1_smol::Sha1::from(&file[..]).digest().to_string();
    a.app.desk.links.have_files.insert(hash);
    a.turns(2);
    assert_eq!(a.app.host.unsaved(), none);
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
    a.app.remove(&pages::Thing::Stored(id));
    a.rest();
    assert!(a.items().is_empty() && a.on_track().is_empty());
    a.says("\"Drive 1\" is in the recycle bin.");
    a.press("Undo");
    a.rest();
    a.says("\"Drive 1\" is back.");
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
    a.press("Move to the bin");
    a.rest();
    assert!(a.items().is_empty() && a.on_track().is_empty());
    a.says("\"Drive 1\" is in the recycle bin.");
    a.undo_key();
    assert!(!a.w.text.contains("is in the recycle bin"), "it is not");
    assert_eq!(
        (a.names_kept(), a.names_there()),
        (vec!["Drive 1".into()], vec!["Drive 1".into()])
    );
    // After something else has been done, too, and it is the same one.
    a.call("ghosts.set", json!({ "ghosts": "silver", "shown": true }));
    let id = a.items()[0].id.clone();
    a.app.desk.notices.clear();
    a.app.remove(&pages::Thing::Stored(id));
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
        // What a browser goes by before the page is left: what is in the recycle bin is not lost.
        let lost = ["Drive 3", "Drive 2", "Drive 1"].map(String::from);
        let none = Vec::<String>::new();
        assert_eq!(a.unsaved(), if is_kept { none } else { lost.to_vec() });
        assert_eq!(a.w.text.contains("In the recycle bin."), is_kept);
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
        a.app.act(&pages::Act::Remove(pages::Thing::Game), &a.w.ctx);
        a.turns(2);
        if !is_kept {
            a.says("not stored on this device");
            a.press("Forget anyway");
        }
        a.rest();
        assert!(a.app.desk.game.is_none());
        let is_safe = a.app.host.shell().session().unsaved().is_empty();
        assert_eq!(is_safe, is_kept);
        a.app.show_game(Rc::new(rom()));
        a.app.desk.page = Page::Views;
        a.rest();
        a.press("Bring it back");
        a.rest();
        assert_eq!(a.names_there().len(), 3);

        // Until somebody lets it go.
        a.app.desk.notices.clear();
        a.undo_key();
        let before = a.unsaved().len();
        a.press(if is_kept { "OK" } else { "Let it go" });
        a.turns(2);
        assert_eq!(a.unsaved().len(), if is_kept { 0 } else { before - 1 });
        assert!(!a.w.text.contains("was undone"));
    }
}

/// Ghosts that were moved to the bin or closed one after the other all come back, whatever has been done in between.
#[test]
#[ignore = "needs TMDS_ROM"]
fn ghosts_that_go_have_one_message() {
    let dir = Folder::new("gone-ghosts");
    let bin = |a: &mut App, n: usize| {
        for _ in 0..n {
            let id = a.items()[0].id.clone();
            a.app.remove(&pages::Thing::Stored(id));
            a.rest();
        }
    };
    let memory = Memory::default();
    let mut a = with_game(&memory);
    for i in 0..3 {
        a.drive(80 + i);
    }
    let all = ["Drive 1", "Drive 2", "Drive 3"];
    bin(&mut a, 2);
    // One after the other are two actions. The message is about the last one, and shows the way to the others.
    a.says("\"Drive 2\" is in the recycle bin.");
    assert!(a.sees("Open the recycle bin") && !a.w.text.contains("\"Drive 1\""));
    assert_eq!(
        (a.names_kept(), a.names_there()),
        (vec!["Drive 3".into()], vec!["Drive 3".into()])
    );
    // Something new begins, and the message goes. They are in the bin all the same.
    a.drop_files(&[dir.file("Dunes.bin", &medal("des/easy/1", Medal::Gold))]);
    a.rest();
    assert!(!a.w.text.contains("in the recycle bin."));
    a.app.act(&pages::Act::OpenBin, &a.w.ctx);
    a.turns(2);
    a.press("Put all back");
    a.rest();
    a.says("2 ghosts are back.");
    a.app.desk.page = Page::Views;
    a.turns(2);
    assert_eq!(a.names_there(), all, "with their numbers, so in this order");
    assert_eq!(a.names_kept(), ["Drive 1", "Drive 2", "Drive 3", "Dunes"]);
    assert_eq!(a.unsaved(), Vec::<String>::new());

    // One comes back in another way: the message has the other one, and nothing is there twice.
    a.app.desk.notices.clear();
    let first = a.items()[0].name.clone();
    let file = |a: &App, name: &str| {
        let number = a.on_track().into_iter().find(|g| g.1 == name);
        a.app.host.studio().read().file_of(number?.0)
    };
    let bytes = file(&a, &first).expect("on this track");
    a.call("ghosts.remove", json!({ "ghosts": ["g1", "g2"] }));
    a.rest();
    a.says("2 ghosts are in the recycle bin.");
    // As a file, without the window having begun something new.
    a.app
        .loader
        .load_path(&a.w.ctx, dir.file("again.ghost", &bytes));
    a.rest();
    a.says("\"Drive 2\" is in the recycle bin.");
    assert!(!a.w.text.contains("2 ghosts are"));
    a.app.desk.notices.retain(|n| n.text.contains("Drive 2"));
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
    a.says("Closed. It was not stored.");
    close(&mut a);
    a.says("2 ghosts are closed. They were not stored.");
    bin(&mut a, 1);
    a.says("\"Drive 1\" is in the recycle bin.");
    a.says("2 ghosts are closed. They were not stored.");
    assert!(a.on_track().is_empty() && a.items().is_empty());
    for _ in 0..2 {
        a.press("Undo");
        a.rest();
    }
    let mut there = a.names_there();
    there.sort();
    assert_eq!(there, all);
    assert_eq!(
        (a.names_kept(), a.unsaved()),
        (
            vec!["Drive 1".into()],
            vec!["Drive 2".into(), "Drive 3".into()]
        )
    );
}

/// With the box unticked and the game only open, so that it can be closed.
fn without_the_box(memory: &Memory) -> App {
    let mut a = App::with([1280, 1000], Box::new(memory.clone()));
    a.load();
    a.app.desk.library.choose(false);
    a.load();
    a.open(&rom_path());
    a.rest();
    a.app.desk.notices.clear();
    a
}

/// A drive that is only open, closed in the library and brought back while another track is open: it is on no track, and still nobody loses it
/// without a question.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_drive_that_is_only_open_is_asked_about() {
    let none = Vec::<String>::new();
    for with_game in [true, false] {
        let mut a = without_the_box(&Memory::default());
        a.drive(90);
        assert_eq!(a.app.host.unsaved(), ["Drive 1"]);
        a.go_to_library();
        let id = a.app.desk.ghosts[0].id();
        let close = pages::Act::Close(pages::Thing::Ghost(id));
        a.app.act(&close, &a.w.ctx);
        a.rest();
        assert_eq!(a.app.host.unsaved(), none, "the person has let it go");
        if with_game {
            a.track("sta/easy/3");
        } else {
            a.app.act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx);
        }
        a.rest();
        a.go_to_library_or_stay();
        a.press("Undo");
        a.rest();
        assert_eq!(a.app.host.unsaved(), ["Drive 1"], "game: {with_game}");
        // It is named before everything is forgotten, and not when only the game is closed.
        a.app.act(&pages::Act::ForgetEverything, &a.w.ctx);
        a.turns(2);
        a.says("Drive 1 is not stored on this device. It goes for good.");
        assert_eq!(a.app.desk.ghosts.len(), 1);
        // Whoever has it as a file loses nothing.
        let hash = a.app.desk.ghosts[0].held.file.sha1.clone();
        a.app.desk.links.have_files.insert(hash.clone());
        a.turns(2);
        assert_eq!(a.app.host.unsaved(), none);
        a.app.desk.links.have_files.remove(&hash);
        a.turns(2);
        assert_eq!(a.app.host.unsaved(), ["Drive 1"]);
        if with_game {
            // On its own track it is the session's again, and counted once.
            a.track("sta/practice/0");
            assert_eq!(a.app.host.unsaved(), ["Drive 1"]);
            assert_eq!(a.names_there(), ["Drive 1"]);
            a.track("sta/easy/3");
        }
        // Kept, or saved as a file, it needs no question.
        let file = a.app.desk.ghosts[0].held.file.sha1.clone();
        if with_game {
            a.app.desk.links.have_files.insert(file);
        } else {
            let id = a.app.desk.ghosts[0].id();
            a.app
                .act(&pages::Act::Keep(pages::Thing::Ghost(id)), &a.w.ctx);
        }
        a.rest();
        assert_eq!(a.app.host.unsaved(), none);
    }
}

/// "Watch" begins where the race does for this person: with the countdown, if they have chosen that.
#[test]
#[ignore = "needs TMDS_ROM"]
fn watching_begins_with_the_countdown() {
    for countdown in [false, true] {
        let mut a = with_game(&Memory::default());
        a.drive(90);
        a.call("playback.set", json!({ "countdown": countdown }));
        a.go_to_library();
        a.press("Watch");
        let patience = Patience::new();
        let begun = loop {
            a.turns(1);
            let t = a.app.host.studio().read().stage.transport.clone();
            if t.playing {
                break t.ticks();
            }
            patience.check("the race");
        };
        let is_before = begun < 0.0;
        assert_eq!(is_before, countdown, "{begun}");
    }
}

/// What is done in the library with the game closed is done to the drive that waits for it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_library_reaches_drives_that_wait() {
    let closed = || {
        let mut a = without_the_box(&Memory::default());
        a.drive(90);
        a.app.host.drives_may_go = true;
        a.app.act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx);
        a.rest();
        assert!(a.app.desk.game.is_none());
        a.go_to_library();
        a
    };
    let waits = |a: &App| a.app.host.shell().session().unsaved();
    let again = |a: &mut App| {
        a.app.show_game(Rc::new(rom()));
        a.app.desk.page = Page::Views;
        a.rest();
        a.on_track()
    };
    let drive_1 = [(1, "Drive 1".to_owned(), true)];
    let none = Vec::<String>::new();

    let mut a = closed();
    assert_eq!(waits(&a), ["Drive 1"]);
    a.press("Keep it");
    a.rest();
    assert_eq!(
        (a.names_kept(), waits(&a)),
        (vec!["Drive 1".into()], none.clone())
    );
    assert_eq!(
        (again(&mut a), a.names_kept().len()),
        (drive_1.to_vec(), 1),
        "once"
    );
    assert_eq!(waits(&a), none);

    // Kept, and moved to the bin: it does not come back either, unless by Undo.
    for comes_back in [false, true] {
        let mut a = closed();
        a.press("Keep it");
        a.rest();
        a.press("Move to the bin");
        a.rest();
        a.says("\"Drive 1\" is in the recycle bin.");
        assert_eq!(waits(&a), none);
        if comes_back {
            a.press("Undo");
            a.rest();
            assert_eq!((again(&mut a), a.names_kept().len()), (drive_1.to_vec(), 1));
        } else {
            assert!(again(&mut a).is_empty() && a.items().is_empty());
        }
    }

    // Closed there.
    let mut a = closed();
    a.press("Close");
    a.rest();
    a.says("Closed. It was not stored.");
    assert_eq!(waits(&a), none);
    a.press("Undo");
    a.rest();
    assert_eq!(waits(&a), ["Drive 1"], "it is only here again");
    // Nothing was left in the library, so the start page has come.
    a.go_to_library();
    a.press("Close");
    a.rest();
    assert!(again(&mut a).is_empty());
    let mut a = closed();
    a.press("Close");
    a.rest();
    a.press("Undo");
    assert_eq!(again(&mut a), drive_1);
    assert_eq!(waits(&a), ["Drive 1"]);
    // The game comes at once, without a frame between.
    let mut a = closed();
    let id = a.app.desk.ghosts[0].id();
    a.app
        .act(&pages::Act::Close(pages::Thing::Ghost(id)), &a.w.ctx);
    assert!(again(&mut a).is_empty());
}

/// An undone drive that comes as a file is there once, and nobody speaks of it any more.
#[test]
#[ignore = "needs TMDS_ROM"]
fn an_undone_drive_comes_as_a_file() {
    let dir = Folder::new("undone-file");
    for (as_library, elsewhere) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut a = with_game(&Memory::default());
        a.drive(90);
        let file = if as_library {
            a.go_to_library();
            a.press("Export my library\u{2026}");
            a.turns(2);
            a.press("Save the file\u{2026}");
            a.rest();
            let (_, zip) = a.app.desk.saver.saved.pop().expect("a file");
            a.app.desk.page = Page::Views;
            dir.file("all.zip", &zip)
        } else {
            let bytes = a.app.host.studio().read().file_of(1).expect("a file");
            dir.file("Mine.ghost", &bytes)
        };
        a.undo_key();
        a.says("Drive 1 was undone. In the recycle bin.");
        if elsewhere {
            a.track("des/easy/1");
        }
        a.open(&file);
        a.rest();
        assert!(!a.w.text.contains("was undone"), "{as_library} {elsewhere}");
        assert!(a.app.host.studio().read().undone.is_empty());
        assert_eq!(a.unsaved(), Vec::<String>::new());
        a.track("sta/practice/0");
        assert_eq!((a.on_track().len(), a.names_kept().len()), (1, 1));
    }
}

/// Undone drives are spoken of wherever somebody is, once.
#[test]
#[ignore = "needs TMDS_ROM"]
fn undone_drives_are_named_everywhere() {
    let mut a = with_game(&Memory::default());
    a.drive(90);
    let said = |a: &App| a.w.text.matches("was undone.").count();
    a.undo_key();
    assert_eq!(said(&a), 1, "under the picture");
    for (track, can_drive) in [("puz/easy/0", true), ("tracks/prebuild0", false)] {
        a.track(track);
        assert_eq!(a.app.host.studio().read().race.is_some(), can_drive);
        a.says("Drive 1 (Stadium A1) was undone.");
        assert_eq!(said(&a), 1);
    }
    a.press("Bring it back");
    a.rest();
    assert_eq!((said(&a), a.names_kept()), (0, vec!["Drive 1".into()]));
    a.undo_key();
    a.track("sta/practice/0");
    for page in ["Cars", "Library"] {
        a.visit(page);
        a.turns(2);
        assert_eq!(said(&a), 1, "{page}");
    }
    // Without the game it cannot come back, and the bar says what it takes.
    a.app.host.drives_may_go = true;
    a.app.act(&pages::Act::Remove(pages::Thing::Game), &a.w.ctx);
    a.rest();
    assert_eq!(said(&a), 1);
    a.says("Bring it back: add your game first.");
    assert!(!a.w.places.iter().any(|(t, _)| t == "Bring it back"));
    a.app.desk.notices.clear();
    a.turns(1);
    a.press("OK");
    a.turns(2);
    assert_eq!(said(&a), 0);
    assert!(!a.app.host.shell().session().has_unsaved());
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
    a.app.act(&pages::Act::Remove(pages::Thing::Game), &a.w.ctx);
    a.rest();
    assert!(a.app.desk.game.is_none() && a.unsaved().is_empty());
    assert!(a.app.host.shell().session().has_unsaved());
    a.app.act(&pages::Act::ForgetEverything, &a.w.ctx);
    a.turns(2);
    a.says("Drive 1 is not stored on this device. It goes for good.");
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
    assert!(closes(&mut a), "it is stored");
    a.undo_key();
    assert!(closes(&mut a), "it is in the recycle bin");
    a.press("Bring it back");
    a.rest();
    assert!(closes(&mut a));
    a.app.desk.library.choose(false);
    a.rest();
    a.drive(80);
    for _ in 0..2 {
        assert!(!closes(&mut a), "however often");
    }
    a.says("Drive 2 is not stored on this device.");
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
    a.says("Drive 1 is a ghost now, and not stored on this device.");
    assert_eq!(a.unsaved(), ["Drive 1"]);
    a.go_to_library();
    a.says("not stored");
    a.app.act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx);
    a.turns(2);
    a.says("Drive 1 is not stored on this device.");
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
    assert!(a.app.desk.notices.is_empty(), "said once");
    // It is in the recycle bin, whatever the box says: there is nothing to warn of.
    a.says("Drive 1 is in the recycle bin.");
    assert_eq!(a.unsaved(), Vec::<String>::new());
    a.press("Put it back");
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1"]);
    a.press("Don't keep it");
    a.rest();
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
        a.says("not stored on this device");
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

/// Another window has moved it to the bin: here it stays, but nobody says that it is kept. And what another window keeps comes here.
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
    b.app.remove(&pages::Thing::Stored(id));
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
    let stored = |a: &App| a.app.host.studio().read().stored(1);
    assert_eq!(stored(&a), Some(Stored::Binned));
    assert_eq!(a.unsaved(), Vec::<String>::new(), "it is not lost");
    // The bin is emptied there: from now on it is only here.
    b.empty_the_bin();
    a.comes_back();
    a.rest();
    assert_eq!(stored(&a), Some(Stored::Open { can: true }));
    assert_eq!(
        (a.names_there().len(), a.unsaved()),
        (2, vec!["Drive 1".into()])
    );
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
    a.says("Your ghost is stored on this device. It fits Stadium A1.");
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
    a.press("Watch");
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
    a.press("Watch");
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
    a.says("It fits none of the game's races, platform tracks and puzzles");
    assert!(!a.sees("Watch"));
}

/// The tries of a training: onto the open track if it is theirs, else with a button that opens it. They are there again whenever it is, until they are taken off.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_training_finds_its_track() {
    let dir = Folder::new("training-on-track");
    let mut a = with_game(&Memory::default());
    let crowds = |a: &App| -> Vec<String> {
        let studio = a.app.host.studio();
        let s = studio.read();
        s.crowds().iter().map(|c| c.name.to_string()).collect()
    };
    let pack_of = |a: &App, tries: u32| {
        let world = a.app.host.shell().world(0).expect("its ground");
        tmds_session::made_up::pack_file(&world, tries)
    };
    let here = pack_of(&a, 12);
    a.open(&dir.file("Here.ghostpack", &here));
    a.rest();
    a.says("This training has 12 tries on the open track.");
    assert!(!a.sees("Watch them"));
    assert_eq!(crowds(&a), ["Made up"]);
    // The same file twice is one training.
    a.open(&dir.file("Again.ghostpack", &here));
    a.rest();
    assert_eq!(crowds(&a), ["Made up"]);

    a.track("des/easy/1");
    assert!(crowds(&a).is_empty(), "it is of another track");
    let there = pack_of(&a, 8);
    a.track("sta/practice/0");
    assert_eq!(crowds(&a), ["Made up"], "it is there again");
    a.app.desk.notices.clear();
    a.open(&dir.file("There.ghostpack", &there));
    a.rest();
    a.says("This training has 8 tries on Desert B2.");
    assert_eq!(
        a.open_race(),
        "sta/practice/0",
        "nobody is taken elsewhere unasked"
    );
    a.press("Watch them");
    a.rest();
    assert_eq!(a.open_race(), "des/easy/1");
    assert_eq!(crowds(&a).len(), 1);

    // Off this track is off for good.
    let number = a.app.host.studio().read().crowds()[0].number;
    a.call("crowds.remove", json!({ "crowd": number }));
    a.rest();
    a.track("sta/practice/0");
    a.track("des/easy/1");
    assert!(crowds(&a).is_empty());

    // On one that somebody has built: it is known by its layout, and one click away as well.
    a.track("sta/practice/2");
    a.call("build.copy", json!({ "of": "sta/practice/2" }));
    a.rest();
    let built = {
        let session = a.app.host.shell().session();
        let s = session.state();
        let (number, track) = s.doc.all_built().last().expect("the copy");
        let record = s.building.record(number).expect("its record");
        s.building.kit().expect("the game").source(track, record)
    };
    let own = |a: &mut App| {
        for v in &mut a.app.source_views {
            v.open_track(built);
        }
        a.rest();
        assert_eq!(a.open_race(), built.name());
    };
    own(&mut a);
    let on_it = pack_of(&a, 6);
    a.track("sta/practice/0");
    a.app.desk.notices.clear();
    a.open(&dir.file("Own.ghostpack", &on_it));
    a.rest();
    a.says("This training has 6 tries on ");
    assert!(!a.w.text.contains("is not in your game"));
    a.press("Watch them");
    a.rest();
    assert_eq!((a.open_race(), crowds(&a).len()), (built.name(), 1));
    // From its row in the library, too.
    a.track("sta/practice/0");
    let stored = a.app.desk.library.index().expect("a list").kept();
    let hash = sha1_smol::Sha1::from(&on_it).digest().to_string();
    let id = stored
        .filter(|i| i.file == hash)
        .map(|i| i.id.clone())
        .next()
        .expect("it is stored");
    a.app
        .act(&pages::Act::Show(pages::Thing::Stored(id)), &a.w.ctx);
    a.rest();
    assert_eq!(a.open_race(), built.name());

    // Of a track that the game doesn't have.
    a.track("des/easy/1");
    let made_up = tmds_session::made_up::ground();
    let elsewhere = tmds_session::made_up::pack_file(&made_up, 5);
    a.app.desk.notices.clear();
    a.open(&dir.file("Elsewhere.ghostpack", &elsewhere));
    a.rest();
    a.says("This training has 5 tries on a track that is not in your game.");
    assert!(!a.sees("Watch them") && crowds(&a).is_empty());
}

/// A drive on a platform track is known elsewhere by its fingerprint: the game has no ghost there to compare it with.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_platform_drive_as_a_file_elsewhere() {
    let dir = Folder::new("platform");
    let mut a = with_game(&Memory::default());
    a.track("pla/medium/1");
    a.drive(240);
    let file = a.app.host.studio().read().file_of(1).expect("a file");
    let memory = Memory::default();
    let mut b = with_game(&memory);
    b.track("ral/hard/2");
    b.open(&dir.file("Anna.ghost", &file));
    b.rest();
    b.says("It was driven on Platform C2.");
    b.press("Watch");
    b.rest();
    let there = ("pla/medium/1", Some("Anna"));
    assert_eq!((b.open_race().as_str(), b.watched().as_deref()), there);
    // It is kept there, and nowhere else.
    drop(b);
    let mut b = with_game(&memory);
    b.track("pla/medium/0");
    assert!(b.on_track().is_empty());
    b.track("pla/medium/1");
    assert_eq!(b.names_there(), ["Anna"]);
}

/// The same with a puzzle: its drives are there the next time, and as a file elsewhere.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_drive_on_a_puzzle_is_there_the_next_time() {
    let dir = Folder::new("puzzle");
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.track("puz/practice/1");
    a.drive(240);
    let file = a.app.host.studio().read().file_of(1).expect("a file");
    a.go_to_library();
    a.says("Puzzle A2");
    drop(a);
    let mut a = with_game(&memory);
    a.track("puz/practice/0");
    assert!(a.on_track().is_empty());
    a.track("puz/practice/1");
    assert_eq!(a.names_there(), ["Drive 1"]);
    let mut b = with_game(&Memory::default());
    b.open(&dir.file("Anna.ghost", &file));
    b.rest();
    b.says("It was driven on Puzzle A2.");
    b.press("Watch");
    b.rest();
    let there = ("puz/practice/1", Some("Anna"));
    assert_eq!((b.open_race().as_str(), b.watched().as_deref()), there);
    // There are no medals beside it.
    b.press("Ghosts and lines (1)");
    b.turns(3);
    b.says("Checked: its buttons give exactly this drive.");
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
    b.says("Your ghost is stored on this device. It was driven on Stadium A1.");
    b.press("Watch");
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

/// What the person has chosen for themselves, as the session tells it.
fn chosen(a: &App) -> Choices {
    a.app.host.shell().session().choices()
}

fn stored(memory: &Memory) -> Option<Json> {
    let settings = memory.0.lock().expect("the memory").settings.clone();
    settings.map(|s| serde_json::from_slice(&s).expect("JSON"))
}

/// Some of everything that is remembered.
fn choose_some(a: &mut App) {
    a.call("drive.set_keys", json!({ "does": "horn", "keys": ["Q"] }));
    a.call("playback.set", json!({ "smooth": true, "countdown": true }));
    a.call("sound.set", json!({ "on": true, "volume": 0.25 }));
    a.call(
        "effects.set",
        json!({ "horn": { "whose": "all" }, "start_lamps": { "on": false } }),
    );
    a.call(
        "lines.set",
        json!({ "shown": true, "width": 5.0, "colour": { "by": "speed" } }),
    );
    a.rest();
}

const SMALL: [u32; 2] = [1280, 800];

/// Choices are there the next time, in other windows, and with the game closed and opened. They need no game.
#[test]
fn choices_are_there_the_next_time() {
    let memory = Memory::default();
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    assert!(a.app.host.studio().read().keys_last);
    assert_eq!(stored(&memory), None, "looking leaves no trace");
    choose_some(&mut a);
    let mine = chosen(&a);
    assert_eq!(mine.len(), 11, "{mine:?}");
    assert_eq!(
        stored(&memory).expect("settings")["effects"],
        json!({ "horn": { "whose": "all" }, "start_lamps": { "on": false } })
    );
    let mut b = App::with(SMALL, Box::new(memory.clone()));
    b.rest();
    assert_eq!(chosen(&b), mine);
    // It was no step of anybody.
    b.undo_key();
    assert_eq!(chosen(&b), mine);
    // Another window changes one thing. This one has changed another meanwhile, and both stay.
    b.call("sound.set", json!({ "volume": 0.5 }));
    b.call("lines.set", json!({ "shown": false }));
    b.rest();
    a.call("playback.set", json!({ "smooth": false }));
    a.rest();
    a.comes_back();
    a.rest();
    b.comes_back();
    b.rest();
    let mut both = mine;
    both.insert("sound.volume".into(), json!(0.5));
    both.remove("lines.shown");
    both.remove("smooth");
    assert_eq!((&chosen(&a), &chosen(&b)), (&both, &both));
    drop((a, b));
    let mut c = App::with(SMALL, Box::new(memory));
    c.rest();
    assert_eq!(chosen(&c), both);
}

/// With the box unticked nothing of it is stored, and what was goes; in the window it counts until that is closed. Ticked again, it is all there.
#[test]
fn choices_need_the_box() {
    let memory = Memory::default();
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    choose_some(&mut a);
    let mine = chosen(&a);
    let mut there = App::with(SMALL, Box::new(memory.clone()));
    there.rest();
    a.app.desk.library.choose(false);
    a.rest();
    there.comes_back();
    there.rest();
    assert!(!there.app.desk.library.keeps());
    assert_eq!(
        chosen(&there),
        mine,
        "nobody has switched anything off here"
    );
    let only_the_box = json!({ "format": "tmds-settings", "keep": false, "version": 1 });
    assert_eq!(stored(&memory), Some(only_the_box.clone()));
    assert_eq!(chosen(&a), mine, "it still counts here");
    assert!(!a.app.host.studio().read().keys_last);
    a.call("sound.set", json!({ "volume": 0.9 }));
    a.rest();
    assert_eq!(stored(&memory), Some(only_the_box));
    let mut b = App::with(SMALL, Box::new(memory.clone()));
    b.rest();
    assert_eq!(chosen(&b), Choices::new());
    // Another window without the box does not switch anything off here.
    a.comes_back();
    a.rest();
    assert_eq!(chosen(&a).len(), mine.len());
    a.app.desk.library.choose(true);
    a.rest();
    assert!(a.app.host.studio().read().keys_last);
    b.comes_back();
    b.rest();
    assert_eq!(chosen(&b), chosen(&a));
    assert_eq!(chosen(&b)["sound.volume"], json!(0.9));
}

/// "Forget everything" sets them back, here and in every other window, and only the box is left.
#[test]
fn forgetting_everything_takes_the_choices() {
    let memory = Memory::default();
    // One of a view, too, which waits for its game.
    put(
        &memory,
        &json!({ "format": "tmds-settings", "version": 1, "tracks": { "markers": false } }),
    );
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    a.app.desk.library.choose(true);
    choose_some(&mut a);
    assert_eq!(
        stored(&memory).expect("settings")["tracks"],
        json!({ "markers": false })
    );
    let mut b = App::with(SMALL, Box::new(memory.clone()));
    b.rest();
    assert_eq!(chosen(&b), chosen(&a));
    let dir = Folder::new("forgotten-choices");
    a.open(&dir.file("Summer.sav", &super::flow_tests::with_tracks(&["ONE"])));
    a.rest();
    a.go_to_library();
    a.click("Forget everything…");
    a.turns(2);
    a.says("Forget 1 save, and close everything? Your settings are as in the beginning then.");
    a.click("Yes, forget everything");
    a.rest();
    a.says("Everything is forgotten.");
    assert_eq!(chosen(&a), Choices::new());
    assert_eq!(
        stored(&memory),
        Some(json!({ "format": "tmds-settings", "keep": true, "version": 1 }))
    );
    b.comes_back();
    b.rest();
    assert_eq!(chosen(&b), Choices::new());
    // Nothing of it comes back.
    a.rest();
    assert_eq!(
        stored(&memory)
            .expect("the box")
            .as_object()
            .map(|o| o.len()),
        Some(3)
    );
}

/// Who had chosen "Signals only" before there was music hears none now, not even when an engine is switched on again. Everybody else hears it.
#[test]
fn signals_only_from_another_time_has_no_music() {
    let off = json!({ "on": false });
    let old = json!({
        "engine": off, "nearest_engine": off, "skid": off, "crash": off, "horn": off, "boost_sound": off
    });
    let music = |a: &App| {
        let session = a.app.host.shell().session();
        session.state().doc.effect(tmds_session::Effect::Music).on
    };
    for (effects, is_heard) in [(old, false), (json!({ "engine": off }), true)] {
        let memory = Memory::default();
        put(
            &memory,
            &json!({ "format": "tmds-settings", "version": 1, "sound": { "on": true }, "effects": effects }),
        );
        let mut a = App::with(SMALL, Box::new(memory.clone()));
        a.rest();
        assert_eq!(music(&a), is_heard);
        let now = stored(&memory).expect("settings");
        let told = (!is_heard).then_some(json!({ "on": false }));
        assert_eq!(now["effects"].get("music"), told.as_ref(), "kept for later");
        a.call("effects.set", json!({ "engine": { "on": true } }));
        a.rest();
        let mut b = App::with(SMALL, Box::new(memory));
        b.rest();
        assert_eq!((music(&a), music(&b)), (is_heard, is_heard));
    }
}

/// What is damaged or not known is left out without a word, and stays where it is, until somebody chooses just that.
#[test]
fn choices_of_a_newer_version_stay() {
    let memory = Memory::default();
    let there = json!({
        "format": "tmds-settings", "version": 3, "theme": "night",
        "keys": { "horn": ["Q"], "left": 7, "jump": ["J"] },
        "smooth": "very", "countdown": true,
        "sound": { "on": true, "volume": 11, "music": 0.5 },
        "effects": { "horn": { "on": false, "whose": "the_loudest" }, "wind": { "on": true } },
        "lines": { "shown": true, "through": "glowing", "colour": { "by": "luck" }, "width": 2.0, "glow": 1 },
    });
    let bytes = serde_json::to_vec(&there).expect("JSON");
    memory.0.lock().expect("the memory").settings = Some(bytes);
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    let known: Vec<String> = chosen(&a).into_keys().collect();
    assert_eq!(
        known,
        [
            "countdown",
            "effects.horn.on",
            "keys.horn",
            "lines.shown",
            "lines.width",
            "lines.width_in",
            "sound.on"
        ]
    );
    assert!(a.app.desk.notices.is_empty() && a.w.problems.is_empty());
    let mut now = stored(&memory).expect("settings");
    // How a width is meant goes with it. Nothing else has been touched.
    now["lines"]
        .as_object_mut()
        .expect("lines")
        .remove("width_in");
    assert_eq!(now, there);
    a.call("lines.set", json!({ "through": "full" }));
    a.call("sound.set", json!({ "on": false }));
    a.rest();
    let mut wanted = there;
    wanted["lines"]["through"] = json!("full");
    wanted["sound"].as_object_mut().expect("sound").remove("on");
    let mut now = stored(&memory).expect("settings");
    now["lines"]
        .as_object_mut()
        .expect("lines")
        .remove("width_in");
    assert_eq!(now, wanted);
    // Settings that are no settings at all.
    for bad in ["", "{", "[1]", "\0\0"] {
        let memory = Memory::default();
        memory.0.lock().expect("the memory").settings = Some(bad.into());
        let mut a = App::with(SMALL, Box::new(memory));
        a.rest();
        assert_eq!(chosen(&a), Choices::new());
        assert!(a.app.desk.notices.is_empty(), "{bad:?}");
    }
}

/// Without a storage they last until the end, and the card says so. With one that fails they are stored with the next change.
#[test]
fn choices_without_a_storage() {
    let memory = Memory::default();
    memory.0.lock().expect("the memory").always = Some(Trouble::Refused);
    let mut a = App::with(SMALL, Box::new(memory));
    a.rest();
    assert!(!a.app.host.studio().read().keys_last);
    choose_some(&mut a);
    assert_eq!(chosen(&a).len(), 11);

    let memory = Memory::default();
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    memory.0.lock().expect("the memory").on_keep = Some(Trouble::Full);
    choose_some(&mut a);
    assert_eq!(stored(&memory), None);
    assert!(a.app.desk.notices.is_empty(), "nobody has asked for it");
    a.comes_back();
    a.rest();
    assert_eq!(chosen(&a).len(), 11, "they still count here");
    memory.0.lock().expect("the memory").on_keep = None;
    a.call("sound.set", json!({ "volume": 0.6 }));
    a.rest();
    let mut b = App::with(SMALL, Box::new(memory));
    b.rest();
    assert_eq!(chosen(&b), chosen(&a));
}

/// Somebody has clicked before the settings were read: that counts, and the rest is as it was stored.
#[test]
fn a_choice_before_the_settings_are_read() {
    let memory = Memory::default();
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    choose_some(&mut a);
    let mut mine = chosen(&a);
    drop(a);
    let gate = memory.shut();
    let mut b = App::with(SMALL, Box::new(memory.clone()));
    b.turns(3);
    assert_eq!(chosen(&b), Choices::new());
    b.call("sound.set", json!({ "volume": 1.0 }));
    b.turns(3);
    drop(gate);
    b.rest();
    mine.insert("sound.volume".into(), json!(1.0));
    assert_eq!(chosen(&b), mine);
    assert_eq!(stored(&memory).expect("settings")["sound"]["volume"], 1.0);
}

impl App {
    /// A frame in which this happens.
    fn event(&mut self, e: egui::Event) {
        let app = &mut self.app;
        self.w.frame(vec![e], |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }
}

/// Another window has stored something, and this one reads it just when somebody chooses something else here: both count.
#[test]
fn a_choice_while_the_settings_are_read() {
    let memory = Memory::default();
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    choose_some(&mut a);
    let mut b = App::with(SMALL, Box::new(memory.clone()));
    b.rest();
    b.call("sound.set", json!({ "volume": 0.5 }));
    b.call("lines.set", json!({ "shown": false }));
    b.rest();
    let gate = memory.shut();
    a.app.desk.library.load();
    a.call("sound.set", json!({ "volume": 0.9 }));
    a.turns(3);
    drop(gate);
    a.rest();
    let now = chosen(&a);
    assert_eq!(now["sound.volume"], json!(0.9));
    assert!(!now.contains_key("lines.shown"));
    b.comes_back();
    b.rest();
    assert_eq!(chosen(&b), now);
}

/// A slider that is being moved is stored when it is let go.
#[test]
fn a_slider_is_stored_when_it_is_let_go() {
    let memory = Memory::default();
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    let press = |pressed| egui::Event::PointerButton {
        pos: egui::pos2(640.0, 780.0),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    a.event(press(true));
    for v in [0.1, 0.2, 0.3] {
        a.call("sound.set", json!({ "volume": v }));
        a.turns(3);
    }
    assert_eq!(stored(&memory), None);
    a.event(press(false));
    a.rest();
    assert_eq!(stored(&memory).expect("settings")["sound"]["volume"], 0.3);
}

/// Everything in the views that can be chosen is as it was the next time, and the table in the document has all of it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_views_are_as_they_were() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    // Something else than usual, for every choice there is. A view that has not been drawn has no panels yet.
    let titles = a.titles();
    for t in &titles {
        a.shows(t);
        a.rest();
    }
    // The camera is taken with the next picture.
    a.opens_the_track();
    a.rest();
    let mut other = Choices::new();
    let words = [
        "sunset", "above", "de", "desert", "folders", "neutral", "texture", "only", "shop",
        "black", "right", "without",
    ];
    let words = words
        .into_iter()
        .chain(["message", "bronze", "us fr", "fr", "none", "sta/easy/3"])
        .chain(["ghosts", "name", "kind", "nobody"])
        .chain(["720p", "30", "small", "0123456789abcdef"]);
    let values = [
        json!(true),
        json!(false),
        json!(1.25),
        json!(3.0),
        json!(99.5),
    ]
    .into_iter()
    .chain(words.map(|w| json!(w)));
    let values: Vec<Json> = values.collect();
    let mut names = Vec::new();
    for v in &mut a.app.source_views {
        let mut s = Stays::default();
        v.choices(&mut s);
        names.extend(s.names);
    }
    let table = crate::stays_tests::table();
    for name in &names {
        assert!(
            crate::stays_tests::is_named(&table, name),
            "{name} is not in the table"
        );
        // Whatever this one can be.
        for v in &values {
            a.take(&Choices::from([(name.clone(), v.clone())]));
            if let Some(now) = a.told().get(name) {
                other.insert(name.clone(), now.clone());
                break;
            }
        }
        a.take_usual(name);
        assert!(
            other.contains_key(name),
            "nothing else than usual for {name}"
        );
    }
    a.take(&other);
    // Only the view that is shown is asked: nobody can choose anything in another one.
    for t in &titles {
        a.shows(t);
        a.rest();
    }
    let view = "Cars";
    a.shows(view);
    a.rest();
    let mut told = a.told();
    assert_eq!(told, other);
    drop(a);
    let mut b = with_game(&memory);
    assert_eq!(b.view(), view);
    for t in &titles {
        b.shows(t);
        b.rest();
        if t == "Tracks" {
            assert_eq!(b.open_race(), "sta/easy/3");
        }
    }
    told = b.told();
    assert_eq!(told, other);
    // Another game, or the same one again.
    b.app.act(&pages::Act::Close(pages::Thing::Game), &b.w.ctx);
    b.rest();
    b.open(&rom_path());
    for t in &titles {
        b.shows(t);
        b.rest();
    }
    assert_eq!(b.told(), other);
    // Usual settings: all but where somebody is. And back.
    b.go_to_library();
    b.press("Usual settings");
    b.rest();
    b.says("Your settings are as in the beginning.");
    let left: Vec<String> = b.told().into_keys().collect();
    assert_eq!(left, ["tracks.built", "tracks.track"]);
    assert!(stored(&memory).expect("settings").get("cars").is_none());
    b.press("Undo");
    b.rest();
    assert_eq!(b.told(), other);
}

/// What the command line asks for is for this start only; what somebody changes then is theirs.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_command_line_is_no_choice() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.track("sta/easy/3");
    a.call("ghosts.set", json!({ "ghosts": "silver", "shown": true }));
    a.rest();
    let before = stored(&memory);
    drop(a);
    let mut a = App::with([1280, 1000], Box::new(memory.clone()));
    a.app.startup = Some(crate::app::Startup {
        view: Some("Tracks".into()),
        select: Some("des/hard/2".into()),
        ghosts: Some("bronze".into()),
        time: Some(3.0),
        ..Default::default()
    });
    a.until_the_game();
    a.rest();
    assert_eq!(a.open_race(), "des/hard/2");
    assert_eq!(stored(&memory), before);
    // Shown by hand, one more is a choice. The rest is not.
    a.call("ghosts.set", json!({ "ghosts": "gold", "shown": true }));
    a.call("ghosts.set", json!({ "ghosts": "bronze", "shown": false }));
    a.call("sound.set", json!({ "volume": 0.4 }));
    a.rest();
    let now = stored(&memory).expect("settings");
    assert_eq!(now["tracks"]["track"], "sta/easy/3");
    assert_eq!(now["sound"]["volume"], 0.4);
    // Gold and bronze are as usual, by hand; silver was hidden by the command line, and is shown the next time.
    assert_eq!(now["medals"], json!({ "silver": true }));
}

/// What cannot be is left out by itself, what a newer version has written is left alone, and so is it with "Usual settings".
#[test]
#[ignore = "needs TMDS_ROM"]
fn damaged_choices_harm_nothing() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.rest();
    drop(a);
    let broken = json!({
        "format": "tmds-settings", "version": 2, "keep": true, "speed": 0.5, "camera": 7,
        "app": { "view": "Holodeck" },
        "tracks": { "track": "sta/nowhere/99", "markers": false, "grid": "yes", "camera": "hologram", "fly_speed": -4,
            "trails": "long" },
        "cars": { "skin": 99, "car": "rally" }, "smoke": { "on": true },
    });
    put(&memory, &broken);
    let mut a = with_game(&memory);
    a.rest();
    assert_eq!(
        (a.view(), a.open_race().as_str()),
        ("Tracks", "sta/practice/0")
    );
    let told = |a: &mut App| json!(a.told());
    assert_eq!(
        told(&mut a),
        json!({ "tracks.markers": false, "cars.car": "rally" })
    );
    assert_eq!(
        a.app.host.shell().session().state().stage.transport.speed,
        0.5
    );
    // Something else is chosen: the rest is still there.
    a.call("sound.set", json!({ "volume": 0.4 }));
    a.rest();
    let now = stored(&memory).expect("settings");
    assert_eq!(
        (&now["smoke"], &now["tracks"]["trails"]),
        (&json!({ "on": true }), &json!("long"))
    );
    assert_eq!(
        (&now["app"]["view"], &now["tracks"]["camera"]),
        (&json!("Holodeck"), &json!("hologram"))
    );
    assert_eq!(
        (&now["tracks"]["markers"], &now["cars"]["car"]),
        (&json!(false), &json!("rally"))
    );
}

/// Two windows: a choice in one is there in the other, but where somebody is stays their own.
#[test]
#[ignore = "needs TMDS_ROM"]
fn two_windows_share_what_somebody_likes() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let mut b = with_game(&memory);
    a.track("sta/easy/3");
    a.press("More options");
    a.rest();
    a.press("Start, checkpoints, finish");
    a.rest();
    b.comes_back();
    b.rest();
    assert_eq!(b.open_race(), "sta/practice/0");
    assert_eq!(json!(b.told()), json!({ "tracks.markers": false }));
    b.visit("Cars");
    b.rest();
    a.comes_back();
    a.rest();
    assert_eq!((a.view(), a.open_race().as_str()), ("Tracks", "sta/easy/3"));
}

fn put(memory: &Memory, settings: &Json) {
    let bytes = settings.to_string().into_bytes();
    memory.0.lock().expect("the memory").settings = Some(bytes);
}

impl App {
    /// The system says so of the window. Where the app puts it.
    fn with_window(&mut self, info: egui::ViewportInfo) -> Option<egui::ViewportCommand> {
        self.w.viewport = Some(info);
        let mut moved = None;
        for _ in 0..3 {
            self.frames(1);
            let is_place =
                |c: &egui::ViewportCommand| matches!(c, egui::ViewportCommand::OuterPosition(_));
            moved = moved.or_else(|| self.w.asked.iter().find(|c| is_place(c)).cloned());
        }
        moved
    }
}

/// The settings cannot be written, for longer than a virus scanner takes: that is no reason not to keep a file. (`keeps`: something to keep.)
fn keeps_beside_shut_settings(label: &str, keeps: impl Fn(&mut App)) {
    let place = Place::new(label);
    let mut a = App::with([1280, 1000], place.open());
    a.rest();
    a.call("sound.set", json!({ "volume": 0.4 }));
    a.rest();
    let settings = place.path().join("settings.json");
    let is_read_only = |yes| {
        let mut may = std::fs::metadata(&settings).expect("there").permissions();
        may.set_readonly(yes);
        std::fs::set_permissions(&settings, may).expect("may");
    };
    is_read_only(true);
    a.call("sound.set", json!({ "volume": 0.6 }));
    a.rest();
    assert_eq!(a.app.desk.library.trouble(), None);
    if cfg!(windows) {
        assert!(
            !a.app.host.studio().read().keys_last,
            "it is not said that they last"
        );
    }
    keeps(&mut a);
    is_read_only(false);
    // The next time somebody looks at the window, it is tried again.
    a.comes_back();
    a.rest();
    let now = std::fs::read(&settings).expect("reads");
    let now: Json = serde_json::from_slice(&now).expect("JSON");
    assert_eq!(now["sound"]["volume"], 0.6);
    assert!(a.app.host.studio().read().keys_last);
}

#[test]
fn a_save_is_kept_beside_shut_settings() {
    let dir = Folder::new("shut-settings-save");
    let save = dir.file("Summer.sav", &super::flow_tests::with_tracks(&["ONE"]));
    keeps_beside_shut_settings("shut-settings", |a| {
        a.open(&save);
        let kept = a.app.desk.library.index().expect("a list");
        assert_eq!(kept.items.len(), 1);
    });
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_drive_is_kept_beside_shut_settings() {
    keeps_beside_shut_settings("shut-settings-drive", |a| {
        a.open(&rom_path());
        a.drive(150);
        assert_eq!(a.names_kept(), ["Drive 1"]);
        a.says("Drive 1 is stored on this device.");
    });
}

/// A value that could not be stored over another one is tried again, with the next change or when the window is closed.
#[test]
fn what_could_not_be_stored_is_tried_again() {
    let memory = Memory::default();
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    let shut = |yes: bool| {
        memory.0.lock().expect("the memory").on_choose = yes.then_some(Trouble::Refused);
    };
    let sound = || stored(&memory).expect("settings")["sound"].clone();
    a.call("sound.set", json!({ "volume": 0.4 }));
    a.rest();
    shut(true);
    a.call("sound.set", json!({ "volume": 0.6 }));
    a.rest();
    assert_eq!(sound(), json!({ "volume": 0.4 }));
    shut(false);
    a.turns(5);
    assert_eq!(sound(), json!({ "volume": 0.4 }), "not in every frame");
    a.call("sound.set", json!({ "on": true }));
    a.rest();
    assert_eq!(sound(), json!({ "on": true, "volume": 0.6 }));
    shut(true);
    a.call("sound.set", json!({ "volume": 0.8 }));
    a.rest();
    shut(false);
    eframe::App::on_exit(&mut a.app);
    drop(a);
    assert_eq!(sound(), json!({ "on": true, "volume": 0.8 }));
}

/// The first version with settings only sees to its own when somebody unticks the box: the rest does not count then, and goes.
#[test]
fn what_an_older_version_leaves_behind_goes() {
    let memory = Memory::default();
    let there = json!({
        "format": "tmds-settings", "version": 1, "keep": false, "keys": { "horn": ["Q"] }, "smooth": true,
        "sound": { "on": true }, "app": { "view": "cars" }, "tracks": { "markers": false }, "window": { "size": [900, 700] }, "smoke": 1,
    });
    put(&memory, &there);
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    let known: Vec<String> = chosen(&a).into_keys().collect();
    assert_eq!(known, ["keys.horn", "smooth"]);
    let left = json!({
        "format": "tmds-settings", "version": 1, "keep": false, "keys": { "horn": ["Q"] }, "smooth": true,
    });
    assert_eq!(stored(&memory), Some(left.clone()));
    // Also while this one is open. Nobody has switched anything off here.
    put(&memory, &there);
    a.comes_back();
    a.rest();
    assert_eq!(stored(&memory), Some(left));
    // With the box ticked nothing of that happens.
    let mut ticked = there;
    ticked["keep"] = true.into();
    put(&memory, &ticked);
    let mut b = App::with(SMALL, Box::new(memory.clone()));
    b.rest();
    assert_eq!(stored(&memory), Some(ticked));
    assert!(chosen(&b).contains_key("sound.on"));
}

/// What is written of [`crate::library::store::Note`]: `None`, that somebody opens something, or that they did and are gone.
#[derive(Clone, Default)]
struct Paper(
    std::sync::Arc<std::sync::Mutex<Option<bool>>>,
    /// How often something was noted.
    std::sync::Arc<std::sync::atomic::AtomicUsize>,
);

impl Paper {
    fn is(&self) -> Option<bool> {
        *self.0.lock().expect("the paper")
    }
    fn put(&self, to: Option<bool>) {
        *self.0.lock().expect("the paper") = to;
    }
}

impl crate::library::store::Note for Paper {
    fn was_left(&mut self) -> bool {
        let is_left = self.is() == Some(true);
        if is_left {
            self.put(None);
        }
        is_left
    }
    fn begin(&mut self) {
        self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.put(Some(false));
    }
    fn end(&mut self) {
        self.put(None);
    }
    fn failed(&mut self) {
        self.put(Some(true));
    }
}

/// A view or a track of another time that brings the app down does it once.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_crashes_is_not_opened_again() {
    const STOPPED: &str = "soon after it had opened what you were looking at. So \"Go on\" leads to the first track now.";
    let memory = Memory::default();
    let paper = Paper::default();
    let start = |runs: u64| {
        let mut a = App::with([1280, 1000], Box::new(memory.clone()));
        a.app.desk.library.note = Box::new(paper.clone());
        a.app.desk.remembered.runs = std::time::Duration::from_secs(runs);
        a.until_the_game();
        a.rest();
        a
    };
    let mut a = with_game(&memory);
    a.track("sta/easy/3");
    a.press("More options");
    a.rest();
    a.press("Start, checkpoints, finish");
    a.visit("Cars");
    a.rest();
    drop(a);
    // It runs for some time.
    let mut a = start(600);
    assert_eq!((a.view(), paper.is()), ("Cars", Some(false)));
    a.app.desk.remembered.runs = std::time::Duration::ZERO;
    a.turns(2);
    assert_eq!(paper.is(), None);
    drop(a);
    // It is still there: a crash. The first view and the first track, and a word. What somebody likes stays.
    drop(start(600));
    paper.put(Some(true));
    let mut a = start(600);
    a.says(STOPPED);
    assert_eq!(
        (a.view(), a.open_race().as_str()),
        ("Tracks", "sta/practice/0")
    );
    assert_eq!(json!(a.told()), json!({ "tracks.markers": false }));
    assert_eq!(paper.is(), None, "nothing that could go wrong again");
    a.rest();
    let left = stored(&memory).expect("settings");
    assert_eq!(
        (&left["app"], &left["tracks"]),
        (
            &json!({ "news_seen": "1.0.0" }),
            &json!({ "markers": false })
        )
    );
    drop(a);
    // Whoever comes back finds no note of it, and is not taken there again.
    let mut a = start(600);
    assert!(!a.w.text.contains(STOPPED));
    assert_eq!(
        (a.view(), a.open_race().as_str()),
        ("Tracks", "sta/practice/0")
    );
    a.visit("Cars");
    a.rest();
    drop(a);
    // A crash before anything of another time was open is nobody's fault.
    let mut a = start(600);
    assert_eq!(a.view(), "Cars");
    a.opens_the_track();
    a.rest();
    drop(a);
    paper.put(Some(true));
    let a = start(600);
    assert!(!a.w.text.contains(STOPPED) && paper.is().is_none());
    drop(a);
    // Nothing is noted with the box unticked, and nothing is left when everything is forgotten.
    let mut a = start(600);
    a.visit("Cars");
    a.rest();
    a.app.act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx);
    a.rest();
    assert_eq!(paper.is(), Some(false), "it is back out of the library");
    a.app.desk.library.choose(false);
    a.rest();
    assert_eq!(paper.is(), None);
    let noted = paper.1.load(std::sync::atomic::Ordering::Relaxed);
    a.app.show_game(Rc::new(rom()));
    a.rest();
    assert_eq!((a.view(), paper.is()), ("Cars", None));
    let now = paper.1.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(now, noted, "not even for a moment");
    a.app.desk.library.choose(true);
    a.rest();
    drop(a);
    let mut a = start(600);
    assert_eq!(paper.is(), Some(false));
    a.app.act(&pages::Act::ForgetEverything, &a.w.ctx);
    a.rest();
    assert_eq!(paper.is(), None);
}

/// A French keyboard: what is printed on the driving keys is known the next time, before one is pressed.
#[test]
fn what_is_printed_on_the_keys_stays() {
    let memory = Memory::default();
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    a.call(
        "drive.set_keys",
        json!({ "does": "restart", "keys": ["Q"] }),
    );
    a.rest();
    let label = |a: &App, key: &str| crate::keys::label(&a.w.ctx, key);
    assert_eq!(label(&a, "Q"), "Q", "nobody knows yet");
    assert_eq!(stored(&memory).expect("settings").get("keyboard"), None);
    // As the driving view learns it. L is no driving key, and U is where it is on every keyboard.
    crate::keys::remember_printed(&a.w.ctx, [("Q", "A"), ("L", "M"), ("U", "U")].into_iter());
    a.rest();
    let now = stored(&memory).expect("settings");
    assert_eq!(now["keyboard"], json!({ "printed": { "Q": "A" } }));
    drop(a);
    let mut b = App::with(SMALL, Box::new(memory.clone()));
    b.rest();
    assert_eq!((label(&b, "Q"), label(&b, "L")), ("A".into(), "L".into()));
    // It is no choice of anybody: "Usual settings" does not touch it.
    b.app.act(&pages::Act::UsualSettings, &b.w.ctx);
    b.rest();
    assert_eq!(label(&b, "Q"), "A");
    drop(b);
    // An older record, or a damaged one: as if nobody had pressed a key.
    for printed in [
        Json::Null,
        json!(7),
        json!({ "Q": 7, "QQ": "A", "Shift": "X", "E": "Escape" }),
    ] {
        let memory = Memory::default();
        let there = json!({ "format": "tmds-settings", "version": 1, "keys": { "restart": ["Q"] }, "keyboard": { "printed": printed } });
        put(&memory, &there);
        let mut c = App::with(SMALL, Box::new(memory));
        c.rest();
        assert_eq!((label(&c, "Q"), label(&c, "E")), ("Q".into(), "E".into()));
        assert!(c.app.desk.notices.is_empty());
    }
}

const MORE_ROOM: &str = "More room for driving";

fn can_install(a: &App, install: Install) {
    let site = Site {
        install,
        ..Site::default()
    };
    crate::site::tell(&a.w.ctx, site);
}

/// That the page can be installed is said once ever, whatever becomes of the message.
#[test]
fn installing_is_spoken_of_once() {
    for install in [Install::Offered, Install::ByHand] {
        let memory = Memory::default();
        let mut a = App::with(SMALL, Box::new(memory.clone()));
        a.rest();
        // Where it cannot be, it is not used up.
        for never in [Install::No, Install::OwnLibrary] {
            can_install(&a, never);
            a.app.offer_to_install(&a.w.ctx);
            assert!(a.app.desk.notices.is_empty());
        }
        can_install(&a, install);
        a.app.offer_to_install(&a.w.ctx);
        a.rest();
        a.says(MORE_ROOM);
        a.app.desk.notices.clear();
        a.app.offer_to_install(&a.w.ctx);
        assert!(a.app.desk.notices.is_empty(), "once");
        a.app.act(&pages::Act::UsualSettings, &a.w.ctx);
        a.rest();
        a.app.desk.notices.clear();
        drop(a);
        let mut b = App::with(SMALL, Box::new(memory));
        b.rest();
        can_install(&b, install);
        b.app.offer_to_install(&b.w.ctx);
        assert!(b.app.desk.notices.is_empty(), "nor another time");
    }
}

/// Without the box nothing would remember that it has been said. And a link that this version does not know is spoken of.
#[test]
fn what_is_said_about_the_page() {
    let mut a = App::with(SMALL, Box::new(Memory::default()));
    a.rest();
    a.app.desk.library.choose(false);
    a.rest();
    a.app.desk.notices.clear();
    can_install(&a, Install::Offered);
    a.app.offer_to_install(&a.w.ctx);
    assert!(a.app.desk.notices.is_empty());
    a.app.tell_of_link(&a.w.ctx);
    assert!(a.app.desk.notices.is_empty());
    crate::site::tell_link(&a.w.ctx);
    for _ in 0..2 {
        a.app.tell_of_link(&a.w.ctx);
        assert_eq!(a.app.desk.notices.len(), 1, "once");
    }
    a.turns(2);
    a.says("This link needs a newer version");
}

/// After the first drive with the thumbs, and not after one with keys.
#[test]
#[ignore = "needs TMDS_ROM"]
fn whoever_drives_by_touch_hears_of_installing() {
    let mut a = with_game(&Memory::default());
    can_install(&a, Install::Offered);
    let drives = |a: &mut App| {
        a.call("drive.start", json!({}));
        a.turn_until("the wheel", |a| {
            a.app.host.studio().read().drive.wheel().is_some()
        });
        a.app.tell_of_installing(&a.w.ctx);
        assert!(a.app.desk.notices.is_empty(), "not while somebody drives");
        a.call("drive.stop", json!({ "keep": false }));
        a.turns(2);
        a.app.tell_of_installing(&a.w.ctx);
        a.turns(2);
        a.w.text.contains(MORE_ROOM)
    };
    crate::touch::set_used(&a.w.ctx, false);
    assert!(!drives(&mut a));
    crate::touch::set_used(&a.w.ctx, true);
    assert!(drives(&mut a));
}

/// A newer version is spoken of only when loading the page anew takes nothing from anybody.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_new_version_waits_until_nothing_is_lost() {
    const READY: &str = "A new version is ready.";
    let mut a = without_the_box(&Memory::default());
    a.rest();
    assert!(!a.sees(READY));
    let has = |a: &App, news| {
        let site = Site {
            news,
            ..Site::default()
        };
        crate::site::tell(&a.w.ctx, site);
    };
    has(&a, News::Stuck);
    a.turns(2);
    assert!(a.sees("A new version can't be stored here.") && a.sees("Fetch it anew"));
    has(&a, News::NoNetwork);
    a.turns(2);
    assert!(a.sees("That did not work. Is there a network?") && a.sees("Fetch it anew"));
    has(&a, News::Ready);
    a.turns(2);
    assert!(a.sees(READY) && a.sees("Reload"));
    // Nothing is kept here, and that is said before.
    assert!(a.sees("Your game isn't kept, so you add it again then."));
    // Somebody drives.
    a.call("drive.start", json!({}));
    a.turn_until("the wheel", |a| {
        a.app.host.studio().read().drive.wheel().is_some()
    });
    assert!(!a.sees(READY));
    a.call("drive.stop", json!({ "keep": false }));
    a.rest();
    assert!(a.sees(READY));
    // A drive that is kept nowhere.
    a.drive(200);
    assert!(!a.unsaved().is_empty() && !a.sees(READY));
    a.undo_key();
    a.rest();
    // Undone, it can still be brought back, but not from another page.
    assert!(!a.unsaved().is_empty() && !a.sees(READY));
}

/// One window chooses, the other sets it back, the first chooses the same again.
#[test]
fn the_same_choice_twice_is_stored_twice() {
    let memory = Memory::default();
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    let mut b = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    b.rest();
    let volume = |memory: &Memory| stored(memory).map(|s| s["sound"]["volume"].clone());
    a.call("sound.set", json!({ "volume": 0.4 }));
    a.rest();
    b.comes_back();
    b.rest();
    b.call("sound.set", json!({ "volume": 0.9 }));
    b.rest();
    a.comes_back();
    a.rest();
    assert_eq!(volume(&memory), Some(json!(0.9)));
    a.call("sound.set", json!({ "volume": 0.4 }));
    a.rest();
    assert_eq!(volume(&memory), Some(json!(0.4)));
}

/// How large the window is and where, once somebody has changed it.
#[test]
fn the_window_is_as_it_was() {
    use egui::{Pos2, Rect, ViewportCommand, ViewportInfo, pos2, vec2};
    let memory = Memory::default();
    let window = |at: Pos2, size: [f32; 2], large: bool| ViewportInfo {
        inner_rect: Some(Rect::from_min_size(at + vec2(8.0, 30.0), size.into())),
        outer_rect: Some(Rect::from_min_size(
            at,
            vec2(size[0] + 16.0, size[1] + 38.0),
        )),
        monitor_size: Some(vec2(1920.0, 1080.0)),
        maximized: Some(large),
        ..Default::default()
    };
    let started = |memory: &Memory, info: ViewportInfo| {
        let mut a = App::with(SMALL, Box::new(memory.clone()));
        a.rest();
        a.app.desk.remembered.settles = std::time::Duration::ZERO;
        a.app.desk.remembered.steady = std::time::Duration::ZERO;
        let moved = a.with_window(info);
        (a, moved)
    };
    let usual = window(pos2(50.0, 60.0), [1280.0, 800.0], false);
    let (mut a, moved) = started(&memory, usual.clone());
    a.with_window(usual.clone());
    assert!(
        moved.is_none() && stored(&memory).is_none(),
        "nobody has touched it"
    );
    // Moved sideways, it is at another place, though as high as before.
    a.with_window(window(pos2(200.0, 60.0), [1000.0, 700.0], false));
    a.rest();
    let size = json!({ "size": [1000, 700], "place": [200, 60] });
    assert_eq!(stored(&memory).expect("settings")["window"], size);
    // It fills the screen: how large it was before is still known. For a moment it is large and does not say why.
    a.app.desk.remembered.steady = std::time::Duration::from_secs(600);
    a.with_window(window(pos2(-8.0, -8.0), [1920.0, 1050.0], false));
    a.rest();
    a.with_window(window(pos2(-8.0, -8.0), [1920.0, 1050.0], true));
    a.rest();
    let now = stored(&memory).expect("settings");
    let (folder, large) = crate::library::folder::window_in(now.as_object().expect("an object"));
    assert_eq!((folder, large), ([1000.0, 700.0], true));
    drop(a);
    // Put back where it was; but not to where there is no screen.
    let (_, moved) = started(&memory, window(pos2(50.0, 60.0), [1000.0, 700.0], false));
    assert_eq!(
        moved,
        Some(ViewportCommand::OuterPosition(pos2(200.0, 60.0)))
    );
    // Nor one that fills the screen: it would not any more.
    let (_, moved) = started(&memory, window(pos2(-8.0, -8.0), [1920.0, 1050.0], true));
    assert_eq!(moved, None);
    let mut far = now;
    far["window"]["place"] = json!([2500, 60]);
    put(&memory, &far);
    let (mut a, moved) = started(&memory, window(pos2(50.0, 60.0), [1000.0, 700.0], false));
    assert_eq!(moved, None);
    a.with_window(window(pos2(50.0, 60.0), [1000.0, 700.0], false));
    a.rest();
    assert_eq!(
        stored(&memory).expect("settings")["window"]["place"][0],
        2500,
        "that screen may come back"
    );
    // Closed at once after it was made smaller.
    a.app.desk.remembered.steady = std::time::Duration::from_secs(600);
    a.with_window(window(pos2(50.0, 60.0), [900.0, 600.0], false));
    eframe::App::on_exit(&mut a.app);
    drop(a);
    assert_eq!(
        stored(&memory).expect("settings")["window"]["size"],
        json!([900, 600])
    );
    // Damaged, each by itself.
    let of = |v: Json| {
        crate::library::folder::window_in(json!({ "window": v }).as_object().expect("an object"))
    };
    for bad in [
        json!(7),
        json!({ "size": [1000, 3], "maximized": 1 }),
        json!({ "size": ["wide", 1e300] }),
        json!({ "size": [1000] }),
    ] {
        assert_eq!(of(bad), ([1280.0, 800.0], false));
    }
}

/// It is written when somebody has stopped choosing, and at the latest when the window is closed.
#[test]
fn choices_are_written_shortly_after() {
    let memory = Memory::default();
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    a.app.desk.remembered.wait = std::time::Duration::from_secs(600);
    a.call("sound.set", json!({ "volume": 0.4 }));
    a.turns(5);
    assert_eq!(stored(&memory), None);
    a.app.desk.remembered.wait = std::time::Duration::ZERO;
    a.rest();
    assert_eq!(stored(&memory).expect("settings")["sound"]["volume"], 0.4);
    a.app.desk.remembered.wait = std::time::Duration::from_secs(600);
    a.call("sound.set", json!({ "volume": 0.6 }));
    a.turns(5);
    eframe::App::on_exit(&mut a.app);
    drop(a);
    assert_eq!(stored(&memory).expect("settings")["sound"]["volume"], 0.6);
    // But not against the box.
    let mut a = App::with(SMALL, Box::new(memory.clone()));
    a.rest();
    a.app.desk.library.choose(false);
    a.rest();
    a.call("sound.set", json!({ "volume": 0.3 }));
    a.turns(1);
    eframe::App::on_exit(&mut a.app);
    drop(a);
    let left = stored(&memory).expect("the box");
    assert_eq!(
        left.as_object().map(serde_json::Map::len),
        Some(3),
        "{left}"
    );
}

impl App {
    fn titles(&self) -> Vec<String> {
        let views = self.app.source_views.iter();
        views.map(|v| v.title().to_owned()).collect()
    }

    /// What the views tell of themselves.
    fn told(&mut self) -> Choices {
        let mut all = Choices::new();
        for v in &mut self.app.source_views {
            let mut s = Stays::default();
            v.choices(&mut s);
            all.extend(s.told);
        }
        all
    }

    fn take(&mut self, all: &Choices) {
        let new = all.iter().map(|(k, v)| (k.clone(), Some(v.clone())));
        self.take_changes(&new.collect());
    }

    fn take_usual(&mut self, name: &str) {
        self.take_changes(&[(name.to_owned(), None)].into());
    }

    fn take_changes(&mut self, new: &Changes) {
        for v in &mut self.app.source_views {
            v.choices(&mut Stays::take(new));
        }
        // The camera is for the next picture.
        self.turns(1);
    }
}

/// With the game: closed and opened again, and with it another track, everything is as somebody has chosen it. A single ghost's line is the
/// project's, and goes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn choices_outlive_the_game() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    choose_some(&mut a);
    a.call("lines.set", json!({ "ghosts": ["gold"], "width": 9.0 }));
    a.rest();
    let mine = chosen(&a);
    a.track("des/easy/1");
    assert_eq!(chosen(&a), mine);
    a.app.act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx);
    a.rest();
    assert_eq!(chosen(&a), mine);
    drop(a);
    let a = with_game(&memory);
    assert_eq!(chosen(&a), mine);
    assert!(!a.w.text.contains(DRIVEN));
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
    a.says("Drive 2 is not stored on this device. It goes for good.");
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
    a.press("Watch");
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
        a.app.remove(&pages::Thing::Stored(id));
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
    a.says("Drive 1, edited is not stored on this device.");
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
