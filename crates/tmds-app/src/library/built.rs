//! Tracks that are built here, in the library and in the project: a part of `flow.rs` (`docs/studio/track-builder.md` 4).
//!
//! All tracks of the library are in the project while a game is open. In every frame both places are compared, by numbers that grow with each change: what
//! somebody has built is stored a second later, at once when they leave the builder, and what another window has stored comes in here. **Nobody's work is
//! lost:** where both have changed the same track, the one that comes later is kept as a track of its own.
//!
//! The list of the library never has a track's name, only which environment it is and how many blocks it has. The name is in the track's file.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};

use eframe::egui;
use tmds_core::pieces::Environment;
use tmds_session::build::{self, BuiltTrack, LeftOut, TrackKept};
use tmds_session::{BuildOpen, Wish};
use web_time::{Duration, Instant};

use super::bin::Leaving;
use super::{Do, HERE, Page, TmdsApp, say};
use crate::library::bytes_to_keep;
use crate::library::index::{Edit, Item, Meant, NewItem, TRACK, how};
use crate::library::left_tracks::LeftTrack;
use crate::library::store::{Answer, Trouble};

/// So long after the last change a track is stored.
const REST: Duration = Duration::from_secs(1);
/// So long after somebody else was at the storage it is tried again.
const AGAIN: Duration = Duration::from_secs(2);
/// So long a window that is closed stays for what is still being stored.
const LAST: Duration = Duration::from_secs(5);

/// A track of the project, and what is known of it in the library.
struct Link {
    number: u32,
    /// Its thing in the library, with the bytes that this window has seen last. `None`: it is only open.
    item: Option<Meant>,
    /// Its version when it was stored or read.
    stored: u64,
    /// Its version when this was looked at last, and since when it has been that.
    seen: u64,
    since: Instant,
    /// The version that is on its way into the library, by the hash of its bytes.
    writing: Option<(String, u64)>,
    /// Why it could not be stored. It is tried again with the next change.
    trouble: Option<Trouble>,
    /// Another window was at the storage: it is tried again by itself then.
    again: Option<Instant>,
    /// The library has newer bytes, which are to come in here.
    is_old: bool,
    /// It is stored without a rest.
    at_once: bool,
    /// Somebody wants it in the recycle bin: as soon as it is stored as it is now.
    to_bin: bool,
    /// What had no room in its file the last time.
    left_out: LeftOut,
}

/// `how 2 of its times were driven and 1 earlier state`. `None`: nothing was left out.
fn in_words(o: LeftOut) -> Option<String> {
    let count = |n: usize, one: &str, more: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {more}")),
    };
    let drives = count(
        o.drives,
        "of its times was driven",
        "of its times were driven",
    );
    let all = [
        drives.map(|d| format!("how {d}")),
        count(o.times, "older time", "older times"),
        count(o.states, "earlier state", "earlier states"),
    ];
    let all: Vec<String> = all.into_iter().flatten().collect();
    (!all.is_empty()).then(|| all.join(" and "))
}

fn hash_of(bytes: &[u8]) -> String {
    sha1_smol::Sha1::from(bytes).digest().to_string()
}

impl Link {
    fn new(number: u32, seen: u64) -> Self {
        Self {
            number,
            item: None,
            stored: 0,
            seen,
            since: Instant::now(),
            writing: None,
            trouble: None,
            again: None,
            is_old: false,
            at_once: false,
            to_bin: false,
            left_out: LeftOut::default(),
        }
    }

    /// Whether it is stored as it is now, by an answer of the storage.
    fn is_stored(&self) -> bool {
        self.item.is_some() && self.stored == self.seen && self.writing.is_none()
    }
}

#[derive(Default)]
pub struct Built {
    links: Vec<Link>,
    /// The list that was compared last.
    list: Option<u64>,
    /// Files among the others that are none of ours, by their hash.
    not_ours: HashSet<String>,
    /// What this version or this game cannot read, by its id, and why.
    refused: HashMap<String, String>,
    /// To be opened in the builder as soon as it is there, by its id.
    to_open: Option<String>,
    /// In the list with this number, and with so many things that cannot be read, there was no track to read: nobody goes through it again until something
    /// has changed.
    none_in: Cell<Option<(u64, usize)>>,
    /// They come back with the next game.
    pub left: Vec<LeftTrack>,
    /// Of those the ones that this game or this version cannot open. They are only here, and are tried again with the next game.
    pub unopened: Vec<LeftTrack>,
    /// What tracks are called, by their files: the list only says which kind of track each is.
    names: HashMap<String, String>,
    /// The layouts that a track has had, by its file, as far as that was read with the game open: they say which drives were made on it.
    layouts: HashMap<String, Vec<[u8; 20]>>,
    /// In the bin of the list with this number every track has its name, as far as it can be read. And whether its layouts are known as well.
    named_in: (u64, bool),
    /// So many lists were asked for because a track could not be stored. They bring no news.
    own_loads: usize,
    /// The window is being closed since then, as soon as everything is stored.
    pub closing: Option<Instant>,
}

impl Built {
    /// The number of a thing of the library in the project.
    pub fn number_of(&self, id: &str) -> Option<u32> {
        let is_it = |l: &&Link| l.item.as_ref().is_some_and(|(i, _)| i == id);
        self.links.iter().find(is_it).map(|l| l.number)
    }

    /// Whether this track is stored as it is now: `Some(false)` if that did not work, `None` while nobody knows.
    pub fn is_track_stored(&self, number: u32) -> Option<bool> {
        let link = self.links.iter().find(|l| l.number == number)?;
        let has_failed = link.trouble.is_some() && link.again.is_none();
        (link.is_stored() || has_failed).then(|| link.is_stored())
    }

    /// Whether nothing of a track is only in this window: neither one that could not be stored, nor one that waits to be opened.
    #[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
    pub fn is_all_stored(&self) -> bool {
        self.left.is_empty() && self.unopened.is_empty() && self.links.iter().all(Link::is_stored)
    }

    /// Whether something is still to be stored, or being stored, and it can work out.
    pub fn waits(&self) -> bool {
        let waits = |l: &Link| !l.is_stored() && l.trouble.is_none();
        self.links.iter().any(waits)
    }

    /// The game is closed: its tracks have gone out of the project.
    fn clear(&mut self) {
        let mut left = std::mem::take(&mut self.left);
        left.append(&mut self.unopened);
        *self = Self {
            not_ours: std::mem::take(&mut self.not_ours),
            left,
            names: std::mem::take(&mut self.names),
            own_loads: self.own_loads,
            closing: self.closing,
            ..Self::default()
        };
    }

    /// Everything is forgotten.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// Something may be better now: what could not be stored is tried again.
    pub fn try_again(&mut self) {
        self.links
            .iter_mut()
            .for_each(|l| (l.trouble, l.again) = (None, None));
    }

    /// Another list has come, or none. Whether it was asked for because of something of ours.
    pub fn was_own_load(&mut self) -> bool {
        let is_own = self.own_loads > 0;
        self.own_loads = self.own_loads.saturating_sub(1);
        is_own
    }

    /// The window should be closed by now, and something is not stored yet.
    fn is_late(&self) -> bool {
        self.closing.is_some_and(|since| since.elapsed() > LAST)
    }

    /// What a thing of the library is called for the person. The list says of a track only which kind it is, but its file has the name.
    pub fn called<'a>(&'a self, item: &'a Item) -> &'a str {
        let own = (item.own_kind() == TRACK).then(|| self.name_in(item.own_file()));
        own.flatten().unwrap_or(&item.name)
    }

    /// What a track is called, by the hash of its file.
    pub fn name_in(&self, file: &str) -> Option<&str> {
        self.names.get(file).map(String::as_str)
    }

    /// `bytes`: its file. If nobody can read it, what the list says has to do: it is not read again and again. `layouts`: those that it has had, if there is a
    /// game to tell.
    pub fn learn(&mut self, item: &Item, bytes: Option<&[u8]>, layouts: Option<Vec<[u8; 20]>>) {
        if let Some(layouts) = layouts {
            self.layouts.insert(item.own_file().to_owned(), layouts);
        }
        let name = bytes.and_then(build::name_of);
        let name = name.unwrap_or_else(|| item.name.clone());
        self.names.insert(item.own_file().to_owned(), name);
    }

    /// The layouts that the track in this file has had.
    pub fn layouts_of(&self, file: &str) -> &[[u8; 20]] {
        self.layouts.get(file).map_or(&[], Vec::as_slice)
    }

    pub fn refused(&self, id: &str) -> Option<&str> {
        self.refused.get(id).map(String::as_str)
    }

    /// Whether it is known that this is neither a track nor a block.
    pub fn has_looked_at(&self, i: &Item) -> bool {
        self.not_ours.contains(&i.file)
    }

    /// Whether this may be a track that has to be read. An older version files a track that somebody has opened there among the others.
    fn is_wanted(&self, i: &Item) -> bool {
        // Or a block of one's own, which is larger.
        let is_other = TmdsApp::may_be_a_block(i) && !self.not_ours.contains(&i.file);
        (i.kind == TRACK || is_other)
            && !self.refused.contains_key(&i.id)
            && self.links.iter().all(|l| {
                let item = l.item.as_ref();
                item.is_none_or(|(id, _)| *id != i.id) || l.is_old && l.writing.is_none()
            })
    }
}

/// What the list of the library says of a track.
pub fn list_name(t: &BuiltTrack) -> String {
    let n = t.layout.len();
    let s = if n == 1 { "" } else { "s" };
    let env = match t.layout.environment() {
        Environment::Stadium => "Stadium",
        Environment::Desert => "Desert",
        Environment::Rally => "Rally",
    };
    format!("A {env} track, {n} block{s}")
}

/// What the second of two versions of one track is called.
fn beside(name: &str) -> String {
    const MARK: &str = " (other window)";
    let short: String = name.chars().take(64 - MARK.len()).collect();
    format!("{}{MARK}", short.trim_end())
}

impl TmdsApp {
    /// Compares the tracks of the project with those of the library. In every frame.
    pub(super) fn follow_tracks(&mut self, ctx: &egui::Context) {
        #[cfg(target_arch = "wasm32")]
        self.desk.built.left.extend(self.host.left_by_others());
        if self.desk.game.is_none() {
            self.desk.built.clear();
            return self.tell_left_tracks();
        }
        let lists = self.desk.library.lists;
        if self.desk.built.list.replace(lists) != Some(lists) {
            self.compare_tracks();
        }
        self.see_changes();
        self.bring_left_tracks();
        self.store_tracks();
        self.tell_tracks();
        // Nobody has to move the mouse for it.
        if let Some(rest) = self.next_rest() {
            ctx.request_repaint_after(rest);
        }
    }

    /// How long until the next track is to be stored, if one waits for nothing else.
    fn next_rest(&self) -> Option<Duration> {
        if !self.desk.library.keeps_new() {
            return None;
        }
        let waits = |l: &&Link| l.stored != l.seen && l.writing.is_none() && l.trouble.is_none();
        let links = &self.desk.built.links;
        let rests = links.iter().filter(waits);
        let rests = rests.map(|l| REST.saturating_sub(l.since.elapsed()));
        let again = links.iter().filter_map(|l| l.again);
        let again = again.map(|at| at.saturating_duration_since(Instant::now()));
        rests.chain(again).min()
    }

    /// Another list has come.
    fn compare_tracks(&mut self) {
        let desk = &mut self.desk;
        let index = desk.library.index();
        let mut gone = Vec::new();
        for l in &mut desk.built.links {
            let is_new = !l.is_stored();
            let Some((id, file)) = &l.item else {
                continue;
            };
            let there = index.and_then(|i| i.item(id));
            match there.filter(|i| !i.is_in_bin()) {
                Some(i) if i.file != *file => l.is_old = true,
                Some(_) => {}
                // Another window has moved it to the bin while something was being built here: that is kept as a track of its own.
                None if is_new => l.item = None,
                None => gone.push(l.number),
            }
        }
        desk.built.links.retain(|l| !gone.contains(&l.number));
        // One that was refused may have been stored again by another version.
        let is_there = |id: &String| index.is_some_and(|i| i.item(id).is_some());
        desk.built.refused.retain(|id, _| is_there(id));
        for number in gone {
            self.host.shell().session().drop_track(number);
        }
    }

    /// Notices what was built since.
    fn see_changes(&mut self) {
        let session = self.host.shell().session();
        let all = session.track_versions();
        let built = &mut self.desk.built;
        let links = &mut built.links;
        let before = links.len();
        links.retain(|l| all.contains_key(&l.number));
        if links.len() != before {
            built.none_in.set(None);
        }
        for (number, version) in all {
            let link = links.iter_mut().find(|l| l.number == number);
            match link {
                Some(l) if l.seen != version => {
                    (l.seen, l.since, l.trouble) = (version, Instant::now(), None);
                }
                Some(_) => {}
                None => links.push(Link::new(number, version)),
            }
        }
    }

    /// Stores what has rested for a moment, or at once what is not in the builder.
    fn store_tracks(&mut self) {
        let desk = &self.desk;
        if desk.library.is_busy() || !desk.library.keeps_new() {
            return;
        }
        for l in &mut self.desk.built.links {
            if l.again.take_if(|at| *at <= Instant::now()).is_some() {
                l.trouble = None;
            }
        }
        let desk = &self.desk;
        let open = {
            let session = self.host.shell().session();
            let s = session.state();
            // A test drive ends the rest, too.
            let drives = s.drive.is_on();
            s.building.open().filter(|_| !drives)
        };
        let is_ripe = |l: &&Link| {
            l.stored != l.seen
                && l.writing.is_none()
                && l.trouble.is_none()
                && (l.at_once || Some(l.number) != open || l.since.elapsed() >= REST)
        };
        let Some(number) = desk.built.links.iter().find(is_ripe).map(|l| l.number) else {
            return;
        };
        self.store_track(number);
    }

    fn store_track(&mut self, number: u32) {
        let (bytes, name, own_name) = {
            let session = self.host.shell().session();
            let track = session.state().doc.built(number).cloned();
            let Some(track) = track else { return };
            let own_name = track.name.to_string();
            let bytes = session.track_with_left_out(number);
            (bytes, list_name(&track), own_name)
        };
        let (bytes, left_out) = match bytes {
            Ok(both) => both,
            Err(e) => {
                // What is stored of it is better than a file that nobody could open.
                let mut links = self.desk.built.links.iter_mut();
                if let Some(l) = links.find(|l| l.number == number) {
                    (l.trouble, l.at_once, l.to_bin) = (Some(Trouble::Damaged), false, false);
                }
                let text = format!("Your track is not stored as it is now: {}.", e.message);
                return self.warn(text, None);
            }
        };
        let new = NewItem {
            kind: TRACK,
            name,
            file: hash_of(&bytes),
            len: bytes.len() as u64,
            source: None,
            ghost: None,
            block: None,
            pack: None,
            on: None,
            look: None,
            from: None,
            by_itself: false,
        };
        let mut links = self.desk.built.links.iter_mut();
        let Some(link) = links.find(|l| l.number == number) else {
            return;
        };
        (link.writing, link.at_once) = (Some((new.file.clone(), link.seen)), false);
        let item = link.item.clone();
        // Each time again only if it is more.
        let was = std::mem::replace(&mut link.left_out, left_out);
        let is_more = left_out.drives > was.drives
            || left_out.times > was.times
            || left_out.states > was.states;
        if let Some(what) = in_words(left_out).filter(|_| is_more) {
            let text = format!(
                "Your track has more with it than fits into its file. It is stored without {what}."
            );
            self.warn(text, None);
        }
        self.desk.built.names.insert(new.file.clone(), own_name);
        if let Some(layouts) = self.layouts_in(Some(&bytes)) {
            self.desk.built.layouts.insert(new.file.clone(), layouts);
        }
        let edit = match item {
            Some((id, file)) => Edit::Rewrite { id, file, new },
            None => Edit::Keep(new),
        };
        self.desk.library.change(edit, Some(bytes_to_keep(&bytes)));
    }

    /// An answer about a track that this window has stored. Whether it was one.
    pub(super) fn track_is_stored(&mut self, edit: &Edit, answer: Answer<()>) -> bool {
        let Some(new) = edit.new_item().filter(|n| n.kind == TRACK) else {
            return false;
        };
        self.desk.built.none_in.set(None);
        let is_it = |w: &mut (String, u64)| w.0 == new.file;
        let mut links = self.desk.built.links.iter_mut();
        let found = links.find_map(|l| l.writing.take_if(is_it).map(|w| (l, w.1)));
        let Some((link, version)) = found else {
            // The game was closed meanwhile.
            return true;
        };
        match answer {
            Ok(()) => {
                let item = self.desk.library.with_file(&new.file);
                link.item = item.map(Item::meant);
                (link.stored, link.is_old) = (version, false);
                // Something may have been built since: that goes first.
                link.at_once = link.to_bin;
                let number = link.number;
                if link.to_bin && link.is_stored() {
                    self.bin_track(number);
                }
            }
            Err(Trouble::Changed) => {
                let number = link.number;
                self.split_track(number);
            }
            Err(Trouble::Busy) if !link.to_bin => {
                // Nobody has to be told of that: a moment later there is room.
                (link.trouble, link.again) = (Some(Trouble::Busy), Some(Instant::now() + AGAIN));
                say("another window is at the storage: the track is tried again");
                self.desk.built.own_loads += 1;
            }
            Err(why) => {
                link.trouble = Some(why);
                let asked = std::mem::take(&mut link.to_bin);
                let number = link.number;
                say(&format!("a track cannot be stored: {why:?}"));
                // The list is read again after most of these ([`TmdsApp::has_changed`]).
                let loads = !matches!(why, Trouble::Refused | Trouble::Newer);
                self.desk.built.own_loads += usize::from(loads);
                if asked {
                    self.ask_about_track(number);
                    return true;
                }
                match why {
                    Trouble::Full => self.no_room(HERE.no_room_for_track().into()),
                    Trouble::TooMany => self.list_is_full(),
                    Trouble::Refused | Trouble::Newer => self.library_trouble(why),
                    _ => self.warn(HERE.track_waits().into(), None),
                }
            }
        }
        true
    }

    /// Another window has stored this track meanwhile, too. What was built here becomes a track of its own, and this window goes on with it.
    fn split_track(&mut self, number: u32) {
        self.desk.built.none_in.set(None);
        let new = {
            let mut session = self.host.shell().session();
            let name = session.state().doc.built(number).map(|t| t.name.clone());
            let name = name.unwrap_or_else(|| "Track".into());
            let name = beside(&name);
            session.split_track(number, &name).map(|n| (n, name))
        };
        match new {
            Ok((new, name)) => {
                // The old one comes in as the other window has it.
                let mut links = self.desk.built.links.iter_mut();
                if let Some(l) = links.find(|l| l.number == number) {
                    (l.is_old, l.stored) = (true, l.seen);
                }
                let version = self.host.shell().session().track_version(new);
                self.desk.built.links.push(Link {
                    at_once: true,
                    ..Link::new(new, version.unwrap_or_default())
                });
                say("another window has changed the same track");
                let text = format!(
                    "This track was changed in another window, too. Nothing is lost: what you have built here is \"{name}\" from now on."
                );
                self.name_it(text, true, Vec::new());
            }
            Err(e) => self.warn(e.message, None),
        }
    }

    // --- out of the library ----------------------------------------------------------------------------------

    /// The next track that has to be read.
    pub(super) fn next_track(&self) -> Option<Item> {
        let desk = &self.desk;
        {
            // What a block is only the game knows.
            let session = self.host.shell().session();
            session.state().building.kit()?;
        }
        let now = (desk.library.lists, desk.unread.len());
        if desk.built.none_in.get() == Some(now) {
            return None;
        }
        let mut all = desk.library.index()?.kept();
        let found = all.find(|i| desk.built.is_wanted(i) && !desk.unread.contains_key(&i.id));
        desk.built.none_in.set(found.is_none().then_some(now));
        found.cloned()
    }

    pub(super) fn track_out_of_library(&mut self, item: &Item, bytes: &[u8]) {
        if item.kind != TRACK && !build::is_ours(bytes) {
            // Once is enough for this visit, whatever comes of it.
            self.desk.built.not_ours.insert(item.file.clone());
            if !self.is_a_pack(item, bytes) {
                self.is_a_block(item, bytes);
            }
            return;
        }
        let links = &self.desk.built.links;
        let is_it = |l: &&Link| l.item.as_ref().is_some_and(|(id, _)| *id == item.id);
        let old = links.iter().find(is_it).map(|l| (l.number, !l.is_stored()));
        let layouts = self.layouts_in(Some(bytes));
        self.desk.built.learn(item, Some(bytes), layouts);
        if let Some((number, true)) = old {
            // Something was built here while it was being read.
            return self.split_track(number);
        }
        let number = {
            let mut session = self.host.shell().session();
            match old {
                Some((number, _)) => session.renew_track(number, bytes).map(|()| number),
                None => session.bring_track(bytes),
            }
        };
        match number {
            Ok(number) => {
                let version = self.host.shell().session().track_version(number);
                let version = version.unwrap_or_default();
                let links = &mut self.desk.built.links;
                links.retain(|l| l.number != number);
                links.push(Link {
                    item: Some(item.meant()),
                    stored: version,
                    ..Link::new(number, version)
                });
                if self
                    .desk
                    .built
                    .to_open
                    .take_if(|id| *id == item.id)
                    .is_some()
                {
                    self.show_builder(number);
                }
            }
            Err(e) => {
                // It stays in the library: another version, or another game, may read it.
                say("a track of the library cannot be opened");
                let mut text = e.message;
                if let Some(first) = text.get_mut(0..1) {
                    first.make_ascii_uppercase();
                }
                self.desk
                    .built
                    .refused
                    .insert(item.id.clone(), text.clone());
                if self
                    .desk
                    .built
                    .to_open
                    .take_if(|id| *id == item.id)
                    .is_some()
                {
                    self.warn(format!("{text}."), None);
                }
            }
        }
    }

    /// Shows a track of the library in the builder.
    pub(super) fn show_track(&mut self, id: &str) {
        match self.desk.built.number_of(id) {
            Some(number) => self.show_builder(number),
            None => {
                if let Some(why) = self.desk.built.refused(id) {
                    let text = format!("{why}.");
                    return self.warn(text, None);
                }
                self.desk.built.to_open = Some(id.to_owned());
                // The blocks come with that view, and only then the track can be read.
                self.show_first_view();
            }
        }
    }

    pub(super) fn show_track_here(&mut self, number: u32) {
        self.show_builder(number);
    }

    fn show_builder(&mut self, number: u32) {
        self.host
            .studio()
            .send(BuildOpen::of(build::TrackRef::Number(number)));
        // From an open track the way out leads back to that.
        let is_from_a_place = !self.is_at_tracks();
        self.show_first_view();
        self.desk.for_building = is_from_a_place;
    }

    // --- what the view asks for, and is told ------------------------------------------------------------------

    /// Whether this was a wish about a track.
    pub(super) fn grant_track(&mut self, w: Wish) -> bool {
        let number = match w {
            Wish::BinTrack(number) => number,
            Wish::ShareTrack(number) => {
                self.share_track(number);
                return true;
            }
            Wish::TrackIntoGame(number) => {
                self.track_into_game(number);
                return true;
            }
            _ => return false,
        };
        self.desk.built.none_in.set(None);
        self.see_changes();
        let can = self.desk.library.keeps_new();
        let mut links = self.desk.built.links.iter_mut();
        match links.find(|l| l.number == number) {
            Some(l) if l.is_stored() => self.bin_track(number),
            // First as it is now: what comes back out of the bin is what somebody has put there.
            Some(l) if can => (l.to_bin, l.at_once, l.trouble) = (true, true, None),
            Some(_) => self.ask_about_track(number),
            None => {}
        }
        true
    }

    /// Moves a track to the bin that is stored as it is.
    fn bin_track(&mut self, number: u32) {
        let mut links = self.desk.built.links.iter_mut();
        let Some(link) = links.find(|l| l.number == number) else {
            return;
        };
        link.to_bin = false;
        let index = self.desk.library.index();
        let item = link.item.as_ref();
        let item = item.and_then(|(id, _)| index?.item(id)).cloned();
        if let Some(item) = item {
            self.move_to_bin(vec![(item, Leaving::Close)], how::MOVED);
        }
    }

    /// It can't be stored, so there is nothing that could go into the bin.
    fn ask_about_track(&mut self, number: u32) {
        let name = {
            let session = self.host.shell().session();
            session
                .state()
                .doc
                .built(number)
                .map(|t| t.name.to_string())
        };
        let mut links = self.desk.built.links.iter();
        let has_older = links.any(|l| l.number == number && l.item.is_some());
        if let Some(name) = name {
            let text = match has_older {
                true => format!(
                    "What you have built on \"{name}\" since it was stored last is only here. Delete that for good? The track stays as it was stored."
                ),
                false => format!("\"{name}\" is not stored. Delete it for good?"),
            };
            let had = self.layouts_built(number);
            let text = format!("{text}{}", self.made_on(&had, false));
            self.name_it(text, true, vec![Do::DeleteTrack(number)]);
        }
    }

    pub(super) fn delete_track(&mut self, number: u32) {
        self.host.shell().session().drop_track(number);
        self.desk.built.links.retain(|l| l.number != number);
        self.desk.built.none_in.set(None);
    }

    /// Everything is to be forgotten, blocks that are changed here as well: no track is stored any more, nor put aside when the game is closed.
    pub(super) fn forget_tracks(&mut self) {
        let mut session = self.host.shell().session();
        let all: Vec<u32> = session.track_versions().into_iter().map(|t| t.0).collect();
        all.into_iter().for_each(|n| session.drop_track(n));
        drop(session);
        self.desk.built.forget();
        self.forget_blocks();
    }

    // --- without its game, and without its window --------------------------------------------------------------

    /// The game is about to be closed. What is not stored waits for the next one, and is stored then.
    pub(super) fn put_tracks_aside(&mut self) {
        self.put_blocks_aside();
        self.see_changes();
        self.store_tracks_now();
        let session = self.host.shell().session();
        let built = &mut self.desk.built;
        for l in built.links.iter().filter(|l| !l.is_stored()) {
            if let Some(bytes) = session.track_to_put_aside(l.number) {
                let base = l.item.clone();
                built.left.push(LeftTrack { base, bytes });
            }
        }
    }

    /// Those that were put aside, and what another tab has left, once everything of the library is there.
    fn bring_left_tracks(&mut self) {
        if self.desk.built.left.is_empty() || self.desk.library.is_busy() {
            return;
        }
        let has_blocks = {
            let session = self.host.shell().session();
            session.state().building.kit().is_some()
        };
        if !has_blocks || self.next_track().is_some() {
            return;
        }
        let mut why = Vec::new();
        for one in std::mem::take(&mut self.desk.built.left) {
            // It was stored after all.
            if self.desk.library.with_file(&hash_of(&one.bytes)).is_some() {
                continue;
            }
            if let Err(e) = self.bring_left_track(&one) {
                // The others come all the same. This one is set aside, and is not tried again before there is another game.
                say("a track that was not stored cannot be opened");
                why.push(e.message);
                self.desk.built.unopened.push(one);
            }
            // The next one may be the same track.
            self.see_changes();
        }
        let text = match &why[..] {
            [] => return,
            [why] => format!("A track that was not stored can't be opened: {why}."),
            [why, ..] => format!(
                "{} tracks that were not stored can't be opened. The first one: {why}.",
                self.desk.built.unopened.len()
            ),
        };
        self.warn(text, None);
    }

    fn bring_left_track(&mut self, one: &LeftTrack) -> Result<(), tmds_session::Error> {
        let mut session = self.host.shell().session();
        let links = &mut self.desk.built.links;
        let same = session.track_of_file(&one.bytes);
        // Two windows have left the same.
        let is_same = |n: u32| session.is_as_in(n, &one.bytes);
        if same.is_some_and(is_same) {
            return Ok(());
        }
        let same = same.and_then(|n| links.iter_mut().find(|l| l.number == n));
        match same {
            // Nobody has changed it since: it goes on where it was.
            Some(l) if l.is_stored() && l.item == one.base => {
                session.renew_track(l.number, &one.bytes)?;
                l.seen = session.track_version(l.number).unwrap_or_default();
                l.at_once = true;
            }
            Some(_) => {
                let number = session.bring_track(&one.bytes)?;
                let name = session.state().doc.built(number).map(|t| t.name.clone());
                let name = beside(&name.unwrap_or_else(|| "Track".into()));
                session.split_track(number, &name)?;
                session.drop_track(number);
            }
            None => drop(session.bring_track(&one.bytes)?),
        }
        Ok(())
    }

    /// Without a game: those that wait for one are only here, and go with the window.
    fn tell_left_tracks(&mut self) {
        let library = &self.desk.library;
        let left = self.desk.built.left.iter().chain(&self.desk.built.unopened);
        let lost = left.filter(|t| library.with_file(&hash_of(&t.bytes)).is_none());
        let names = lost.map(|t| build::name_of(&t.bytes).unwrap_or_default());
        self.host.open_tracks = names.map(|n| format!("the track \"{n}\"")).collect();
    }

    /// Whether a tab that goes may leave tracks behind: the box is ticked, and that is known. As for finished drives, it is no matter whether the storage takes
    /// anything at the moment: just then nothing else has them.
    pub(in crate::app) fn may_leave_tracks(&self) -> bool {
        let library = &self.desk.library;
        library.keeps() && !library.is_unknown() && !library.has_no_place()
    }

    /// What a tab that goes would leave behind, by the numbers of the tracks. In a browser no frame comes any more then.
    fn tell_bases(&mut self, may_keep: bool) {
        let links = self.desk.built.links.iter();
        let bases = links.map(|l| (l.number, l.item.clone()));
        let bases: BTreeMap<u32, Option<Meant>> = bases.collect();
        self.host.tell_bases(bases, may_keep);
    }

    // --- the names, for the bin --------------------------------------------------------------------------------

    /// The layouts that the track in a file is known to have had: `None` without a game, which alone can tell. None at all, if it is no track.
    pub(super) fn layouts_in(&self, bytes: Option<&[u8]>) -> Option<Vec<[u8; 20]>> {
        let session = self.host.shell().session();
        session.state().building.kit()?;
        Some(
            bytes
                .and_then(|b| session.layouts_in(b))
                .unwrap_or_default(),
        )
    }

    fn has_blocks(&self) -> bool {
        let session = self.host.shell().session();
        session.state().building.kit().is_some()
    }

    /// The next track in the bin of which nobody knows the name, since on its page they would all look alike; or the layouts, which the drives that were made on
    /// it ask for wherever they are shown.
    pub(super) fn next_name(&self) -> Option<Item> {
        let desk = &self.desk;
        let has_blocks = self.has_blocks();
        let is_asked = desk.page == Page::Bin || has_blocks;
        let known = desk.built.named_in == (desk.library.lists, has_blocks);
        if !is_asked || known || desk.library.is_busy() {
            return None;
        }
        let index = desk.library.index()?;
        let bin = desk.library.bin()?;
        let all = bin.order.iter().filter_map(|at| index.items.get(*at));
        let mut tracks = all.filter(|i| i.own_kind() == TRACK);
        let is_new = |i: &&Item| {
            let file = i.own_file();
            let lacks_layouts = has_blocks && !desk.built.layouts.contains_key(file);
            let is_known = desk.built.names.contains_key(file) && !lacks_layouts;
            !is_known && i.can_come_back()
        };
        tracks.find(is_new).cloned()
    }

    /// All names are known that can be.
    pub(super) fn names_are_known(&mut self) {
        let has_blocks = self.has_blocks();
        if (self.desk.page == Page::Bin || has_blocks) && !self.desk.library.is_busy() {
            self.desk.built.named_in = (self.desk.library.lists, has_blocks);
        }
    }

    /// The view says whether a track is kept, and closing the window asks for one that is not.
    fn tell_tracks(&mut self) {
        let can = self.desk.library.keeps_new();
        let mut session = self.host.shell().session();
        let mut only_open = Vec::new();
        // At the end of a visit that does not wait any longer, also those that wait are named.
        let is_late = self.desk.built.is_late();
        for l in &self.desk.built.links {
            let kept = match l.is_stored() {
                true => TrackKept::Kept,
                false if can && l.trouble.is_none() && !is_late => TrackKept::Waits,
                false => TrackKept::Open,
            };
            if kept == TrackKept::Open
                && let Some(t) = session.state().doc.built(l.number)
            {
                only_open.push(format!("the track \"{}\"", t.name));
            }
            session.set_track_kept(l.number, kept);
        }
        session.set_tracks_are_stored(can);
        drop(session);
        // Those that cannot be opened are named as well: they go with the window like all.
        let unopened = self.desk.built.unopened.iter();
        only_open.extend(unopened.map(|t| match build::name_of(&t.bytes) {
            Some(name) => format!("the track \"{name}\""),
            None => "a track that can't be opened".to_owned(),
        }));
        self.host.open_tracks = only_open;
        self.host.keeping |= can && self.desk.built.waits();
        let may_leave = self.may_leave_tracks();
        self.tell_bases(may_leave);
        #[cfg(target_arch = "wasm32")]
        if self.desk.built.is_all_stored() {
            self.host.nothing_is_left();
        }
    }

    /// The window is to be closed. Whether it has to stay for a moment, until everything is stored.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn stores_before_closing(&mut self, ctx: &egui::Context) -> bool {
        if self.desk.game.is_none() {
            return false;
        }
        self.see_changes();
        let built = &mut self.desk.built;
        if built.closing.is_none() {
            // Once more, whatever was in the way: before anybody is asked.
            built.try_again();
        }
        built.closing.get_or_insert_with(Instant::now);
        built.links.iter_mut().for_each(|l| l.at_once = true);
        // Its answers come here: a window that nobody sees has no frames.
        self.poll_library(ctx);
        let built = &self.desk.built;
        if self.desk.library.keeps_new() && built.waits() && !built.is_late() {
            ctx.request_repaint_after(Duration::from_millis(30));
            return true;
        }
        self.tell_tracks();
        self.desk.built.closing = None;
        false
    }

    /// Whatever is not stored yet is stored now, without waiting for the answer.
    pub(super) fn store_tracks_now(&mut self) {
        self.see_changes();
        if !self.desk.library.keeps_new() {
            return;
        }
        let links = self.desk.built.links.iter();
        let is_on_its_way = |l: &Link| l.writing.as_ref().is_some_and(|w| w.1 == l.seen);
        let waits = links.filter(|l| l.stored != l.seen && !is_on_its_way(l));
        // One that is being stored for the first time gets its thing in the library only with the answer.
        let waits = waits.filter(|l| l.writing.is_none() || l.item.is_some());
        let all: Vec<u32> = waits.map(|l| l.number).collect();
        for number in all {
            self.store_track(number);
        }
    }
}
