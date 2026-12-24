//! Tracks that are built here, in the whole app: stored by themselves, there again the next time, and nobody's work lost between two windows.
//! What they are built of is in the game, so these need the ROM.

use serde_json::json;
use tmds_session::build::TrackKept;

use super::super::flow_tests::Place;
use super::*;
use crate::library::index::{OTHER, TRACK};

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
        let list = self.build("list", json!({}));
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
        json["needs"] = 2.into();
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
