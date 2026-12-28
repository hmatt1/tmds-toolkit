//! Giving a track to somebody else as one file, and taking one: a part of `flow.rs` (`docs/studio/track-builder.md` 4.6).
//!
//! **Nothing of the person goes along that they have not ticked,** and nothing is ticked to begin with. What is the game's never does. What a file from somebody else becomes is a track like
//! any other, with a new id; its drives and blocks go the way of every file that is added.
//!
//! The name of a track is never logged ([`TmdsApp::name_it`]).

use std::rc::Rc;

use eframe::egui;
use tmds_core::blocks::{Before, BlockFile, FromTheGame, GamesShapes, Licence, makers_allow};
use tmds_core::build::{Carried, NAMELESS};
use tmds_core::ghosts::Ghost;
use tmds_core::pieces::Catalog;
use tmds_core::tracks::TrackKind;
use tmds_session::Caller;
use tmds_session::build::{GoesAlong, MAX_SHARED_GHOSTS, TrackFromFile};
use tmds_session::{MAX_NAME, clean_text, track_title};
use web_time::{Duration, Instant};

use super::{Do, Page, TmdsApp, Want, WholeGhost, say};
use crate::library::block_facts::{BlockFacts, DrivenOn};
use crate::library::ghost::{Facts, Print, RaceKind};
use crate::library::index::{BLOCK, DRIVE, FILE, GHOST, Index, PROGRAM};
use crate::save::Kind;
use crate::viewers::track::{places, sentence};

/// What the file is called if the track's name is not to go along.
const NO_NAME: &str = "Track_for_a_friend";
/// The button, here and in the builder.
pub const SAVE: &str = "Save the file";
/// After this it is said that a track is not open yet, and why.
const SAY_AFTER: Duration = Duration::from_secs(2);
/// So long it is waited for the storage, to say what has become of a track.
const TELL_AFTER: Duration = Duration::from_secs(12);
/// So often it is looked whether something has come, where nothing else wakes the window.
const LOOK_EVERY: Duration = Duration::from_millis(250);
const NO_ANSWER: &str = "The track is not open yet: your library hasn't answered. It opens as soon as that does, or in a moment without it.";
/// Of a drive that is ticked, when the file was to be saved.
const NOT_READ: &str = "Nothing was saved: a drive that you have ticked is in your library, and that doesn't answer. Take its tick away, or try again later.";
/// While the file was still waiting for one.
const CHOSEN_ANEW: &str =
    "Nothing was saved yet: you have changed what goes along. Press the button again.";
const NO_BLOCKS: &str =
    "The track is not open yet: the blocks of your game are still being read. It opens by itself.";

/// A drive of the person's on the track as it is now.
struct Drive {
    /// The hash of its file.
    file: String,
    /// Its thing in the library. `None`: it is only open.
    id: Option<String>,
    text: String,
    /// The blocks of one's own that it was driven on.
    on: Vec<DrivenOn>,
    /// Nobody has said whose it is.
    is_unsaid: bool,
    is_ticked: bool,
    bytes: Option<Vec<u8>>,
}

/// A block of one's own that one of the drives was made on.
struct OwnBlock {
    id: String,
    file: String,
    name: String,
    facts: BlockFacts,
    /// Once it has been read: whether it may go along, and if not, why.
    read: Option<Result<Vec<u8>, String>>,
    is_ticked: bool,
    /// Nobody has said yet whether others may have it.
    is_unsaid: bool,
    /// What of its maker and of others goes along with it.
    tells: String,
}

/// A block of one's own that stands on the track. It goes along in any case: without it, it would be another track.
struct OnIt {
    name: String,
    author: Option<String>,
    count: usize,
    /// Its makers have to be named: what goes along with it then.
    tells: Option<String>,
    /// It has come from somebody who has said nothing about others.
    is_unsaid: bool,
}

/// What is being given away.
struct Share {
    number: u32,
    /// The state that all of this is about.
    version: u64,
    name: String,
    what: String,
    /// The tracks of the game that it goes on from, in words, or why it can't be shared.
    part: Result<Option<String>, String>,
    with_name: bool,
    with_author: bool,
    author: String,
    own: Vec<OnIt>,
    with_block_names: bool,
    drives: Vec<Drive>,
    blocks: Vec<OwnBlock>,
    /// It is saved as soon as everything has been read.
    is_wanted: bool,
    trouble: Option<String>,
}

/// A track out of a file that is to come into the project, as soon as that knows what is there.
struct Takes {
    track: Rc<TrackFromFile>,
    /// What the file is called.
    name: Option<String>,
    since: Instant,
    is_said: bool,
}

/// A ghost out of such a file, until it is known whether one in the library is the same drive.
struct Compared {
    ghost: WholeGhost,
    /// Those that could be, by their ids and files. They have to be read for it.
    with: Vec<(String, String)>,
}

/// A track that was taken, until it is known what the storage has said to it.
struct Told {
    number: u32,
    is_new: bool,
    name: String,
    /// The hashes of its drives.
    drives: Vec<String>,
    /// The hashes and names of its blocks.
    blocks: Vec<(String, String)>,
    /// What could not even be tried.
    trouble: String,
    since: Instant,
}

#[derive(Default)]
pub struct Give {
    share: Option<Share>,
    takes: Option<Takes>,
    compared: Vec<Compared>,
    told: Option<Told>,
}

#[cfg(test)]
impl Give {
    /// Nothing is waited for any more.
    pub fn is_done(&self) -> bool {
        self.takes.is_none() && self.compared.is_empty() && self.told.is_none()
    }

    /// A ghost waits for one in the library to be read.
    pub fn compares(&self) -> bool {
        self.compared.iter().any(|c| !c.with.is_empty())
    }
}

fn is_of(kind: Option<RaceKind>, track: TrackKind) -> bool {
    kind.unwrap_or(RaceKind::Race).is_of(track)
}

/// Whether a drive was made on this very track, or on the same one with a block of one's own that is not on it. No track with blocks of its own is laid out like a plain one.
fn is_on(facts: &Facts, print: Print) -> bool {
    let is_beside = || facts.own.as_ref().is_some_and(|own| own.plain == print);
    facts.track == Some(print) || is_beside()
}

/// What the game's recorder has written: the drive itself, without whatever stands behind it, such as a day or a name.
fn recording(file: &[u8]) -> Option<&[u8]> {
    let ghost = Ghost::decode(file).ok()?;
    file.get(..ghost.stream_offset() + ghost.stream_len())
}

fn is_same_recording(a: &[u8], b: &[u8]) -> bool {
    recording(a).is_some_and(|r| Some(r) == recording(b))
}

/// Whether two files can hold the same drive, by all that the list says of them.
fn could_be_the_same(a: &Facts, b: &Facts) -> bool {
    (a.time, a.laps, a.checkpoints, a.start) == (b.time, b.laps, b.checkpoints, b.start)
        && (a.track, a.kind) == (b.track, b.kind)
}

/// Whether this block may go along as a file, by the rule for sharing one (`docs/studio/own-blocks.md` 1.1).
fn may_go(file: &BlockFile, games: Option<&GamesShapes>) -> Result<(), String> {
    let makers = makers_allow(file.licence.as_ref(), &file.based_on);
    makers.map_err(|e| e.to_string())?;
    match file.origin(games).answer() {
        FromTheGame::NothingFound => Ok(()),
        FromTheGame::Yes => Err("it was made from something of the game".into()),
        FromTheGame::NobodyCanSay => {
            Err("nobody can tell whether something of the game is in its look".into())
        }
    }
}

/// What of its maker and of others is in a block's file.
fn tells(file: &BlockFile) -> String {
    let changed = file.changed.as_ref();
    let changed = changed.map(|d| format!("the day it was changed ({d})"));
    let all = said_of(&file.author, &file.licence, changed, &file.based_on);
    format!("It goes along whole, with {all}.")
}

/// The same of one that a track carries, if its makers have to be named.
fn tells_of(own: &Carried) -> Option<String> {
    let about = own.about();
    let all = || said_of(&about.author, &about.licence, None, &about.based_on);
    own.names_its_makers().then(|| {
        format!(
            "It goes along with {}: whoever made it has said so for others.",
            all()
        )
    })
}

fn said_of(
    author: &Option<String>,
    licence: &Option<Licence>,
    changed: Option<String>,
    based_on: &[Before],
) -> String {
    let mut all = vec!["its name".to_owned()];
    all.extend(author.as_ref().map(|a| format!("who made it ({a})")));
    let licence = licence.as_ref();
    all.extend(licence.map(|l| format!("its licence ({})", l.name())));
    all.extend(changed);
    let based_on = based_on.iter().map(|b| {
        let name = b.name.as_deref().unwrap_or("one without a name");
        let by = b.author.as_ref().map(|a| format!(" by {a}"));
        let licence = b.licence.as_ref().map(|l| format!(", {}", l.name()));
        let (by, licence) = (by.unwrap_or_default(), licence.unwrap_or_default());
        format!("\"{name}\"{by}{licence}")
    });
    let based_on: Vec<String> = based_on.collect();
    if !based_on.is_empty() {
        all.push(format!(
            "the blocks it is based on ({})",
            based_on.join("; ")
        ));
    }
    let last = all.pop().unwrap_or_default();
    match all.is_empty() {
        true => last,
        false => format!("{} and {last}", all.join(", ")),
    }
}

impl Share {
    /// The blocks that the ticked drives need.
    fn needed(&self) -> impl Iterator<Item = usize> + '_ {
        let on = || {
            self.drives
                .iter()
                .filter(|d| d.is_ticked)
                .flat_map(|d| &d.on)
        };
        let all = self.blocks.iter().enumerate();
        all.filter(move |(_, b)| on().any(|k| b.facts.is_of(k)))
            .map(|(i, _)| i)
    }

    /// All that somebody can choose on the page.
    fn asked_for(&self) -> ([bool; 2], Option<String>, Vec<bool>) {
        let drives = self.drives.iter().map(|d| d.is_ticked);
        let ticks = drives.chain(self.blocks.iter().map(|b| b.is_ticked));
        let author = self.with_author.then(|| self.author.clone());
        let names = [self.with_name, self.with_block_names];
        (names, author, ticks.collect())
    }

    fn ticked(&self) -> usize {
        self.drives.iter().filter(|d| d.is_ticked).count()
    }
}

impl TmdsApp {
    // --- giving -----------------------------------------------------------------------------------------------

    /// Shows the page with what goes along.
    pub(super) fn share_track(&mut self, number: u32) {
        self.desk.give.share = self.look_at_track(number);
        if self.desk.give.share.is_some() {
            self.desk.page = Page::Share;
        }
    }

    fn look_at_track(&self, number: u32) -> Option<Share> {
        let (version, name, what, part, own, print, kind) = {
            let session = self.host.shell().session();
            let s = session.state();
            let track = s.doc.built(number)?;
            let record = s.building.record(number)?;
            let kit = s.building.kit()?;
            let part = match kit.games_part(track, record) {
                Ok(p) => {
                    let from: Vec<String> = p.tracks.iter().map(track_title).collect();
                    Ok((!from.is_empty()).then(|| from.join(", ")))
                }
                Err(e) => Err(sentence(&e.message)),
            };
            let all = || track.layout.own().into_iter();
            // Which one it is that can't go along: its name is for this page, and for no log.
            let stays = all().find_map(|(o, _)| Some((o, o.to_give(false).err()?)));
            let part = match stays {
                Some((own, why)) => Err(format!(
                    "Your block \"{}\" can't be given to others: {why}. Without it this would be another track, so it can't be shared.",
                    own.about().name
                )),
                None => part,
            };
            let own = all().map(|(o, count)| OnIt {
                name: o.about().name.clone(),
                author: o.about().author.clone(),
                count,
                tells: tells_of(o),
                is_unsaid: !o.names_its_makers()
                    && (o.about().author.is_some() || o.about().name == NAMELESS),
            });
            (
                session.track_version(number)?,
                track.name.to_string(),
                super::built::list_name(track),
                part,
                own.collect(),
                Print(kit.fingerprint(track)),
                record.kind(),
            )
        };
        let fits = |f: &Facts| is_on(f, print) && is_of(f.kind, kind);
        let index = self.desk.library.index();
        let kept = || index.into_iter().flat_map(Index::kept);
        // Those that somebody has given to the person, or a program has made, are not theirs to give away. Of some nobody has said whose they are.
        let is_theirs = |from: Option<&str>| !matches!(from, Some(FILE | PROGRAM));
        let drive =
            |file: &str, id: Option<&String>, name: &str, f: &Facts, from: Option<&str>| Drive {
                is_unsaid: from != Some(DRIVE),
                file: file.to_owned(),
                id: id.cloned(),
                text: format!("{}, \"{name}\"", f.time_text()),
                // What the track has itself it needs nobody to bring.
                on: match &f.own {
                    Some(own) if f.track != Some(print) => own.blocks.clone(),
                    _ => Vec::new(),
                },
                is_ticked: false,
                bytes: None,
            };
        let stored = kept().filter(|i| i.kind == GHOST && is_theirs(i.from.as_deref()));
        let stored = stored.filter_map(|i| {
            let f = i.ghost.as_ref().filter(|f| fits(f))?;
            Some((
                f,
                drive(&i.file, Some(&i.id), &i.name, f, i.from.as_deref()),
            ))
        });
        let open = self.desk.ghosts.iter().map(|g| &g.held);
        let open = open.filter(|h| {
            let is_stored = self.desk.library.with_file(&h.file.sha1).is_some();
            !is_stored && is_theirs(self.desk.links.whence(&h.file.sha1)) && fits(&h.file.facts)
        });
        let open = open.map(|h| {
            let from = self.desk.links.whence(&h.file.sha1);
            let mut d = drive(&h.file.sha1, None, &h.name, &h.file.facts, from);
            d.bytes = Some(h.file.bytes.clone());
            (&h.file.facts, d)
        });
        let mut drives: Vec<(&Facts, Drive)> = stored.chain(open).collect();
        // The best first; one that never got to the finish last.
        drives.sort_by_key(|(f, _)| (!f.has_finished(), f.retries, f.time));
        let drives: Vec<Drive> = drives.into_iter().map(|(_, d)| d).collect();
        let is_needed = |b: &BlockFacts| drives.iter().flat_map(|d| &d.on).any(|k| b.is_of(k));
        let blocks = kept().filter(|i| i.kind == BLOCK);
        let blocks = blocks.filter_map(|i| {
            let facts = i.block.clone().filter(is_needed)?;
            Some(OwnBlock {
                id: i.id.clone(),
                file: i.file.clone(),
                name: i.name.clone(),
                facts,
                read: None,
                is_ticked: false,
                is_unsaid: false,
                tells: String::new(),
            })
        });
        Some(Share {
            number,
            version,
            name,
            what,
            part,
            with_name: false,
            with_author: false,
            author: String::new(),
            own,
            with_block_names: false,
            blocks: blocks.collect(),
            drives,
            is_wanted: false,
            trouble: None,
        })
    }

    /// Something that was to go along has come out of the library, or can't be read.
    pub(super) fn read_to_share(&mut self, file: &str, bytes: Option<Vec<u8>>) {
        let games = || {
            let rom = self.desk.game.as_ref()?;
            let read = rom.with_views(|rom, vfs| {
                let catalog = Catalog::from_rom(rom, vfs).ok()?;
                Some(GamesShapes::read(vfs, &catalog))
            });
            read.ok()?
        };
        let share = self.desk.give.share.as_ref();
        let is_block = share.is_some_and(|s| s.blocks.iter().any(|b| b.file == file));
        let block = is_block.then(|| {
            let read = bytes.as_deref().and_then(|b| BlockFile::read(b).ok());
            let Some(read) = read else {
                let why = "it can't be read just now".to_owned();
                return (Err(why), false, String::new());
            };
            let is_unsaid = read.licence.is_none();
            let may = may_go(&read, games().as_ref());
            let may = may.map(|()| bytes.clone().unwrap_or_default());
            (may, is_unsaid, tells(&read))
        });
        self.compare_with(file, bytes.as_deref());
        let Some(share) = &mut self.desk.give.share else {
            return;
        };
        if let Some((read, is_unsaid, tells)) = block
            && let Some(b) = share.blocks.iter_mut().find(|b| b.file == file)
        {
            (b.read, b.is_unsaid, b.tells) = (Some(read), is_unsaid, tells);
        }
        if let Some(d) = share.drives.iter_mut().find(|d| d.file == file) {
            if bytes.is_none() {
                (share.is_wanted, d.is_ticked) = (false, false);
                let text = "One of the drives can't be read just now. It is not ticked any more.";
                share.trouble = Some(text.into());
            }
            d.bytes = bytes;
        }
    }

    /// In every frame: what waits for something else.
    pub(super) fn follow_giving(&mut self, ctx: &egui::Context) {
        self.forget_what_is_gone();
        self.read_what_waits();
        self.take_the_track(ctx);
        self.tell_of_taken(ctx);
        let Some(share) = &self.desk.give.share else {
            return;
        };
        let number = share.number;
        let is_same = self.host.shell().session().track_version(number) == Some(share.version);
        if !is_same || self.desk.game.is_none() {
            // Somebody else has changed it, or it is gone: what is on the page is not so any more.
            let is_shown = self.desk.page == Page::Share;
            self.desk.give.share = None;
            if is_shown {
                self.desk.page = Page::Views;
                self.share_track(number);
            }
            return;
        }
        let waits = |d: &Drive| d.is_ticked && d.bytes.is_none();
        let waits = share.drives.iter().any(waits);
        if !share.is_wanted || self.desk.saver.is_busy() {
            return;
        }
        if !waits {
            return self.save_shared(ctx);
        }
        if !self.desk.can_keep()
            && let Some(share) = &mut self.desk.give.share
        {
            // Nobody reads it now. Whoever still wants the file says so again: it is not to come by itself some time later.
            share.is_wanted = false;
            share.trouble = Some(NOT_READ.into());
        }
    }

    /// Another window may have deleted something that is on the page, or that a ghost is to be compared with: nobody ever reads that.
    fn forget_what_is_gone(&mut self) {
        let library = &self.desk.library;
        if library.index().is_none() {
            return;
        }
        let is_there = |id: &str, file: &str| {
            let item = library.with_file(file);
            item.is_some_and(|i| i.id == id && !i.is_in_bin())
        };
        for c in &mut self.desk.give.compared {
            c.with.retain(|(id, file)| is_there(id, file));
        }
        let Some(share) = &mut self.desk.give.share else {
            return;
        };
        share.blocks.retain(|b| is_there(&b.id, &b.file));
        let is_gone = |d: &Drive| d.id.as_ref().is_some_and(|id| !is_there(id, &d.file));
        if share.drives.iter().any(|d| d.is_ticked && is_gone(d)) {
            share.is_wanted = false;
            let text =
                "A drive that you had ticked was deleted in another window. It does not go along.";
            share.trouble = Some(text.into());
        }
        share.drives.retain(|d| !is_gone(d));
    }

    /// Has everything read that is still waited for here. What somebody else has wanted of the same thing meanwhile has come first.
    fn read_what_waits(&mut self) {
        let give = &self.desk.give;
        let share = give.share.iter();
        let blocks = share.clone().flat_map(|s| &s.blocks);
        let blocks = blocks.filter(|b| b.read.is_none()).map(|b| &b.id);
        let drives = share.filter(|s| s.is_wanted).flat_map(|s| &s.drives);
        let drives = drives.filter(|d| d.is_ticked && d.bytes.is_none());
        let drives = drives.filter_map(|d| d.id.as_ref());
        let compared = give.compared.iter().flat_map(|c| &c.with).map(|(id, _)| id);
        let all = blocks.chain(drives).chain(compared);
        let is_asked = |id: &&String| self.desk.wanted.iter().any(|(w, _)| w == *id);
        let new: Vec<String> = all.filter(|id| !is_asked(id)).cloned().collect();
        new.into_iter().for_each(|id| self.want(id, Want::Share));
    }

    fn save_shared(&mut self, ctx: &egui::Context) {
        let Some(share) = &mut self.desk.give.share else {
            return;
        };
        share.is_wanted = false;
        let ticked = share.drives.iter().filter(|d| d.is_ticked);
        let ghosts = ticked.filter_map(|d| d.bytes.clone()).collect();
        let blocks = share.needed().map(|i| &share.blocks[i]);
        let blocks = blocks.filter(|b| b.is_ticked);
        let blocks = blocks.filter_map(|b| b.read.as_ref()?.as_ref().ok().cloned());
        let with = GoesAlong {
            name: share.with_name,
            author: share.with_author.then(|| share.author.clone()),
            block_names: share.with_block_names,
            blocks: blocks.collect(),
            ghosts,
        };
        // Its own name would tell what is not in it.
        let name = match share.with_name {
            true => share.name.clone(),
            false => NO_NAME.to_owned(),
        };
        let made = self.host.shell().session().share_track(share.number, &with);
        match made {
            Ok(made) => {
                say("made a track into a file");
                share.trouble = None;
                self.desk.saver.start(ctx, &name, Kind::Track, made.bytes);
            }
            Err(e) => share.trouble = Some(sentence(&e.message)),
        }
    }

    pub(super) fn share_page(&mut self, ui: &mut egui::Ui) {
        let mut saves = false;
        let is_busy = self.desk.saver.is_busy();
        let Some(share) = &mut self.desk.give.share else {
            self.desk.page = Page::Views;
            return;
        };
        let before = share.asked_for();
        let page = egui::ScrollArea::vertical().id_salt("share");
        page.auto_shrink([false, false]).show(ui, |ui| {
            ui.heading("Share this track");
            let wrapped = |ui: &mut egui::Ui, text: &str| {
                ui.add(egui::Label::new(text).wrap());
            };
            wrapped(ui, &format!("\"{}\". {}.", share.name, share.what));
            ui.add_space(6.0);
            let from = match &share.part {
                Err(why) => {
                    ui.add(egui::Label::new(egui::RichText::new(why).strong()).wrap());
                    return;
                }
                Ok(from) => from,
            };
            wrapped(ui, "This makes one small file, which you send to a friend yourself. They add it here as they add their game. Then they can see the track, drive on it and keep it.");
            match from {
                Some(from) => wrapped(ui, &format!(
                    "This track goes on from {from}. That part is not in the file: whoever opens it needs their own game, which has it.",
                )),
                None => wrapped(ui, "Whoever opens it needs their own game: the blocks come from there."),
            }
            ui.add_space(8.0);
            ui.strong("What goes along with the blocks");
            ui.checkbox(&mut share.with_name, "Its name");
            ui.checkbox(&mut share.with_author, "Who has built it");
            if share.with_author {
                let field = egui::TextEdit::singleline(&mut share.author);
                let field = field.char_limit(MAX_NAME).hint_text("What you want to be called");
                ui.add(crate::widgets::in_the_middle(ui, field.desired_width(240.0)));
            }
            if !share.own.is_empty() {
                ui.add_space(8.0);
                ui.strong("Blocks of your own on it");
                wrapped(ui, "Only what you have done to the game's blocks goes along. Your friend's own game makes the blocks from that.");
                for b in &share.own {
                    wrapped(ui, &format!("\"{}\", in {}.", b.name, places(b.count)));
                    if let Some(tells) = &b.tells {
                        wrapped(ui, tells);
                    }
                }
                let mine: Vec<&OnIt> = share.own.iter().filter(|b| b.tells.is_none()).collect();
                if mine.iter().any(|b| b.is_unsaid) {
                    wrapped(ui, "Nobody has said whether others may have all of them. Share the track only if they are yours, or if whoever made them agrees.");
                }
                if !mine.is_empty() {
                    let by = mine.iter().any(|b| b.author.is_some());
                    let text = match (mine.len(), by) {
                        (1, false) => "What this block is called",
                        (1, true) => "What this block is called, and who made it",
                        (_, false) => "What these blocks are called",
                        (_, true) => "What these blocks are called, and who made them",
                    };
                    ui.checkbox(&mut share.with_block_names, text);
                }
            }
            ui.add_space(8.0);
            ui.strong("Your drives on it");
            if share.drives.iter().all(|d| d.is_unsaid) {
                wrapped(ui, "There is none of yours on the track as it is now. In the builder, \"Race it\" under \"More\" makes one.");
            } else {
                wrapped(ui, "Your friend can watch the ones you tick, and race against them. The names you have given them and the day stay here.");
            }
            let is_full = share.ticked() >= MAX_SHARED_GHOSTS;
            let list = |ui: &mut egui::Ui, drives: &mut [Drive], is_unsaid: bool| {
                for d in drives.iter_mut().filter(|d| d.is_unsaid == is_unsaid) {
                    let is_free = d.is_ticked || !is_full;
                    let tick = egui::Checkbox::new(&mut d.is_ticked, &d.text);
                    ui.add_enabled(is_free, tick);
                }
            };
            list(ui, &mut share.drives, false);
            if share.drives.iter().any(|d| d.is_unsaid) {
                ui.add_space(8.0);
                ui.strong("Nobody has said whose these are");
                wrapped(ui, "Tick one only if you have driven it yourself, or if whoever has agrees.");
                list(ui, &mut share.drives, true);
            }
            if is_full {
                ui.weak(format!("{MAX_SHARED_GHOSTS} drives is the most."));
            }
            let needed: Vec<usize> = share.needed().collect();
            let all_known = share.drives.iter().filter(|d| d.is_ticked).all(|d| {
                d.on.iter().all(|k| share.blocks.iter().any(|b| b.facts.is_of(k)))
            });
            if !needed.is_empty() || !all_known {
                ui.add_space(8.0);
                ui.strong("Blocks of your own");
                wrapped(ui, "A drive that you have ticked was made on a block of your own. Without that block your friend can't watch it, and the file says so.");
            }
            for i in needed {
                let b = &mut share.blocks[i];
                match &b.read {
                    None => drop(ui.weak(format!("\"{}\" is being read.", b.name))),
                    Some(Err(why)) => {
                        wrapped(ui, &format!("\"{}\" can't go along: {why}.", b.name));
                    }
                    Some(Ok(_)) => {
                        ui.checkbox(&mut b.is_ticked, format!("The block \"{}\"", b.name));
                        wrapped(ui, &b.tells);
                        if b.is_unsaid {
                            wrapped(ui, "Nobody has said yet whether others may have it: tick it only if it is yours.");
                        }
                    }
                }
            }
            if !all_known {
                wrapped(ui, "The block of one drive isn't in your library, so it can't go along.");
            }
            ui.add_space(8.0);
            let is_unnamed = share.with_author && clean_text(&share.author).is_empty();
            let high = ui.spacing().interact_size.y.max(32.0);
            let text = egui::RichText::new(SAVE).strong();
            let button = egui::Button::new(text).fill(crate::tracks::DRIVE);
            let button = button.min_size(egui::vec2(160.0, high));
            let is_ready = !is_busy && !share.is_wanted && !is_unnamed;
            saves = ui.add_enabled(is_ready, button).clicked();
            if is_unnamed {
                ui.weak("Type what you want to be called, or take that tick away.");
            }
            if share.is_wanted {
                ui.weak("A drive is being read out of your library.");
            }
            if let Some(why) = &share.trouble {
                let color = ui.visuals().error_fg_color;
                ui.add(egui::Label::new(egui::RichText::new(why).color(color)).wrap());
            }
            ui.add_space(4.0);
            ui.add(egui::Label::new(egui::RichText::new("Never in the file: anything out of the game itself, your times, earlier states of the track, and where anything is on your device.").weak()).wrap());
        });
        if share.is_wanted && share.asked_for() != before {
            // What was asked for was another file.
            share.is_wanted = false;
            share.trouble = Some(CHOSEN_ANEW.into());
        }
        if saves {
            share.is_wanted = true;
            share.trouble = None;
            ui.ctx().request_repaint();
        }
    }

    // --- taking -----------------------------------------------------------------------------------------------

    /// Somebody wants the track whose page is open.
    pub(in crate::app) fn wants_track(&mut self, one: Rc<TrackFromFile>) {
        let file = self.desk.single.as_ref().map(|s| s.name.as_str());
        let stem = file.map(|n| n.rsplit_once('.').map_or(n, |(stem, _)| stem));
        // What we call one that is to have no name says nothing.
        let stem = stem.filter(|s| !s.starts_with(NO_NAME));
        let name = stem.map(|s| clean_text(&s.replace('_', " ")));
        self.desk.give.takes = Some(Takes {
            track: one,
            name,
            since: Instant::now(),
            is_said: false,
        });
        // The blocks come with that view, and only then the track can come into the project.
        self.show_first_view();
    }

    /// As soon as everything of the library is there: it may have this track already. One that doesn't answer is not waited for longer than anywhere else.
    fn take_the_track(&mut self, ctx: &egui::Context) {
        let has_blocks = {
            let session = self.host.shell().session();
            session.state().building.kit().is_some()
        };
        let library = &self.desk.library;
        let waits = library.is_busy() || self.desk.can_keep() && self.next_track().is_some();
        let Some(takes) = &mut self.desk.give.takes else {
            return;
        };
        if waits || !has_blocks {
            if !takes.is_said && takes.since.elapsed() > SAY_AFTER {
                takes.is_said = true;
                let why = if has_blocks { NO_ANSWER } else { NO_BLOCKS };
                self.warn(why.into(), None);
            }
            return ctx.request_repaint_after(LOOK_EVERY);
        }
        let Some(Takes { track, name, .. }) = self.desk.give.takes.take() else {
            return;
        };
        let one = track;
        let is_over = |t: &str| t == NO_ANSWER || t == NO_BLOCKS;
        self.desk.notices.retain(|n| !is_over(&n.text));
        let brought = {
            let mut session = self.host.shell().session();
            let brought = session.bring_shared(&one, name.as_deref(), Caller::Person);
            brought.map(|(number, is_new)| {
                let s = session.state();
                let track = s.doc.built(number).zip(s.building.record(number));
                let race = s.building.kit().zip(track).and_then(|(kit, (t, record))| {
                    // One out of another game is looked at in the builder first: a gap can be left in it, and nobody has driven there.
                    let is_whole = !one.is_converted() && kit.missing_in(t, record).is_empty();
                    is_whole.then(|| kit.source(t, record))
                });
                let name = s.doc.built(number).map(|t| t.name.to_string());
                (number, is_new, race, name.unwrap_or_default())
            })
        };
        let (number, is_new, race, name) = match brought {
            Ok(b) => b,
            Err(e) => return self.warn(sentence(&e.message), None),
        };
        say("took a track out of a file");
        let (blocks, trouble) = self.keep_its_blocks(&one);
        // As if somebody had added each of these files: a drive that is there already is not there twice.
        let mut drives = Vec::new();
        for bytes in &one.ghosts {
            let Some(g) = super::on_track::whole_ghost("From a friend.ghost", bytes.clone()) else {
                continue;
            };
            drives.push(g.sha1.clone());
            self.compare_and_add(g);
        }
        // What has become of it only the storage can say.
        self.desk.give.told = Some(Told {
            number,
            is_new,
            name,
            drives,
            blocks,
            trouble,
            since: Instant::now(),
        });
        match race {
            Some(on) => {
                self.show_first_view();
                for v in &mut self.source_views {
                    v.open_track(on);
                }
            }
            // It has no start or no finish yet.
            None => self.show_track_here(number),
        }
    }

    /// Adds a ghost, unless the same drive is here already. One's own that comes back out of a file has lost its day and its name, so it is another file: what is compared is the
    /// recording. Those in the library have to be read for that.
    fn compare_and_add(&mut self, ghost: WholeGhost) {
        let open = self.desk.ghosts.iter().map(|g| &g.held.file);
        let mut open = open.filter(|f| f.sha1 != ghost.sha1);
        if open.any(|f| is_same_recording(&f.bytes, &ghost.bytes)) {
            return;
        }
        let kept = self.desk.library.index().into_iter().flat_map(Index::kept);
        let kept = kept.filter(|i| i.kind == GHOST && self.desk.can_keep());
        let could = kept.filter(|i| {
            let facts = i.ghost.as_ref();
            facts.is_some_and(|f| could_be_the_same(f, &ghost.facts))
        });
        let with = could.map(|i| (i.id.clone(), i.file.clone())).collect();
        self.desk.give.compared.push(Compared { ghost, with });
    }

    /// One of the library has been read, or can't be. `None`: then nobody knows, and the ghost comes in.
    fn compare_with(&mut self, file: &str, bytes: Option<&[u8]>) {
        self.desk.give.compared.retain_mut(|c| {
            let before = c.with.len();
            c.with.retain(|(_, f)| f != file);
            let is_it = c.with.len() < before;
            !(is_it && bytes.is_some_and(|b| is_same_recording(b, &c.ghost.bytes)))
        });
    }

    /// Those that are like none in the library go the way of every file that is added.
    fn add_compared(&mut self) {
        let has_answers = self.desk.can_keep();
        let all = std::mem::take(&mut self.desk.give.compared);
        let (new, wait) = all
            .into_iter()
            .partition::<Vec<_>, _>(|c| c.with.is_empty() || !has_answers);
        self.desk.give.compared = wait;
        for c in new {
            if self.keeps_ghosts() {
                self.desk.links.say_it_elsewhere(&c.ghost.sha1);
            }
            let number = self.desk.by_hand_from;
            self.desk.ghosts_waiting.push_back((c.ghost, number));
        }
    }

    /// Says what has become of a track that was taken, once the storage has answered to all of it: not before.
    fn tell_of_taken(&mut self, ctx: &egui::Context) {
        self.add_compared();
        let desk = &self.desk;
        let Some(told) = &desk.give.told else {
            return;
        };
        let library = &desk.library;
        let track = match (told.is_new, library.keeps_new()) {
            (false, _) => Some(true),
            (true, false) => Some(false),
            (true, true) => desk.built.is_track_stored(told.number),
        };
        let waits = track.is_none()
            || library.is_changing()
            || !desk.ghosts_waiting.is_empty()
            || !desk.give.compared.is_empty();
        if waits && told.since.elapsed() < TELL_AFTER {
            return ctx.request_repaint_after(LOOK_EVERY);
        }
        let name = &told.name;
        let mut text = match (told.is_new, track) {
            (false, _) => format!("You have this track already: \"{name}\"."),
            (true, Some(true)) => {
                format!("\"{name}\" is in your library now, among the tracks you have built.")
            }
            (true, None) => format!("\"{name}\" is open. It is not stored yet."),
            (true, Some(false)) => {
                let how = match library.keeps() {
                    true => "",
                    false => " On the page Library you can have your tracks stored.",
                };
                format!("\"{name}\" is open, but not stored: it goes with this window.{how}")
            }
        };
        let is_kept = |file: &String| library.with_file(file).is_some_and(|i| !i.is_in_bin());
        match told.drives.iter().filter(|f| is_kept(f)).count() {
            0 => {}
            1 => text.push_str(" The drive that came with it is in your library, too."),
            n => text.push_str(&format!(
                " {n} drives that came with it are in your library, too."
            )),
        }
        for (file, name) in &told.blocks {
            text.push_str(&match is_kept(file) {
                true => format!(" Its block \"{name}\" is in your library as well."),
                false => format!(" Its block \"{name}\" is not stored."),
            });
        }
        text.push_str(&told.trouble);
        let is_bad = track != Some(true);
        let is_all_kept = told.trouble.is_empty() && told.blocks.iter().all(|(f, _)| is_kept(f));
        self.desk.give.told = None;
        self.name_it(text, is_bad, vec![Do::OpenLibrary]);
        if is_all_kept {
            self.only_confirms();
        }
    }

    /// *Keep this block*: one that has come with a track goes into the library, to build with it elsewhere. What came of it is said when it has come, as with every single file.
    pub(in crate::app) fn keep_from_a_track(&mut self, file: &BlockFile) {
        let facts = self.facts_of_block(file);
        let same = |i: &&crate::library::index::Item| {
            i.block.as_ref().is_some_and(|b| b.has_same_shapes(&facts))
        };
        let there = self.desk.library.index().into_iter().flat_map(Index::kept);
        let name = there.into_iter().find(same).map(|i| i.name.clone());
        if let Some(name) = name {
            let text = format!("You have this block already: \"{name}\".");
            self.name_it(text, false, vec![Do::OpenLibrary]);
            return self.only_confirms();
        }
        if !self.desk.library.keeps_new() {
            let text = "Your library stores nothing at the moment, so this block can't be kept. It stays on the track.";
            return self.warn(text.into(), Some(Do::OpenLibrary));
        }
        let mut file = file.clone();
        self.settle_id(&mut file, None);
        if let Err(why) = self.keep_block(&file, None) {
            self.warn(why, Some(Do::OpenLibrary));
        }
    }

    /// The blocks that its drives were made on: the hashes and names of those that are on their way into the library, and what is to be said about the others.
    fn keep_its_blocks(&mut self, one: &TrackFromFile) -> (Vec<(String, String)>, String) {
        let (mut all, mut trouble) = (Vec::new(), String::new());
        for bytes in &one.blocks {
            let Ok(file) = BlockFile::read(bytes) else {
                continue;
            };
            let facts = self.facts_of_block(&file);
            let same = |b: &BlockFacts| b.has_same_shapes(&facts);
            let index = self.desk.library.index().into_iter();
            let is_there = index
                .flat_map(Index::kept)
                .any(|i| i.block.as_ref().is_some_and(same));
            if is_there {
                continue;
            }
            let written = file.write().map(|b| sha1_smol::Sha1::from(b).digest());
            let kept = match self.desk.library.keeps_new() {
                true => self.keep_block(&file, None),
                false => Err("Blocks are only used out of your library, and that stores nothing at the moment.".into()),
            };
            match (kept, written) {
                // As the library calls it: there may have been another one of that name.
                (Ok(name), Ok(hash)) => all.push((hash.to_string(), name)),
                (Err(why), _) => trouble.push_str(&format!(
                    " Its block \"{}\" could not be stored: {why}",
                    file.name
                )),
                (Ok(_), Err(_)) => {}
            }
        }
        (all, trouble)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "give_rules_tests.rs"]
mod tests;
