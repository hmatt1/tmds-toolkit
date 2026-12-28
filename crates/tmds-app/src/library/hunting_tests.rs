//! Finished drives that go into the library by themselves, in the whole app (`docs/studio/hunting.md` 3 and 8).

use std::collections::HashSet;

use tmds_core::ghosts::Ghost;
use tmds_session::Fate;
use tmds_sim::ghost::{Extra, read_extra};

use super::*;
use crate::app::flow::Do;
use crate::library::index::{DRIVE, FILE, FOR_TRACKS, Index, MAX_KEPT, Meant, NewItem};
use crate::library::left;
use crate::test_drive::{TIME, to_the_line};

/// Messages, on every page.
#[path = "messages_tests.rs"]
mod messages_tests;
/// The same on tracks that somebody has built, and what is not stored: test drives.
#[path = "hunting_on_built_tests.rs"]
mod on_built;
/// How often somebody has begun.
#[path = "tries_tests.rs"]
mod tries_tests;

impl App {
    /// Turns with real time in them.
    fn seconds(&mut self, seconds: f64) {
        for _ in 0..(seconds * 60.0) as usize {
            self.app.host.turn_by(&self.w.ctx, 1.0 / 60.0);
            self.frames(1);
        }
    }

    fn take_the_wheel(&mut self) {
        self.call("drive.start", json!({}));
        self.turn_until("the wheel", |a| {
            a.app.host.studio().read().drive.wheel().is_some()
        });
        self.call("drive.pause", json!({}));
        self.call("drive.step", json!({ "steps": 1 }));
        self.turns(2);
        // The first time a card shows the keys. Whoever has pressed one never sees it again.
        if self.sees("How to drive") {
            self.press("Close");
            self.turns(2);
        }
    }

    /// Just behind the line: the car still rolls.
    fn finish(&mut self, n: usize, lifts: usize) {
        if !self.is_driving() {
            self.take_the_wheel();
        }
        let is_there = to_the_line(&mut self.app.host.shell().session(), n, lifts);
        assert!(is_there, "it does not get to the finish");
    }

    /// And until the race is over.
    fn roll_out(&mut self) {
        self.call("drive.resume", json!({}));
        self.seconds(4.0);
        self.rest();
    }

    fn is_driving(&self) -> bool {
        self.app.host.studio().read().drive.is_on()
    }

    fn fate(&self) -> Option<Fate> {
        let studio = self.app.host.studio();
        let s = studio.read();
        s.at_finish().map(|a| a.fate)
    }

    /// Every ghost in the storage with its name, in the order of the list.
    fn written(&self, memory: &Memory) -> Vec<(String, Vec<u8>)> {
        let kept = memory.0.lock().expect("the memory");
        let items = kept.index.iter().flat_map(|i| &i.items);
        let ghosts = items.filter(|i| i.kind == GHOST);
        ghosts
            .map(|i| (i.name.clone(), kept.files[&i.file].clone()))
            .collect()
    }
}

/// At which step of the countdown the horn sounds: which of them it is.
fn which(file: &[u8]) -> usize {
    let g = Ghost::decode(file).expect("a ghost");
    let Extra::Good(b) = read_extra(file, &g) else {
        panic!("no buttons");
    };
    let horn = |b: &tmds_session::Buttons| b.has(tmds_session::Buttons::HORN);
    b.buttons.iter().position(horn).expect("a horn") - 20
}

fn trouble(memory: &Memory, what: Option<Trouble>) {
    memory.0.lock().expect("the memory").on_keep = what;
}

const ONLY: &str = "not stored:";

/// Finish, and nothing has to be clicked: it says the time, the medal, and what it is stored as. No card, no message, no step. It fits every width.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_finish_is_stored_without_a_click() {
    for width in [1280, 1000, 390] {
        let memory = Memory::default();
        let mut a = App::with([width, 1000], Box::new(memory.clone()));
        a.open(&rom_path());
        a.app.desk.notices.clear();
        a.rest();
        a.finish(0, 0);
        a.turns(1);
        a.says(TIME);
        a.says("gold medal");
        a.says("It is stored in a moment");
        assert!(a.sees("Watch") && !a.sees("Pause"), "{}", a.w.text);
        a.roll_out();
        a.says("Stored as Drive 1");
        assert!(a.is_driving() && a.app.desk.notices.is_empty());
        for never in ["Keep it", "Drive again", "Leave", ONLY, "not stored"] {
            assert!(!a.w.text.contains(never), "{never}: {}", a.w.text);
        }
        for button in ["Restart", "Watch", "Back 2 s", "Stop", "Keys", "Sound"] {
            let place = a.w.places.iter().rfind(|p| p.0 == button);
            let place = place.unwrap_or_else(|| panic!("{width}: no {button}")).1;
            assert!(place.left() >= 0.0 && place.right() <= width as f32);
        }
        let item = a.items().remove(0);
        assert_eq!(
            (item.name.as_str(), item.on.as_deref(), item.from.as_deref()),
            ("Drive 1", Some("sta/practice/0"), Some(DRIVE))
        );
        let file = &a.written(&memory)[0].1;
        let g = Ghost::decode(file).expect("a ghost");
        let Extra::Good(b) = read_extra(file, &g) else {
            panic!("no buttons");
        };
        assert_eq!(b.not_in_one_go(), Some(0));
        assert_eq!(a.app.host.unsaved(), Vec::<String>::new());
        // Ctrl+Z has nothing to take back.
        a.undo_key();
        assert_eq!(a.names_kept(), ["Drive 1"]);
        a.press("Watch");
        a.rest();
        assert_eq!(a.watched().as_deref(), Some("Drive 1"));
        assert!(!a.is_driving() && a.app.host.studio().read().stage.transport.playing);
        assert_eq!(a.names_kept(), ["Drive 1"], "it is one drive");
    }
}

/// Each way out, right behind the line and after it has rolled out: it is stored once. "Stop" asks nothing.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_way_out_stores_it() {
    type Way = fn(&mut App);
    let ways: [(&str, Way); 8] = [
        ("R", |a| drop(a.call("drive.restart", json!({})))),
        ("back", |a| {
            drop(a.call("drive.back", json!({ "steps": 400 })));
        }),
        ("Stop", |a| {
            a.turns(1);
            a.press("Stop");
            a.rest();
            assert!(!a.is_driving(), "it asks nothing");
        }),
        ("Watch", |a| {
            // Not in the first half second.
            a.frames(40);
            a.press("Watch");
            a.rest();
            assert_eq!(a.watched().as_deref(), Some("Drive 1"));
        }),
        ("another track", |a| a.track("des/easy/1")),
        ("the game", |a| {
            a.app.host.drives_may_go = true;
            a.app.act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx);
        }),
        ("another view", |a| a.visit("Cars")),
        ("a hidden page", |a| {
            let left = a.app.host.studio().before_it_goes().expect("free");
            assert_eq!(
                left.len(),
                1,
                "it is there for a page that never comes back"
            );
        }),
    ];
    for rolls_out in [false, true] {
        for (what, way) in &ways {
            if rolls_out && *what == "a hidden page" {
                continue;
            }
            let memory = Memory::default();
            let mut a = with_game(&memory);
            a.finish(3, 0);
            if rolls_out {
                a.roll_out();
            }
            way(&mut a);
            a.rest();
            // Somebody stops afterwards, wherever they are.
            drop(
                a.app
                    .host
                    .shell()
                    .session()
                    .call(Caller::Person, "drive.stop", json!({})),
            );
            a.rest();
            let all = a.written(&memory);
            let names: Vec<&str> = all.iter().map(|w| w.0.as_str()).collect();
            assert_eq!(names, ["Drive 1"], "{what}, {rolls_out}");
            assert_eq!(which(&all[0].1), 3);
            assert!(a.app.host.unsaved().is_empty(), "{what}");
        }
    }
}

/// The storage fails at the twentieth and works again at the forty-eighth, with R all the time: all of them are there in the end, in order, none twice. As long
/// as it fails, a line says how many are only here, and so does the question before the window closes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn storage_that_fails_for_a_while_loses_none() {
    for why in [Trouble::Full, Trouble::Busy, Trouble::Refused] {
        let memory = Memory::default();
        let mut a = with_game(&memory);
        for n in 1..=48 {
            if n == 20 {
                // Those before it are written.
                a.rest();
                trouble(&memory, Some(why));
            }
            if n == 48 {
                trouble(&memory, None);
            }
            a.finish(n, 0);
            a.call("drive.restart", json!({}));
            // Whoever is quick does not wait for the disk.
            a.turns(if n % 3 == 0 { 1 } else { 4 });
            if n == 21 {
                a.rest();
                a.says("2 finished drives are not stored");
                a.says(if why == Trouble::Full {
                    "there is no room left on this device"
                } else {
                    "they can't be stored just now"
                });
                assert_eq!(a.names_kept().len(), 19);
                assert_eq!(a.app.host.unsaved(), ["Drive 20", "Drive 21"]);
            }
            if n == 47 {
                a.rest();
                a.says("28 finished drives are not stored");
                assert_eq!(a.app.host.unsaved().len(), 28);
                assert_eq!(a.w.text.matches("could not").count(), 0, "one line");
            }
        }
        a.rest();
        assert!(!a.w.text.contains(ONLY), "{}", a.w.text);
        let all = a.written(&memory);
        let order: Vec<usize> = all.iter().map(|w| which(&w.1)).collect();
        assert_eq!(order, (1..=48).collect::<Vec<_>>(), "{why:?}");
        let names: Vec<String> = (1..=48).map(|n| format!("Drive {n}")).collect();
        assert_eq!(a.names_kept(), names);
        assert!(a.app.host.unsaved().is_empty());
    }
}

/// What makes room, or brings somebody back to the window, is reason enough to try again: nobody has to finish once more.
#[test]
#[ignore = "needs TMDS_ROM"]
fn it_is_tried_again_when_there_is_room() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.finish(1, 0);
    a.roll_out();
    a.app.remove(&pages::Thing::Stored(a.items()[0].id.clone()));
    a.rest();
    a.app.desk.notices.clear();
    trouble(&memory, Some(Trouble::Full));
    a.finish(2, 0);
    a.roll_out();
    assert_eq!(a.fate(), Some(Fate::OnlyHere));
    a.says("Drive 2 is not stored");
    a.says("1 finished drive is not stored: there is no room left on this device.");
    // The line itself leads to the bin, with the question that is there for that.
    trouble(&memory, None);
    let empty = a.w.places.iter().map(|p| p.0.clone());
    let empty: Vec<String> = empty.filter(|t| t.starts_with("Empty the bin (")).collect();
    a.press(&empty[0]);
    a.turns(2);
    a.says("Delete \"Drive 1\" for good?");
    a.press("Delete it for good");
    a.rest();
    assert_eq!(
        (a.names_kept(), a.fate()),
        (vec!["Drive 2".into()], Some(Fate::Stored))
    );
    a.says("Stored as Drive 2");
    assert!(!a.w.text.contains(ONLY));
}

/// The library has all things that it can have besides tracks: nothing is lost, the line says what is the matter, and moving something to the bin lets the next one in.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_full_library_holds_what_comes() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let new = |n: usize| NewItem {
        kind: crate::library::index::MODEL,
        name: format!("Model {n}"),
        file: format!("{n:040x}"),
        len: 5,
        source: None,
        ghost: None,
        block: None,
        pack: None,
        on: None,
        look: None,
        from: None,
        by_itself: false,
    };
    {
        let mut kept = memory.0.lock().expect("the memory");
        let kept = &mut *kept;
        let index = kept.index.as_mut().expect("a list");
        for n in index.items.len()..MAX_KEPT - FOR_TRACKS {
            let bytes = format!("m{n:04}").into_bytes();
            let file = sha1_smol::Sha1::from(&bytes).digest().to_string();
            index
                .apply(
                    &Edit::Keep(NewItem {
                        file: file.clone(),
                        ..new(n)
                    }),
                    1,
                )
                .expect("keeps");
            kept.files.insert(file, bytes);
        }
    }
    a.app.desk.library.load();
    a.rest();
    for n in 1..=3 {
        a.finish(n, 0);
        a.call("drive.restart", json!({}));
        a.rest();
    }
    a.says("3 finished drives are not stored: the last 50 places in your library are kept for tracks you build.");
    assert_eq!((a.names_kept().len(), a.app.host.unsaved().len()), (0, 3));
    assert!(
        !a.sees("Make room\u{2026}"),
        "nobody clicks while they drive"
    );
    a.call("drive.pause", json!({}));
    a.turns(3);
    a.press("Make room\u{2026}");
    a.turns(2);
    assert!(a.app.desk.page == Page::Library);
    for n in 1..=2 {
        let index = a.app.desk.library.index().expect("a list");
        let model = index.kept().find(|i| i.kind != "game").expect("one");
        let thing = pages::Thing::Stored(model.id.clone());
        a.app.remove(&thing);
        a.rest();
        let names: Vec<String> = (1..=n).map(|n| format!("Drive {n}")).collect();
        assert_eq!(a.names_kept(), names);
    }
    a.says("1 finished drive is not stored: the last 50 places in your library are kept for tracks you build.");
}

/// All that are only here go into one file, a library that can be added like any other. On a computer it is known that the file is there: nobody is asked any more.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_is_only_here_can_be_saved_as_a_file() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    trouble(&memory, Some(Trouble::Full));
    for n in 1..=3 {
        a.finish(n, 0);
        a.call("drive.restart", json!({}));
        a.rest();
    }
    a.call("drive.pause", json!({}));
    a.turns(3);
    a.press("Save them as a file");
    a.rest();
    let (name, bytes) = a.app.desk.hunt.saver().saved.pop().expect("a file");
    assert!(
        name.starts_with("TMDS library") && name.contains("not stored"),
        "{name}"
    );
    let bundle = crate::library::bundle::Bundle::read(bytes).expect("reads");
    let names: Vec<&str> = bundle.things.iter().map(|t| t.new.name.as_str()).collect();
    assert_eq!(names, ["Drive 1", "Drive 2", "Drive 3"]);
    assert!(!a.w.text.contains(ONLY) && a.app.host.unsaved().is_empty());
    // One more is not in it.
    a.finish(4, 0);
    a.call("drive.restart", json!({}));
    a.rest();
    a.says("1 finished drive is not stored");
    // They go into the library all the same as soon as that can be.
    trouble(&memory, None);
    a.finish(5, 0);
    a.call("drive.restart", json!({}));
    a.rest();
    assert_eq!(a.names_kept().len(), 5);
}

/// The switch is off, or the box is not ticked, or this computer keeps nothing: the card, and everything as it was.
#[test]
#[ignore = "needs TMDS_ROM"]
fn without_it_everything_is_as_before() {
    for how in ["the switch", "the box", "no storage"] {
        let memory = Memory::default();
        if how == "no storage" {
            let mut kept = memory.0.lock().expect("the memory");
            kept.always = Some(Trouble::Refused);
            // Long after the first pictures.
            kept.takes = std::time::Duration::from_millis(60);
        }
        let mut a = with_game(&memory);
        match how {
            "the switch" => {
                a.take_the_wheel();
                a.press("Keys");
                a.turns(2);
                a.press("Store finished drives");
                a.turns(2);
                a.press("Close");
            }
            "the box" => a.app.desk.library.choose(false),
            _ => {}
        }
        a.rest();
        a.app.desk.notices.clear();
        a.finish(1, 0);
        a.roll_out();
        for button in ["Keep it", "Drive again", "Watch", "Leave"] {
            assert!(a.sees(button), "{how}: {button}\n{}", a.w.text);
        }
        assert!(!a.w.text.contains("Stored as") && a.names_kept().is_empty());
        assert_eq!(a.unsaved(), ["your last drive"], "{how}");
        a.call("drive.restart", json!({}));
        a.turns(2);
        a.says(&format!("Keep the last drive ({TIME})"));
        a.call("drive.stop", json!({}));
        a.rest();
        a.press("Keep the last drive");
        a.rest();
        assert_eq!(a.names_there(), ["Drive 1"]);
        assert_eq!(a.names_kept().len(), usize::from(how == "the switch"));
        if how == "the switch" {
            // It is off the next time, too.
            drop(a);
            let mut a = with_game(&memory);
            a.finish(2, 0);
            a.roll_out();
            assert!(a.sees("Keep it"));
        }
    }
}

/// The box is unticked while some are only here: nothing more is written, and the line says why. Ticked again, they go in.
#[test]
#[ignore = "needs TMDS_ROM"]
fn an_unticked_box_counts_for_those_that_wait() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    trouble(&memory, Some(Trouble::Busy));
    a.finish(1, 0);
    a.call("drive.restart", json!({}));
    a.rest();
    trouble(&memory, None);
    a.app.desk.library.choose(false);
    a.rest();
    a.says("1 finished drive is not stored: you have chosen to store no files.");
    assert!(a.names_kept().is_empty());
    let left = a.app.host.studio().before_it_goes().expect("free");
    assert!(left.is_empty(), "nor is it left for the next visit");
    a.app.desk.library.choose(true);
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1"]);
}

/// Forty in one go and then one after the other: the newest five and the best are on the track, all are in the library, and nothing takes any of them for one that somebody has removed.
#[test]
#[ignore = "needs TMDS_ROM"]
fn many_drives_leave_the_newest_on_the_track() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    for n in 1..=40 {
        a.finish(n, 0);
        a.call("drive.restart", json!({}));
        a.turns(3);
    }
    a.call("drive.stop", json!({}));
    a.rest();
    // All are as fast as the first one, so that is the best.
    let newest = |n: usize| -> Vec<String> {
        let all = [1].into_iter().chain(n - 4..=n);
        all.map(|i| format!("Drive {i}")).collect()
    };
    assert_eq!(a.names_there(), newest(40));
    for n in 41..=52 {
        a.finish(n, 0);
        a.call("drive.stop", json!({}));
        a.rest();
        assert_eq!(a.names_there(), newest(n), "after {n}");
    }
    assert_eq!(a.names_kept().len(), 52);
    let index = a.app.desk.library.index().expect("a list");
    assert_eq!(index.binned().count(), 0);
    assert!(a.app.desk.notices.is_empty() && !a.w.text.contains("not stored"));
    // Ctrl+Z five times takes away none, and neither is any of them a step.
    for _ in 0..5 {
        drop(
            a.app
                .host
                .shell()
                .session()
                .call(Caller::Person, "edit.undo", json!({})),
        );
        a.rest();
    }
    assert_eq!((a.names_kept().len(), a.names_there()), (52, newest(52)));
    // One that somebody has named stays, and one that somebody follows.
    let first = a.on_track()[1].0;
    a.call(
        "ghosts.set",
        json!({ "ghosts": format!("g{first}"), "name": "Mine" }),
    );
    a.rest();
    for n in 53..=60 {
        a.finish(n, 0);
        a.call("drive.stop", json!({}));
        a.rest();
    }
    let there = a.names_there();
    let mut want = newest(60);
    want.insert(1, "Mine".into());
    assert_eq!(there, want);
}

/// Two windows at one library: both store, and nothing is lost, whatever they call them.
#[test]
#[ignore = "needs TMDS_ROM"]
fn two_windows_store_side_by_side() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let mut b = with_game(&memory);
    for n in 1..=4 {
        for (k, w) in [&mut a, &mut b].into_iter().enumerate() {
            w.finish(10 * n + k, 0);
            w.call("drive.restart", json!({}));
            w.turns(2);
        }
    }
    a.rest();
    b.rest();
    let mut all: Vec<usize> = a.written(&memory).iter().map(|w| which(&w.1)).collect();
    all.sort_unstable();
    assert_eq!(all, [10, 11, 20, 21, 30, 31, 40, 41]);
}

/// The window is closed right behind the line, and the disk is slow: it waits for that, by itself. If nothing can be written, it asks.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_window_waits_until_it_is_written() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.finish(1, 0);
    let shut = memory.shut();
    assert!(a.app.waits_for_finished(&a.w.ctx.clone()) && !a.app.can_close_now(&a.w.ctx.clone()));
    a.turns(3);
    assert!(
        !a.app.can_close_now(&a.w.ctx.clone()),
        "it is still being written"
    );
    drop(shut);
    a.rest();
    assert!(
        a.app.can_close_now(&a.w.ctx.clone()) && !a.app.can_close_now(&a.w.ctx.clone()),
        "once"
    );
    assert_eq!(a.names_kept(), ["Drive 1"]);
    assert!(a.app.host.unsaved().is_empty());
    // One that cannot be.
    trouble(&memory, Some(Trouble::Full));
    a.finish(2, 0);
    assert!(a.app.waits_for_finished(&a.w.ctx.clone()));
    a.rest();
    assert!(a.app.can_close_now(&a.w.ctx.clone()));
    assert!(
        !a.app.waits_for_finished(&a.w.ctx.clone()),
        "the question comes now"
    );
    assert_eq!(a.app.host.unsaved(), ["Drive 2"]);
}

/// A tab has left one behind: the next visit stores it, once, and says so.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_a_closed_tab_has_left_is_stored() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.finish(7, 0);
    let left = a.app.host.studio().before_it_goes().expect("free");
    let text = left::to_text(&left, left::ROOMS[0]).expect("some");
    // It goes without another frame.
    drop(a);
    let mut a = with_game(&memory);
    assert!(a.names_kept().is_empty());
    let find = |a: &App| {
        for (track, file) in left::from_text(&text).expect("ours").0 {
            assert!(a.app.host.shell().session().found_finished(track, &file));
        }
    };
    find(&a);
    a.rest();
    a.says("\"Drive 1\" was not stored yet when the page was closed the last time. It is now.");
    assert_eq!(
        (a.names_kept(), a.names_there()),
        (vec!["Drive 1".into()], vec!["Drive 1".into()])
    );
    // The other tab was still there, and has stored it as well.
    a.app.desk.notices.clear();
    find(&a);
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1"]);
    assert!(a.app.desk.notices.is_empty());
}

/// Where a ghost is from is written with it, and never guessed.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_list_knows_where_a_ghost_is_from() {
    let dir = Folder::new("whence");
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.finish(1, 0);
    a.call("drive.stop", json!({}));
    a.rest();
    a.drive(120);
    let file = a.written(&memory)[0].1.clone();
    let medal = medal("sta/practice/0", Medal::Silver);
    a.open(&dir.file("From a friend.ghost", &medal));
    a.rest();
    let from = |a: &App| -> Vec<Option<String>> { a.items().into_iter().map(|i| i.from).collect() };
    let of = |s: &str| Some(s.to_owned());
    assert_eq!(from(&a), [of(DRIVE), of(DRIVE), of(FILE)]);
    // The same drive again as a file is still the person's own.
    a.open(&dir.file("Again.ghost", &file));
    a.rest();
    assert_eq!(from(&a).len(), 3);
    // What is passed on says it, too: whoever reads it decides what that is worth.
    let index: Index = a.app.desk.library.index().expect("a list").only(|_| true);
    let ghosts = index.items.into_iter().filter(|i| i.kind == GHOST);
    let passed_on: Vec<_> = ghosts.map(|i| i.from).collect();
    assert_eq!(passed_on, [of(DRIVE), of(DRIVE), of(FILE)]);
    // A program's is told apart.
    let script = Caller::Connection(3);
    let call = |a: &App, name: &str, params: Json| {
        let done = a.app.host.shell().session().call(script, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
    };
    call(&a, "drive.start", json!({}));
    a.turn_until("the wheel", |a| {
        a.app.host.studio().read().drive.wheel().is_some()
    });
    call(&a, "drive.step", json!({ "steps": 300 }));
    call(&a, "drive.stop", json!({ "keep": true }));
    a.rest();
    // It waits for the person. It is a program's also once they have kept it.
    assert_eq!(from(&a).len(), 3);
    let number = a.on_track().last().expect("the program's").0;
    a.app.host.studio().wish(tmds_session::Wish::Keep(number));
    a.rest();
    assert_eq!(from(&a), [of(DRIVE), of(DRIVE), of(FILE), of("program")]);
}

impl App {
    /// The numbers of the ghosts that are on the track while somebody watches, and switched on.
    fn ticked(&self) -> Vec<String> {
        let studio = self.app.host.studio();
        let s = studio.read();
        let there = self.on_track().into_iter();
        there.filter(|g| s.doc.shown(g.0)).map(|g| g.1).collect()
    }

    /// One more finish, and back to watching.
    fn drive_once(&mut self, n: usize, lifts: usize) {
        self.finish(n, lifts);
        self.call("drive.stop", json!({}));
        self.rest();
    }

    fn ctrl_z(&mut self) {
        let mut session = self.app.host.shell().session();
        drop(session.call(Caller::Person, "edit.undo", json!({})));
        drop(session);
        self.rest();
    }

    fn froms(&self) -> Vec<Option<String>> {
        self.items().into_iter().map(|i| i.from).collect()
    }
}

fn some(s: &str) -> Option<String> {
    Some(s.to_owned())
}

/// What was stored by itself is there without a tick, but for the best. A tick is remembered, and is no reason to stay for ever.
#[test]
#[ignore = "needs TMDS_ROM"]
fn only_the_best_drives_along_unasked() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    // The second one is the fastest.
    for (n, lifts) in [(1, 30), (2, 0), (3, 20), (4, 25)] {
        a.drive_once(n, lifts);
    }
    assert_eq!(a.names_there().len(), 4);
    assert_eq!(a.ticked(), ["Drive 2"]);
    let third = a.on_track()[2].0;
    let set = |on: bool| json!({ "ghosts": format!("g{third}"), "shown": on });
    a.call("ghosts.set", set(true));
    a.rest();
    assert_eq!(a.ticked(), ["Drive 2", "Drive 3"]);
    for n in 5..=9 {
        a.drive_once(n, 40);
    }
    // Neither the tick nor its step keeps it here.
    let there = [
        "Drive 2", "Drive 5", "Drive 6", "Drive 7", "Drive 8", "Drive 9",
    ];
    assert_eq!(a.names_there(), there);
    assert_eq!(a.ticked(), ["Drive 2"]);
    // When it comes again it is as the person has left it.
    a.app.host.studio().wish(tmds_session::Wish::Older);
    a.rest();
    assert_eq!(a.names_there().len(), 9);
    assert_eq!(a.ticked(), ["Drive 2", "Drive 3"]);
}

/// Ghosts that somebody cares about are not pushed off their track by one's own drives.
#[test]
#[ignore = "needs TMDS_ROM"]
fn drives_take_no_place_from_others() {
    let dir = Folder::new("cared_for");
    let memory = Memory::default();
    let mut a = with_game(&memory);
    for m in [Medal::Gold, Medal::Silver, Medal::Bronze] {
        let file = dir.file(&format!("{}.ghost", m.name()), &medal("sta/practice/0", m));
        a.open(&file);
        a.rest();
    }
    let friends = a.names_there();
    assert_eq!(friends.len(), 3);
    for n in 1..=9 {
        a.drive_once(n, 0);
    }
    let there = a.names_there();
    assert!(friends.iter().all(|f| there.contains(f)), "{there:?}");
    assert_eq!(there.len(), 3 + 6);
    // Nor the next time.
    drop(a);
    {
        // And six of the drives have got names since.
        let mut kept = memory.0.lock().expect("the memory");
        let items = &mut kept.index.as_mut().expect("a list").items;
        for i in items.iter_mut() {
            if let Some(n @ 2..=7) = i.name.strip_prefix("Drive ").and_then(|n| n.parse().ok()) {
                i.name = format!("Line {n}");
            }
        }
    }
    let mut a = with_game(&memory);
    let count = |a: &App, what: &str| {
        let there = a.names_there();
        there.iter().filter(|n| n.starts_with(what)).count()
    };
    // The newest five of those, and of one's own drives all three that are left.
    assert_eq!((count(&a, "Line "), count(&a, "Drive ")), (5, 3));
    a.app.host.studio().wish(tmds_session::Wish::Older);
    a.rest();
    assert_eq!((count(&a, "Line "), a.names_there().len()), (6, 12));
    // They are looked at in another visit to the track: whoever has brought them wants them.
    a.track("sta/practice/1");
    a.track("sta/practice/0");
    a.drive_once(10, 0);
    assert_eq!((count(&a, "Line "), a.names_there().len()), (6, 13));
    // Six of a friend's that are added one after the other are all there.
    let files = a.written(&memory);
    let memory = Memory::default();
    let mut b = with_game(&memory);
    for (n, (_, file)) in files.iter().skip(3).take(6).enumerate() {
        b.open(&dir.file(&format!("Friend {n}.ghost"), file));
        b.rest();
    }
    b.drive_once(20, 0);
    assert_eq!((count(&b, "Friend "), b.names_there().len()), (6, 7));
}

/// While somebody drives, nothing that comes by itself moves the picture. It waits until the car stands, and a question lies over it at once.
#[test]
#[ignore = "needs TMDS_ROM"]
fn messages_do_not_move_the_picture() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.app.desk.hunt.as_in_a_browser = true;
    a.take_the_wheel();
    a.call("drive.restart", json!({}));
    a.call("drive.resume", json!({}));
    a.seconds(0.2);
    // The clock of the race is where it is if the picture is as high as it was.
    let place = |a: &App| {
        let find = |t: &str| a.w.places.iter().rfind(|p| p.0 == t).map(|p| p.1.top());
        (find("Restart"), find("Stop"))
    };
    let before = place(&a);
    assert!(before.1.is_some());
    a.app.notice("Something has come.".into(), false, None);
    a.seconds(0.1);
    assert!(!a.sees("Something has come."));
    assert_eq!(place(&a), before);
    trouble(&memory, Some(Trouble::Busy));
    a.finish(1, 0);
    a.call("drive.restart", json!({}));
    a.call("drive.resume", json!({}));
    a.rest();
    a.says("1 finished drive is not stored:");
    assert!(!a.sees("Save it as a file"), "nobody clicks now");
    assert_eq!(place(&a).1, before.1);
    a.app
        .notice("Close it?".into(), true, Some(Do::CloseWindow));
    a.turns(4);
    assert!(a.sees("Close it?") && !a.sees("Something has come."));
    a.call("drive.pause", json!({}));
    a.turns(3);
    assert!(a.sees("Something has come.") && a.sees("Save it as a file"));
    // Not over the times at the top, nor over the clock at the bottom.
    let said = a.w.places.iter().find(|p| p.0 == "Something has come.");
    let said = said.expect("there").1;
    assert!(said.top() > 500.0 && said.bottom() < 880.0, "{said:?}");
    // An open card is on top of everything.
    a.press("Keys");
    a.turns(3);
    assert!(a.sees("How to drive") && !a.sees("Something has come."));
    a.press("Close");
    a.turns(3);
    assert!(a.sees("Something has come."));
    assert_eq!(place(&a).1, before.1);
    // Watching, there is a bar of its own again.
    a.call("drive.stop", json!({}));
    a.turns(3);
    assert!(a.sees("Something has come."));
}

/// The first drive in a browser is worth a word. Not for somebody who has had ghosts here for long.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_first_drive_is_the_first() {
    for has_one in [false, true] {
        let dir = Folder::new("first");
        let memory = Memory::default();
        let mut a = with_game(&memory);
        if has_one {
            a.open(&dir.file("Old.ghost", &medal("sta/practice/0", Medal::Gold)));
            a.rest();
        }
        a.app.desk.hunt.as_in_a_browser = true;
        a.app.desk.notices.clear();
        a.finish(1, 0);
        a.roll_out();
        assert_eq!(a.w.text.contains("Your first drive is stored"), !has_one);
        a.app.desk.notices.clear();
        a.finish(2, 0);
        a.roll_out();
        assert!(!a.w.text.contains("Your first drive"));
    }
}

/// Where nothing can be stored the switch does not say that it is.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_switch_is_grey_where_nothing_is_stored() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.take_the_wheel();
    a.press("Keys");
    a.turns(3);
    let why = "Your library stores nothing at the moment.";
    assert!(!a.w.text.contains(why));
    a.app.desk.library.choose(false);
    a.rest();
    a.says(why);
    a.press("Store finished drives");
    a.turns(2);
    let wants = |a: &App| a.app.host.studio().read().wants_finished_stored();
    assert!(wants(&a));
    a.app.desk.library.choose(true);
    a.rest();
    assert!(!a.w.text.contains(why));
    a.press("Store finished drives");
    a.turns(2);
    assert!(!wants(&a));
}

/// On the page Library the newest comes first.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_newest_is_at_the_top() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    for n in 1..=3 {
        a.drive_once(n, 0);
    }
    a.app.desk.page = Page::Library;
    a.turns(3);
    let top = |t: &str| {
        let place = a.w.places.iter().find(|p| p.0.starts_with(t));
        place.unwrap_or_else(|| panic!("{t}: {}", a.w.text)).1.top()
    };
    let order = [
        "Add a file",
        "Export my library",
        "Drive 3",
        "Drive 2",
        "Drive 1",
    ]
    .map(top);
    assert!(order.is_sorted_by(|a, b| a < b), "{order:?}");
    // What is not stored is on top of them.
    trouble(&memory, Some(Trouble::Busy));
    a.app.desk.page = Page::Views;
    for n in 4..=5 {
        a.drive_once(n, 0);
    }
    a.app.desk.page = Page::Library;
    a.turns(3);
    let top = |t: &str| {
        let place = a.w.places.iter().find(|p| p.0 == t);
        place.unwrap_or_else(|| panic!("{t}: {}", a.w.text)).1.top()
    };
    let order = ["Drive 5", "Drive 4", "Drive 3", "Drive 2"].map(top);
    assert!(order.is_sorted_by(|a, b| a < b), "{order:?}");
}

/// Puts so many drives into the library as if they had been stored by themselves: three that were slow, each the best of its day, and then each a little slower
/// than the one before.
fn many_drives(memory: &Memory, n: usize) {
    let mut kept = memory.0.lock().expect("the memory");
    let kept = &mut *kept;
    let index = kept.index.as_mut().expect("a list");
    for i in 0..n {
        let bytes = format!("d{i:04}").into_bytes();
        let file = sha1_smol::Sha1::from(&bytes).digest().to_string();
        let facts = index
            .items
            .iter()
            .find_map(|i| i.ghost.clone())
            .expect("a ghost");
        let new = NewItem {
            kind: GHOST,
            name: format!("Drive {}", 100 + i),
            file: file.clone(),
            len: 5,
            source: None,
            block: None,
            pack: None,
            ghost: Some(crate::library::ghost::Facts {
                time: match i {
                    0..3 => 300_000 - i as u32,
                    _ => 100_000 + i as u32,
                },
                ..facts
            }),
            on: some("sta/practice/0"),
            look: None,
            from: Some(DRIVE),
            by_itself: true,
        };
        index.apply(&Edit::Keep(new), 1).expect("keeps");
        kept.files.insert(file, bytes);
    }
}

/// A library that is full makes room with one click, after it has shown for what: only for drives that nobody has touched. One Undo brings all of them back.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_full_library_makes_room() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive_once(1, 0);
    let there = a.items().len() + 1;
    many_drives(&memory, MAX_KEPT - there);
    {
        // Three of the oldest are somebody's: a name, looks, and one that came as a file.
        let mut kept = memory.0.lock().expect("the memory");
        let items = &mut kept.index.as_mut().expect("a list").items;
        let mut find = |n: &str| items.iter().position(|i| i.name == n).expect("there");
        let [named, looks, came] = ["Drive 120", "Drive 121", "Drive 122"].map(&mut find);
        items[named].name = "My line".into();
        // The very first one was slower than all of them.
        let first = items.iter_mut().find(|i| i.name == "Drive 1");
        let facts = first.and_then(|i| i.ghost.as_mut());
        facts.expect("a ghost").time = 500_000;
        items[looks].look = Some(serde_json::from_value(json!({ "skin": 3 })).expect("looks"));
        items[came].from = some(FILE);
    }
    a.app.desk.library.load();
    a.rest();
    a.finish(2, 30);
    a.call("drive.stop", json!({}));
    a.rest();
    a.says("1 finished drive is not stored: your library is full.");
    let names: HashSet<String> = a.names_kept().into_iter().collect();
    a.press("Make room\u{2026}");
    a.turns(3);
    a.says("Move your 100 oldest untouched drives to the recycle bin?");
    assert_eq!(a.names_kept().len(), names.len(), "nothing has gone yet");
    a.press("Move them to the bin");
    a.rest();
    let now: HashSet<String> = a.names_kept().into_iter().collect();
    let gone: HashSet<&String> = names.difference(&now).collect();
    assert_eq!(gone.len(), 100);
    // Every one that was the best when it was driven, the fastest ten, and those three.
    let stay = [
        "Drive 1",
        "Drive 100",
        "Drive 101",
        "Drive 102",
        "Drive 103",
    ];
    let stay = stay
        .into_iter()
        .chain(["Drive 112", "My line", "Drive 121", "Drive 122"]);
    for stays in stay {
        assert!(now.contains(stays), "{stays}");
    }
    let has_gone = |n: usize| gone.contains(&format!("Drive {n}"));
    assert!(has_gone(113) && has_gone(215) && !has_gone(216));
    // And the one that has waited is in.
    assert_eq!(a.app.host.unsaved(), Vec::<String>::new());
    assert_eq!(now.len(), names.len() - 100 + 1);
    a.press("Undo");
    a.rest();
    // The one that has waited has one of the thousand places: one stays in the bin, and that is said.
    let back: HashSet<String> = a.names_kept().into_iter().collect();
    assert_eq!(names.difference(&back).count(), 1, "{}", a.w.text);
    a.says("99 ghosts are back.");
    assert_eq!(
        a.app.desk.library.index().expect("a list").kept().count(),
        MAX_KEPT
    );
}

/// Whoever clicks on **Pause** in the moment of the finish has not meant "Watch", which is there now.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_click_on_pause_comes_too_late() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.finish(1, 0);
    a.turns(1);
    a.press("Watch");
    a.turns(2);
    assert!(a.is_driving());
    a.frames(40);
    a.turns(1);
    a.press("Watch");
    a.rest();
    assert!(!a.is_driving());
}

/// The library is full and somebody closes the game first: the drive is still asked about before the window goes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn closing_the_game_first_loses_none() {
    let memory = Memory::default();
    // Not even the game has got in: one that is stored opens again by itself.
    let mut a = App::with([1280, 1000], Box::new(memory.clone()));
    a.rest();
    trouble(&memory, Some(Trouble::Full));
    a.open(&rom_path());
    a.rest();
    a.finish(1, 0);
    a.call("drive.stop", json!({}));
    a.rest();
    a.app
        .act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx.clone());
    a.rest();
    // It does not go with the game, so there was no question about that.
    assert!(a.app.desk.game.is_none(), "{}", a.w.text);
    assert_eq!(a.app.host.unsaved(), ["Drive 1"]);
    trouble(&memory, None);
    a.app.desk.hunt.try_again();
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1"]);
}

/// The game is closed right behind the line: what is being stored is not asked about.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_is_being_stored_is_no_question() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.finish(1, 0);
    a.app
        .act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx.clone());
    assert!(a.app.desk.game.is_none(), "{}", a.w.text);
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1"]);
}

/// "Close anyway" is an answer about what cannot be stored. A finish that is on its way then is waited for all the same.
#[test]
#[ignore = "needs TMDS_ROM"]
fn close_anyway_waits_for_a_finish() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.finish(1, 0);
    let shut = memory.shut();
    a.app.host.window_may_close = Some((Vec::new(), false));
    let closes = |a: &mut App, is_asked: bool| {
        a.w.closes = is_asked;
        let app = &mut a.app;
        a.w.frame(Vec::new(), |ui| {
            let ctx = ui.ctx().clone();
            app.asks_before_closing(&ctx);
        });
        a.w.asked.clone()
    };
    let told = closes(&mut a, true);
    assert!(
        told.contains(&egui::ViewportCommand::CancelClose),
        "{told:?}"
    );
    drop(shut);
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1"]);
    let told = closes(&mut a, false);
    assert!(told.contains(&egui::ViewportCommand::Close), "{told:?}");
    let told = closes(&mut a, true);
    assert!(
        !told.contains(&egui::ViewportCommand::CancelClose),
        "it goes now"
    );
    // With a video that is still being saved: first the drive, without a question, and then that question.
    let video = "A video is still being saved.";
    a.app.host.films = true;
    a.finish(2, 0);
    let shut = memory.shut();
    let told = closes(&mut a, true);
    assert!(told.contains(&egui::ViewportCommand::CancelClose));
    a.turns(3);
    assert!(!a.w.text.contains(video), "{}", a.w.text);
    drop(shut);
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1", "Drive 2"]);
    let told = closes(&mut a, false);
    assert!(told.contains(&egui::ViewportCommand::Close), "{told:?}");
    let told = closes(&mut a, true);
    assert!(told.contains(&egui::ViewportCommand::CancelClose));
    a.turns(3);
    a.says(video);
}

/// A minimized window has no frames, only `logic`: it closes all the same when everything is written.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_minimized_window_closes() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.finish(1, 0);
    let ctx = a.w.ctx.clone();
    assert!(a.app.waits_for_finished(&ctx));
    let patience = Patience::new();
    while !a.app.can_close_now(&ctx) {
        a.app.host.turn_by(&ctx, 0.0);
        patience.check("the window");
    }
    assert_eq!(a.written(&memory).len(), 1);
}

/// What a program has driven to the finish is not said to be stored, and is nobody's best, whoever keeps it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_programs_finish_is_a_programs() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive_once(1, 30);
    let script = Caller::Connection(3);
    let call = |a: &App, name: &str, params: Json| {
        let done = a.app.host.shell().session().call(script, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
    };
    call(&a, "drive.start", json!({}));
    a.turn_until("the wheel", |a| {
        a.app.host.studio().read().drive.wheel().is_some()
    });
    call(&a, "drive.pause", json!({}));
    let mut session = a.app.host.shell().session();
    crate::test_drive::steps(&mut session, script);
    drop(session);
    a.turns(3);
    assert!(!a.w.text.contains("Stored as") && !a.w.text.contains("stored in a moment"));
    call(&a, "drive.stop", json!({}));
    a.rest();
    assert_eq!(a.froms(), [some(DRIVE)]);
}

/// Saving a picture while the dialog for the drives was closed without a file: they are in none.
#[test]
#[ignore = "needs TMDS_ROM"]
fn another_file_is_not_theirs() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    trouble(&memory, Some(Trouble::Full));
    a.finish(1, 0);
    a.call("drive.stop", json!({}));
    a.rest();
    a.app
        .desk
        .saver
        .start(&a.w.ctx.clone(), "Library", crate::save::Kind::Zip, vec![1]);
    a.rest();
    assert_eq!(a.app.host.unsaved(), ["Drive 1"]);
    a.press("Save it as a file");
    a.rest();
    assert_eq!(a.app.host.unsaved(), Vec::<String>::new());
}

/// Another window has written the same drive: it is there once. And a drive that goes to the bin while its finish is shown is not called stored.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_line_says_what_is_so_now() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.finish(1, 0);
    a.roll_out();
    a.says("Stored as Drive 1");
    a.app.remove(&pages::Thing::Stored(a.items()[0].id.clone()));
    a.rest();
    assert_eq!(a.fate(), Some(Fate::Binned));
    a.says("Drive 1 is in the recycle bin");
    // The other window.
    let memory = Memory::default();
    let mut a = with_game(&memory);
    trouble(&memory, Some(Trouble::Busy));
    a.finish(1, 0);
    a.call("drive.stop", json!({}));
    a.rest();
    assert_eq!(a.app.desk.ghosts.len(), 1);
    let file = a.app.desk.ghosts[0].held.file.clone();
    trouble(&memory, None);
    {
        let mut kept = memory.0.lock().expect("the memory");
        let kept = &mut *kept;
        let new = NewItem {
            kind: GHOST,
            name: "Drive 1".into(),
            file: file.sha1.clone(),
            len: file.bytes.len() as u64,
            source: None,
            ghost: Some(file.facts.clone()),
            block: None,
            pack: None,
            on: some("sta/practice/0"),
            look: None,
            from: Some(DRIVE),
            by_itself: false,
        };
        let index = kept.index.as_mut().expect("a list");
        index.apply(&Edit::Keep(new), 1).expect("keeps");
        kept.files.insert(file.sha1.clone(), file.bytes.clone());
    }
    a.app.desk.library.load();
    a.rest();
    assert_eq!((a.app.desk.ghosts.len(), a.names_kept().len()), (0, 1));
}

/// Whoever adds a library with drives in it is asked once whose they are, for the whole file, and not again on each track. Without an answer they are nobody's
/// best. Into an entirely empty library they are taken over: that is one's own that has come back.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_library_is_asked_about_once() {
    const WHOSE: &str = "Whose drives are these? 2 of them are in the library that you have added.";
    let dir = Folder::new("friend");
    let memory = Memory::default();
    let mut a = with_game(&memory);
    for (n, lifts) in [(1, 0), (2, 20)] {
        a.drive_once(n, lifts);
    }
    a.app.act(
        &pages::Act::Export(pages::Export {
            saves: true,
            game: false,
            blocks: false,
        }),
        &a.w.ctx.clone(),
    );
    a.turn_until("the file", |a| !a.app.desk.saver.saved.is_empty());
    let (_, zip) = a.app.desk.saver.saved.pop().expect("a file");
    let zip = dir.file("library.zip", &zip);
    drop(a);
    let best = |a: &App| {
        let studio = a.app.host.studio();
        let s = studio.read();
        s.my_best().map(|b| b.score.time_raw)
    };
    for (answer, is_mine) in [("Mine", true), ("A friend's", false), ("", false)] {
        // Also with nothing there but the game.
        for has_driven in [true, false] {
            let memory = Memory::default();
            let mut b = with_game(&memory);
            if has_driven {
                b.drive_once(3, 30);
            }
            let mine = best(&b);
            b.open(&zip);
            b.rest();
            b.says(WHOSE);
            assert!(!b.w.text.contains("Are they yours?"), "not on the track");
            assert_eq!(best(&b), mine, "nobody's best before the answer");
            if !answer.is_empty() {
                b.press(answer);
                b.rest();
                assert!(!b.w.text.contains("Whose drives are these?"));
            }
            let want = match answer {
                "" => "asked",
                _ if is_mine => DRIVE,
                _ => FILE,
            };
            let new = b.froms().split_off(usize::from(has_driven));
            assert_eq!(new, [some(want), some(want)], "{answer}, {has_driven}");
            let now = best(&b);
            if is_mine {
                assert!(now.is_some() && (mine.is_none() || now < mine));
            } else {
                assert_eq!(now, mine);
            }
            // The next time, too, and no track asks.
            drop(b);
            let mut b = with_game(&memory);
            b.rest();
            assert_eq!(best(&b), now);
            assert!(!b.w.text.contains("Are they yours?"));
            // Added again, it asks only if nobody has answered.
            b.open(&zip);
            b.rest();
            assert_eq!(b.w.text.contains(WHOSE), answer.is_empty());
        }
    }
    // Also with nothing at all there, and one click takes it back.
    let memory = Memory::default();
    let mut d = App::with([1280, 1000], Box::new(memory.clone()));
    d.open(&zip);
    d.rest();
    d.says(WHOSE);
    assert_eq!(d.froms(), [some("asked"), some("asked")]);
    d.press("Mine");
    d.rest();
    assert_eq!(d.froms(), [some(DRIVE), some(DRIVE)]);
    d.says("2 drives are yours now.");
    d.press("Undo");
    d.rest();
    assert_eq!(d.froms(), [some("asked"), some("asked")]);
}

/// Ghosts from before there was a word about whose they are: that is asked once on their track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn older_ghosts_are_asked_about_on_their_track() {
    for (answer, from) in [("All mine", DRIVE), ("Let me choose", "asked")] {
        let memory = Memory::default();
        let mut a = with_game(&memory);
        for n in 1..=2 {
            a.drive_once(n, 0);
        }
        assert!(!a.w.text.contains("Are they yours?"));
        drop(a);
        {
            let mut kept = memory.0.lock().expect("the memory");
            let items = &mut kept.index.as_mut().expect("a list").items;
            items.iter_mut().for_each(|i| i.from = None);
        }
        let mut a = with_game(&memory);
        a.rest();
        let has_best = |a: &App| a.app.host.studio().read().my_best().is_some();
        assert!(!has_best(&a));
        a.says("2 ghosts here don't say who drove them. Are they yours?");
        a.press(answer);
        a.rest();
        assert!(!a.w.text.contains("Are they yours?"));
        assert_eq!(a.froms(), [some(from), some(from)]);
        assert_eq!(has_best(&a), from == DRIVE);
        if from == DRIVE {
            // They were not only stored by themselves: somebody has said something of them.
            assert!(a.items().iter().all(|i| !i.by_itself));
            a.says("2 drives are yours now.");
            a.press("Undo");
            a.rest();
            assert_eq!(a.froms(), [None, None]);
            assert!(!has_best(&a) && a.w.text.contains("Are they yours?"));
        }
    }
}

/// Each line under the finish that is about one's own best, driven one after the other; and whom one races.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_finish_is_told_beside_the_best() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.app.desk.notices.clear();
    let raced = |a: &App| {
        let studio = a.app.host.studio();
        let s = studio.read();
        let key = s.drive.wheel().expect("at the wheel").against;
        key.map(|k| s.doc.name(k).map_or(k.to_string(), str::to_owned))
    };
    a.take_the_wheel();
    a.says("Against: Gold");
    a.finish(1, 60);
    a.roll_out();
    a.says("Your first time here: 0:1");
    a.says("Stored as Drive 1");
    a.finish(2, 0);
    // It is raced from this start on.
    assert_eq!(raced(&a).as_deref(), Some("Drive 1"));
    a.roll_out();
    a.says(&format!("{TIME} \u{b7} "));
    // The one before had gold as well.
    assert!(a.w.text.contains("New best, ") && !a.w.text.contains("First gold"));
    a.says(" faster");
    // The one that was just driven is not on the track beside it, nor is gold, as long as this drive is at the wheel.
    a.turns(3);
    a.says("Against: My best");
    let along = |a: &App| -> Vec<String> {
        let studio = a.app.host.studio();
        let s = studio.read();
        let race = s.race.as_ref().expect("a race");
        let all = race.on(&s.doc);
        all.map(|e| s.doc.name(e.key).map_or(e.key.to_string(), str::to_owned))
            .collect()
    };
    assert_eq!(along(&a), ["Drive 1"]);
    // The next one is not raced before the next start.
    assert_eq!(raced(&a).as_deref(), Some("Drive 1"));
    a.finish(3, 0);
    assert_eq!(raced(&a).as_deref(), Some("Drive 2"));
    a.turns(2);
    a.says("Against: My best");
    a.roll_out();
    a.says("As fast as your best");
    a.says("the earlier one stays your best");
    a.finish(4, 40);
    assert_eq!(
        raced(&a).as_deref(),
        Some("Drive 2"),
        "the earlier of two alike"
    );
    a.roll_out();
    a.says(" slower than your best");
    // On the last straight once more: that is not one go.
    a.call("drive.pause", json!({}));
    let is_over = |a: &App| {
        let studio = a.app.host.studio();
        let s = studio.read();
        s.drive.wheel().is_some_and(|w| w.finish_raw().is_some())
    };
    while is_over(&a) {
        a.call("drive.back", json!({ "steps": 10 }));
    }
    a.call("drive.hold", json!({ "accelerate": true }));
    a.call("drive.resume", json!({}));
    a.seconds(8.0);
    a.rest();
    a.says(" with going back");
    assert!(!a.w.text.contains("your best"));
    // As if the best until now had been silver.
    let silver = tmds_session::Best {
        score: tmds_session::Score {
            time_raw: 18 * 4096,
            retries: tmds_session::Retries::DontCount,
        },
        ghost: None,
    };
    let track = {
        let studio = a.app.host.studio();
        let s = studio.read();
        s.race.as_ref().expect("a race").source
    };
    a.app.host.shell().session().set_best(track, Some(silver));
    a.finish(6, 0);
    a.turns(1);
    a.says("First gold here, 0:01.29 faster");
}

/// Whom one races is chosen in the bar, or on the card with the keys where it is narrow, and stays.
#[test]
#[ignore = "needs TMDS_ROM"]
fn whom_one_races_is_chosen_once() {
    for width in [1280, 1000, 390] {
        let memory = Memory::default();
        let mut a = App::with([width, 1000], Box::new(memory.clone()));
        a.open(&rom_path());
        a.rest();
        a.drive_once(1, 0);
        a.take_the_wheel();
        let against = |a: &App| {
            let now = a.w.places.iter().rfind(|p| p.0.starts_with("Against: "));
            now.map(|p| p.0.trim().to_owned())
        };
        if width < 640 {
            assert_eq!(against(&a), None);
            a.press("Keys");
            a.turns(3);
        }
        let open = |a: &mut App| {
            let now = a.w.places.iter().rfind(|p| p.0.starts_with("Against: "));
            let text = now
                .unwrap_or_else(|| panic!("{width}: {}", a.w.text))
                .0
                .clone();
            a.press(&text);
            a.turns(3);
        };
        assert_eq!(against(&a), some("Against: My best"));
        open(&mut a);
        a.says(&format!("My best \u{b7} {TIME}"));
        a.press("Nobody");
        a.turns(3);
        assert_eq!(against(&a), some("Against: Nobody"), "{width}");
        let place = a.w.places.iter().rfind(|p| p.0.starts_with("Against: "));
        assert!(place.expect("there").1.right() <= width as f32);
        a.call("drive.stop", json!({}));
        a.rest();
        a.turn_until("the choice is stored", |_| {
            let kept = memory.0.lock().expect("the memory");
            let settings = kept.settings.as_ref();
            settings.is_some_and(|s| String::from_utf8_lossy(s).contains("nobody"))
        });
        drop(a);
        let mut a = App::with([width, 1000], Box::new(memory.clone()));
        a.rest();
        let now = a.app.host.studio().read().against();
        assert_eq!(now, tmds_session::Against::Nobody, "{width}");
    }
}

/// Mine, and not mine, on the card of a ghost: what was a friend's file is one's own then, and one's best.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_ghost_is_said_to_be_mine() {
    let dir = Folder::new("mine");
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive_once(1, 0);
    let fast = a.written(&memory).remove(0).1;
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive_once(1, 60);
    a.open(&dir.file("Old.ghost", &fast));
    a.rest();
    assert_eq!(a.froms(), [some(DRIVE), some(FILE)]);
    let best = |a: &App| {
        let studio = a.app.host.studio();
        let s = studio.read();
        s.my_best().and_then(|b| b.ghost)
    };
    let (mine, old) = (a.on_track()[0].0, a.on_track()[1].0);
    assert_eq!(best(&a), Some(mine));
    let studio = a.app.host.studio().clone();
    studio.wish(tmds_session::Wish::Mine(old, true));
    a.rest();
    assert_eq!((a.froms()[1].clone(), best(&a)), (some(DRIVE), Some(old)));
    studio.wish(tmds_session::Wish::Mine(old, false));
    a.rest();
    assert_eq!((a.froms()[1].clone(), best(&a)), (some(FILE), Some(mine)));
}

/// A friend's ghost that is taken off its track and brought back stays a friend's.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_friends_ghost_stays_a_friends() {
    let dir = Folder::new("stays");
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.open(&dir.file("Friend.ghost", &medal("sta/practice/0", Medal::Silver)));
    a.rest();
    let n = a.on_track()[0].0;
    a.call("ghosts.remove", json!({ "ghosts": format!("g{n}") }));
    a.rest();
    // Nothing is left of it but the step.
    let bin: Vec<Meant> = a
        .app
        .desk
        .library
        .index()
        .expect("a list")
        .binned()
        .map(Item::meant)
        .collect();
    a.app.desk.library.change(Edit::Delete(bin), None);
    a.rest();
    a.ctrl_z();
    assert_eq!(a.names_there().len(), 1);
    assert!(!a.froms().contains(&some(DRIVE)), "{:?}", a.froms());
}

/// A drive that goes into a run asks, as before, and says that it is stored as a drive of its own as well.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_card_of_a_run_says_that_it_is_stored() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive_once(1, 0);
    let n = a.on_track()[0].0;
    a.call("runs.add", json!({ "of": format!("g{n}") }));
    a.rest();
    let run = {
        let studio = a.app.host.studio();
        let s = studio.read();
        (1..20).find(|n| s.doc.run(*n).is_some()).expect("a run")
    };
    a.call(
        "drive.take_over",
        json!({ "ghost": format!("g{run}"), "at": { "step": 60 } }),
    );
    a.turn_until("the wheel", |a| {
        a.app.host.studio().read().drive.wheel().is_some()
    });
    a.finish(2, 0);
    a.roll_out();
    assert!(a.sees("Put it into the run"), "{}", a.w.text);
    a.says("It is also stored as Drive ");
    let stored = a.names_kept();
    assert_eq!(stored.len(), 2, "{stored:?}");
}

impl App {
    /// The library as it is, in another window, which has been on the track of the drives and is on another one now.
    fn elsewhere(self, memory: &Memory) -> Self {
        drop(self);
        let mut a = with_game(memory);
        a.track("sta/practice/0");
        a.track("des/easy/1");
        a
    }

    fn can_go(&self) -> Vec<String> {
        let all = self.app.untouched_drives().into_iter();
        all.map(|i| i.name).collect()
    }
}

/// Real drives, some of them with going back, which are the fastest here: they take no place from the real best, and the best stays.
#[test]
#[ignore = "needs TMDS_ROM"]
fn making_room_never_takes_the_best() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.take_the_wheel();
    let went_back = |a: &mut App, n: usize| {
        let mut session = a.app.host.shell().session();
        assert!(crate::test_drive::to_the_line_with_going_back(
            &mut session,
            n
        ));
        drop(session);
        a.call("drive.stop", json!({}));
        a.rest();
    };
    // The very first is one with going back, then twelve in one go, and then twelve faster ones with going back.
    went_back(&mut a, 1);
    for n in 2..=13 {
        a.drive_once(n, 60);
    }
    for n in 14..=25 {
        a.take_the_wheel();
        went_back(&mut a, n);
    }
    let goings: Vec<Option<u32>> = a
        .items()
        .iter()
        .map(|i| i.ghost.as_ref().and_then(|g| g.going))
        .collect();
    assert_eq!(goings.iter().filter(|g| **g == Some(0)).count(), 12);
    assert_eq!(a.items().iter().filter(|i| i.by_itself).count(), 25);
    let mut a = a.elsewhere(&memory);
    // But for the newest five, which are on their track.
    let going_back: Vec<String> = (14..=20).map(|n| format!("Drive {n}")).collect();
    assert_eq!(a.can_go(), going_back);
    // A version before this one drops from the list what it does not know there. Then the file is read once more; and as long as nobody can look into it, it stays.
    for can_be_read in [true, false] {
        {
            let mut kept = memory.0.lock().expect("the memory");
            let kept = &mut *kept;
            let items = &mut kept.index.as_mut().expect("a list").items;
            let one = items.iter_mut().find(|i| i.name == "Drive 20");
            let one = one.expect("there");
            one.ghost.as_mut().expect("a ghost").going = None;
            if !can_be_read {
                kept.files.remove(&one.file);
            }
        }
        a = a.elsewhere(&memory);
        let n = if can_be_read { 7 } else { 6 };
        assert_eq!(a.can_go(), going_back[..n]);
    }
    // While the card is open, somebody watches one of them: it stays, whatever the card said.
    a.app.offer_room();
    a.turns(3);
    a.says("Move your 6 oldest untouched drives to the recycle bin?");
    let file = a.items().into_iter().find(|i| i.name == "Drive 14");
    let show = pages::Act::Show(pages::Thing::Stored(file.expect("there").id));
    a.app.act(&show, &a.w.ctx.clone());
    a.rest();
    assert!(a.names_there().contains(&"Drive 14".to_owned()));
    a.app.desk.page = Page::Library;
    a.turns(3);
    a.says("Move your 5 oldest untouched drives");
    a.press("Move them to the bin");
    a.rest();
    let now = a.names_kept();
    assert_eq!(now.len(), 20);
    let gone = |n: usize| !now.contains(&format!("Drive {n}"));
    assert!((15..=19).all(gone) && !gone(14) && !gone(20) && !(1..=13).any(gone));
    // Without the game nobody can say what is the best.
    drop(a);
    {
        let mut kept = memory.0.lock().expect("the memory");
        let items = &mut kept.index.as_mut().expect("a list").items;
        items.retain(|i| i.kind == GHOST);
    }
    let mut a = App::with([1280, 1000], Box::new(memory.clone()));
    a.rest();
    a.app.offer_room();
    a.turns(3);
    a.says("Add your game first.");
}

/// Only what was stored by itself and never touched goes: not what was kept by a click, claimed, named and named back, or saved as a file. That is so the next
/// time, too.
#[test]
#[ignore = "needs TMDS_ROM"]
fn untouched_is_what_nobody_has_touched() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    // Twelve that stay, so that the others have no place among the best.
    for n in 1..=12 {
        a.drive_once(n, 0);
    }
    for n in 13..=17 {
        a.drive_once(n, 60);
    }
    let number = |a: &App, name: &str| {
        let there = a.on_track().into_iter();
        there.into_iter().find(|g| g.1 == name).expect("there").0
    };
    // Saved as a file; named, and named back; claimed.
    let n = number(&a, "Drive 13");
    a.app.host.studio().wish(tmds_session::Wish::Touched(n));
    let n = number(&a, "Drive 14");
    for name in ["Mine", "Drive 14"] {
        a.call(
            "ghosts.set",
            json!({ "ghosts": format!("g{n}"), "name": name }),
        );
        a.rest();
    }
    let n = number(&a, "Drive 15");
    a.app.host.studio().wish(tmds_session::Wish::Mine(n, true));
    a.rest();
    // Kept by a click, with the switch off.
    a.take_the_wheel();
    a.app.host.studio().want_finished_stored(false);
    a.finish(18, 60);
    a.call("drive.stop", json!({ "keep": true }));
    a.rest();
    assert_eq!(a.names_kept().len(), 18);
    // Five more: those are on the track then, and not the others.
    a.app.host.studio().want_finished_stored(true);
    for n in 19..=23 {
        a.drive_once(n, 0);
    }
    let a = a.elsewhere(&memory);
    assert_eq!(a.can_go(), ["Drive 16", "Drive 17"]);
    // An older version has dropped how they were driven, and another track is open: they are read for that alone.
    drop(a);
    {
        let mut kept = memory.0.lock().expect("the memory");
        let items = &mut kept.index.as_mut().expect("a list").items;
        for g in items.iter_mut().filter_map(|i| i.ghost.as_mut()) {
            g.going = None;
        }
    }
    let a = with_game(&memory);
    assert!(a.on_track().is_empty(), "another track");
    assert_eq!(a.can_go(), ["Drive 16", "Drive 17"]);
}

/// One dialog is about those that are in its file, however many finish while it is open.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_dialog_vouches_only_for_its_own() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    trouble(&memory, Some(Trouble::Full));
    for n in 1..=3 {
        a.drive_once(n, 0);
    }
    a.app.desk.hunt.saver().asks = true;
    a.press("Save them as a file");
    a.rest();
    for n in 4..=5 {
        a.drive_once(n, 0);
    }
    // The button does nothing as long as the dialog is there.
    a.press("Save them as a file");
    a.rest();
    assert_eq!(a.app.desk.hunt.saver().saved.len(), 1);
    a.app.desk.hunt.saver().answers(Some("one.zip"));
    a.rest();
    assert_eq!(a.app.host.unsaved(), ["Drive 4", "Drive 5"]);
    // The second dialog is closed without a file.
    a.press("Save them as a file");
    a.rest();
    assert_eq!(a.app.desk.hunt.saver().saved.len(), 2);
    a.app.desk.hunt.saver().answers(None);
    a.rest();
    assert_eq!(a.app.host.unsaved(), ["Drive 4", "Drive 5"]);
}

/// A friend's drive that is opened in the editor and kept without a change is still the friend's.
#[test]
#[ignore = "needs TMDS_ROM"]
fn an_unchanged_run_is_whose_its_original_is() {
    let dir = Folder::new("run_of");
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive_once(1, 0);
    let fast = a.written(&memory).remove(0).1;
    for is_own in [false, true] {
        let memory = Memory::default();
        let mut b = with_game(&memory);
        let n = if is_own {
            b.drive_once(2, 0);
            b.on_track()[0].0
        } else {
            b.drive_once(2, 60);
            b.open(&dir.file("Friend.ghost", &fast));
            b.rest();
            b.on_track()[1].0
        };
        let best = |a: &App| a.app.host.studio().read().my_best().and_then(|b| b.ghost);
        let mine = best(&b);
        b.call("runs.add", json!({ "of": format!("g{n}") }));
        b.rest();
        let run = {
            let studio = b.app.host.studio();
            let s = studio.read();
            (1..20).find(|n| s.doc.run(*n).is_some()).expect("a run")
        };
        // Another paint is no other drive.
        b.call(
            "ghosts.set",
            json!({ "ghosts": format!("g{run}"), "skin": 9 }),
        );
        b.call("runs.keep", json!({ "run": format!("g{run}") }));
        b.rest();
        let from = if is_own { DRIVE } else { FILE };
        assert_eq!(b.froms().last(), Some(&some(from)), "{is_own}");
        assert_eq!(best(&b), mine);
    }
}

/// "Close anyway" is said of the drives that were named. One that comes after that is asked about.
#[test]
#[ignore = "needs TMDS_ROM"]
fn close_anyway_covers_what_was_named() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    trouble(&memory, Some(Trouble::Full));
    a.drive_once(1, 0);
    let stays = |a: &mut App| {
        a.w.closes = true;
        let app = &mut a.app;
        a.w.frame(Vec::new(), |ui| {
            let ctx = ui.ctx().clone();
            app.asks_before_closing(&ctx);
        });
        let stays = a.w.asked.contains(&egui::ViewportCommand::CancelClose);
        a.rest();
        stays
    };
    // The first time it tries once more to write it.
    while !a.w.text.contains("Close anyway") {
        assert!(stays(&mut a));
    }
    a.press("Close anyway");
    a.finish(2, 0);
    for _ in 0..3 {
        assert!(stays(&mut a), "nobody has said that Drive 2 may go");
    }
    a.says("Drive 1 and Drive 2 are not stored on this device.");
    a.press("Close anyway");
    assert!(!stays(&mut a));
}

/// A platform track, in every place where one's own drives are compared: the one with fewer retries is the best, although it takes longer. The words say so.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_fewest_retries_win_everywhere() {
    use tmds_session::Buttons;

    use crate::tracks::drive_tests::platform::drive_of;
    const TRACK: &str = "pla/practice/0";
    let all = drive_of(TRACK);
    let last = all.iter().rposition(|(_, b)| b.iter().any(|b| b == "x"));
    let last = last.expect("it goes back");
    let held = |between: &[(usize, &str)], horn: usize| -> Vec<Buttons> {
        let between: Vec<_> = between
            .iter()
            .map(|(n, name)| (*n, vec![(*name).to_owned()]))
            .collect();
        let whole = [&all[..last], &between, &all[last..]].concat();
        let mut held = crate::test_drive::buttons(&whole);
        held[20 + horn] = held[20 + horn] | Buttons::HORN;
        held
    };
    // Behind X the car stands at its checkpoint: one presses X once more, the other one waits there for ten seconds.
    let three = |horn| held(&[(1, "x"), (1, "-")], horn);
    let two = |horn| held(&[(600, "-")], horn);
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.track(TRACK);
    a.app.desk.notices.clear();
    a.take_the_wheel();
    // The game has no ghosts here, so there is no gold to be raced.
    a.turns(5);
    let button =
        a.w.places
            .iter()
            .find(|p| p.0.starts_with("Against: Nobody"));
    let button = button.expect("in the bar").0.clone();
    a.press(&button);
    a.turns(3);
    a.says("My best \u{b7} none yet");
    assert!(!a.w.text.contains("Gold") && !a.w.text.contains("so gold"));
    a.press(&button);
    a.turns(3);
    let drive = |a: &mut App, held: &[Buttons]| {
        if !a.is_driving() {
            a.take_the_wheel();
        }
        let is_there = crate::test_drive::follow(&mut a.app.host.shell().session(), held, None);
        assert!(is_there, "it does not get to the finish");
        a.roll_out();
    };
    drive(&mut a, &three(1));
    a.says("Your first time here: 3 retries, ");
    a.says(" · silver medal");
    a.says("Stored as Drive 1");
    drive(&mut a, &two(2));
    a.says("2 retries, ");
    a.says("New best, 1 retry fewer");
    // It is raced from the next start on, though it takes longer.
    drive(&mut a, &three(3));
    a.says("1 retry more than your best");
    let raced = {
        let studio = a.app.host.studio();
        let s = studio.read();
        let key = s.drive.wheel().expect("at the wheel").against;
        s.doc.name(key.expect("somebody")).map(str::to_owned)
    };
    assert_eq!(raced.as_deref(), Some("Drive 2"));
    drive(&mut a, &two(4));
    a.says("As good as your best");
    // One retry too many for the medal.
    let silver = {
        let goals = a.app.host.studio().read().race.as_ref().map(|r| r.goals());
        let mut goals = goals.expect("a race").into_iter();
        let silver = goals.find(|g| g.0 == tmds_session::Grade::Silver);
        silver.expect("a goal").1
    };
    let more = [(1, "x"), (1, "-")].repeat(silver as usize - 1);
    drive(&mut a, &held(&more, 5));
    a.says("1 retry to silver");
    a.call("drive.stop", json!({}));
    a.rest();
    let facts = |a: &App| -> Vec<_> {
        let ghosts = a.items().into_iter().map(|i| i.ghost.expect("a ghost"));
        ghosts.map(|g| (g.retries, g.going)).collect()
    };
    let known = [3, 2, 3, 2, silver + 1].map(|n| (Some(n), Some(0)));
    assert_eq!(facts(&a), known);
    let best = |a: &App| {
        let studio = a.app.host.studio();
        let s = studio.read();
        let ghost = s.my_best().and_then(|b| b.ghost)?;
        s.doc
            .name(tmds_session::GhostKey::Number(ghost))
            .map(str::to_owned)
    };
    assert_eq!(best(&a).as_deref(), Some("Drive 2"));
    assert_eq!(a.ticked(), ["Drive 2"]);

    // The version on the site has written the list, and does not know either of the two. Each file is read once more, for both.
    drop(a);
    {
        let mut kept = memory.0.lock().expect("the memory");
        let index = kept.index.as_mut().expect("a list");
        for g in index.items.iter_mut().filter_map(|i| i.ghost.as_mut()) {
            (g.retries, g.going) = (None, None);
        }
    }
    let mut a = with_game(&memory);
    a.rest();
    assert_eq!(facts(&a), known);
    assert_eq!(best(&a).as_deref(), Some("Drive 2"));

    // If only the best ones lack them, no other one is the best in the meantime, not for one picture.
    drop(a);
    {
        let mut kept = memory.0.lock().expect("the memory");
        let index = kept.index.as_mut().expect("a list");
        for g in index.items.iter_mut().filter_map(|i| i.ghost.as_mut()) {
            g.retries = g.retries.filter(|n| *n == 3);
        }
        // Slow enough for the race to be there before their files are.
        kept.takes = std::time::Duration::from_millis(400);
    }
    let mut a = App::with([1280, 1000], Box::new(memory.clone()));
    // Straight to the track, as with a link.
    a.app.desk.page = Page::Views;
    a.turn_until("the best", |a| {
        let studio = a.app.host.studio();
        let score = studio.read().my_best().map(|b| b.score.retries);
        assert!(score.is_none_or(|r| r == tmds_session::Retries::Known(2)));
        score.is_some() && facts(a) == known
    });
    memory.0.lock().expect("the memory").takes = std::time::Duration::ZERO;
    a.app.desk.notices.clear();
    a.rest();

    // The bin.
    let id = a.items()[1].id.clone();
    a.app.desk.notices.clear();
    a.app.remove(&pages::Thing::Stored(id));
    a.rest();
    a.says("\"Drive 2\" is in the recycle bin.");
    // Drive 4 is as good, and is still there: the earlier one was the best all the same.
    a.says("It was your best on Platform A1.");
    assert_eq!(best(&a).as_deref(), Some("Drive 4"));
    a.press("Undo");
    a.rest();
    assert_eq!(best(&a).as_deref(), Some("Drive 2"));

    // Making room: of twenty more each is faster than the one before, and has one retry more.
    drop(a);
    {
        let mut kept = memory.0.lock().expect("the memory");
        let kept = &mut *kept;
        let index = kept.index.as_mut().expect("a list");
        let facts = index.items.iter().find_map(|i| i.ghost.clone());
        let facts = facts.expect("a ghost");
        for i in 0..20_u32 {
            let bytes = format!("p{i:04}").into_bytes();
            let file = sha1_smol::Sha1::from(&bytes).digest().to_string();
            let new = NewItem {
                kind: GHOST,
                name: format!("Drive {}", 100 + i),
                file: file.clone(),
                len: 5,
                source: None,
                block: None,
                pack: None,
                ghost: Some(crate::library::ghost::Facts {
                    time: 90_000 - 100 * i,
                    // Nobody knows those of the last one.
                    retries: (i < 19).then_some(10 + i),
                    ..facts.clone()
                }),
                on: some(TRACK),
                look: None,
                from: Some(DRIVE),
                by_itself: true,
            };
            index.apply(&Edit::Keep(new), 1).expect("keeps");
            kept.files.insert(file, bytes);
        }
    }
    let a = with_game(&memory);
    let can_go = a.can_go();
    // Five real ones and the first five of these are the best ten. By time alone it would be the other way round.
    let want: Vec<String> = (105..119).map(|n| format!("Drive {n}")).collect();
    assert_eq!(can_go, want);
}

/// On a phone: the lines of the hunt lie over the picture, which keeps its size, and what can be chosen is within reach of a thumb.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_phone_says_all_of_it() {
    for size in [[390, 844], [844, 390]] {
        let memory = Memory::default();
        let mut a = App::with(size, Box::new(memory.clone()));
        crate::phone::has_no_mouse(&a.w.ctx);
        a.open(&rom_path());
        a.rest();
        a.app.desk.notices.clear();
        a.app.desk.hunt.as_in_a_browser = true;
        crate::touch::set_used(&a.w.ctx, true);
        a.call("drive.start", json!({}));
        a.turn_until("the wheel", |a| {
            a.app.host.studio().read().drive.wheel().is_some()
        });
        a.finish(1, 0);
        a.turns(3);
        let camera = |a: &App| a.w.find("Camera").expect("there");
        let was = camera(&a);
        a.roll_out();
        a.says("Your first time here: ");
        a.says("Stored as Drive 1");
        a.says("Your first drive is stored in this browser.");
        assert_eq!(camera(&a), was, "nothing moves");
        assert!(
            !a.w.text.contains("Renderer"),
            "the rest of the app is gone"
        );
        // Over the picture, and not over any field.
        let ask = a.w.find("Ask my browser to keep them").expect("a button");
        assert!(ask.height() > 10.0 && !ask.intersects(was));
        // Nor over what the finish was worth.
        let first = a.w.find("Your first drive is stored in this browser. It may clear what it keeps when it needs room.");
        let line = a.w.find("Stored as Drive 1").expect("there");
        // With what its box has around it.
        assert!(
            first.expect("there").top() > line.bottom() + 20.0,
            "{size:?}"
        );
        a.press("OK");
        a.turns(2);
        trouble(&memory, Some(Trouble::Full));
        a.finish(2, 0);
        // What comes up under a finger waits until it is lifted.
        let finger = |a: &mut App, phase| {
            let event = egui::Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(7),
                phase,
                pos: egui::pos2(size[0] as f32 / 2.0, 150.0),
                force: None,
            };
            let app = &mut a.app;
            a.w.frame(vec![event], |ui| {
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
            });
        };
        finger(&mut a, egui::TouchPhase::Start);
        a.app
            .notice("A message that came while driving.".into(), false, None);
        a.roll_out();
        const NOT_STORED: &str =
            "1 finished drive is not stored: there is no room left on this device.";
        a.press("OK");
        a.turns(2);
        // It comes before what can wait.
        a.says(NOT_STORED);
        assert!(!a.w.text.contains("A message that came"), "{size:?}");
        finger(&mut a, egui::TouchPhase::End);
        a.turns(2);
        a.press("OK");
        a.turns(2);
        a.says("A message that came while driving.");
        assert!(!a.w.text.contains(NOT_STORED), "{size:?}: one at a time");
        a.press("OK");
        a.turns(2);
        assert!(!a.w.text.contains("A message that came"), "{size:?}");
        a.says("1 finished drive is not stored: there is no room left on this device.");
        assert!(a.sees("Save it as a file"));
        assert_eq!(camera(&a), was);
        for text in ["Watch", "Stop", "Restart", "Sound"] {
            let place = a.w.find(text).unwrap_or_else(|| panic!("{size:?}: {text}"));
            assert!(place.left() >= 0.0 && place.right() <= size[0] as f32);
        }
        let now = a.w.places.iter().find(|p| p.0.starts_with("Against: "));
        let (text, place) = now.expect("in the bar").clone();
        assert!(place.right() <= size[0] as f32, "{size:?}: {place:?}");
        a.press(&text);
        a.turns(3);
        a.says("Store finished drives");
        a.press("Nobody");
        a.turns(2);
        assert_eq!(
            a.app.host.studio().read().against(),
            tmds_session::Against::Nobody
        );
    }
}

impl App {
    /// What the button *Stop* says of the drive.
    fn what_became_of_it(&self) -> &'static str {
        crate::tracks::what_became_of_it(&self.app.host.studio().read())
    }

    /// Nothing is said of a best that nobody can know.
    fn claims_nothing(&self) {
        for claim in ["first time", "New best", "First gold", "than your best"] {
            assert!(!self.w.text.contains(claim), "{claim}: {}", self.w.text);
        }
        let studio = self.app.host.studio();
        let s = studio.read();
        assert!(!s.knows_my_best() && s.my_best().is_none());
    }
}

/// The best cannot be read before a slower finish. Its time is on the list, so nobody is praised for less. On a platform track the list of an older version
/// has no retries: then nobody knows, and says nothing, until the file can be read again.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_best_that_cannot_be_read_is_not_forgotten() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive_once(1, 0);
    a.drive_once(2, 60);
    let silence = |memory: &Memory, name: Option<&str>| {
        let mut kept = memory.0.lock().expect("the memory");
        let items = kept.index.iter().flat_map(|i| &i.items);
        let file = items.filter(|i| Some(i.name.as_str()) == name);
        kept.silent = file.map(|i| i.file.clone()).collect();
    };
    silence(&memory, Some("Drive 1"));
    drop(a);
    let mut a = with_game(&memory);
    assert!(
        a.app.desk.unread.len() == 1,
        "it was to come onto its track"
    );
    a.finish(3, 30);
    a.roll_out();
    a.says("slower than your best");
    a.says("Stored as Drive 3");
    // As fast is no new best either, and a faster one is.
    a.finish(4, 0);
    a.roll_out();
    a.says("As fast as your best");
    a.call("drive.stop", json!({}));
    a.rest();

    // Nor does it help that somebody has dropped how it was driven: then nobody knows.
    drop(a);
    silence(&memory, Some("Drive 1"));
    {
        let mut kept = memory.0.lock().expect("the memory");
        let items = &mut kept.index.as_mut().expect("a list").items;
        let first = items.iter_mut().find(|i| i.name == "Drive 1");
        let facts = first.expect("there").ghost.as_mut();
        facts.expect("a ghost").going = None;
    }
    let mut a = with_game(&memory);
    a.finish(5, 30);
    a.app.host.shell().session().hand_over();
    a.turns(1);
    a.claims_nothing();
    a.roll_out();
    for claim in ["first time", "New best", "than your best"] {
        assert!(!a.w.text.contains(claim), "{claim}: {}", a.w.text);
    }
    // It answers again: with the next thing that is stored the file is read, too.
    silence(&memory, None);
    a.finish(6, 30);
    a.roll_out();
    a.rest();
    a.finish(7, 30);
    a.roll_out();
    a.says("slower than your best");
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn retries_that_cannot_be_read_are_not_claimed() {
    const TRACK: &str = "pla/practice/0";
    let all = crate::tracks::drive_tests::platform::drive_of(TRACK);
    let held = |horn: usize| {
        let mut held = crate::test_drive::buttons(&all);
        held[20 + horn] = held[20 + horn] | tmds_session::Buttons::HORN;
        held
    };
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.track(TRACK);
    let drive = |a: &mut App, horn| {
        if !a.is_driving() {
            a.take_the_wheel();
        }
        let mut session = a.app.host.shell().session();
        assert!(crate::test_drive::follow(&mut session, &held(horn), None));
        drop(session);
        a.roll_out();
    };
    drive(&mut a, 1);
    a.says("Your first time here: 2 retries, ");
    a.call("drive.stop", json!({}));
    a.rest();
    drop(a);
    {
        let mut kept = memory.0.lock().expect("the memory");
        let kept = &mut *kept;
        let items = &mut kept.index.as_mut().expect("a list").items;
        let one = items.iter_mut().find(|i| i.name == "Drive 1");
        let one = one.expect("there");
        one.ghost.as_mut().expect("a ghost").retries = None;
        kept.silent.insert(one.file.clone());
    }
    let mut a = with_game(&memory);
    a.claims_nothing();
    a.take_the_wheel();
    a.turns(5);
    let button = a.w.places.iter().find(|p| p.0.starts_with("Against: "));
    let button = button.expect("in the bar").0.clone();
    a.press(&button);
    a.turns(3);
    a.says("My best \u{b7} not known yet");
    a.press(&button);
    a.turns(3);
    drive(&mut a, 2);
    a.says("2 retries, ");
    a.says("Stored as Drive 2");
    for claim in ["first time", "New best", "First ", "your best"] {
        assert!(!a.w.text.contains(claim), "{claim}: {}", a.w.text);
    }
    memory.0.lock().expect("the memory").silent.clear();
    drive(&mut a, 3);
    a.rest();
    drive(&mut a, 4);
    a.says("As good as your best");
}

/// The library's list does not come. All finished drives are held and named, and read again after each finish; nothing is claimed, and no note is written. Then
/// it is there: all of them are stored if the box says so, and none if not.
#[test]
#[ignore = "needs TMDS_ROM"]
fn hunting_goes_on_without_a_list() {
    for keeps in [true, false] {
        let memory = Memory::default();
        let mut a = with_game(&memory);
        a.drive_once(9, 0);
        if !keeps {
            a.app.desk.library.choose(false);
            a.rest();
        }
        drop(a);
        memory.0.lock().expect("the memory").on_load = Some(Trouble::Busy);
        let mut a = App::with([1280, 1000], Box::new(memory.clone()));
        a.rest();
        a.open(&rom_path());
        a.rest();
        a.app.desk.notices.clear();
        for n in 1..=3 {
            a.finish(n, 0);
            a.roll_out();
            a.says("is not stored");
            a.claims_nothing();
            assert!(a.sees("Watch") && !a.sees("Keep it"));
        }
        a.says("3 finished drives are not stored");
        let became = a.what_became_of_it();
        assert!(became.starts_with("This drive is not stored yet."));
        let left = a.app.host.studio().before_it_goes().expect("free");
        assert!(left.is_empty(), "the box may not be ticked");
        assert_eq!(a.app.host.unsaved().len(), 3);
        // The next finish asks again, and this time it answers.
        memory.0.lock().expect("the memory").on_load = None;
        a.finish(4, 0);
        a.roll_out();
        let is_there = |n: usize| {
            let all = a.written(&memory);
            all.iter().filter(|w| which(&w.1) == n).count()
        };
        assert_eq!(is_there(9), 1, "what was there is there");
        assert_eq!(
            (1..=4).map(is_there).sum::<usize>(),
            if keeps { 4 } else { 0 }
        );
        if keeps {
            assert!((1..=4).all(|n| is_there(n) == 1) && a.app.host.unsaved().is_empty());
            a.says("Stored as");
            assert_eq!(a.what_became_of_it(), "This drive is stored.");
        } else {
            a.says("4 finished drives are not stored: you have chosen to store no files.");
            assert_eq!(a.app.host.unsaved().len(), 4);
        }
    }
}
