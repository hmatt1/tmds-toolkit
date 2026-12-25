//! Giving a track away and taking one in the whole app (`docs/studio/track-builder.md` 4.6): the way of the file from one library to another. What it is made of is in the game, so these need
//! the ROM.

use super::super::own_block_tests::hill;
use super::*;
use crate::library::index::FILE;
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
    a.press("Back");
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
    b.says("\"Annas Hof\" is in your library now, among the tracks you have built. The drive that came with it is there, too.");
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
    a.press("Back");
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
