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
    /// Why this name can't be there, for this folder and name: the disk is not asked in every picture.
    #[cfg(not(target_arch = "wasm32"))]
    looked_at: Option<(std::path::PathBuf, String, Option<&'static str>)>,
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

    /// The new file has the kind of the old one.
    fn ending(&self) -> &'static str {
        match self.copy().map(SaveCopy::container) {
            Some(Container::Desmume) => "dsv",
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
            self.find_a_name();
        }
        (self.taken, self.over) = (None, None);
        self.save = Some(Save { picked, copy });
    }

    /// The first one of our own names that is free in the folder. What somebody has typed stays.
    #[cfg(not(target_arch = "wasm32"))]
    fn find_a_name(&mut self) {
        let mut ours = [WITH_MY_TRACK, WITH_MY_BLOCK].into_iter();
        let base = ours.find(|b| self.file.starts_with(b));
        let (Some(base), Some(folder)) = (base, &self.folder) else {
            return;
        };
        let more = (2..100).map(|n| format!("{base} {n}"));
        let mut all = std::iter::once(base.to_owned()).chain(more);
        if let Some(free) = all.find(|name| is_free(folder, name)) {
            self.file = free;
        }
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
        if let Some(folder) = &self.folder {
            const THERE: &str = "There is a game or a save of this name already, and nothing is ever written over. Choose another name.";
            let known = self.looked_at.as_ref();
            let known = known.filter(|(f, n, _)| (f, n) == (folder, &self.file));
            let why = match known {
                Some((.., why)) => *why,
                None => (!is_free(folder, &self.file)).then_some(THERE),
            };
            self.looked_at = Some((folder.clone(), self.file.clone(), why));
            return why;
        }
        None
    }

    /// Where one came from.
    pub fn back(&self) -> Page {
        match self.track {
            Some(_) => Page::Views,
            None => Page::Single,
        }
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

impl TmdsApp {
    /// Somebody wants a track of theirs in the real game.
    pub(super) fn track_into_game(&mut self, number: u32) {
        if let Some(one) = self.look_at_it(number) {
            self.desk.into_game = Some(Box::new(one));
            self.desk.page = Page::IntoGame;
        }
    }

    /// The same for a block of theirs, from its page.
    pub(in crate::app) fn block_into_game(&mut self, file: &Rc<BlockFile>) {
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
        let is_seen_later = one.files.is_busy;
        if self.desk.game.is_none() || !is_shown && !is_seen_later {
            if is_shown {
                self.desk.page = Page::Views;
            }
            return;
        }
        if one.made.is_none() && !one.files.is_busy && !self.is_as_it_was(&mut one) {
            if is_shown {
                self.desk.page = Page::Views;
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
                if self.desk.page != Page::IntoGame {
                    let text = match is_good {
                        true => "The copies for the real game are ready.",
                        false => {
                            "The copies for the real game could not be made. Your own files were not changed."
                        }
                    };
                    self.notice(text.into(), !is_good, None);
                }
            }
            #[cfg(target_arch = "wasm32")]
            Msg::Again(read) => one.hand_over(read),
        }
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
        self.trouble = Some(format!(
            "There is no copy. {why} Your own files were not changed."
        ));
    }

    /// What has become of the writing.
    #[cfg(not(target_arch = "wasm32"))]
    fn was_stored(&mut self, done: Result<(), files::NotStored>) {
        let no = match done {
            Ok(()) => {
                self.made = Some(Made {
                    save: self.save.is_some().then(|| self.save_name()),
                    game: self.blocks.needs_a_copy().then(|| self.game_name()),
                });
                return;
            }
            Err(no) => no,
        };
        self.fails(&no.why);
        if no.is_half {
            self.trouble = Some(format!(
                "There is no copy of your save. {} The copy of your game is there, but it needs the save: delete it before you try again, or choose another name. Your own files were not changed.",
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
        let made = self.made.get_or_insert_default();
        *(if is_save {
            &mut made.save
        } else {
            &mut made.game
        }) = Some(name);
    }
}
