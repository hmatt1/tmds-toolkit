//! Giving a track away and taking one in the whole app (`docs/studio/track-builder.md` 4.6): the way of the file from one library to another. What it is made of is in the game, so these need
//! the ROM.

use tmds_core::blocks::BlockFile;

use super::super::own_block_tests::{hill, made_up};
use super::*;
use crate::library::index::{ASKED, FILE, PROGRAM, how};
use crate::library::store::Trouble;
use crate::viewers::track::ENDING;

impl App {
    /// A copy of a track of the game with six blocks more, called *Annas Hof*, and what a race on it is called.
    fn annas_track(&mut self) -> TrackSource {
        self.call("build.copy", json!({ "of": OF, "name": "Annas Hof" }));
        let mut left = 6;
        'all: for x in (0..20).rev() {
            for z in 0..20 {
                let block = json!({ "block": "sta/0x02", "cell": [x, 0, z] });
                let place = json!({ "track": "last", "blocks": [block] });
                let mut session = self.app.host.shell().session();
                left -= i32::from(session.call(Caller::Person, "build.place", place).is_ok());
                if left == 0 {
                    break 'all;
                }
            }
        }
        assert_eq!(left, 0, "there is room");
        self.rest();
        self.race_of(1)
    }

    fn race_of(&self, number: u32) -> TrackSource {
        let session = self.app.host.shell().session();
        let s = session.state();
        let track = s.doc.built(number).expect("a track");
        let record = s.building.record(number).expect("its record");
        s.building.kit().expect("the game").source(track, record)
    }

    fn share(&mut self) {
        self.call("build.open", json!({ "track": "t1" }));
        self.rest();
        // Its little arrow is part of the text.
        let mut all = self.w.places.iter();
        let more = all
            .find(|(t, _)| t.trim() == "More")
            .map(|(t, _)| t.clone());
        self.press(&more.expect("the menu"));
        self.press("Share it");
        self.rest();
    }

    /// The file that somebody gets who presses the button.
    fn save_it(&mut self) -> (String, Vec<u8>) {
        self.press("Save the file");
        self.rest();
        let last = self.app.desk.saver.saved.pop();
        last.expect("a file")
    }

    fn add_file(&mut self, name: &str, bytes: &[u8]) {
        let folder = Folder::new("a track from a friend");
        let path = folder.0.join(name);
        std::fs::write(&path, bytes).expect("a temporary file");
        self.open(&path);
        self.rest();
    }

    fn names_of_tracks(&self) -> Vec<String> {
        let session = self.app.host.shell().session();
        let all = session.state().doc.all_built();
        all.map(|(_, t)| t.name.to_string()).collect()
    }
}

fn text_of(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("text")
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_goes_to_a_friend() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let track = a.annas_track();
    a.on_built(track);
    a.drive(420);
    assert_eq!(a.items().len(), 1);
    a.share();
    a.says("This track goes on from Stadium A1.");
    a.says("needs their own game");
    // Nothing is ticked, so nothing of the person is in it: not even in what the file is called.
    let (name, plain) = a.save_it();
    assert_eq!(name, format!("Track_for_a_friend.{ENDING}"));
    let text = text_of(&plain);
    assert!(
        !text.contains("Annas") && !text.contains("ghosts"),
        "{text}"
    );
    assert!(plain.len() < 1000, "{}", plain.len());
    a.press("Its name");
    a.press("not finished, \"Drive 1\"");
    let (name, whole) = a.save_it();
    assert_eq!(name, format!("Annas_Hof.{ENDING}"));
    let text = text_of(&whole);
    assert!(text.contains("Annas Hof") && !text.contains("Drive 1"));
    println!(
        "{} and {} bytes with a drive of 7 s",
        plain.len(),
        whole.len()
    );
    a.goes_back("The builder");
    a.rest();
    assert_eq!(a.view(), "Tracks");
    drop(a);

    // The friend.
    let memory = Memory::default();
    let mut b = with_game(&memory);
    b.add_file("whatever.tmdstrack", &whole);
    for says in [
        "Annas Hof",
        "Not said",
        "Stadium A1. That part comes out of your game",
        "1 drive to watch",
    ] {
        b.says(says);
    }
    assert!(b.names_of_tracks().is_empty(), "only looked at");
    b.press("Open this track");
    b.rest();
    b.says("\"Annas Hof\" is in your library now, among the tracks you have built. The drive that came with it is in your library, too.");
    assert!(!b.sees("Your ghost is stored"), "one message for all of it");
    assert_eq!(b.open_race(), track.name(), "the same one to drive on");
    assert_eq!(b.names_there(), ["From a friend"]);
    let ghosts = b.items();
    assert_eq!(ghosts.len(), 1);
    assert_eq!(ghosts[0].from.as_deref(), Some(FILE), "nobody's best");
    // They drive on it like on any other.
    b.drive(300);
    assert_eq!(b.items().len(), 2);
    // Once more: it is there already.
    b.add_file("again.tmdstrack", &whole);
    b.press("Open this track");
    b.rest();
    b.says("You have this track already: \"Annas Hof\".");
    assert_eq!((b.names_of_tracks().len(), b.items().len()), (1, 2));
    // Without a name in it the file's is the next best, but for the one that we give it.
    b.call("build.set", json!({ "track": "t1", "laps": 7 }));
    b.call("build.place", json!({ "track": "t1", "replace": true, "blocks": [{ "block": "sta/0x02", "cell": [0, 0, 0] }] }));
    b.add_file("Track_for_a_friend (1).tmdstrack", &plain);
    b.press("Open this track");
    b.rest();
    assert_eq!(b.names_of_tracks(), ["Annas Hof", "Track from a friend"]);
    b.app.store_the_last();
    drop(b);
    let b = with_game(&memory);
    assert_eq!(b.names_of_tracks(), ["Annas Hof", "Track from a friend"]);
}

/// Whoever has no game yet sees what the file is, and what it takes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_waits_for_the_game() {
    let mut a = with_game(&Memory::default());
    a.annas_track();
    a.share();
    let (_, file) = a.save_it();
    drop(a);
    let mut b = App::with([390, 844], Box::new(Memory::default()));
    b.rest();
    b.add_file("a.tmdstrack", &file);
    b.says("Add your game, and you can open it");
    b.open(&rom_path());
    b.rest();
    b.says("Stadium A1. That part comes out of your game");
    b.press("Open this track");
    b.rest();
    assert_eq!(b.names_of_tracks(), ["a"]);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn what_cant_be_shared_or_opened_is_said() {
    let mut a = with_game(&Memory::default());
    a.call("build.copy", json!({ "of": OF }));
    a.share();
    a.says("This is Stadium A1 as the game has it. Everybody who has the game has it already.");
    assert!(!a.sees("Save the file"));
    // Somebody else changes it meanwhile: the page is about what is there now.
    a.call(
        "build.set",
        json!({ "track": "t1", "name": "Another name" }),
    );
    a.rest();
    a.says("Another name");
    a.goes_back("The builder");
    let newer = br#"{ "format": "tmds-track", "version": 9, "needs": 9, "blocks": "folded" }"#;
    a.add_file("a.tmdstrack", newer);
    a.says("This track was made with a newer version of TMDS Studio");
    a.app.desk.notices.clear();
    a.add_file("letter.tmdstrack", b"Dear diary");
    a.says("This is no track of TMDS Studio.");
    assert!(!a.w.text.contains("diary"));
    // It is one, but not for this game.
    let other = json!({ "format": "tmds-track", "version": 3, "needs": 3, "environment": "stadium", "kind": "race", "laps": 3,
        "layout": "00".repeat(20), "from": [{ "track": "sta/easy/0", "moved": [0, 0, 0], "rotation": 0 }], "blocks": [[0, 0, 5]] });
    a.add_file("other.tmdstrack", other.to_string().as_bytes());
    a.says("This track can't be opened");
    a.says("not in your game as it was in the game of whoever built it");
    assert!(!a.sees("Open this track"));
    assert_eq!(a.names_of_tracks().len(), 1);
}

/// A block that was made from one of the game's stays here, and both of them are told.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_drive_on_a_block_of_ones_own_says_that_it_is_missing() {
    let mut a = with_game(&Memory::default());
    let track = a.annas_track();
    a.add_file(
        "small.tmdsblock",
        &hill("Small hill", 1, 100).write().expect("a file"),
    );
    a.press("Keep it");
    a.rest();
    a.on_built(track);
    let file = std::rc::Rc::new(hill("Small hill", 1, 100));
    assert!(a.app.use_block(&file));
    a.rest();
    a.drive(420);
    a.share();
    a.press("not finished, \"Drive 1\"");
    a.says("\"Small hill\" can't go along: it was made from something of the game.");
    let (_, file) = a.save_it();
    let mut b = with_game(&Memory::default());
    b.add_file("a.tmdstrack", &file);
    b.says("in place of the game's block Stadium 0x02. That block is not in the file.");
    b.press("Open this track");
    b.rest();
    assert_eq!((b.names_of_tracks().len(), b.items().len()), (1, 1));
}

/// A file with this track and this drive in it, and the library it was made in.
fn shared_with_a_drive() -> (Memory, Vec<u8>) {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let track = a.annas_track();
    a.on_built(track);
    a.drive(420);
    a.share();
    a.press("not finished, \"Drive 1\"");
    let (_, file) = a.save_it();
    a.app.store_the_last();
    (memory, file)
}

/// The puzzles with 2, 4 and 6 blocks: neither a copy nor a solution lets one of them out as somebody's own.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_smallest_puzzles_stay_with_the_game() {
    for (puzzle, given) in [
        ("puz/practice/0", 2),
        ("puz/practice/1", 4),
        ("puz/easy/0", 6),
    ] {
        let mut a = with_game(&Memory::default());
        a.track(puzzle);
        a.call("build.copy", json!({ "of": puzzle }));
        a.call("build.solve", json!({ "puzzle": puzzle }));
        let get = a.call("build.get", json!({ "track": "t2" }));
        assert_eq!(get["blocks"], given, "{puzzle}");
        let ask = |track: &str| json!({ "track": track, "to": "return" });
        let refused = |a: &App, track: &str| {
            let mut session = a.app.host.shell().session();
            let e = session.call(Caller::Person, "build.export", ask(track));
            e.expect_err("refused").why().map(str::to_owned)
        };
        assert_eq!(refused(&a, "t1").as_deref(), Some("the_games"));
        assert_eq!(refused(&a, "t2").as_deref(), Some("nothing_placed"));
        // The first block that the puzzle gives, wherever it can stand.
        let stock = get["puzzle"]["to_build_with"]
            .as_array()
            .expect("a stock")
            .clone();
        let mut places = stock.iter().flat_map(|s| {
            let block = s["block"].clone();
            (0..8000)
                .map(move |i| json!({ "block": block, "cell": [i % 20, i / 400, i / 20 % 20] }))
        });
        let is_put = places.any(|b| {
            let mut session = a.app.host.shell().session();
            let place = json!({ "track": "t2", "blocks": [b] });
            session.call(Caller::Person, "build.place", place).is_ok()
        });
        assert!(is_put, "{puzzle}");
        let file = a.call("build.export", ask("t2"))["bytes"].clone();
        let file = tmds_session::from_base64(file.as_str().expect("a file")).expect("bytes");
        let j: Json = serde_json::from_slice(&file).expect("JSON");
        assert_eq!(j["from"][0]["track"], puzzle);
        assert_eq!(j["blocks"][0], json!([0, 0, given]));
        assert_eq!(
            j["blocks"].as_array().map(Vec::len),
            Some(2),
            "and one of one's own"
        );
    }
}

/// Only what is known to be the person's is called that. A friend's is not offered at all.
#[test]
#[ignore = "needs TMDS_ROM"]
fn drives_of_others_are_not_called_ones_own() {
    let (memory, _) = shared_with_a_drive();
    let set = |from: Option<&str>| {
        let mut kept = memory.0.lock().expect("the memory");
        let items = &mut kept.index.as_mut().expect("a list").items;
        let drive = items.iter_mut().find(|i| i.name == "Drive 1");
        drive.expect("there").from = from.map(str::to_owned);
    };
    let whose = "Nobody has said whose these are";
    for (from, is_offered, is_apart) in [
        (Some(DRIVE), true, false),
        (Some(ASKED), true, true),
        (None, true, true),
        (Some(FILE), false, false),
        (Some(PROGRAM), false, false),
    ] {
        set(from);
        let mut a = with_game(&memory);
        a.share();
        a.says("Your drives on it");
        assert_eq!(a.sees("not finished, \"Drive 1\""), is_offered, "{from:?}");
        assert_eq!(a.sees(whose), is_apart, "{from:?}");
        assert_eq!(
            a.w.text.contains("There is none of yours"),
            from != Some(DRIVE),
            "{from:?}"
        );
    }
}

/// Nothing is said to be in the library that the storage has not taken.
#[test]
#[ignore = "needs TMDS_ROM"]
fn it_is_stored_when_the_storage_says_so() {
    let (_, file) = shared_with_a_drive();
    let memory = Memory::default();
    let mut b = with_game(&memory);
    b.add_file("Hof.tmdstrack", &file);
    memory.0.lock().expect("the memory").on_keep = Some(Trouble::Full);
    b.press("Open this track");
    b.turn_until("what has become of it", |b| {
        b.w.text.contains("\"Hof\" is open")
    });
    b.says("\"Hof\" is open, but not stored: it goes with this window.");
    let texts = |b: &App| {
        let all = b.app.desk.notices.iter().map(|n| n.text.clone());
        all.collect::<Vec<_>>().join("\n")
    };
    assert!(!texts(&b).contains("is in your library"), "{}", texts(&b));
    assert_eq!(b.names_of_tracks(), ["Hof"], "it is open all the same");
    // While the storage takes its time, nothing is claimed either.
    let memory = Memory::default();
    let mut b = with_game(&memory);
    b.add_file("Hof.tmdstrack", &file);
    let shut = memory.shut();
    b.press("Open this track");
    b.turn_until("the track", |b| !b.names_of_tracks().is_empty());
    b.turns(5);
    assert!(!texts(&b).contains("\"Hof\" is "), "{}", texts(&b));
    drop(shut);
    b.turn_until("the answer", |b| {
        b.w.text.contains("\"Hof\" is in your library now")
    });
    b.rest();
    assert!(texts(&b).contains("The drive that came with it is in your library, too."));
}

/// Whoever opens their own file has their own drives there already, under their names.
#[test]
#[ignore = "needs TMDS_ROM"]
fn ones_own_drive_does_not_come_back_as_a_friends() {
    let (memory, file) = shared_with_a_drive();
    let mut a = with_game(&memory);
    a.add_file("a.tmdstrack", &file);
    a.press("Open this track");
    a.rest();
    a.turn_until("the word about it", |a| {
        a.w.text.contains("You have this track already")
    });
    a.rest();
    let names: Vec<String> = a.items().into_iter().map(|i| i.name).collect();
    assert_eq!(names, ["Drive 1"]);
    // Another drive of the same length that is not finished either is another one.
    a.drive(420);
    a.rest();
    let mut b = with_game(&Memory::default());
    b.add_file("a.tmdstrack", &file);
    b.press("Open this track");
    b.rest();
    b.turn_until("the drive", |b| b.items().len() == 1);
    assert_eq!(b.items()[0].name, "From a friend");
}

/// What another window has deleted is nobody's to wait for.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_ticked_drive_can_be_deleted_elsewhere() {
    let (memory, _) = shared_with_a_drive();
    let mut a = with_game(&memory);
    a.share();
    a.press("not finished, \"Drive 1\"");
    let drive = a.items()[0].clone();
    {
        let mut kept = memory.0.lock().expect("the memory");
        let index = kept.index.as_mut().expect("a list");
        let edit = Edit::Move {
            items: vec![drive.meant()],
            how: how::MOVED,
            by: crate::library::index::by::PERSON,
        };
        index.make_with(&edit, 5, &[]).expect("goes");
        index.generation += 1;
    }
    // Somebody comes back while the drive is still being read: the list is asked for right after that.
    let shut = memory.shut();
    a.press("Save the file");
    assert!(a.app.desk.library.is_busy());
    for focused in [false, true] {
        a.w.unfocused = !focused;
        a.turns(1);
    }
    drop(shut);
    a.rest();
    a.says("A drive that you had ticked was deleted in another window. It does not go along.");
    assert!(!a.sees("not finished, \"Drive 1\""));
    a.app.desk.saver.saved.clear();
    let (_, file) = a.save_it();
    assert!(!text_of(&file).contains("ghosts"));
}

/// A storage that has stopped answering keeps nobody from their track, and is not waited for without a word.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_silent_storage_is_no_reason_to_do_nothing() {
    let (memory, file) = shared_with_a_drive();
    // Somebody else's library, with a track in it that nobody gets to read.
    let mut b = with_game(&memory);
    b.add_file("Hof.tmdstrack", &file);
    b.app.desk.library.patience = std::time::Duration::from_secs(4);
    let shut = memory.shut();
    b.app.desk.library.load();
    b.press("Open this track");
    b.turn_until("a word about it", |b| {
        let mut all = b.app.desk.notices.iter();
        all.any(|n| {
            n.text
                .starts_with("The track is not open yet: your library hasn't answered.")
        })
    });
    // It is given up, and the track opens without it.
    b.turn_until("the track", |b| b.app.desk.give.is_done());
    let all: Vec<&str> = b.app.desk.notices.iter().map(|n| n.text.as_str()).collect();
    assert!(!all.iter().any(|t| t.contains("not open yet")), "{all:?}");
    assert!(
        all.iter()
            .any(|t| t.contains("You have this track already")),
        "{all:?}"
    );
    drop(shut);

    // It had been silent for long before somebody pressed the button, with a track in its list that nobody will read any more.
    let mut b = with_game(&memory);
    b.add_file("Hof.tmdstrack", &file);
    b.app.desk.library.patience = std::time::Duration::ZERO;
    let shut = memory.shut();
    b.app.desk.library.load();
    b.turn_until("its silence", |b| b.app.desk.library.trouble().is_some());
    b.app.desk.built.forget();
    b.app.desk.notices.clear();
    b.turns(1);
    b.press("Open this track");
    b.turns(1);
    b.turn_until("the track", |b| b.app.desk.give.is_done());
    let all: Vec<&str> = b.app.desk.notices.iter().map(|n| n.text.as_str()).collect();
    assert!(
        all.iter()
            .any(|t| t.contains("You have this track already")),
        "{all:?}"
    );
    drop(shut);
}

/// The library has stopped answering. That is said, and nothing is saved later that nobody asks for any more.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_file_is_never_saved_by_itself() {
    let (memory, _) = shared_with_a_drive();
    let mut a = with_game(&memory);
    a.share();
    a.app.desk.saver.saved.clear();
    a.press("not finished, \"Drive 1\"");
    a.app.desk.library.patience = std::time::Duration::from_secs(1);
    let shut = memory.shut();
    a.press("Save the file");
    a.turns(2);
    a.says("A drive is being read out of your library.");
    // Whoever takes the tick away meanwhile has not asked for that file.
    a.press("not finished, \"Drive 1\"");
    a.turns(3);
    a.says("Nothing was saved yet: you have changed what goes along.");
    a.press("not finished, \"Drive 1\"");
    a.press("Save the file");
    a.turn_until("what is wrong", |a| {
        a.w.text.contains("that doesn't answer. Take its tick away")
    });
    a.press("not finished, \"Drive 1\"");
    a.turns(5);
    assert!(a.app.desk.saver.saved.is_empty(), "nobody has asked for it");
    // It answers again: still nothing comes by itself.
    drop(shut);
    a.app.desk.library.load();
    a.rest();
    assert!(a.app.desk.saver.saved.is_empty());
    let (_, file) = a.save_it();
    assert!(!text_of(&file).contains("ghosts"));
}

/// *Forget everything* forgets what is on its way as well.
#[test]
#[ignore = "needs TMDS_ROM"]
fn nothing_of_a_friend_lands_in_the_new_library() {
    let (memory, file) = shared_with_a_drive();
    let mut b = with_game(&memory);
    b.add_file("Hof.tmdstrack", &file);
    // The person's own drive is like the friend's as far as the list knows, so it has to be read first.
    let shut = memory.shut();
    b.press("Open this track");
    b.turn_until("the ghost", |b| b.app.desk.give.compares());
    b.app.act(&pages::Act::ForgetEverything, &b.w.ctx.clone());
    drop(shut);
    b.turn_until("nothing", |b| b.app.desk.game.is_none());
    b.rest();
    assert!(b.app.desk.give.is_done());
    assert!(b.app.desk.ghosts.is_empty() && b.items().is_empty());
    b.open(&rom_path());
    b.rest();
    assert!(b.items().is_empty() && b.names_of_tracks().is_empty());
}

/// A block of which nothing is the game's goes the whole way, and the friend's library calls it as it can.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_of_ones_own_goes_to_a_friend() {
    let mut a = with_game(&Memory::default());
    let track = a.annas_track();
    let bumps = made_up("Bumps", 5);
    a.app.keep_block(&bumps, None).expect("room");
    a.rest();
    a.on_built(track);
    assert!(a.app.use_block(&std::rc::Rc::new(bumps)));
    a.rest();
    a.drive(300);
    a.share();
    a.press("not finished, \"Drive 1\"");
    a.says("It goes along whole, with its name.");
    a.press("The block \"Bumps\"");
    let (_, file) = a.save_it();
    let mut b = with_game(&Memory::default());
    // They have another one of that name.
    b.app
        .keep_block(&hill("Bumps", 9, 200), None)
        .expect("room");
    b.rest();
    b.add_file("Hof.tmdstrack", &file);
    b.says("Bumps");
    b.press("Open this track");
    b.rest();
    b.turn_until("the word about it", |b| {
        b.w.text.contains("is in your library now")
    });
    b.says("Its block \"Bumps 2\" is in your library as well.");
}

impl App {
    /// Stadium A1 as it is, with this block in place of so many of its straights.
    fn hilly_track(&mut self, file: &BlockFile, count: usize) -> TrackSource {
        self.call("build.copy", json!({ "of": OF, "name": "Annas Hof" }));
        let got = self.call("build.get", json!({ "track": "t1" }));
        let list = got["list"].as_array().expect("a list").iter();
        let all = list.filter(|b| b["block"] == "sta/0x02").take(count);
        let all: Vec<Json> = all
            .map(|b| json!({ "block": b["block"], "cell": b["cell"] }))
            .collect();
        assert_eq!(all.len(), count);
        let own = tmds_core::build::Carried::of(file).expect("a recipe");
        let wear = json!({ "track": "t1", "blocks": all, "own": own.json() });
        self.call("build.wear", wear);
        self.rest();
        self.race_of(1)
    }

    fn own_blocks(&self) -> Vec<String> {
        let index = self.app.desk.library.index().into_iter();
        let all = index.flat_map(Index::kept);
        let all = all.filter(|i| i.kind == crate::library::index::BLOCK);
        all.map(|i| i.name.clone()).collect()
    }

    fn more(&mut self) {
        let mut all = self.w.places.iter();
        let more = all
            .find(|(t, _)| t.trim() == "More")
            .map(|(t, _)| t.clone());
        self.press(&more.expect("the menu"));
        self.turns(2);
    }
}

/// The whole way of a track of the game with hills on it: the file has neither the layout nor a shape, the friend's game makes the hills, and they drive on the very same track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_with_hills_goes_to_a_friend() {
    let mut a = with_game(&Memory::default());
    let file = hill("Annas Huegel", 1, 150);
    let track = a.hilly_track(&file, 5);
    a.on_built(track);
    a.drive(420);
    a.share();
    a.says("This track goes on from Stadium A1.");
    a.says("\"Annas Huegel\", in 5 places.");
    a.says("Only what you have done to the game's blocks goes along.");
    assert!(!a.w.text.contains("That can't be shared yet"));
    let (_, plain) = a.save_it();
    let text = text_of(&plain);
    assert!(
        !text.contains("Annas") && !text.contains("sta/0x04"),
        "{text}"
    );
    let j: Json = serde_json::from_str(&text).expect("JSON");
    let rows = j["blocks"].as_array().expect("a list");
    let is_run = |r: &Json| r.as_array().is_some_and(|r| r.len() == 3);
    assert!(rows.iter().all(is_run), "none of the game's blocks: {text}");
    // Nor the shape, however somebody would write it down.
    let shape = file.block.ground.shape.as_ref().expect("a shape").bytes();
    for i in 0..3 {
        let part = tmds_session::to_base64(&shape[i..i + 24]);
        assert!(!text.contains(&part));
    }
    println!("{} bytes", plain.len());
    a.press("What this block is called");
    a.press("not finished, \"Drive 1\"");
    assert!(
        !a.sees("Blocks of your own"),
        "the drive needs none beside the track"
    );
    let (_, whole) = a.save_it();
    assert!(text_of(&whole).contains("Annas Huegel"));
    drop(a);

    let memory = Memory::default();
    let mut b = with_game(&memory);
    b.add_file("Hof.tmdstrack", &plain);
    b.says("A block without a name, in 5 places.");
    b.add_file("Hof.tmdstrack", &whole);
    b.says("\"Annas Huegel\", in 5 places.");
    b.says("Your own game has just made them.");
    assert!(!b.w.text.contains("That block is not in the file"));
    b.press("Keep this block");
    b.rest();
    assert_eq!(b.own_blocks(), ["Annas Huegel"]);
    b.says("The block \"Annas Huegel\" is in your library now.");
    assert!(
        !b.w.text.contains("This file is stored"),
        "the track is not"
    );
    assert!(
        b.names_of_tracks().is_empty(),
        "the track is not taken by that"
    );
    b.app.desk.notices.clear();
    b.turns(1);
    b.press("Keep this block");
    b.rest();
    b.says("You have this block already: \"Annas Huegel\".");
    assert_eq!(b.own_blocks().len(), 1);
    b.press("Open this track");
    b.rest();
    assert_eq!(b.open_race(), track.name(), "the same one to drive on");
    assert_eq!(b.names_there(), ["From a friend"]);
    b.drive(300);
    b.app.store_the_last();
    drop(b);
    // It is stored with all it needs.
    let b = with_game(&memory);
    assert_eq!(b.race_of(1), track);
}

/// Who has opened the track first finds the block in the builder.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_builder_offers_the_friends_block() {
    let mut a = with_game(&Memory::default());
    a.hilly_track(&hill("Annas Huegel", 1, 150), 5);
    a.share();
    a.press("What this block is called");
    let (_, file) = a.save_it();
    let mut b = with_game(&Memory::default());
    b.add_file("Hof.tmdstrack", &file);
    b.press("Open this track");
    b.rest();
    b.call("build.open", json!({ "track": "t1" }));
    b.rest();
    b.more();
    b.says("Blocks that only this track has");
    b.press("Keep this block");
    b.rest();
    assert_eq!(b.own_blocks(), ["Annas Huegel"]);
    if !b.sees("Share it") {
        b.more();
    }
    assert!(
        b.sees("Share it") && !b.sees("Keep this block"),
        "{}",
        b.w.text
    );
}

/// Whoever wants to be asked is asked: then the track stays here, and the page says for which block.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_whose_maker_wants_to_be_asked_keeps_the_track_here() {
    use tmds_core::blocks::Licence;
    let mut file = hill("Theirs", 1, 150);
    (file.author, file.licence) = (Some("Jo".into()), Some(Licence::Ask));
    let mut a = with_game(&Memory::default());
    a.hilly_track(&file, 5);
    a.share();
    a.says(
        "Your block \"Theirs\" can't be given to others: whoever made it wants to be asked first.",
    );
    assert!(!a.sees("Save the file"));
    drop(a);
    // One that has said so may go, with their name, whatever is ticked.
    file.licence = Some(Licence::CcBy);
    let mut a = with_game(&Memory::default());
    a.hilly_track(&file, 5);
    a.share();
    a.says("It goes along with its name, who made it (Jo) and its licence (CC-BY-4.0)");
    assert!(!a.sees("What this block is called"));
    let (_, file) = a.save_it();
    let mut b = with_game(&Memory::default());
    b.add_file("a.tmdstrack", &file);
    b.says("\"Theirs\" by Jo (CC-BY-4.0), in 5 places.");
}

/// Four hills are too few: it is still the game's track, and says so.
#[test]
#[ignore = "needs TMDS_ROM"]
fn four_hills_are_still_the_games_track() {
    let mut a = with_game(&Memory::default());
    a.hilly_track(&hill("Hill", 1, 150), 4);
    a.share();
    a.says("This is Stadium A1 as the game has it, but for 4 blocks.");
    assert!(!a.sees("Save the file"));
}
