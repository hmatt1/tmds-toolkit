//! What happens with files: a part of `app.rs`, in a file of its own. The game, saves and a single file are open side by side; the game
//! is kept in the library, if wanted, and comes back out of it at the next start (`docs/studio/library.md` §3).
//!
//! Nothing here logs or says a file's name. Names are painted where §6.2 allows it: on the Library page, over a save's tracks, and over
//! a single file.

use std::rc::Rc;

use eframe::egui;
use tmds_core::rom::SUPPORTED_SHA1_HEX;
use web_time::{Duration, Instant};

use super::{TmdsApp, mode_buttons, say, view_named};
use crate::data_source::{DataSource, LoadedFile};
use crate::files::Files;
use crate::intake::{self, Intake};
use crate::library::index::Item;
use crate::library::pages::{self, Act, GameState, HERE, Place, Promise};
use crate::library::store::{Answer, Trouble};
use crate::library::{Done, Library, bytes_to_keep, rules};
use crate::loader::{LoadEvent, LoadTimings};
use crate::rom_source::RomSource;
use crate::viewers::{self, OpenSave, SaveRequest, SourceContext, extension};

/// Files taken from one drop: a ROM, a save, and some more to explain. The others are only counted.
const MAX_DROPPED: usize = 4;
/// Open saves. Each has at most 60 tracks.
const MAX_SAVES: usize = 20;
/// How long the window stays empty at the start, for the game that may come out of the library. If it takes longer, something is wrong,
/// and the start page is shown; the game still opens when it comes.
const EMPTY_FOR: Duration = Duration::from_secs(4);
/// From then on the empty window says that something is being done.
const SAY_AFTER: Duration = Duration::from_millis(700);

/// The view a game opens on, by title: what most people come for.
pub const FIRST_VIEW: &str = "Tracks";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// The game's views and files; without a game the page that asks for it.
    Views,
    Library,
    /// The single file that is open beside the game.
    Single,
}

/// A single file that is open beside the game.
pub struct Single {
    name: String,
    is_model: bool,
    len: u64,
    pub files: Files,
}

/// What can be done about a message.
pub enum Do {
    /// Takes back "Forget": the game is still in memory as long as the message is there.
    Undo(Rc<RomSource>),
    KeepGame,
    ForgetGame,
    /// Says which file is the right one.
    WhichFile,
    OpenLibrary,
    Reload,
}

impl Do {
    fn label(&self) -> &'static str {
        match self {
            Self::Undo(_) => "Undo",
            Self::KeepGame => "Keep it",
            Self::ForgetGame => "Forget",
            Self::WhichFile => "Which file do I need?",
            Self::OpenLibrary => "Open the library",
            Self::Reload => "Reload",
        }
    }
}

/// A message above everything else, until it is dismissed.
pub struct Notice {
    pub text: String,
    /// Something did not work, as opposed to something that did.
    warn: bool,
    what: Option<Do>,
}

/// What is open, what is kept, and which page is shown.
pub struct Desk {
    pub library: Library,
    pub page: Page,
    /// Where "Back" leads from a single file.
    back: Page,
    pub game: Option<Rc<RomSource>>,
    pub saves: Vec<OpenSave>,
    last_save: u32,
    /// Saves that were closed, by their hash, and the first request after that: an older one does not bring them back.
    closed: Vec<(String, u64)>,
    pub single: Option<Single>,
    /// The first request of the person at the window; those before are the command line's, and never kept.
    pub by_hand_from: u64,
    /// Requests before this one were made before everything was forgotten.
    asked_from: u64,
    pub notices: Vec<Notice>,
    /// The box on the start page: the next game that is added is kept.
    pub keep: bool,
    /// It is explained why files may be gone.
    gone: bool,
    /// "Forget everything" is to be confirmed.
    confirm: bool,
    promise: Option<Promise>,
    #[cfg(target_arch = "wasm32")]
    promised: Rc<std::cell::Cell<Option<Option<bool>>>>,
    /// The game is being read out of the library.
    reading: bool,
    /// The kept game whose file turned out to be damaged, by its id.
    damaged: Option<String>,
    /// The game that is being forgotten.
    forgetting: Option<Rc<RomSource>>,
    /// How long the game took out of the library, if it came from there.
    pub from_library: Option<Duration>,
    since: Instant,
    had_focus: bool,
}

impl Desk {
    pub fn new(library: Library, ctx: &egui::Context) -> Self {
        library.attach(ctx);
        Self {
            library,
            page: Page::Views,
            back: Page::Views,
            game: None,
            saves: Vec::new(),
            last_save: 0,
            closed: Vec::new(),
            single: None,
            by_hand_from: 0,
            asked_from: 0,
            notices: Vec::new(),
            keep: true,
            gone: false,
            confirm: false,
            promise: None,
            #[cfg(target_arch = "wasm32")]
            promised: Rc::default(),
            reading: false,
            damaged: None,
            forgetting: None,
            from_library: None,
            since: Instant::now(),
            had_focus: true,
        }
    }

    /// Whether the game may still come out of the library: until then nothing else is shown in its place.
    pub fn is_starting(&self) -> bool {
        let unknown = self.library.index().is_none() && self.library.trouble().is_none();
        let unknown = unknown && self.library.is_busy();
        self.game.is_none() && (unknown || self.reading) && self.since.elapsed() < EMPTY_FOR
    }

    /// The kept game, as the list has it.
    fn kept_game(&self) -> Option<&Item> {
        self.library.index().and_then(|i| i.game())
    }

    /// Nothing is open or kept: a new visitor.
    fn is_bare(&self) -> bool {
        let kept = self.library.index().is_some_and(|i| !i.items.is_empty());
        self.game.is_none() && self.saves.is_empty() && self.single.is_none() && !kept
    }
}

impl TmdsApp {
    // --- the game -------------------------------------------------------------------------------------------

    /// Shows the game: its files, and the whole-ROM views ([`viewers::SOURCE_VIEWS`]), opening on [`FIRST_VIEW`].
    pub fn show_game(&mut self, rom: Rc<RomSource>) {
        // The old ones and their GPU resources go first.
        self.close_game();
        let source: Rc<dyn DataSource> = rom.clone();
        self.source_views = viewers::source_views_for(&SourceContext {
            rom: Rc::clone(&rom),
            source: Rc::clone(&source),
            render_state: self.render_state.clone(),
            studio: self.host.studio(),
        });
        self.files = Some(Files::new(source, self.render_state.clone()));
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        self.mode = view_named(&titles, FIRST_VIEW);
        self.desk.game = Some(rom);
        let last = self.desk.saves.last().map(|s| s.id);
        if last.is_some() {
            self.hand_over_saves(last);
        }
    }

    fn close_game(&mut self) {
        self.source_views.clear();
        self.host.close_game();
        self.files = None;
        self.mode = None;
        self.desk.game = None;
        self.desk.from_library = None;
        self.error = None;
    }

    /// A game out of a file that somebody has chosen.
    fn add_game(&mut self, rom: RomSource, by_hand: bool) {
        let fresh = self.desk.game.is_none();
        if fresh {
            say(&format!("opened the ROM: {}", rom.summary()));
            self.show_game(Rc::new(rom));
        }
        self.desk.page = Page::Views;
        if !by_hand {
            return;
        }
        let kept = self.desk.kept_game().is_some() && self.desk.damaged.is_none();
        let can = self.desk.library.trouble().is_none();
        if can && !kept && (self.desk.keep || self.desk.damaged.is_some()) {
            // What came of it is said when it has come.
            self.keep_game();
        } else if !fresh {
            self.tell("You already have this file.".into(), None);
        } else if kept {
            self.tell(HERE.game_kept().into(), None);
        } else {
            self.tell(HERE.game_open(), can.then_some(Do::KeepGame));
        }
    }

    fn keep_game(&mut self) {
        if let Some(rom) = &self.desk.game {
            let bytes = bytes_to_keep(rom.bytes());
            self.desk.library.keep(rules::game(), bytes);
        }
    }

    // --- saves ----------------------------------------------------------------------------------------------

    /// Hands the open saves to the views. `arrived`: shows the tracks of this one.
    fn hand_over_saves(&mut self, arrived: Option<u32>) {
        for (i, v) in self.source_views.iter_mut().enumerate() {
            if v.set_saves(&self.desk.saves, arrived) && arrived.is_some() {
                self.mode = Some(i);
            }
        }
    }

    fn add_save(&mut self, file: intake::Save, number: u64) {
        let is_it = |sha1: &str| sha1 == file.sha1;
        // It was closed after this file had been asked for.
        if self
            .desk
            .closed
            .iter()
            .any(|(s, from)| is_it(s) && number < *from)
        {
            return say("left out a save that has been closed");
        }
        let open = self.desk.saves.iter().find(|s| is_it(&s.sha1));
        if let Some(id) = open.map(|s| s.id) {
            self.show_save(id);
            return self.tell("You already have this file.".into(), None);
        }
        if self.desk.saves.len() >= MAX_SAVES {
            let text =
                format!("{MAX_SAVES} saves are open, and there can't be more. Close one first.");
            return self.warn(text, Some(Do::OpenLibrary));
        }
        say("opened a save");
        let taken: Vec<&str> = self.desk.saves.iter().map(|s| s.name.as_str()).collect();
        let name = rules::save_name(&file.name, &taken);
        self.desk.last_save += 1;
        let id = self.desk.last_save;
        self.desk.saves.push(OpenSave {
            id,
            name,
            sha1: file.sha1,
            save: Rc::new(file.save),
        });
        self.show_save(id);
    }

    /// Goes to a save's tracks, or to the page that asks for the game they need.
    fn show_save(&mut self, id: u32) {
        self.desk.page = Page::Views;
        self.hand_over_saves(Some(id));
    }

    pub fn close_save(&mut self, id: u32) {
        let next = self.loader.next_number();
        if let Some(at) = self.desk.saves.iter().position(|s| s.id == id) {
            let save = self.desk.saves.remove(at);
            self.desk.closed.retain(|(sha1, _)| *sha1 != save.sha1);
            self.desk.closed.push((save.sha1, next));
        }
        self.hand_over_saves(None);
    }

    // --- a single file --------------------------------------------------------------------------------------

    /// Shows a file on its own, on top of whatever is open.
    pub fn show_single(&mut self, source: Rc<dyn DataSource>) {
        let name = source.label().to_owned();
        let len = source.entries().iter().map(|e| e.size).sum();
        let first = source.entries().first();
        let bytes = first.and_then(|e| source.read(&e.path).ok());
        let is_model = bytes.is_some_and(|b| b.starts_with(b"BMD0")) || extension(&name) == "nsbmd";
        if self.desk.page != Page::Single {
            self.desk.back = self.desk.page;
        }
        // The old one's GPU resources first.
        self.desk.single = None;
        self.desk.single = Some(Single {
            name,
            is_model,
            len,
            files: Files::new(source, self.render_state.clone()),
        });
        self.desk.page = Page::Single;
    }

    /// What "Back" calls the place it leads to.
    fn back_to(&self) -> String {
        if self.desk.back == Page::Library {
            return "Back to the library".into();
        }
        if self.desk.game.is_none() {
            let save = !self.desk.saves.is_empty();
            return if save { "Back to your save" } else { "Back" }.into();
        }
        let view = self.mode.and_then(|i| self.source_views.get(i));
        format!("Back to {}", view.map_or("Files", |v| v.title()))
    }

    // --- messages -------------------------------------------------------------------------------------------

    /// Something has worked. It is logged as well, so it names no file.
    fn tell(&mut self, text: String, what: Option<Do>) {
        self.notice(text, false, what);
    }

    /// Something has not.
    fn warn(&mut self, text: String, what: Option<Do>) {
        self.notice(text, true, what);
    }

    pub(super) fn notice(&mut self, text: String, warn: bool, what: Option<Do>) {
        say(&text);
        self.desk.notices.push(Notice { text, warn, what });
    }

    fn library_trouble(&mut self, why: Trouble) {
        let reload = why == Trouble::Newer && HERE == Place::Browser;
        self.warn(HERE.trouble(why).into(), reload.then_some(Do::Reload));
    }

    /// Each message until it is dismissed, or until what it offers has been chosen.
    fn notice_bar(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        for (i, n) in self.desk.notices.iter().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if n.warn {
                        ui.colored_label(ui.visuals().warn_fg_color, &n.text);
                    } else {
                        ui.strong(&n.text);
                    }
                    if let Some(what) = &n.what
                        && ui.button(what.label()).clicked()
                    {
                        chosen = Some((i, true));
                    }
                    if ui.button("OK").clicked() {
                        chosen = Some((i, false));
                    }
                });
            });
        }
        let Some((i, does)) = chosen else { return };
        let mut n = self.desk.notices.remove(i);
        match n.what.take().filter(|_| does) {
            Some(Do::Undo(rom)) => {
                if self.desk.game.is_none() {
                    self.show_game(rom);
                }
                self.desk.page = Page::Views;
                self.keep_game();
            }
            Some(Do::KeepGame) => self.keep_game(),
            Some(Do::ForgetGame) => self.forget_game(),
            Some(Do::WhichFile) => {
                // The same message goes on.
                n.text = format!(
                    "The right file is a copy of the American cartridge, 33,554,432 bytes long. Its SHA-1 is \
                     {SUPPORTED_SHA1_HEX}. The README of the toolkit says more about it."
                );
                n.warn = false;
                self.desk.notices.insert(i, n);
            }
            Some(Do::OpenLibrary) => self.desk.page = Page::Library,
            Some(Do::Reload) => reload(),
            None => {}
        }
    }

    // --- files that come in ---------------------------------------------------------------------------------

    fn pick_file(&mut self, ctx: &egui::Context) {
        self.desk.notices.clear();
        self.loader.pick_file(ctx);
    }

    /// Takes dropped files, and what the loader and the library have ready.
    pub fn handle_input(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            self.desk.notices.clear();
        }
        for file in dropped.iter().take(MAX_DROPPED) {
            self.loader.load_dropped(ctx, file);
        }
        if dropped.len() > MAX_DROPPED {
            let text = format!(
                "Only the first {MAX_DROPPED} of the {} files were looked at. Drop the others again, a few at a time.",
                dropped.len()
            );
            self.warn(text, None);
        }
        match self.loader.poll(ctx) {
            Some(LoadEvent::Done {
                file,
                timings,
                number,
            }) => self.open_file(file, timings, number),
            Some(LoadEvent::Failed(reason)) => {
                self.warn(format!("The file cannot be read: {reason}"), None);
            }
            None => {}
        }
        self.poll_library(ctx);
        self.after_loading();
    }

    /// Applies the startup options once the last of the files is there, or has been given up.
    pub fn after_loading(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if !self.loader.is_busy()
            && !self.desk.is_starting()
            && let Some(startup) = self.startup.take()
        {
            self.apply_startup(&startup);
        }
    }

    /// Opens what has been loaded. The identity check reuses the SHA-1 the loader just computed (no second hash).
    fn open_file(&mut self, file: LoadedFile, timings: LoadTimings, number: u64) {
        say(&format!(
            "loaded a file of {} bytes: read {:.1} ms, sha-1 {:.1} ms",
            timings.size,
            timings.read.as_secs_f64() * 1e3,
            timings.hash.as_secs_f64() * 1e3
        ));
        if number < self.desk.asked_from {
            return say("left out a file: everything has been forgotten since");
        }
        self.last_load = Some(timings);
        match intake::sort(file) {
            Intake::Rom(rom) => self.add_game(*rom, number >= self.desk.by_hand_from),
            Intake::Save(save) => self.add_save(*save, number),
            Intake::Single(file) => {
                say("opened a single file of the game");
                self.show_single(Rc::new(file));
            }
            Intake::WrongGame(why) => self.warn(why, Some(Do::WhichFile)),
            Intake::Refused(why) => self.warn(why, None),
        }
    }

    // --- the library ----------------------------------------------------------------------------------------

    fn poll_library(&mut self, ctx: &egui::Context) {
        // Another window may have changed something while this one was not looked at.
        let focus = ctx.input(|i| i.focused);
        if focus && !self.desk.had_focus && !self.desk.library.is_busy() {
            self.desk.library.load();
        }
        self.desk.had_focus = focus;
        while let Some(done) = self.desk.library.poll() {
            self.library_done(done);
        }
        // The game that is kept opens by itself: at the start, and when another window has added it.
        if self.desk.game.is_none()
            && !self.desk.library.is_busy()
            && !self.loader.is_busy()
            && let Some(game) = self.desk.kept_game().cloned()
            && self.desk.damaged.as_ref() != Some(&game.id)
        {
            self.desk.reading = true;
            self.desk.library.read(&game);
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(answer) = self.desk.promised.take() {
            let yes = answer == Some(true);
            self.desk.promise = Some(if yes { Promise::Yes } else { Promise::No });
        }
    }

    fn library_done(&mut self, done: Done) {
        match done {
            Done::Loaded(Ok(remade)) => {
                say("read the library");
                if remade {
                    let text = "The list of your library was damaged and has been made again. Only names may be missing.";
                    self.warn(text.into(), None);
                }
            }
            Done::Loaded(Err(Trouble::Newer)) => self.library_trouble(Trouble::Newer),
            // Said on the start page and in the library, where it matters.
            Done::Loaded(Err(why)) => say(&format!("the library cannot be read: {why:?}")),
            Done::Read(item, bytes, took) => self.game_out_of_library(&item, bytes, took),
            Done::Kept(Ok(())) => {
                self.desk.damaged = None;
                self.tell(HERE.game_kept().into(), None);
            }
            Done::Kept(Err(Trouble::Full)) => self.warn(HERE.full(), Some(Do::OpenLibrary)),
            Done::Kept(Err(why @ (Trouble::Refused | Trouble::Newer))) => self.library_trouble(why),
            Done::Kept(Err(_)) => {
                let text = "Your game is ready, but it could not be kept just now.";
                self.warn(text.into(), Some(Do::KeepGame));
            }
            Done::Forgotten(Ok(())) => {
                self.desk.damaged = None;
                let rom = self.desk.forgetting.take();
                self.close_game();
                let text = "Forgotten. Your own file is still where it was.";
                self.tell(text.into(), rom.map(Do::Undo));
            }
            Done::Forgotten(Err(_)) | Done::Cleared(Err(_)) => {
                self.desk.forgetting = None;
                let text = "Not everything could be forgotten just now. Another program may be using it. Try again.";
                self.warn(text.into(), Some(Do::OpenLibrary));
            }
            Done::Cleared(Ok(())) => self.start_anew(),
        }
    }

    fn game_out_of_library(&mut self, item: &Item, bytes: Answer<Vec<u8>>, took: Duration) {
        self.desk.reading = false;
        // Forgotten meanwhile, or added by hand.
        let wanted = self.desk.kept_game().is_some_and(|g| g.id == item.id);
        if !wanted || self.desk.game.is_some() {
            return;
        }
        let rom = bytes.ok().and_then(|bytes| {
            // The store has compared the bytes with this hash.
            let file = LoadedFile::new(rules::GAME_NAME.into(), bytes, item.file.clone());
            RomSource::try_new(file).ok()
        });
        if let Some(rom) = rom {
            let ms = took.as_secs_f64() * 1e3;
            say(&format!("opened the game out of the library: {ms:.0} ms"));
            self.show_game(Rc::new(rom));
            self.desk.from_library = Some(took);
        } else {
            self.desk.damaged = Some(item.id.clone());
            let text = "Your game was damaged while it was kept. Forget it, or add it again.";
            self.warn(text.into(), Some(Do::ForgetGame));
        }
    }

    fn forget_game(&mut self) {
        if let Some(item) = self.desk.kept_game().cloned() {
            self.desk.forgetting = self.desk.game.clone();
            self.desk.library.forget(&item);
        }
    }

    /// Everything has been forgotten: as for a new visitor.
    fn start_anew(&mut self) {
        self.close_game();
        self.desk.saves.clear();
        self.desk.closed.clear();
        self.desk.single = None;
        self.desk.damaged = None;
        self.desk.notices.clear();
        self.desk.keep = true;
        self.desk.page = Page::Views;
        // Nor what is still being read.
        self.desk.asked_from = self.loader.next_number();
        self.last_load = None;
        let text = "Everything is forgotten. Your own files are still where they were.";
        self.tell(text.into(), None);
    }

    fn act(&mut self, act: Act, ctx: &egui::Context) {
        match act {
            Act::Add => self.pick_file(ctx),
            Act::ShowGame => {
                let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
                self.mode = view_named(&titles, FIRST_VIEW);
                self.desk.page = Page::Views;
            }
            Act::KeepGame => self.keep_game(),
            Act::ForgetGame => self.forget_game(),
            Act::CloseGame => self.close_game(),
            Act::ShowSave(id) => self.show_save(id),
            Act::CloseSave(id) => self.close_save(id),
            Act::ShowSingle => {
                self.desk.back = Page::Library;
                self.desk.page = Page::Single;
            }
            Act::CloseSingle => self.desk.single = None,
            Act::ForgetEverything => self.desk.library.clear(),
            Act::AskToKeep => self.ask_to_keep(ctx),
            Act::OpenFolder => open_folder(),
            Act::Reload => reload(),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn ask_to_keep(&mut self, ctx: &egui::Context) {
        let (answer, ctx) = (Rc::clone(&self.desk.promised), ctx.clone());
        wasm_bindgen_futures::spawn_local(async move {
            answer.set(Some(crate::library::web::ask_to_keep().await));
            ctx.request_repaint();
        });
    }

    /// A computer does not clear anything.
    #[cfg(not(target_arch = "wasm32"))]
    fn ask_to_keep(&mut self, _ctx: &egui::Context) {
        let promise = if HERE == Place::Computer {
            Promise::Yes
        } else {
            Promise::No
        };
        self.desk.promise = Some(promise);
    }

    // --- bars and pages -------------------------------------------------------------------------------------

    /// The bar with the library and the views, the line of a single file, and the messages.
    pub fn bars(&mut self, ui: &mut egui::Ui) {
        if self.desk.page == Page::Single && self.desk.single.is_none()
            || self.desk.page == Page::Library && self.desk.is_bare()
        {
            self.desk.page = Page::Views;
        }
        // At the start it comes with the game, or not at all.
        let starting = self.desk.is_starting() && self.desk.page == Page::Views;
        if !self.desk.is_bare() && !starting {
            egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        }
        if self.desk.page == Page::Single {
            egui::Panel::top("single").show(ui, |ui| self.single_bar(ui));
        }
        if !self.desk.notices.is_empty() {
            egui::Panel::top("notices").show(ui, |ui| self.notice_bar(ui));
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let library = ui.selectable_label(self.desk.page == Page::Library, "Library");
            let hover = "Your game, your saves, and what is kept on this device";
            if library.on_hover_text(hover).clicked() {
                self.desk.page = Page::Library;
            }
            let text = if viewers::on_a_phone(ui) {
                " + "
            } else {
                "+ Add file"
            };
            let enabled = !self.loader.is_busy();
            let add = ui.add_enabled(enabled, egui::Button::new(text));
            add.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, enabled, "Add a file")
            });
            let hover = "Add a file: your game, a save of it, a single model or script. Or drop it anywhere.";
            if add.on_hover_text(hover).clicked() {
                self.pick_file(ui.ctx());
            }
            if self.source_views.is_empty() {
                return;
            }
            ui.separator();
            let mut shown = (self.desk.page == Page::Views).then_some(self.mode);
            let titles = self.source_views.iter().map(|v| v.title());
            if mode_buttons(ui, &mut shown, titles)
                && let Some(mode) = shown
            {
                self.mode = mode;
                self.desk.page = Page::Views;
            }
        });
    }

    fn single_bar(&mut self, ui: &mut egui::Ui) {
        let back = self.back_to();
        let Some(single) = &self.desk.single else {
            return;
        };
        let clicked = ui.horizontal_wrapped(|ui| {
            let clicked = ui.button(back).clicked();
            ui.strong(&single.name);
            ui.weak(if single.is_model {
                "a single model"
            } else {
                "a single script"
            });
            clicked
        });
        if clicked.inner {
            self.desk.page = self.desk.back;
        }
    }

    /// Tells the views and tabs that are not shown.
    pub fn hide_others(&mut self) {
        // Behind another page, no view is shown.
        let shown = if self.desk.page == Page::Views {
            self.mode
        } else {
            Some(usize::MAX)
        };
        for v in viewers::others(&mut self.source_views, shown) {
            v.hide();
        }
        if let Some(files) = &mut self.files {
            files.hide_others(shown.is_none());
        }
        if let Some(single) = &mut self.desk.single {
            single.files.hide_others(self.desk.page == Page::Single);
        }
    }

    /// What fills the window between the bars.
    pub fn page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut act = None;
        match self.desk.page {
            Page::Single => {
                if let Some(single) = &mut self.desk.single {
                    single.files.ui(ui);
                }
            }
            Page::Library => {
                let page = egui::CentralPanel::default();
                act = page.show(ui, |ui| self.library_page(ui)).inner;
            }
            Page::Views if self.desk.game.is_none() => {
                let page = egui::CentralPanel::default();
                act = page.show(ui, |ui| self.start_page(ui)).inner;
            }
            Page::Views => match self.mode.and_then(|i| self.source_views.get_mut(i)) {
                Some(view) => {
                    egui::CentralPanel::default().show(ui, |ui| view.ui(ui));
                }
                None => {
                    if let Some(files) = &mut self.files {
                        files.ui(ui);
                    }
                }
            },
        }
        // What the views have asked for.
        let asked = self.source_views.iter_mut().find_map(|v| v.save_request());
        if asked == Some(SaveRequest::Open) && !self.loader.is_busy() {
            act = Some(Act::Add);
        }
        if let Some(act) = act {
            self.act(act, &ctx);
            ctx.request_repaint();
        }
    }

    fn library_page(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        let desk = &mut self.desk;
        let index = desk.library.index();
        let kept = index.and_then(|i| i.game());
        let game = match (kept, desk.game.is_some()) {
            (Some(g), _) if desk.damaged.as_ref() == Some(&g.id) => Some(GameState::Damaged),
            (Some(_), _) => Some(GameState::Kept),
            (None, true) => Some(GameState::Open),
            (None, false) => None,
        };
        let saves = desk.saves.iter().map(|s| pages::SaveRow {
            id: s.id,
            name: &s.name,
            tracks: s.save.used_slots().count(),
        });
        let mut shown = pages::Shown {
            place: HERE,
            game,
            saves: saves.collect(),
            single: desk.single.as_ref().map(|s| pages::SingleRow {
                name: &s.name,
                what: if s.is_model { "Model" } else { "Script" },
                len: s.len,
            }),
            kept: index.map_or(0, |i| i.len()),
            others: index.map_or(0, |i| i.items.len()) - usize::from(kept.is_some()),
            trouble: desk.library.trouble(),
            busy: self.loader.is_busy(),
            promise: desk.promise,
            confirm: &mut desk.confirm,
        };
        pages::library(ui, &mut shown)
    }

    fn start_page(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        // Files of the command line are on their way.
        #[cfg(not(target_arch = "wasm32"))]
        let given = self.startup.is_some() && self.loader.is_busy();
        #[cfg(target_arch = "wasm32")]
        let given = false;
        if given || self.desk.is_starting() {
            // Not the start page: it would flash up before the game.
            let waited = self.desk.since.elapsed();
            let next = if waited > SAY_AFTER {
                ui.centered_and_justified(|ui| ui.weak("Opening your game…"));
                EMPTY_FOR
            } else {
                SAY_AFTER
            };
            ui.ctx().request_repaint_after(next.saturating_sub(waited));
            return None;
        }
        let mut start = pages::Start {
            place: HERE,
            save_waits: !self.desk.saves.is_empty(),
            trouble: self.desk.library.trouble(),
            busy: self.loader.is_busy(),
            keep: &mut self.desk.keep,
            gone: &mut self.desk.gone,
        };
        pages::start(ui, &mut start)
    }
}

fn reload() {
    #[cfg(target_arch = "wasm32")]
    crate::library::web::reload_page();
}

/// Shows the library's folder in the system's own window for files.
fn open_folder() {
    #[cfg(not(any(target_arch = "wasm32", test)))]
    if let Some(place) = crate::library::folder::place().filter(|p| p.is_dir()) {
        let program = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        if std::process::Command::new(program)
            .arg(place)
            .spawn()
            .is_err()
        {
            say("the folder cannot be shown");
        }
    }
}
