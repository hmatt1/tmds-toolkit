//! Tracks with blocks of one's own that are built here, in the whole app (`docs/studio/track-builder.md` 9): driven on, stored, and found again by their drives. The hills are the game's
//! straight, lifted, so these need the ROM.

use tmds_core::blocks::BlockFile;
use tmds_core::build::Carried;

use super::super::own_block_tests::hill;
use super::*;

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

/// It isn't shared yet, and the page says so.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_with_a_hill_is_not_shared_yet() {
    let mut a = with_game(&Memory::default());
    a.call("build.copy", json!({ "of": OF, "open": true }));
    a.rest();
    a.wear(&hill("Low", 1, 100), 0, 5);
    let more = a.w.places.iter().find(|(t, _)| t.trim() == "More");
    let more = more.map(|(t, _)| t.clone()).expect("the menu");
    a.press(&more);
    a.press("Share it");
    a.rest();
    a.says("has a block of your own on it. That can't be shared yet");
    assert!(!a.sees("Save the file"));
}
