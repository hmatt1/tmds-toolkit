//! *Into the real game* in the whole app (`docs/studio/into-the-game.md` 6.2): a track and its hills in copies of a save and of the game, and what is asked and refused before. What was picked is
//! never changed.

use tmds_core::hzc::Hzc;
use tmds_core::pieces::{collision_file, low_model, model_file};
use tmds_core::rom::Rom;
use tmds_core::save::SaveFile;
use tmds_core::tracks::{PlaceOptions, TrackLibrary};
use tmds_core::vfs::Vfs;

use super::*;
use crate::app::save_tests::flow_tests::with_tracks;
use crate::test_drive::to_the_line;

/// Of the track. In the game it is HILL CLIMB.
const NAME: &str = "Hill climb of mine";

impl App {
    /// From the builder, by its menu.
    fn open_the_page(&mut self) {
        self.call("build.open", json!({ "track": "t1" }));
        self.rest();
        let mut all = self.w.places.iter();
        let more = all.find(|(t, _)| t.trim() == "More");
        let more = more.map(|(t, _)| t.clone());
        self.press(&more.expect("the menu"));
        self.press("Into the real game");
        self.looked_at();
    }

    /// The same from a builder that is open, without waiting.
    fn press_the_menu(&mut self) {
        let mut all = self.w.places.iter();
        let more = all.find(|(t, _)| t.trim() == "More");
        let more = more.map(|(t, _)| t.clone());
        self.press(&more.expect("the menu"));
        self.press("Into the real game");
        self.turns(2);
    }

    /// A track with a hill in some places on the page, and a save that is picked: only the hill is still to be chosen.
    fn a_track_with_hills(&mut self, dir: &Folder) -> std::path::PathBuf {
        self.call(
            "build.copy",
            json!({ "of": OF, "name": NAME, "open": true }),
        );
        self.rest();
        self.wear(&hill("Low one", 1, 80), 0, 3);
        self.open_the_page();
        let mine = dir.file("TrackMania.sav", &with_tracks(&["ONE"]));
        self.pick_save(&mine);
        mine
    }

    /// One pass of the window, in which somebody closes it or not. What was asked of the system.
    fn closing_pass(&mut self, closes: bool) -> Vec<egui::ViewportCommand> {
        self.w.closes = closes;
        let app = &mut self.app;
        self.w.frame(Vec::new(), |ui| {
            let ctx = ui.ctx().clone();
            app.asks_before_closing(&ctx);
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.w.asked.clone()
    }

    fn page_files(&self) -> &crate::app::flow::into_game::Files {
        &self.app.desk.into_game.as_ref().expect("the page").files
    }

    /// The copies are on their way, for as long as the test says.
    fn is_writing(&mut self) {
        let page = self.app.desk.into_game.as_mut().expect("the page");
        page.files.is_writing = true;
    }

    /// Until nothing is still to be found out, picked or written.
    fn looked_at(&mut self) {
        self.turn_until("the page", |a| {
            let words = ["being looked at", "being made ready"];
            !a.page_files().is_busy && !words.iter().any(|w| a.sees(w))
        });
    }

    fn pick_save(&mut self, path: &std::path::Path) {
        self.page_files().picked(path);
        self.turns(3);
        self.looked_at();
    }

    fn type_into(&mut self, old: &str, new: &str) {
        self.press(old);
        for (key, typed) in [(egui::Key::A, None), (egui::Key::Delete, Some(new))] {
            let modifiers = match key {
                egui::Key::A => egui::Modifiers::COMMAND,
                _ => egui::Modifiers::NONE,
            };
            let mut events = vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }];
            events.extend(typed.map(|t| egui::Event::Text(t.to_owned())));
            let app = &mut self.app;
            self.w.frame(events, |ui| {
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
            });
        }
        self.turns(2);
    }

    /// The names in the folder, in their order.
    fn there(folder: &Folder) -> Vec<String> {
        let all = std::fs::read_dir(&folder.0).expect("the folder");
        let name = |f: std::io::Result<std::fs::DirEntry>| f.expect("a file").file_name();
        let mut all: Vec<String> = all
            .map(|f| name(f).to_string_lossy().into_owned())
            .collect();
        all.sort();
        all
    }
}

fn save_in(folder: &Folder, name: &str) -> SaveFile {
    let bytes = std::fs::read(folder.0.join(name)).expect("a new save");
    SaveFile::parse(&bytes).expect("a save")
}

/// The tracks that a save has, by their places.
fn names_in(save: &SaveFile) -> Vec<(u8, String)> {
    let name = |s: &tmds_core::save::Slot| s.header().map(|h| h.track_name.text().to_owned());
    save.used_slots()
        .filter_map(|s| Some((s.number, name(s)?)))
        .collect()
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_built_track_goes_into_a_copy_of_the_save() {
    start_logging();
    let mut a = with_game(&Memory::default());
    a.call(
        "build.copy",
        json!({ "of": OF, "name": NAME, "open": true }),
    );
    a.rest();
    a.open_the_page();
    a.says("Here you make a copy of your save with this track in it");
    a.says("Nobody has driven it to the finish here as it is now. So the game has it in its editor first");
    a.says("Pick your save first.");
    assert!(!a.sees("Your blocks") && !a.sees("copy of the game"));

    // What is no save, and one that the game would reset, are refused in plain words.
    let dir = Folder::new("into the game");
    let good = with_tracks(&["ONE", "", "HILL CLIMB"]);
    let mut damaged = good.clone();
    damaged[9] ^= 1;
    for (name, bytes, why) in [
        (
            "notes.sav",
            &b"some notes"[..],
            "There can be no copy of it. This is not a save of TrackMania DS",
        ),
        (
            "bad.sav",
            &damaged,
            "There can be no copy of it. This save is damaged, and the game would reset it",
        ),
    ] {
        a.pick_save(&dir.file(name, bytes));
        a.says(why);
        a.says("Pick a save that can be copied.");
    }
    let mine = dir.file("TrackMania.sav", &good);
    a.pick_save(&mine);
    a.says("It has 2 tracks of your own, and room for 58 more.");
    a.says("It was written only minutes ago.");
    a.says("In the folder");

    // The name is there already. Nothing is chosen beforehand, and until then the button does nothing.
    a.says("Your save has a track of this name already: \"HILL CLIMB\", 0 blocks");
    a.says("Say above what the track is called there, and where it goes.");
    a.press("Make the copy");
    a.looked_at();
    let there = App::there(&dir);
    assert_eq!(there, ["TrackMania.sav", "bad.sav", "notes.sav"]);
    a.press("Put the new one in its place");
    a.turns(2);
    a.says("In the copy it takes the place of \"HILL CLIMB\"");
    a.press("Keep both: the new one is called HILL CLI 2");
    a.turns(2);
    a.says("It goes into the first free place of your save.");

    // A name that would mix up both saves, and one that no file can have.
    let ours = "trackmania-ds with my track";
    a.type_into(ours, "trackmania");
    a.says("Your own save has this name.");
    a.type_into("trackmania", "a/b");
    a.says("A file's name can't have any of these");
    a.type_into("a/b", "bad");
    a.says("There is a game or a save of this name already");
    a.type_into("bad", ours);

    // Somebody goes on playing meanwhile: then there is no copy, and the page is about the save as it is now.
    let played = with_tracks(&["ONE", "TWO", "HILL CLIMB"]);
    std::fs::write(&mine, &played).expect("the game writes");
    a.press("Make the copy");
    a.looked_at();
    a.says("There is no copy. Your save has changed since you picked it.");
    a.says("It has 3 tracks of your own");
    assert_eq!(App::there(&dir), there);
    a.press("Keep both: the new one is called HILL CLI 2");
    a.turns(2);
    a.press("Make the copy");
    a.looked_at();
    a.says("The copy is ready");
    a.says("Rename your old save \"TrackMania.sav\" to \"TrackMania old.sav\", and keep it.");
    a.says("Rename the new one, \"trackmania-ds with my track.sav\", to \"TrackMania.sav\"");
    a.says("tried in the emulator melonDS. Nobody has tried them on a real DS yet.");
    a.says("also the names of all players");
    assert!(
        std::fs::read(&mine).expect("the save") == played,
        "it was only read"
    );
    let new = save_in(&dir, &format!("{ours}.sav"));
    let names = [(0, "ONE"), (1, "TWO"), (2, "HILL CLIMB"), (3, "HILL CLI 2")];
    assert_eq!(names_in(&new), names.map(|(n, t)| (n, t.to_owned())));
    let track = new.track(3).expect("the track");
    assert!(!track.header.has_author_run() && track.pieces.len() > 20);
    assert!(track.header.date.is_set() && track.header.author_name.text().is_empty());
    assert_eq!(App::there(&dir).len(), 4);

    // It is in nobody's library, and in no message.
    assert!(a.app.desk.saves.is_empty() && a.app.desk.notices.is_empty());
    a.goes_back("The builder");
    a.rest();
    assert_eq!(a.view(), "Tracks");

    // Once somebody has driven it in one go, their time goes along. And the next copy gets another name.
    a.press("Test drive");
    a.turn_until("the wheel", |a| {
        a.app.host.studio().read().drive.wheel().is_some()
    });
    a.turns(2);
    assert!(to_the_line(&mut a.app.host.shell().session(), 3, 0));
    a.roll_out();
    a.press("Back to building");
    a.rest();
    a.open_the_page();
    a.says("Your best time here goes along, so you can race it at once: Solo, then Custom.");
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    let file = std::fs::File::options().write(true).open(&mine);
    file.and_then(|f| f.set_modified(old))
        .expect("another date");
    a.pick_save(&mine);
    assert!(!a.sees("only minutes ago"));
    a.type_into("HILL CLIMB", "Hill");
    a.says("The game's keyboard has only capital letters");
    a.press("Take HILL");
    a.turns(2);
    a.press("Make the copy");
    a.looked_at();
    let new = save_in(&dir, &format!("{ours} 2.sav"));
    let h = &new.track(3).expect("the track").header;
    assert_eq!(h.track_name.text(), "HILL");
    let best = a.call("build.get", json!({ "track": "t1" }))["best_s"].as_f64();
    let time = f64::from(h.times.author) / 4096.0;
    assert!(
        (best.expect("a time") - time).abs() < 0.01,
        "{best:?} {time}"
    );
    let log = logged();
    for word in [NAME, "HILL CLI", "TrackMania.sav", "into the game", ours] {
        assert!(!log.contains(word), "{word} is in the log");
    }
}

/// A full save: somebody says which track goes for the new one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_full_save_asks_which_track_goes() {
    let mut a = with_game(&Memory::default());
    a.call(
        "build.copy",
        json!({ "of": OF, "name": NAME, "open": true }),
    );
    a.rest();
    a.open_the_page();
    let dir = Folder::new("full");
    let names: Vec<String> = (0..60).map(|n| format!("N{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mine = dir.file("full.sav", &with_tracks(&names));
    a.pick_save(&mine);
    a.says("All 60 places of your save are taken.");
    a.says("Say above what the track is called there, and where it goes.");
    a.press("Choose a track");
    a.turns(2);
    let mut all = a.w.places.iter();
    let third = all
        .find(|(t, _)| t.starts_with("\"N2\""))
        .expect("the list");
    let third = third.0.clone();
    a.press(&third);
    a.turns(2);
    a.says("In the copy it takes the place of \"N2\"");
    a.press("Make the copy");
    a.looked_at();
    let new = names_in(&save_in(&dir, "trackmania-ds with my track.sav"));
    assert!(new.len() == 60 && new[2].1 == "HILL CLIMB" && new[3].1 == "N3");
}

/// What a copy of the game has for the plain straight: what is driven on, on the ground and raised, and the look, near and in the distance.
fn straight_of(game: &[u8]) -> Vec<Vec<u8>> {
    let rom = Rom::parse_unverified(game).expect("a whole game");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("its blocks");
    let env = tmds_core::pieces::Environment::Stadium;
    let piece = &library.catalog.env(env).pieces[&0x02];
    let models = [
        piece.ground_model(env),
        piece.raised_models(env).into_iter().next(),
    ];
    let mut out = Vec::new();
    for m in models.into_iter().flatten() {
        for path in [
            collision_file(&m),
            model_file(&m),
            model_file(&low_model(&m)),
        ] {
            out.push(vfs.read_path(&path).expect("a file").into_owned());
        }
    }
    // All tracks can still be loaded.
    let track = tmds_core::tracks::TrackSource::parse(OF).expect("a track");
    library
        .load(&vfs, &track, PlaceOptions::default())
        .expect("it loads");
    out
}

/// A track with hills in some places: which block all of them get is asked, and both copies belong together.
#[test]
#[ignore = "needs TMDS_ROM"]
fn hills_go_into_a_copy_of_the_game() {
    let mut a = with_game(&Memory::default());
    a.call(
        "build.copy",
        json!({ "of": OF, "name": NAME, "open": true }),
    );
    a.rest();
    let (low, high) = (hill("Low one", 1, 80), hill("High one", 2, 150));
    a.wear(&low, 0, 3);
    a.wear(&high, 3, 1);
    a.open_the_page();
    a.says("So you get two new files");
    a.says("On this track those of the kind Straight (sta/0x02) are not all alike");
    a.says("Choose the blocks first.");
    let dir = Folder::new("hills");
    a.pick_save(&dir.file("TrackMania.sav", &with_tracks(&["ONE"])));
    a.press("\"Low one\", now in 3 places");
    a.turns(2);
    a.looked_at();
    a.says("of the game's own 123 tracks have such blocks, and change in the copy.");
    a.says("In the game some of its blocks are others, and nobody has driven it like that yet.");
    a.says("The copy of the game is for yourself, made from your own. Don't give it to anybody.");
    a.press("Make both copies");
    a.looked_at();
    a.says("Both copies are ready");
    a.says("open \"trackmania-ds with my track.nds\": the emulator finds the new save by itself.");
    let ours = [
        "TrackMania.sav",
        "trackmania-ds with my track.nds",
        "trackmania-ds with my track.sav",
    ];
    assert_eq!(App::there(&dir), ours);
    let game = std::fs::read(rom_path()).expect("the game");
    let copy = std::fs::read(dir.0.join(ours[1])).expect("the copy");
    let (was, is) = (straight_of(&game), straight_of(&copy));
    assert_eq!((copy.len(), was.len()), (game.len(), 6));
    assert!(
        was.iter().zip(&is).all(|(a, b)| a != b),
        "shape and both looks, at both heights"
    );
    let shape = low.block.ground.shape.as_ref().expect("a hill").bytes();
    assert!(is[0] == shape && Hzc::parse(&is[3]).is_ok());
    assert_eq!(names_in(&save_in(&dir, ours[2])).len(), 2);
    a.goes_back("The builder");
    a.rest();

    // The game's own block everywhere takes no copy of the game.
    a.open_the_page();
    a.press("The game's own block, now in 2 places");
    a.turns(2);
    a.looked_at();
    assert!(!a.sees("Don't give it to anybody") && !a.sees("Make both copies"));
    a.says("Here you make a copy of your save with this track in it");
    a.goes_back("The builder");
    a.rest();

    // Everywhere the same hill: nothing is asked, and it is the track as it is built.
    let all = a.straights(0, usize::MAX).len();
    a.wear(&low, 0, all);
    a.open_the_page();
    a.says(&format!("\"Low one\", in {all} places."));
    a.says("Nobody has driven it to the finish here as it is now.");
    assert!(!a.sees("Which one should all of them be"));
    // Somebody changes it while the page is open.
    a.wear(&high, 0, 1);
    a.looked_at();
    a.says("Which one should all of them be there?");
}

/// Writes what `tests/browser/visits.py` brings along into `TMDS_RENDER_DIR`: a track with a hill in three places, that block, a save, and both copies as this computer makes them. The browser's
/// have to be the same.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR, writes files"]
fn write_files_for_browser_visits_into_the_game() {
    let out = std::path::PathBuf::from(std::env::var_os("TMDS_RENDER_DIR").expect("a folder"));
    let mut a = with_game(&Memory::default());
    a.call(
        "build.copy",
        json!({ "of": OF, "name": NAME, "open": true }),
    );
    a.rest();
    let low = hill("Low one", 1, 80);
    a.wear(&low, 0, 3);
    let track = a.app.host.shell().session().track_file(1);
    let write = |name: &str, bytes: &[u8]| std::fs::write(out.join(name), bytes).expect("writes");
    write("hills.tmdstrack", &track.expect("its file"));
    write("hill.tmdsblock", &low.write().expect("a file"));
    let save = with_tracks(&["ONE"]);
    write("made-up.sav", &save);
    a.open_the_page();
    let dir = Folder::new("for the browser");
    a.pick_save(&dir.file("TrackMania.sav", &save));
    a.press("\"Low one\", now in 3 places");
    a.turns(2);
    a.looked_at();
    a.press("Make both copies");
    a.looked_at();
    a.says("Both copies are ready");
    for ending in ["nds", "sav"] {
        let made = dir.0.join(format!("trackmania-ds with my track.{ending}"));
        let made = std::fs::read(made).expect("the copy");
        write(&format!("as-on-the-desktop.{ending}"), &made);
    }
}

/// From the page of a block: a copy of the game, and of the save if somebody wants to go on with that.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_goes_into_a_copy_of_the_game() {
    let mut a = with_game(&Memory::default());
    let dir = Folder::new("a block");
    let file = hill("Low one", 1, 80).write().expect("a file");
    a.open(&dir.file("hill.tmdsblock", &file));
    a.press("Into the real game");
    a.looked_at();
    a.says("It takes the place of the game's block Straight (sta/0x02).");
    a.says("Without it, the game begins anew in the copy.");
    a.says("Choose a folder first.");
    a.page_files().picked_folder(&dir.0);
    a.turns(3);
    a.press("Make the copy");
    a.looked_at();
    a.says("The game begins anew there, with a save of its own.");
    let ours = ["hill.tmdsblock", "trackmania-ds with my block.nds"];
    assert_eq!(App::there(&dir), ours);
    a.goes_back("The block");
    a.turns(3);
    assert_eq!(a.app.desk.page, Page::Single);

    a.press("Into the real game");
    a.looked_at();
    let save = with_tracks(&["ONE"]);
    a.pick_save(&dir.file("my.dsv", &save));
    a.press("Make both copies");
    a.looked_at();
    let there = App::there(&dir);
    assert_eq!(there.len(), 5, "{there:?}");
    // A raw save stays one, whatever it was called.
    let copy = std::fs::read(dir.0.join("trackmania-ds with my block 2.sav"));
    assert!(
        copy.expect("a copy") == save
            && there.contains(&"trackmania-ds with my block 2.nds".to_owned())
    );

    // One that somebody has made elsewhere, and only its shape.
    let bare = crate::app::save_tests::on_track_tests::own_block_tests::made_up("Flat", 3).write();
    a.open(&dir.file("flat.tmdsblock", &bare.expect("a file")));
    a.press("Into the real game");
    a.looked_at();
    a.says("In the game you see the game's block there and drive on yours");
}

/// Closing the window waits until both copies are whole and have their names. If that goes wrong it stays, and says so.
#[test]
#[ignore = "needs TMDS_ROM"]
fn closing_waits_for_the_copies() {
    use egui::ViewportCommand::{CancelClose, Close};
    let mut a = with_game(&Memory::default());
    let dir = Folder::new("closing");
    let mine = a.a_track_with_hills(&dir);
    a.press("\"Low one\", now in 3 places");
    a.turns(2);
    a.looked_at();
    // The track is stored first: after that the window would go at once.
    let patience = crate::test_ui::Patience::new();
    while a.closing_pass(true).contains(&CancelClose) {
        patience.check("the track is stored");
    }
    // The disk needs so long as the test says.
    a.is_writing();
    assert!(a.closing_pass(true).contains(&CancelClose));
    a.closing_pass(false);
    a.says("Storing what is not stored yet. Then the window closes by itself.");
    assert!(!a.closing_pass(false).contains(&Close));
    a.page_files().has_stored(Err("the disk is full"));
    assert!(
        !a.closing_pass(false).contains(&Close),
        "somebody has to know"
    );
    a.turns(2);
    a.says("There is no copy. The disk is full. Your own files were not changed.");
    assert!(!a.sees("Then the window closes by itself"));

    // With a real disk: when the window goes, both are there, and nothing else.
    a.press("Make both copies");
    let mut asked = a.closing_pass(true);
    let patience = crate::test_ui::Patience::new();
    while asked.contains(&CancelClose) || a.page_files().is_writing {
        patience.check("the window goes by itself");
        asked = a.closing_pass(false);
        let is_closed = asked.contains(&Close);
        assert!(!is_closed || !a.page_files().is_writing);
    }
    let ours = "trackmania-ds with my track";
    let want = [
        "TrackMania.sav".to_owned(),
        format!("{ours}.nds"),
        format!("{ours}.sav"),
    ];
    assert_eq!(App::there(&dir), want);
    assert_eq!(names_in(&save_in(&dir, &want[2])).len(), 2);
    let game = dir.0.join(&want[1]).metadata().expect("the copy").len();
    assert_eq!(game, rom_path().metadata().expect("the game").len());
    assert_eq!(names_in(&save_in(&dir, "TrackMania.sav")).len(), 1);
    drop(mine);
}

/// Whoever has left the page is told what has become of the copies, and finds the page as it was.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_nobody_has_seen_is_kept() {
    let mut a = with_game(&Memory::default());
    let dir = Folder::new("unseen");
    a.a_track_with_hills(&dir);
    a.press("\"Low one\", now in 3 places");
    a.turns(2);
    a.looked_at();
    for (result, says, then) in [
        (
            Err("the disk is full"),
            "The copies for the real game could not be made. The disk is full. Your own files were not changed.",
            "There is no copy. The disk is full.",
        ),
        (
            Ok(()),
            "The copies for the real game are ready.",
            "are ready",
        ),
    ] {
        a.is_writing();
        a.goes_back("The builder");
        a.turns(3);
        assert_eq!(a.app.desk.page, Page::Views);
        // Somebody wants the same once more: first comes what is on its way.
        a.press_the_menu();
        assert_eq!(a.app.desk.page, Page::IntoGame);
        a.goes_back("The builder");
        a.page_files().has_stored(result);
        a.turns(3);
        a.says(says);
        // Something new begins, and it is still there.
        a.app.clear_notices();
        a.turns(3);
        a.press("Show it");
        a.turns(2);
        assert_eq!(a.app.desk.page, Page::IntoGame);
        a.says(then);
        assert!(!a.sees("Show it") && a.app.desk.notices.is_empty());
    }
    // It was seen, and the next time the page begins anew.
    a.goes_back("The builder");
    a.turns(3);
    assert!(a.app.desk.into_game.is_none());
}

/// Beside the picked save are copies of before, with which somebody plays: the new one gets none of their names, wherever it goes. Nor does the old one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_copy_gets_no_name_that_is_in_use() {
    let mut a = with_game(&Memory::default());
    a.call(
        "build.copy",
        json!({ "of": OF, "name": NAME, "open": true }),
    );
    a.rest();
    a.open_the_page();
    let (dir, other) = (Folder::new("in use"), Folder::new("elsewhere"));
    a.page_files().picked_folder(&other.0);
    a.turns(3);
    a.says("You get \"trackmania-ds with my track.sav\".");
    let save = with_tracks(&["ONE"]);
    for name in [
        "trackmania-ds with my track.srm",
        "trackmania-ds with my track 2.nds",
        "Mine old.srm",
        "Mine old 2.nds",
    ] {
        dir.file(name, b"somebody plays with it");
    }
    // RetroArch's ending, which it looks for.
    a.pick_save(&dir.file("Mine.srm", &save));
    a.says("You get \"trackmania-ds with my track 3.srm\".");
    assert!(!a.sees("as saves of this kind do"));
    a.type_into(
        "trackmania-ds with my track 3",
        "trackmania-ds with my track",
    );
    a.says("Beside your own save there is a game or a save of this name already.");
    a.type_into("trackmania-ds with my track", "good");
    a.press("Make the copy");
    a.looked_at();
    a.says("Rename your old save \"Mine.srm\" to \"Mine old 3.srm\", and keep it.");
    a.says("Rename the new one, \"good.srm\", to \"Mine.srm\"");
    a.says("Close the game. If you have played since, make the copy again.");
    assert_eq!(App::there(&other), ["good.srm"]);
    a.goes_back("The builder");
    a.rest();

    // An ending that no emulator looks for, and two saves of one game.
    a.open_the_page();
    a.pick_save(&dir.file("Mine.bak", &save));
    a.says("Your save ends in .bak, but the new one ends in .sav, as saves of this kind do.");
    let two = Folder::new("two of them");
    let ago = |path: &std::path::Path, hours: u64| {
        let date = std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3600 + 60);
        let file = std::fs::File::options().write(true).open(path);
        file.and_then(|f| f.set_modified(date)).expect("a date");
    };
    let (sav, dsv) = (two.file("Two.sav", &save), two.file("Two.dsv", &save));
    ago(&sav, 72);
    ago(&dsv, 5);
    a.pick_save(&sav);
    a.says("It was last written 3 days ago.");
    a.says("There are two saves of this name here: this one and \"Two.dsv\". The other one is newer: it was last written 5 hours ago.");
    a.pick_save(&dsv);
    a.says("This one is newer: the other one was last written 3 days ago.");
}

/// In a browser the two files come one after the other: what they have in common stays as it is until both are there, or somebody begins anew.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_second_file_fits_the_first() {
    let mut a = with_game(&Memory::default());
    let dir = Folder::new("half way");
    let mine = a.a_track_with_hills(&dir);
    a.press("\"Low one\", now in 3 places");
    a.turns(2);
    a.looked_at();
    let changes = "of the game's own 123 tracks have such blocks";
    a.says(changes);
    let page = a.app.desk.into_game.as_mut().expect("the page");
    page.has_downloaded_the_game();
    a.turns(3);
    a.says("One of the two files is on its way. The other one is still missing.");
    a.press("The game's own block, now in 3 places");
    a.turns(3);
    a.says(changes);
    assert!(!a.sees("being made ready"));
    let ours = "You get \"trackmania-ds with my track.nds\"";
    a.type_into("trackmania-ds with my track", "another");
    a.says(ours);
    // Another save fits as well.
    a.pick_save(&mine);
    a.says("One of the two files is on its way.");
    a.says(ours);
    a.press("Begin anew");
    a.turns(3);
    assert!(!a.sees("on its way"));
    a.press("The game's own block, now in 3 places");
    a.turns(3);
    a.looked_at();
    assert!(!a.sees(changes));
    a.type_into("trackmania-ds with my track", "another");
    a.says("You get \"another.sav\".");
}

/// Not a check: the way through the app whose copies were played in the real game (`docs/studio/into-the-game.md` 7). A straight track with two hills, once as nobody has driven it, and once
/// with a time. TMDS_PLAY_SAVE: a save with a profile and no tracks; TMDS_PLAY_DIR: a new folder for all of it.
#[cfg(feature = "review-renders")]
#[test]
#[ignore = "needs TMDS_ROM, TMDS_PLAY_SAVE and TMDS_PLAY_DIR"]
fn write_two_hills_to_play() {
    let path = |name| std::path::PathBuf::from(std::env::var_os(name).expect(name));
    let (dir, save) = (path("TMDS_PLAY_DIR"), path("TMDS_PLAY_SAVE"));
    std::fs::create_dir_all(&dir).expect("a folder");
    let mine = dir.join("TrackMania.sav");
    std::fs::copy(save, &mine).expect("a copy");
    let mut a = with_game(&Memory::default());
    a.call(
        "build.new",
        json!({ "environment": "stadium", "name": "Two hills" }),
    );
    let own = tmds_core::build::Carried::of(&hill("Hill", 1, 150)).expect("a recipe");
    let plan = [0x04, 0x18, 0x02, 0x18, 0x18, 0x02, 0x18, 0x18, 0x07];
    for (i, id) in plan.into_iter().enumerate().skip(1) {
        let mut block = json!({ "block": format!("sta/0x{id:02x}"), "cell": [8, 0, 17 - i], "rotation": u8::from(id == 0x02) });
        if id == 0x02 {
            block["own"] = own.json().clone();
        }
        a.call("build.place", json!({ "track": "t1", "blocks": [block] }));
    }
    let got = a.call("build.get", json!({ "track": "t1" }));
    println!("{got:#}");
    a.rest();
    for is_driven in [false, true] {
        if is_driven {
            a.call("build.open", json!({ "track": "t1" }));
            a.rest();
            a.press("Test drive");
            a.turn_until("the wheel", |a| {
                a.app.host.studio().read().drive.wheel().is_some()
            });
            // Nothing for a third of the countdown, then full throttle, as the real game is driven afterwards.
            if a.sees("How to drive") {
                a.press("Start");
            }
            a.call("drive.resume", json!({}));
            a.seconds(1.0);
            a.call("drive.hold", json!({ "accelerate": true }));
            a.seconds(14.0);
            a.press("Back to building");
            a.rest();
        }
        a.open_the_page();
        a.pick_save(&mine);
        a.press("Make both copies");
        a.looked_at();
        a.says("Both copies are ready");
        println!("{}", a.w.text);
        a.goes_back("The builder");
        a.rest();
    }
    let track = a
        .app
        .host
        .shell()
        .session()
        .track_file(1)
        .expect("its file");
    std::fs::write(dir.join("two-hills.tmdstrack"), track).expect("writes");
}
