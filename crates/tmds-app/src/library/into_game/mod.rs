//! *Into the real game*: a track that is built here into a copy of the person's save, and blocks of one's own into a copy of their game. A page of its own, a part of `flow.rs`
//! (`docs/studio/into-the-game.md` 6.2, `docs/studio/own-blocks.md` 7).
//!
//! **The person's own files are only read.** They pick their save each time: the one in the library is from some day in the past. Neither the picked one nor the copies go into the library, and
//! no program can press the button. What tracks, files and players are called is on the page only, in no message and no log.

mod blocks;
mod files;
mod page;

use std::rc::Rc;

use eframe::egui;
use tmds_core::blocks::{BlockFile, BlockName};
use tmds_core::cars::CarLibrary;
use tmds_core::custom::{GameName, NameProblem, Named, Ready, SavedDate};
use tmds_core::game_copy::GameCopy;
use tmds_core::save::{Container, SaveCopy};
use tmds_core::tracks::CustomSource;
use tmds_session::build::{DrivenHere, GameFiles};

use super::{Page, TmdsApp, say};
use crate::tracks::plain_name;
use crate::viewers::track::sentence;
use blocks::Blocks;
pub use files::Files;
use files::{Msg, Picked, Put};

/// The button under *More*, on a block's page, and the page.
pub const TITLE: &str = "Into the real game";
/// What the new files are called if nobody says anything else. **Not after the track:** its name can be personal.
const WITH_MY_TRACK: &str = "trackmania-ds with my track";
const WITH_MY_BLOCK: &str = "trackmania-ds with my block";
/// So a sentence begins that says why.
const NO_COPY: &str = "There is no copy. ";
/// So long a window that is to be closed waits for the disk.
#[cfg(not(target_arch = "wasm32"))]
const LONGEST: std::time::Duration = std::time::Duration::from_secs(60);
/// The save is another one than when it was picked.
const CHANGED: &str = "Your save has changed since you picked it. Close the game, look once more at what is said here, and press the button again.";

/// The track on the page, as it is just now.
struct TrackPart {
    number: u32,
    /// The state that all of this is about.
    version: u64,
    /// What becomes of it in the game, once that is known. `Err`: why it can't go there.
    ready: Option<Result<(Ready, DrivenHere), String>>,
    /// Its name in the game, as it is typed.
    called: String,
    author: String,
}

impl TrackPart {
    fn name(&self) -> Result<GameName, NameProblem> {
        GameName::new(&self.called)
    }

    fn author(&self) -> Result<Option<GameName>, NameProblem> {
        match self.author.is_empty() {
            true => Ok(None),
            false => GameName::new(&self.author).map(Some),
        }
    }
}

/// A save that somebody has picked, and what can be made of it.
struct Save {
    picked: Picked,
    copy: Result<SaveCopy, String>,
}

/// What somebody has said about a name that the save has already.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Taken {
    Instead,
    Beside,
}

/// Where the track goes in the save.
enum Goes {
    Free,
    Instead(u8),
}

/// What has to be answered first.
enum Asks {
    /// A track of this name is there.
    Taken,
    /// All places are taken.
    Full,
}

/// The names of the files that were made.
#[derive(Default)]
struct Made {
    save: Option<String>,
    game: Option<String>,
    /// What the person's old save can be called from now on, so that the new one can have its name.
    old: Option<String>,
}

/// Which of the files the button is for. On a computer both come at once.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wanted {
    #[cfg(not(target_arch = "wasm32"))]
    All,
    #[cfg(target_arch = "wasm32")]
    Save,
    #[cfg(target_arch = "wasm32")]
    Game,
}

pub struct IntoGame {
    /// What it is about, in the words of the page.
    name: String,
    about: String,
    /// `None`: it is about a block alone.
    track: Option<TrackPart>,
    /// From where somebody has come with a track: the builder, or the page *Build*.
    from: Page,
    /// It can't go into the game at all.
    refused: Option<String>,
    blocks: Blocks,
    save: Option<Save>,
    taken: Option<Taken>,
    /// The place that is given up in a full save.
    over: Option<u8>,
    #[cfg(not(target_arch = "wasm32"))]
    folder: Option<std::path::PathBuf>,
    /// What the new files are called, without an ending.
    file: String,
    /// Why this name can't be there, for these folders and name: the disk is not asked in every picture.
    #[cfg(not(target_arch = "wasm32"))]
    looked_at: Option<(Vec<std::path::PathBuf>, String, Option<&'static str>)>,
    /// The window is to be closed, and waits since then for what is being written.
    #[cfg(not(target_arch = "wasm32"))]
    closes: Option<std::time::Instant>,
    pub files: Files,
    /// It is made as soon as this picture is drawn.
    wanted: Option<Wanted>,
    /// What went wrong, in whole sentences.
    trouble: Option<String>,
    made: Option<Made>,
}

impl IntoGame {
    fn new(name: String, about: String, blocks: Blocks, file: &str) -> Self {
        Self {
            name,
            about,
            track: None,
            from: Page::Views,
            refused: None,
            blocks,
            save: None,
            taken: None,
            over: None,
            #[cfg(not(target_arch = "wasm32"))]
            folder: None,
            file: file.into(),
            #[cfg(not(target_arch = "wasm32"))]
            looked_at: None,
            #[cfg(not(target_arch = "wasm32"))]
            closes: None,
            files: Files::default(),
            wanted: None,
            trouble: None,
            made: None,
        }
    }

    fn copy(&self) -> Option<&SaveCopy> {
        self.save.as_ref()?.copy.as_ref().ok()
    }

    /// Where the track goes in the picked save, and under which name.
    fn goes(&self, copy: &SaveCopy, name: &GameName) -> Result<(GameName, Goes), Asks> {
        let mut name = name.clone();
        if let Some(place) = copy.place_of(name.text()) {
            match self.taken {
                None => return Err(Asks::Taken),
                Some(Taken::Instead) => return Ok((name, Goes::Instead(place))),
                Some(Taken::Beside) => name = beside(copy, &name),
            }
        }
        match (copy.first_free(), self.over) {
            (Some(_), _) => Ok((name, Goes::Free)),
            (None, Some(place)) => Ok((name, Goes::Instead(place))),
            (None, None) => Err(Asks::Full),
        }
    }

    /// What is put into the save. `None`: something is still to be said or found out.
    fn put(&self) -> Option<Put> {
        let track = self.track.as_ref()?;
        let (ready, _) = track.ready.as_ref()?.as_ref().ok()?;
        let (name, goes) = self.goes(self.copy()?, &track.name().ok()?).ok()?;
        let mut new = ready.track.clone();
        new.name = name;
        new.author = track.author().ok()?;
        new.date = SavedDate::at(files::clock()).unwrap_or(new.date);
        let instead = match goes {
            Goes::Free => None,
            Goes::Instead(place) => Some(place),
        };
        let track = new;
        Some(Put { track, instead })
    }

    /// How the picked save ends, in small letters.
    fn old_ending(&self) -> Option<String> {
        let name = std::path::Path::new(&self.save.as_ref()?.picked.name);
        let ending = name.extension().unwrap_or_default();
        Some(ending.to_string_lossy().to_lowercase())
    }

    /// The new file has the kind of the old one, and its ending if emulators look for that.
    fn ending(&self) -> &'static str {
        match self.copy().map(SaveCopy::container) {
            Some(Container::Desmume) => "dsv",
            _ if self.old_ending().as_deref() == Some("srm") => "srm",
            _ => "sav",
        }
    }

    fn save_name(&self) -> String {
        format!("{}.{}", self.file, self.ending())
    }

    fn game_name(&self) -> String {
        format!("{}.nds", self.file)
    }

    /// Why the button can't be pressed yet.
    fn waits_for(&self) -> Option<&'static str> {
        let needs_save = self.track.is_some();
        if !self.blocks.is_chosen() {
            return Some("Choose the blocks first.");
        }
        if self.blocks.has_work() {
            return Some("Your blocks are still being made ready.");
        }
        if self.blocks.needs_a_copy() && !matches!(self.blocks.together(), Some(Ok(_))) {
            return Some("These blocks can't go into the game as they are.");
        }
        match self.track.as_ref().map(|t| &t.ready) {
            Some(None) => return Some("The track is still being looked at."),
            Some(Some(Err(_))) => return Some("This track can't go into the game as it is."),
            Some(Some(Ok(_))) | None => {}
        }
        match &self.save {
            None if needs_save => return Some("Pick your save first."),
            Some(s) if s.copy.is_err() => return Some("Pick a save that can be copied."),
            _ => {}
        }
        let text = "Say above what the track is called there, and where it goes.";
        if needs_save && self.put().is_none() {
            return Some(text);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.folder.is_none() {
            return Some("Choose a folder first.");
        }
        None
    }

    /// Takes in a save that was read.
    fn take(&mut self, picked: Picked) {
        let copy = SaveCopy::open(&picked.bytes).map_err(|e| sentence(&e.to_string()));
        // Where the person's game and its save are is a good place for both.
        #[cfg(not(target_arch = "wasm32"))]
        if self.folder.is_none() {
            self.folder = picked.source.parent().map(std::path::Path::to_owned);
        }
        (self.taken, self.over) = (None, None);
        self.save = Some(Save { picked, copy });
        // The copy that was downloaded is one of another save.
        if let Some(made) = &mut self.made {
            made.save = None;
        }
        self.made = self.made.take().filter(|m| m.game.is_some());
        #[cfg(not(target_arch = "wasm32"))]
        self.find_a_name();
    }

    /// Where a name has to be free: the new save is to go to the old one, and there may be the copies of before that somebody plays with.
    #[cfg(not(target_arch = "wasm32"))]
    fn folders(&self) -> Vec<std::path::PathBuf> {
        let of_save = self.save.as_ref().and_then(|s| s.picked.source.parent());
        let of_save = of_save.filter(|f| self.folder.as_deref() != Some(f));
        let of_save = of_save.map(std::path::Path::to_owned);
        self.folder.iter().cloned().chain(of_save).collect()
    }

    /// The first one of our own names that is free. What somebody has typed stays.
    #[cfg(not(target_arch = "wasm32"))]
    fn find_a_name(&mut self) {
        let is_number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
        let is_ours = |b: &&str| {
            let rest = self.file.strip_prefix(b);
            rest.is_some_and(|r| r.is_empty() || r.strip_prefix(' ').is_some_and(is_number))
        };
        let base = [WITH_MY_TRACK, WITH_MY_BLOCK].into_iter().find(is_ours);
        let (Some(base), folders) = (base, self.folders()) else {
            return;
        };
        let more = (2..100).map(|n| format!("{base} {n}"));
        let mut all = std::iter::once(base.to_owned()).chain(more);
        if let Some(free) = all.find(|name| folders.iter().all(|f| is_free(f, name))) {
            self.file = free;
        }
    }

    /// What the person's old save can be called, so that the new one can take its place. In a browser nobody knows what else is there.
    fn name_for_the_old(&self) -> Option<String> {
        let picked = &self.save.as_ref()?.picked;
        let old = &picked.name;
        let (bare, ending) = old.rsplit_once('.').unwrap_or((old, self.ending()));
        let first = format!("{bare} old");
        let more = (2..100).map(|n| format!("{bare} old {n}"));
        let mut all = std::iter::once(first.clone()).chain(more);
        #[cfg(not(target_arch = "wasm32"))]
        let free = all.find(|name| {
            let folder = picked.source.parent();
            let is_one =
                |f| is_free(f, name) && !files::is_there(&f.join(format!("{name}.{ending}")));
            folder.is_none_or(is_one)
        });
        #[cfg(target_arch = "wasm32")]
        let free = all.next();
        Some(format!("{}.{ending}", free.unwrap_or(first)))
    }

    /// Why the files can't be called this.
    fn name_trouble(&mut self) -> Option<&'static str> {
        if let Some(why) = files::wrong_name(&self.file) {
            return Some(why);
        }
        // An emulator finds a save by the name of its game, and some have all saves in one folder.
        let is_like = |s: &Save| files::is_called_like(&self.file, &s.picked.name);
        if self.save.as_ref().is_some_and(is_like) {
            return Some(
                "Your own save has this name. Choose another one, so that nothing gets mixed up.",
            );
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            const THERE: &str = "There is a game or a save of this name already, and nothing is ever written over. Choose another name.";
            const BESIDE: &str = "Beside your own save there is a game or a save of this name already. Choose another name, so that nothing gets mixed up.";
            let folders = self.folders();
            let known = self.looked_at.as_ref();
            let known = known.filter(|(f, n, _)| (f, n) == (&folders, &self.file));
            let why = match known {
                Some((.., why)) => *why,
                None => {
                    let taken = folders.iter().find(|f| !is_free(f, &self.file));
                    let is_chosen = |f| self.folder.as_ref() == Some(f);
                    taken.map(|f| if is_chosen(f) { THERE } else { BESIDE })
                }
            };
            self.looked_at = Some((folders, self.file.clone(), why));
            why
        }
        #[cfg(target_arch = "wasm32")]
        None
    }

    /// Where one came from.
    pub fn back(&self) -> Page {
        match self.track {
            Some(_) => self.from,
            None => Page::Single,
        }
    }

    /// One of two files was downloaded. The other one has to fit it, so the name and the blocks stay as they are.
    fn is_half_way(&self) -> bool {
        self.made.is_some() && !self.is_all_made()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn is_closing(&self) -> bool {
        self.closes.is_some()
    }

    /// As if a browser had been given the copy of the game, and not that of the save yet.
    #[cfg(test)]
    pub fn has_downloaded_the_game(&mut self) {
        let game = Some(self.game_name());
        self.made = Some(Made {
            game,
            ..Made::default()
        });
    }

    /// Whether all is there that belongs together.
    fn is_all_made(&self) -> bool {
        self.made.as_ref().is_some_and(|m| {
            let has_save = self.save.is_none() || m.save.is_some();
            has_save && (!self.blocks.needs_a_copy() || m.game.is_some())
        })
    }
}

/// The first name with a number that the save does not have.
fn beside(copy: &SaveCopy, name: &GameName) -> GameName {
    let mut all = (2..=99).map(|n| name.numbered(n));
    let free = all.find(|n| copy.place_of(n.text()).is_none());
    free.unwrap_or_else(|| name.numbered(99))
}

/// Whether neither a game nor a save has this name there.
#[cfg(not(target_arch = "wasm32"))]
fn is_free(folder: &std::path::Path, name: &str) -> bool {
    let game = folder.join(format!("{name}.nds"));
    !files::is_there(&game) && tmds_files::saves_of(&game).is_empty()
}

impl super::Desk {
    /// Whether a message leads to copies that nobody has seen yet.
    fn tells_of_copies(&self) -> bool {
        self.notices.iter().any(super::Notice::shows_copies)
    }

    fn copies_are_seen(&mut self) {
        self.notices.retain(|n| !n.shows_copies());
    }
}

impl TmdsApp {
    /// Somebody wants a track of theirs in the real game.
    pub(super) fn track_into_game(&mut self, number: u32) {
        if self.shows_the_last_copies() {
            return;
        }
        if let Some(mut one) = self.look_at_it(number) {
            if self.desk.page == Page::Build {
                one.from = Page::Build;
            }
            self.desk.into_game = Some(Box::new(one));
            self.desk.page = Page::IntoGame;
        }
    }

    /// What is being written, or what nobody has seen yet, comes before anything new. Whether there is such a thing.
    fn shows_the_last_copies(&mut self) -> bool {
        let is_writing = |i: &IntoGame| i.files.is_writing;
        let is_it = self.desk.into_game.as_deref().is_some_and(is_writing)
            || self.desk.into_game.is_some() && self.desk.tells_of_copies();
        if is_it {
            self.desk.page = Page::IntoGame;
        }
        is_it
    }

    /// The same for a block of theirs, from its page.
    pub(in crate::app) fn block_into_game(&mut self, file: &Rc<BlockFile>) {
        if self.shows_the_last_copies() {
            return;
        }
        let of = file.stands_for();
        let session = self.host.shell().session();
        let kit = session.state().building.kit();
        let called = kit.map(|k| plain_name(k.library().catalog.env(of.environment), of));
        let called = called.unwrap_or_else(|| of.to_string());
        drop(session);
        let about = format!("It takes the place of the game's block {called}");
        let name = tmds_models::into_game::shown(&file.name);
        let blocks = Blocks::of_file(Rc::clone(file));
        let one = IntoGame::new(name, about, blocks, WITH_MY_BLOCK);
        self.desk.into_game = Some(Box::new(one));
        self.desk.page = Page::IntoGame;
    }

    fn look_at_it(&self, number: u32) -> Option<IntoGame> {
        let session = self.host.shell().session();
        let s = session.state();
        let (track, record) = (s.doc.built(number)?, s.building.record(number)?);
        let kit = s.building.kit()?;
        let (blocks, refused) = match Blocks::of_track(&track.layout, kit) {
            Ok(blocks) => (blocks, None),
            Err(why) => (Blocks::default(), Some(sentence(&why))),
        };
        let solution = "This is a solution of a puzzle. A save of the game has no place for one.";
        let is_solution = record.solves().is_some();
        let refused = refused.or_else(|| is_solution.then(|| solution.to_owned()));
        let about = super::built::list_name(track);
        let mut one = IntoGame::new(track.name.to_string(), about, blocks, WITH_MY_TRACK);
        let called = GameName::suggest(&track.name);
        one.track = Some(TrackPart {
            number,
            version: session.track_version(number)?,
            ready: None,
            called: called.map_or_else(|| "MY TRACK".into(), |n| n.text().to_owned()),
            author: String::new(),
        });
        one.refused = refused;
        Some(one)
    }

    /// In every frame: what has come, and one piece of what is still to be found out.
    pub(super) fn follow_into_game(&mut self, ctx: &egui::Context) {
        // It is given back at the end, unless there is nothing more to it.
        let Some(mut one) = self.desk.into_game.take() else {
            return;
        };
        while let Some(msg) = one.files.poll() {
            self.take_message(&mut one, msg);
            ctx.request_repaint();
        }
        let is_shown = self.desk.page == Page::IntoGame;
        if is_shown {
            self.desk.copies_are_seen();
        }
        // What has become of the copies stays until somebody has seen it, also if the game was closed meanwhile.
        let is_awaited = one.files.is_writing || self.desk.tells_of_copies();
        let has_result = one.made.is_some() || one.trouble.is_some();
        let has_game = self.desk.game.is_some();
        let is_of_use = has_game && (is_shown || one.files.is_busy) || is_shown && has_result;
        if !is_awaited && !is_of_use {
            if is_shown {
                self.desk.page = one.from;
            }
            return;
        }
        let may_have_changed = is_shown && has_game && one.made.is_none() && !one.files.is_busy;
        if may_have_changed && !self.is_as_it_was(&mut one) {
            if is_shown {
                self.desk.page = one.from;
            }
            return;
        }
        if one.refused.is_none() && one.made.is_none() && self.one_piece(&mut one) {
            ctx.request_repaint();
        }
        if let Some(what) = one.wanted.take() {
            self.make_it(&mut one, what, ctx);
        }
        self.desk.into_game = Some(one);
    }

    /// Somebody else may have changed the track, or it is gone: then there is nothing more to say. What was picked and typed stays.
    fn is_as_it_was(&self, one: &mut IntoGame) -> bool {
        let Some(t) = &one.track else {
            return true;
        };
        let (number, version) = (t.number, t.version);
        if self.host.shell().session().track_version(number) == Some(version) {
            return true;
        }
        let Some(mut new) = self.look_at_it(number) else {
            return false;
        };
        if let (Some(old), Some(new)) = (one.track.take(), &mut new.track) {
            (new.called, new.author) = (old.called, old.author);
        }
        (one.name, one.about, one.track) = (new.name, new.about, new.track);
        (one.refused, one.blocks, one.wanted) = (new.refused, new.blocks, None);
        true
    }

    /// Whether there was something to be done.
    fn one_piece(&self, one: &mut IntoGame) -> bool {
        let session = self.host.shell().session();
        let s = session.state();
        let (Some(kit), Some(rom)) = (s.building.kit(), self.desk.game.as_deref()) else {
            return false;
        };
        if one.blocks.has_work() {
            let turn = |of: BlockName| crate::app::made_blocks::way_through(kit, rom, of);
            one.blocks.next_piece(kit, rom, &turn);
            // The memory it needs depends on them, and so does whether anybody has driven it.
            if let Some(t) = &mut one.track {
                t.ready = None;
            }
            return true;
        }
        let can_be_known = one.blocks.is_chosen() && !matches!(one.blocks.together(), Some(Err(_)));
        let track = one.track.as_mut();
        let Some(t) = track.filter(|t| t.ready.is_none() && can_be_known) else {
            return false;
        };
        let track = s.doc.built(t.number).zip(s.building.record(t.number));
        let Some((track, record)) = track else {
            return false;
        };
        let looked = rom.with_views(|_, vfs| {
            let cars = CarLibrary::from_vfs(vfs).map_err(|e| e.to_string())?;
            let game = GameFiles { vfs, cars: &cars };
            let for_it = kit.for_a_copy(track, record, one.blocks.is_as_built(), game);
            let for_it = for_it.map_err(|e| e.message)?;
            // The name and the day are put in when it is made.
            let name = GameName::suggest("A").ok_or("there is no name")?;
            let date = SavedDate::at(files::clock());
            let date = date.ok_or("the clock of this device is wrong: set it, and try again")?;
            let author = None;
            let named = Named { name, author, date };
            let from = CustomSource::PackedFile;
            let changes = one.blocks.changes();
            let ready = Ready::new(kit.library(), vfs, from, &for_it.packed, named, changes);
            Ok((ready.map_err(|e| e.to_string())?, for_it.driven))
        });
        let looked: Result<_, String> = looked.and_then(|l| l);
        t.ready = Some(looked.map_err(|why| sentence(&why)));
        true
    }

    fn take_message(&mut self, one: &mut IntoGame, msg: Msg) {
        match msg {
            Msg::Save(None) => {}
            Msg::Save(Some(Ok(picked))) => {
                one.trouble = None;
                one.take(picked);
            }
            Msg::Save(Some(Err(why))) => one.trouble = Some(sentence(&why)),
            #[cfg(not(target_arch = "wasm32"))]
            Msg::Folder(None) => {}
            #[cfg(not(target_arch = "wasm32"))]
            Msg::Folder(Some(folder)) => {
                one.folder = Some(folder);
                one.find_a_name();
            }
            #[cfg(not(target_arch = "wasm32"))]
            Msg::Stored(done) => {
                let is_good = done.is_ok();
                one.was_stored(done);
                // Neither says what anything is called.
                say(match is_good {
                    true => "made copies for the real game",
                    false => "there are no copies for the real game",
                });
                self.tells_elsewhere(one);
            }
            #[cfg(target_arch = "wasm32")]
            Msg::Again(read) => {
                one.hand_over(read);
                self.tells_elsewhere(one);
            }
        }
    }

    /// Whoever has left the page is told what has become of the copies, with all that is left behind, and gets back there.
    fn tells_elsewhere(&mut self, one: &IntoGame) {
        if self.desk.page == Page::IntoGame {
            return;
        }
        let text = match &one.trouble {
            // It names no file.
            Some(why) => {
                let why = why.strip_prefix(NO_COPY).unwrap_or(why);
                format!("The copies for the real game could not be made. {why}")
            }
            None if one.is_all_made() => "The copies for the real game are ready.".to_owned(),
            None => "One of the two copies for the real game is still missing.".to_owned(),
        };
        self.notice(text, !one.is_all_made(), Some(super::Do::ShowCopies));
    }

    /// The window is to be closed: what is being written is written to its end first. Not for ever, as a drive that has gone may never answer; what is not whole then does not have the name of a
    /// save or a game.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn waits_for_copies(&mut self) -> bool {
        let one = self.desk.into_game.as_mut();
        let Some(one) = one.filter(|i| i.files.is_writing) else {
            return false;
        };
        let since = one.closes.get_or_insert_with(std::time::Instant::now);
        since.elapsed() < LONGEST
    }

    /// It was to be closed, and all is written. If that has gone wrong it stays, and says so.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn can_close_after_copies(&mut self, ctx: &egui::Context) -> bool {
        let closes = |a: &Self| a.desk.into_game.as_ref().and_then(|i| i.closes);
        let Some(since) = closes(self) else {
            return false;
        };
        // A window that is minimized has no other pass than this one.
        self.follow_into_game(ctx);
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        let Some(one) = &mut self.desk.into_game else {
            return true;
        };
        if one.files.is_writing {
            return since.elapsed() >= LONGEST;
        }
        one.closes = None;
        if one.made.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        }
        one.made.is_some()
    }

    /// The copy of the game, whole and compared with the original. `None`: the person's own game has all that it takes.
    fn copy_of_the_game(&self, one: &IntoGame) -> Result<Option<Vec<u8>>, String> {
        if !one.blocks.needs_a_copy() {
            return Ok(None);
        }
        let rom = self.desk.game.as_ref().ok_or("there is no game")?;
        let made = rom.with_views(|rom, _| {
            let copy = GameCopy::of(rom, one.blocks.changes());
            copy.map(|c| c.bytes().to_vec()).map_err(|e| e.to_string())
        });
        made.and_then(|m| m).map(Some)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn make_it(&self, one: &mut IntoGame, what: Wanted, ctx: &egui::Context) {
        let Wanted::All = what;
        one.trouble = None;
        // The disk may be another one than a moment ago.
        one.looked_at = None;
        if one.waits_for().is_some() || one.name_trouble().is_some() {
            return;
        }
        let Some(folder) = one.folder.clone() else {
            return;
        };
        let game = match self.copy_of_the_game(one) {
            Ok(game) => game.map(|bytes| (folder.join(one.game_name()), bytes)),
            Err(why) => return one.fails(&sentence(&why)),
        };
        let save = one.save.as_ref().map(|s| files::SaveJob {
            from: s.picked.source.clone(),
            was: s.picked.bytes.clone(),
            put: one.put(),
            to: folder.join(one.save_name()),
        });
        one.files.store(ctx, files::Job { save, game });
    }

    #[cfg(target_arch = "wasm32")]
    fn make_it(&self, one: &mut IntoGame, what: Wanted, ctx: &egui::Context) {
        one.trouble = None;
        if one.waits_for().is_some() || one.name_trouble().is_some() {
            return;
        }
        match what {
            Wanted::Save => {
                let file = one.save.as_ref().map(|s| s.picked.source.clone());
                if let Some(file) = file {
                    one.files.read_again(ctx, &file);
                }
            }
            Wanted::Game => match self.copy_of_the_game(one) {
                Ok(Some(bytes)) => one.download(false, &bytes),
                Ok(None) => {}
                Err(why) => one.fails(&sentence(&why)),
            },
        }
    }
}

impl IntoGame {
    fn fails(&mut self, why: &str) {
        self.trouble = Some(format!("{NO_COPY}{why} Your own files were not changed."));
    }

    /// What has become of the writing.
    #[cfg(not(target_arch = "wasm32"))]
    fn was_stored(&mut self, done: Result<(), files::NotStored>) {
        let no = match done {
            Ok(()) => {
                self.trouble = None;
                self.made = Some(Made {
                    save: self.save.is_some().then(|| self.save_name()),
                    game: self.blocks.needs_a_copy().then(|| self.game_name()),
                    old: self.name_for_the_old(),
                });
                return;
            }
            Err(no) => no,
        };
        self.fails(&no.why);
        if no.is_half {
            self.trouble = Some(format!(
                "There is no copy of your game. {} The copy of your save is there already, and of no use without it: delete that copy before you try again, or choose another name. Your own files were not changed.",
                no.why
            ));
        }
        self.looked_at = None;
        let from = self.save.as_ref().filter(|_| no.is_changed);
        let from = from.map(|s| s.picked.source.clone());
        if let Some(Ok(picked)) = from.map(files::read) {
            self.take(picked);
        }
    }

    /// The picked file as it is now becomes the copy, if it is still the one that the page is about.
    #[cfg(target_arch = "wasm32")]
    fn hand_over(&mut self, read: Result<Picked, String>) {
        let picked = match read {
            Ok(p) => p,
            Err(why) => return self.fails(&sentence(&why)),
        };
        let is_it = |s: &Save| s.picked.bytes == picked.bytes;
        if !self.save.as_ref().is_some_and(is_it) {
            self.take(picked);
            return self.fails(CHANGED);
        }
        let copy = self.copy().cloned();
        let made = copy.map(|c| files::with(c, self.put().as_ref()).and_then(|c| c.finish()));
        match made {
            Some(Ok(bytes)) => self.download(true, &bytes),
            Some(Err(e)) => self.fails(&sentence(&e.to_string())),
            None => {}
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn download(&mut self, is_save: bool, bytes: &[u8]) {
        let name = match is_save {
            true => self.save_name(),
            false => self.game_name(),
        };
        if let Err(why) = crate::save::hand_over(&name, bytes) {
            return self.fails(&sentence(&why));
        }
        say("handed over a copy for the real game");
        let old = self.name_for_the_old();
        let made = self.made.get_or_insert_default();
        made.old = old;
        *(if is_save {
            &mut made.save
        } else {
            &mut made.game
        }) = Some(name);
    }
}
