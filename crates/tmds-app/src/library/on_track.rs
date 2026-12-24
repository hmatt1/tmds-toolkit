//! One ghost, in two places: in the library, which keeps it, and on its track, where the session has it. A part of `flow.rs`.
//!
//! - **What is driven and kept** goes into the library at once, if the box says so.
//! - **When a track is open,** the newest ghosts of it that are in the library are put there. The older ones come when they are wanted.
//! - **Whatever the person does in one place happens in the other:** a new name, removing, which leads into the recycle bin (`bin.rs`), Ctrl+Z, bringing
//!   back.
//! - **What a program does on the track stays there.** The library follows only the person ([`tmds_session::Session::hands`]).
//!
//! The two are compared in every frame ([`TmdsApp::follow_ghosts`]), whoever has changed something. A [`Link`] holds a number of the session and a file of the library together, and what both were called when they were the same.

use std::cell::OnceCell;
use std::collections::BTreeMap;

use tmds_core::ghosts::TrackLayout;
use tmds_core::tracks::{PlaceOptions, TrackKind, TrackLibrary, TrackSource};
use tmds_session::{
    Caller, Check, Command, GhostKey, GhostLook, GhostsFollow, GhostsRemove, GhostsSet, MAX_SHOWN,
    Moment, PlaybackSeek, Stored, Wish, drive_number,
};

use super::*;
use crate::library::ghost::{self, Facts, Look, Print, Prints};

/// Ghosts out of the library that are on their track when it is opened: the newest. More would fill it, and the bar under the picture, which has
/// two buttons for each.
const HERE_AT_MOST: usize = 5;

/// The number of a link whose ghost has become another one before the library was done with it. No ghost has it.
const REPLACED: u32 = 0;

pub struct Link {
    number: u32,
    /// The hash of its file.
    file: String,
    /// What it is called on the track, and in the library, which takes fewer letters.
    names: [String; 2],
    /// It is not on the track any more, and does not come back by itself.
    gone: bool,
    /// Only of one that is [`REPLACED`]: it was not the person who has kept the run again. The library keeps this one, and it does not come onto the track beside the new one by itself.
    by_another: bool,
    /// How it looks, as the library has it. `None` while that is not known: it is not kept, or was not until now.
    look: Option<GhostLook>,
}

/// After how long looks that could not be stored are tried again.
const LOOKS_AGAIN: Duration = Duration::from_secs(5);

/// A ghost that somebody wants to see on its track. It may still have to be read.
pub struct Watch {
    file: String,
    on: TrackSource,
    /// From the start, at once.
    play: bool,
}

/// What only the comparison needs.
#[derive(Default)]
pub struct Links {
    all: Vec<Link>,
    /// While the game is closed: the numbers and files of those that were on their tracks.
    waiting: Vec<(u32, String)>,
    watch: Option<Watch>,
    /// Which races a ghost can be of, by the hash of its file.
    places: HashMap<String, Vec<TrackSource>>,
    /// Files that do not belong on their track after all.
    misfits: HashSet<String>,
    /// Ghosts of which the person has the file: nothing is lost with ours.
    pub have_files: HashSet<String>,
    /// What happens to these is said under the picture, and not above it as well.
    quiet: HashSet<String>,
    /// The race of which all ghosts are wanted, and not only the newest.
    all_of: Option<TrackSource>,
    /// The session's state and the library's in which every look was the same in both.
    looks_at: (u64, u64),
    /// They could not be stored: when to try again.
    looks_again: Option<Instant>,
    /// Drives that Ctrl+Z has taken off their track: their numbers and files. Also while the game is closed.
    undone: BTreeMap<u32, String>,
    /// The list in which it is known where all ghosts belong ([`crate::library::Library::lists`]).
    places_in: Option<u64>,
    /// The retries of drives on platform tracks whose files were read for them, by the files' hashes; `None`: the file does not say it.
    retries: HashMap<String, Option<u32>>,
    /// The name of the stored file that is being read for that, and the list in which all are known or were asked for.
    reads: Option<String>,
    retries_in: Option<u64>,
    /// Looks that were not stored yet when the game was closed, by the ghosts' files.
    late_looks: BTreeMap<String, Option<serde_json::Value>>,
    /// The hashes of the files of copies, by their numbers.
    copies: HashMap<u32, String>,
    /// Files that programs have made and the person has not kept: nothing stores them by itself, also when the game was closed since.
    by_programs: HashSet<String>,
    /// With more links than this it is worth looking which of them lead nowhere any more.
    tidy_at: usize,
}

/// In a browser nobody joins, and what is only about programs takes no room there.
const NO_PROGRAMS: bool = cfg!(target_arch = "wasm32");

/// So few links need no tidying.
const FEW_LINKS: usize = 50;
/// What the person has done with ghosts on the track, for the library to follow: all of one frame together.
#[derive(Default)]
struct Follows {
    goes: Vec<(Item, Leaving, &'static str)>,
    back: Vec<Meant>,
    /// Those that were only open. There may be no other copy.
    closed: Vec<Held>,
    /// The same, but they are in the recycle bin.
    binned: Vec<Meant>,
}

#[cfg(test)]
impl Links {
    pub fn count(&self) -> usize {
        self.all.len()
    }

    /// As if enough time had gone by.
    pub fn try_looks_now(&mut self) {
        if let Some(at) = &mut self.looks_again {
            *at = Instant::now();
        }
    }
}

impl Links {
    /// Another game, or none.
    pub fn close(&mut self) {
        let there = self.all.drain(..).filter(|l| !l.gone);
        self.waiting.extend(there.map(|l| (l.number, l.file)));
        self.places.clear();
        self.places_in = None;
        self.retries_in = None;
        self.watch = None;
    }

    /// One that was taken off its track is wanted there again.
    pub fn comes_again(&mut self, file: &str) {
        self.all.retain(|l| l.file != file || !l.gone);
    }

    /// Whether looks wait that could not be stored.
    pub fn looks_wait(&self) -> bool {
        self.looks_again.is_some() || !self.late_looks.is_empty()
    }

    /// Whether what has happened to this file has been said elsewhere.
    pub fn was_quiet(&mut self, file: &str) -> bool {
        self.quiet.remove(file)
    }

    fn of(&self, file: &str) -> Option<&Link> {
        self.all.iter().find(|l| l.file == file)
    }

    /// This file is deleted: the numbers of ghosts that had it and are not on their track any more.
    pub fn let_go_of(&mut self, file: &str) -> Vec<u32> {
        let is_gone = |l: &&Link| l.gone && l.file == file;
        let mut numbers: Vec<u32> = self.all.iter().filter(is_gone).map(|l| l.number).collect();
        self.all.retain(|l| !(l.gone && l.file == file));
        let undone = self.undone.iter().filter(|(_, f)| *f == file);
        numbers.extend(undone.map(|(n, _)| *n));
        self.undone.retain(|_, f| f != file);
        numbers
    }
}

/// Whether the person has done that, whom the library follows. Nobody else: no program, nor what happens by itself ([`Caller::Start`]). In a browser it is always the person.
fn is_persons(who: Option<Caller>) -> bool {
    NO_PROGRAMS || who == Some(Caller::Person)
}

/// What a file is as a ghost, with all of it.
pub fn whole_ghost(name: &str, bytes: Vec<u8>) -> Option<WholeGhost> {
    let Look::Ghost(facts) = ghost::look(&bytes) else {
        return None;
    };
    Some(WholeGhost {
        facts,
        name: name.to_owned(),
        sha1: sha1_smol::Sha1::from(&bytes).digest().to_string(),
        bytes,
    })
}

/// Places a race to find out its fingerprint. What that takes is read with the first one.
pub fn prints(rom: Rc<RomSource>) -> Prints {
    let library = OnceCell::new();
    Box::new(move |t| {
        let print = rom.with_views(|rom, vfs| {
            let library = library.get_or_init(|| TrackLibrary::from_rom(rom, vfs).ok());
            let track = library.as_ref()?.load(vfs, t, PlaceOptions::default());
            Some(Print(TrackLayout::of(&track.ok()?).fingerprint()))
        });
        print.ok().flatten()
    })
}

/// A ghost in the library, or one that is only open.
struct Known {
    file: String,
    /// Its id in the library.
    stored: Option<String>,
}

impl TmdsApp {
    /// Compares the two places. In every frame.
    pub(super) fn follow_ghosts(&mut self, ctx: &egui::Context) {
        self.host.keeping = self.desk.library.is_changing();
        self.follow_settings(ctx);
        self.compare_both();
        self.know_copies();
        self.host.only_open = self.only_open();
        let library = &self.desk.library;
        let those = |is_there: &dyn Fn(&str) -> bool| {
            let undone = self.desk.links.undone.iter();
            let there = undone.filter(|(_, f)| is_there(f));
            there.map(|(n, _)| *n).collect()
        };
        let binned = those(&|f| library.binned_with(f).is_some());
        // On its way into the bin, or it could not be moved: it is not lost either.
        let kept = those(&|f| library.with_file(f).is_some());
        self.host.shell().session().set_safe(binned, kept);
        self.host.looks_wait = self.desk.links.looks_wait();
    }

    /// Tells the session whether the files of its copies are known here.
    fn know_copies(&mut self) {
        let desk = &mut self.desk;
        let mut session = self.host.shell().session();
        for (number, file) in session.copies() {
            let hash = || sha1_smol::Sha1::from(&file[..]).digest().to_string();
            let hash = desk.links.copies.entry(number).or_insert_with(hash);
            // In the recycle bin it is not lost either.
            let library = &desk.library;
            let is_known = library.with_file(hash).is_some()
                || library.binned_with(hash).is_some()
                || desk.links.have_files.contains(hash)
                || desk.ghosts.iter().any(|g| g.held.file.sha1 == *hash);
            session.set_copy_known(number, is_known);
        }
    }

    /// Drives that are nowhere but here, and that the session does not have: closed in the library, for instance, and brought back while
    /// another track is open. A ghost with our block was driven in the toolkit, and nobody has given us a file of it.
    fn only_open(&self) -> Vec<String> {
        let desk = &self.desk;
        let is_only_open = |file: &str| {
            let links = &desk.links;
            let has_link = links.of(file).is_some_and(|l| !l.gone);
            let waits = links.waiting.iter().any(|w| w.1 == file);
            // Kept, or in the recycle bin.
            let library = &desk.library;
            let is_stored = library
                .with_file(file)
                .or(library.binned_with(file))
                .is_some();
            // What a program has taken off the track is named by the session.
            let session = self.host.shell().session();
            let number = links.of(file).map(|l| l.number);
            let is_held = number.is_some_and(|n| session.state().is_taken(n));
            !(has_link || waits || is_stored || is_held || links.have_files.contains(file))
        };
        let open = desk.ghosts.iter().map(|g| &g.held);
        let open = open.filter(|h| h.file.facts.track.is_some() && is_only_open(&h.file.sha1));
        open.map(|h| h.name.clone()).collect()
    }

    fn compare_both(&mut self) {
        if self.desk.game.is_none() {
            return self.follow_waiting();
        }
        self.desk.links.waiting.clear();
        for w in self.host.shell().take_wishes() {
            self.grant(w);
        }
        self.name_drives();
        self.know_places();
        self.know_retries();
        self.take_kept_drives();
        let mut follows = Follows::default();
        for i in 0..self.desk.links.all.len() {
            self.compare_ghost(i, &mut follows);
        }
        // One removal has one message, and one way back for all of it.
        let mut others = Others {
            closed: follows.closed,
            binned: follows.binned,
        };
        if follows.goes.iter().any(|g| g.2 == how::MOVED) {
            self.desk.bin.go_with_them(std::mem::take(&mut others));
        }
        for why in [how::UNDONE, how::MOVED, how::REPLACED] {
            let goes = follows.goes.extract_if(.., |g| g.2 == why);
            let goes = goes.map(|(item, leaving, _)| (item, leaving)).collect();
            self.move_to_bin(goes, why);
        }
        self.put_back(follows.back, true);
        self.tell_of_others(others);
        self.bring_ghosts();
        self.watch_on();
        self.tidy_links();
    }

    /// Links of ghosts that are gone, and that nothing brings back: a program can make and remove ghosts for days.
    fn tidy_links(&mut self) {
        let desk = &mut self.desk;
        if NO_PROGRAMS || desk.links.all.len() <= desk.links.tidy_at.max(FEW_LINKS) {
            return;
        }
        let in_reach = self.host.shell().session().in_reach();
        let (library, ghosts) = (&desk.library, &desk.ghosts);
        let is_known = |file: &str| {
            let stored = library.with_file(file).or(library.binned_with(file));
            stored.is_some() || ghosts.iter().any(|g| g.held.file.sha1 == file)
        };
        let links = &mut desk.links;
        let places = &mut links.places;
        links.all.retain(|l| {
            let stays = !l.gone || in_reach.contains(&l.number) || is_known(&l.file);
            if !stays {
                places.remove(&l.file);
            }
            stays
        });
        links.tidy_at = 2 * links.all.len();
    }

    /// The bytes of a ghost that a program has made and taken away again, and that is nowhere else. If it takes that back, the session has them.
    fn drop_open(&mut self, file: &str) {
        if NO_PROGRAMS {
            return;
        }
        self.desk.ghosts.retain(|g| g.held.file.sha1 != file);
        self.desk.links.places.remove(file);
        self.desk.links.by_programs.remove(file);
    }

    /// With the game closed: what becomes of a drive in the library becomes of the one that waits for its track.
    pub(super) fn follow_waiting(&self) {
        let desk = &self.desk;
        if desk.game.is_some() {
            return;
        }
        let mut session = self.host.shell().session();
        for (number, file) in &desk.links.waiting {
            let is_binned = desk.library.binned_with(file).is_some();
            let stored = if desk.keeping.contains_key(file) {
                Some(Stored::Waits)
            } else if desk.library.with_file(file).is_some() {
                Some(Stored::Kept)
            } else {
                let is_open = desk.ghosts.iter().any(|g| g.held.file.sha1 == *file);
                let can = desk.can_keep();
                let open = if is_binned {
                    Stored::Binned
                } else {
                    Stored::Open { can }
                };
                is_open.then_some(open)
            };
            let is_safe = is_binned || desk.links.have_files.contains(file);
            session.set_waiting(*number, stored, !is_safe);
        }
    }

    /// The next drive gets a number that none has yet, here or in the library.
    fn name_drives(&mut self) {
        let open = self.desk.ghosts.iter().map(|g| g.held.name.as_str());
        let highest = open.filter_map(drive_number).max().unwrap_or(0);
        let highest = highest.max(self.desk.library.highest_drive());
        self.host.shell().session().drives_are_named(highest);
    }

    // --- which race it is ----------------------------------------------------------------------------------

    /// Finds out where the ghosts belong that have come since.
    fn know_places(&mut self) {
        let lists = self.desk.library.lists;
        let is_new = self.desk.links.places_in.replace(lists) != Some(lists);
        let index = self.desk.library.index().filter(|_| is_new);
        let items = index.into_iter().flat_map(|i| &i.items);
        let stored = items.filter(|i| i.own_kind() == GHOST);
        let stored = stored.filter_map(|i| Some((i.own_file(), i.ghost.as_ref()?)));
        let open = self.desk.ghosts.iter();
        let open = open.map(|g| (g.held.file.sha1.as_str(), &g.held.file.facts));
        let known = &self.desk.links.places;
        let new = stored.chain(open).filter(|(f, _)| !known.contains_key(*f));
        let new: Vec<(String, Facts)> = new
            .map(|(f, facts)| (f.to_owned(), facts.clone()))
            .collect();
        for (file, facts) in new {
            let places = self.places_for(&facts);
            self.desk.links.places.insert(file, places);
        }
    }

    /// Which platform drives are on the list without their retries: a version that does not know these has written it, today or some time. One of them, and
    /// nobody could say what the best drive of its track is. So each file is read once, one after the other, and then the list gets them all in one change.
    fn know_retries(&mut self) {
        let desk = &self.desk;
        let (library, links) = (&desk.library, &desk.links);
        let lists = library.lists;
        if links.retries_in == Some(lists) || links.reads.is_some() || library.is_changing() {
            return;
        }
        let lacks = |i: &&Item| {
            let facts = i.ghost.as_ref();
            let is_ours = facts.is_some_and(|g| g.track.is_some() && g.retries.is_none());
            let places = is_ours.then(|| links.places.get(i.own_file())).flatten();
            let is_platform =
                places.is_some_and(|p| p.iter().any(|t| t.kind == TrackKind::Platform));
            is_platform && !desk.unread.contains_key(&i.id)
        };
        let items = library.index().into_iter().flat_map(|i| &i.items);
        let (mut known, mut next) = (Vec::new(), None);
        for i in items.filter(lacks) {
            match links.retries.get(i.own_file()) {
                Some(Some(n)) => known.push((i.own_file().to_owned(), *n)),
                Some(None) => {}
                None => next = next.or(Some(i.clone())),
            }
        }
        let desk = &mut self.desk;
        if let Some(i) = next {
            desk.links.reads = Some(i.file.clone());
            desk.library.read(&i);
            return;
        }
        desk.links.retries_in = Some(lists);
        if !known.is_empty() {
            desk.library.change(Edit::Retries(known), None);
        }
    }

    /// A file out of the library is there. Whether it was read for its retries alone: then nobody else waits for it, and nothing is said if it could not be.
    pub(super) fn learns_retries(&mut self, item: &Item, bytes: &Answer<Vec<u8>>) -> bool {
        let desk = &mut self.desk;
        if desk.links.reads.as_ref() != Some(&item.file) {
            return false;
        }
        desk.links.reads = None;
        let facts = bytes.as_ref().ok().map(|b| ghost::look(b));
        let retries = match facts {
            Some(Look::Ghost(f)) => f.retries,
            _ => None,
        };
        let file = item.own_file().to_owned();
        desk.links.retries.insert(file, retries);
        !desk.wanted.iter().any(|(id, _)| *id == item.id)
    }

    /// The races that such a ghost can be of. None without the game.
    pub(super) fn places_for(&mut self, facts: &Facts) -> Vec<TrackSource> {
        if let Some(rom) = &self.desk.game
            && self.desk.races.is_none()
        {
            let races = rom.with_views(|_, vfs| Races::read(vfs, prints(Rc::clone(rom))));
            self.desk.races = races.ok();
        }
        let races = self.desk.races.as_ref();
        races.map_or_else(Vec::new, |r| r.places(facts))
    }

    /// The same for one that is there. `on`: what somebody has said about it; that only counts between those that fit.
    pub(super) fn places(&self, file: &str, on: Option<&str>) -> Vec<TrackSource> {
        let all = self.desk.links.places.get(file);
        let all = all.cloned().unwrap_or_default();
        match on.and_then(ghost::race).filter(|t| all.contains(t)) {
            Some(t) => vec![t],
            None => all,
        }
    }

    /// The race whose ghosts can be seen now.
    pub(super) fn open_race(&self) -> Option<TrackSource> {
        let session = self.host.shell().session();
        session.state().race.as_ref().map(|r| r.source)
    }

    /// What is known of the buttons of a ghost that is on its track, in words for its line in the list.
    pub(super) fn check_text(&self, file: &str) -> Option<&'static str> {
        let link = self.desk.links.of(file).filter(|l| !l.gone)?;
        let session = self.host.shell().session();
        Some(match session.state().checks.get(&link.number)? {
            Check::Same => "its buttons give exactly this drive",
            Check::Differs { .. } => "its buttons give another drive",
            Check::Checking(_) | Check::NotChecked(_) => return None,
        })
    }

    // --- from the track into the library -------------------------------------------------------------------

    fn take_kept_drives(&mut self) {
        if !self.can_add() {
            return;
        }
        let kept = self.host.shell().session().take_kept();
        for (key, file) in kept {
            let GhostKey::Number(number) = key else {
                continue;
            };
            let name = self.name_on_track(number);
            let Some(whole) = whole_ghost(&name, file.bytes.to_vec()) else {
                // It stays a drive that is nowhere else, and is spoken of as such.
                log::warn!("a kept drive is no ghost that the library takes");
                continue;
            };
            // A run can be kept again with other buttons. What it was kept as before goes, if undo has not seen to that yet, and if the person has done it.
            let (by_another, is_only_its) = {
                let session = self.host.shell().session();
                let by_another = !is_persons(session.hands(number).moved);
                (by_another, session.is_only_a_programs(number))
            };
            let mut replaced = Vec::new();
            let all = &mut self.desk.links.all;
            for l in all.iter_mut().filter(|l| l.number == number) {
                if l.file == whole.sha1 {
                    continue;
                }
                if by_another || !l.gone {
                    (l.number, l.by_another) = (REPLACED, by_another);
                }
                if by_another {
                    replaced.push(l.file.clone());
                }
            }
            // What was put back is the one that was replaced.
            let is_done = |l: &Link| l.gone && !l.by_another || l.file == whole.sha1;
            all.retain(|l| l.number != number && !(l.number == REPLACED && is_done(l)));
            let library = &self.desk.library;
            let is_stored = |f: &String| library.with_file(f).or(library.binned_with(f)).is_some();
            replaced.retain(|f| !NO_PROGRAMS && is_only_its && !is_stored(f));
            for old in replaced {
                self.desk.links.all.retain(|l| l.file != old);
                self.drop_open(&old);
            }
            self.link_and_store(number, whole, name, file.track);
        }
    }

    /// What the person calls it. What a program calls it is on the track alone.
    fn name_on_track(&self, number: u32) -> String {
        let key = GhostKey::Number(number);
        let session = self.host.shell().session();
        session
            .persons_name_of(number)
            .unwrap_or_else(|| key.to_string())
    }

    /// A ghost that is on its track is to be kept, if the box says so.
    fn link_and_store(&mut self, number: u32, file: WholeGhost, name: String, on: TrackSource) {
        let hash = file.sha1.clone();
        let in_library = rules::accepted(&name, &[]).unwrap_or_else(|| "A ghost".into());
        let is_a_programs = self.host.shell().session().waits_for_the_person(number);
        // The same file can be there already, under another name. What a program brings does not get that: nobody has said so, and it would count as the person's.
        let known = self.desk.library.with_file(&hash).map(|i| &i.name);
        let mut open = self.desk.ghosts.iter();
        let open = || {
            open.find(|g| g.held.file.sha1 == hash)
                .map(|g| &g.held.name)
        };
        let known = known.or_else(open).filter(|_| is_a_programs).cloned();
        self.desk.links.all.push(Link {
            number,
            file: hash.clone(),
            names: [name, known.unwrap_or_else(|| in_library.clone())],
            gone: false,
            by_another: false,
            look: None,
        });
        let places = &mut self.desk.links.places;
        places.entry(hash.clone()).or_insert_with(|| vec![on]);
        if self.desk.library.with_file(&hash).is_some() {
            return;
        }
        let there = self.desk.ghosts.iter().find(|g| g.held.file.sha1 == hash);
        let id = match there {
            Some(g) => g.id,
            None => self.push_ghost(Held {
                file: Rc::new(file),
                name: in_library,
                on: Some(on.name()),
                look: None,
            }),
        };
        // What a program has made is only open, until the person wants to keep it.
        let is_only_put_back = self.host.shell().session().is_only_put_back(number);
        if is_a_programs && !NO_PROGRAMS {
            self.desk.links.by_programs.insert(hash);
        } else if is_only_put_back {
            // Where it was kept, if anywhere, nobody has said.
        } else if self.keeps_ghosts() && !self.desk.refused.contains(&hash) {
            self.keep_quietly(&hash, id);
        } else if let Some(full) = self.full_text().filter(|_| self.desk.library.keeps_new()) {
            self.warn(full, Some(Do::OpenLibrary));
        }
    }

    /// Whether a ghost that comes now is kept without a question.
    pub(super) fn keeps_ghosts(&self) -> bool {
        self.desk.library.keeps_new() && !self.desk.library.is_full()
    }

    fn keep_quietly(&mut self, file: &str, id: u32) {
        self.desk.links.quiet.insert(file.to_owned());
        self.keep(&Thing::Ghost(id));
    }

    /// The person wants to keep something that is open. A ghost on its track is kept as they see it there, also if a program has made it so.
    pub(super) fn keep_as_it_is(&mut self, thing: &Thing) {
        if let (Thing::Ghost(id), false) = (thing, cfg!(target_arch = "wasm32")) {
            self.take_on(*id);
        }
        self.keep(thing);
    }

    fn take_on(&mut self, id: u32) {
        let desk = &mut self.desk;
        let Some(g) = desk.ghosts.iter_mut().find(|g| g.id == id) else {
            return;
        };
        let mut links = desk.links.all.iter_mut();
        let Some(link) = links.find(|l| l.file == g.held.file.sha1 && !l.gone) else {
            return;
        };
        let mut session = self.host.shell().session();
        let Some(name) = session.state().doc.name(GhostKey::Number(link.number)) else {
            return;
        };
        if let Some(there) = rules::accepted(name, &[]) {
            link.names = [name.to_owned(), there.clone()];
            g.held.name = there;
        }
        let look = session.state().look_of(link.number);
        g.held.look = look.write_over(&GhostLook::default(), None);
        session.take_on(link.number);
        desk.links.by_programs.remove(&g.held.file.sha1);
    }

    /// What the line under the picture has asked for.
    fn grant(&mut self, w: Wish) {
        let (number, keep) = match w {
            Wish::Keep(n) => (n, true),
            Wish::DontKeep(n) => (n, false),
            Wish::Older => {
                self.desk.links.all_of = self.open_race();
                return;
            }
        };
        let link = self.desk.links.all.iter().find(|l| l.number == number);
        let Some(file) = link.map(|l| l.file.clone()) else {
            return;
        };
        if keep {
            let open = self.desk.ghosts.iter().find(|g| g.held.file.sha1 == file);
            if let Some(id) = open.map(|g| g.id) {
                if !cfg!(target_arch = "wasm32") {
                    self.take_on(id);
                }
                self.keep_quietly(&file, id);
            }
            return;
        }
        if let Some(id) = self.desk.library.with_file(&file).map(|i| i.id.clone()) {
            self.desk.links.quiet.insert(file);
            self.want(id, Want::LetGo);
        }
    }

    // --- the same in both places ----------------------------------------------------------------------------

    /// What a program has done to a ghost stays on the track. The library follows the person (`docs/studio/scripting.md` 8.1).
    fn compare_ghost(&mut self, at: usize, follows: &mut Follows) {
        let link = &self.desk.links.all[at];
        let (number, file, gone) = (link.number, link.file.clone(), link.gone);
        // Nobody has a hand on the number of one that has none any more.
        let is_replaced = (number == REPLACED).then_some(link.by_another);
        let (there, is_run, was_undone, by_another, is_nobodys, stays_so) = {
            let session = self.host.shell().session();
            let s = session.state();
            let mut undone = s.undone.iter().filter_map(|u| u.was.as_ref());
            // A kept run is a ghost with a file. If that is undone, it is a run again, and has all that the file had.
            let is_run = s.doc.run(number).is_some();
            let moved = session.hands(number).moved;
            // What only a program has worked on, and what has gone with its visit: nobody has lost anything.
            let is_nobodys = session.is_only_a_programs(number) || moved == Some(Caller::Start);
            let stays_so = session.waits_for_the_person(number) || session.is_only_put_back(number);
            (
                s.doc.file(number).is_some(),
                is_run,
                undone.any(|w| w.0 == number),
                is_replaced.unwrap_or_else(|| !is_persons(moved)),
                is_nobodys,
                stays_so,
            )
        };
        let desk = &self.desk;
        let item = desk.library.with_file(&file).cloned();
        let binned = desk.library.binned_with(&file).map(Item::meant);
        let open = desk.ghosts.iter().find(|g| g.held.file.sha1 == file);
        let open = open.map(|g| g.id);
        let is_back = |m: &Meant| desk.bin.is_coming_back(&m.0);
        let comes = desk.keeping.contains_key(&file) || binned.as_ref().is_some_and(is_back);
        let goes = item.as_ref().is_some_and(|i| {
            let wanted = |(id, w): &(String, Want)| *id == i.id && *w == Want::LetGo;
            desk.bin.is_going(&i.id) || desk.wanted.iter().any(wanted)
        });
        let changing = desk.library.is_changing();
        match (there, gone) {
            // Held for the person, who may keep it or forget it in the library meanwhile: whether anything would be lost goes by that.
            (false, true) => {
                let mut session = self.host.shell().session();
                if !NO_PROGRAMS && session.state().is_taken(number) {
                    let can = self.desk.can_keep();
                    let stored = match &item {
                        _ if goes => Stored::Waits,
                        Some(_) => Stored::Kept,
                        None if binned.is_some() => Stored::Binned,
                        None => Stored::Open { can },
                    };
                    let is_only_one =
                        !self.desk.links.have_files.contains(&file) && binned.is_none();
                    session.set_stored(number, stored, is_only_one);
                }
            }
            // Removed from the track, or the drive was undone.
            (false, false) => {
                if comes || goes || changing {
                    return;
                }
                self.desk.links.all[at].gone = true;
                if was_undone {
                    self.desk.links.undone.insert(number, file.clone());
                }
                if self.is_there_twice(at) {
                    // The file is that of another ghost, too: a copy that a program has brought, or that the person has made. That one is still there.
                    return;
                }
                if !NO_PROGRAMS && is_nobodys && item.is_none() && binned.is_none() {
                    return self.drop_open(&file);
                }
                if by_another {
                    // It stays kept, or open: only the person decides about that.
                    return;
                }
                let Some(item) = item else {
                    let at = self.desk.ghosts.iter().position(|g| Some(g.id) == open);
                    let held = at.map(|at| self.desk.ghosts.remove(at).held);
                    // Another line speaks of an undone one. A run is still here, and has all of it.
                    if let Some(held) = held.filter(|_| !was_undone && !is_run)
                        && number != REPLACED
                    {
                        match binned {
                            Some(there) => follows.binned.push(there),
                            None => follows.closed.push(held),
                        }
                    }
                    return;
                };
                follows.goes.push(if number == REPLACED {
                    (item, Leaving::Quiet, how::REPLACED)
                } else if is_run {
                    (item, Leaving::Quiet, how::UNDONE)
                } else if was_undone {
                    (item, Leaving::Undone, how::UNDONE)
                } else {
                    (item, Leaving::Close, how::MOVED)
                });
            }
            // Ctrl+Z has brought it back.
            (true, true) => {
                if comes || goes || changing {
                    return;
                }
                self.desk.links.all[at].gone = false;
                self.desk.links.undone.remove(&number);
                match (item, open) {
                    (Some(_), _) => {}
                    // Whatever the box says: it was kept before. But not if it was only put back on its track.
                    (None, _) if binned.is_some() => {
                        follows
                            .back
                            .extend(binned.filter(|_| !by_another && !stays_so));
                    }
                    (None, Some(id)) if self.keeps_ghosts() && !stays_so => {
                        self.keep_quietly(&file, id);
                    }
                    (None, Some(_)) => {}
                    (None, None) => self.store_again(at),
                }
            }
            (true, false) => {
                if item.is_none() && open.is_none() && !comes {
                    // Another window has forgotten it. Here it stays, as a save does.
                    return self.hold_again(at);
                }
                let can = self.desk.can_keep() && !self.desk.library.is_full();
                let stored = match (&item, comes || goes) {
                    (_, true) => Stored::Waits,
                    (Some(_), _) => Stored::Kept,
                    (None, _) if binned.is_some() => Stored::Binned,
                    (None, _) => Stored::Open { can },
                };
                let is_only_one = !self.desk.links.have_files.contains(&file) && binned.is_none();
                let mut session = self.host.shell().session();
                session.set_stored(number, stored, is_only_one);
                drop(session);
                if !comes && !goes && !changing {
                    self.compare_names(at, item.as_ref(), open);
                }
            }
        }
    }

    /// Whether another ghost with this file is on its track, or held for the person.
    fn is_there_twice(&self, at: usize) -> bool {
        let (session, all) = (self.host.shell().session(), &self.desk.links.all);
        let is_held = |l: &Link| !l.gone || session.state().is_taken(l.number);
        let others = all
            .iter()
            .enumerate()
            .filter(|(i, l)| *i != at && l.number != REPLACED && is_held(l));
        others.into_iter().any(|(_, l)| l.file == all[at].file)
    }

    /// The bytes as the track has them.
    fn on_track(&self, number: u32) -> Option<(WholeGhost, TrackSource)> {
        let name = self.name_on_track(number);
        let session = self.host.shell().session();
        let file = session.state().doc.file(number)?;
        Some((whole_ghost(&name, file.bytes.to_vec())?, file.track))
    }

    fn store_again(&mut self, at: usize) {
        let number = self.desk.links.all.remove(at).number;
        if let Some((file, on)) = self.on_track(number) {
            let name = self.name_on_track(number);
            self.link_and_store(number, file, name, on);
        }
    }

    fn hold_again(&mut self, at: usize) {
        let number = self.desk.links.all[at].number;
        let Some((file, on)) = self.on_track(number) else {
            return;
        };
        let link = &mut self.desk.links.all[at];
        link.file.clone_from(&file.sha1);
        let name = link.names[1].clone();
        self.desk.links.places.insert(file.sha1.clone(), vec![on]);
        self.push_ghost(Held {
            file: Rc::new(file),
            name,
            on: Some(on.name()),
            look: None,
        });
    }

    /// Whichever has got another name since, the other one gets it, too.
    fn compare_names(&mut self, at: usize, item: Option<&Item>, open: Option<u32>) {
        let number = self.desk.links.all[at].number;
        let here = self.name_on_track(number);
        let waits = self.host.shell().session().waits_for_the_person(number);
        let open = open.and_then(|id| self.desk.ghosts.iter_mut().find(|g| g.id == id));
        let link = &mut self.desk.links.all[at];
        let there = match (item, &open) {
            (Some(i), _) => i.name.clone(),
            (None, Some(g)) => g.held.name.clone(),
            (None, None) => return,
        };
        if waits && item.is_some() {
            // It only has the same file as one that is stored, and is called what its program calls it.
            link.names = [here, there];
        } else if here != link.names[0] {
            let Some(name) = rules::accepted(&here, &[]) else {
                return;
            };
            link.names = [here, name.clone()];
            match (item, open) {
                (Some(i), _) if i.name != name => {
                    let (id, file) = (i.id.clone(), i.file.clone());
                    let edit = Edit::Rename { id, file, name };
                    self.desk.library.change(edit, None);
                }
                (None, Some(g)) => g.held.name = name,
                _ => {}
            }
        } else if there != link.names[1] {
            link.names = [there.clone(), there.clone()];
            let set = GhostsSet {
                name: there.into(),
                ..GhostsSet::of(GhostKey::Number(number))
            };
            self.do_it(set);
        }
    }

    /// Before the game is closed: what the library does not know yet of how ghosts look stays here.
    pub(super) fn hold_looks(&mut self) {
        let desk = &mut self.desk;
        let session = self.host.shell().session();
        let s = session.state();
        for l in desk.links.all.iter().filter(|l| !l.gone) {
            if s.doc.file(l.number).is_none() {
                continue;
            }
            let is_only_like_it = session.waits_for_the_person(l.number);
            if let Some(item) = desk.library.with_file(&l.file) {
                if is_only_like_it {
                    continue;
                }
                let kept = item.look.as_ref();
                let read = || kept.map(GhostLook::read).unwrap_or_default();
                let before = l.look.clone().unwrap_or_else(read);
                let now = session.persons_look_of(l.number);
                if now != before {
                    let look = now.write_over(&before, kept);
                    desk.links.late_looks.insert(l.file.clone(), look);
                    desk.links.looks_at = (u64::MAX, 0);
                }
            } else {
                let mut open = desk.ghosts.iter_mut().map(|g| &mut g.held);
                if let Some(held) = open.find(|h| h.file.sha1 == l.file) {
                    let now = session.persons_look_of(l.number);
                    held.look = now.write_over(&GhostLook::default(), None);
                }
            }
        }
    }

    /// How ghosts look goes into the library when somebody has changed it: all of them at once, and not while a slider is being pulled.
    pub(super) fn keep_looks(&mut self) {
        let links = &mut self.desk.links;
        let index = self.desk.library.index();
        let shell = self.host.shell();
        let revision = shell.session().state().revision;
        let at = (revision, index.map_or(0, |i| i.generation));
        let waits = links.looks_again.is_some_and(|t| Instant::now() < t);
        if links.looks_at == at || waits || self.desk.library.is_changing() {
            return;
        }
        let mut looks = Vec::new();
        for l in &mut links.all {
            let session = shell.session();
            let is_there = !l.gone && session.state().doc.file(l.number).is_some();
            let item = self.desk.library.with_file(&l.file);
            if item.is_some() && session.waits_for_the_person(l.number) {
                // Another ghost with the same file: how that looks is not how the stored one does.
                continue;
            }
            let Some(item) = item.filter(|_| is_there) else {
                // When it is kept again, the library's own word counts.
                l.look = None;
                // One that is only open has no other place to keep it, and may be wanted back.
                let mut open = self.desk.ghosts.iter_mut();
                if let Some(g) = open.find(|g| is_there && g.held.file.sha1 == l.file) {
                    let look = session.persons_look_of(l.number);
                    g.held.look = look.write_over(&GhostLook::default(), None);
                }
                continue;
            };
            // It is on its track again, with them.
            links.late_looks.remove(&l.file);
            let kept = item.look.as_ref();
            let read = || kept.map(GhostLook::read).unwrap_or_default();
            let before = l.look.get_or_insert_with(read);
            let now = session.persons_look_of(l.number);
            if now != *before {
                looks.push((l.file.clone(), now.write_over(before, kept)));
            }
        }
        // Until it is known what there is, all of them wait.
        let library = &self.desk.library;
        links.late_looks.retain(|file, look| {
            let item = library.with_file(file).or(library.binned_with(file));
            index.is_none() || item.is_some_and(|i| i.look != *look)
        });
        if index.is_some() {
            let late = links.late_looks.iter();
            looks.extend(late.map(|(f, l)| (f.clone(), l.clone())));
        }
        links.looks_at = at;
        if looks.is_empty() {
            // Nothing is left to be tried again.
            links.looks_again = None;
        } else {
            self.desk.library.change(Edit::Look(looks), None);
        }
    }

    pub(super) fn has_kept_looks(&mut self, looks: &[(String, Option<serde_json::Value>)]) {
        say("remembered how ghosts look");
        let links = &mut self.desk.links;
        links.looks_again = None;
        for (file, look) in looks {
            // They may have been changed since.
            links.late_looks.retain(|f, l| f != file || l != look);
            let mut all = links.all.iter_mut();
            if let Some(l) = all.find(|l| l.file == *file && l.look.is_some()) {
                l.look = Some(look.as_ref().map(GhostLook::read).unwrap_or_default());
            }
        }
    }

    /// It is tried again after a while, and said only once.
    pub(super) fn has_not_kept_looks(&mut self) {
        let links = &mut self.desk.links;
        links.looks_at = (u64::MAX, 0);
        if links
            .looks_again
            .replace(Instant::now() + LOOKS_AGAIN)
            .is_none()
        {
            let text =
                "How your ghosts look could not be kept just now. The toolkit goes on trying.";
            self.warn(text.into(), None);
        }
    }

    /// How a ghost looks that is on its track now, for one that is about to leave it. `None`: it is on none.
    pub(super) fn look_now(&self, file: &str) -> Option<Option<serde_json::Value>> {
        let link = self.desk.links.of(file).filter(|l| !l.gone)?;
        let session = self.host.shell().session();
        session.state().doc.file(link.number)?;
        let usual = GhostLook::default();
        let look = session.persons_look_of(link.number);
        Some(look.write_over(&usual, None))
    }

    /// Something that the person has done in the library, on the track. A lock is against what is done by mistake there, not here, and stays.
    fn do_it(&self, c: impl Into<Command>) {
        let mut session = self.host.shell().session();
        let done = session.past_locks(|s| s.run(Caller::Person, c.into()));
        if let Err(e) = done {
            log::warn!("the track does not follow the library: {e}");
        }
    }

    /// The person wants these ghosts on the track as programs have made them, and the library as it is.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn leave_them_on_the_track(&mut self, numbers: &[u32]) {
        let mut session = self.host.shell().session();
        session.leave_ghosts_so(numbers);
        for l in &mut self.desk.links.all {
            if !l.gone && numbers.contains(&l.number) {
                // From here on this is what is compared with.
                l.look = Some(session.state().look_of(l.number));
                if let Some(name) = session.persons_name_of(l.number) {
                    l.names[0] = name;
                }
            }
        }
    }

    /// It has been forgotten or closed in the library: then it is not on its track either.
    pub(super) fn take_off_track(&mut self, file: &str) {
        let links = &mut self.desk.links.all;
        let link = links.iter_mut().find(|l| l.file == file && !l.gone);
        let Some(link) = link else { return };
        link.gone = true;
        let number = link.number;
        let is_there = {
            let session = self.host.shell().session();
            session.state().doc.file(number).is_some()
        };
        if is_there {
            self.do_it(GhostsRemove::of(GhostKey::Number(number)));
        }
    }

    /// It is wanted back. If the person has taken it off its track, it is the same ghost as before, whatever they have done since.
    pub(super) fn back_on_track(&mut self, file: &str) {
        let mut links = self.desk.links.all.iter();
        let Some(at) = links.position(|l| l.file == file && l.gone) else {
            return;
        };
        let number = self.desk.links.all[at].number;
        let is_back = {
            let mut session = self.host.shell().session();
            session.state().doc.file(number).is_some()
                || session.put_this_back(number)
                || session.bring_removed_back(Caller::Person, number)
        };
        if is_back {
            self.desk.links.all[at].gone = false;
        } else {
            // It comes out of the library, as a new one.
            self.desk.links.all.remove(at);
        }
    }

    // --- from the library onto the track -------------------------------------------------------------------

    /// The ghosts of a race that are in the library or only open, the oldest first.
    fn ghosts_of(&self, track: TrackSource) -> Vec<Known> {
        let desk = &self.desk;
        let is_here = |file: &str, on: Option<&str>| self.places(file, on)[..] == [track];
        let items = desk.library.index().into_iter().flat_map(|i| &i.items);
        let stored = items.filter(|i| i.kind == GHOST && !desk.unread.contains_key(&i.id));
        let stored = stored.filter(|i| is_here(&i.file, i.on.as_deref()));
        let stored = stored.map(|i| Known {
            file: i.file.clone(),
            stored: Some(i.id.clone()),
        });
        let open = desk.ghosts.iter();
        let open = open.filter(|g| is_here(&g.held.file.sha1, g.held.on.as_deref()));
        let open = open.map(|g| Known {
            file: g.held.file.sha1.clone(),
            stored: None,
        });
        stored.chain(open).collect()
    }

    /// Puts the next ghost of the open track there that is missing.
    fn bring_ghosts(&mut self) {
        let is_driving = self.host.shell().session().state().drive.is_on();
        // Drives that the session has not told of yet would be there twice.
        let Some(track) = self.open_race().filter(|_| !is_driving && self.can_add()) else {
            return;
        };
        let all = self.ghosts_of(track);
        let links = &self.desk.links;
        let is_wanted = |k: &Known| links.watch.as_ref().is_some_and(|w| w.file == k.file);
        let is_left_out = |k: &Known| links.misfits.contains(&k.file);
        let from_end = |i: usize| all.len() - i;
        let most = match links.all_of == Some(track) {
            true => MAX_SHOWN,
            false => HERE_AT_MOST,
        };
        let mut next = None;
        let mut older = 0;
        for (i, k) in all.iter().enumerate() {
            if links.of(&k.file).is_some() || is_left_out(k) {
                continue;
            }
            if from_end(i) > most && !is_wanted(k) {
                older += 1;
            } else {
                next = next.or(Some(i));
            }
        }
        self.host.shell().session().set_older(older);
        let Some(i) = next else { return };
        let k = &all[i];
        match &k.stored {
            Some(id) => {
                let is_wanted = self.desk.wanted.iter().any(|(w, _)| w == id);
                if !is_wanted {
                    self.want(id.clone(), Want::Track);
                }
            }
            None => {
                let open = self.desk.ghosts.iter();
                let held = open.map(|g| &g.held).find(|h| h.file.sha1 == k.file);
                if let Some(held) = held.cloned() {
                    self.put_on_track(&held);
                }
            }
        }
    }

    /// Its bytes are there.
    pub(super) fn put_on_track(&mut self, held: &Held) {
        let (file, name) = (&held.file, &held.name);
        let here = self.open_race();
        let is_here = here.is_some_and(|t| self.places(&file.sha1, None).contains(&t));
        if !is_here || self.desk.links.of(&file.sha1).is_some() {
            // Another track is open by now.
            return;
        }
        let brought = {
            let mut session = self.host.shell().session();
            session.bring_ghost(name, &file.bytes)
        };
        match brought {
            Ok(number) => {
                let index = self.desk.library.index();
                let item = index.and_then(|i| i.with_file(&file.sha1));
                let is_kept = item.is_some();
                let kept = item.and_then(|i| i.look.as_ref()).or(held.look.as_ref());
                let look = kept.map(GhostLook::read).unwrap_or_default();
                // The library has not heard of these yet: it will, as they are others than its own.
                let late = self.desk.links.late_looks.get(&file.sha1);
                let late = late.map(|l| l.as_ref().map(GhostLook::read).unwrap_or_default());
                let now = late.as_ref().unwrap_or(&look);
                let mut session = self.host.shell().session();
                session.bring_look(number, now);
                if !NO_PROGRAMS && self.desk.links.by_programs.contains(&file.sha1) {
                    session.is_a_programs_still(number);
                }
                drop(session);
                self.desk.links.all.push(Link {
                    number,
                    file: file.sha1.clone(),
                    names: [name.clone(), name.clone()],
                    gone: false,
                    by_another: false,
                    look: is_kept.then_some(look),
                });
            }
            Err(e) => {
                self.desk.links.misfits.insert(file.sha1.clone());
                let links = &mut self.desk.links;
                if links.watch.take_if(|w| w.file == file.sha1).is_some() {
                    self.warn(e.message, None);
                }
            }
        }
    }

    /// Somebody wants to see a ghost on its track.
    pub(super) fn watch(&mut self, file: &str) {
        self.know_places();
        let items = self.desk.library.index().and_then(|i| i.with_file(file));
        let open = self.desk.ghosts.iter().find(|g| g.held.file.sha1 == file);
        let on = items.and_then(|i| i.on.clone());
        let on = on.or_else(|| open.and_then(|g| g.held.on.clone()));
        match self.places(file, on.as_deref())[..] {
            [] => self.warn(NO_RACE.into(), None),
            [track] => self.watch_there(file, track),
            ref several => {
                let text = "This ghost fits more than one track: they begin alike. On which one was it driven?";
                self.tell(text.into(), None);
                let what = several.iter().map(|t| Do::OnTrack(file.to_owned(), *t));
                if let Some(n) = self.desk.notices.last_mut() {
                    n.what = what.collect();
                }
            }
        }
    }

    /// Somebody has said which of several races it is.
    pub(super) fn place(&mut self, file: &str, on: TrackSource) {
        let open = self.desk.ghosts.iter_mut();
        if let Some(g) = open.into_iter().find(|g| g.held.file.sha1 == file) {
            g.held.on = Some(on.name());
        }
        let index = self.desk.library.index();
        if let Some(i) = index.and_then(|i| i.with_file(file)) {
            let (id, file) = (i.id.clone(), i.file.clone());
            let on = on.name();
            self.desk.library.change(Edit::Place { id, file, on }, None);
        }
        self.watch_there(file, on);
    }

    fn watch_there(&mut self, file: &str, on: TrackSource) {
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        self.mode = view_named(&titles, FIRST_VIEW);
        self.desk.page = Page::Views;
        let is_driving = self.host.shell().session().state().drive.is_on();
        if self.open_race() != Some(on) || is_driving {
            for v in &mut self.source_views {
                v.open_track(on);
            }
        }
        let gone = self.desk.links.of(file).filter(|l| l.gone);
        if let Some(number) = gone.map(|l| l.number)
            && self.host.shell().session().put_this_back(number)
        {
            // The same ghost, and not another one beside it that is still held.
            let link = self.desk.links.all.iter_mut().find(|l| l.file == file);
            link.into_iter().for_each(|l| l.gone = false);
        }
        self.desk.links.comes_again(file);
        self.desk.links.misfits.remove(file);
        self.show_there(file, on, true);
    }

    /// As soon as it is on this track, it is shown and followed.
    pub(super) fn show_there(&mut self, file: &str, on: TrackSource, play: bool) {
        let file = file.to_owned();
        self.desk.links.watch = Some(Watch { file, on, play });
    }

    fn watch_on(&mut self) {
        let Some(w) = &self.desk.links.watch else {
            return;
        };
        if self.open_race() != Some(w.on) {
            // Another track has been opened since, or this one cannot be.
            self.desk.links.watch = None;
            return;
        }
        let link = self.desk.links.of(&w.file).filter(|l| !l.gone);
        let Some(key) = link.map(|l| GhostKey::Number(l.number)) else {
            return;
        };
        let play = w.play;
        self.desk.links.watch = None;
        let studio = self.host.studio();
        studio.send(GhostsFollow::of(key));
        if play {
            // With the countdown, if somebody begins with it.
            let start = studio.read().start();
            studio.send(PlaybackSeek::of(Moment::Step(start)));
            studio.send(crate::keys::play());
        }
    }

    /// Nothing will come of it any more.
    pub(super) fn stop_watching(&mut self) {
        self.desk.links.watch = None;
    }

    /// The person has this one as a file.
    pub(super) fn has_file(&mut self, file: &str) {
        self.desk.links.have_files.insert(file.to_owned());
    }
}
