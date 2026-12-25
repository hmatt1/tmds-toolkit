//! Ghosts of tracks that somebody has built: they are found again by the track's layout, whichever save it is in and in whichever slot
//! (`docs/studio/more-tracks.md` 2). All saves here are made up.

use tmds_core::custom::PackedTrack;
use tmds_core::tracks::PlaceOptions;

use super::*;
use crate::library::ghost::RaceKind;
use crate::test_saves::{Image, Packed};
use crate::tracks::saved;

const NAME: &str = "MY HILL";

/// A track of the game as somebody would have saved it, with so many blocks taken away at its end.
fn like(name: &str, taken: usize) -> Packed {
    let source = TrackSource::parse(name).expect("a track");
    let track = rom().with_views(|rom, vfs| {
        let library = tmds_core::tracks::TrackLibrary::from_rom(rom, vfs).expect("its tracks");
        library.load(vfs, &source, PlaceOptions::default())
    });
    let mut p = saved(&track.expect("the ROM").expect("placed"), NAME);
    p.pieces.truncate(p.pieces.len() - taken);
    p
}

fn known_as(p: &Packed) -> TrackSource {
    let track = PackedTrack::decode(&p.pack()).expect("a track");
    track.identity().expect("an environment")
}

fn save(slots: &[(usize, &Packed)]) -> Vec<u8> {
    let mut i = Image::default();
    for (slot, p) in slots {
        i.save(*slot, &p.pack());
    }
    i.build()
}

impl App {
    fn own_track(&mut self, track: TrackSource) {
        let views = self.app.source_views.iter_mut();
        assert_eq!(
            views
                .filter_map(|v| v.open_track(track).then_some(()))
                .count(),
            1
        );
        self.rest();
        assert_eq!(self.open_race(), track.name());
    }
}

/// Driven on a track out of a save, closed, and there again the next time. In the library and in its files is no word of what the track is called.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_drive_on_an_own_track_is_there_the_next_time() {
    let dir = Folder::new("own-again");
    let memory = Memory::default();
    let mine = like("sta/easy/1", 1);
    let track = known_as(&mine);
    let mut a = with_game(&memory);
    a.open(&dir.file("mine.sav", &save(&[(3, &mine)])));
    a.rest();
    a.own_track(track);
    a.drive(300);
    a.says(&format!("Drive 1 {DRIVEN}"));
    assert_eq!(a.unsaved(), Vec::<String>::new());
    assert_eq!(a.items()[0].on.as_deref(), Some(track.name().as_str()));
    a.go_to_library();
    a.says("a track of your own in \"mine\"");
    drop(a);

    {
        let kept = memory.0.lock().expect("the memory");
        let index = serde_json::to_string(&kept.index).expect("text");
        assert!(!index.contains(NAME) && !index.contains("NOBODY"));
        let ghosts = kept.files.values().filter(|f| f.starts_with(&[4, 0, 0, 0]));
        let has_name = |f: &&Vec<u8>| f.windows(NAME.len()).any(|w| w == NAME.as_bytes());
        assert_eq!(
            (ghosts.clone().count(), ghosts.filter(has_name).count()),
            (1, 0)
        );
    }

    let mut a = with_game(&memory);
    assert!(a.names_there().is_empty(), "another track is open");
    a.press("Your tracks");
    a.turns(2);
    let app = &mut a.app;
    a.w.click(NAME, |ui| {
        eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
    });
    a.rest();
    assert_eq!(
        (a.open_race(), a.names_there()),
        (track.name(), vec!["Drive 1".to_owned()])
    );
    a.drive(200);
    assert_eq!(a.names_there(), ["Drive 1", "Drive 2"]);
    // Out of the library onto its track.
    a.track("des/easy/1");
    let id = a.items()[0].id.clone();
    a.app
        .act(&pages::Act::Show(pages::Thing::Stored(id)), &a.w.ctx);
    a.rest();
    let there = (track.name(), Some("Drive 1".to_owned()));
    assert_eq!((a.open_race(), a.watched()), there);
}

/// The slot is no name: in another save the same track is somewhere else, and another one is in its slot.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_slot_is_no_name() {
    let dir = Folder::new("own-slots");
    let mine = like("sta/easy/1", 1);
    let track = known_as(&mine);
    let mut a = with_game(&Memory::default());
    a.open(&dir.file("mine.sav", &save(&[(3, &mine)])));
    a.rest();
    a.own_track(track);
    a.drive(240);
    let file = a.app.host.studio().read().file_of(1).expect("a file");

    // Its file comes to somebody without the track. Nobody can watch it there, and it is said why.
    let mut b = with_game(&Memory::default());
    b.open(&dir.file("Anna.ghost", &file));
    b.rest();
    b.says("It was driven on a track that somebody has built. Open the save which has that track to watch it.");
    assert!(!b.sees("Watch it"));
    b.go_to_library();
    b.says("on a track that somebody has built, in none of the open saves");

    // With another one in the slot it is not there. One block turned makes another track.
    let mut turned = mine.clone();
    let last = turned.pieces.last_mut().expect("blocks");
    last[1] = (last[1] + 2) % 4;
    let renamed = Packed {
        laps: mine.laps,
        times: [50 << 12; 4],
        ..mine.clone()
    };
    let other = save(&[(3, &turned), (17, &renamed)]);
    b.open(&dir.file("other.sav", &other));
    b.rest();
    b.own_track(known_as(&turned));
    assert!(b.names_there().is_empty());
    b.go_to_library();
    b.says("a track of your own in \"other\"");
    let id = b.items()[0].id.clone();
    b.app
        .act(&pages::Act::Show(pages::Thing::Stored(id)), &b.w.ctx);
    b.rest();
    assert_eq!(
        (b.open_race(), b.watched()),
        (track.name(), Some("Anna".to_owned()))
    );
    assert_eq!(b.names_there(), ["Anna"]);
}

/// Somebody has built a track like one of the game's: the layouts are the same, and each keeps what was driven on it, also the next time. A file from elsewhere is
/// taken to be of the game's.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_copy_of_a_game_track_keeps_its_own_drives() {
    let dir = Folder::new("own-copy");
    let copy = like("sta/practice/0", 0);
    let track = known_as(&copy);
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.open(&dir.file("copy.sav", &save(&[(0, &copy)])));
    a.rest();
    a.track("sta/practice/0");
    a.drive(120);
    a.own_track(track);
    a.drive(160);
    let file = a.app.host.studio().read().file_of(2).expect("a file");
    for again in [false, true] {
        if again {
            drop(a);
            a = with_game(&memory);
        }
        a.own_track(track);
        assert_eq!(a.names_there(), ["Drive 2"], "{again}");
        a.track("sta/practice/0");
        assert_eq!(a.names_there(), ["Drive 1"], "{again}");
    }
    let mut b = with_game(&Memory::default());
    b.open(&dir.file("Anna.ghost", &file));
    b.rest();
    b.says("It was driven on Stadium A1.");
}

/// The save with the copy is gone: its drives are not those of the game's track that is laid out alike, and none of them is the best there.
#[test]
#[ignore = "needs TMDS_ROM"]
fn drives_of_a_copy_that_is_not_open_stay_away() {
    let dir = Folder::new("own-copy-gone");
    let copy = like("sta/practice/0", 0);
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.open(&dir.file("copy.sav", &save(&[(0, &copy)])));
    a.rest();
    a.track("sta/practice/0");
    a.drive(120);
    a.own_track(known_as(&copy));
    a.drive(160);
    // Through a library in a file it is the same.
    a.go_to_library();
    a.press("Export my library\u{2026}");
    a.turns(2);
    a.press("Save the file\u{2026}");
    a.rest();
    let (_, zip) = a.app.desk.saver.saved.pop().expect("a file");
    drop(a);
    {
        let mut kept = memory.0.lock().expect("the memory");
        let index = kept.index.as_mut().expect("a list");
        index
            .items
            .retain(|i| i.kind != crate::library::index::SAVE);
    }
    let mut c = with_game(&Memory::default());
    c.open(&dir.file("all.zip", &zip));
    c.rest();
    for mut a in [with_game(&memory), c] {
        let has_the_save = !a.app.desk.saves.is_empty();
        a.track("sta/practice/0");
        assert_eq!(a.names_there(), ["Drive 1"]);
        let items = a.items();
        let second = items.iter().find(|i| i.name == "Drive 2").expect("kept");
        let there = a.app.places(&second.file, second.on.as_deref());
        assert_eq!(there.len(), usize::from(has_the_save));
        assert!(there.iter().all(|t| t.layout.is_some()));
        if has_the_save {
            continue;
        }
        a.go_to_library();
        a.says("on a track that somebody has built, in none of the open saves");
        a.app.watch(&second.file);
        a.turns(3);
        a.says("Open the save which has that track to watch it.");
        assert_eq!(a.open_race(), "sta/practice/0");
    }
}

/// Somebody has built a race with the blocks of a puzzle, as it is given. The layouts are the same, and so are the fingerprints, but other rules and goals hold:
/// a drive on the one is none on the other, wherever its file comes to.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_race_with_the_blocks_of_a_puzzle_is_not_the_puzzle() {
    const PUZZLE: &str = "puz/practice/1";
    let dir = Folder::new("own-puzzle");
    let copy = like(PUZZLE, 0);
    let track = known_as(&copy);
    let saved = save(&[(0, &copy)]);
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.open(&dir.file("copy.sav", &saved));
    a.rest();
    a.track(PUZZLE);
    a.drive(240);
    a.own_track(track);
    a.drive(260);
    let files = [1, 2].map(|n| a.app.host.studio().read().file_of(n).expect("a file"));
    drop(a);
    // Kept, each is where it was driven.
    let mut a = with_game(&memory);
    a.track(PUZZLE);
    assert_eq!(a.names_there(), ["Drive 1"]);
    a.own_track(track);
    assert_eq!(a.names_there(), ["Drive 2"]);
    drop(a);

    // Somebody else has only the files, and at first no such track.
    let elsewhere = Memory::default();
    let mut b = with_game(&elsewhere);
    b.track("des/easy/1");
    b.open(&dir.file("Anna.ghost", &files[0]));
    b.rest();
    b.says("It was driven on Puzzle A2.");
    b.press("OK");
    b.open(&dir.file("Ben.ghost", &files[1]));
    b.rest();
    b.says("It was driven on a track that somebody has built.");
    b.open(&dir.file("copy.sav", &saved));
    b.rest();
    b.own_track(track);
    assert_eq!(b.names_there(), ["Ben"]);
    b.track(PUZZLE);
    assert_eq!(b.names_there(), ["Anna"]);
    drop(b);

    let change = |kind: Option<RaceKind>| {
        let mut kept = elsewhere.0.lock().expect("the memory");
        let index = kept.index.as_mut().expect("a list");
        for i in &mut index.items {
            i.on = None;
            if let Some(facts) = &mut i.ghost {
                assert!(facts.kind.is_some());
                facts.kind = kind;
            }
        }
    };
    // The list of an earlier version does not say the kind, nor where one was driven that came as a file. Their files say it.
    change(None);
    let mut b = with_game(&elsewhere);
    b.track(PUZZLE);
    assert_eq!(b.names_there(), ["Anna"]);
    b.own_track(track);
    assert_eq!(b.names_there(), ["Ben"]);
    drop(b);

    // A list that says it wrong: the game's own track comes first then.
    change(Some(RaceKind::Puzzle));
    let mut b = with_game(&elsewhere);
    b.track(PUZZLE);
    let mut there = b.names_there();
    there.sort();
    assert_eq!(there, ["Anna", "Ben"]);
    // The buttons of the one that is wrong there cannot be tried.
    b.press("Ghosts and lines (2)");
    b.turns(3);
    let ben = b.on_track().iter().find(|g| g.1 == "Ben").map(|g| g.0);
    b.call(
        "ghosts.follow",
        json!({ "ghost": format!("g{}", ben.expect("there")) }),
    );
    b.turns(3);
    b.says("Its buttons could not be tried: it was driven by other rules.");
}

/// One layout as a race and as a platform track: two tracks. Each drive stays on the one it was driven on, also the next time, and one from elsewhere goes to
/// the one that is rated like it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_race_and_a_platform_track_with_one_layout() {
    let dir = Folder::new("own-both");
    let race = like("sta/easy/1", 1);
    let platform = Packed {
        platform: true,
        ..race.clone()
    };
    let both = save(&[(2, &race), (7, &platform)]);
    let (on_race, on_platform) = (known_as(&race), known_as(&platform));
    assert_eq!(on_race.layout, on_platform.layout);
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.open(&dir.file("both.sav", &both));
    a.rest();
    a.own_track(on_race);
    a.drive(120);
    a.own_track(on_platform);
    a.drive(160);
    let files = [1, 2].map(|n| a.app.host.studio().read().file_of(n).expect("a file"));
    drop(a);
    let mut a = with_game(&memory);
    // Whichever comes first.
    for _ in 0..2 {
        a.own_track(on_platform);
        assert_eq!(a.names_there(), ["Drive 2"]);
        a.own_track(on_race);
        assert_eq!(a.names_there(), ["Drive 1"]);
    }
    let mut b = with_game(&Memory::default());
    b.open(&dir.file("both.sav", &both));
    b.rest();
    b.track("des/easy/1");
    for (n, file) in files.iter().enumerate() {
        b.open(&dir.file(&format!("Anna {n}.ghost"), file));
        b.rest();
    }
    b.own_track(on_race);
    assert_eq!(b.names_there(), ["Anna 0"]);
    b.own_track(on_platform);
    assert_eq!(b.names_there(), ["Anna 1"]);
}

/// The same with copies that are made here, of a puzzle and of a race: what is driven on one stays on it, also the next time, and is never on the game's track.
/// Once the copy is changed it is from an earlier state of that, and still not the game's.
#[test]
#[ignore = "needs TMDS_ROM"]
fn drives_on_a_copy_that_is_built_here_stay_on_it() {
    for of in ["puz/practice/1", "sta/practice/0"] {
        let track = known_as(&like(of, 0));
        let memory = Memory::default();
        let mut a = with_game(&memory);
        a.track(of);
        a.drive(120);
        a.call("build.copy", json!({ "of": of }));
        a.rest();
        a.own_track(track);
        assert!(a.names_there().is_empty(), "{of}");
        a.drive(160);
        assert_eq!(a.names_there(), ["Drive 2"], "{of}");
        let number = a.on_track()[0].0;
        let file = a.app.host.studio().read().file_of(number);
        let file = file.expect("a file");
        a.app.store_the_last();
        drop(a);

        let mut a = with_game(&memory);
        a.track(of);
        assert_eq!(a.names_there(), ["Drive 1"], "{of}");
        a.own_track(track);
        assert_eq!(a.names_there(), ["Drive 2"], "{of}");
        let all = a.call("build.list", json!({}));
        let copy = all["tracks"][0]["track"].clone();
        let list = a.call("build.get", json!({ "track": copy }));
        let last = list["list"].as_array().and_then(|l| l.last()).cloned();
        let last = last.expect("blocks");
        let last = json!({ "block": last["block"], "cell": last["cell"] });
        a.call("build.remove", json!({ "track": copy, "blocks": [last] }));
        a.rest();
        a.track(of);
        assert_eq!(a.names_there(), ["Drive 1"], "{of}");
        a.go_to_library();
        a.says("on an earlier state of your track \"Copy of ");
        drop(a);

        // As a file elsewhere: of the race, whose rules are the same, and of no puzzle.
        let dir = Folder::new("own-copy-elsewhere");
        let mut b = with_game(&Memory::default());
        b.open(&dir.file("Anna.ghost", &file));
        b.rest();
        b.says(match of.starts_with("puz/") {
            true => "It was driven on a track that somebody has built.",
            false => "It was driven on Stadium A1.",
        });
    }
}

/// A track from a save is built on in a copy that says which save it is from, and not what somebody has called it there. The save stays as it is.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_from_a_save_is_built_on() {
    let dir = Folder::new("own-build");
    let mut mine = like("sta/easy/1", 1);
    // One without a start can't be driven on, but be built on.
    let other = {
        let mut p = like("des/easy/1", 0);
        p.pieces.remove(0);
        p
    };
    mine.platform = false;
    let bytes = save(&[(3, &mine), (5, &other)]);
    let file = dir.file("mine.sav", &bytes);
    let mut a = with_game(&Memory::default());
    a.open(&file);
    a.rest();
    for (n, track) in [(1, &mine), (2, &other), (2, &other)] {
        let mut views = a.app.source_views.iter_mut();
        assert!(views.any(|v| v.open_track(known_as(track))));
        a.rest();
        a.press("Build on this track");
        a.rest();
        let session = a.app.host.shell().session();
        let s = session.state();
        assert_eq!(s.building.open(), Some(n));
        let built = s.doc.built(n).expect("a copy");
        assert_eq!(built.layout.len(), track.pieces.len());

        let file = session.track_file(n).expect("a file");
        let file = String::from_utf8(file).expect("text");
        assert!(file.contains("Copy of a track from mine") && !file.contains(NAME));
    }
    let names: Vec<String> = {
        let session = a.app.host.shell().session();
        let s = session.state();
        s.doc.all_built().map(|(_, t)| t.name.to_string()).collect()
    };
    let one = "Copy of a track from mine";
    // The second time the copy was opened again that nobody has changed.
    assert_eq!(names, [one, &format!("{one} 2")]);
    assert_eq!(std::fs::read(&file).expect("reads"), bytes);
}

/// From the middle of a track out of a save: a try, of which nothing stays. The next drive from its start is stored like any other.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_try_from_the_middle_of_an_own_track_leaves_nothing() {
    let dir = Folder::new("own-from-here");
    let mine = like("sta/easy/1", 1);
    let mut a = with_game(&Memory::default());
    a.open(&dir.file("mine.sav", &save(&[(3, &mine)])));
    a.rest();
    a.own_track(known_as(&mine));
    let [_, turn, x, y, z] = mine.pieces[2];
    let place = json!({ "cell": [x, y, z], "rotation": turn });
    a.call("drive.start", json!({ "place": place }));
    a.turn_until("the wheel", |a| {
        a.app.host.studio().read().drive.wheel().is_some()
    });
    a.call("drive.hold", json!({ "accelerate": true }));
    a.call("drive.step", json!({ "steps": 300 }));
    a.call("drive.stop", json!({}));
    a.rest();
    assert_eq!(a.names_there(), Vec::<String>::new());
    assert_eq!((a.items().len(), a.unsaved().len()), (0, 0));
    a.drive(200);
    assert_eq!(a.names_there(), ["Drive 1"]);
}
