//! The library in the whole app: first visit, next visit, forgetting, storage that fails, several windows, and what is stored of
//! personal things. There is only one game that opens, so most of these need the ROM.

use super::*;
use crate::library::folder::{self, Folder as Disk};
use crate::library::store::Trouble;

/// A library folder of its own, inside a [`Folder`].
struct Place(Folder);

impl Place {
    fn new(label: &str) -> Self {
        Self(Folder::new(label))
    }

    fn path(&self) -> PathBuf {
        self.0.0.join("library")
    }

    fn open(&self) -> Box<dyn Store> {
        Box::new(Disk::new(self.path()))
    }

    /// The names and contents of all files in it.
    fn files(&self) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        let mut dirs = vec![self.path()];
        while let Some(dir) = dirs.pop() {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                if e.path().is_dir() {
                    dirs.push(e.path());
                } else {
                    let name = e.file_name().to_string_lossy().into_owned();
                    out.push((name, std::fs::read(e.path()).expect("reads")));
                }
            }
        }
        out
    }
}

impl App {
    /// Clicks the last text that is exactly this: a button, not a sentence that begins like it.
    fn press(&mut self, text: &str) {
        let last = self.w.places.iter().rfind(|(t, _)| t == text);
        let at = last.unwrap_or_else(|| panic!("no {text}:\n{}", self.w.text));
        let (at, app) = (at.1.center(), &mut self.app);
        self.w.click_at(at, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    fn is_kept(&self) -> bool {
        let index = self.app.desk.library.index();
        index.is_some_and(|i| i.game().is_some())
    }

    /// Frame by frame until the game is there; gives back everything that was painted before.
    fn until_the_game(&mut self) -> String {
        let mut painted = String::new();
        for i in 0..20_000 {
            self.frames(1);
            if self.app.desk.game.is_some() {
                self.frames(3);
                return painted;
            }
            painted.push_str(&self.w.text);
            assert!(i < 19_999, "the game never comes");
            std::thread::sleep(std::time::Duration::from_micros(500));
        }
        painted
    }

    /// Another window has been looked at in the meantime.
    fn comes_back(&mut self) {
        for focused in [false, true] {
            self.w.unfocused = !focused;
            self.frames(1);
        }
        self.load();
    }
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
        a.says("Your game is ready. It is kept on this computer and opens by itself next time.");
        assert!(a.is_kept() && a.sees("Overview"), "{}", a.w.text);
        drop(a);

        // The next visit. Nothing but the empty window comes before the game: no start page, no question, no message.
        for _ in 0..2 {
            let mut a = App::with(size, place.open());
            let before = a.until_the_game();
            for never in ["Add your game", "toolkit", "Keep", "Library", "No file"] {
                assert!(!before.contains(never), "{never} flashes up:\n{before}");
            }
            assert_eq!(a.view(), "Tracks");
            assert!(a.app.desk.notices.is_empty() && a.sees("Overview"));
            a.says("Your game came out of the library in");
            assert!(a.sees("Library") && a.sees("Files"));
        }
    }
}

/// A slow disk: the window stays empty, says after a while what it is waiting for, and gives up waiting before a person does.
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
    // So slow that something must be wrong.
    memory.0.lock().expect("the memory").takes = std::time::Duration::from_millis(4500);
    let mut a = App::with([1280, 800], Box::new(memory));
    let start = std::time::Instant::now();
    while !a.w.text.contains("Add your game…") {
        a.frames(1);
        assert!(start.elapsed().as_secs() < 8, "it waits for ever");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(start.elapsed().as_secs() >= 3);
    // It still opens when it comes.
    a.until_the_game();
    assert_eq!(a.view(), "Tracks");
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_game_that_is_not_to_be_kept_is_not() {
    let place = Place::new("not-kept");
    let mut a = App::with([1280, 900], place.open());
    a.load();
    a.click("Keep it on this device");
    a.click("Add your game…");
    a.pick(&rom_path());
    assert_eq!(a.view(), "Tracks");
    a.says("Your game is ready. It is open until you close this window.");
    assert!(
        !a.is_kept() && !place.path().exists(),
        "something was stored"
    );
    a.press("OK");
    a.press("Library");
    a.frames(1);
    assert!(
        a.sees("32 MB · only open now") && !a.sees("Forget"),
        "{}",
        a.w.text
    );
    // One can think better of it.
    a.press("Keep it");
    a.load();
    assert!(a.is_kept() && a.sees("32 MB · kept") && a.sees("Forget"));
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
    a.press("Library");
    a.frames(1);
    a.click("Forget everything…");
    a.frames(1);
    a.says("Forget the game, and close everything?");
    assert!(a.is_kept(), "not before the answer");
    a.click("Yes, forget everything");
    a.load();
    a.says("Everything is forgotten. Your own files are still where they were.");
    assert!(a.sees("Add your game…") && !a.sees("Library"));
    let desk = &a.app.desk;
    assert!(desk.game.is_none() && desk.saves.is_empty() && desk.single.is_none());
    let left: Vec<String> = place.files().into_iter().map(|f| f.0).collect();
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left.contains(&"diary.txt".into()) && left.contains(&"library.lock".into()));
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
    for view in ["Cars", "Files", "Tracks"] {
        a.click(view);
        a.frames(2);
        a.open(&dir.file("car.nsbmd", &synth::Spec::new(1).build()));
        assert!(a.sees("Reset view") && a.sees("car.nsbmd"));
        a.click(&format!("Back to {view}"));
        a.frames(2);
        assert_eq!(a.view(), view);
    }
    a.says("FIRST");
    let now = Rc::as_ptr(a.app.desk.game.as_ref().expect("the game"));
    assert!(std::ptr::eq(game, now) && a.app.desk.saves.len() == 1);
    // A view's own button leads away from it as well.
    a.open(&dir.file("car.nsbmd", &synth::Spec::new(1).build()));
    a.click("Blocks");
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
        a.press("Library");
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
    assert!(a.sees("32 MB · only open now") && a.sees("Close"));
    // There is room again.
    set(None);
    a.press("Keep it");
    a.load();
    a.says("It is kept on this computer");
    assert!(a.is_kept());
    // Somebody else is busy: it can be tried again.
    a.press("Forget");
    a.load();
    set(Some(Trouble::Busy));
    a.press("Undo");
    a.load();
    a.says("it could not be kept just now");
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
        let mut bytes = std::fs::read(&file).expect("the kept game");
        bytes[20_000_000] ^= 1;
        std::fs::write(&file, bytes).expect("writes");
    };
    damage();
    let mut a = App::with([390, 700], place.open());
    a.load();
    a.says("Your game was damaged while it was kept. Forget it, or add it again.");
    assert!(a.sees("Add your game…") && a.app.desk.game.is_none());
    a.press("Library");
    a.frames(1);
    a.says("This file was damaged while it was kept.");
    // Added again, it is whole, also with the box unticked: it is kept already.
    a.app.desk.keep = false;
    a.open(&rom_path());
    assert_eq!(a.view(), "Tracks");
    a.says("It is kept on this computer");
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
    a.press("Library");
    a.frames(1);
    a.press("Forget");
    a.load();
    b.click("Library");
    b.comes_back();
    assert!(b.app.desk.game.is_some() && !b.is_kept());
    assert!(b.sees("32 MB · only open now"), "{}", b.w.text);
}

// --- privacy ------------------------------------------------------------------------------------------------

/// The new rule (`docs/studio/library.md` §6): of all that is opened here only the game is stored, without its file's name. The save's
/// first name is painted in the two places for it, and nowhere else.
#[test]
#[ignore = "needs TMDS_ROM"]
fn nothing_personal_is_stored() {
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
    a.click("Files");
    a.frames(2);
    leaks.check(&a, "the game's files", false);

    let stored = |leaks: &Leaks, when: &str| {
        let files = place.files();
        for (name, bytes) in &files {
            leaks.check_text(name, &format!("{when}: a stored file's name"), false);
            if name.as_str() == tmds_core::rom::SUPPORTED_SHA1_HEX {
                assert!(*bytes == std::fs::read(rom_path()).expect("the ROM"));
            } else {
                // As text and as raw bytes, at every bit shift.
                let text = String::from_utf8_lossy(bytes);
                leaks.check_text(&text, &format!("{when}: {name}"), false);
                let numbers = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
                leaks.check_text(&numbers, &format!("{when}: {name}"), false);
            }
        }
        files.len()
    };
    let before = stored(&leaks, "the game");
    assert_eq!(before, 3, "the list, the lock and the game");
    let base = Packed {
        pieces: vec![[4, 0, 5, 0, 5], [7, 0, 5, 0, 9]],
        ..Packed::race()
    };
    let mut second = Image::default();
    second.save(3, &Packed::race().pack());
    for (n, (file, bytes)) in conditions(&base).into_iter().enumerate() {
        a.open_somehow(n, &dir.file(&format!("{FILE} {file}"), &bytes));
        assert_eq!(stored(&leaks, file), before, "{file}: something was stored");
    }
    a.open(&dir.file(&format!("{FILE}.nsbmd"), &synth::Spec::new(1).build()));
    stored(&leaks, "a model");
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
    named(&mut leaks, &a, "a single file");
    a.press("Library");
    a.frames(2);
    named(&mut leaks, &a, "the library");
    assert!(!a.w.text.contains(TRACK) && !a.w.text.contains(AUTHOR));
    a.click("Tracks");
    a.frames(3);
    named(&mut leaks, &a, "your tracks");
    for view in ["Blocks", "Cars", "Pictures", "Sounds", "Texts", "Files"] {
        a.click(view);
        a.frames(2);
        leaks.check(&a, view, false);
    }

    // After "Forget everything" nothing is left, and what was painted is gone.
    a.press("Library");
    a.frames(1);
    a.click("Forget everything…");
    a.frames(1);
    a.click("Yes, forget everything");
    a.load();
    leaks.check(&a, "everything is forgotten", false);
    let left: Vec<(String, Vec<u8>)> = place.files();
    assert_eq!(left, [("library.lock".to_owned(), Vec::new())]);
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
