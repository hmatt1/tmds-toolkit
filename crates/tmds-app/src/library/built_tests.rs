//! Tracks that are built here, in the whole app: stored by themselves, there again the next time, and nobody's work lost between two windows.
//! What they are built of is in the game, so these need the ROM.

use serde_json::json;
use tmds_session::build::TrackKept;

use super::super::flow_tests::Place;
use super::*;
use crate::library::index::{Meant, OTHER, TRACK};

/// One second, and a little more: the rest after which a track is stored.
const REST: std::time::Duration = std::time::Duration::from_millis(1100);

impl App {
    fn build(&self, name: &str, params: Json) -> Json {
        self.call(&format!("build.{name}"), params)
    }

    fn new_track(&mut self, name: &str) -> Json {
        let made = self.build(
            "new",
            json!({ "environment": "stadium", "name": name, "open": true }),
        );
        self.turns(1);
        made
    }

    fn put(&mut self, z: i32) {
        let block = json!({ "block": "sta/0x02", "cell": [8, 0, z], "rotation": 1 });
        self.build("place", json!({ "blocks": [block] }));
        self.turns(1);
    }

    fn rest_a_second(&mut self) {
        std::thread::sleep(REST);
        self.rest();
    }

    /// Name and number of blocks of every track in the project.
    fn built(&self) -> Vec<(String, usize)> {
        let list = self.build("list", json!({ "names": true }));
        let all = list["tracks"].as_array().expect("a list").iter();
        let one = |t: &Json| {
            let name = t["name"].as_str().expect("a name");
            (name.to_owned(), t["blocks"].as_u64().unwrap_or(0) as usize)
        };
        all.map(one).collect()
    }

    fn stored_tracks(&self) -> Vec<Item> {
        let index = self.app.desk.library.index();
        let kept = index.into_iter().flat_map(|i| i.kept());
        kept.filter(|i| i.kind == TRACK).cloned().collect()
    }

    fn track_kept(&self, number: u32) -> TrackKept {
        let session = self.app.host.shell().session();
        let record = session.state().building.record(number);
        record.expect("a track").kept()
    }
}

fn named(all: &[(&str, usize)]) -> Vec<(String, usize)> {
    all.iter().map(|(n, b)| ((*n).to_owned(), *b)).collect()
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_is_there_the_next_time() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.new_track("Anna's hill");
    a.put(11);
    assert_eq!(a.track_kept(1), TrackKept::Waits);
    let changes = || memory.0.lock().expect("the memory").changes;
    let before = changes();
    a.rest_a_second();
    assert_eq!(a.track_kept(1), TrackKept::Kept);
    assert_eq!(a.unsaved(), Vec::<String>::new());
    let one = a.stored_tracks();
    assert_eq!((one.len(), one[0].id.as_str()), (1, "tf2"));
    assert_eq!(
        one[0].name, "A Stadium track, 2 blocks",
        "never its own name"
    );
    // Many changes, one write.
    for z in [10, 9, 8] {
        a.put(z);
    }
    a.rest_a_second();
    assert!(changes() - before <= 3, "{}", changes() - before);
    let now = a.stored_tracks();
    assert_eq!(
        (now.len(), now[0].id.as_str()),
        (1, "tf2"),
        "the same thing"
    );
    assert_ne!(now[0].file, one[0].file);
    {
        // Its old bytes are gone, and nothing is in the bin.
        let kept = memory.0.lock().expect("the memory");
        assert!(!kept.files.contains_key(&one[0].file));
        let index = kept.index.as_ref().expect("a list");
        assert_eq!(index.items.len(), 2);
        let list = String::from_utf8(index.to_json()).expect("text");
        assert!(!list.contains("Anna"), "a name is personal");
    }
    // The last second before the window closes is not lost either.
    a.put(7);
    a.app.store_the_last();
    drop(a);

    let mut a = with_game(&memory);
    assert_eq!(a.built(), named(&[("Anna's hill", 6)]));
    let got = a.build("get", json!({ "track": "t1" }));
    assert_eq!(got["before"], json!([]));
    assert_eq!(a.track_kept(1), TrackKept::Kept);
    // Only opened, nothing is written; the first change keeps the state from before.
    let before = changes();
    a.build("open", json!({ "track": "t1" }));
    a.rest_a_second();
    assert_eq!(changes(), before);
    a.put(6);
    a.rest_a_second();
    let got = a.build("get", json!({ "track": "t1" }));
    assert_eq!(got["before"][0]["blocks"], 6);
    assert!(
        got["before"][0]["when"]
            .as_u64()
            .is_some_and(|w| w > 1_700_000_000)
    );
    // The Library page may show the name.
    a.go_to_library();
    a.says("Anna's hill");
    a.says("Track that you have built");
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn two_windows_lose_nobodys_work() {
    let place = Place::new("built two");
    let mut a = App::with([1280, 1000], place.open());
    a.open(&rom_path());
    a.rest();
    a.new_track("Hill");
    a.put(11);
    a.rest_a_second();
    let mut b = App::with([1280, 1000], place.open());
    b.until_the_game();
    b.rest();
    assert_eq!(b.built(), named(&[("Hill", 2)]));

    // What one has stored comes into the other, if nothing is new there.
    a.put(10);
    a.rest_a_second();
    b.comes_back();
    b.rest();
    assert_eq!(b.built(), named(&[("Hill", 3)]));
    // Both build on.
    a.put(9);
    a.rest_a_second();
    b.build("open", json!({ "track": "t1" }));
    b.put(5);
    b.put(4);
    b.rest_a_second();
    b.rest();
    assert_eq!(b.built(), named(&[("Hill", 4), ("Hill (other window)", 5)]));
    assert_eq!(
        b.app.host.shell().session().state().building.open(),
        Some(2)
    );
    b.says("Nothing is lost");
    a.comes_back();
    a.rest();
    assert_eq!(a.built(), named(&[("Hill", 4), ("Hill (other window)", 5)]));
    // And on they go, each with its own.
    b.put(3);
    b.rest_a_second();
    a.put(8);
    a.rest_a_second();
    for w in [&mut a, &mut b] {
        w.comes_back();
        w.rest();
        assert_eq!(w.built(), named(&[("Hill", 5), ("Hill (other window)", 6)]));
        assert_eq!(w.stored_tracks().len(), 2);
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_goes_into_the_bin_and_comes_back() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.new_track("Hill");
    a.put(11);
    a.rest_a_second();
    a.app.host.studio().wish(tmds_session::Wish::BinTrack(1));
    a.rest();
    assert_eq!(a.built(), []);
    assert_eq!(a.stored_tracks().len(), 0);
    a.says("is in the recycle bin");
    a.press("Undo");
    a.rest();
    assert_eq!(a.built(), named(&[("Hill", 2)]));
    // Another window empties the bin while this one builds: it is a track of its own then.
    let mut b = with_game(&memory);
    let items = b.stored_tracks();
    a.build("open", json!({ "track": "t2" }));
    a.put(10);
    let meant = items.iter().map(Item::meant).collect();
    b.app.desk.library.change(Edit::Delete(meant), None);
    b.rest();
    assert_eq!(b.built(), []);
    a.rest_a_second();
    a.rest();
    a.comes_back();
    a.rest_a_second();
    b.comes_back();
    b.rest();
    for w in [&a, &b] {
        assert_eq!(w.built().len(), 1, "{:?}", w.built());
        assert_eq!(w.built()[0].1, 3);
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn without_the_box_a_track_is_only_open() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.app.desk.library.choose(false);
    a.rest();
    a.new_track("Hill");
    a.rest_a_second();
    assert_eq!(a.track_kept(1), TrackKept::Open);
    assert_eq!(a.stored_tracks().len(), 0);
    assert_eq!(a.app.host.unsaved(), ["the track \"Hill\""]);
    // It is only gone when somebody says so.
    a.app.host.studio().wish(tmds_session::Wish::BinTrack(1));
    a.turns(3);
    a.says("\"Hill\" is not stored. Delete it for good?");
    a.press("Not now");
    a.rest();
    assert_eq!(a.built(), named(&[("Hill", 1)]));
    a.app.host.studio().wish(tmds_session::Wish::BinTrack(1));
    a.turns(40);
    a.press("Delete it for good");
    a.rest();
    assert_eq!(a.built(), []);
    // A disk without room is said once, and tried again with the next change.
    a.app.desk.library.choose(true);
    a.rest();
    memory.0.lock().expect("the memory").on_keep = Some(Trouble::Full);
    a.new_track("Dale");
    a.rest_a_second();
    a.rest();
    assert_eq!(a.track_kept(2), TrackKept::Open);
    let said = a.app.desk.notices.len();
    assert!(said > 0);
    a.rest_a_second();
    assert_eq!(a.app.desk.notices.len(), said);
    memory.0.lock().expect("the memory").on_keep = None;
    a.put(11);
    a.rest_a_second();
    assert_eq!(a.track_kept(2), TrackKept::Kept);
}

/// An older version knows no tracks, and files one that somebody opens there among the others.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_among_the_others_is_known() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.new_track("Hill");
    a.rest_a_second();
    let file = a.stored_tracks()[0].file.clone();
    {
        let mut kept = memory.0.lock().expect("the memory");
        let index = kept.index.as_mut().expect("a list");
        for i in index.items.iter_mut().filter(|i| i.kind == TRACK) {
            (i.kind, i.name) = (OTHER.into(), "thing.tmdstrack".into());
        }
        kept.files.insert("f".repeat(40), b"none of ours".to_vec());
    }
    drop(a);
    let mut a = with_game(&memory);
    assert_eq!(a.built(), named(&[("Hill", 1)]));
    // With the first change it is called what it is.
    a.build("open", json!({ "track": "t1" }));
    a.put(11);
    a.rest_a_second();
    let now = a.stored_tracks();
    assert_eq!((now.len(), now[0].id.as_str()), (1, "tf2"));
    assert_ne!(now[0].file, file);

    // One of a newer version stays where it is, and nothing happens to it.
    let bytes = {
        let session = a.app.host.shell().session();
        let bytes = session.track_file(1).expect("a file");
        let mut json: Json = serde_json::from_slice(&bytes).expect("JSON");
        json["needs"] = 3.into();
        serde_json::to_vec(&json).expect("JSON")
    };
    let new = crate::library::rules::recognise(
        &sha1_smol::Sha1::from(&bytes[..]).digest().to_string(),
        &bytes,
    );
    assert_eq!(new.kind, TRACK);
    let id = "tf3";
    let edit = Edit::Keep(new);
    a.app
        .desk
        .library
        .change(edit, Some(crate::library::bytes_to_keep(&bytes)));
    a.rest();
    a.rest();
    assert_eq!((a.built().len(), a.stored_tracks().len()), (1, 2));
    a.app
        .act(&pages::Act::Show(pages::Thing::Stored(id.into())), &a.w.ctx);
    a.rest();
    a.says("newer version of TMDS Studio");
}

/// Only the frames that the app itself asks for: nobody moves the mouse.
fn by_itself(a: &mut App, most: std::time::Duration) {
    let since = std::time::Instant::now();
    while since.elapsed() < most {
        a.app.host.turn_by(&a.w.ctx, 0.0);
        let app = &mut a.app;
        let next = a.w.frame(Vec::new(), |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        // An answer of the storage wakes the window from another thread.
        let answer = std::time::Duration::from_millis(20);
        let is_busy = a.app.desk.library.is_busy();
        let next = if is_busy { next.min(answer) } else { next };
        std::thread::sleep(next.min(most.saturating_sub(since.elapsed())));
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_is_stored_although_nobody_moves() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.new_track("Hill");
    a.put(11);
    assert_eq!(a.track_kept(1), TrackKept::Waits);
    let frames = a.w.ctx.cumulative_pass_nr();
    by_itself(&mut a, std::time::Duration::from_millis(2500));
    assert_eq!(a.track_kept(1), TrackKept::Kept);
    let frames = a.w.ctx.cumulative_pass_nr() - frames;
    assert!(
        frames < 60,
        "it does not paint all the time for it: {frames}"
    );
}

/// What was built in the last second is in the bin as well, and comes back.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_bin_has_the_track_as_it_is() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.new_track("Hill");
    a.rest_a_second();
    a.put(11);
    a.put(10);
    a.app.host.studio().wish(tmds_session::Wish::BinTrack(1));
    a.rest();
    assert_eq!(a.built(), []);
    a.says("\"Hill\" is in the recycle bin");
    // Another one that looks the same in the list; then another visit, which has to read the names.
    a.new_track("Dale");
    a.put(9);
    a.put(8);
    let dale = a.build("list", json!({}))["tracks"][0]["track"].clone();
    let dale = dale.as_str().expect("a key")[1..]
        .parse()
        .expect("a number");
    a.app.host.studio().wish(tmds_session::Wish::BinTrack(dale));
    a.rest();
    drop(a);
    let mut a = with_game(&memory);
    a.app.act(&pages::Act::OpenBin, &a.w.ctx);
    a.rest();
    a.says("Hill");
    a.says("Dale");
    a.says("A Stadium track, 3 blocks");
    let items: Vec<_> = a.app.desk.library.bin().expect("a bin").all.clone();
    a.app.act(&pages::Act::PutBack(items), &a.w.ctx);
    a.rest();
    let mut all = a.built();
    all.sort();
    assert_eq!(all, named(&[("Dale", 3), ("Hill", 3)]));

    // One that can't be stored is not called binned, nor is it gone.
    a.app.desk.page = Page::Views;
    a.build("open", json!({ "track": "t1" }));
    a.put(7);
    memory.0.lock().expect("the memory").on_keep = Some(Trouble::Full);
    a.app.host.studio().wish(tmds_session::Wish::BinTrack(1));
    a.rest();
    a.says("since it was stored last is only here. Delete that for good?");
    assert_eq!((a.built().len(), a.stored_tracks().len()), (2, 2));
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_closed_game_takes_no_track_with_it() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.new_track("Hill");
    a.rest_a_second();
    // Built, and closed at once.
    a.put(11);
    let forget = pages::Act::Remove(pages::Thing::Game);
    a.app.act(&forget, &a.w.ctx);
    a.rest();
    assert!(a.app.desk.game.is_none());
    assert_eq!(a.app.host.unsaved(), Vec::<String>::new(), "it is stored");
    a.open(&rom_path());
    a.rest();
    assert_eq!(a.built(), named(&[("Hill", 2)]));
    assert_eq!(a.stored_tracks().len(), 1, "it is one track still");
    // With nothing stored it is named before, waits for the game, and is named again before the window goes.
    a.app.desk.library.choose(false);
    a.rest();
    a.new_track("Dale");
    a.turns(2);
    a.app.act(&forget, &a.w.ctx);
    a.turns(2);
    a.says("The track \"Dale\" is not stored on this device. It goes with the game");
    a.press("Forget anyway");
    a.rest();
    assert!(a.app.desk.game.is_none());
    assert_eq!(a.app.host.unsaved(), ["the track \"Dale\""]);
    a.open(&rom_path());
    a.rest();
    let mut all = a.built();
    all.sort();
    assert_eq!(all, named(&[("Dale", 1), ("Hill", 2)]));
    // Whoever forgets everything has said so.
    a.app.host.drives_may_go = true;
    a.app.act(&pages::Act::ForgetEverything, &a.w.ctx);
    a.rest();
    a.open(&rom_path());
    a.rest();
    assert_eq!(a.built(), []);
}

/// A tab has gone before its track was stored: the next visit has it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_a_tab_has_left_is_there_again() {
    use crate::library::left_tracks::LeftTrack;
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.new_track("Hill");
    a.put(11);
    a.rest_a_second();
    let base = a.stored_tracks()[0].meant();
    a.put(10);
    let bytes = a.app.host.shell().session().track_file(1).expect("a file");
    a.rest_a_second();
    let newer = a.stored_tracks()[0].meant();
    drop(a);
    // As it is: the storage had it after all.
    let mut a = with_game(&memory);
    let left = |base: Option<&Meant>| LeftTrack {
        base: base.cloned(),
        bytes: bytes.clone(),
    };
    a.app.desk.built.left.push(left(Some(&base)));
    a.rest();
    assert_eq!(a.built(), named(&[("Hill", 3)]));
    // It was built on what is there now: it takes its place.
    a.build("open", json!({ "track": "t1" }));
    a.put(9);
    a.rest_a_second();
    let now = a.stored_tracks()[0].meant();
    a.app.desk.built.left.push(left(Some(&now)));
    a.rest();
    assert_eq!(a.built(), named(&[("Hill", 3)]));
    assert_eq!(a.stored_tracks()[0].file, newer.1);
    // Another window has gone on meanwhile: both stay.
    a.put(8);
    a.rest_a_second();
    a.app.desk.built.left.push(left(Some(&base)));
    a.rest();
    let mut all = a.built();
    all.sort();
    assert_eq!(all, named(&[("Hill", 4), ("Hill (other window)", 3)]));
    assert_eq!(a.stored_tracks().len(), 2);
}

/// A disk that was full: it is tried again when something was deleted or somebody comes back, and not all the time.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_could_not_be_stored_is_tried_again() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    memory.0.lock().expect("the memory").on_keep = Some(Trouble::Full);
    a.new_track("Hill");
    a.rest_a_second();
    a.rest();
    a.says("Your track is not stored: there is no room left on this device.");
    assert!(a.w.text.contains("Not stored"));
    let changes = || memory.0.lock().expect("the memory").changes;
    let before = changes();
    a.rest_a_second();
    a.rest_a_second();
    assert_eq!(changes(), before, "not again and again");
    memory.0.lock().expect("the memory").on_keep = None;
    a.comes_back();
    a.rest();
    assert_eq!(a.track_kept(1), TrackKept::Kept);
}

/// The window stays until the last change is stored, and says so if it can't be.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_window_waits_for_the_last_track() {
    use eframe::egui::ViewportCommand::{CancelClose, Close};
    let pass = |a: &mut App, closes: bool| {
        a.w.closes = closes;
        let app = &mut a.app;
        a.w.frame(Vec::new(), |ui| {
            let ctx = ui.ctx().clone();
            app.asks_before_closing(&ctx);
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        a.w.asked.clone()
    };
    let place = Place::new("built-last");
    let mut a = App::with([1280, 1000], place.open());
    a.open(&rom_path());
    a.rest();
    a.new_track("Hill");
    a.put(11);
    assert!(pass(&mut a, true).contains(&CancelClose));
    let patience = crate::test_ui::Patience::new();
    while !pass(&mut a, false).contains(&Close) {
        patience.check("the window goes by itself");
    }
    assert!(!pass(&mut a, true).contains(&CancelClose), "and now it may");
    assert_eq!(a.track_kept(1), TrackKept::Kept);
    drop(a);
    let mut a = App::with([1280, 1000], place.open());
    a.until_the_game();
    a.rest();
    assert_eq!(a.built(), named(&[("Hill", 2)]));

    // Without room it asks, and names what would go.
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.new_track("Dale");
    memory.0.lock().expect("the memory").on_keep = Some(Trouble::Full);
    let asked = pass(&mut a, true);
    assert!(asked.contains(&CancelClose));
    let patience = crate::test_ui::Patience::new();
    while !a.w.text.contains("Close anyway") {
        assert!(!pass(&mut a, false).contains(&Close));
        patience.check("the question");
    }
    a.says("The track \"Dale\" is not stored on this device.");
}

/// The next day: whoever has closed the app while building goes on there. Whoever has left the track before sees that there is one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_next_day_the_track_is_at_hand() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.new_track("Hill");
    a.put(11);
    a.rest_a_second();
    a.app.store_the_last();
    drop(a);
    let mut a = with_game(&memory);
    a.turns(3);
    let open = |a: &App| a.app.host.shell().session().state().building.open();
    assert_eq!(open(&a), Some(1), "{}", a.w.text);
    a.says("Hill");
    a.says("Fits here");
    a.press("< Tracks");
    a.rest();
    assert_eq!(open(&a), None);
    a.says("Your tracks (1)");
    a.rest_a_second();
    a.app.store_the_last();
    drop(a);
    let mut a = with_game(&memory);
    a.turns(3);
    assert_eq!(open(&a), None);
    a.says("Your tracks (1)");
    // Closed in it once more, and then something else is asked for first: that is what somebody wants to see.
    a.build("open", json!({ "track": "t1" }));
    a.turns(3);
    a.rest_a_second();
    a.app.store_the_last();
    drop(a);
    let mut a = App::with([1280, 1000], Box::new(memory.clone()));
    a.until_the_game();
    for v in &mut a.app.source_views {
        let _ = v.select("sta/practice/2");
    }
    a.rest();
    a.turns(3);
    assert_eq!(a.open_race(), "sta/practice/2");
    assert_eq!(open(&a), None);
}

/// Two windows have left the same track, or one that this version cannot open: nothing comes twice, and nothing behind it is lost.
#[test]
#[ignore = "needs TMDS_ROM"]
fn left_tracks_come_once_and_all_of_them() {
    use crate::library::left_tracks::LeftTrack;
    let file = |name: &str, id: u8| {
        let mut a = with_game(&Memory::default());
        a.new_track(name);
        a.put(11);
        let session = a.app.host.shell().session();
        let mut json: Json =
            serde_json::from_slice(&session.track_file(1).expect("a file")).expect("JSON");
        json["id"] = format!("{id:016x}").into();
        json
    };
    let left = |j: &Json| LeftTrack {
        base: None,
        bytes: serde_json::to_vec(j).expect("JSON"),
    };
    let (hill, dale, mut bad) = (file("Hill", 1), file("Dale", 2), file("Bad", 3));
    bad["blocks"][1][0] = "sta/0xfe".into();
    let mut changed = hill.clone();
    changed["name"] = "Hill as well".into();
    for keeps in [true, false] {
        let memory = Memory::default();
        let mut a = with_game(&memory);
        if !keeps {
            a.app.desk.library.choose(false);
            a.rest();
        }
        // In one frame.
        let all = [&hill, &bad, &hill, &changed, &dale];
        a.app.desk.built.left.extend(all.map(left));
        a.rest();
        a.turns(3);
        a.says("can't be opened");
        let names = |a: &App| {
            let mut all: Vec<String> = a.built().into_iter().map(|b| b.0).collect();
            all.sort();
            all
        };
        assert_eq!(
            names(&a),
            ["Dale", "Hill", "Hill as well (other window)"],
            "{keeps}"
        );
        // Said once, and it can be closed.
        a.app.desk.notices.clear();
        a.turns(20);
        a.rest_a_second();
        assert!(!a.w.text.contains("can't be opened"), "{}", a.w.text);
        // It is still here, and is named before the window goes. So no place is emptied.
        assert!(!a.app.desk.built.is_all_stored());
        let unsaved = a.app.host.unsaved();
        let has = |what: &str| unsaved.iter().any(|u| u.contains(what));
        assert!(
            has("a track that can't be opened") || has("Bad"),
            "{unsaved:?}"
        );
        assert_eq!(has("Dale"), !keeps, "{unsaved:?}");
        // With the next game it is tried again.
        a.app.host.drives_may_go = true;
        a.app.act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx);
        a.rest();
        a.open(&rom_path());
        a.rest();
        a.turns(3);
        a.says("can't be opened");
        assert_eq!(names(&a).len(), 3, "{:?}", names(&a));
    }
}

/// Whoever forgets everything has nothing stored by that, also not what could not be stored until then.
#[test]
#[ignore = "needs TMDS_ROM"]
fn forgetting_everything_stores_nothing() {
    for full in [true, false] {
        let memory = Memory::default();
        let mut a = with_game(&memory);
        if full {
            memory.0.lock().expect("the memory").on_keep = Some(Trouble::Full);
        }
        a.new_track("Hill");
        a.put(11);
        if full {
            a.rest_a_second();
            a.rest();
        }
        // There is room again just now, as things are deleted.
        memory.0.lock().expect("the memory").on_keep = None;
        a.app.host.drives_may_go = true;
        a.app.act(&pages::Act::ForgetEverything, &a.w.ctx);
        a.rest();
        a.rest_a_second();
        {
            let kept = memory.0.lock().expect("the memory");
            let items = kept.index.iter().flat_map(|i| &i.items);
            assert_eq!(items.filter(|i| i.kind == TRACK).count(), 0, "full: {full}");
            assert!(kept.files.is_empty(), "{:?}", kept.files.keys());
        }
        assert_eq!(a.app.host.unsaved(), Vec::<String>::new());
        a.open(&rom_path());
        a.rest();
        assert_eq!(a.built(), []);
    }
}

/// Another window was at the storage: nobody is told, and it is tried again by itself.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_busy_storage_is_tried_again() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.new_track("Hill");
    memory.0.lock().expect("the memory").on_keep = Some(Trouble::Busy);
    a.rest_a_second();
    a.rest();
    assert!(!a.w.text.contains("Hill\" is"), "{}", a.w.text);
    assert_eq!(a.app.desk.notices.len(), 0);
    assert!(!a.app.desk.built.is_all_stored());
    memory.0.lock().expect("the memory").on_keep = None;
    by_itself(&mut a, std::time::Duration::from_millis(3000));
    assert_eq!(a.track_kept(1), TrackKept::Kept);
    assert!(a.app.desk.built.is_all_stored());
}

/// The questions before something is deleted say which track it is, and what stays.
#[test]
#[ignore = "needs TMDS_ROM"]
fn before_deleting_it_is_said_what_goes() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.new_track("Hill");
    a.rest_a_second();
    let item = a.stored_tracks()[0].clone();
    let question = a.app.desk.built.called(&item).to_owned();
    assert_eq!(question, "Hill");
    // It is stored, and what was built since is not.
    memory.0.lock().expect("the memory").on_keep = Some(Trouble::Full);
    a.put(11);
    a.app.host.studio().wish(tmds_session::Wish::BinTrack(1));
    a.rest();
    a.says("What you have built on \"Hill\" since it was stored last is only here.");
    a.says("The track stays as it was stored.");
    memory.0.lock().expect("the memory").on_keep = None;
    a.turns(40);
    a.press("Delete it for good");
    a.rest();
    a.rest();
    assert_eq!(a.built(), named(&[("Hill", 1)]), "as it was stored");
    // Out of the bin for good.
    let number = {
        let list = a.build("list", json!({}));
        let t = list["tracks"][0]["track"]
            .as_str()
            .expect("a key")
            .to_owned();
        t[1..].parse().expect("a number")
    };
    a.app
        .host
        .studio()
        .wish(tmds_session::Wish::BinTrack(number));
    a.rest();
    a.app.act(&pages::Act::OpenBin, &a.w.ctx);
    a.rest();
    a.app.desk.notices.clear();
    let items: Vec<_> = a.app.desk.library.bin().expect("a bin").all.clone();
    a.app.act(&pages::Act::AskDelete(items), &a.w.ctx);
    a.turns(2);
    a.says("Delete \"Hill\" for good?");
}

/// What is driven on a track that is built here is found again on it, also the next time; and if the track is another one by then, that is said.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_drive_leads_to_the_track_that_is_built_here() {
    let show = |a: &mut App| {
        let id = a.items()[0].id.clone();
        a.app
            .act(&pages::Act::Show(pages::Thing::Stored(id)), &a.w.ctx);
        a.rest();
    };
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.new_track("Hill");
    (9..12).rev().for_each(|z| a.put(z));
    a.rest_a_second();

    let built = |a: &App| {
        let session = a.app.host.shell().session();
        let s = session.state();
        let (kit, track) = (
            s.building.kit().expect("a game"),
            s.doc.built(1).expect("a track"),
        );
        let packed = kit.packed(track, s.building.record(1).expect("its record"));
        packed.expect("a track").identity().expect("a layout")
    };
    let track = built(&a);
    // Nobody builds any more: it is a race like any other, with its name and a way back.
    for v in &mut a.app.source_views {
        v.open_track(track);
    }
    a.rest();
    assert_eq!(a.open_race(), track.name());
    for text in ["Hill", "Built here", "Build on it", "Your tracks (1)"] {
        a.says(text);
    }
    for text in ["Last saved", "Slot of the save", "in the editor"] {
        assert!(!a.sees(text), "{text}:\n{}", a.w.text);
    }
    a.drive(120);
    assert_eq!(a.items()[0].on.as_deref(), Some(track.name().as_str()));
    a.go_to_library();
    a.says("your track \"Hill\"");
    a.track("des/easy/1");
    a.app.store_the_last();
    drop(a);

    let mut a = with_game(&memory);
    show(&mut a);
    let there = (track.name(), Some("Drive 1".to_owned()));
    assert_eq!((a.open_race(), a.watched()), there);
    // Out of the builder, too, whatever is in it.
    a.press("Build on it");
    a.rest();
    assert_eq!(
        a.app.host.shell().session().state().building.open(),
        Some(1)
    );
    show(&mut a);
    assert_eq!((a.open_race(), a.watched()), there);
    // One more block, and it was driven on what the track was before.
    a.press("Build on it");
    a.rest();
    a.put(8);
    a.rest_a_second();
    a.go_to_library();
    a.says("on an earlier state of your track \"Hill\"");
    show(&mut a);
    a.says("It was driven on a track of yours as that was before you changed it.");
    let said = a.app.desk.notices.iter().any(|n| n.text.contains("Hill"));
    assert!(!said, "a notice is written into the log");
    a.call("edit.undo", json!({}));
    a.rest();
    show(&mut a);
    assert_eq!((a.open_race(), a.watched()), there);
}

/// From the page of the blocks into the editor and back. What was changed is stored nowhere yet, so whoever closes the game or the window is asked; one that is still as the
/// game has it is nobody's work.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_changed_block_goes_with_the_window() {
    let mut a = with_game(&Memory::default());
    let all = a.app.source_views.iter();
    let page = all.map(|v| v.title()).position(|t| t == "Blocks");
    let shown = |a: &App| a.app.mode;
    a.app.mode = page;
    a.turns(3);
    let blocks = &mut a.app.source_views[page.expect("the page")];
    blocks.select("sta/0x02").expect("a block");
    a.turns(3);
    a.press("Change this block");
    a.turns(4);
    assert_ne!(shown(&a), page, "the editor is beside the tracks");
    assert!(a.w.text.contains("Three trial cars"), "{}", a.w.text);
    assert_eq!(a.app.host.unsaved(), [""; 0]);
    assert!(a.app.host.is_at_ease());

    a.call("own.shape", json!({ "kind": "hill" }));
    a.turns(3);
    assert_eq!(a.app.host.unsaved(), ["the block \"My block\""]);
    assert!(
        !a.app.host.is_at_ease(),
        "no new version is fetched over it"
    );
    a.press("< Back");
    a.turns(4);
    assert_eq!(shown(&a), page, "where they came from");
    // The same one goes on.
    a.press("Change this block");
    a.turns(4);
    assert!(a.w.text.contains("My block") && a.w.text.contains("Undo"));
    assert_eq!(a.app.host.changed_blocks().len(), 1);
    // A start is somebody's place on the track, and can't be changed yet.
    a.press("< Back");
    a.turns(4);
    let blocks = &mut a.app.source_views[page.expect("the page")];
    blocks.select("sta/0x04").expect("a start");
    a.turns(3);
    a.press("Change this block");
    a.turns(3);
    assert_eq!(shown(&a), page);
}
