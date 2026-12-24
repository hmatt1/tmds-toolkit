//! Ghosts of tracks that somebody has built: they are found again by the track's layout, whichever save it is in and in whichever slot
//! (`docs/studio/more-tracks.md` 2). All saves here are made up.

use tmds_core::custom::PackedTrack;
use tmds_core::tracks::PlaceOptions;

use super::*;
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
        views.for_each(|v| v.open_track(track));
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
        let views = a.app.source_views.iter_mut();
        views.for_each(|v| v.open_track(known_as(track)));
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
