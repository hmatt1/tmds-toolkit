//! A library as a file, out of one app and into another; and ghosts, which are kept but not shown yet.

use tmds_session::made_up::{Drive, file as ghost};

use super::flow_tests::{Place, with_tracks};
use super::*;
use crate::library::index::Index;
use crate::library::store::Trouble;

const EXPORT: &str = "Export my library…";
const SAVE_IT: &str = "Save the file…";

impl App {
    fn library(&mut self) {
        self.app.desk.notices.clear();
        self.frames(1);
        self.visit("Library");
        self.frames(2);
    }

    /// The names of what is kept, with their kinds.
    fn kept(&self) -> Vec<String> {
        let index = self.app.desk.library.index();
        let items = index.into_iter().flat_map(Index::kept);
        items.map(|i| format!("{} {}", i.kind, i.name)).collect()
    }

    fn bytes_kept(memory: &Memory) -> Vec<Vec<u8>> {
        let kept = memory.0.lock().expect("the memory");
        kept.files.values().cloned().collect()
    }

    /// With the boxes as they are, but for these.
    fn export(&mut self, clicks: &[&str]) -> Vec<u8> {
        self.library();
        self.press(EXPORT);
        self.frames(2);
        for box_ in clicks {
            self.press(box_);
            self.frames(1);
        }
        self.press(SAVE_IT);
        self.load();
        let (name, zip) = self.app.desk.saver.saved.pop().expect("a file");
        assert!(
            name.starts_with("TMDS library 20") && name.ends_with(".zip"),
            "{name}"
        );
        self.says(&format!("Saved as {name}."));
        zip
    }
}

/// Two saves, a model and a ghost, all kept.
fn full(memory: &Memory, dir: &Folder) -> App {
    let mut a = App::with([1280, 1400], Box::new(memory.clone()));
    a.open(&dir.file("Summer.sav", &with_tracks(&["FIRST", "SECOND"])));
    a.open(&dir.file("Winter.sav", &with_tracks(&["", "", "THIRD"])));
    a.open(&dir.file("Lap.bin", &ghost(Drive::Circle, 300)));
    a.open(&dir.file("car.nsbmd", &synth::Spec::new(1).build()));
    a.library();
    a.press("Keep it");
    a.load();
    assert_eq!(
        a.kept(),
        ["save Summer", "save Winter", "ghost Lap", "model car.nsbmd"]
    );
    a
}

#[test]
fn a_library_comes_back_elsewhere() {
    let dir = Folder::new("share");
    let (here, there) = (Memory::default(), Memory::default());
    let mut a = full(&here, &dir);
    let zip = a.export(&[]);
    a.says("It has your saves in it, with the player names");
    let zip = dir.file("carried.zip", &zip);

    // Dropped, chosen or given: into an empty library, then again.
    for n in 0..3 {
        let there = Memory::default();
        let mut b = App::with([1280, 1400], Box::new(there.clone()));
        b.load();
        assert!(b.sees("Add your game…"));
        b.open_somehow(n, &zip);
        b.says("Your library is back: 2 saves, 1 ghost and 1 file.");
        b.says("Saves hold player names; anyone who uses this computer account can see them.");
        assert_eq!(b.app.desk.notices.len(), 1, "one message for all of it");
        assert_eq!(b.kept(), a.kept());
        assert!(App::bytes_kept(&there) == App::bytes_kept(&here));
        assert_eq!(b.saves(), ["s1 Summer kept", "s2 Winter kept"]);
        assert_eq!(b.tracks("s2"), ["THIRD"]);
        b.app.desk.notices.clear();
        b.open_somehow(n, &zip);
        b.says("Nothing new is in this library. 4 things were here already.");
        assert_eq!(b.kept().len(), 4);
        // They are there the next time, too.
        drop(b);
        let mut b = App::with([1280, 1400], Box::new(there));
        b.load();
        assert_eq!((b.kept(), b.app.desk.saves.len()), (a.kept(), 2));
    }

    // Without the saves.
    let rest = a.export(&["Saves"]);
    assert!(!a.w.text.contains("It has your saves in it"));
    let mut b = App::with([1280, 1400], Box::new(there));
    b.open(&dir.file("rest.zip", &rest));
    b.says("Your library is back: 1 ghost and 1 file.");
    assert_eq!(b.kept(), ["ghost Lap", "model car.nsbmd"]);
    // Nor is anything about them in the file.
    for word in ["Summer", "Winter"] {
        let found = rest.windows(word.len()).any(|w| w == word.as_bytes());
        assert!(!found, "the name of a save");
    }
}

/// What is there stays as it is, also when something else comes under its name.
#[test]
fn an_import_only_adds() {
    let dir = Folder::new("adds");
    let mut a = full(&Memory::default(), &dir);
    let zip = dir.file("carried.zip", &a.export(&[]));

    let memory = Memory::default();
    let mut b = App::with([1280, 1400], Box::new(memory.clone()));
    // Another save of this name, with most of its tracks: dropped by itself, it would be a newer version.
    b.open(&dir.file("summer.sav", &with_tracks(&["FIRST"])));
    b.open(&dir.file("Winter.sav", &with_tracks(&["", "", "THIRD"])));
    b.open(&dir.file("lap.bin", &ghost(Drive::Straight, 200)));
    let before = App::bytes_kept(&memory);
    b.app.desk.notices.clear();
    b.open(&zip);
    b.says("Added from the library: 1 save, 1 ghost and 1 file.");
    b.says("1 thing was here already.");
    assert_eq!(
        b.kept(),
        [
            "save summer",
            "save Winter",
            "ghost lap",
            "save Summer 2",
            "ghost Lap 2",
            "model car.nsbmd"
        ]
    );
    assert_eq!(b.tracks("s1"), ["FIRST"]);
    let after = App::bytes_kept(&memory);
    assert!(before.iter().all(|b| after.contains(b)), "nothing is gone");
}

#[test]
fn an_import_that_does_not_fit_says_what_is_missing() {
    let dir = Folder::new("fits");
    let mut a = full(&Memory::default(), &dir);
    let zip = dir.file("carried.zip", &a.export(&[]));
    for trouble in [Trouble::Full, Trouble::Busy, Trouble::Refused] {
        let memory = Memory::default();
        let mut b = App::with([1280, 1400], Box::new(memory.clone()));
        b.load();
        memory.0.lock().expect("the memory").on_keep = Some(trouble);
        b.open(&zip);
        b.says("Nothing in this library could be added.");
        b.says("the rest was left out.");
        assert!(b.kept().is_empty() && App::bytes_kept(&memory).is_empty());
        // There is room again.
        memory.0.lock().expect("the memory").on_keep = None;
        if trouble != Trouble::Refused {
            b.open(&zip);
            assert_eq!(b.kept().len(), 4);
        }
    }
    // More saves than can be open.
    let mut b = App::new([1280, 1400]);
    b.load();
    for i in 0..19 {
        let track = format!("T{i}");
        b.open(&dir.file(&format!("save {i}.sav"), &with_tracks(&[&track])));
    }
    assert_eq!(b.app.desk.saves.len(), 19);
    b.app.desk.notices.clear();
    b.open(&zip);
    b.says("Added from the library: 1 save, 1 ghost and 1 file.");
    b.says("1 thing was left out: there can't be more than 20 saves");
    assert_eq!(b.app.desk.saves.len(), 20);
}

/// Where nothing is to be kept, or can be, nothing is: neither because the file says so, nor because a command line does.
#[test]
fn an_import_keeps_nothing_against_the_box() {
    let dir = Folder::new("box");
    let mut a = full(&Memory::default(), &dir);
    let zip = dir.file("carried.zip", &a.export(&[]));
    for case in ["the box", "refused", "the command line"] {
        let memory = Memory::default();
        let always = (case == "refused").then_some(Trouble::Refused);
        memory.0.lock().expect("the memory").always = always;
        let mut b = App::with([1280, 1400], Box::new(memory.clone()));
        match case {
            "the box" => {
                b.load();
                b.app.desk.library.choose(false);
            }
            "refused" => {}
            _ => {
                let args = [zip.clone().into_os_string()];
                let (first, startup) = Startup::from_args(args.into_iter()).expect("arguments");
                b.app = b.app.with_initial_file(&b.w.ctx, first, startup);
            }
        }
        if case == "the command line" {
            b.load();
        } else {
            b.open(&zip);
        }
        b.says("Out of the library: 2 saves and 1 ghost. Open until you close this window.");
        b.says("1 thing was left out: models, scripts and blocks");
        assert_eq!(b.saves(), ["s1x Summer open", "s2x Winter open"], "{case}");
        assert!(
            b.kept().is_empty() && App::bytes_kept(&memory).is_empty(),
            "{case}"
        );
        assert_eq!(b.app.desk.ghosts.len(), 1);
    }
}

#[test]
fn other_and_hostile_zip_files_are_refused() {
    let dir = Folder::new("hostile");
    let mut a = full(&Memory::default(), &dir);
    let good = a.export(&[]);
    let cut = good[..good.len() - 1].to_vec();
    let at = good.len() - 14;
    let mut many = good.clone();
    many[at..at + 4].fill(0xFF);
    let newer = {
        let from = b"\"version\": 1";
        let at = good
            .windows(from.len())
            .position(|w| w == from)
            .expect("the version");
        let mut newer = good.clone();
        newer[at + from.len() - 1] = b'2';
        newer
    };
    let memory = Memory::default();
    let mut b = App::with([1280, 1000], Box::new(memory.clone()));
    b.load();
    for (what, bytes, said) in [
        ("cut", cut, "This library can't be read."),
        ("many", many, "This library has more things in it"),
        // Its check value is wrong as well, which comes first.
        ("newer", newer, "This library can't be read."),
        (
            "another",
            super::zip(&one_track("FIRST")),
            "Unpack it first",
        ),
    ] {
        b.open(&dir.file(&format!("{what}.zip"), &bytes));
        assert!(b.w.text.contains(said), "{what}:\n{}", b.w.text);
        assert!(b.kept().is_empty() && b.app.desk.saves.is_empty(), "{what}");
        b.app.desk.notices.clear();
    }
    assert!(App::bytes_kept(&memory).is_empty());
}

/// Larger than a game may be, but as large as a library can be: it is looked into. Anything else of this size is not.
#[test]
fn a_library_may_be_larger_than_a_game() {
    use std::io::Write as _;
    let dir = Folder::new("large");
    let mut a = full(&Memory::default(), &dir);
    let good = a.export(&[]);
    for (head, len, said) in [
        (
            &good[..100],
            crate::loader::MAX_FILE_LEN + 1,
            "This library can't be read.",
        ),
        (&good[..100], crate::library::bundle::MAX_LEN + 1, "256 MiB"),
        (
            &b"PK\x03\x04"[..],
            crate::loader::MAX_FILE_LEN + 1,
            "64 MiB",
        ),
    ] {
        let path = dir.0.join("large.zip");
        let mut file = std::fs::File::create(&path).expect("a file");
        file.write_all(head).expect("writes");
        file.set_len(len).expect("its length");
        drop(file);
        a.app.desk.notices.clear();
        a.open(&path);
        assert!(a.w.text.contains(said), "{said}:\n{}", a.w.text);
    }
}

/// Forgotten while it is still coming in: nothing comes in behind it.
#[test]
fn nothing_comes_in_after_everything_is_forgotten() {
    let dir = Folder::new("late");
    let mut a = full(&Memory::default(), &dir);
    let zip = dir.file("carried.zip", &a.export(&[]));
    let memory = Memory::default();
    let mut b = App::with([1280, 1400], Box::new(memory.clone()));
    b.load();
    b.open(&dir.file("Autumn.sav", &with_tracks(&["FOURTH"])));
    let save = dir.file("Spring.sav", &with_tracks(&["FIFTH"]));
    memory.0.lock().expect("the memory").takes = std::time::Duration::from_millis(60);
    for already in 1..4 {
        b.app.loader.load_path(&b.w.ctx, zip.clone());
        while b.kept().len() < already {
            b.frames(1);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        // Dropped a moment before, and read only now.
        b.app.loader.load_path(&b.w.ctx, save.clone());
        b.app.act(&pages::Act::ForgetEverything, &b.w.ctx);
        b.load();
        assert!(b.kept().is_empty() && App::bytes_kept(&memory).is_empty());
        assert!(b.app.desk.saves.is_empty() && b.app.desk.ghosts.is_empty());
    }
}

/// Two windows: what one brings in, the other sees, and both can bring in the same file at once.
#[test]
fn two_windows_import_the_same() {
    let dir = Folder::new("both");
    let mut a = full(&Memory::default(), &dir);
    let zip = dir.file("carried.zip", &a.export(&[]));
    let place = Place::new("both-library");
    let mut windows = [0, 1].map(|_| App::with([1280, 1400], place.open()));
    for w in &mut windows {
        w.load();
        w.app.loader.load_path(&w.w.ctx, zip.clone());
    }
    for _ in 0..3000 {
        windows.iter_mut().for_each(|w| w.frames(1));
        if windows.iter().all(App::is_idle) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let list = Index::parse(&std::fs::read(place.path().join("library.json")).expect("the list"));
    let list = list.unwrap_or_else(|e| panic!("{e:?}"));
    let mut names: Vec<&str> = list.items.iter().map(|i| i.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Lap", "Summer", "Winter", "car.nsbmd"]);
}

// --- ghosts -------------------------------------------------------------------------------------------------

#[test]
fn ghosts_are_kept_and_listed() {
    let dir = Folder::new("ghosts");
    for size in [[1280, 1400], [390, 1600]] {
        let memory = Memory::default();
        let mut a = App::with(size, Box::new(memory.clone()));
        let files: Vec<PathBuf> = [
            (Drive::Circle, 300),
            (Drive::Straight, 200),
            (Drive::Circle, 400),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (drive, finish))| dir.file(&format!("Lap {i}.bin"), &ghost(drive, finish)))
        .collect();
        a.drop_files(&files);
        a.says("Your 3 ghosts are stored on this device.");
        assert_eq!(a.app.desk.notices.len(), 1);
        assert!(a.app.desk.ghosts.is_empty(), "not in memory as well");
        a.open(&files[0]);
        a.says("You already have this file.");

        a.library();
        a.says("Your ghosts");
        a.says("0:04.98 · ");
        assert!(!a.w.text.contains("fits"), "that takes the game");
        for never in ["Open", "Show tracks", "Watch"] {
            assert!(!a.w.places.iter().any(|(t, _)| t == never), "{never}");
        }

        // One is moved to the bin, and comes back.
        a.press("Move to the bin");
        a.load();
        a.says("\"Lap 0\" is in the recycle bin.");
        assert_eq!(a.kept().len(), 2);
        a.press("Undo");
        a.load();
        assert_eq!(a.kept().len(), 3);
        // One is given another name.
        a.library();
        a.press("Rename");
        a.frames(2);
        a.app.desk.renaming = a.app.desk.renaming.take().map(|(t, _)| (t, "lap 1".into()));
        a.frames(1);
        a.press("Save name");
        a.load();
        assert!(
            a.kept().contains(&"ghost lap 1 2".to_owned()),
            "{:?}",
            a.kept()
        );
    }
}

#[test]
fn ghosts_that_are_not_to_be_kept_are_not() {
    let dir = Folder::new("ghosts-not");
    let memory = Memory::default();
    let mut a = App::with([1280, 1400], Box::new(memory.clone()));
    let files = [300, 400].map(|n| dir.file(&format!("Lap {n}.bin"), &ghost(Drive::Circle, n)));
    a.drop_files(&files);
    a.press("Don't keep them");
    a.load();
    a.says("Your 2 ghosts are in the recycle bin now. They are open until you close this window.");
    assert_eq!(a.app.desk.notices.len(), 1);
    assert!(a.kept().is_empty() && App::bytes_kept(&memory).len() == 2);
    assert_eq!(a.app.desk.ghosts.len(), 2);
    // Added again, it is still not to be.
    a.open(&files[0]);
    assert!(a.kept().is_empty() && a.app.desk.ghosts.len() == 2);
    // Until somebody says so.
    a.library();
    assert_eq!(a.w.text.matches("open, and in the recycle bin").count(), 2);
    a.press("Close");
    a.frames(1);
    assert_eq!(a.app.desk.ghosts.len(), 1);
    a.press("Keep it");
    a.load();
    a.says("Your ghost is stored on this device.");
    assert_eq!((a.kept().len(), a.app.desk.ghosts.len()), (1, 0));

    // Without the box, and where nothing can be kept.
    for refused in [false, true] {
        let memory = Memory::default();
        // Before anything asks for it.
        memory.0.lock().expect("the memory").always = refused.then_some(Trouble::Refused);
        let mut a = App::with([1280, 1400], Box::new(memory.clone()));
        if !refused {
            a.load();
            a.app.desk.library.choose(false);
        }
        a.drop_files(&files);
        a.says("Your 2 ghosts are open until you close this window.");
        assert_eq!(a.w.text.contains("Keep them"), !refused);
        assert!(App::bytes_kept(&memory).is_empty());
        if !refused {
            a.press("Keep them");
            a.load();
            assert_eq!((a.kept().len(), a.app.desk.ghosts.len()), (2, 0));
        }
    }
    // Half a one.
    let bytes = ghost(Drive::Circle, 300);
    a.app.desk.notices.clear();
    a.open(&dir.file("half.bin", &bytes[..bytes.len() / 2]));
    a.says("This ghost is damaged: its drive breaks off in the middle.");
    assert_eq!(a.kept().len(), 1);
}

/// The name of a ghost's file is only on the Library page, and the words in a save are only in the file that is exported with it.
#[test]
fn nothing_personal_is_said_of_them() {
    let mut leaks = Leaks::new();
    let dir = Folder::new("said");
    let memory = Memory::default();
    let mut a = App::with([1280, 1400], Box::new(memory.clone()));
    a.w.ctx.enable_accesskit();
    let secret = [ghost(Drive::Circle, 300), HIDDEN[0].1.as_bytes().to_vec()].concat();
    a.open(&dir.file(&format!("{FILE}.bin"), &secret));
    leaks.check(&a, "a ghost is stored", false);
    a.press("Don't keep it");
    a.load();
    leaks.check(&a, "it is not", false);
    a.press("Keep it");
    a.load();
    leaks.check(&a, "it is again", false);
    a.open(&dir.file("a.sav", &marked(&Packed::race())));
    leaks.check(&a, "a save", false);
    let zip = a.export(&[]);
    a.app.desk.page = Page::Views;
    a.frames(2);
    let text = a.w.text.replace(FILE, "");
    leaks.check_text(&text, "exported", false);
    // The list in it says what the library is called here, and nothing of the save or the folder.
    let len = u32::from_le_bytes(zip[18..22].try_into().expect("four")) as usize;
    let list = String::from_utf8_lossy(&zip[42..42 + len]).replace(FILE, "");
    leaks.check_text(&list, "the list in it", false);
    let path = dir.file(&format!("{FILE}.zip"), &zip);
    let mut b = App::new([1280, 1400]);
    b.w.ctx.enable_accesskit();
    b.open(&path);
    b.says("Your library is back: 1 save and 1 ghost.");
    leaks.check(&b, "imported", false);
    b.app.desk.notices.clear();
    b.open(&dir.file(&format!("{FILE} 2.zip"), &zip[..zip.len() / 2]));
    leaks.check(&b, "half of it", false);
}

/// With the game: it is only in the file if that is wanted, opens where it comes back, and says which race a ghost fits.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_game_goes_with_it_only_if_it_is_to() {
    let dir = Folder::new("game");
    let mut a = App::new([1280, 1400]);
    a.open(&rom_path());
    let medal = {
        let path = "ghosts/des/easy/1/gold.bin";
        let rom = rom();
        rom.with_views(|_, vfs| vfs.read_path(path).expect("reads").into_owned())
            .expect("its files")
    };
    a.open(&dir.file("Mine.bin", &medal));
    a.open(&dir.file("made up.bin", &ghost(Drive::Circle, 300)));
    a.library();
    a.says("fits Desert B2 · ");
    a.says("fits none of the game's races");
    let without = a.export(&[]);
    assert!(without.len() < 2 << 20);
    let with = a.export(&["The game, too (32 MB)"]);
    assert!(with.len() > 32 << 20);

    let mut b = App::new([1280, 1400]);
    b.open(&dir.file("without.zip", &without));
    b.says("Your library is back: 2 ghosts.");
    assert!(b.app.desk.game.is_none() && !b.is_kept());
    b.open(&dir.file("with.zip", &with));
    b.says("Added from the library: the game.");
    assert!(b.app.desk.game.is_some() && b.is_kept());
    b.library();
    b.says("fits Desert B2 · ");

    // Where nothing is kept it opens as well.
    let memory = Memory::default();
    memory.0.lock().expect("the memory").always = Some(Trouble::Refused);
    let mut b = App::with([390, 900], Box::new(memory));
    b.open(&dir.file("with.zip", &with));
    b.says("Out of the library: the game and 2 ghosts.");
    assert!(b.app.desk.game.is_some());
}
