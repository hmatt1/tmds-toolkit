//! The recycle bin (`docs/studio/library.md` 15). Whatever leaves the library goes there, and stays until somebody deletes it for good. A part of
//! `flow.rs`; the page itself is in `pages.rs`, and what happens to the bytes in `index.rs`.
//!
//! **Only the person at the window deletes a stored thing for good,** and only after a question that says what it is and that nobody can bring it back.
//! There is no command for that. A program that takes a ghost off its track changes nothing here (`on_track.rs`).
//!
//! **What has not worked is only said after another look at the list** ([`TmdsApp::has_failed`]): some of it may have happened all the same, and another
//! window may have done something, too.
//!
//! Messages here name things. So they are not logged like the others.

use tmds_session::Retries;

use super::*;
use crate::library::index::{Index, MAX_KEPT, Meant, bin_name, by as whom, how};
use crate::library::store::ago;

/// What becomes of something in the window when it has gone into the bin.
pub enum Leaving {
    /// It is closed, and that is said.
    Close,
    /// A save that was not to be kept any more: it stays open.
    Stay(u32),
    /// The same for a ghost, which has not been open until now.
    StayGhost(Held),
    /// Ctrl+Z has taken this ghost of the project away. Under the picture there is a way back already.
    Undone,
    Quiet,
}

/// Something that is being deleted.
struct Deleting {
    id: String,
    name: String,
    kind: String,
    /// Its bytes' own SHA-1.
    file: String,
    was_in_bin: bool,
}

/// A change that the store has said no to.
struct Failed {
    edit: Edit,
    why: Trouble,
    /// What its things were called, by their ids. Those that are gone by now cannot be asked any more.
    names: HashMap<String, String>,
    /// There was something in the library.
    had: bool,
}

/// Ghosts that somebody has taken off their track together with kept ones.
#[derive(Default)]
pub struct Others {
    /// They were only open: there may be no other copy.
    pub closed: Vec<Held>,
    /// The same, but they were in the recycle bin already.
    pub binned: Vec<Meant>,
}

/// Where something is now.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Where {
    Library,
    Bin,
    Gone,
}

/// What is on its way, and how the page is.
#[derive(Default)]
pub struct Bin {
    /// Into the bin, by their ids.
    leaving: Vec<(String, Leaving)>,
    /// What the message about those that are leaving is to speak of as well.
    others: Others,
    /// Out of it, and whether that is said elsewhere.
    coming_back: HashMap<String, bool>,
    deleting: Vec<Deleting>,
    /// Until the list has been read again.
    failed: Vec<Failed>,
    /// Saves that nobody has had here before they were added just now, by their ids: "Don't keep it" in that very message deletes them.
    pub just_added: HashSet<String>,
    /// How many more rows of the page somebody has asked for.
    more: usize,
}

/// Rows of the page at first. Each one more costs time in every picture.
const ROWS: usize = 100;

impl Bin {
    /// Whether this thing is about to leave the library, or the bin.
    pub fn is_going(&self, id: &str) -> bool {
        self.leaving.iter().any(|l| l.0 == id) || self.deleting.iter().any(|d| d.id == id)
    }

    pub fn is_coming_back(&self, id: &str) -> bool {
        self.coming_back.contains_key(id)
    }

    /// Those of an earlier removal may still wait, while the list is read again after a failure.
    pub fn go_with_them(&mut self, others: Others) {
        self.others.closed.extend(others.closed);
        self.others.binned.extend(others.binned);
    }
}

/// "Stadium A1, Stadium B2 and Desert C3", or how many there are.
fn tracks_of(tracks: &[TrackSource]) -> String {
    let names: Vec<String> = tracks.iter().map(race_name).collect();
    match &names[..] {
        [one] => one.clone(),
        [some @ .., last] if some.len() < 3 => format!("{} and {last}", some.join(", ")),
        all => format!("{} tracks", all.len()),
    }
}

/// What the best drive on these is called: "fastest", or with a platform track among them, where retries count, "best".
fn best_on(tracks: &[TrackSource]) -> &'static str {
    let mut all = tracks.iter().map(tmds_session::best_is_called);
    all.find(|b| *b == "best").unwrap_or("fastest")
}

/// "\"Lap\" and \"Dash\"", or how many there are.
fn named(names: &[String]) -> String {
    let quoted = |n: &String| format!("\"{n}\"");
    match names {
        [one] => quoted(one),
        [some @ .., last] if some.len() < 3 => {
            let some: Vec<String> = some.iter().map(quoted).collect();
            format!("{} and {}", some.join(", "), quoted(last))
        }
        all => format!("{} things", all.len()),
    }
}

/// One word or the other, for one or for several.
fn of<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    if n == 1 { one } else { many }
}

/// How it has got there.
fn by(item: &Item) -> &'static str {
    match item.how() {
        _ if item.is_by_program() => "by a program",
        how::MOVED => "moved here",
        how::NOT_KEPT => "not stored",
        how::UNDONE => "by Ctrl+Z",
        how::CLOSED => "closed before it was stored",
        how::REPLACED => "stored again with other buttons",
        how::FOUND => "found again, without its name",
        how::UPDATED => "an older version, replaced by a newer one",
        how::TAKEN_BACK => "a newer version, taken back",
        "tidied" => "tidied up",
        _ => "",
    }
}

fn kinds(items: &[Item]) -> Vec<&str> {
    items.iter().map(Item::own_kind).collect()
}

impl TmdsApp {
    // --- into it --------------------------------------------------------------------------------------------

    /// Takes a thing out of the library: the game is forgotten, everything else goes into the recycle bin.
    pub fn remove(&mut self, thing: &Thing) {
        if *thing == Thing::Game {
            return self.forget_game();
        }
        if let Some(item) = self.item_of(thing).cloned() {
            self.move_to_bin(vec![(item, Leaving::Close)], how::MOVED);
        }
    }

    /// The thing as the library has it.
    fn item_of(&self, thing: &Thing) -> Option<&Item> {
        let desk = &self.desk;
        let index = desk.library.index()?;
        match thing {
            Thing::Game => index.game(),
            Thing::Save(id) => index.item(&desk.save(*id)?.kept.as_ref()?.0),
            Thing::Single => desk.kept_single(),
            Thing::Stored(id) => index.item(id),
            Thing::Ghost(_) | Thing::Pack(_) => None,
        }
    }

    pub(super) fn move_to_bin(&mut self, all: Vec<(Item, Leaving)>, how: &'static str) {
        if all.is_empty() {
            return;
        }
        let items = all.iter().map(|(i, _)| i.meant()).collect();
        let leaving = all.into_iter().map(|(i, l)| (i.id, l));
        self.desk.bin.leaving.extend(leaving);
        let by = whom::PERSON;
        let edit = Edit::Move { items, how, by };
        self.desk.library.change(edit, None);
    }

    /// What was put back goes there again: "Undo".
    pub(super) fn move_back(&mut self, items: &[Meant]) {
        let index = self.desk.library.index();
        let find = |(id, file): &Meant| index?.item(id).filter(|i| i.file == *file);
        let all = items.iter().filter_map(find);
        let all = all.map(|i| (i.clone(), Leaving::Close)).collect();
        self.move_to_bin(all, how::MOVED);
    }

    fn take_leaving(&mut self, id: &str) -> Option<Leaving> {
        let leaving = &mut self.desk.bin.leaving;
        let at = leaving.iter().position(|(i, _)| i == id)?;
        Some(leaving.remove(at).1)
    }

    /// Where these are, as far as the list says.
    fn where_are(&self, items: &[Meant]) -> Vec<(Meant, Where)> {
        let index = self.desk.library.index();
        let all = index.into_iter().flat_map(|i| &i.items);
        let all: HashMap<&str, &Item> = all.map(|i| (i.id.as_str(), i)).collect();
        let one = |m: &Meant| {
            let place = match all.get(m.0.as_str()) {
                Some(i) if i.is_in_bin() => Where::Bin,
                Some(_) => Where::Library,
                None => Where::Gone,
            };
            (m.clone(), place)
        };
        items.iter().map(one).collect()
    }

    /// The store has done it. What is damaged is where it was: nobody could put it back.
    pub(super) fn has_moved(&mut self, items: &[Meant]) {
        let (mut moved, mut stays) = (Vec::new(), Vec::new());
        for ((id, file), place) in self.where_are(items) {
            let leaving = self.take_leaving(&id);
            if place != Where::Bin {
                self.desk.links.was_quiet(&file);
                stays.push((id, file));
                continue;
            }
            self.desk.unread.remove(&id);
            self.desk.bin.just_added.remove(&id);
            match leaving {
                Some(Leaving::Stay(save)) => self.tell_of_save(Saves::InBin, save),
                Some(Leaving::StayGhost(held)) => {
                    let is_quiet = self.desk.links.was_quiet(&file);
                    let ghost = self.push_ghost(held);
                    if !is_quiet {
                        self.tell_of_open_ghost(ghost, true);
                    }
                }
                Some(Leaving::Undone) => say("a drive that was undone is in the recycle bin"),
                Some(Leaving::Quiet) => say("a ghost that was replaced is in the recycle bin"),
                Some(Leaving::Close) | None => {
                    self.close_thing(&file);
                    moved.push((id, bin_name(&file)));
                }
            }
        }
        if !moved.is_empty() || !stays.is_empty() {
            let Others { closed, binned } = std::mem::take(&mut self.desk.bin.others);
            moved.extend(binned);
            self.tell_of_others(Others {
                closed,
                binned: moved,
            });
        }
        if !stays.is_empty() {
            let index = self.desk.library.index();
            let names = stays.iter().filter_map(|m| Some(&index?.entry(&m.0)?.name));
            let names: Vec<String> = names.cloned().collect();
            let n = stays.len();
            let text = format!(
                "{} {} damaged, so {} not moved to the recycle bin: nobody could put {} back.",
                named(&names),
                of(n, "is", "are"),
                of(n, "it was", "they were"),
                of(n, "it", "them"),
            );
            self.name_it(text, true, vec![Do::AskDelete(stays)]);
        }
    }

    /// Ghosts that are gone from their track without anything going into the bin with them.
    pub(super) fn tell_of_others(&mut self, others: Others) {
        if others.binned.is_empty() {
            self.tell_of_gone_ghosts(others.closed);
        } else {
            self.tell_of_moved(others.binned, others.closed);
        }
    }

    /// Whatever in the window shows the thing with this file.
    fn close_thing(&mut self, file: &str) {
        let save = self.desk.saves.iter().find(|s| s.sha1 == file);
        if let Some(id) = save.map(|s| s.id) {
            self.close_save(id);
        }
        let single = self.desk.single.as_ref().and_then(|s| s.file.as_ref());
        if single.is_some_and(|f| f.sha1_hex() == file) {
            self.desk.single = None;
        }
        self.take_off_track(file);
        self.put_pack_away(file);
    }

    fn is_shown(&self, file: &str) -> bool {
        let desk = &self.desk;
        let single = desk.single.as_ref().and_then(|s| s.file.as_ref());
        desk.saves.iter().any(|s| s.sha1 == file)
            || single.is_some_and(|f| f.sha1_hex() == file)
            || desk.ghosts.iter().any(|g| g.held.file.sha1 == file)
            || desk.packs.has(file)
    }

    // --- out of it ------------------------------------------------------------------------------------------

    /// `is_quiet`: the person sees it without a message.
    pub(super) fn put_back(&mut self, items: Vec<Meant>, is_quiet: bool) {
        if items.is_empty() {
            return;
        }
        let ids = items.iter().map(|(id, _)| (id.clone(), is_quiet));
        self.desk.bin.coming_back.extend(ids);
        self.desk.library.change(Edit::PutBack(items), None);
    }

    /// The store has done as much of it as it could. What is still in the bin has a reason to be there.
    pub(super) fn has_put_back(&mut self, items: &[Meant]) {
        let mut back = Vec::new();
        let (mut twice, mut no_room, mut damaged) = (0, Vec::new(), Vec::new());
        let mut versions = Vec::new();
        let mut missing = 0;
        let mut watch = None;
        let index = self.desk.library.index();
        let all = index.into_iter().flat_map(|i| &i.items);
        let mut all: HashMap<String, Item> = {
            let ids: HashSet<&String> = items.iter().map(|m| &m.0).collect();
            let its = all.filter(|i| ids.contains(&i.id));
            its.map(|i| (i.id.clone(), i.clone())).collect()
        };
        let kept = |kind: Option<&str>| {
            let kept = index.into_iter().flat_map(Index::kept);
            kept.filter(|i| kind.is_none_or(|k| i.kind == k)).count()
        };
        let (is_full, has_all_saves) = (kept(None) >= MAX_KEPT, kept(Some(SAVE)) >= MAX_SAVES);
        let there = index.into_iter().flat_map(Index::kept);
        let there: HashSet<String> = there.map(|i| i.id.clone()).collect();
        for (id, _) in items {
            let is_quiet = self.desk.bin.coming_back.remove(id) == Some(true);
            let waits = self.desk.links.when_back.take_if(|w| w.0 == *id);
            let Some(item) = all.remove(id) else {
                missing += 1;
                continue;
            };
            if item.is_in_bin() {
                if self.desk.library.with_file(item.own_file()).is_some() {
                    twice += 1;
                } else if items.len() > 1
                    && let Some(of) = item.version_of()
                    && there.contains(of)
                {
                    versions.push(item.own_kind().to_owned());
                } else if is_full || has_all_saves && item.own_kind() == SAVE {
                    no_room.push(item);
                } else {
                    damaged.push(item);
                }
                continue;
            }
            self.desk.unread.remove(id);
            self.desk.refused.remove(&item.file);
            self.nothing_undoes(&item.file);
            watch = waits.map(|w| w.1).or(watch);
            if item.kind == GHOST {
                // It need not be in memory as well.
                self.desk.ghosts.retain(|g| g.held.file.sha1 != item.file);
                self.back_on_track(&item.file);
            }
            if !is_quiet {
                back.push(item);
            }
        }
        if let Some(file) = watch {
            self.watch(&file);
        }
        let mut text = match &back[..] {
            [] => String::new(),
            [one] => format!("\"{}\" is back.", self.desk.built.called(one)),
            all => format!("{} are back.", rules::list_of(&kinds(all))),
        };
        match (twice, back.len()) {
            (0, _) => {}
            (1, 0) => text.push_str(
                "It is in your library already, so the one in the recycle bin stays there.",
            ),
            (n, _) => text.push_str(&format!(
                " {n} {} in your library already, so {} in the recycle bin.",
                of(n, "is", "are"),
                of(n, "that one stays", "those stay"),
            )),
        }
        let blocks = versions.iter().filter(|k| *k == BLOCK).count();
        for (n, one, many) in [
            (
                versions.len() - blocks,
                "other version of a save stays",
                "other versions of saves stay",
            ),
            (
                blocks,
                "older version of a block stays",
                "older versions of blocks stay",
            ),
        ] {
            if n > 0 {
                text.push_str(&format!(" {n} {} in the recycle bin.", of(n, one, many)));
            }
        }
        let names = |of: &[Item]| named(&of.iter().map(|i| i.name.clone()).collect::<Vec<_>>());
        if !no_room.is_empty() {
            let why = if is_full {
                format!("your library is full, with {MAX_KEPT} things")
            } else {
                format!("there can't be more than {MAX_SAVES} saves")
            };
            let stay = of(no_room.len(), "stays", "stay");
            let all = names(&no_room);
            text.push_str(&format!(" {all} {stay} in the recycle bin: {why}."));
        }
        if !damaged.is_empty() {
            text.push_str(&format!(
                " {} {} damaged and {} in the recycle bin.",
                names(&damaged),
                of(damaged.len(), "is", "are"),
                of(damaged.len(), "stays", "stay"),
            ));
        }
        if missing > 0 {
            text.push_str(&format!(
                " {missing} {} not in the recycle bin any more.",
                of(missing, "is", "are")
            ));
        }
        say("things came back out of the recycle bin");
        if text.is_empty() {
            return;
        }
        let places = |i: &Item| self.places(&i.file, i.on.as_deref());
        let mut what = Vec::new();
        match &back[..] {
            [] => {}
            [one] => {
                if one.kind == GHOST && !places(one).is_empty() {
                    what.push(Do::Watch(one.file.clone()));
                }
            }
            all => what.push(Do::MoveBack(all.iter().map(Item::meant).collect())),
        }
        if !damaged.is_empty() {
            what.push(Do::AskDelete(damaged.iter().map(Item::meant).collect()));
        }
        self.name_it(text.trim_start().to_owned(), back.is_empty(), what);
        if no_room.is_empty() && missing == 0 {
            self.only_confirms();
        }
    }

    /// The bytes with this SHA-1 are a thing of their own, or gone for good: no message brings them back in the place of another version of a save.
    fn nothing_undoes(&mut self, file: &str) {
        for n in &mut self.desk.notices {
            n.what
                .retain(|d| !matches!(d, Do::Undo(Back::Version(_, v)) if v.sha1 == file));
        }
    }

    // --- for good -------------------------------------------------------------------------------------------

    /// First the question, whatever button it was.
    pub(super) fn ask_delete(&mut self, items: &[Meant]) {
        // One question at a time.
        self.desk.notices.retain(|n| !n.asks_to_delete());
        let items = self.still_there(items, false);
        if items.is_empty() {
            return;
        }
        let text = self.delete_question(&items);
        let meant = items.iter().map(Item::meant).collect();
        self.name_it(text, true, vec![Do::Delete(meant)]);
    }

    pub(super) fn ask_delete_thing(&mut self, thing: &Thing) {
        if let Some(meant) = self.item_of(thing).map(Item::meant) {
            self.ask_delete(&[meant]);
        }
    }

    /// Those of them that are as they were meant. `in_bin`: and in the bin.
    fn still_there(&self, items: &[Meant], in_bin: bool) -> Vec<Item> {
        let index = self.desk.library.index();
        let all = index.into_iter().flat_map(|i| &i.items);
        let all: HashMap<&str, &Item> = all.map(|i| (i.id.as_str(), i)).collect();
        let find = |(id, file): &Meant| {
            let i = all.get(id.as_str()).filter(|i| i.file == *file)?;
            (i.is_in_bin() || !in_bin).then(|| (*i).clone())
        };
        items.iter().filter_map(find).collect()
    }

    fn delete_question(&self, items: &[Item]) -> String {
        let on = |i: &Item| match self.places(i.own_file(), i.on.as_deref())[..] {
            [t] if i.own_kind() == GHOST => Some(t),
            _ => None,
        };
        let fastest = self.fastest_of(items, false);
        if let [one] = items {
            let time = one.ghost.as_ref().map(Facts::time_text);
            let about = match (time, on(one)) {
                (Some(time), Some(t)) => format!(" {time} on {}.", race_name(&t)),
                (Some(time), None) => format!(" {time}."),
                _ => String::new(),
            };
            let fastest = match &fastest[..] {
                [] => "",
                [(t, _), ..] if best_on(&[*t]) == "best" => {
                    " None that you have stored there is better."
                }
                _ => " None that you have stored there is faster.",
            };
            let made_on = self.made_on_these(items) + &self.driven_on_these(items);
            return format!(
                "Delete \"{}\" for good?{about}{made_on}{fastest} Nobody can bring it back after that.",
                self.desk.built.called(one)
            );
        }
        let mut tracks: Vec<TrackSource> = items.iter().filter_map(on).collect();
        tracks.sort();
        tracks.dedup();
        let from = match &tracks[..] {
            [] => String::new(),
            all => format!(" Ghosts of {}.", tracks_of(all)),
        };
        let fastest = match &fastest[..] {
            [] => String::new(),
            [(t, time)] => {
                let best = best_on(&[*t]);
                format!(" Your {best} on {}, {time}, is one of them.", race_name(t))
            }
            all => {
                let all: Vec<TrackSource> = all.iter().map(|f| f.0).collect();
                let best = best_on(&all);
                format!(" Your {best} on {} are among them.", tracks_of(&all))
            }
        };
        let made_on = self.made_on_these(items);
        let made_on = made_on.replace(" made on it.", " made on the tracks among them.");
        let made_on = made_on.replace("without that track", "without them");
        let made_on = made_on + &self.driven_on_these(items);
        format!(
            "Delete {} for good?{from}{made_on}{fastest} Nobody can bring them back after that.",
            rules::list_of(&kinds(items))
        )
    }

    /// What is to be said of the drives that were made on the tracks among these.
    fn made_on_these(&self, items: &[Item]) -> String {
        let built = &self.desk.built;
        let tracks = || items.iter().filter(|i| i.own_kind() == TRACK);
        let had = |i: &Item| match built.number_of(&i.id) {
            Some(number) => self.layouts_built(number),
            None => built.layouts_of(i.own_file()).to_vec(),
        };
        let all: Vec<[u8; 20]> = tracks().flat_map(had).collect();
        self.made_on(&all, tracks().all(Item::is_in_bin))
    }

    /// Those of these drives of one's own that are the best of all that are kept on their track, one for each track: the fastest, on a platform track the one
    /// with the fewest retries, and of two that are as good the earlier one. Where nobody knows the retries of one, none is said to be the best. `beside`:
    /// only where there are others.
    fn fastest_of(&self, items: &[Item], beside: bool) -> Vec<(TrackSource, String)> {
        let index = self.desk.library.index();
        // Its track, whether it is one of these, and by what it is compared: less is better. Only one's own can be that, and only what can be driven like that.
        let finish = |i: &Item, is_this: bool| {
            let facts = i.ghost.as_ref()?;
            let is_own = i.from.as_deref() == Some(DRIVE);
            let is_one_go = self.is_one_go(i.own_file(), facts) != Some(false);
            if !is_own || !is_one_go {
                return None;
            }
            let [t] = self.places(i.own_file(), i.on.as_deref())[..] else {
                return None;
            };
            let score = facts.score_on(&t)?;
            Some((t, is_this, (score.rank(), i.added), score))
        };
        let these: HashSet<&str> = items.iter().map(|i| i.id.as_str()).collect();
        let others = index.into_iter().flat_map(Index::kept);
        let others = others.filter(|i| !these.contains(i.id.as_str()));
        let all = items.iter().filter_map(|i| finish(i, true));
        let all: Vec<_> = all.chain(others.filter_map(|i| finish(i, false))).collect();
        let mut tracks: Vec<TrackSource> = Vec::new();
        for (t, is_this, ..) in &all {
            if *is_this && !tracks.contains(t) {
                tracks.push(*t);
            }
        }
        let best_on = |t: TrackSource| {
            let there = || all.iter().filter(move |a| a.0 == t);
            let has_others = there().any(|a| !a.1);
            let is_known = there().all(|a| a.3.retries != Retries::Unknown);
            let (_, is_this, _, score) = there().min_by_key(|a| a.2)?;
            (*is_this && is_known && (has_others || !beside)).then(|| (t, score.text()))
        };
        tracks.into_iter().filter_map(best_on).collect()
    }

    /// The person has said yes.
    pub(super) fn delete(&mut self, items: Vec<Meant>) {
        let there = self.still_there(&items, false).into_iter();
        let deleting: Vec<_> = there
            .map(|i| Deleting {
                kind: i.own_kind().to_owned(),
                file: i.own_file().to_owned(),
                was_in_bin: i.is_in_bin(),
                name: self.desk.built.called(&i).to_owned(),
                id: i.id,
            })
            .collect();
        self.desk.bin.deleting.extend(deleting);
        self.desk.library.change(Edit::Delete(items), None);
    }

    /// `is_left`: they are off the list, but a copy could not be removed yet.
    pub(super) fn has_deleted(&mut self, items: &[Meant], is_left: bool) {
        let ids: HashSet<&String> = items.iter().map(|m| &m.0).collect();
        let all = std::mem::take(&mut self.desk.bin.deleting);
        let (mine, others): (Vec<_>, Vec<_>) = all.into_iter().partition(|d| ids.contains(&d.id));
        self.desk.bin.deleting = others;
        let index = self.desk.library.index().filter(|_| !is_left);
        let there = index.into_iter().flat_map(|i| &i.items);
        let there: HashSet<String> = there.map(|i| i.id.clone()).collect();
        let (still, gone): (Vec<_>, Vec<_>) = mine.into_iter().partition(|d| there.contains(&d.id));
        let mut open = 0;
        for d in &gone {
            self.is_deleted(d);
            open += usize::from(self.is_shown(&d.file));
        }
        say("deleted things for good");
        if is_left {
            let text = HERE.not_done(gone.len().max(1), Trouble::Left, "deleted");
            return self.warn(text.into_owned(), Some(Do::OpenLibrary));
        }
        let left = self.desk.library.bin().map_or(0, |b| b.all.len());
        let mut text = match &gone[..] {
            [] => "Nothing was deleted.".to_owned(),
            all if left == 0 && all.iter().all(|d| d.was_in_bin) && all.len() > 1 => {
                "The recycle bin is empty.".into()
            }
            [one] => format!("\"{}\" is deleted.", one.name),
            all => {
                let kinds: Vec<&str> = all.iter().map(|d| d.kind.as_str()).collect();
                format!("Deleted: {}.", rules::list_of(&kinds))
            }
        };
        if open > 0 {
            let who = match (gone.len(), open) {
                (1, _) => "It is".to_owned(),
                (_, 1) => "1 of them is".into(),
                (_, n) => format!("{n} of them are"),
            };
            text.push_str(&format!(" {who} still open {}.", HERE.closing()));
        }
        if !still.is_empty() {
            text.push_str(&format!(
                " {} had been put back by another window, and {} still there.",
                still.len(),
                of(still.len(), "is", "are")
            ));
        }
        if left > 0 && gone.len() > 1 {
            let is = of(left, "is", "are");
            text.push_str(&format!(" {left} {is} still in the recycle bin."));
        }
        self.name_it(text, false, Vec::new());
        if open == 0 && still.is_empty() {
            self.only_confirms();
        }
    }

    /// Nothing in the window brings it back. What is open without being kept stays there: from now on it is only that.
    fn is_deleted(&mut self, d: &Deleting) {
        self.desk.unread.remove(&d.id);
        if !d.was_in_bin {
            self.close_thing(&d.file);
        }
        // The same bytes can be there as another thing.
        let library = &self.desk.library;
        let another = library.with_file(&d.file).or(library.binned_with(&d.file));
        if another.is_some_and(|i| i.id != d.id) {
            return;
        }
        self.nothing_undoes(&d.file);
        self.is_only_open(&d.file);
        for number in self.desk.links.let_go_of(&d.file) {
            self.host.shell().session().is_gone_for_good(number);
        }
    }

    /// Messages that say of this open save or ghost that it is in the bin.
    fn is_only_open(&mut self, file: &str) {
        let saves = self.desk.saves.iter().filter(|s| s.sha1 == file);
        let saves: Vec<u32> = saves.map(|s| s.id).collect();
        let ghosts = self.desk.ghosts.iter();
        let ghosts = ghosts.filter(|g| g.held.file.sha1 == file);
        let ghosts: Vec<u32> = ghosts.map(|g| g.id).collect();
        self.desk.notices.retain_mut(|n| {
            if let Some((how @ Saves::InBin, ids)) = &mut n.saves {
                ids.retain(|id| !saves.contains(id));
                n.text = HERE.saves(*how, ids.len());
                return !ids.is_empty();
            }
            if let Some((true, ids)) = &mut n.ghosts {
                ids.retain(|id| !ghosts.contains(id));
                n.text = HERE.ghosts_open(ids.len(), true);
                return !ids.is_empty();
            }
            true
        });
    }

    // --- what has not worked --------------------------------------------------------------------------------

    /// The list is read again before anything is said about it.
    pub(super) fn has_failed(&mut self, edit: Edit, why: Trouble) {
        let index = self.desk.library.index();
        let all = index.into_iter().flat_map(|i| &i.items);
        let failed = Failed {
            edit,
            why,
            names: all.map(|i| (i.id.clone(), i.name.clone())).collect(),
            had: index.is_some_and(|i| !i.items.is_empty()),
        };
        self.desk.bin.failed.push(failed);
        self.desk.library.load();
    }

    /// `is_read`: the list is as it is now.
    pub(super) fn look_at_failures(&mut self, is_read: bool) {
        for f in std::mem::take(&mut self.desk.bin.failed) {
            // One that nobody has written: everything was forgotten, or the browser has cleared our storage.
            let is_new = |i: &Index| i.items.is_empty() && i.generation == 0;
            let is_wiped = is_read && f.had && self.desk.library.index().is_some_and(is_new);
            self.has_really_failed(f, is_read, is_wiped);
            if is_wiped {
                self.warn(HERE.all_gone().into(), None);
            }
        }
    }

    fn has_really_failed(&mut self, f: Failed, is_read: bool, is_wiped: bool) {
        let Failed { why, names, .. } = f;
        // `was`: where they were. Without a list nobody knows better: a newer version may have it now, which this one does not read.
        let split = |app: &Self, items: &[Meant], was: Where| {
            let mut all = [Vec::new(), Vec::new(), Vec::new()];
            for (m, place) in app.where_are(items) {
                let place = if is_read { place } else { was };
                all[place as usize].push(m);
            }
            all
        };
        // That is said already, with the way to that version.
        let is_said = why == Trouble::Newer;
        match f.edit {
            Edit::Move { items, .. } => {
                let [still, moved, gone] = split(self, &items, Where::Library);
                if !moved.is_empty() {
                    self.has_moved(&moved);
                }
                for (id, file) in still.iter().chain(&gone) {
                    self.take_leaving(id);
                    self.desk.links.was_quiet(file);
                }
                // Those that were only open are gone from their track all the same.
                let others = std::mem::take(&mut self.desk.bin.others);
                self.tell_of_others(others);
                self.say_gone(&gone, &names, is_wiped);
                if still.is_empty() || is_said {
                    return;
                }
                let n = still.len();
                let mut text = HERE
                    .not_done(n, why, "moved to the recycle bin")
                    .into_owned();
                if is_read {
                    let are = of(n, "It is", "They are");
                    text.push_str(&format!(" {are} still in your library."));
                }
                // Deleting makes room where there is none at all.
                let what = match why {
                    Trouble::Full | Trouble::TooMany | Trouble::Damaged => Do::AskDelete(still),
                    _ => Do::OpenLibrary,
                };
                self.warn(text, Some(what));
            }
            Edit::PutBack(items) => {
                let [back, still, gone] = split(self, &items, Where::Bin);
                if !back.is_empty() {
                    self.has_put_back(&back);
                }
                for (id, _) in still.iter().chain(&gone) {
                    self.desk.bin.coming_back.remove(id);
                }
                self.say_gone(&gone, &names, is_wiped);
                if still.is_empty() || is_said {
                    return;
                }
                let n = still.len();
                let mut text = HERE.not_done(n, why, "put back").into_owned();
                if is_read {
                    let are = of(n, "It is", "They are");
                    text.push_str(&format!(" {are} still in the recycle bin."));
                }
                self.warn(text, Some(Do::OpenBin));
            }
            Edit::Delete(items) => {
                let [kept, binned, gone] = split(self, &items, Where::Library);
                let still: Vec<Meant> = kept.into_iter().chain(binned).collect();
                if !still.is_empty() {
                    let ids: HashSet<&String> = still.iter().map(|m| &m.0).collect();
                    self.desk.bin.deleting.retain(|d| !ids.contains(&d.id));
                    if !is_said {
                        let text = HERE.not_done(still.len(), why, "deleted");
                        self.warn(text.into_owned(), Some(Do::OpenLibrary));
                    }
                }
                if !gone.is_empty() {
                    self.has_deleted(&gone, false);
                }
            }
            Edit::Forget { id, file } => {
                let [kept, ..] = split(self, &[(id.clone(), file)], Where::Library);
                if kept.is_empty() {
                    return self.has_forgotten(&id);
                }
                self.desk.parting.retain(|(p, _)| *p != id);
                if !is_said {
                    self.not_forgotten(why);
                }
            }
            _ => {}
        }
    }

    /// Another window has deleted them. With everything gone that is said once.
    fn say_gone(&mut self, gone: &[Meant], names: &HashMap<String, String>, is_wiped: bool) {
        if gone.is_empty() || is_wiped {
            return;
        }
        let names: Vec<String> = gone
            .iter()
            .filter_map(|m| names.get(&m.0).cloned())
            .collect();
        let text = format!(
            "{} {} not there any more: another window has deleted {} for good.",
            named(&names),
            of(gone.len(), "is", "are"),
            of(gone.len(), "it", "them"),
        );
        self.name_it(text, true, vec![Do::OpenLibrary]);
    }

    // --- messages -------------------------------------------------------------------------------------------

    /// A message with the name of a thing in it. What is logged says nothing of that.
    pub(in crate::app) fn name_it(&mut self, text: String, warn: bool, what: Vec<Do>) {
        self.desk.notices.retain(|n| n.text != text);
        self.desk.notices.push(Notice::new(text, warn, what));
    }

    /// What somebody has just done, whether with one thing or with many. Its **Undo** takes back that, and nothing that was done before: for the rest there
    /// is the bin.
    /// `closed`: ghosts that were only open and went with them.
    pub(super) fn tell_of_moved(&mut self, new: Vec<Meant>, closed: Vec<Held>) {
        if new.is_empty() {
            return;
        }
        say(&format!("moved {} into the recycle bin", new.len()));
        // Those that are in no bin have only their message.
        let mut before = Vec::new();
        self.desk.notices.retain_mut(|n| {
            if let Some(Do::PutBack(_, closed)) = n.what.first_mut() {
                before.append(closed);
                return false;
            }
            true
        });
        self.tell_of_gone_ghosts(before);
        let items = self.still_there(&new, true);
        if items.is_empty() {
            return self.tell_of_gone_ghosts(closed);
        }
        let (text, what) = self.moved_says(&items, closed);
        self.name_it(text, false, what);
    }

    /// What somebody knows a thing by. The list never has the name of a track.
    fn shown_name<'a>(&'a self, i: &'a Item) -> &'a str {
        let own = self.desk.built.name_in(i.own_file());
        own.filter(|_| i.own_kind() == TRACK).unwrap_or(&i.name)
    }

    fn moved_says(&self, items: &[Item], closed: Vec<Held>) -> (String, Vec<Do>) {
        let saves = items.iter().filter(|i| i.own_kind() == SAVE);
        let saves: Vec<Meant> = saves.map(Item::meant).collect();
        let mut text = match items {
            [one] => format!("\"{}\" is in the recycle bin", self.shown_name(one)),
            all => format!("{} are in the recycle bin", rules::list_of(&kinds(all))),
        };
        text.push_str(&match closed.len() {
            0 => ".".to_owned(),
            1 => ", and 1 ghost that was not stored is closed.".into(),
            n => format!(", and {n} ghosts that were not stored are closed."),
        });
        match (saves.len(), items.len()) {
            (0, _) => {}
            (1, 1) => text.push_str(" It still holds player names there."),
            _ => text.push_str(" Saves still hold player names there."),
        }
        let fastest = self.fastest_of(items, true);
        let tracks: Vec<TrackSource> = fastest.iter().map(|f| f.0).collect();
        match (&tracks[..], items.len()) {
            ([], _) => {}
            (t, 1) => {
                text.push_str(&format!(" It was your {} on {}.", best_on(t), tracks_of(t)));
            }
            (t, _) => {
                text.push_str(&format!(
                    " Your {} on {} went, too.",
                    best_on(t),
                    tracks_of(t)
                ));
            }
        }
        let meant = items.iter().map(Item::meant).collect();
        let mut what = vec![Do::PutBack(meant, closed)];
        if !saves.is_empty() {
            what.push(Do::AskDelete(saves));
        }
        let all = self.desk.library.bin().map_or(0, |b| b.all.len());
        if all > items.len() {
            what.push(Do::OpenBin);
        }
        (text, what)
    }

    /// What messages say and offer may not be so any more: another window, or Ctrl+Z, has been faster, or something else is the fastest now.
    pub(super) fn review_bin(&mut self) {
        let mut notices = std::mem::take(&mut self.desk.notices);
        let mut left = Vec::new();
        notices.retain_mut(|n| {
            let mut closed = Vec::new();
            let (items, asks) = match n.what.first_mut() {
                Some(Do::PutBack(all, with_them)) => {
                    closed.append(with_them);
                    (self.still_there(all, true), false)
                }
                Some(Do::Delete(all)) => (self.still_there(all, false), true),
                Some(Do::MoveBack(all)) => {
                    let left = self.still_there(all, false);
                    n.what.remove(0);
                    if !left.is_empty() {
                        let left = left.iter().map(Item::meant).collect();
                        n.what.insert(0, Do::MoveBack(left));
                    }
                    return true;
                }
                _ => return true,
            };
            if items.is_empty() {
                left.append(&mut closed);
                return false;
            }
            let (text, what) = if asks {
                let meant = items.iter().map(Item::meant).collect();
                (self.delete_question(&items), vec![Do::Delete(meant)])
            } else {
                self.moved_says(&items, closed)
            };
            if text == n.text {
                n.what = what;
            } else {
                // Another question, which nobody has read yet.
                *n = Notice::new(text, asks, what);
            }
            true
        });
        self.desk.notices = notices;
        // The others of that removal are back, or deleted. These are still only in a message.
        self.tell_of_gone_ghosts(left);
    }

    /// Why nothing more can be kept, if the list is full.
    pub(super) fn full_text(&self) -> Option<String> {
        let index = self.desk.library.index().filter(|i| i.is_full())?;
        Some(Self::is_full_text(index))
    }

    fn is_full_text(index: &Index) -> String {
        let (all, binned) = (index.items.len(), index.binned().count());
        if index.kept().count() >= MAX_KEPT || binned == 0 {
            return format!(
                "Your library is full: it has {} things. Move some to the recycle bin, and there is room again.",
                all - binned
            );
        }
        format!(
            "Your library is full. {binned} of its {all} things are in the recycle bin, and only emptying that makes room."
        )
    }

    /// The list was too long for one more, whatever the last look at it says.
    pub(super) fn list_is_full(&mut self) {
        let Some(index) = self.desk.library.index() else {
            return;
        };
        let (text, is_bin) = (Self::is_full_text(index), index.binned().next().is_some());
        let what = if is_bin { Do::OpenBin } else { Do::OpenLibrary };
        self.warn(text, Some(what));
    }

    /// There is no room on the device. What the bin holds is said, and nothing of it is touched.
    pub(super) fn no_room(&mut self, mut text: String) {
        let binned = self.desk.library.bin().map_or(0, |b| b.len);
        let mut what = Do::OpenLibrary;
        if binned > 0 {
            text.push_str(&format!(" The recycle bin holds {}.", rules::size(binned)));
            what = Do::OpenBin;
        }
        self.warn(text, Some(what));
    }

    // --- the page -------------------------------------------------------------------------------------------

    pub(super) fn bin_page(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        let nothing = crate::library::InBin::default();
        let library = &self.desk.library;
        let bin = library.bin().unwrap_or(&nothing);
        let now = now();
        let most = ROWS + self.desk.bin.more;
        let rows = bin.order.iter().take(most);
        let rows = rows.filter_map(|at| library.index()?.items.get(*at));
        let rows = rows.map(|i| {
            let on = i.on.as_deref();
            let what = match i.own_kind() {
                GHOST => self.ghost_text(i.own_file(), i.ghost.as_ref(), on, i.len),
                // What the list calls it is what it is.
                TRACK => i.name.clone(),
                SAVE => format!("Save · {} · holds player names", rules::size(i.len)),
                MODEL => format!("Model · {}", rules::size(i.len)),
                BLOCK => format!("Block · {}", rules::size(i.len)),
                SCRIPT => format!("Script · {}", rules::size(i.len)),
                PACK => Self::binned_pack_text(i),
                _ => format!("File · {}", rules::size(i.len)),
            };
            let since = ago(i.binned_at(), now);
            let since = match by(i) {
                "" => since,
                by => format!("{by} {since}"),
            };
            pages::BinRow {
                meant: i.meant(),
                name: self.shown_name(i),
                what: format!("{what} · {since}"),
            }
        });
        let shown = pages::BinShown {
            what: &bin.what,
            len: bin.len,
            left_out: bin.all.len().saturating_sub(most),
            rows: rows.collect(),
            all: &bin.all,
            changing: library.is_changing(),
            trouble: library.trouble(),
            place: HERE,
        };
        pages::bin(ui, &shown)
    }

    pub(super) fn show_more_of_bin(&mut self) {
        self.desk.bin.more += ROWS;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_ago() {
        for (seconds, said) in [
            (0, "just now"),
            (59, "just now"),
            (60, "1 minute ago"),
            (3599, "59 minutes ago"),
            (3600, "1 hour ago"),
            (86_399, "23 hours ago"),
            (86_400, "1 day ago"),
            (40 * 86_400, "40 days ago"),
        ] {
            assert_eq!(ago(1000, 1000 + seconds), said);
        }
        assert_eq!(ago(1000, 0), "just now", "a clock that was set back");
    }
}
