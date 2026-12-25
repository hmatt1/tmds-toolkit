//! Hunting where somebody has built, or tries what they build: each finished drive on such a track is stored with it, and none of a test drive's is
//! (`docs/studio/hunting.md` 3, `docs/studio/track-builder.md` 2.4). Every track here is a copy of one of the game's, so that the same buttons get to the finish.

use tmds_core::tracks::TrackSource;
use tmds_session::Buttons;

use super::*;
use crate::library::ghost::RaceKind;
use crate::library::index::TRACK;

/// Tracks for others, and from them.
#[path = "give_tests.rs"]
mod give_tests;
/// Tracks of another game.
#[path = "nations_tests.rs"]
mod nations_tests;
/// Blocks of one's own on them.
#[path = "own_on_built_tests.rs"]
mod own_on_built_tests;
/// Solutions of puzzles.
#[path = "solution_tests.rs"]
mod solution_tests;

const OF: &str = "sta/practice/0";

impl App {
    /// A copy that is built here and not open in the builder.
    fn copy_of(&mut self, of: &str) -> TrackSource {
        self.call("build.copy", json!({ "of": of }));
        self.rest();
        let session = self.app.host.shell().session();
        let s = session.state();
        let kit = s.building.kit().expect("the game");
        let (number, track) = s.doc.all_built().last().expect("the copy");
        let record = s.building.record(number).expect("its record");
        let packed = kit.packed(track, record).expect("packs");
        packed.identity().expect("a layout")
    }

    fn on_built(&mut self, track: TrackSource) {
        let views = self.app.source_views.iter_mut();
        let shown = views.filter_map(|v| v.open_track(track).then_some(()));
        assert_eq!(shown.count(), 1);
        self.rest();
        assert_eq!(self.open_race(), track.name());
    }

    fn best_here(&self) -> (bool, bool) {
        let studio = self.app.host.studio();
        let s = studio.read();
        (s.knows_my_best(), s.my_best().is_some())
    }

    /// One pass of the window, in which somebody closes it or not. What was asked of the system.
    fn pass(&mut self, closes: bool) -> Vec<egui::ViewportCommand> {
        self.w.closes = closes;
        let app = &mut self.app;
        self.w.frame(Vec::new(), |ui| {
            let ctx = ui.ctx().clone();
            app.asks_before_closing(&ctx);
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.w.asked.clone()
    }
}

/// Its tries are written once, like those of any other track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn tries_on_a_built_track_are_written_once() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let track = a.copy_of(OF);
    a.on_built(track);
    let written = || {
        let kept = memory.0.lock().expect("the memory");
        let tries = kept.index.as_ref().map(|i| i.tries(&track.name()));
        (tries, kept.changes)
    };
    let before = written().1;
    a.call("drive.start", json!({}));
    a.turn_until("the wheel", |a| {
        a.app.host.studio().read().drive.wheel().is_some()
    });
    if a.sees("How to drive") {
        a.press("Start");
    }
    a.call("drive.resume", json!({}));
    // The countdown, and a moment more.
    a.seconds(4.0);
    a.call("drive.stop", json!({}));
    a.rest();
    assert_eq!(written(), (Some(1), before + 1));
    a.seconds(0.5);
    a.rest();
    assert_eq!(written(), (Some(1), before + 1));
}

fn silence(memory: &Memory, name: Option<&str>) {
    let mut kept = memory.0.lock().expect("the memory");
    let items = kept.index.iter().flat_map(|i| &i.items);
    let file = items.filter(|i| Some(i.name.as_str()) == name);
    kept.silent = file.map(|i| i.file.clone()).collect();
}

/// Stored without a click, with the track it was driven on; the best there is the best, is raced, and is never one of the game's track that is laid out alike. A
/// best whose file cannot be read is not forgotten, and what is not known is not claimed.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_built_track_is_hunted_like_any_other() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let track = a.copy_of(OF);
    a.on_built(track);
    a.finish(1, 60);
    a.roll_out();
    a.says("Your first time here: 0:1");
    a.says("Stored as Drive 1");
    a.finish(2, 0);
    a.roll_out();
    a.says("New best, ");
    a.says("Stored as Drive 2");
    a.says("Against: My best");
    a.call("drive.stop", json!({}));
    a.rest();
    for i in a.items() {
        assert_eq!(i.on.as_deref(), Some(track.name().as_str()));
        assert_eq!(i.from.as_deref(), Some(DRIVE));
        assert!(i.by_itself);
        let kind = i.ghost.as_ref().and_then(|g| g.kind);
        assert_eq!(kind, Some(RaceKind::Race));
    }
    assert_eq!(a.best_here(), (true, true));
    // Its tries are written once, under its own name: not again and again, with a number that grows.
    let tries = |a: &App| {
        let index = a.app.desk.library.index().expect("a list");
        (
            index.generation,
            index.tries(&track.name()),
            index.tries(OF),
        )
    };
    let written = tries(&a);
    assert_eq!((written.1, written.2), (2, 0));
    a.seconds(1.0);
    a.rest();
    assert_eq!(tries(&a), written);
    a.track(OF);
    assert!(a.names_there().is_empty());
    assert_eq!(a.best_here(), (true, false), "nothing was driven there");
    a.finish(3, 60);
    a.roll_out();
    a.says("Your first time here: 0:1");
    a.call("drive.stop", json!({}));
    a.rest();
    a.app.store_the_last();
    drop(a);

    // The next time, and nobody can read the best one.
    silence(&memory, Some("Drive 2"));
    let mut a = with_game(&memory);
    a.on_built(track);
    a.finish(4, 30);
    a.roll_out();
    a.says("slower than your best");
    a.says("Stored as Drive 4");
    a.call("drive.stop", json!({}));
    a.rest();
    drop(a);
    {
        let mut kept = memory.0.lock().expect("the memory");
        let items = &mut kept.index.as_mut().expect("a list").items;
        let best = items.iter_mut().find(|i| i.name == "Drive 2");
        let facts = best.expect("there").ghost.as_mut();
        facts.expect("a ghost").going = None;
    }
    silence(&memory, Some("Drive 2"));
    let mut a = with_game(&memory);
    a.on_built(track);
    assert_eq!(a.best_here(), (false, false), "not known yet");
    a.finish(5, 30);
    a.roll_out();
    a.says("Stored as Drive 5");
    for claim in ["first time", "New best", "than your best"] {
        assert!(!a.w.text.contains(claim), "{claim}: {}", a.w.text);
    }
}

/// A tab that goes leaves the drive behind with its built track, and the next visit stores it there.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_a_closed_tab_has_left_of_a_built_track() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let track = a.copy_of(OF);
    a.on_built(track);
    a.app.store_the_last();
    a.rest();
    a.finish(7, 0);
    let left = a.app.host.studio().before_it_goes().expect("free");
    let text = left::to_text(&left, left::ROOMS[0]).expect("some");
    drop(a);
    let (all, missing) = left::from_text(&text).expect("ours");
    assert_eq!((all.len(), missing), (1, 0));
    assert_eq!(all[0].0, track);
    let mut a = with_game(&memory);
    for (track, file) in all {
        assert!(a.app.host.shell().session().found_finished(track, &file));
    }
    a.rest();
    a.says("\"Drive 1\" was not stored yet when the page was closed the last time. It is now.");
    assert_eq!(a.items()[0].on.as_deref(), Some(track.name().as_str()));
    a.track(OF);
    assert!(a.names_there().is_empty());
    a.on_built(track);
    assert_eq!(a.names_there(), ["Drive 1"]);
}

/// Somebody tries the track that they are building, to the finish, and leaves in every way: nothing goes into the library or is left behind, nobody is asked,
/// nobody is raced, and no word of the hunt is there. Only the best time stays, in the track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_test_drive_is_never_stored() {
    type Way = fn(&mut App);
    let ways: [(&str, Way); 6] = [
        ("it rolls out", App::roll_out),
        ("R", |a| drop(a.call("drive.restart", json!({})))),
        ("back", |a| {
            drop(a.call("drive.back", json!({ "steps": 400 })));
        }),
        ("steps back", |a| {
            drop(a.call("drive.step", json!({ "steps": -400 })));
        }),
        ("the way back", |a| {
            a.turns(1);
            a.press("Back to building");
        }),
        ("a hidden page", |a| {
            let left = a.app.host.studio().before_it_goes().expect("free");
            assert!(left.is_empty());
        }),
    ];
    let memory = Memory::default();
    let mut a = with_game(&memory);
    // There is a best to race, but not here.
    let track = a.copy_of(OF);
    a.on_built(track);
    a.finish(1, 60);
    a.call("drive.stop", json!({}));
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1"]);
    a.call("build.open", json!({ "track": "t1" }));
    a.rest();
    for (what, way) in ways {
        a.press("Test drive");
        a.turn_until("the wheel", |a| {
            a.app.host.studio().read().drive.wheel().is_some()
        });
        a.turns(2);
        let is_there = to_the_line(&mut a.app.host.shell().session(), 3, 0);
        assert!(is_there, "{what}");
        a.turns(2);
        {
            let studio = a.app.host.studio();
            let s = studio.read();
            let w = s.drive.wheel().expect("at the wheel");
            assert!(w.is_test() && w.finish_raw().is_some());
            // So nothing says that it is being stored, the physics lab neither.
            assert!(!s.stores_this_drive());
            assert!(!s.races_my_best() && s.at_finish().is_none(), "{what}");
            assert_eq!(s.race.as_ref().expect("a race").on(&s.doc).count(), 0);
        }
        for never in [
            "Against",
            "Watch it",
            "tored as",
            "is stored",
            "than your best",
        ] {
            assert!(!a.w.text.contains(never), "{what}, {never}: {}", a.w.text);
        }
        way(&mut a);
        a.rest();
        if a.is_driving() {
            a.press("Back to building");
            a.rest();
        }
        assert_eq!(a.names_kept(), ["Drive 1"], "{what}");
        assert_eq!(a.app.host.unsaved(), Vec::<String>::new(), "{what}");
        let left = a.app.host.studio().before_it_goes().expect("free");
        assert!(left.is_empty(), "{what}");
        a.says(&format!("Your best time: {TIME}."));
    }
}

/// A puzzle as it is given: its finish is a puzzle's, also in the list, and not one of a race with the same blocks.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_puzzles_finish_is_stored_as_a_puzzles() {
    const PUZZLE: &str = "puz/easy/0";
    let all = crate::tracks::drive_tests::platform::drive_of(PUZZLE);
    let held: Vec<Buttons> = crate::test_drive::buttons(&all);
    let memory = Memory::default();
    let mut a = with_game(&memory);
    // Only one that is open can be built on.
    a.track(PUZZLE);
    let copy = a.copy_of(PUZZLE);
    a.take_the_wheel();
    let is_there = crate::test_drive::follow(&mut a.app.host.shell().session(), &held, None);
    assert!(is_there);
    a.roll_out();
    a.says("Your first time here: ");
    a.says("Stored as Drive 1");
    a.call("drive.stop", json!({}));
    a.rest();
    let item = a.items().remove(0);
    let kind = item.ghost.as_ref().and_then(|g| g.kind);
    assert_eq!(
        (item.on.as_deref(), kind),
        (Some(PUZZLE), Some(RaceKind::Puzzle))
    );
    assert_eq!(
        (a.names_there(), a.best_here().1),
        (vec!["Drive 1".to_owned()], true)
    );
    a.on_built(copy);
    assert_eq!((a.names_there(), a.best_here().1), (Vec::new(), false));
}

/// The window is closed right behind the line, with a track that has just been changed: it waits for both, and goes by itself. If nothing can be stored it asks
/// about both, once, and "Close anyway" is said of the track as it was then.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_window_waits_for_the_drive_and_the_track() {
    use egui::ViewportCommand::{CancelClose, Close};
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.call(
        "build.new",
        json!({ "environment": "stadium", "name": "Hill" }),
    );
    a.rest();
    let put = |a: &mut App, z: i32| {
        let block = json!({ "block": "sta/0x02", "cell": [8, 0, z], "rotation": 1 });
        a.call("build.place", json!({ "track": "t1", "blocks": [block] }));
    };
    a.finish(1, 0);
    let shut = memory.shut();
    put(&mut a, 11);
    let until_it_goes = |a: &mut App| {
        let patience = Patience::new();
        while !a.pass(false).contains(&Close) {
            assert!(!a.sees("Close anyway"), "{}", a.w.text);
            patience.check("it goes by itself");
        }
    };
    assert!(a.pass(true).contains(&CancelClose));
    a.pass(false);
    a.says("Storing what is not stored yet. Then the window closes by itself.");
    drop(shut);
    // First the drive is through, then the track: each lets it ask anew.
    for _ in 0..4 {
        until_it_goes(&mut a);
        if !a.pass(true).contains(&CancelClose) {
            break;
        }
    }
    assert!(!a.pass(true).contains(&CancelClose), "now it may");
    assert_eq!(a.names_kept(), ["Drive 1"]);
    let is_stored = |a: &App| {
        let session = a.app.host.shell().session();
        let record = session.state().building.record(1);
        record.expect("a track").kept() == tmds_session::build::TrackKept::Kept
    };
    assert!(is_stored(&a) && a.app.host.unsaved().is_empty());

    trouble(&memory, Some(Trouble::Full));
    a.app.desk.notices.clear();
    a.finish(2, 0);
    put(&mut a, 10);
    let asks = |a: &mut App| {
        let patience = Patience::new();
        a.pass(true);
        while !a.sees("Close anyway") {
            let told = a.pass(false);
            // The drive is through: it asks anew by itself.
            if told.contains(&Close) {
                a.pass(true);
            }
            patience.check("the question");
        }
        // Until it stands where it stays.
        a.rest();
    };
    asks(&mut a);
    a.says("the track \"Hill\"");
    a.says("Drive 2");
    a.press("Close anyway");
    // Something more is built before it is gone: nobody has said that this may go.
    put(&mut a, 9);
    a.app.desk.notices.clear();
    assert!(a.pass(true).contains(&CancelClose));
    asks(&mut a);
    a.press("Close anyway");
    assert!(!a.pass(true).contains(&CancelClose), "that is an answer");
}

/// A browser that gives no answer about the file of a track: it is there as soon as the storage answers again, and nobody has to load the page anew.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_that_got_no_answer_comes_later() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.copy_of(OF);
    a.app.store_the_last();
    a.rest();
    drop(a);
    {
        let mut kept = memory.0.lock().expect("the memory");
        let items = kept.index.iter().flat_map(|i| &i.items);
        let tracks: Vec<String> = items
            .filter(|i| i.kind == TRACK)
            .map(|i| i.file.clone())
            .collect();
        assert_eq!(tracks.len(), 1);
        kept.silent = tracks.into_iter().collect();
    }
    let mut a = with_game(&memory);
    let count = |a: &App| {
        let session = a.app.host.shell().session();
        session.state().doc.all_built().count()
    };
    assert_eq!(count(&a), 0);
    memory.0.lock().expect("the memory").silent.clear();
    a.finish(1, 0);
    a.roll_out();
    assert_eq!((count(&a), a.names_kept()), (1, vec!["Drive 1".to_owned()]));
}

/// Whoever has hunted for months has a library full of drives. A new track gets into it all the same, and the drives that wait are named as ever.
#[test]
#[ignore = "needs TMDS_ROM"]
fn drives_keep_out_no_new_track() {
    use crate::library::index::{FOR_TRACKS, MAX_KEPT};
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive_once(1, 0);
    // The game, and that one.
    many_drives(&memory, MAX_KEPT - FOR_TRACKS - 2);
    a.app.desk.library.load();
    a.rest();
    a.finish(2, 30);
    a.call("drive.stop", json!({}));
    a.rest();
    a.says("1 finished drive is not stored: the last 50 places in your library are kept for tracks you build.");
    assert!(a.sees("Make room\u{2026}"));
    a.copy_of(OF);
    let kept = |a: &App, kind: &str| {
        let index = a.app.desk.library.index().expect("a list");
        index.kept().filter(|i| i.kind == kind).count()
    };
    assert_eq!(kept(&a, TRACK), 1);
    assert_eq!(kept(&a, GHOST), MAX_KEPT - FOR_TRACKS - 1);
    // What somebody adds by hand is not kept out either.
    assert!(!a.app.desk.library.is_full());
}

/// The storage takes nothing more, and then the tab goes: the track is left behind like a finished drive, and the next visit stores it. Not if the box is not
/// ticked, nor as long as nobody knows whether it is.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_tab_goes_while_the_storage_refuses() {
    use crate::library::left_tracks::{Left as _, LeftTrack};
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.call(
        "build.new",
        json!({ "environment": "stadium", "name": "Hill" }),
    );
    a.rest();
    let put = |a: &mut App, z: i32| {
        let block = json!({ "block": "sta/0x02", "cell": [8, 0, z], "rotation": 1 });
        a.call("build.place", json!({ "track": "t1", "blocks": [block] }));
        a.rest();
    };
    for why in [Trouble::Refused, Trouble::Full, Trouble::Busy] {
        trouble(&memory, Some(why));
        put(&mut a, 11);
        assert!(a.app.may_leave_tracks(), "{why:?}");
        assert_eq!(a.app.host.studio().tracks_not_stored().len(), 1, "{why:?}");
        a.call("edit.undo", json!({}));
    }
    trouble(&memory, Some(Trouble::Refused));
    put(&mut a, 11);
    let files = a.app.host.studio().tracks_not_stored();
    let base = a.app.desk.library.index().and_then(|i| {
        let mut all = i.kept();
        all.find(|i| i.kind == TRACK).map(Item::meant)
    });
    let left = files.into_iter().map(|(_, bytes)| LeftTrack {
        base: base.clone(),
        bytes,
    });
    let text = LeftTrack::to_text(&left.collect::<Vec<_>>());
    a.app.desk.library.choose(false);
    a.turns(2);
    assert!(!a.app.may_leave_tracks(), "the box is not ticked");
    drop(a);

    trouble(&memory, None);
    memory.0.lock().expect("the memory").settings = None;
    let mut a = with_game(&memory);
    a.app.desk.built.left = LeftTrack::from_text(&text).expect("ours");
    a.rest();
    let list = a.call("build.list", json!({ "names": true }));
    let all = list["tracks"].as_array().expect("a list");
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(
        (&all[0]["name"], &all[0]["blocks"]),
        (&json!("Hill"), &json!(2))
    );
    assert!(a.app.host.unsaved().is_empty());
    drop(a);
    // Nobody knows the box.
    memory.0.lock().expect("the memory").on_load = Some(Trouble::Busy);
    let mut a = App::with([1280, 1000], Box::new(memory.clone()));
    a.rest();
    assert!(!a.app.may_leave_tracks());
}

/// A track with drives goes into the recycle bin, comes back, and is deleted for good: the drives stay, and it is always said where their track is.
#[test]
#[ignore = "needs TMDS_ROM"]
fn drives_say_where_their_track_is() {
    const BINNED: &str = "which is in the recycle bin";
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let track = a.copy_of(OF);
    a.on_built(track);
    a.finish(1, 0);
    a.call("drive.restart", json!({}));
    a.finish(2, 20);
    a.call("drive.stop", json!({}));
    a.rest();
    // One of the game's own track is none of these.
    a.track(OF);
    a.finish(3, 0);
    a.call("drive.stop", json!({}));
    a.rest();
    a.app.host.studio().wish(tmds_session::Wish::BinTrack(1));
    a.rest();
    let bin_of = |a: &App| -> Vec<Meant> {
        let index = a.app.desk.library.index().expect("a list");
        index.binned().map(Item::meant).collect()
    };
    let first = a.items()[0].file.clone();
    // At once, and in another visit, in which its file has to be read for that.
    for again in [false, true] {
        if again {
            a.app.store_the_last();
            drop(a);
            a = with_game(&memory);
        }
        assert_eq!((a.items().len(), bin_of(&a).len()), (3, 1));
        a.go_to_library();
        a.turns(2);
        let of_it = |a: &App| a.w.text.matches(BINNED).count();
        assert!(of_it(&a) > 0, "{again}: {}", a.w.text);
        a.app.desk.notices.clear();
        a.app.watch(&first);
        a.turns(3);
        a.says("It was driven on a track of yours that is in the recycle bin. Put that back to watch it.");
        assert!(a.sees("Open the recycle bin"));
        a.app.desk.notices.clear();
    }
    let ctx = a.w.ctx.clone();
    a.app.act(&pages::Act::AskDelete(bin_of(&a)), &ctx);
    a.turns(3);
    a.says("2 drives were made on it. They stay in your library, but can't be watched without that track.");
    a.press("Not now");
    a.rest();
    a.app.act(&pages::Act::PutBack(bin_of(&a)), &ctx);
    a.rest();
    a.go_to_library();
    a.turns(2);
    assert!(!a.w.text.contains(BINNED));
    a.on_built(track);
    assert_eq!(a.names_there().len(), 2);
    let number = {
        let session = a.app.host.shell().session();
        let all = session.track_versions();
        *all.keys().next().expect("a track")
    };
    a.app
        .host
        .studio()
        .wish(tmds_session::Wish::BinTrack(number));
    a.rest();
    a.app.act(&pages::Act::AskDelete(bin_of(&a)), &ctx);
    a.turns(40);
    a.press("Delete it for good");
    a.rest();
    assert_eq!(
        (a.items().len(), bin_of(&a).len()),
        (3, 0),
        "the drives stay"
    );
    // It was still the one that is looked at.
    a.track(OF);
    a.go_to_library();
    a.turns(2);
    a.says("on a track that somebody has built, in none of the open saves");
}
