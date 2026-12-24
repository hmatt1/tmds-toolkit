//! Finished drives that go into the library by themselves, in the whole app (`docs/studio/hunting.md` 3 and 8).

use tmds_core::ghosts::Ghost;
use tmds_session::Fate;
use tmds_sim::ghost::{Extra, read_extra};

use super::*;
use crate::library::index::{DRIVE, FILE, Index, MAX_KEPT, NewItem};
use crate::test_drive::{TIME, to_the_line};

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

const ONLY: &str = "only here";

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
        assert!(a.sees("Watch it") && !a.sees("Pause"), "{}", a.w.text);
        a.roll_out();
        a.says("Stored as Drive 1");
        assert!(a.is_driving() && a.app.desk.notices.is_empty());
        for never in ["Keep it", "Drive again", "Leave", ONLY, "not kept"] {
            assert!(!a.w.text.contains(never), "{never}: {}", a.w.text);
        }
        for button in ["Restart", "Watch it", "Back 2 s", "Stop", "Keys", "Sound"] {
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
        a.press("Watch it");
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
        ("Watch it", |a| {
            a.turns(1);
            a.press("Watch it");
            a.rest();
            assert_eq!(a.watched().as_deref(), Some("Drive 1"));
        }),
        ("another track", |a| a.track("des/easy/1")),
        ("the game", |a| {
            a.app.host.drives_may_go = true;
            a.app.act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx);
        }),
        ("another view", |a| a.press("Cars")),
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
                a.says("2 finished drives are only here");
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
                a.says("28 finished drives are only here");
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
    a.says("Drive 2 is not stored yet");
    a.says("1 finished drive is only here: there is no room left on this device.");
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

/// The library has its thousand things: nothing is lost, the line says what is the matter, and moving something to the bin lets the next one in.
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
        on: None,
        look: None,
        from: None,
    };
    {
        let mut kept = memory.0.lock().expect("the memory");
        let kept = &mut *kept;
        let index = kept.index.as_mut().expect("a list");
        for n in index.items.len()..MAX_KEPT {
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
    a.says("3 finished drives are only here: your library is full.");
    assert_eq!((a.names_kept().len(), a.app.host.unsaved().len()), (0, 3));
    a.press("Open the library");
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
    a.says("1 finished drive is only here: your library is full.");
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
    a.press("Save them as a file");
    a.rest();
    let (name, bytes) = a.app.desk.saver.saved.pop().expect("a file");
    assert!(name.starts_with("TMDS library"));
    let bundle = crate::library::bundle::Bundle::read(bytes).expect("reads");
    let names: Vec<&str> = bundle.things.iter().map(|t| t.new.name.as_str()).collect();
    assert_eq!(names, ["Drive 1", "Drive 2", "Drive 3"]);
    assert!(!a.w.text.contains(ONLY) && a.app.host.unsaved().is_empty());
    // One more is not in it.
    a.finish(4, 0);
    a.call("drive.restart", json!({}));
    a.rest();
    a.says("1 finished drive is only here");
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
            memory.0.lock().expect("the memory").always = Some(Trouble::Refused);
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
        for button in ["Keep it", "Drive again", "Watch it", "Leave"] {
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
    a.says("1 finished drive is only here: you have chosen not to keep files.");
    assert!(a.names_kept().is_empty());
    let left = a.app.host.studio().before_it_goes().expect("free");
    assert!(left.is_empty(), "nor is it left for the next visit");
    a.app.desk.library.choose(true);
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1"]);
}

/// Forty in one go and then one after the other: five are on the track, all are in the library, and nothing takes any of them for one that somebody has removed.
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
    let newest = |n: usize| -> Vec<String> { (n - 4..=n).map(|i| format!("Drive {i}")).collect() };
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
    assert!(a.app.desk.notices.is_empty() && !a.w.text.contains("not kept"));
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
    let first = a.on_track()[0].0;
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
    assert_eq!((there.len(), there[0].as_str()), (6, "Mine"));
    assert_eq!(there[1..], newest(60));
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
    assert!(a.app.waits_for_finished() && !a.app.can_close_now());
    a.turns(3);
    assert!(!a.app.can_close_now(), "it is still being written");
    drop(shut);
    a.rest();
    assert!(a.app.can_close_now() && !a.app.can_close_now(), "once");
    assert_eq!(a.names_kept(), ["Drive 1"]);
    assert!(a.app.host.unsaved().is_empty());
    // One that cannot be.
    trouble(&memory, Some(Trouble::Full));
    a.finish(2, 0);
    assert!(a.app.waits_for_finished());
    a.rest();
    assert!(a.app.can_close_now());
    assert!(!a.app.waits_for_finished(), "the question comes now");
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
    let text = crate::library::left::to_text(&left).expect("some");
    // It goes without another frame.
    drop(a);
    let mut a = with_game(&memory);
    assert!(a.names_kept().is_empty());
    let find = |a: &App| {
        for (track, file) in crate::library::left::from_text(&text) {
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
    // What is passed on does not say it.
    let index: Index = a.app.desk.library.index().expect("a list").only(|_| true);
    assert!(index.items.iter().all(|i| i.from.is_none()));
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
    assert_eq!(from(&a).last(), Some(&of("program")));
}
