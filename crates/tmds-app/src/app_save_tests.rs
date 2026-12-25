//! The whole app with made-up saves: a save before and after the ROM, wrong files, a phone's width, and the marker test of
//! `docs/formats/save.md` §8 over everything the app paints and logs. Tests with the ROM are ignored by default and fail, never
//! pass, without `TMDS_ROM`. Names are compared with `assert!`, which does not print them.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::*;
use crate::data_source::LoadedFile;
use crate::library::pages;
use crate::library::store::{Memory, Store};
use crate::model_view::synth;
use crate::rom_source::RomSource;
use crate::test_saves::{
    AFTERWARDS, AUTHOR, HIDDEN, Image, Packed, Search, TRACK, desmume_footer, flip, marked, name,
};
use crate::test_ui::{Files, Window};

/// Opening, keeping, forgetting: the library in the whole app.
#[path = "library/flow_tests.rs"]
pub(super) mod flow_tests;
/// Programs that join it.
#[path = "joined_tests.rs"]
mod joined_tests;
/// One ghost in the library and on its track.
#[path = "library/on_track_tests.rs"]
pub(super) mod on_track_tests;
/// The tries of trainings.
#[path = "library/pack_tests.rs"]
mod pack_tests;
/// Phones and small tablets.
#[path = "app_phone_tests.rs"]
mod phone_tests;
/// Home, and the ways from there.
#[path = "places_tests.rs"]
mod places_tests;
/// Exporting and importing it, and ghosts in it.
#[path = "library/share_tests.rs"]
mod share_tests;

// --- what is logged -----------------------------------------------------------------------------------------

/// Of the whole process, as files are read on worker threads: what tests beside this one log is looked at, too.
static LOGGING: AtomicBool = AtomicBool::new(false);
static LOGGED: Mutex<String> = Mutex::new(String::new());

struct Capture;

impl log::Log for Capture {
    fn enabled(&self, m: &log::Metadata<'_>) -> bool {
        // The GPU's own chatter, of tests that draw, knows nothing of files.
        let gpu = ["wgpu", "naga"].iter().any(|t| m.target().starts_with(t));
        LOGGING.load(Ordering::Relaxed) && !gpu
    }
    fn log(&self, r: &log::Record<'_>) {
        if self.enabled(r.metadata()) {
            let line = format!("{}: {}\n", r.target(), r.args());
            LOGGED.lock().expect("the log").push_str(&line);
        }
    }
    fn flush(&self) {}
}

/// Everything the process logs from now on. What the app writes to the terminal it logs too ([`say`]).
fn start_logging() {
    static LOGGER: Capture = Capture;
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Trace);
    }
    LOGGING.store(true, Ordering::Relaxed);
}

fn logged() -> String {
    LOGGED.lock().expect("the log").clone()
}

// --- the app without a window -------------------------------------------------------------------------------

struct App {
    app: TmdsApp,
    w: Window,
    /// These tests are about what is behind Home, so a game that opens is followed by *Go on*. Not for those of Home itself.
    stays_home: bool,
}

impl App {
    /// Removes a save from the library and the window, as its button does.
    fn bin_save(&mut self, id: u32) {
        self.app.remove(&pages::Thing::Save(id));
        self.load();
    }

    /// With an empty library of its own.
    fn new(size: [u32; 2]) -> Self {
        Self::with(size, Box::new(Memory::default()))
    }

    fn with(size: [u32; 2], store: Box<dyn Store>) -> Self {
        Self::on(None, size, store)
    }

    /// With a graphics card there is a picture: only then does a race begin for a person.
    fn on(gpu: Option<&crate::test_gpu::Gpu>, size: [u32; 2], store: Box<dyn Store>) -> Self {
        let w = Window::new(gpu, size);
        let mut cc = eframe::CreationContext::_new_kittest(w.ctx.clone());
        cc.wgpu_render_state.clone_from(&w.render_state);
        Self {
            app: TmdsApp::new(&cc, Library::new(store)),
            w,
            stays_home: false,
        }
    }

    fn game(&mut self) {
        self.app.show_game(Rc::new(rom()));
        self.app.desk.page = Page::Views;
    }

    /// The browser of the single file, or of the game.
    fn files(&mut self) -> &mut crate::files::Files {
        match &mut self.app.desk.single {
            Some(s) => &mut s.files,
            None => self.app.files.as_mut().expect("files"),
        }
    }

    fn save(&self) -> Option<Rc<tmds_core::save::SaveFile>> {
        self.app.desk.saves.last().map(|s| Rc::clone(&s.save))
    }

    fn is_idle(&self) -> bool {
        !self.app.loader.is_busy() && self.app.desk.waiting.is_empty() && self.app.is_settled()
    }

    fn frames(&mut self, n: usize) {
        let app = &mut self.app;
        for _ in 0..n {
            self.w.frame(Vec::new(), |ui| {
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
            });
        }
    }

    /// Nobody can say yes to a question about what is deleted for good before half a second has gone by.
    fn until_it_can_be(&mut self, clicked: &str) {
        let yes = [
            "Delete it for good",
            "Delete them for good",
            "Yes, forget everything",
        ];
        if yes.contains(&clicked) {
            self.frames(35);
        }
    }

    fn click(&mut self, text: &str) {
        self.until_it_can_be(text);
        let app = &mut self.app;
        self.w.click(text, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    /// Until nothing is being loaded any more.
    fn load(&mut self) {
        for i in 0.. {
            self.frames(1);
            if self.is_idle() {
                break;
            }
            assert!(i < 60_000, "never loads");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        self.goes_on();
        self.frames(3);
    }

    /// By the bar to one of its places, or to a part of the game, wherever the bar is: on a phone first out of what is open, and by *More*.
    fn visit(&mut self, name: &str) {
        let inside = [
            "Blocks",
            "Cars",
            "Pictures",
            "Sounds",
            "Texts",
            "Game files",
        ];
        if inside.contains(&name) {
            self.visit("Explore the game");
        }
        for _ in 0..4 {
            let is_there = |w: &Window, name: &str| w.places.iter().any(|(t, _)| t == name);
            let is_on_a_phone = crate::phone::held(&self.w.ctx) != crate::phone::Held::No;
            let is_in_it = self.app.desk.page == Page::Views && self.app.leads_back().is_some();
            if is_in_it && is_on_a_phone {
                let behind = self.app.name_behind();
                self.goes_back(&behind);
            } else if is_there(&self.w, name) {
                return self.press(name);
            } else if self.app.desk.page == Page::More || inside.contains(&name) {
                // Further down, in a low window.
                let app = &mut self.app;
                self.w.scroll_until(name, |ui| {
                    eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
                });
            } else {
                self.press("More");
            }
            self.frames(2);
        }
        panic!("no way to {name}:\n{}", self.w.text);
    }

    /// The button at the top left, which says where it leads.
    fn goes_back(&mut self, to: &str) {
        self.press(&format!("    {to}"));
        self.frames(1);
    }

    /// One of the views by its title: that of the tracks has no button of its own, since it is behind each track.
    fn shows(&mut self, title: &str) {
        match title {
            flow::FIRST_VIEW => self.opens_the_track(),
            part => self.visit(part),
        }
    }

    /// To what was open last.
    fn opens_the_track(&mut self) {
        self.app.explore(flow::FIRST_VIEW);
        self.frames(2);
    }

    fn goes_on(&mut self) {
        let desk = &mut self.app.desk;
        if desk.page == Page::Home && desk.game.is_some() && !self.stays_home {
            desk.page = Page::Views;
        }
    }

    fn open(&mut self, path: &Path) {
        self.app.loader.load_path(&self.w.ctx, path.to_owned());
        self.load();
    }

    /// Through the window's own drop.
    fn drop_files(&mut self, paths: &[PathBuf]) {
        let handle = |p: &PathBuf| Arc::new(Dropped(p.clone())) as egui::DroppedFileHandle;
        self.w.dropped = paths.iter().map(handle).collect();
        self.frames(1);
        self.load();
    }

    /// As from the file dialog.
    fn pick(&mut self, path: &Path) {
        self.app.loader.picked(&self.w.ctx, path.to_owned());
        self.load();
    }

    /// In a different way each time.
    fn open_somehow(&mut self, n: usize, path: &Path) {
        match n % 3 {
            0 => self.open(path),
            1 => self.drop_files(&[path.to_owned()]),
            _ => self.pick(path),
        }
    }

    /// The same, or it is said after the one that is on the screen: a phone has room for one message.
    fn tells(&self, text: &str) {
        let mut all = self.app.desk.notices.iter();
        let waits = all.any(|n| n.text.contains(text));
        assert!(
            waits || self.w.text.contains(text),
            "{text}\n{}",
            self.w.text
        );
    }

    fn says(&self, text: &str) {
        assert!(self.w.text.contains(text), "{text}\n{}", self.w.text);
    }

    fn view(&self) -> &str {
        assert_eq!(self.app.desk.page, Page::Views);
        let v = self.app.mode.and_then(|i| self.app.source_views.get(i));
        v.map_or(flow::FILES_VIEW, |v| v.title())
    }
}

/// What egui hands over for a file that is dropped on the window.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        panic!("read whole, whatever its size")
    }
}

/// A folder of its own, which is removed again.
struct Folder(PathBuf);

impl Folder {
    fn new(label: &str) -> Self {
        // Never another test's, which would remove it.
        static ALL: AtomicUsize = AtomicUsize::new(0);
        let n = ALL.fetch_add(1, Ordering::Relaxed);
        let name = format!("{FOLDER}_{label}_{}_{n}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).expect("writes");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn rom_path() -> PathBuf {
    match std::env::var_os("TMDS_ROM") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => panic!("TMDS_ROM is not set: this test needs the ROM; see docs/development.md"),
    }
}

fn rom() -> RomSource {
    let bytes = std::fs::read(rom_path()).expect("reading TMDS_ROM");
    let sha1 = tmds_core::rom::sha1_hex(&bytes);
    RomSource::try_new(LoadedFile::new("rom.nds".into(), bytes, sha1))
        .map_err(|(_, reason)| reason)
        .expect("the supported ROM opens")
}

fn one_track(text: &str) -> Vec<u8> {
    let mut i = Image::default();
    let p = Packed {
        track_name: name(text),
        // Blocks that the ROM's Stadium has as well.
        pieces: Vec::new(),
        times: [0; 4],
        ..Packed::race()
    };
    i.save(5, &p.pack());
    i.build()
}

// --- without the ROM ----------------------------------------------------------------------------------------

#[test]
fn a_save_without_a_rom_asks_for_the_rom() {
    let dir = Folder::new("first");
    let save = dir.file("my.sav", &one_track("FIRST"));
    for size in [[1280, 800], [390, 700]] {
        let mut a = App::new(size);
        a.open(&save);
        assert!(a.save().is_some());
        let page = [
            "Now add your game",
            "Your tracks are built from the blocks",
            "Add your game…",
        ];
        for said in page {
            assert!(a.w.find(said).is_some(), "{size:?}: {said}\n{}", a.w.text);
        }
        // The names wait for the place where the game's own tracks are.
        assert!(!a.w.text.contains("FIRST"));
        // No file that is refused takes its page away, least of all a wrong ROM.
        for (name, bytes, why) in [
            ("notes.txt", &b"some notes"[..], "can't open this file"),
            ("other.nds", &[7; 4000], "isn't the right game file"),
            ("fake.nsbmd", b"some notes", "can't open this file"),
        ] {
            a.open(&dir.file(name, bytes));
            a.says(why);
            for said in page {
                assert!(
                    a.w.find(said).is_some(),
                    "{size:?} {name}: {said}\n{}",
                    a.w.text
                );
            }
            assert!(a.app.desk.single.is_none() && a.app.desk.game.is_none());
            a.app.desk.notices.clear();
        }
        // A single file of the game is shown on top of it, with a way back.
        a.open(&dir.file("one.nsbmd", &synth::Spec::new(1).build()));
        assert!(a.app.desk.single.is_some() && a.w.find("Now add your game").is_none());
        a.goes_back("Your save");
        a.frames(1);
        assert!(a.w.find("Now add your game").is_some());
        // Both are in the library. The save is kept, the file is only open.
        a.app.desk.notices.clear();
        a.visit("Library");
        for button in ["Close", "Move to the bin"] {
            a.click(button);
            a.load();
        }
        assert!(a.save().is_none() && a.app.desk.single.is_none());
        // What is in the bin is still there to be put back, or deleted.
        assert!(a.w.find("Open the bin").is_some());
        a.click("Delete for good…");
        a.frames(2);
        a.click("Delete it for good");
        a.load();
        a.says("TrackMania DS toolkit");
        assert!(a.w.find("Library").is_none(), "as for a new visitor");
    }
}

/// A pack with the tries of a training: without the game it is said what is missing, and what is damaged is refused in words.
#[test]
fn a_training_waits_for_the_game() {
    use tmds_session::made_up;
    let dir = Folder::new("training");
    let pack = made_up::pack_file(&made_up::ground(), 12);
    for size in [[1280, 800], [390, 700]] {
        let mut a = App::new(size);
        a.open(&dir.file("night.ghostpack", &pack));
        a.says("This training has 12 tries. Add your game to watch them.");
        assert!(!a.w.text.contains("night"));
        // It is known by what is in it.
        a.app.desk.notices.clear();
        a.open(&dir.file("renamed.bin", &pack));
        a.says("This training has 12 tries.");
        a.app.desk.notices.clear();
        a.open(&dir.file("half.ghostpack", &pack[..pack.len() / 2]));
        assert!(!a.w.text.contains("This training has"), "{}", a.w.text);
        assert_eq!(a.app.desk.notices.len(), 1, "it is said why");
        a.open(&dir.file("notes.ghostpack", b"some notes"));
        a.says("This is not a ghost pack.");
    }
}

/// With nothing else open a file of no use is refused, too, and the reason can be read at any width.
#[test]
fn files_of_no_use_are_refused_with_nothing_open() {
    let dir = Folder::new("wrong");
    for size in [[1280, 800], [390, 700]] {
        for (name, bytes, why) in [
            ("other.nds", &[7; 4000][..], "isn't the right game file"),
            ("a.zip", b"PK\x03\x04 somebody/a.sav", "Unpack it first"),
            (
                "letter.txt",
                b"Dear diary",
                "It takes your game, saves and ghosts of it,",
            ),
        ] {
            let mut a = App::new(size);
            a.open(&dir.file(name, bytes));
            assert!(a.app.desk.single.is_none(), "{name}: it is shown");
            assert!(a.w.find(why).is_some(), "{size:?} {name}\n{}", a.w.text);
            for hidden in ["somebody", "diary", name] {
                assert!(!a.w.text.contains(hidden), "{size:?}: {hidden}");
            }
        }
    }
}

/// A file that cannot be read is said and printed, without its name.
#[test]
fn a_file_that_cannot_be_read_is_said_and_printed() {
    start_logging();
    let dir = Folder::new("missing");
    let args = [
        dir.0.join("typo.nds"),
        dir.file("my.sav", &one_track("FIRST")),
    ];
    let args = args.map(PathBuf::into_os_string).into_iter();
    let options = ["--view", "Tracks"].map(Into::into);
    let (first, startup) = Startup::from_args(args.chain(options)).expect("arguments");
    let mut a = App::new([1280, 800]);
    a.app = a.app.with_initial_file(&a.w.ctx, first, startup);
    a.load();
    a.says("The file cannot be read: ");
    a.says("Your save is here");
    a.says("--view: no ROM is open");
    assert!(!a.w.text.contains("typo"));
    assert!(logged().contains("The file cannot be read: ") && !logged().contains("typo"));
}

/// Several saves are open side by side. One that was closed does not come back by a read that had begun before, and nothing does after
/// everything has been forgotten.
#[test]
fn outdated_saves_are_left_out() {
    let dir = Folder::new("outdated");
    let saves = [("a.sav", 1), ("b.sav", 2)].map(|(file, tracks)| {
        let mut i = Image::default();
        for slot in 0..tracks {
            let p = Packed {
                track_name: name(&format!("{tracks} {slot}")),
                ..Packed::race()
            };
            i.save(slot, &p.pack());
        }
        dir.file(file, &i.build())
    });
    let open = |a: &App| -> Vec<String> {
        let saves = a.app.desk.saves.iter();
        saves
            .map(|s| format!("{} {}", s.name, s.save.used_slots().count()))
            .collect()
    };
    let mut a = App::new([1280, 800]);
    a.drop_files(&saves);
    assert_eq!(open(&a), ["a 1", "b 2"]);
    // The same file again is not another save.
    a.open(&saves[0]);
    a.says("You already have this file.");
    assert_eq!(open(&a), ["a 1", "b 2"]);
    // One is closed while both are on their way.
    for s in &saves {
        a.app.loader.load_path(&a.w.ctx, s.clone());
    }
    a.bin_save(1);
    assert_eq!(open(&a), ["b 2"]);
    // Asked for after that, it opens; and as it comes out of the recycle bin, it is where it was.
    a.open(&saves[0]);
    assert_eq!(open(&a), ["a 1", "b 2"]);
    // Everything is forgotten while they are on their way once more.
    a.app.desk.library.clear();
    for s in &saves {
        a.app.loader.load_path(&a.w.ctx, s.clone());
    }
    a.load();
    assert_eq!(open(&a), [""; 0]);
    a.says("Everything is forgotten.");
    a.open(&saves[1]);
    assert_eq!(open(&a), ["b 2"]);
}

#[test]
fn there_is_a_limit_to_open_saves() {
    let dir = Folder::new("limit");
    let mut a = App::new([1280, 800]);
    for n in 0..21 {
        let mut i = Image::default();
        i.save(n, &Packed::race().pack());
        a.open(&dir.file(&format!("TrackMania {n}.sav"), &i.build()));
        assert_eq!(a.app.desk.saves.len(), (n + 1).min(20));
    }
    a.says("20 saves are open, and there can't be more.");
    let last = a.app.desk.saves.last().map(|s| s.name.as_str());
    assert_eq!(last, Some("My save 20"));
    a.click("Open the library");
    a.frames(1);
    assert!(a.w.find("Your saves").is_some());
}

/// A read that never ends can be given up at any width; the files behind it open, and it does not come back.
#[test]
fn a_read_that_never_ends_can_be_cancelled() {
    let dir = Folder::new("stuck");
    let save = dir.file("my.sav", &one_track("FIRST"));
    for width in [1280, 390, 320] {
        let mut a = App::new([width, 700]);
        // The longest there is.
        a.app.backend = "BrowserWebGpu".into();
        let stuck = a.app.loader.stuck();
        a.app.loader.load_path(&a.w.ctx, save.clone());
        a.frames(3);
        a.says("Reading the file…");
        assert!(a.save().is_none() && a.app.loader.is_busy());
        a.click("Cancel");
        a.load();
        assert!(a.save().is_some(), "{width}: the next file");
        assert!(a.w.find("Cancel").is_none() && !a.w.text.contains("Reading the file"));
        // It comes after all: a file that would take the place of the page.
        let late = synth::Spec::new(1).build();
        a.app.loader.reply(&a.w.ctx, stuck, Ok(late));
        a.frames(3);
        assert!(
            a.app.desk.single.is_none(),
            "{width}: the one given up opens"
        );
        a.bin_save(1);
        a.pick(&save);
        assert!(a.save().is_some(), "{width}: opened again");
    }
}

/// What was asked for on the command line does not wait for a file that was given up.
#[test]
fn startup_options_are_applied_after_a_cancel() {
    let mut a = App::new([1280, 800]);
    a.app.loader.stuck();
    a.app.startup = Some(Startup {
        view: Some("Tracks".into()),
        ..Startup::default()
    });
    a.frames(3);
    assert!(a.app.startup.is_some());
    a.click("Cancel");
    a.load();
    assert!(a.app.startup.is_none());
    a.says("--view: no ROM is open");
}

#[test]
fn files_beyond_the_fourth_are_counted() {
    let dir = Folder::new("many");
    let mut files: Vec<PathBuf> = (0..5)
        .map(|i| dir.file(&format!("{i}.txt"), b"x"))
        .collect();
    files.push(dir.file("my.sav", &one_track("FIRST")));
    let mut a = App::new([1280, 800]);
    a.drop_files(&files);
    a.says("Only the first 4 of the 6 files were looked at.");
    assert_eq!(
        a.app.desk.notices.len(),
        2,
        "and why the four were not, once"
    );
    assert!(a.save().is_none());
    a.drop_files(&files[3..]);
    assert!(a.save().is_some() && !a.w.text.contains("Only the first"));
}

#[test]
fn a_refused_file_says_why_until_it_is_dismissed() {
    let dir = Folder::new("refused");
    let mut a = App::new([390, 700]);
    a.open(&dir.file("a.sav", &vec![0xFF; 0x10000]));
    a.says("This save can't be opened: this save is empty");
    assert!(a.app.desk.single.is_none(), "its bytes are shown");
    a.click("OK");
    a.frames(1);
    assert!(!a.w.text.contains("can't be opened"));
}

// --- the file browser on a phone -----------------------------------------------------------------------------

const LONG: &str =
    "vfs/a_script_whose_name_is_much_too_long_for_the_width_of_a_phone_and_goes_on.luac";

/// A model, a script and a file of more than one page, as from a ROM.
fn some_files() -> Rc<Files> {
    let script = [
        &tmds_core::lua::HEADER[..],
        &synth::foreign_script("x")[22..],
    ];
    Rc::new(Files::new(vec![
        ("vfs/car.nsbmd", synth::Spec::new(1).with_tex0().build()),
        ("vfs/menu.luac", script.concat()),
        (LONG, script.concat()),
        ("rom/big.bin", vec![0x41; crate::hex_view::PAGE_BYTES + 100]),
    ]))
}

impl App {
    fn sees(&self, text: &str) -> bool {
        self.w.middle_of(text).is_some()
    }

    /// Moves the content sideways that is under `text`.
    fn scroll_sideways(&mut self, text: &str) {
        let at = self.w.find(text).expect("to scroll").center();
        let app = &mut self.app;
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(-4000.0, 0.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [vec![egui::Event::PointerMoved(at)], vec![wheel]] {
            self.w.frame(events, |ui| {
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
            });
        }
        self.frames(60);
    }
}

/// The list and the file take turns, and every button is within reach.
#[test]
fn files_on_a_phone() {
    for size in [[390, 700], [320, 568]] {
        let width = size[0];
        let mut a = App::new(size);
        a.app.show_single(some_files());
        a.frames(3);
        let list = |a: &App| [a.sees("Filter paths"), a.sees("Hex")];
        assert_eq!(
            list(&a),
            [false, true],
            "{width}: the file first\n{}",
            a.w.text
        );
        // The second time it is the one that is open already.
        for (name, tab) in [
            ("menu.luac", "Lua values"),
            ("menu.luac", "Disassembly"),
            ("car.nsbmd", "Model"),
            ("big.bin", "Hex"),
        ] {
            a.click("List");
            assert_eq!(list(&a), [true, false], "{width}: the list\n{}", a.w.text);
            a.click(name);
            a.frames(2);
            assert!(!a.sees("Filter paths") && a.sees(tab), "{width} {name}");
            assert!(a.w.find(name).is_some(), "{width}: says what it is");
        }
        // Closed again without a choice.
        a.click("List");
        a.click("List");
        assert_eq!(list(&a), [false, true]);

        // The hex view's controls, and its lines, which are wider than a phone.
        for said in ["Go to offset:", "Go", "Next >"] {
            assert!(a.sees(said), "{width}: {said}\n{}", a.w.text);
        }
        a.click("Next >");
        a.frames(2);
        assert!(a.w.find("Page 2/2").is_some());
        let line = |a: &App| {
            let mut lines = a.w.text.lines();
            lines.any(|l| l.starts_with("00400000  41 41"))
        };
        assert!(line(&a));

        // Found by its name, and too long: it is in one line and scrolls.
        a.click("List");
        a.files().filter = "much_too".into();
        a.frames(2);
        assert!(a.w.text.contains(LONG) && a.w.find(LONG).is_none());
        a.files().filter = "menu".into();
        a.frames(2);
        a.click("vfs/menu.luac");
        a.frames(2);
        assert!(a.sees("Lua values"));

        // The model's details take the picture's place.
        a.files().select(0);
        a.frames(2);
        let there = |a: &App| [a.sees("Materials"), a.sees("Reset view")];
        assert_eq!(there(&a), [false, true], "{width}:\n{}", a.w.text);
        a.click("Details");
        assert_eq!(there(&a), [true, false], "{width}:\n{}", a.w.text);
        for tab in ["Materials", "Textures"] {
            a.click(tab);
            assert!(
                a.sees("Hex") && a.sees("List") && a.sees("Details"),
                "{tab}"
            );
        }
        a.click("Details");
        assert_eq!(there(&a), [false, true]);
    }
}

/// With the ROM's own files, whose information takes nine lines: everything is within reach, and the picture keeps its room.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_roms_files_on_a_phone() {
    for size in [[390, 700], [320, 568]] {
        let mut a = App::new(size);
        a.game();
        a.app.mode = None;
        let mut seen = 0;
        for (path, tabs) in [
            (
                "vfs/graphics/cars/rally/3/lod0shop.nsbmd",
                &["Model", "Details", "Reset view"][..],
            ),
            (
                "vfs/scripts/config/tracks.luac",
                &["Lua values", "Disassembly"],
            ),
            ("rom/vfs.zip", &["Go", "Next >"]),
        ] {
            let index = a.files().find(path);
            a.files().select(index.expect(path));
            a.frames(4);
            for said in tabs.iter().chain(&["List", "Hex", "Path"]) {
                assert!(a.sees(said), "{size:?} {path}: {said}\n{}", a.w.text);
            }
            // The last button above the content is in the upper two thirds.
            let last = a.w.middle_of(tabs[tabs.len() - 1]).expect("seen");
            assert!(
                last.y < size[1] as f32 * 0.67,
                "{size:?} {path}: {}",
                last.y
            );
            seen += 1;
        }
        assert_eq!(seen, 3);
        a.click("List");
        assert!(a.sees("Filter paths") && a.sees("arm9.bin") && !a.sees("Hex"));
    }
}

/// With room for both nothing has changed, and none of the two is lost when the window changes.
#[test]
fn files_in_a_wide_window() {
    let mut a = App::new([390, 700]);
    a.app.show_single(some_files());
    a.frames(3);
    a.click("List");
    // In this test's window the app has 16 points less.
    for (width, both) in [
        (1280, true),
        (390, false),
        (580, true),
        (570, false),
        (800, true),
    ] {
        a.w.size = [width, 700];
        a.frames(3);
        assert_eq!(a.sees("Filter paths"), both, "{width}\n{}", a.w.text);
        assert_eq!(a.sees("List"), !both, "{width}: no button");
        assert!(a.w.find("car.nsbmd").is_some() && a.sees("Hex"), "{width}");
    }
    // The model's side panel is beside the picture.
    assert!(a.sees("Materials") && !a.sees("Details"));
}

/// A single file has the page to itself, without a list of one; what waits behind it stays within reach.
#[test]
fn a_single_file_on_a_phone() {
    let dir = Folder::new("single");
    let model = dir.file("car.nsbmd", &synth::Spec::new(1).build());
    let save = dir.file("my.sav", &one_track("FIRST"));
    for size in [[390, 700], [320, 568]] {
        let mut a = App::new(size);
        a.open(&save);
        for again in [false, true] {
            a.open(&model);
            for said in [
                "Reset view",
                "Hex",
                "a single model",
                "    Your save",
                "Library",
            ] {
                assert!(a.sees(said), "{size:?}: {said}\n{}", a.w.text);
            }
            assert!(!a.sees("List") && !a.sees("Filter paths"));
            // What it is comes first; its size and its hash are beside its bytes.
            assert!(!a.sees("SHA-1"));
            a.click("Hex");
            a.frames(2);
            // Those lines scroll by themselves: the hash is wider than the smallest phone, and the rest stays where it is.
            let (hash, tab) = (a.w.find("SHA-1"), a.w.middle_of("Hex"));
            assert!(hash.is_some() && tab.is_some());
            if again && size[0] == 320 {
                a.scroll_sideways("SHA-1");
                assert_ne!(a.w.find("SHA-1"), hash, "scrolls");
                assert_eq!(a.w.middle_of("Hex"), tab);
            }
            a.click("Model");
            a.frames(2);
            a.goes_back("Your save");
            a.frames(2);
            assert!(a.w.find("Now add your game").is_some() && !a.sees("Hex"));
        }
        // It is still open, and can be looked at again.
        a.visit("Library");
        // The list is below what can be done here: on a phone somebody scrolls to it.
        let size = a.w.size;
        a.w.size[1] = 1000;
        a.frames(2);
        assert!(a.sees("car.nsbmd") && a.w.text.contains("not stored"));
        a.click("Open");
        a.w.size = size;
        a.frames(2);
        assert!(a.sees("Reset view"));
        a.goes_back("Library");
        a.w.size[1] = 1000;
        a.frames(2);
        assert!(a.sees("Single files"));
    }
}

// --- the marker test ----------------------------------------------------------------------------------------

/// The folder the files are in. Like the words in the save ([`HIDDEN`]) it is made of letters that no text of the app has in this
/// order.
const FOLDER: &str = "FDQIXUVAJE";
/// In the name of every file.
const FILE: &str = "GQOXIZUJEW";

/// Looks for pieces of all words: those of [`HIDDEN`], the folder, then the two names that may be painted.
struct Leaks {
    search: Search,
    /// How much of the log has been looked at.
    read: usize,
    /// How often something was copied.
    copies: usize,
    /// What was looked at last, by how it came out: most frames repeat it.
    last: [String; 3],
}

impl Leaks {
    fn new() -> Self {
        let words = HIDDEN.iter().map(|h| h.1);
        let words: Vec<&str> = words.chain([FOLDER, FILE, TRACK, AUTHOR]).collect();
        start_logging();
        Self {
            search: Search::new(&words),
            read: logged().len(),
            copies: 0,
            last: Default::default(),
        }
    }

    /// `names`: the two names may be there.
    fn check_text(&self, text: &str, what: &str, names: bool) {
        for k in self.search.find(text) {
            let place = match k.checked_sub(HIDDEN.len()) {
                None => HIDDEN[k].0,
                Some(0) => "the folder",
                Some(1) => "the file's name",
                Some(_) if names => continue,
                Some(_) => "a name",
            };
            panic!("{what}: {place}");
        }
    }

    /// Everything painted now, and what has been logged since the last time. `names`: the two names may be painted.
    fn check(&mut self, a: &App, what: &str, names: bool) {
        let texts = [
            (a.w.text.as_str(), "painted"),
            (&a.w.spoken, "told to screen readers"),
            (a.w.copied.as_deref().unwrap_or(""), "copied"),
        ];
        for (k, (text, how)) in texts.into_iter().enumerate() {
            // With another right to show names the same text is another matter.
            let now = format!("{names} {text}");
            if self.last[k] != now {
                self.check_text(text, &format!("{what}, {how}"), names);
                self.last[k] = now;
            }
        }
        let log = logged();
        self.check_text(&log[self.read..], &format!("{what}, logged"), false);
        self.read = log.len();
    }

    /// Moves the pointer over the window so that hover texts show, and checks them; then marks what can be marked, and copies it.
    fn hover_everywhere(&mut self, a: &mut App, what: &str, names: bool) {
        a.w.ctx
            .all_styles_mut(|s| s.interaction.tooltip_delay = 0.0);
        let places: Vec<egui::Pos2> = a.w.places.iter().map(|(_, r)| r.center()).collect();
        for at in places {
            let app = &mut a.app;
            for events in [vec![egui::Event::PointerMoved(at)], vec![], vec![]] {
                a.w.frame(events, |ui| {
                    eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
                });
            }
            self.check(a, what, names);
        }
        let [w, h] = a.w.size.map(|v| v as f32);
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // From a text of the details, or of the page, to the lower edge.
        let from = ["Type", "Now add your game", "TrackMania DS toolkit"];
        let Some(from) = from.iter().find_map(|t| a.w.find(t)) else {
            return;
        };
        let (from, to) = (from.left_center(), egui::pos2(w - 20.0, h - 60.0));
        let app = &mut a.app;
        for events in [
            vec![egui::Event::PointerMoved(from), press(from, true)],
            vec![egui::Event::PointerMoved(to)],
            vec![egui::Event::Copy],
            vec![press(to, false)],
        ] {
            a.w.frame(events, |ui| {
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
            });
        }
        self.copies += usize::from(a.w.copied.is_some());
        self.check(a, what, names);
        a.w.copied = None;
    }
}

/// The save with a word in every place ([`marked`]) in every condition, with the file names it may come under.
fn conditions(base: &Packed) -> Vec<(&'static str, Vec<u8>)> {
    let good = marked(base);
    let flipped = |at: &[usize]| {
        let mut b = good.clone();
        at.iter().for_each(|&at| flip(&mut b, at));
        b
    };
    let tables = [
        0x20,
        0x70,
        0x100 + 5,
        0x410,
        0x470,
        0x500 + 5,
        0x800 + 5,
        0x860,
        0x900 + 5,
        0xC10,
    ];
    let ruined = flipped(&tables);
    let mut footer = good.clone();
    footer.extend(desmume_footer(0x10000, 0));
    let mut padded = good.clone();
    padded.resize(0x80000, 0xFF);
    padded[0x70000..0x7000A].copy_from_slice(AFTERWARDS.as_bytes());
    let private = format!("{AFTERWARDS} is my secret, {}", HIDDEN[0].1).into_bytes();
    let mut shifted = b"some header 1234".to_vec();
    shifted.extend(&good);
    vec![
        ("good.sav", good.clone()),
        ("renamed.nds", good.clone()),
        ("profile.sav", flipped(&tables[..1])),
        ("list.sav", flipped(&tables[9..])),
        ("cut.sav", good[..0x5000].to_vec()),
        ("shortest.sav", good[..0xC10].to_vec()),
        ("emulator.dsv", footer),
        ("cartridge.sav", padded),
        ("ruined.sav", ruined.clone()),
        ("ruined.nds", ruined.clone()),
        ("ruined.bin", ruined.clone()),
        ("ruined and cut", ruined[..0x4321].to_vec()),
        ("shifted.bin", shifted),
        // Far behind other data, as in an emulator's state; a piece of one; packed without squeezing, with folders.
        ("state.ds0", [vec![0; 0x30000], good.clone()].concat()),
        ("piece.bin", good[1..0x280].to_vec()),
        ("packed.zip", zip(&good)),
        // What is none of our business.
        ("letter.txt", private.clone()),
        ("letter.nsbmd", private.clone()),
        ("letter.luac", private.clone()),
        ("begins as one.nsbmd", [&b"BMD0"[..], &private].concat()),
        ("another program's.luac", synth::foreign_script(AFTERWARDS)),
        ("other game.nds", [private, vec![1; 0x4000]].concat()),
    ]
}

/// A zip file with one stored entry, in a folder with a personal name.
fn zip(bytes: &[u8]) -> Vec<u8> {
    let name = format!("{AFTERWARDS}/{}.sav", HIDDEN[1].1);
    let len = (bytes.len() as u32).to_le_bytes();
    let mut out = b"PK\x03\x04\x14\0\0\0\0\0\0\0\0\0\0\0\0\0".to_vec();
    out.extend([len, len].concat());
    out.extend((name.len() as u16).to_le_bytes());
    out.extend([0, 0]);
    out.extend(name.as_bytes());
    out.extend(bytes);
    out
}

/// A file that is too large, which takes no room on the disk.
fn huge(dir: &Folder) -> PathBuf {
    let path = dir.0.join(format!("{FILE} huge.sav"));
    let file = std::fs::File::create(&path).expect("a file");
    file.set_len(crate::loader::MAX_FILE_LEN + 1)
        .expect("its length");
    path
}

/// Paths given where something else is expected: no message repeats them.
fn mixed_up_arguments(path: &Path) -> Vec<String> {
    let path = path.to_str().expect("text");
    let joined = format!("--select={path}");
    let mut said = Vec::new();
    for args in [
        &["rom.nds", "a.sav", path][..],
        &["rom.nds", "--tab", path],
        &[
            "rom.nds", "--time", path, "--view", "Tracks", "--select", "x",
        ],
        &["rom.nds", "--select", path],
        &["--tab", path],
        &["rom.nds", &joined],
    ] {
        let parsed = Startup::from_args(args.iter().map(std::ffi::OsString::from));
        said.push(parsed.expect_err("mixed up"));
    }
    said
}

#[test]
fn nothing_personal_is_shown_or_logged_without_a_rom() {
    let mut leaks = Leaks::new();
    let dir = Folder::new("markers");
    let mut refused = 0;
    let all = conditions(&Packed::race());
    assert_eq!(all.len(), 22);
    for (n, (file, bytes)) in all.into_iter().enumerate() {
        let path = dir.file(&format!("{FILE} {file}"), &bytes);
        let mut a = App::new([1280, 900]);
        a.w.ctx.enable_accesskit();
        a.open_somehow(n, &path);
        assert!(!a.w.spoken.is_empty(), "nothing for screen readers");
        leaks.check(&a, file, false);
        assert!(a.app.desk.single.is_none(), "{file}: its bytes are shown");
        refused += usize::from(a.save().is_none());
        leaks.hover_everywhere(&mut a, file, false);
    }
    assert_eq!(refused, 14);
    assert!(leaks.copies >= 20, "{}", leaks.copies);
    // A file that is not there, a folder, and one that is too large.
    for (n, path) in [dir.0.join(format!("{FILE}.sav")), dir.0.clone(), huge(&dir)]
        .iter()
        .enumerate()
    {
        for way in 0..3 {
            let mut a = App::new([1280, 900]);
            a.open_somehow(way, path);
            a.says("The file cannot be read: ");
            assert_eq!(a.w.text.contains("larger than 64 MiB"), n == 2);
            leaks.check(&a, "a file that cannot be read", false);
        }
    }
    for said in mixed_up_arguments(&dir.0.join("my.sav")) {
        leaks.check_text(&said, "a usage error", false);
        assert!(!said.is_empty());
    }
    assert!(logged().contains("opened a save"), "the log is captured");
    // The search does find a piece, here cut out of the middle.
    let found = |t: &str| !leaks.search.find(t).is_empty();
    assert!(found(&format!("by {}...", &HIDDEN[0].1[3..7])) && !found("by nobody"));
    // A node's number can look like one. It is not looked at, and the text beside it is.
    let spoken = |text| crate::test_ui::without_numbers(&format!("(#8947161662556698905, {text})"));
    assert!(found("#8947161662556698905") && !found(&spoken("nobody")));
    assert!(found(&spoken(HIDDEN[0].1)));
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn nothing_personal_is_shown_or_logged_with_the_rom() {
    let mut leaks = Leaks::new();
    let dir = Folder::new("rom");
    let mut a = App::new([1280, 1600]);
    a.game();
    a.frames(3);
    // Blocks of the ROM, so that the tracks are drawn: every Stadium race has them.
    let base = Packed {
        pieces: vec![[4, 0, 5, 0, 5], [7, 0, 5, 0, 9]],
        ..Packed::race()
    };
    let (mut opened, mut slots, mut drawn) = (0, 0, 0);
    a.w.ctx.enable_accesskit();
    for (n, (file, bytes)) in conditions(&base).into_iter().enumerate() {
        let path = dir.file(&format!("{FILE} {file}"), &bytes);
        for id in 1..=a.app.desk.saves.last().map_or(0, |s| s.id) {
            a.bin_save(id);
        }
        a.app.desk.notices.clear();
        a.open_somehow(n, &path);
        leaks.check(&a, file, true);
        assert!(!a.app.source_views.is_empty(), "{file}: the ROM is gone");
        let Some(save) = a.save() else {
            let whys = [
                "can't open this file",
                "can't be opened",
                "right game file",
                "packed",
            ];
            assert!(whys.iter().any(|w| a.w.text.contains(w)), "{file}");
            continue;
        };
        opened += 1;
        assert_eq!(a.view(), "Tracks");
        leaks.hover_everywhere(&mut a, file, true);
        for n in 0..=60 {
            let used = save.used_slots().any(|s| s.number == n);
            if !used && n % 10 != 3 {
                continue;
            }
            let i = a.app.mode.expect("Tracks");
            let got = a.app.source_views[i].select(&format!("save/{n}"));
            drawn += usize::from(got.is_ok());
            slots += usize::from(used);
            if let Err(e) = got {
                leaks.check_text(&e, file, false);
            }
            // The hover texts of one save's slots stand for the others': they are made the same way.
            a.frames(2);
            if used && file == "good.sav" {
                leaks.hover_everywhere(&mut a, file, true);
            }
            a.w.ctx.memory_mut(|m| m.set_everything_is_visible(true));
            a.frames(3);
            leaks.check(&a, file, true);
            a.w.ctx.memory_mut(|m| m.set_everything_is_visible(false));
        }
        // No other view knows of it.
        let others = (0..a.app.source_views.len()).filter(|i| Some(*i) != a.app.mode);
        for mode in others.map(Some).chain([None]).collect::<Vec<_>>() {
            a.app.mode = mode;
            a.frames(3);
            leaks.check(&a, file, false);
        }
    }
    println!("{opened} saves, {slots} slots, {drawn} drawn");
    assert!(
        opened == 8 && slots > 30 && drawn > 15,
        "{opened} {slots} {drawn}"
    );
    // The options with a path in place of a name.
    let path = dir.0.join("my.sav").to_str().expect("text").to_owned();
    for startup in [
        Startup {
            view: Some(path.clone()),
            ..Startup::default()
        },
        Startup {
            open: Some(path.clone()),
            ..Startup::default()
        },
        Startup {
            view: Some("Tracks".into()),
            select: Some(path.clone()),
            ..Startup::default()
        },
        Startup {
            view: Some("Blocks".into()),
            select: Some(path.clone()),
            ..Startup::default()
        },
        Startup {
            view: Some("Cars".into()),
            select: Some(path.clone()),
            ..Startup::default()
        },
        Startup {
            view: Some("Tracks".into()),
            select: Some(format!("save/{path}")),
            ..Startup::default()
        },
        Startup {
            view: Some("Tracks".into()),
            select: Some("sta/easy/0".into()),
            ghosts: Some(path.clone()),
            ..Startup::default()
        },
    ] {
        a.app.apply_startup(&startup);
        assert!(a.app.error.is_some());
        a.frames(2);
        leaks.check(&a, "mixed up options", true);
    }
}

/// Whoever looks at a changed block adds the game to see the original beside it, and is not taken away from it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_3d_model_stays_in_sight_when_the_game_comes() {
    let dir = Folder::new("model");
    let mut a = App::new([1280, 800]);
    a.open(&dir.file("mine.glb", &crate::model_view::made_up_glb()));
    a.says("Saved from the game");
    assert!(a.app.desk.page == Page::Single);
    a.open(&rom_path());
    assert!(a.app.desk.game.is_some() && a.app.desk.page == Page::Single);
    a.says("Saved from the game");
    // Any other single file makes room for the tracks, as before.
    let mut a = App::new([1280, 800]);
    a.open(&dir.file("a.nsbmd", &synth::Spec::new(1).with_tex0().build()));
    assert!(a.app.desk.page == Page::Single);
    a.open(&rom_path());
    assert_eq!(a.view(), "Tracks");
}

/// From the page of a changed block to the first track that has it, and back.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_changed_block_goes_opens_the_track() {
    let dir = Folder::new("block");
    let t = crate::model_view::glb_view_tests::thing(&rom(), "sta/0x07");
    let file = t.write(tmds_models::Light::Game, t.first_look());
    let file = dir.file("mine.glb", &file.expect("saved").bytes);
    let mut a = App::new([1280, 800]);
    a.open(&rom_path());
    a.open(&file);
    assert!(a.app.desk.page == Page::Single);
    a.click("Show it on the track");
    assert!(a.app.desk.page == Page::Views);
    assert_eq!(a.view(), "Tracks");
    a.frames(4);
    a.says("Your block is here once.");
    a.click("Take it away");
    a.frames(2);
    assert!(!a.w.text.contains("Your block"), "{}", a.w.text);
}

// --- with the ROM -------------------------------------------------------------------------------------------

/// The command line's two files in either order, through the real loader; then other files, and another save.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_rom_and_a_save_open_together_in_any_order() {
    let dir = Folder::new("together");
    let save = dir.file("my.sav", &one_track("FIRST"));
    for files in [[rom_path(), save.clone()], [save.clone(), rom_path()]] {
        let args = files.map(PathBuf::into_os_string).into_iter();
        let options = ["--view", "Tracks", "--select", "save/5"].map(Into::into);
        let (first, startup) = Startup::from_args(args.chain(options)).expect("arguments");
        let mut a = App::new([1280, 1000]);
        a.app = a.app.with_initial_file(&a.w.ctx, first, startup);
        a.load();
        assert_eq!((a.view(), a.app.error.as_deref()), ("Tracks", None));
        a.says("FIRST");
        a.says("What it still needs");
        a.says("It has no blocks yet.");

        // Files that are of no use leave everything as it is.
        for (name, bytes, why) in [
            (
                "notes.txt",
                &b"some notes"[..],
                "It takes your game, saves and ghosts of it,",
            ),
            ("other.sav", b"another game", "not a save of TrackMania DS"),
            ("other.nds", &[7; 4000], "isn't the right game file"),
        ] {
            a.open(&dir.file(name, bytes));
            a.says(why);
            a.says("FIRST");
            assert_eq!(a.view(), "Tracks");
        }
        // Another save is listed beside it, also from another view.
        a.visit("Cars");
        a.open(&dir.file("new.sav", &one_track("SECOND")));
        assert_eq!(a.view(), "Tracks");
        for said in ["my", "FIRST", "new", "SECOND"] {
            assert!(a.sees(said) || a.w.find(said).is_some(), "{said}");
        }
        // The game again, now by hand: it was open already, and from now on it is kept. Once more changes nothing.
        a.open(&rom_path());
        a.says("It is stored on this computer");
        a.open(&rom_path());
        a.says("You already have this file.");
        a.says("SECOND");
        // The one from the command line is not kept, the other one is.
        for (name, button) in [("SECOND", "Move to the bin"), ("FIRST", "Close")] {
            a.says(name);
            a.app.desk.notices.clear();
            a.visit("Library");
            a.frames(1);
            let last = a.w.places.iter().rfind(|(t, _)| t == button);
            let at = last.expect("a button").1.center();
            let app = &mut a.app;
            a.w.click_at(at, |ui| {
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
            });
            a.load();
            a.opens_the_track();
            a.frames(2);
            assert!(!a.w.text.contains(name));
        }
        assert!(a.app.desk.saves.is_empty());
        a.says("Tracks you built in the game");
        // A built-in track is shown again.
        a.says("Finish faster than a time to win its medal.");
    }
}

/// The ROM is good, the save's name is not: the ROM opens, and the reason stays to be read, in either order.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_failed_save_beside_a_good_rom_is_said() {
    start_logging();
    let dir = Folder::new("typo");
    for files in [
        [rom_path(), dir.0.join("typo.sav")],
        [dir.0.join("typo.sav"), rom_path()],
    ] {
        let args = files.map(PathBuf::into_os_string).into_iter();
        let (first, startup) = Startup::from_args(args).expect("arguments");
        let mut a = App::new([390, 700]);
        a.app = a.app.with_initial_file(&a.w.ctx, first, startup);
        a.load();
        assert_eq!(a.view(), "Tracks");
        assert!(
            a.w.find("The file cannot be read: ").is_some(),
            "{}",
            a.w.text
        );
        assert!(!a.w.text.contains("typo"));
        assert!(logged().contains("The file cannot be read: ") && !logged().contains("typo"));
        a.click("OK");
        a.frames(1);
        assert!(!a.w.text.contains("cannot be read"));
    }
}

/// On a phone the list comes first, and a tap shows the track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn your_tracks_work_on_a_phone() {
    let dir = Folder::new("phone");
    // So high that nothing of the list has to be scrolled: above it is what is built here.
    let mut a = App::new([390, 1400]);
    a.open(&dir.file("my.sav", &one_track("FIRST")));
    a.game();
    a.frames(4);
    for said in ["Your tracks", "FIRST", "not finished yet", "Add a save…"] {
        assert!(a.w.find(said).is_some(), "{said}\n{}", a.w.text);
    }
    a.w.size = [390, 700];
    a.frames(4);
    // The only track is open behind the list already. A tap on it shows it all the same.
    a.click("FIRST");
    a.frames(1);
    assert!(a.w.find("Overview").is_some(), "{}", a.w.text);
    a.click("Details");
    for said in ["What it still needs", "It has no blocks yet."] {
        assert!(a.w.find(said).is_some(), "{said}\n{}", a.w.text);
    }
    // So with the game's own tracks: the first tap opens one, the second only leaves the list.
    // The button with the name of the track that is open leads to the others.
    for open in ["FIRST", "Stadium A2"] {
        a.click(open);
        a.click("Stadium");
        a.click("Stadium A2");
        a.frames(1);
        assert!(a.w.find("Overview").is_some(), "{}", a.w.text);
    }
}

/// The same game opened twice: the first one is let go whole, its race with it, and the second starts as the first did.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_game_opened_twice_is_there_once() {
    use tmds_core::ghosts::Medal;
    use tmds_session::{GhostsFollow, PlaybackSet};

    let mut a = App::new([1280, 800]);
    let mut old: Option<std::rc::Weak<RomSource>> = None;
    for speed in [1.0, 0.5] {
        a.app.show_game(Rc::new(rom()));
        a.goes_on();
        if let Some(old) = old.take() {
            assert!(old.upgrade().is_none(), "the old game is still in memory");
        }
        old = a.app.desk.game.as_ref().map(Rc::downgrade);
        let studio = a.app.host.studio();
        assert!(studio.read().race.is_none(), "the old race");
        for i in 0.. {
            a.frames(1);
            a.app.host.turn_by(&a.w.ctx, 0.0);
            let s = studio.read();
            if s.race.is_some() && s.is_ready() {
                break;
            }
            assert!(i < 20_000, "never reads the ghosts");
        }
        {
            let s = studio.read();
            let t = &s.stage.transport;
            // How fast it plays and whose ghosts are shown is the person's choice, not the game's.
            assert_eq!((t.speed, t.playing, t.ticks()), (speed, false, 0.0));
            assert_eq!(s.focus().map(|f| f.0.to_string()).as_deref(), Some("gold"));
            assert_eq!(s.doc.medal_shown(Medal::Bronze), speed < 1.0);
        }
        studio.send(PlaybackSet {
            speed: Some(0.5),
            ..PlaybackSet::of()
        });
        studio.send(GhostsFollow::of(Medal::Bronze));
        studio.send(crate::keys::play());
        a.frames(2);
        assert!(studio.read().doc.medal_shown(Medal::Bronze));
        assert!(studio.read().stage.transport.playing);
    }
    assert!(a.app.desk.notices.is_empty());
}

/// Kept drives are named before the game goes, and come back with it: closed, forgotten, or by Undo.
#[test]
#[ignore = "needs TMDS_ROM"]
fn drives_do_not_go_with_the_game_unasked() {
    use serde_json::json;
    let mut a = App::new([1280, 800]);
    a.app.show_game(Rc::new(rom()));
    // Else they are in the library, and nobody has to ask.
    a.load();
    a.app.desk.library.choose(false);
    a.load();
    let has_drive = |a: &App| a.app.host.studio().read().doc.has(1);
    let ready = |a: &mut App| {
        let patience = crate::test_ui::Patience::new();
        while !a.app.host.studio().read().is_ready() {
            a.frames(1);
            // The window of these tests has a host of its own.
            a.app.host.turn_by(&a.w.ctx, 0.0);
            patience.check("the ghosts");
        }
    };
    ready(&mut a);
    let call = |a: &App, name: &str, params| {
        let who = tmds_session::Caller::Connection(1);
        let r = a.app.host.shell().session().call(who, name, params);
        r.unwrap_or_else(|e| panic!("{name}: {e}"))
    };
    call(&a, "drive.start", json!({}));
    a.app.host.turn_by(&a.w.ctx, 0.0);
    call(&a, "drive.step", json!({ "steps": 300 }));
    call(&a, "drive.stop", json!({ "keep": true, "name": "My best" }));
    a.frames(3);
    a.visit("Library");
    a.frames(2);
    a.click("Close");
    a.frames(2);
    a.says("My best is not stored on this device. It goes with the game, and comes back if you open it again");
    assert!(
        a.app.desk.game.is_some() && has_drive(&a),
        "nothing has happened yet"
    );
    a.click("Close it anyway");
    a.frames(2);
    assert!(a.app.desk.game.is_none() && !has_drive(&a));
    a.says("The game is closed. Your drives come back with it.");
    a.click("Undo");
    a.frames(2);
    assert!(a.app.desk.game.is_some() && has_drive(&a));
    ready(&mut a);
    a.frames(3);
    a.says("My best");
    // Saved, nobody is asked.
    a.app.host.studio().tell_saved(1);
    a.visit("Library");
    a.frames(2);
    a.click("Close");
    a.frames(2);
    assert!(a.app.desk.game.is_none());
    // Everything forgotten is forgotten.
    a.app.host.forget_drives();
    a.app.show_game(Rc::new(rom()));
    assert!(!has_drive(&a));
}
