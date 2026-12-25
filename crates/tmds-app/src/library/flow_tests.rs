//! The library in the whole app: first visit, next visit, forgetting, storage that fails, several windows, and what is stored of
//! personal things. There is only one game that opens, so most of these need the ROM.

use super::*;
use crate::library::folder::{self, Folder as Disk};
use crate::library::index::{Index, Item};
use crate::library::store::Trouble;

/// A library folder of its own, inside a [`Folder`].
pub(super) struct Place(Folder);

impl Place {
    pub(super) fn new(label: &str) -> Self {
        Self(Folder::new(label))
    }

    pub(super) fn path(&self) -> PathBuf {
        self.0.0.join("library")
    }

    pub(super) fn open(&self) -> Box<dyn Store> {
        Box::new(Disk::new(self.path()))
    }

    /// The contents of one of its files.
    fn file(&self, name: &str) -> Vec<u8> {
        let files = self.files().into_iter();
        let mut found = files.filter(|f| f.0 == name).map(|f| f.1);
        found.next().unwrap_or_else(|| panic!("no such file"))
    }

    /// The names and contents of all files in it. The library may still be writing something, and Windows lets nobody read what is locked: then all of them are
    /// read once more. None is left out: whatever stays locked is the end of the test.
    pub(super) fn files(&self) -> Vec<(String, Vec<u8>)> {
        let patience = crate::test_ui::Patience::new();
        loop {
            match self.files_now() {
                Ok(all) => return all,
                Err(why) => patience.check(&why),
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// Or which one cannot be read just now.
    fn files_now(&self) -> Result<Vec<(String, Vec<u8>)>, String> {
        let mut out = Vec::new();
        let mut dirs = vec![self.path()];
        while let Some(dir) = dirs.pop() {
            let why = |e: std::io::Error| format!("what is in {}: {e}", dir.display());
            let entries = match std::fs::read_dir(&dir) {
                // Nothing was ever stored.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && dir == self.path() => break,
                entries => entries.map_err(why)?,
            };
            for e in entries {
                let path = e.map_err(why)?.path();
                if path.is_dir() {
                    dirs.push(path);
                    continue;
                }
                let bytes = std::fs::read(&path);
                let bytes = bytes.map_err(|e| format!("{}: {e}", path.display()))?;
                let name = path.file_name().expect("a name").to_string_lossy();
                out.push((name.into_owned(), bytes));
            }
        }
        Ok(out)
    }
}

impl App {
    /// Clicks the last text that is exactly this: a button, not a sentence that begins like it.
    pub(super) fn press(&mut self, text: &str) {
        self.until_it_can_be(text);
        let last = self.w.places.iter().rfind(|(t, _)| t == text);
        let at = last.unwrap_or_else(|| panic!("no {text}:\n{}", self.w.text));
        let (at, app) = (at.1.center(), &mut self.app);
        self.w.click_at(at, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    pub(super) fn is_kept(&self) -> bool {
        let index = self.app.desk.library.index();
        index.is_some_and(|i| i.game().is_some())
    }

    /// Frame by frame until the game is there; gives back everything that was painted before.
    pub(super) fn until_the_game(&mut self) -> String {
        let mut painted = String::new();
        for i in 0..20_000 {
            self.frames(1);
            if self.app.desk.game.is_some() {
                self.goes_on();
                self.frames(3);
                return painted;
            }
            painted.push_str(&self.w.text);
            assert!(i < 19_999, "the game never comes");
            std::thread::sleep(std::time::Duration::from_micros(500));
        }
        painted
    }

    /// What the saves are called, by commands and by people, and whether they are kept.
    pub(super) fn saves(&self) -> Vec<String> {
        let saves = self.app.desk.saves.iter();
        let kept = |s: &crate::viewers::OpenSave| if s.kept.is_some() { "kept" } else { "open" };
        saves
            .map(|s| format!("{} {} {}", s.call, s.name, kept(s)))
            .collect()
    }

    /// The names of the tracks in a save.
    pub(super) fn tracks(&self, call: &str) -> Vec<String> {
        let save = self.app.desk.saves.iter().find(|s| s.call == call);
        let save = save.unwrap_or_else(|| panic!("no {call}: {:?}", self.saves()));
        let used = save.save.used_slots();
        used.map(|s| s.header().map_or("?", |h| h.track_name.shown()).to_owned())
            .collect()
    }

    /// Another window has been looked at in the meantime.
    pub(super) fn comes_back(&mut self) {
        for focused in [false, true] {
            self.w.unfocused = !focused;
            self.frames(1);
        }
        self.load();
    }
}

/// A save with these tracks, in the slots from 0 on. An empty name leaves the slot free.
pub(super) fn with_tracks(tracks: &[&str]) -> Vec<u8> {
    let mut i = Image::default();
    for (slot, text) in tracks.iter().enumerate().filter(|(_, t)| !t.is_empty()) {
        let p = Packed {
            track_name: name(text),
            pieces: Vec::new(),
            ..Packed::race()
        };
        i.save(slot, &p.pack());
    }
    i.build()
}

/// How often the person at the window has to do something.
#[test]
#[ignore = "needs TMDS_ROM"]
fn two_actions_the_first_time_and_none_after_that() {
    for size in [[1280, 800], [390, 700], [320, 568]] {
        let place = Place::new("visits");
        let mut a = App::with(size, place.open());
        a.load();
        assert!(
            a.sees("Add your game…") && !a.sees("Library"),
            "{}",
            a.w.text
        );
        // One: the button. Two: the file, in the system's dialog.
        a.click("Add your game…");
        assert!(a.app.loader.is_busy(), "the dialog is open");
        a.pick(&rom_path());
        assert_eq!(a.view(), "Tracks");
        a.says("Your game is ready. It is stored on this computer and opens by itself next time.");
        assert!(a.is_kept() && a.w.text.contains("Overview"), "{}", a.w.text);
        drop(a);

        // The next visit. Nothing but the empty window comes before the game: no start page, no question, no message.
        for _ in 0..2 {
            let mut a = App::with(size, place.open());
            let before = a.until_the_game();
            for never in ["Add your game", "toolkit", "Keep", "Library", "No file"] {
                assert!(!before.contains(never), "{never} flashes up:\n{before}");
            }
            assert_eq!(a.view(), "Tracks");
            assert!(a.app.desk.notices.is_empty() && a.w.text.contains("Overview"));
            // On a phone there is room only for what is wanted there.
            if size[0] > 560 {
                assert!(a.sees("Explore the game") && a.sees("Settings"));
            }
            // From an open track there is a way back, and that leads on to the library.
            assert!(a.w.text.contains("Home"));
            a.visit("Library");
            assert!(a.app.desk.page == Page::Library);
        }
    }
}

/// A slow disk: the window says after a while what it is waiting for, and never looks as if there were no game.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_slow_start_does_not_flash_either() {
    let memory = Memory::default();
    let mut a = App::with([1280, 800], Box::new(memory.clone()));
    a.open(&rom_path());
    assert!(a.is_kept());
    drop(a);
    memory.0.lock().expect("the memory").takes = std::time::Duration::from_millis(600);
    let mut a = App::with([1280, 800], Box::new(memory.clone()));
    let before = a.until_the_game();
    assert!(before.contains("Opening your game…") && !before.contains("Add your game"));
    drop(a);
    // So slow that something must be wrong: first the list, then the game.
    memory.0.lock().expect("the memory").takes = std::time::Duration::from_millis(4500);
    let mut a = App::with([390, 700], Box::new(memory));
    let before = a.until_the_game();
    for said in [
        "Looking for the files you have stored…",
        "Still looking for the files you have stored.",
        "Your game is still being opened.",
    ] {
        assert!(before.contains(said), "{said}");
    }
    assert!(!before.contains("Add your game") && !before.contains("toolkit"));
    assert_eq!(a.view(), "Tracks");
}

/// A browser has cleared its database, but not all of the address: that is said, on the page and in the log, until something is kept again.
#[test]
fn what_is_gone_is_said() {
    let memory = Memory::default();
    memory.0.lock().expect("the memory").lost = true;
    let dir = Folder::new("gone-files");
    let mut a = App::with([390, 900], Box::new(memory));
    a.load();
    assert!(a.app.desk.lost && a.sees("Add your game…"));
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE"])));
    a.comes_back();
    assert!(!a.app.desk.lost);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_game_that_is_not_to_be_kept_is_not() {
    let place = Place::new("not-kept");
    let mut a = App::with([1280, 900], place.open());
    a.load();
    a.click("Keep my game, saves, drives and settings");
    a.click("Add your game…");
    a.pick(&rom_path());
    assert_eq!(a.view(), "Tracks");
    a.says("Your game is ready. It is open until you close this window.");
    assert!(
        !a.is_kept() && place.files().len() == 3,
        "more was stored than the choice"
    );
    a.press("OK");
    a.visit("Library");
    a.frames(1);
    assert!(
        a.sees("32 MB · not stored") && !a.sees("Forget"),
        "{}",
        a.w.text
    );
    // One can think better of it.
    a.press("Keep it");
    a.load();
    assert!(a.is_kept() && a.sees("32 MB · stored") && a.sees("Forget"));
    // And of that, too: then it is gone from the disk, and from the window.
    a.press("Forget");
    a.load();
    a.says("Forgotten. Your own file is still where it was.");
    assert!(!a.is_kept() && a.app.desk.game.is_none());
    let mut b = App::with([1280, 900], place.open());
    b.load();
    assert!(b.sees("Add your game…"));
    // Undo brings both back.
    a.press("Undo");
    a.load();
    assert!(a.is_kept() && a.view() == "Tracks");
    let mut b = App::with([1280, 900], place.open());
    b.until_the_game();
    assert!(rom_path().exists());
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn everything_is_forgotten_at_once() {
    let place = Place::new("everything");
    let dir = Folder::new("everything-files");
    let mut a = App::with([390, 900], place.open());
    a.open(&rom_path());
    a.open(&dir.file("my.sav", &one_track("FIRST")));
    a.open(&dir.file("car.nsbmd", &synth::Spec::new(1).build()));
    // Something that is not ours.
    std::fs::write(place.path().join("diary.txt"), b"mine").expect("writes");
    a.app.desk.notices.clear();
    a.visit("Library");
    a.frames(1);
    a.click("Forget everything…");
    a.frames(1);
    a.says("Forget the game and 1 save, and close everything?");
    assert!(a.is_kept(), "not before the answer");
    a.click("Yes, forget everything");
    a.load();
    a.says("Everything is forgotten. Your own files are still where they were.");
    assert!(a.sees("Add your game…") && !a.sees("Library"));
    let desk = &a.app.desk;
    assert!(desk.game.is_none() && desk.saves.is_empty() && desk.single.is_none());
    let left: Vec<String> = place.files().into_iter().map(|f| f.0).collect();
    assert_eq!(left.len(), 3, "{left:?}");
    for still in ["diary.txt", "library.lock", "tmds-toolkit.txt"] {
        assert!(left.contains(&still.into()), "{left:?}");
    }
}

/// Opening a model never closes the game or a save, and the way back leads to where one was.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_single_file_opens_on_top() {
    let dir = Folder::new("on-top");
    let mut a = App::new([1280, 900]);
    a.open(&rom_path());
    a.open(&dir.file("my.sav", &one_track("FIRST")));
    a.app.desk.notices.clear();
    let game = Rc::as_ptr(a.app.desk.game.as_ref().expect("the game"));
    for view in ["Cars", "Game files", "Tracks"] {
        a.shows(view);
        a.frames(2);
        a.open(&dir.file("car.nsbmd", &synth::Spec::new(1).build()));
        assert!(a.sees("Reset view") && a.sees("car.nsbmd"));
        // A track has a name.
        a.goes_back(if view == "Tracks" { "FIRST" } else { view });
        a.frames(2);
        assert_eq!(a.view(), view);
    }
    a.says("FIRST");
    let now = Rc::as_ptr(a.app.desk.game.as_ref().expect("the game"));
    assert!(std::ptr::eq(game, now) && a.app.desk.saves.len() == 1);
    // A view's own button leads away from it as well.
    a.open(&dir.file("car.nsbmd", &synth::Spec::new(1).build()));
    a.visit("Blocks");
    a.frames(2);
    assert_eq!(a.view(), "Blocks");
}

/// The command line opens files for this run: nothing of that is kept. Without a game among them, the kept one opens.
#[test]
#[ignore = "needs TMDS_ROM"]
fn files_of_the_command_line_are_not_kept() {
    let place = Place::new("given");
    let dir = Folder::new("given-files");
    let start = |files: &[PathBuf], options: &[&str]| {
        let args = files.iter().map(|f| f.clone().into_os_string());
        let args = args.chain(options.iter().map(Into::into));
        let (first, startup) = Startup::from_args(args).expect("arguments");
        let mut a = App::with([1280, 900], place.open());
        a.app = a.app.with_initial_file(&a.w.ctx, first, startup);
        let mut before = String::new();
        while a.app.startup.is_some() {
            a.frames(1);
            before.push_str(&a.w.text);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(
            !before.contains("Add your game"),
            "the start page flashes up"
        );
        a.load();
        a
    };
    let a = start(&[rom_path()], &["--view", "Cars"]);
    assert_eq!(a.view(), "Cars");
    assert!(!place.path().exists() && a.app.desk.notices.is_empty());
    drop(a);

    let mut a = App::with([1280, 900], place.open());
    a.open(&rom_path());
    drop(a);
    let save = dir.file("my.sav", &one_track("FIRST"));
    let a = start(&[save], &["--view", "Tracks", "--select", "save/5"]);
    assert_eq!((a.view(), a.app.error.as_deref()), ("Tracks", None));
    a.says("FIRST");
    // A model that was given stays on top of the game that is kept.
    let model = dir.file("car.nsbmd", &synth::Spec::new(1).build());
    let a = start(&[model], &["--tab", "1"]);
    assert!(a.app.desk.page == Page::Single && a.app.desk.game.is_some());
    assert!(a.sees("Go to offset:"), "{}", a.w.text);
}

// --- storage that fails -------------------------------------------------------------------------------------

#[test]
fn refused_storage_is_said_where_it_matters() {
    let memory = Memory::default();
    memory.0.lock().expect("the memory").always = Some(Trouble::Refused);
    let mut a = App::with([390, 700], Box::new(memory));
    a.load();
    assert!(a.app.desk.notices.is_empty(), "nobody has asked");
    a.says("The toolkit can't keep files on this computer");
    assert!(a.sees("Add your game…") && !a.w.text.contains("for next time"));
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn without_storage_everything_works_until_the_window_is_closed() {
    let dir = Folder::new("refused-files");
    let memory = Memory::default();
    memory.0.lock().expect("the memory").always = Some(Trouble::Refused);
    for size in [[1280, 900], [390, 700]] {
        let mut a = App::with(size, Box::new(memory.clone()));
        a.open(&rom_path());
        assert_eq!(a.view(), "Tracks");
        a.says("Your game is ready. It is open until you close this window.");
        assert!(!a.w.text.contains("Keep it"));
        a.open(&dir.file("my.sav", &one_track("FIRST")));
        a.open(&dir.file("car.nsbmd", &synth::Spec::new(1).build()));
        a.app.desk.notices.clear();
        a.visit("Library");
        a.frames(1);
        a.says("The toolkit can't keep files on this computer");
        assert!(!a.w.text.contains("Forget") && !a.w.text.contains("Keep it"));
        // The first of them is the game's.
        a.click("Close");
        a.frames(1);
        assert!(a.app.desk.game.is_none() && a.app.desk.saves.len() == 1);
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_full_disk_costs_nothing_but_the_next_visit() {
    let memory = Memory::default();
    let set = |t| memory.0.lock().expect("the memory").on_keep = t;
    set(Some(Trouble::Full));
    let mut a = App::with([390, 800], Box::new(memory.clone()));
    a.open(&rom_path());
    assert_eq!(a.view(), "Tracks");
    a.says("There is no room to keep this file on this device. You can use it until you close this window.");
    a.press("Open the library");
    a.frames(1);
    assert!(a.sees("32 MB · not stored") && a.sees("Close"));
    // There is room again.
    set(None);
    a.press("Keep it");
    a.load();
    a.says("It is stored on this computer");
    assert!(a.is_kept());
    // Somebody else is busy: it can be tried again.
    a.press("Forget");
    a.load();
    set(Some(Trouble::Busy));
    a.press("Undo");
    a.load();
    a.says("it could not be stored just now");
    set(None);
    a.press("Keep it");
    a.load();
    assert!(a.is_kept());
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_damaged_game_is_explained_and_repaired() {
    let place = Place::new("damaged");
    let mut a = App::with([390, 700], place.open());
    a.open(&rom_path());
    drop(a);
    let file = place
        .path()
        .join("files")
        .join(tmds_core::rom::SUPPORTED_SHA1_HEX);
    let damage = || {
        let mut bytes = std::fs::read(&file).expect("the stored game");
        bytes[20_000_000] ^= 1;
        std::fs::write(&file, bytes).expect("writes");
    };
    damage();
    let mut a = App::with([390, 700], place.open());
    a.load();
    a.says("Your game was damaged while it was stored. Forget it, or add it again.");
    assert!(a.sees("Add your game…") && a.app.desk.game.is_none());
    a.visit("Library");
    a.frames(1);
    a.says("This file was damaged while it was stored.");
    // Added again, it is whole, also with the box unticked: it is kept already.
    a.app.desk.library.choose(false);
    a.open(&rom_path());
    assert_eq!(a.view(), "Tracks");
    a.tells("It is stored on this computer");
    drop(a);
    let mut a = App::with([390, 700], place.open());
    a.until_the_game();
    drop(a);

    damage();
    let mut a = App::with([390, 700], place.open());
    a.load();
    a.press("Forget");
    a.load();
    a.says("Forgotten.");
    assert!(!a.is_kept() && !file.exists());
    assert!(!a.sees("Undo"), "there is nothing to bring back");
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_newer_library_is_left_alone_by_the_app() {
    let place = Place::new("newer");
    std::fs::create_dir_all(place.path()).expect("a folder");
    let newer = br#"{"format":"tmds-library","version":2}"#;
    std::fs::write(place.path().join("library.json"), newer).expect("writes");
    let mut a = App::with([1280, 900], place.open());
    a.load();
    a.says("Your library was last used by a newer version of the toolkit.");
    a.open(&rom_path());
    assert_eq!(a.view(), "Tracks");
    a.says("It is open until you close this window.");
    a.comes_back();
    let mut files = place.files();
    files.retain(|f| f.0 != "library.lock");
    assert_eq!(files, [("library.json".to_owned(), newer.to_vec())]);
}

// --- saves --------------------------------------------------------------------------------------------------

const KEPT: &str = "Your save is open, and stored on this device. It holds player names; anyone who uses this computer account can see it.";

/// Without a question, and it says so at once; the next time it is there, with its name.
#[test]
fn a_save_is_kept_and_comes_back() {
    let place = Place::new("save-kept");
    let dir = Folder::new("save-kept-files");
    let save = dir.file("Summer.sav", &with_tracks(&["ONE", "TWO"]));
    for size in [[1280, 900], [390, 700], [320, 568]] {
        let mut a = App::with(size, place.open());
        a.open(&save);
        a.says(KEPT);
        for button in ["Don't keep it", "OK"] {
            assert!(a.sees(button), "{size:?}: {button}\n{}", a.w.text);
        }
        assert_eq!(a.saves(), ["s1 Summer kept"]);
        drop(a);
        let mut a = App::with(size, place.open());
        a.load();
        assert_eq!(a.saves(), ["s1 Summer kept"]);
        assert_eq!(a.tracks("s1"), ["ONE", "TWO"]);
        assert!(a.app.desk.notices.is_empty(), "{}", a.w.text);
        a.says("Now add your game");
        // The same file again is not another save.
        a.open(&save);
        a.says("You already have this file.");
        assert_eq!(a.saves(), ["s1 Summer kept"]);
        a.app.desk.library.clear();
        a.load();
    }
}

#[test]
fn a_save_can_be_open_without_being_kept() {
    let place = Place::new("not-kept-save");
    let dir = Folder::new("not-kept-save-files");
    let mut a = App::with([390, 900], place.open());
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE"])));
    a.press("Don't keep it");
    a.load();
    a.says("Your save is no longer stored. It is open until you close this window.");
    assert_eq!(a.saves(), ["s1x Summer open"]);
    assert_eq!(
        place.files().len(),
        3,
        "the mark, the lock and an empty list"
    );
    // One can think better of it, and of that.
    a.press("Keep it");
    a.load();
    a.says(KEPT);
    assert_eq!(a.saves(), ["s2 Summer kept"]);
    a.visit("Library");
    a.frames(1);
    a.press("Move to the bin");
    a.load();
    a.says("\"Summer\" is in the recycle bin. It still holds player names there.");
    assert!(a.saves().is_empty());
    // It comes back whole, and is the same one.
    a.press("Undo");
    a.load();
    a.says("\"Summer\" is back.");
    assert_eq!(a.saves(), ["s2 Summer kept"]);
    assert_eq!(a.tracks("s2"), ["ONE"]);
}

/// The box on the start page counts for saves, too.
#[test]
fn without_the_box_no_save_is_kept() {
    let place = Place::new("no-box");
    let dir = Folder::new("no-box-files");
    let mut a = App::with([1280, 900], place.open());
    a.load();
    a.click("Keep my game, saves, drives and settings");
    a.click("Add your game…");
    a.pick(&dir.file("Summer.sav", &with_tracks(&["ONE"])));
    a.says("Your save is open until you close this window.");
    assert_eq!(place.files().len(), 3, "more was stored than the choice");
    a.press("Keep it");
    a.load();
    assert_eq!(a.saves(), ["s1 Summer kept"]);
}

/// Several at once: one message for all, and one click to undo it.
#[test]
fn saves_that_come_together_get_one_message() {
    let place = Place::new("together");
    let dir = Folder::new("together-files");
    let files = ["a", "b", "c"].map(|n| dir.file(&format!("{n}.sav"), &with_tracks(&[n])));
    let mut a = App::with([390, 700], place.open());
    a.drop_files(&files);
    a.says("Your 3 saves are open, and stored on this device. They hold player names; anyone");
    assert_eq!(a.app.desk.notices.len(), 1);
    a.press("Don't keep them");
    a.load();
    a.says("Your 3 saves are no longer stored.");
    assert_eq!(a.app.desk.notices.len(), 1);
    assert_eq!(a.saves(), ["s1x a open", "s2x b open", "s3x c open"]);
    a.press("Keep them");
    a.load();
    assert_eq!(a.saves(), ["s4 a kept", "s5 b kept", "s6 c kept"]);
}

/// The table of library.md 4.3 through the real window.
#[test]
fn a_newer_version_takes_its_place() {
    let place = Place::new("newer-save");
    let dir = Folder::new("newer-save-files");
    let mut a = App::with([390, 900], place.open());
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE", "TWO"])));
    // The same name and a track in common: it is one.
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE", "", "NEW", "NEWER"])));
    a.says("Your save was updated: 2 new tracks, 1 is gone.");
    assert_eq!(a.saves(), ["s1 Summer kept"]);
    assert_eq!(a.tracks("s1"), ["ONE", "NEW", "NEWER"]);
    // The old one is in the recycle bin.
    a.says("The version before it is in the recycle bin, with its player names.");
    let stored = |place: &Place| {
        let files = place.files().into_iter().filter(|f| f.0.len() == 40);
        let mut files: Vec<_> = files.map(|f| f.1).collect();
        files.sort();
        files
    };
    let mut both = vec![
        with_tracks(&["ONE", "", "NEW", "NEWER"]),
        with_tracks(&["ONE", "TWO"]),
    ];
    both.sort();
    assert!(stored(&place) == both);
    a.press("Undo");
    a.load();
    a.says("Your save is as it was before. The newer version is in the recycle bin.");
    assert_eq!(a.tracks("s1"), ["ONE", "TWO"]);
    assert!(stored(&place) == both);

    // The same name, nothing in common: perhaps somebody else's. Nothing happens before the answer, and it does not get lost.
    let other = dir.file("Summer.sav", &with_tracks(&["OTHER"]));
    a.open(&other);
    a.says("Is this a newer version of a save you have?");
    assert_eq!(a.saves(), ["s1 Summer kept"]);
    a.drop_files(&[dir.file("notes.txt", b"some notes")]);
    // On a phone one message at a time, and a question before all others.
    a.says("Is this a newer version of a save you have?");
    a.press("No, it's another one");
    a.load();
    while !a.w.text.contains("can't open this file") {
        a.press("OK");
        a.load();
    }
    assert_eq!(a.saves(), ["s1 Summer kept", "s4 My save kept"]);
    // Another name, a track in common: perhaps a copy.
    a.open(&dir.file("copy.sav", &with_tracks(&["OTHER", "LAST"])));
    assert!(!a.w.text.contains("update \"Summer\""));
    a.press("Yes, update \"My save\"");
    a.load();
    a.tells("Your save was updated: 1 new track.");
    assert_eq!(a.tracks("s4"), ["OTHER", "LAST"]);
    // Nothing in common at all: another save.
    a.open(&dir.file("new.sav", &with_tracks(&["", "", "", "", "FRESH"])));
    assert_eq!(a.saves().len(), 3);
}

/// A question goes when it has answered itself: the save has come in another way, or the one it is about is gone.
#[test]
fn a_question_that_is_settled_goes() {
    const ASKS: &str = "Is this a newer version of a save you have?";
    let place = Place::new("settled");
    let dir = Folder::new("settled-files");
    let mut a = App::with([1280, 900], place.open());
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE"])));
    let newer = with_tracks(&["ONE", "TWO"]);
    a.open(&dir.file("copy.sav", &newer));
    a.says(ASKS);
    // The same bytes under the first name need no question.
    a.drop_files(&[dir.file("Summer.sav", &newer)]);
    a.says("Your save was updated: 1 new track.");
    assert!(!a.w.text.contains(ASKS), "{}", a.w.text);
    assert_eq!(a.saves(), ["s1 Summer kept"]);
    // The save it is about goes into the recycle bin: then it is a new one.
    a.open(&dir.file("Summer.sav", &with_tracks(&["OTHER"])));
    a.says(ASKS);
    a.bin_save(1);
    assert!(!a.w.text.contains(ASKS), "{}", a.w.text);
    assert_eq!(a.saves(), ["s3 Summer kept"]);
    assert_eq!(a.tracks("s3"), ["OTHER"]);
}

/// The same file name and one track in common prove little: it can be another person's save, or an old copy of one's own. Nothing is
/// replaced without a question then, and the question has the numbers.
#[test]
fn a_save_that_differs_in_most_is_asked_about() {
    let place = Place::new("mostly");
    let dir = Folder::new("mostly-files");
    let mine = ["SHARED", "A", "B", "C", "D", "E", "F"];
    let file = |tracks: &[&str]| dir.file("game.sav", &with_tracks(tracks));
    for size in [[1280, 900], [390, 844]] {
        let mut a = App::with(size, place.open());
        a.open(&file(&mine));
        for (theirs, said) in [
            (
                &["SHARED", "U", "V", "W", "X", "Y", "Z"][..],
                "1 track is the same, 6 are different.",
            ),
            (&["SHARED"], "1 track is the same, 6 are missing."),
            (
                &["SHARED", "A", "B", "", "", "", "", "NEW"],
                "3 tracks are the same, 4 are missing, 1 is new.",
            ),
            (
                &["OTHER"],
                "No track is the same, 1 is different, 6 are missing.",
            ),
        ] {
            a.app.desk.notices.clear();
            a.open(&file(theirs));
            a.says(&format!(
                "Is this a newer version of a save you have? {said}"
            ));
            assert_eq!(a.tracks("s1"), mine, "{said}");
            let last = a.sees("No, it's another one");
            assert!(last && a.sees("Yes, update \"game\""), "{}", a.w.text);
        }
        // Half of it is still there: it is a newer version.
        a.app.desk.notices.clear();
        a.open(&file(&["SHARED", "A", "B", "C", "X", "Y", ""]));
        a.says("Your save was updated: 2 are different, 1 is gone.");
        // With several to choose from, each has its own numbers.
        a.open(&dir.file(
            "b.sav",
            &with_tracks(&["", "", "", "", "", "", "", "SEVEN"]),
        ));
        a.open(&dir.file(
            "c.sav",
            &with_tracks(&["SHARED", "", "", "", "", "", "", "SEVEN"]),
        ));
        a.says("Is this a newer version of a save you have?");
        for button in [
            "Yes, update \"game\" (1 same, 5 different)",
            "Yes, update \"b\" (1 same, 0 different)",
        ] {
            assert!(a.sees(button), "{button}\n{}", a.w.text);
        }
        a.app.desk.library.clear();
        a.load();
    }
}

/// What was not to be kept is not kept because it is added again: not in this visit, open or closed. A newer version is another file.
#[test]
fn a_refusal_counts_for_the_whole_visit() {
    let place = Place::new("refusal");
    let dir = Folder::new("refusal-files");
    let save = dir.file("Summer.sav", &with_tracks(&["ONE"]));
    let mut a = App::with([1280, 900], place.open());
    a.open(&save);
    a.press("Don't keep it");
    a.load();
    for close in [false, true] {
        if close {
            let id = a.app.desk.saves[0].id;
            a.app.close_save(id);
        }
        a.app.desk.notices.clear();
        a.open(&save);
        a.says("Your save is open until you close this window.");
        assert!(a.sees("Keep it") && a.saves()[0].ends_with("x Summer open"));
        assert_eq!(place.files().len(), 3);
    }
    // Wanted after all, it stays kept, also when it is added once more.
    a.press("Keep it");
    a.load();
    a.open(&save);
    a.says("You already have this file.");
    assert!(a.saves()[0].ends_with("kept"));
    drop(a);
    // The next visit asks nobody: moved to the bin then, and added again, it is kept.
    let mut a = App::with([1280, 900], place.open());
    a.load();
    let id = a.app.desk.saves[0].id;
    a.bin_save(id);
    a.open(&save);
    a.says(KEPT);
}

/// The choice is there on the next visit, on both pages, in every window, and after everything has been forgotten.
#[test]
fn the_box_is_remembered() {
    const BOX: &str = "Keep my game, saves, drives and settings";
    let place = Place::new("box");
    let dir = Folder::new("box-files");
    let mut a = App::with([390, 844], place.open());
    a.load();
    a.says("Untick this on a shared computer.");
    a.click(BOX);
    a.load();
    assert_eq!(place.file("settings.json"), NOT_TO_BE_KEPT.as_bytes());
    let mut a = App::with([390, 844], place.open());
    let mut b = App::with([1280, 900], place.open());
    a.load();
    b.load();
    a.open(&dir.file("a.sav", &with_tracks(&["ONE"])));
    a.says("Your save is open until you close this window.");
    // On the Library page, too. What is open is not kept by that.
    a.visit("Library");
    a.frames(1);
    a.says("Files that are stored already stay until you delete them, and so does what is in the recycle bin.");
    a.click(BOX);
    a.load();
    assert_eq!(a.saves(), ["s1x a open"]);
    b.comes_back();
    b.open(&dir.file("b.sav", &with_tracks(&["TWO"])));
    b.says(KEPT);
    a.comes_back();
    a.click(BOX);
    a.load();
    assert!(a.saves().contains(&"s1 b kept".into()), "{:?}", a.saves());
    a.app.desk.library.clear();
    a.load();
    let mut left: Vec<String> = place.files().into_iter().map(|f| f.0).collect();
    left.sort();
    assert_eq!(left, ["library.lock", "settings.json", "tmds-toolkit.txt"]);
    let mut a = App::with([390, 844], place.open());
    a.load();
    a.open(&dir.file("a.sav", &with_tracks(&["ONE"])));
    a.says("Your save is open until you close this window.");
}

/// Nobody knows yet whether something is to be kept: then it waits. If that cannot be found out, it is not kept.
#[test]
fn nothing_is_kept_before_the_choice_is_known() {
    let dir = Folder::new("unknown-files");
    let save = dir.file("a.sav", &with_tracks(&["ONE"]));
    let memory = Memory::default();
    let off =
        crate::library::index::settings_with(None, &crate::library::index::Setting::Keep(false));
    {
        let mut m = memory.0.lock().expect("the memory");
        m.settings = Some(off);
        m.takes = std::time::Duration::from_millis(2300);
    }
    // Longer than a save waits for the library.
    let mut a = App::with([1280, 900], Box::new(memory.clone()));
    a.open(&save);
    a.says("Your save is open until you close this window.");
    {
        let mut m = memory.0.lock().expect("the memory");
        assert!(m.files.is_empty());
        m.settings = None;
        m.takes = std::time::Duration::ZERO;
        m.on_load = Some(Trouble::Busy);
    }
    let mut a = App::with([1280, 900], Box::new(memory.clone()));
    a.open(&save);
    a.says("Your save is open until you close this window.");
    assert!(a.sees("Keep it") && memory.0.lock().expect("the memory").files.is_empty());
}

/// The box is unticked, but the old version of the save is kept: the newer one takes its place there, and that is said.
#[test]
fn an_update_against_the_box_is_said() {
    let place = Place::new("against");
    let dir = Folder::new("against-files");
    let mut a = App::with([390, 844], place.open());
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE"])));
    a.app.desk.library.choose(false);
    a.load();
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE", "TWO"])));
    a.says("Your save was updated: 1 new track. The version before it is in the recycle bin");
    a.says("The new one is stored on this device, as the old one was.");
    for button in ["Undo", "Don't keep it", "OK"] {
        assert!(a.sees(button), "{button}\n{}", a.w.text);
    }
    // It has been here for longer than this message, so it is not deleted.
    a.press("Don't keep it");
    a.load();
    assert_eq!(a.saves(), ["s1x Summer open"]);
    assert_eq!(a.tracks("s1x"), ["ONE", "TWO"]);
    a.says("Your save is in the recycle bin, and open until you close this window.");
    a.press("Keep it");
    a.load();
    assert_eq!(a.saves(), ["s1 Summer kept"]);
}

/// One that is only open stays so when a newer version comes.
#[test]
fn an_update_changes_nothing_about_keeping() {
    let place = Place::new("update-open");
    let dir = Folder::new("update-open-files");
    let mut a = App::with([1280, 900], place.open());
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE"])));
    a.press("Don't keep it");
    a.load();
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE", "TWO"])));
    a.says("Your save was updated: 1 new track.");
    assert_eq!(a.saves(), ["s1x Summer open"]);
    assert_eq!(place.files().len(), 3);
    a.press("Undo");
    a.load();
    assert_eq!(a.tracks("s1x"), ["ONE"]);
}

#[test]
fn a_save_gets_another_name() {
    let place = Place::new("rename");
    let dir = Folder::new("rename-files");
    let mut a = App::with([390, 900], place.open());
    let files = ["a", "b"].map(|n| dir.file(&format!("{n}.sav"), &with_tracks(&[n])));
    a.drop_files(&files);
    let rename = |a: &mut App, name: &str| {
        a.app.desk.notices.clear();
        a.visit("Library");
        a.frames(2);
        // The last one is that of "b".
        a.press("Rename");
        a.frames(1);
        let typed = a.app.desk.renaming.as_mut().expect("it is typed");
        typed.1 = name.into();
        a.press("Save name");
        a.load();
    };
    rename(&mut a, "  Anna\u{7} ");
    assert_eq!(a.saves(), ["s1 a kept", "s2 Anna kept"]);
    // Taken, and nothing at all.
    rename(&mut a, "A");
    assert_eq!(a.saves(), ["s1 a kept", "s2 A 2 kept"]);
    rename(&mut a, "  ");
    assert_eq!(a.saves(), ["s1 a kept", "s2 A 2 kept"]);
    let mut b = App::with([390, 900], place.open());
    b.load();
    assert_eq!(b.saves(), ["s1 a kept", "s2 A 2 kept"]);
    // One that is only open, too.
    a.app.desk.library.change(
        crate::library::index::Edit::forget(
            a.app
                .desk
                .library
                .index()
                .and_then(|i| i.item("s2"))
                .expect("kept"),
        ),
        None,
    );
    a.load();
    rename(&mut a, "Ben");
    assert_eq!(a.saves(), ["s1 a kept", "s2x Ben open"]);
}

/// All twenty come back, in their order, and there is no room for more.
#[test]
fn twenty_saves_come_back() {
    let place = Place::new("twenty");
    let dir = Folder::new("twenty-files");
    let mut a = App::with([390, 700], place.open());
    let of = |n: usize| {
        let mut tracks = vec![""; n];
        let own = format!("T{n}");
        tracks.push(&own);
        with_tracks(&tracks)
    };
    for n in 0..20 {
        a.open(&dir.file(&format!("save {n}.sav"), &of(n)));
    }
    let all: Vec<String> = (0..20)
        .map(|n| format!("s{} save {n} kept", n + 1))
        .collect();
    assert_eq!(a.saves(), all);
    drop(a);
    let mut a = App::with([390, 700], place.open());
    a.load();
    assert_eq!(a.saves(), all);
    a.open(&dir.file("one too many.sav", &of(21)));
    a.says("20 saves are open, and there can't be more.");
    // A newer version of one of them is no other save.
    let mut newer = vec!["T0"];
    newer.push("MORE");
    a.open(&dir.file("save 0.sav", &with_tracks(&newer)));
    a.tells("Your save was updated: 1 new track.");
    assert_eq!(a.saves(), all);
    a.w.size = [390, 2800];
    a.frames(2);
    a.visit("Library");
    a.frames(2);
    let stored = a.w.text.matches("1 track · stored").count();
    assert_eq!(stored, 19, "{}", a.w.text);
    a.says("Forget everything…");
}

/// Both windows hold the same saves, and each does something with them that the other does not know.
#[test]
fn two_windows_with_the_same_saves() {
    let place = Place::new("save-windows");
    let dir = Folder::new("save-windows-files");
    let mut a = App::with([1280, 900], place.open());
    let files = ["a", "b"].map(|n| dir.file(&format!("{n}.sav"), &with_tracks(&[n])));
    a.drop_files(&files);
    let mut b = App::with([1280, 900], place.open());
    b.load();
    assert_eq!(b.saves(), a.saves());
    // Updated there: the other window takes it over, and says so.
    a.open(&dir.file("a.sav", &with_tracks(&["a", "MORE"])));
    b.comes_back();
    b.says("Another window has added a newer version of your save.");
    assert_eq!(b.tracks("s1"), ["a", "MORE"]);
    // Back to the first version there; here it is not known yet, and a newer one is added. It is compared again, with what is there.
    a.press("Undo");
    a.load();
    b.open(&dir.file("a.sav", &with_tracks(&["a", "MORE", "LAST"])));
    b.says("Your save was updated: 2 new tracks.");
    assert_eq!(b.tracks("s1"), ["a", "MORE", "LAST"]);
    // The first window cannot take back what is not there any more.
    a.open(&dir.file("b.sav", &with_tracks(&["b", "B2"])));
    a.says("Your save was updated: 1 new track.");
    b.open(&dir.file("b.sav", &with_tracks(&["b", "B2", "B3"])));
    a.press("Undo");
    a.load();
    a.says("This can't be undone any more: another window has changed the save since.");
    assert_eq!(a.tracks("s2"), ["b", "B2", "B3"]);
    // Moved to the bin there, it is only open here, under another id.
    a.bin_save(1);
    a.says("\"a\" is in the recycle bin.");
    b.comes_back();
    assert_eq!(b.saves(), ["s2 b kept", "s1x a open"]);
    // Deleted and added again there: it is another thing now. Here the old one is not known to be gone, and nothing happens to the new one.
    a.open(&dir.file("b.sav", &with_tracks(&["b", "B2", "B3"])));
    a.app
        .act(&pages::Act::Delete(pages::Thing::Save(2)), &a.w.ctx);
    a.frames(2);
    a.press("Delete it for good");
    a.load();
    a.open(&dir.file("b.sav", &with_tracks(&["b", "B2", "B3"])));
    assert_eq!(a.saves(), ["s8 b kept"]);
    b.bin_save(2);
    b.says("\"b\" is not there any more: another window has deleted it for good.");
    assert!(!b.w.text.contains("still in your library"));
    assert_eq!(b.saves(), ["s8 b kept", "s1x a open"]);
}

/// After "Forget everything" ids begin anew. A window that still has the old `s1` does not take the new one for a newer version of it.
#[test]
fn an_old_id_is_not_the_new_one() {
    let place = Place::new("ids-anew");
    let dir = Folder::new("ids-anew-files");
    let mut a = App::with([1280, 900], place.open());
    a.open(&dir.file("old.sav", &with_tracks(&["OLD"])));
    let mut b = App::with([1280, 900], place.open());
    b.load();
    assert_eq!(b.saves(), ["s1 old kept"]);
    b.app.desk.library.clear();
    b.load();
    // Dates are in seconds.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    b.open(&dir.file("new.sav", &with_tracks(&["NEW"])));
    assert_eq!(b.saves(), ["s1 new kept"]);
    a.comes_back();
    assert_eq!(a.saves(), ["s1 new kept", "s1x old open"]);
    assert_eq!(
        (a.tracks("s1"), a.tracks("s1x")),
        (vec!["NEW".into()], vec!["OLD".into()])
    );
}

/// A single file is kept only if somebody says so. Then it is in the library, and is read when it is wanted.
#[test]
fn a_single_file_is_kept_on_demand() {
    let place = Place::new("single");
    let dir = Folder::new("single-files");
    let model = synth::Spec::new(1).build();
    let mut a = App::with([390, 900], place.open());
    a.open(&dir.file("car.nsbmd", &model));
    assert!(!place.path().exists());
    a.press("Keep it");
    a.load();
    a.says("This file is stored.");
    a.says("a single model · stored");
    assert!(!a.sees("Keep it"));
    drop(a);
    let mut a = App::with([390, 900], place.open());
    a.load();
    assert!(a.app.desk.single.is_none(), "nobody has asked for it");
    a.visit("Library");
    a.frames(1);
    a.says("Model · 472 bytes · stored");
    a.press("Rename");
    a.frames(1);
    a.app.desk.renaming.as_mut().expect("typed").1 = "My car".into();
    a.press("Save name");
    a.load();
    a.press("Open");
    a.load();
    assert!(a.sees("My car") && a.sees("Reset view"), "{}", a.w.text);
    a.goes_back("Library");
    a.frames(1);
    assert!(!a.sees("Close"));
    // Moved to the bin while it is not even open, it can still come back.
    drop(a);
    let mut a = App::with([390, 900], place.open());
    a.load();
    a.visit("Library");
    a.frames(1);
    a.press("Move to the bin");
    a.load();
    a.says("\"My car\" is in the recycle bin.");
    let own = sha1_smol::Sha1::from(&model).digest().to_string();
    let is_there = |place: &Place| place.files().iter().any(|f| f.1 == model && f.0 == own);
    assert!(!is_there(&place));
    a.press("Undo");
    a.load();
    assert!(is_there(&place) && a.sees("My car"));
}

/// The track on the screen goes with its save, or changes with it; one of the game plays on, whatever happens to saves.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_open_track_follows_its_save() {
    let place = Place::new("on-screen");
    let dir = Folder::new("on-screen-files");
    let mut a = App::with([1280, 900], place.open());
    a.open(&rom_path());
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE", "TWO", "GONE"])));
    let shown = |a: &App| a.w.places.iter().any(|(t, _)| t == "It has no blocks yet.");
    let click = |a: &mut App, track: &str| {
        a.click(track);
        a.frames(3);
    };
    let details = |a: &App| -> String {
        let right = a.w.places.iter().filter(|(_, r)| r.left() > 900.0);
        right.map(|(t, _)| format!("{t}\n")).collect()
    };
    click(&mut a, "TWO");
    assert!(shown(&a) && details(&a).contains("TWO"));
    // Unchanged in the newer version: it stays. Changed: the new one is shown. Gone: a built-in one is.
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE", "TWO", "GONE", "MORE"])));
    assert!(details(&a).contains("TWO"), "{}", a.w.text);
    a.open(&dir.file(
        "Summer.sav",
        &with_tracks(&["ONE", "SECOND", "GONE", "MORE"]),
    ));
    a.frames(3);
    assert!(details(&a).contains("SECOND"), "{}", a.w.text);
    click(&mut a, "GONE");
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE", "SECOND"])));
    a.frames(3);
    assert!(!a.w.text.contains("GONE") && !details(&a).contains("SECOND"));

    // Moved to the bin while it is on the screen.
    click(&mut a, "ONE");
    a.bin_save(1);
    a.frames(3);
    a.says("Finish faster than a time to win its medal.");
    assert!(!a.w.text.contains("ONE") && a.app.error.is_none());
    a.press("Undo");
    a.load();
    assert!(a.w.text.contains("ONE"));

    // While a race of the game plays, it goes on.
    // In the list beside the track, which has it before the details do.
    let at = a.w.places.iter().find(|(t, _)| t == "Stadium");
    let at = at.expect("the list").1.center();
    a.w.click_at(at, |ui| {
        eframe::App::ui(&mut a.app, ui, &mut eframe::Frame::_new_kittest());
    });
    a.click("Stadium A2");
    let studio = a.app.host.studio();
    for i in 0.. {
        a.frames(1);
        a.app.host.turn_by(&a.w.ctx, 0.0);
        if studio.read().race.is_some() && studio.read().is_ready() {
            break;
        }
        assert!(i < 20_000, "never reads the ghosts");
    }
    studio.send(crate::keys::play());
    let turn = |a: &mut App| {
        a.app.host.turn_by(&a.w.ctx, 0.1);
        a.frames(1);
        let s = studio.read();
        (s.stage.transport.playing, s.stage.transport.ticks())
    };
    turn(&mut a);
    let before = turn(&mut a);
    assert!(before.0);
    let id = a.app.desk.saves[0].id;
    a.app.remove(&pages::Thing::Save(id));
    a.load();
    let after = turn(&mut a);
    assert!(a.saves().is_empty() && after.0 && after.1 > before.1);
    // So it does when its own game is forgotten: then there is nothing left to play.
    a.app.remove(&pages::Thing::Game);
    a.load();
    assert!(studio.read().race.is_none() && a.sees("Add your game…"));
}

/// The game opens on its own tracks, not on those of a save that is only kept; the command line's save comes first.
#[test]
#[ignore = "needs TMDS_ROM"]
fn kept_saves_do_not_push_forward() {
    let place = Place::new("order");
    let dir = Folder::new("order-files");
    let mut a = App::with([1280, 900], place.open());
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE"])));
    a.says("Now add your game");
    // It has waited for the game, so it is shown now.
    a.open(&rom_path());
    a.says("ONE");
    drop(a);
    let mut a = App::with([1280, 900], place.open());
    let before = a.until_the_game();
    for never in ["Add your game", "Now add", "Summer", "No file"] {
        assert!(!before.contains(never), "{never} flashes up:\n{before}");
    }
    a.load();
    assert!(
        a.sees("Stadium A1") && !a.w.text.contains("ONE"),
        "{}",
        a.w.text
    );
    // Nor when the game comes back beside a save that is open.
    a.app.remove(&pages::Thing::Game);
    a.load();
    a.press("Undo");
    a.load();
    assert!(
        a.sees("Stadium A1") && !a.w.text.contains("ONE"),
        "{}",
        a.w.text
    );
    a.click("Your tracks");
    a.frames(2);
    a.says("ONE");
    drop(a);

    let given = dir.file("given.sav", &with_tracks(&["GIVEN"]));
    let start = |args: &[&str]| {
        let args = args.iter().map(std::ffi::OsString::from);
        let (first, startup) = Startup::from_args(args).expect("arguments");
        let mut a = App::with([1280, 900], place.open());
        a.app = a.app.with_initial_file(&a.w.ctx, first, startup);
        for i in 0.. {
            a.frames(1);
            if a.app.startup.is_none() {
                break;
            }
            assert!(i < 20_000, "never starts");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        a.load();
        a
    };
    let given = given.to_str().expect("text");
    let a = start(&[given, "--view", "Tracks", "--select", "save/0"]);
    assert_eq!(a.app.error, None);
    // Which number an only open one has depends on what was there first; `save/` means the one that was given.
    let saves = a.saves();
    assert!(saves.len() == 2 && saves[0].ends_with("x given open"));
    assert_eq!(saves[1], "s1 Summer kept");
    a.says("GIVEN");
    let a = start(&[given, "--view", "Tracks", "--select", "s1/0"]);
    assert_eq!(a.app.error, None);
    // Options without a file are for what is kept.
    let a = start(&["--view", "Cars"]);
    assert_eq!((a.view(), &a.app.error), ("Cars", &None));
    let a = start(&["--view", "Tracks", "--select", "save/0"]);
    assert_eq!(a.app.error, None);
    a.says("ONE");
}

/// Only a file that has been read whole and is not what it was is called damaged. For anything else there is another try.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_game_that_cannot_be_read_is_not_called_damaged() {
    let memory = Memory::default();
    let mut a = App::with([1280, 900], Box::new(memory.clone()));
    a.open(&rom_path());
    drop(a);
    let set = |t| memory.0.lock().expect("the memory").on_read = t;
    for why in [Trouble::Refused, Trouble::Busy] {
        set(Some(why));
        let mut a = App::with([1280, 900], Box::new(memory.clone()));
        a.load();
        a.says("Your game couldn't be opened just now.");
        assert!(!a.w.text.contains("damaged") && !a.w.text.contains("Forget"));
        a.visit("Library");
        a.frames(1);
        a.says("It couldn't be opened just now.");
        // It has not become better, and it is not said twice.
        a.press("Try again");
        a.load();
        assert_eq!(a.app.desk.notices.len(), 1);
        set(None);
        a.press("Try again");
        a.load();
        assert!(a.app.desk.game.is_some() && a.is_kept(), "{}", a.w.text);
    }
}

// --- more storage that fails --------------------------------------------------------------------------------

/// As long as a storage is waited for in these tests, where it does not answer at all.
const SHORT: std::time::Duration = std::time::Duration::from_millis(150);

impl App {
    /// The storage that has been given up answers.
    fn answers_after_all(&mut self, silence: crate::library::store::Shut) {
        drop(silence);
        // However slow this computer is, it is not given up again.
        self.app.desk.library.patience = std::time::Duration::from_secs(600);
        let patience = crate::test_ui::Patience::new();
        while self.app.desk.library.trouble().is_some() {
            self.frames(1);
            patience.check("the answer");
        }
        self.load();
    }
}

/// It is not waited for longer than a person would. If it answers after all, that counts.
#[test]
fn storage_that_never_answers_is_given_up() {
    let memory = Memory::default();
    let silence = memory.shut();
    let dir = Folder::new("silent-files");
    let mut a = App::with([390, 700], Box::new(memory.clone()));
    a.app.desk.library.patience = SHORT;
    // This would never come back if it were waited for.
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE"])));
    a.tells("Your save is open until you close this window.");
    a.says("The toolkit can't keep files on this computer");
    let all = a.app.desk.notices.iter();
    let mut all = all.map(|n| n.text.as_str());
    assert!(all.any(|t| t.contains("doesn't answer, so nothing can be stored now.")));
    assert!(!a.sees("Keep it") && !a.w.text.contains("for next time"));
    assert_eq!(a.saves(), ["s1x Summer open"]);
    // It is not asked again when the window is looked at.
    a.comes_back();
    a.answers_after_all(silence);
    a.says("Keep my game, saves, drives and settings");
    // It has answered, so that is not said any more.
    assert_eq!(a.app.desk.notices.len(), 1, "{}", a.w.text);
}

/// A newer version that comes when the storage has stopped answering, or just before that, is not lost.
#[test]
fn a_newer_version_is_not_lost_with_the_storage() {
    let dir = Folder::new("silent-update-files");
    let file = |tracks: &[&str]| dir.file("Summer.sav", &with_tracks(tracks));
    for before in [false, true] {
        let memory = Memory::default();
        let mut a = App::with([1280, 900], Box::new(memory.clone()));
        a.open(&file(&["ONE"]));
        a.app.desk.library.patience = SHORT;
        let _silence = memory.shut();
        if before {
            a.app.desk.library.load();
            a.load();
            a.says("doesn't answer");
        }
        a.open(&file(&["ONE", "TWO"]));
        a.says("The toolkit can't keep files on this computer");
        assert_eq!(a.saves(), ["s1 Summer kept", "s2x My save open"]);
        assert_eq!(a.tracks("s2x"), ["ONE", "TWO"]);
    }
}

/// The storage answers after all, when the app has already said that it doesn't. What is still open is kept, and that is said; what
/// was closed since is not to come back.
#[test]
fn an_answer_that_comes_late_is_put_right() {
    let dir = Folder::new("late-files");
    let file = |tracks: &[&str]| dir.file("Summer.sav", &with_tracks(tracks));
    let stored = |memory: &Memory| {
        let m = memory.0.lock().expect("the memory");
        let mut all: Vec<Vec<u8>> = m.files.values().cloned().collect();
        all.sort();
        all
    };
    for closed in [false, true] {
        // A save that is added.
        let memory = Memory::default();
        let mut a = App::with([1280, 900], Box::new(memory.clone()));
        a.load();
        a.app.desk.library.patience = SHORT;
        let silence = memory.shut();
        a.open(&file(&["ONE"]));
        a.says("doesn't answer, so nothing can be stored now.");
        if closed {
            a.app.close_save(1);
        }
        a.answers_after_all(silence);
        assert!(!a.w.text.contains("doesn't answer"), "{}", a.w.text);
        if closed {
            // Nobody has said that it may be deleted.
            assert!(a.saves().is_empty() && stored(&memory).len() == 1);
            assert!(!a.w.text.contains("stored on this device"));
            a.says("\"Summer\" is in the recycle bin.");
        } else {
            assert_eq!(a.saves(), ["s1 Summer kept"]);
            a.says(KEPT);
        }

        // A newer version of one that is kept.
        let memory = Memory::default();
        let mut a = App::with([1280, 900], Box::new(memory.clone()));
        a.open(&file(&["ONE"]));
        a.app.desk.library.patience = SHORT;
        let silence = memory.shut();
        a.open(&file(&["ONE", "TWO"]));
        assert_eq!(a.saves(), ["s1 Summer kept", "s2x My save open"]);
        if closed {
            a.app.close_save(2);
        }
        a.answers_after_all(silence);
        assert_eq!(a.saves(), ["s1 Summer kept"]);
        let left = if closed {
            vec!["ONE"]
        } else {
            vec!["ONE", "TWO"]
        };
        assert_eq!(a.tracks("s1"), left);
        // The other one is in the recycle bin, whichever it is.
        let mut both = [with_tracks(&["ONE"]), with_tracks(&["ONE", "TWO"])];
        both.sort();
        assert!(stored(&memory) == both);
        let index = a.app.desk.library.index().expect("a list");
        let how: Vec<&str> = index.binned().map(Item::how).collect();
        assert_eq!(how, [if closed { "closed" } else { "updated" }]);
        assert_eq!(a.w.text.contains("is stored after all."), !closed);
    }
}

/// The clock for the empty window starts with the window, however long it took to be made.
#[test]
fn the_empty_window_counts_from_when_it_is_seen() {
    let memory = Memory::default();
    memory.0.lock().expect("the memory").takes = std::time::Duration::from_millis(300);
    let mut a = App::with([1280, 800], Box::new(memory));
    assert!(a.app.desk.since.is_none());
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(a.app.desk.is_starting());
    let before = std::time::Instant::now();
    a.frames(1);
    assert!(a.app.desk.since.is_some_and(|s| s >= before));
    // It looks at the clock now and then, not all the time.
    a.frames(3);
    let delay = a.w.frame(Vec::new(), |ui| {
        eframe::App::ui(&mut a.app, ui, &mut eframe::Frame::_new_kittest());
    });
    assert!(delay.as_millis() >= 250, "{delay:?}");
}

/// What did not work is said once, with the reason, and never as if it had.
#[test]
fn each_failure_is_said_as_it_is() {
    let memory = Memory::default();
    let dir = Folder::new("failures-files");
    let file = |tracks: &[&str]| dir.file("Summer.sav", &with_tracks(tracks));
    let mut a = App::with([1280, 900], Box::new(memory.clone()));
    let on = |keep, forget| {
        let mut m = memory.0.lock().expect("the memory");
        (m.on_keep, m.on_forget) = (keep, forget);
    };
    a.open(&file(&["ONE"]));
    for (why, said) in [
        (Trouble::Damaged, "it was damaged while it was stored"),
        (Trouble::TooMany, "as long as it can be"),
        (Trouble::Full, "no room left at all"),
        (Trouble::Busy, "another window is using the library"),
        (Trouble::Changed, "another window has just changed it"),
        (Trouble::Refused, "may not change its folder"),
    ] {
        on(None, Some(why));
        for _ in 0..2 {
            a.bin_save(1);
        }
        a.says(said);
        a.says("It is still in your library.");
        assert!(!a.w.text.contains("is in the recycle bin"), "{why:?}");
        assert_eq!(a.w.text.matches(said).count(), 1, "{why:?}");
        assert_eq!(a.saves().len(), 1);
        a.app.desk.notices.clear();
        a.app.desk.library.load();
        a.load();
    }
    // A newer version without room is open beside the old one, which is still kept.
    on(Some(Trouble::Full), None);
    a.open(&file(&["ONE", "TWO"]));
    a.says("There is no room to keep the newer version of your save.");
    assert_eq!(a.saves(), ["s1 Summer kept", "s2x My save open"]);
    assert_eq!(a.tracks("s2x"), ["ONE", "TWO"]);
}

/// Another window holds the library. Then nobody knows what is kept, and nothing is said about that.
#[test]
fn a_library_in_use_is_not_called_empty() {
    const IN_USE: &str = "can't be read just now. Another window or program may be using it.";
    let memory = Memory::default();
    let dir = Folder::new("in-use-files");
    let set = |t| memory.0.lock().expect("the memory").on_load = t;
    let mut a = App::with([1280, 900], Box::new(memory.clone()));
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE"])));
    drop(a);
    set(Some(Trouble::Busy));
    let mut a = App::with([1280, 900], Box::new(memory.clone()));
    a.load();
    a.says(IN_USE);
    assert!(a.sees("Add your game…") && !a.w.text.contains("for next time"));
    a.open(&dir.file("car.nsbmd", &synth::Spec::new(1).build()));
    a.visit("Library");
    a.frames(1);
    a.says(IN_USE);
    assert!(!a.w.text.contains("Nothing is stored"), "{}", a.w.text);
    set(None);
    a.press("Try again");
    a.load();
    assert!(!a.w.text.contains(IN_USE) && a.saves() == ["s1 Summer kept"]);
}

/// While the library is changing, the buttons that change it wait.
#[test]
fn one_change_after_the_other() {
    let memory = Memory::default();
    let dir = Folder::new("changing-files");
    let mut a = App::with([390, 700], Box::new(memory.clone()));
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE"])));
    memory.0.lock().expect("the memory").takes = std::time::Duration::from_millis(400);
    a.app.desk.library.change(
        crate::library::index::Edit::Forget {
            id: "none".into(),
            file: "0".repeat(40),
        },
        None,
    );
    a.press("Don't keep it");
    assert!(a.app.desk.library.is_changing());
    a.load();
    assert_eq!(a.saves(), ["s1 Summer kept"], "it was grey");
    a.press("Don't keep it");
    a.load();
    assert_eq!(a.saves(), ["s1x Summer open"]);
}

/// Two windows at once: each sees what the other has done as soon as it is looked at.
#[test]
#[ignore = "needs TMDS_ROM"]
fn two_windows_see_each_others_changes() {
    let place = Place::new("windows");
    let mut a = App::with([1280, 900], place.open());
    let mut b = App::with([1280, 900], place.open());
    a.load();
    b.load();
    assert!(b.sees("Add your game…"));
    a.open(&rom_path());
    b.comes_back();
    assert!(b.app.desk.game.is_some() && b.is_kept());
    assert_eq!(b.view(), "Tracks");
    // Forgotten there, it stays open here, and says that it is only open.
    a.visit("Library");
    a.frames(1);
    a.press("Forget");
    a.load();
    b.visit("Library");
    b.comes_back();
    assert!(b.app.desk.game.is_some() && !b.is_kept());
    assert!(b.sees("32 MB · not stored"), "{}", b.w.text);
}

// --- privacy ------------------------------------------------------------------------------------------------

/// The list with one save in it, byte for byte: nothing else is in it. Two numbers are the clock's.
fn list_with(next: u32, id: &str, name: &str, file: &str, bytes: &[u8], list: &[u8]) -> String {
    let index = Index::parse(list).unwrap_or_else(|e| panic!("{e:?}"));
    let hash = |bytes: &[u8]| sha1_smol::Sha1::from(bytes).digest().to_string();
    format!(
        r#"{{
  "format": "tmds-library",
  "version": 1,
  "generation": {},
  "next": {next},
  "items": [
    {{
      "id": "{id}",
      "kind": "save",
      "name": "{name}",
      "file": "{}",
      "len": {},
      "added": {},
      "source": "{}"
    }}
  ]
}}"#,
        index.generation,
        hash(bytes),
        bytes.len(),
        index.items[0].added,
        &hash(file.as_bytes())[..16],
    )
}

/// The settings, byte for byte.
const NOT_TO_BE_KEPT: &str =
    "{\n  \"format\": \"tmds-settings\",\n  \"keep\": false,\n  \"version\": 1\n}";

/// The rule (`docs/studio/library.md` §6): of a save, its own bytes are stored, the name it has here, and by what its file is known
/// again. Nothing of anything else that is opened; and nothing at all when it is not wanted, or not any more. Needs no ROM.
#[test]
fn only_what_is_kept_is_stored() {
    let mut leaks = Leaks::new();
    let dir = Folder::new("only-files");
    let mut saves = 0;
    for (n, (file, bytes)) in conditions(&Packed::race()).into_iter().enumerate() {
        let place = Place::new("only");
        let file = format!("{FILE} {file}");
        let path = dir.file(&file, &bytes);
        let mut a = App::with([1280, 900], place.open());
        a.w.ctx.enable_accesskit();
        a.open_somehow(n, &path);
        leaks.check(&a, &file, false);
        let Some(name) = a.app.desk.saves.first().map(|s| s.name.clone()) else {
            assert!(!place.path().exists(), "{file}: something was stored");
            continue;
        };
        saves += 1;
        let mut files = place.files();
        files.sort();
        let hash = sha1_smol::Sha1::from(&bytes).digest().to_string();
        let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
        let list = String::from_utf8(place.file("library.json")).expect("text");
        assert_eq!(names.len(), 4, "{names:?}");
        assert!(
            place.file(&hash) == bytes,
            "{file}: other bytes than its own"
        );
        assert!(place.file("library.lock").is_empty());
        let mark = String::from_utf8(place.file("tmds-toolkit.txt")).expect("text");
        leaks.check_text(&mark, "the mark", false);
        let want = list_with(2, "s1", &name, &file, &bytes, list.as_bytes());
        assert!(list == want, "{file}: the list is not as it should be");

        // Not to be kept, it leaves nothing: neither its bytes, nor its name, nor a hash.
        a.press("Don't keep it");
        a.load();
        leaks.check(&a, "it is not stored", false);
        let nothing = |list: &[u8]| {
            let index = Index::parse(list).unwrap_or_else(|e| panic!("{e:?}"));
            let (generation, next) = (index.generation, 2);
            let want = format!(
                "{{\n  \"format\": \"tmds-library\",\n  \"version\": 1,\n  \"generation\": {generation},\n  \"next\": {next},\n  \"items\": []\n}}"
            );
            assert_eq!(String::from_utf8_lossy(list), want);
        };
        assert_eq!(place.files().len(), 3);
        nothing(&place.file("library.json"));
        a.press("Keep it");
        a.load();
        a.app.desk.library.clear();
        a.load();
        leaks.check(&a, "everything is forgotten", false);
        assert_eq!(place.files().len(), 2, "the mark and the lock");

        // Without the box nothing is stored in the first place.
        let place = Place::new("only-box");
        let mut a = App::with([1280, 900], place.open());
        a.app.desk.library.choose(false);
        a.open_somehow(n, &path);
        assert!(a.save().is_some());
        // Only that nothing is to be.
        let mut names: Vec<String> = place.files().into_iter().map(|f| f.0).collect();
        names.sort();
        assert_eq!(names, ["library.lock", "settings.json", "tmds-toolkit.txt"]);
        assert_eq!(place.file("settings.json"), NOT_TO_BE_KEPT.as_bytes());
    }
    assert_eq!(saves, 8);
}

/// The same with the game: of its file, only the bytes are stored. What saves are called is painted in the places for it, and nowhere
/// else.
#[test]
#[ignore = "needs TMDS_ROM"]
fn nothing_personal_is_stored_or_shown_elsewhere() {
    let mut leaks = Leaks::new();
    let dir = Folder::new("stored-files");
    let place = Place::new("stored");
    let mut a = App::with([1280, 1200], place.open());
    a.w.ctx.enable_accesskit();
    // The game's file has a personal name, too, and lies in a personal folder.
    let game = dir.0.join(format!("{FILE}.nds"));
    std::fs::copy(rom_path(), &game).expect("copies");
    a.open(&game);
    assert!(a.is_kept());
    leaks.check(&a, "the game", false);
    a.visit("Game files");
    a.frames(2);
    leaks.check(&a, "the game's files", false);
    // What is open is written a moment later.
    a.load();
    assert_eq!(place.files().len(), 5, "with the view that is open");
    for (name, bytes) in place.files() {
        leaks.check_text(&name, "a stored file's name", false);
        if name == tmds_core::rom::SUPPORTED_SHA1_HEX {
            assert!(bytes == std::fs::read(rom_path()).expect("the ROM"));
        } else {
            leaks.check_text(&String::from_utf8_lossy(&bytes), &name, false);
        }
    }

    let base = Packed {
        pieces: vec![[4, 0, 5, 0, 5], [7, 0, 5, 0, 9]],
        ..Packed::race()
    };
    let bytes = marked(&base);
    a.open(&dir.file(&format!("{FILE} good.sav"), &bytes));
    a.open(&dir.file(&format!("{FILE}.nsbmd"), &synth::Spec::new(1).build()));
    assert_eq!(place.files().len(), 6, "the save, and not the model");
    a.app.desk.notices.clear();

    // Its name is on the Library page, over its tracks, and over a single file. Nowhere is anything else of it.
    let named = |leaks: &mut Leaks, a: &App, what: &str| {
        assert!(a.w.text.contains(FILE), "{what}: it has no name");
        let rest = |text: &str| text.replace(FILE, "");
        leaks.check_text(&rest(&a.w.text), what, true);
        leaks.check_text(&rest(&a.w.spoken), what, true);
        let log = logged();
        leaks.check_text(&log[leaks.read..], &format!("{what}, logged"), false);
        leaks.read = log.len();
    };
    a.frames(1);
    named(&mut leaks, &a, "a single file");
    a.visit("Library");
    a.frames(2);
    named(&mut leaks, &a, "the library");
    assert!(!a.w.text.contains(TRACK) && !a.w.text.contains(AUTHOR));
    // With a second one, the first has a heading.
    a.open(&dir.file(
        "Summer.sav",
        &with_tracks(&["", "", "", "", "", "", "LAST"]),
    ));
    a.app.desk.notices.clear();
    a.frames(3);
    named(&mut leaks, &a, "your tracks");
    // On the button of a question, for the same file name.
    a.open(&dir.file(&format!("{FILE} good.sav"), &with_tracks(&["OTHER"])));
    a.says("Is this a newer version");
    named(&mut leaks, &a, "a question");
    a.press("No, it's another one");
    a.load();
    a.app.desk.notices.clear();
    for view in [
        "Blocks",
        "Cars",
        "Pictures",
        "Sounds",
        "Texts",
        "Game files",
    ] {
        a.visit(view);
        a.frames(2);
        leaks.check(&a, view, false);
    }

    // After "Forget everything" nothing is left, and what was painted is gone.
    a.visit("Library");
    a.frames(1);
    a.click("Forget everything…");
    a.frames(1);
    a.click("Yes, forget everything");
    a.load();
    leaks.check(&a, "everything is forgotten", false);
    let left: Vec<String> = place.files().into_iter().map(|f| f.0).collect();
    assert_eq!(left.len(), 2, "{left:?}");
}

/// None of these tests has used the library of whoever runs them, and none could.
#[test]
fn the_real_library_is_out_of_reach() {
    let real = std::env::var_os("TMDS_LIBRARY_DIR")
        .is_none()
        .then(folder::place);
    if let Some(Some(real)) = real {
        let opened = std::panic::catch_unwind(|| Disk::new(real));
        assert!(opened.is_err());
    }
}

/// Looking at all files waits for one that is locked, and leaves none out.
#[cfg(windows)]
#[test]
fn a_locked_file_is_waited_for() {
    let place = Place::new("locked");
    std::fs::create_dir_all(place.path()).expect("a folder");
    let path = place.path().join("locked");
    std::fs::write(&path, b"all of it").expect("writes");
    let file = std::fs::File::open(&path).expect("opens");
    file.lock().expect("locks");
    assert!(place.files_now().is_err_and(|why| why.contains("locked")));
    let lets_go = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(200));
        drop(file);
    });
    assert_eq!(
        place.files(),
        [("locked".to_owned(), b"all of it".to_vec())]
    );
    lets_go.join().expect("ends");
}
