//! Tracks with blocks of one's own that are built here, in the whole app (`docs/studio/track-builder.md` 9): driven on, stored, and found again by their drives. The hills are the game's
//! straight, lifted, so these need the ROM.

use tmds_core::blocks::BlockFile;
use tmds_core::build::Carried;

use super::super::own_block_tests::hill;
use super::*;

/// Into copies of a save and of the game.
#[path = "into_game_tests.rs"]
mod into_game_tests;

impl App {
    /// Puts it in place of so many of the track's straights, behind the first ones. What a race there is called.
    fn wear(&mut self, file: &BlockFile, from: usize, count: usize) -> TrackSource {
        let own = Carried::of(file).expect("a recipe");
        let blocks = self.straights(from, count);
        let params = json!({ "track": "t1", "blocks": blocks, "own": own.json() });
        self.call("build.wear", params);
        self.rest();
        self.is_built()
    }

    fn straights(&mut self, from: usize, count: usize) -> Vec<Json> {
        let got = self.call("build.get", json!({ "track": "t1" }));
        let list = got["list"].as_array().expect("a list").iter();
        let all = list.filter(|b| b["block"] == "sta/0x02");
        let all = all.map(|b| json!({ "block": b["block"], "cell": b["cell"] }));
        let all: Vec<Json> = all.skip(from).take(count).collect();
        assert!(all.len() == count || count == usize::MAX);
        all
    }

    fn is_built(&self) -> TrackSource {
        let session = self.app.host.shell().session();
        let s = session.state();
        let track = s.doc.built(1).expect("a track");
        let record = s.building.record(1).expect("its record");
        s.building.kit().expect("the game").source(track, record)
    }

    /// Where the car is every nine steps with the gas held, and what it drives on.
    fn way(&mut self) -> (Vec<[f32; 3]>, [u8; 20]) {
        self.turn_until("the wheel", |a| {
            a.app.host.studio().read().drive.wheel().is_some()
        });
        self.call("drive.hold", json!({ "accelerate": true }));
        let mut all = Vec::new();
        for _ in 0..70 {
            self.call("drive.step", json!({ "steps": 9 }));
            let studio = self.app.host.studio();
            let s = studio.read();
            all.push(s.drive.wheel().expect("the wheel").position());
        }
        let studio = self.app.host.studio();
        let s = studio.read();
        let world = s.drive.wheel().expect("the wheel").world().clone();
        let on = world.track.id.as_ref().expect("an id").layout.fingerprint();
        (all, on)
    }

    fn blocks_kept(&self) -> Vec<String> {
        let index = self.app.desk.library.index().into_iter();
        let all = index.flat_map(|i| &i.items);
        let all = all.filter(|i| i.own_kind() == crate::library::index::BLOCK);
        all.map(|i| i.name.clone()).collect()
    }

    fn test_drive(&mut self) -> (Vec<[f32; 3]>, [u8; 20]) {
        self.press("Test drive");
        let way = self.way();
        self.press("Back to building");
        self.rest();
        way
    }
}

/// A track of the game with hills in place of its straights: the car is on them, in the test drive as in the race, and the block is nowhere but in the track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_hill_in_a_track_is_driven_on() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    // It begins with a plain straight.
    a.track("sta/hard/2");
    a.call("build.copy", json!({ "of": "sta/hard/2", "open": true }));
    a.rest();
    let (flat, games) = a.test_drive();
    let all = a.straights(0, usize::MAX).len();
    let with_hills = a.wear(&hill("Hill", 1, 150), 0, all);
    let (hilly, own) = a.test_drive();
    assert_eq!(with_hills.layout, Some(own));
    assert_ne!(own, games);
    let mut both = hilly.iter().zip(&flat);
    let same = both.clone().take_while(|(a, b)| a == b).count();
    let up = both.by_ref().skip(same).map(|(a, b)| a[1] - b[1]);
    let up = up.take(12).fold(f32::MIN, f32::max);
    println!("the same for {same} of 70 places, then up to {up:.2} higher");
    assert!(same > 20 && up > 1.0, "{same} {up}");
    // As a race.
    a.on_built(with_hills);
    a.call("drive.start", json!({}));
    assert_eq!(a.way(), (hilly, own));
    a.call("drive.stop", json!({ "keep": false }));
    a.rest();
    assert!(a.blocks_kept().is_empty());
}

/// The best time of a test drive belongs to the track with its hill, and is there again when that is.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_time_belongs_to_the_track_with_its_hill() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.call("build.copy", json!({ "of": OF, "open": true }));
    // Beside the road: so the drive that is known gets to the finish.
    let own = Carried::of(&hill("Hill", 1, 150)).expect("a recipe");
    let place = |x: i32| {
        let block = json!({ "block": "sta/0x02", "cell": [x, 0, 0], "own": own.json() });
        json!({ "blocks": [block] })
    };
    let is_put = |x: &i32| {
        let mut session = a.app.host.shell().session();
        session
            .call(Caller::Person, "build.place", place(*x))
            .is_ok()
    };
    let x = (0..20).rev().find(is_put).expect("there is room");
    a.rest();
    a.press("Test drive");
    a.turn_until("the wheel", |a| {
        a.app.host.studio().read().drive.wheel().is_some()
    });
    a.turns(2);
    assert!(to_the_line(&mut a.app.host.shell().session(), 3, 0));
    a.roll_out();
    a.press("Back to building");
    a.rest();
    let best = |a: &mut App| a.call("build.get", json!({ "track": "t1" }))["best_s"].clone();
    let time = best(&mut a);
    assert!(time.is_number(), "{time}");
    let there = json!({ "blocks": [{ "block": "sta/0x02", "cell": [x, 0, 0] }], "track": "t1" });
    a.call("build.wear", there.clone());
    assert!(best(&mut a).is_null(), "that is another track");
    a.call("edit.undo", json!({}));
    a.rest();
    assert_eq!(best(&mut a), time);
    let with_it = a.is_built();
    drop(a);
    // Another visit, in which the hill goes.
    let mut a = with_game(&memory);
    assert_eq!((a.is_built(), best(&mut a)), (with_it, time.clone()));
    a.call("build.wear", there);
    // One that nobody builds on any more is stored at once.
    a.call("build.close", json!({}));
    a.rest();
    assert_ne!(a.is_built(), with_it);
    drop(a);
    // And one more: the state from before has the hill, and its time.
    let mut a = with_game(&memory);
    let got = a.call("build.get", json!({ "track": "t1" }));
    assert!(got.get("own").is_none() && got["best_s"].is_null());
    let when = got["before"][0]["when"].clone();
    a.call("build.go_back", json!({ "track": "t1", "when": when }));
    assert_eq!((a.is_built(), best(&mut a)), (with_it, time));
}

/// Drives on it are found again, in every state that the track has had, whatever is in the library besides.
#[test]
#[ignore = "needs TMDS_ROM"]
fn drives_find_the_hill_in_the_track() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.call("build.copy", json!({ "of": OF, "name": "Annas Hof" }));
    a.rest();
    let low = a.wear(&hill("Low", 1, 100), 0, 2);
    a.on_built(low);
    a.drive(420);
    let item = a.items().pop().expect("a drive");
    assert_eq!(item.on.as_deref(), Some(low.name().as_str()));
    let facts = item.ghost.as_ref().and_then(|g| g.own.as_ref());
    assert_eq!(facts.expect("its blocks").blocks.len(), 1);
    a.go_to_library();
    a.says("Annas Hof");
    drop(a);

    // The next visit, without that block in the library.
    let mut a = with_game(&memory);
    assert_eq!(a.is_built(), low, "it is stored with all it has");
    a.app.watch(&item.file);
    a.rest();
    assert_eq!(a.open_race(), low.name());
    assert_eq!(a.watched().as_deref(), Some("Drive 1"));
    drop(a);

    // With the block there: it stands in place of all straights on the game's track, and that is another one.
    let mut a = with_game(&memory);
    a.app.keep_block(&hill("Low", 1, 100), None).expect("room");
    a.rest();
    a.app.watch(&item.file);
    a.rest();
    assert_eq!(a.open_race(), low.name());
    assert_eq!(a.names_there(), ["Drive 1"]);

    // The track has another hill now. The drive is on how it was before, and there again with undo.
    let high = a.wear(&hill("High", 1, 300), 0, 2);
    assert_ne!(high, low);
    // Elsewhere: the race that is open keeps the state that it was opened with.
    a.track(OF);
    a.app.desk.notices.clear();
    a.app.watch(&item.file);
    a.rest();
    a.says("as that was before you changed it");
    a.app.desk.notices.clear();
    a.call("edit.undo", json!({}));
    a.rest();
    assert_eq!(a.is_built(), low);
    a.app.watch(&item.file);
    a.rest();
    assert_eq!(a.open_race(), low.name());
    assert_eq!(a.watched().as_deref(), Some("Drive 1"));
}

/// Built, driven on, built on: the state in between is not the one from before this visit, and its drive finds it all the same.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_state_in_between_keeps_its_drive() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.call("build.copy", json!({ "of": OF }));
    a.rest();
    a.wear(&hill("First", 1, 50), 0, 1);
    let between = a.wear(&hill("Second", 2, 100), 0, 2);
    a.on_built(between);
    a.drive(420);
    let item = a.items().pop().expect("a drive");
    a.track(OF);
    a.wear(&hill("Third", 3, 150), 0, 3);
    a.wear(&hill("Fourth", 4, 200), 0, 3);
    drop(a);
    let mut a = with_game(&memory);
    let got = a.call("build.get", json!({ "track": "t1" }));
    let states = got["before"].as_array().expect("a list");
    assert_eq!(states.len(), 1, "only the one with a drive: {states:?}");
    {
        let session = a.app.host.shell().session();
        let driven = session.state().building.driven().clone();
        assert_eq!(
            driven,
            between.layout.into_iter().collect(),
            "out of the library"
        );
    }
    let back = json!({ "track": "t1", "when": states[0]["when"] });
    a.call("build.go_back", back);
    a.rest();
    assert_eq!(a.is_built(), between);
    a.app.watch(&item.file);
    a.rest();
    assert_eq!(a.open_race(), between.name());
    assert_eq!(a.watched().as_deref(), Some("Drive 1"));
}

/// Whoever deletes a block hears only of the drives that lose it: not of one whose track has it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_carried_hill_is_not_lost_with_its_block() {
    let mut a = with_game(&Memory::default());
    a.call("build.copy", json!({ "of": OF }));
    a.rest();
    let file = hill("Low", 1, 100);
    a.app.keep_block(&file, None).expect("room");
    let there = a.wear(&file, 0, 2);
    a.on_built(there);
    a.drive(420);
    let question = |a: &mut App| {
        let index = a.app.desk.library.index().expect("a list");
        let block = index.kept().find(|i| i.name == "Low").expect("the block");
        let block = vec![block.meant()];
        a.app.desk.notices.clear();
        let act = pages::Act::AskDelete(block);
        a.app.act(&act, &a.w.ctx.clone());
        a.turns(2);
        let asked = a.app.desk.notices.last().expect("a question");
        asked.text.clone()
    };
    let text = question(&mut a);
    assert!(!text.contains("drive"), "{text}");
    // The same block on a track of the game: that drive needs it.
    a.app.desk.notices.clear();
    a.track(OF);
    assert!(a.app.use_block(&std::rc::Rc::new(file)));
    a.rest();
    a.drive(420);
    let text = question(&mut a);
    assert!(text.contains(" 1 drive was made on it."), "{text}");
    // And if the track has another hill now, the state with this one is still there for the first.
    a.app.desk.notices.clear();
    a.wear(&hill("High", 2, 300), 0, 2);
    let text = question(&mut a);
    assert!(text.contains(" 1 drive was made on it."), "{text}");
}

/// Something that a later version has put into the file takes nearly all the room. What had to go is said, and once.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_has_no_room_is_said() {
    const SAYS: &str = "Your track has more with it than fits into its file. It is stored without ";
    let mut a = with_game(&Memory::default());
    a.call("build.copy", json!({ "of": OF }));
    a.rest();
    let file = a.app.host.shell().session().track_file(1).expect("a file");
    let mut j: Json = serde_json::from_slice(&file).expect("JSON");
    j["id"] = json!("0102030405060708");
    let time = |n: u8| json!({ "layout": format!("{n:02x}").repeat(20), "kind": "race", "time_raw": 5000, "retries": 0 });
    j["times"] = json!([time(1), time(2), time(3)]);
    let room = (256 << 10) - j.to_string().len() + 150;
    j["from_later"] = json!("x".repeat(room));
    let brought = a
        .app
        .host
        .shell()
        .session()
        .bring_track(j.to_string().as_bytes());
    brought.expect("ours");
    a.rest();
    a.says(&format!("{SAYS}2 older times."));
    a.app.desk.notices.clear();
    let name = json!({ "track": "t2", "name": "B" });
    a.call("build.set", name);
    a.rest();
    assert!(!a.w.text.contains(SAYS), "{}", a.w.text);
}

/// What the list of the builder's blocks says of the library.
const NONE: &str = "You have none yet.";

impl App {
    /// A Stadium track with so many straights behind its start, and nothing in the hand.
    fn with_a_road(&mut self, straights: i32) {
        let new = json!({ "environment": "stadium", "name": "Annas Hof", "open": true });
        self.call("build.new", new);
        self.turns(3);
        for z in 0..straights {
            let block = json!({ "block": "sta/0x02", "cell": [8, 0, 16 - z] });
            self.call("build.place", json!({ "blocks": [block] }));
        }
        self.turns(30);
        self.empty_the_hand();
    }

    fn empty_the_hand(&mut self) {
        self.press_key(egui::Key::Escape);
    }

    fn press_key(&mut self, key: egui::Key) {
        for pressed in [true, false] {
            let event = egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            let app = &mut self.app;
            self.w.frame(vec![event], |ui| {
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
            });
        }
        self.turns(30);
    }

    /// Clicks up the middle of the picture until this is so. The first block there is the start, which nobody can change yet.
    fn click_until(&mut self, is_so: impl Fn(&mut Self) -> bool) {
        let [w, h] = self.w.size.map(|v| v as f32);
        let middle = 334.0 + (w - 334.0) / 2.0;
        // All of it in view.
        self.press_key(egui::Key::F);
        for i in 0..40 {
            let at = egui::pos2(middle, h * (0.8 - 0.015 * i as f32));
            let app = &mut self.app;
            self.w.click_at(at, |ui| {
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
            });
            self.turns(30);
            if is_so(self) {
                return;
            }
            // A second click on the same one would pick it up.
            self.empty_the_hand();
        }
        panic!("no such block there:\n{}", self.w.text);
    }

    /// Takes one of them into the block editor.
    fn change_a_straight(&mut self) {
        self.click_until(|a| {
            if a.sees("Change this block") {
                a.press("Change this block");
                a.turns(4);
            }
            a.sees("< Track")
        });
    }

    /// How often each block of one's own stands on the track, by its name.
    fn own_there(&mut self) -> Vec<(String, u64)> {
        let got = self.call("build.get", json!({ "track": "t1", "names": true }));
        let all = got["own"].as_array().cloned().unwrap_or_default();
        let one = |o: &Json| {
            let name = o["name"].as_str().expect("a name").to_owned();
            (name, o["count"].as_u64().expect("how often"))
        };
        all.iter().map(one).collect()
    }

    fn makes(&mut self, shape: &str) {
        self.turn_until("the editor", |a| a.sees("< Track") && a.sees(shape));
        self.press(shape);
        self.press("< Track");
        self.rest();
    }
}

fn once(name: &str) -> Vec<(String, u64)> {
    vec![(name.to_owned(), 1)]
}

/// The shortest way: a straight is chosen, changed, and *Back* puts the hill there. The next day it is in the list out of the library, changes there, and is on the track also when it is deleted.
#[test]
#[ignore = "needs TMDS_ROM"]
fn from_the_track_into_the_editor_and_back() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.with_a_road(4);
    a.press("All blocks");
    a.turns(2);
    a.says(NONE);
    a.change_a_straight();
    a.makes("Hill");
    assert_eq!(a.own_there(), once("My block"));
    assert_eq!(a.blocks_kept(), ["My block"], "and it is stored");
    let first = a.is_built();
    assert!(!a.w.text.contains(NONE));
    a.sees("Everywhere on this track");
    // The same one goes on from there, and no second one is made.
    a.press("Change this block");
    a.makes("Jump");
    assert_ne!(a.is_built(), first);
    assert_eq!(a.own_there(), once("My block"));
    assert_eq!(a.blocks_kept().len(), 1);
    assert!(!a.w.text.contains("has changed since"), "{}", a.w.text);
    // Undo goes through the track, and not through the points of the block.
    a.press("Undo");
    assert_eq!(a.is_built(), first);
    a.press("Undo");
    assert!(a.own_there().is_empty());
    a.press("Undo");
    let straights = a.straights(0, 3).len();
    assert_eq!((straights, a.own_there().len()), (3, 0));
    for _ in 0..2 {
        a.call("edit.redo", json!({}));
    }
    assert_eq!(a.is_built(), first);
    a.call("build.close", json!({}));
    a.rest();
    drop(a);

    // The library has the jump, and the track the hill.
    let mut a = with_game(&memory);
    a.call("build.open", json!({ "track": "t1" }));
    a.rest();
    a.empty_the_hand();
    assert_eq!(a.is_built(), first);
    a.says("My block has changed since. Use the new one here? It is in 1 place.");
    a.press("Use it here");
    a.rest();
    assert_ne!(a.is_built(), first);
    assert!(!a.w.text.contains("has changed since"));
    a.call("edit.undo", json!({}));
    a.turns(2);
    a.press("Leave it");
    a.press("All blocks");
    a.turns(3);
    assert!(a.sees("My block"));

    // Gone from the library: the list says so, and the track keeps it.
    let index = a.app.desk.library.index().expect("a list");
    let block = index
        .kept()
        .find(|i| i.kind == crate::library::index::BLOCK);
    let block = vec![block.expect("it").meant()];
    a.app
        .desk
        .library
        .change(crate::library::index::Edit::Delete(block), None);
    a.rest();
    a.says(NONE);
    assert_eq!((a.is_built(), a.own_there()), (first, once("My block")));
    // And whoever changes that one gets a block of their own of it, which is stored again.
    a.click_until(|a| a.sees("Everywhere on this track"));
    a.press("Everywhere on this track");
    a.turns(2);
    a.press("Change this block");
    a.makes("Waves");
    let all = a.own_there();
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!(a.blocks_kept().len(), 1);
}

/// The library can't take it just now: it comes onto the track all the same.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_hill_that_is_not_stored_is_on_the_track() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.with_a_road(3);
    memory.0.lock().expect("the memory").on_keep = Some(crate::library::store::Trouble::Busy);
    a.change_a_straight();
    a.makes("Hill");
    assert_eq!(a.own_there(), once("My block"));
    assert!(a.blocks_kept().is_empty());
    a.press("All blocks");
    a.turns(3);
    assert!(a.sees("My block"), "{}", a.w.text);
}

/// Whoever has none begins with a piece of plain road, and has it in the hand afterwards.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_first_one_comes_into_the_hand() {
    let mut a = with_game(&Memory::default());
    a.with_a_road(2);
    a.press("All blocks");
    a.turns(2);
    a.press("Make a hill");
    a.makes("Hill");
    assert!(a.own_there().is_empty(), "nobody has put it down");
    a.says("Click: put it here");
    let middle = egui::pos2(800.0, 520.0);
    let app = &mut a.app;
    a.w.click_at(middle, |ui| {
        eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
    });
    a.turns(3);
    assert_eq!(a.own_there(), once("My block"));
}

/// Somebody goes from their track to the page of the blocks, changes one there, and comes back: undo is about the track again.
#[test]
#[ignore = "needs TMDS_ROM"]
fn undo_is_about_the_track_after_a_block_from_elsewhere() {
    let mut a = with_game(&Memory::default());
    a.with_a_road(3);
    let can_undo = |a: &App| {
        let studio = a.app.host.studio();
        studio.read().building.can_undo()
    };
    assert!(can_undo(&a));
    let page = |a: &App, name: &str| {
        let mut all = a.app.source_views.iter();
        all.position(|v| v.title() == name)
    };
    a.app.mode = page(&a, "Blocks");
    a.turns(3);
    let blocks = page(&a, "Blocks").expect("the page");
    a.app.source_views[blocks]
        .select("sta/0x02")
        .expect("a block");
    a.turns(3);
    a.press("Change this block");
    a.turns(4);
    a.press("Hill");
    a.press("< Track");
    a.rest();
    a.app.mode = page(&a, "Tracks");
    a.turns(3);
    assert_eq!(a.blocks_kept(), ["My block"]);
    assert!(a.own_there().is_empty(), "nobody has asked for it there");
    let straights = a.straights(0, 3).len();
    assert!(can_undo(&a), "it was grey");
    a.press("Undo");
    assert_eq!((straights, a.straights(0, 2).len()), (3, 2));
    a.press("Redo");
    assert_eq!(a.straights(0, 3).len(), 3);
}
