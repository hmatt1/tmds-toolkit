//! Giving a track to somebody else as one file, and taking one: a part of `flow.rs` (`docs/studio/track-builder.md` 4.6).
//!
//! **Nothing of the person goes along that they have not ticked,** and nothing is ticked to begin with. What is the game's never does. What a file from somebody else becomes is a track like
//! any other, with a new id; its drives and blocks go the way of every file that is added.
//!
//! The name of a track is never logged ([`TmdsApp::name_it`]).

use std::rc::Rc;

use eframe::egui;
use tmds_core::blocks::{BlockFile, FromTheGame, GamesShapes, Licence};
use tmds_core::pieces::Catalog;
use tmds_core::tracks::TrackKind;
use tmds_session::Caller;
use tmds_session::build::{GoesAlong, MAX_SHARED_GHOSTS, TrackFromFile};
use tmds_session::{MAX_NAME, clean_text, track_title};

use super::{Do, Page, TmdsApp, Want, say};
use crate::library::block_facts::{BlockFacts, DrivenOn};
use crate::library::ghost::{Facts, Print, RaceKind};
use crate::library::index::{BLOCK, FILE, GHOST, Index, PROGRAM};
use crate::save::Kind;
use crate::viewers::track::sentence;

/// What the file is called if the track's name is not to go along.
const NO_NAME: &str = "Track_for_a_friend";
/// The button, here and in the builder.
pub const SAVE: &str = "Save the file";

/// A drive of the person's on the track as it is now.
struct Drive {
    /// The hash of its file.
    file: String,
    /// Its thing in the library. `None`: it is only open.
    id: Option<String>,
    text: String,
    /// The blocks of one's own that it was driven on.
    on: Vec<DrivenOn>,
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
    read: Option<Result<Vec<u8>, &'static str>>,
    is_ticked: bool,
    /// Nobody has said yet whether others may have it.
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
    drives: Vec<Drive>,
    blocks: Vec<OwnBlock>,
    /// It is saved as soon as everything has been read.
    is_wanted: bool,
    trouble: Option<String>,
}

#[derive(Default)]
pub struct Give {
    share: Option<Share>,
    /// A track out of a file that is to come into the project as soon as that knows what is there, and what the file is called.
    takes: Option<(Rc<TrackFromFile>, Option<String>)>,
}

fn is_of(kind: Option<RaceKind>, track: TrackKind) -> bool {
    kind.unwrap_or(RaceKind::Race).is_of(track)
}

fn is_on(facts: &Facts, print: Print) -> bool {
    match &facts.own {
        Some(own) => own.plain == print,
        None => facts.track == Some(print),
    }
}

/// Whether this block may go along, by the rule for sharing one (`docs/studio/own-blocks.md` 1.1).
fn may_go(file: &BlockFile, games: Option<&GamesShapes>) -> Result<(), &'static str> {
    if matches!(file.licence, Some(Licence::Ask | Licence::Other(_))) {
        return Err("whoever made it wants to be asked first");
    }
    match file.origin(games).answer() {
        FromTheGame::NothingFound => Ok(()),
        FromTheGame::Yes => Err("it was made from something of the game"),
        FromTheGame::NobodyCanSay => {
            Err("nobody can tell whether something of the game is in its look")
        }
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
            self.read_blocks_to_share();
        }
    }

    fn look_at_track(&self, number: u32) -> Option<Share> {
        let (version, name, what, part, print, kind) = {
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
            (
                session.track_version(number)?,
                track.name.to_string(),
                super::built::list_name(track),
                part,
                Print(kit.fingerprint(track)),
                record.kind(),
            )
        };
        let fits = |f: &Facts| is_on(f, print) && is_of(f.kind, kind);
        let index = self.desk.library.index();
        let kept = || index.into_iter().flat_map(Index::kept);
        // Those that somebody has given to the person, or a program has made, are not theirs to give away.
        let is_theirs = |from: Option<&str>| !matches!(from, Some(FILE | PROGRAM));
        let drive = |file: &str, id: Option<&String>, name: &str, f: &Facts| Drive {
            file: file.to_owned(),
            id: id.cloned(),
            text: format!("{}, \"{name}\"", f.time_text()),
            on: f.own.as_ref().map_or_else(Vec::new, |o| o.blocks.clone()),
            is_ticked: false,
            bytes: None,
        };
        let stored = kept().filter(|i| i.kind == GHOST && is_theirs(i.from.as_deref()));
        let stored = stored.filter_map(|i| {
            let f = i.ghost.as_ref().filter(|f| fits(f))?;
            Some((f, drive(&i.file, Some(&i.id), &i.name, f)))
        });
        let open = self.desk.ghosts.iter().map(|g| &g.held);
        let open = open.filter(|h| {
            let is_stored = self.desk.library.with_file(&h.file.sha1).is_some();
            !is_stored && is_theirs(self.desk.links.whence(&h.file.sha1)) && fits(&h.file.facts)
        });
        let open = open.map(|h| {
            let mut d = drive(&h.file.sha1, None, &h.name, &h.file.facts);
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
            blocks: blocks.collect(),
            drives,
            is_wanted: false,
            trouble: None,
        })
    }

    /// Whether a block may go along only its file tells.
    fn read_blocks_to_share(&mut self) {
        let blocks = self.desk.give.share.iter().flat_map(|s| &s.blocks);
        let ids: Vec<String> = blocks.map(|b| b.id.clone()).collect();
        ids.into_iter().for_each(|id| self.want(id, Want::Share));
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
                return (Err("it can't be read just now"), false);
            };
            let is_unsaid = read.licence.is_none();
            let may = may_go(&read, games().as_ref());
            (may.map(|()| bytes.clone().unwrap_or_default()), is_unsaid)
        });
        let Some(share) = &mut self.desk.give.share else {
            return;
        };
        if let Some((read, is_unsaid)) = block
            && let Some(b) = share.blocks.iter_mut().find(|b| b.file == file)
        {
            (b.read, b.is_unsaid) = (Some(read), is_unsaid);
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
        self.take_the_track();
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
        if share.is_wanted && !share.drives.iter().any(waits) && !self.desk.saver.is_busy() {
            self.save_shared(ctx);
        }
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
        let (mut leaves, mut saves) = (false, false);
        let is_busy = self.desk.saver.is_busy();
        let Some(share) = &mut self.desk.give.share else {
            self.desk.page = Page::Views;
            return;
        };
        let page = egui::ScrollArea::vertical().id_salt("share");
        page.auto_shrink([false, false]).show(ui, |ui| {
            leaves = ui.button("Back").clicked();
            ui.add_space(4.0);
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
                ui.add(field.desired_width(240.0));
            }
            ui.add_space(8.0);
            ui.strong("Your drives on it");
            if share.drives.is_empty() {
                wrapped(ui, "There is none on the track as it is now. In the builder, \"Race it\" under \"More\" makes one.");
            } else {
                wrapped(ui, "Your friend can watch the ones you tick, and race against them. The names you have given them and the day stay here.");
            }
            let is_full = share.ticked() >= MAX_SHARED_GHOSTS;
            for d in &mut share.drives {
                let is_free = d.is_ticked || !is_full;
                let tick = egui::Checkbox::new(&mut d.is_ticked, &d.text);
                ui.add_enabled(is_free, tick);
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
                        wrapped(ui, "It goes along whole, with its name and who made it.");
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
            if let Some(why) = &share.trouble {
                let color = ui.visuals().error_fg_color;
                ui.add(egui::Label::new(egui::RichText::new(why).color(color)).wrap());
            }
            ui.add_space(4.0);
            ui.add(egui::Label::new(egui::RichText::new("Never in the file: your times, earlier states of the track, and where anything is on your device.").weak()).wrap());
        });
        if saves {
            share.is_wanted = true;
            let waits = share.drives.iter();
            let waits = waits.filter(|d| d.is_ticked && d.bytes.is_none());
            let ids: Vec<String> = waits.filter_map(|d| d.id.clone()).collect();
            ids.into_iter().for_each(|id| self.want(id, Want::Share));
            ui.ctx().request_repaint();
        }
        if leaves {
            self.desk.page = Page::Views;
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
        self.desk.give.takes = Some((one, name));
        // The blocks come with that view, and only then the track can come into the project.
        self.show_first_view();
    }

    /// As soon as everything of the library is there: it may have this track already.
    fn take_the_track(&mut self) {
        if self.desk.give.takes.is_none() || self.desk.library.is_busy() {
            return;
        }
        let has_blocks = {
            let session = self.host.shell().session();
            session.state().building.kit().is_some()
        };
        if !has_blocks || self.next_track().is_some() {
            return;
        }
        let Some((one, name)) = self.desk.give.takes.take() else {
            return;
        };
        let brought = {
            let mut session = self.host.shell().session();
            let brought = session.bring_shared(&one, name.as_deref(), Caller::Person);
            brought.map(|(number, is_new)| {
                let s = session.state();
                let track = s.doc.built(number).zip(s.building.record(number));
                let race = s.building.kit().zip(track).and_then(|(kit, (t, record))| {
                    let is_whole = kit.missing_in(t, record).is_empty();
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
        let keeps = self.desk.library.keeps_new();
        let mut text = match (is_new, keeps) {
            (false, _) => format!("You have this track already: \"{name}\"."),
            (true, true) => {
                format!("\"{name}\" is in your library now, among the tracks you have built.")
            }
            (true, false) => format!(
                "\"{name}\" is open. It is not stored, and goes with this window. On the page Library you can have your tracks stored."
            ),
        };
        text.push_str(&self.keep_its_blocks(&one));
        // As if somebody had added each of these files: what is there already is not there twice.
        let mut stored = 0;
        for bytes in &one.ghosts {
            let Some(g) = super::on_track::whole_ghost("From a friend.ghost", bytes.clone()) else {
                continue;
            };
            if self.desk.library.with_file(&g.sha1).is_some() {
                continue;
            }
            if self.keeps_ghosts() {
                self.desk.links.say_it_elsewhere(&g.sha1);
                stored += 1;
            }
            let number = self.desk.by_hand_from;
            self.desk.ghosts_waiting.push_back((g, number));
        }
        match stored {
            0 => {}
            1 => text.push_str(" The drive that came with it is there, too."),
            n => text.push_str(&format!(
                " The {n} drives that came with it are there, too."
            )),
        }
        self.name_it(text, false, vec![Do::OpenLibrary]);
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

    /// The blocks that its drives were made on. What is to be said about them.
    fn keep_its_blocks(&mut self, one: &TrackFromFile) -> String {
        let mut text = String::new();
        for bytes in &one.blocks {
            let Ok(file) = BlockFile::read(bytes) else {
                continue;
            };
            let facts = BlockFacts::of(&file);
            let same = |b: &BlockFacts| {
                (&b.stands_for, &b.ground, &b.raised)
                    == (&facts.stands_for, &facts.ground, &facts.raised)
            };
            let index = self.desk.library.index().into_iter();
            let is_there = index
                .flat_map(Index::kept)
                .any(|i| i.block.as_ref().is_some_and(same));
            if is_there {
                continue;
            }
            let kept = match self.desk.library.keeps_new() {
                true => self.keep_block(&file, None),
                false => Err("Blocks are only used out of your library, and that stores nothing at the moment.".into()),
            };
            match kept {
                Ok(()) => text.push_str(&format!(
                    " Its block \"{}\" is in your library as well.",
                    file.name
                )),
                Err(why) => text.push_str(&format!(
                    " Its block \"{}\" could not be stored: {why}",
                    file.name
                )),
            }
        }
        text
    }
}
