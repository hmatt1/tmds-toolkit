//! The recycle bin (`docs/studio/library.md` 15). Whatever leaves the library goes there, and stays until somebody deletes it for good. A part of
//! `flow.rs`; the page itself is in `pages.rs`, and what happens to the bytes in `index.rs`.
//!
//! **Only the person at the window deletes a stored thing for good,** and only after a question that says what it is and that nobody can bring it back.
//! There is no command for that. A program that takes a ghost off its track changes nothing here (`on_track.rs`).
//!
//! Messages here name things. So they are not logged like the others.

use tmds_core::ghosts::TICK;

use super::*;
use crate::library::index::{Index, MAX_KEPT, Meant, bin_name, how};

/// What becomes of something in the window when it has gone into the bin.
pub enum Leaving {
    /// It is closed, and that is said.
    Close,
    /// A save that was not to be kept any more: it stays open.
    Stay(u32),
    /// The same for a ghost, which has not been open until now.
    StayGhost(Held),
    /// Ctrl+Z has taken this ghost of the project away. Under the picture there is a way back already.
    Undone(u32),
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

/// What is on its way, and how the page is.
#[derive(Default)]
pub struct Bin {
    /// Into the bin, by their ids.
    leaving: Vec<(String, Leaving)>,
    /// Out of it, and whether that is said elsewhere.
    coming_back: HashMap<String, bool>,
    deleting: Vec<Deleting>,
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

/// How long ago, for people. The clock's own time would need the time zone, which nobody tells us on a desktop.
fn ago(then: u64, now: u64) -> String {
    let (n, what) = match now.saturating_sub(then) {
        0..60 => return "just now".into(),
        s @ 60..3600 => (s / 60, "minute"),
        s @ 3600..86_400 => (s / 3600, "hour"),
        s => (s / 86_400, "day"),
    };
    format!("{n} {what}{} ago", if n == 1 { "" } else { "s" })
}

/// How it has got there.
fn by(item: &Item) -> &'static str {
    match item.how() {
        _ if item.is_by_program() => "by a program",
        how::MOVED => "moved here",
        how::NOT_KEPT => "not kept",
        how::UNDONE => "by Ctrl+Z",
        how::CLOSED => "closed before it was kept",
        how::REPLACED => "kept again with other buttons",
        how::FOUND => "found again, without its name",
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
            Thing::Ghost(_) => None,
        }
    }

    pub(super) fn move_to_bin(&mut self, all: Vec<(Item, Leaving)>, how: &'static str) {
        if all.is_empty() {
            return;
        }
        let items = all.iter().map(|(i, _)| i.meant()).collect();
        let leaving = all.into_iter().map(|(i, l)| (i.id, l));
        self.desk.bin.leaving.extend(leaving);
        self.desk.library.change(Edit::Move { items, how }, None);
    }

    fn take_leaving(&mut self, id: &str) -> Option<Leaving> {
        let leaving = &mut self.desk.bin.leaving;
        let at = leaving.iter().position(|(i, _)| i == id)?;
        Some(leaving.remove(at).1)
    }

    pub(super) fn has_moved(&mut self, items: &[Meant]) {
        let mut moved = Vec::new();
        for (id, file) in items {
            self.desk.unread.remove(id);
            self.desk.bin.just_added.remove(id);
            match self.take_leaving(id) {
                Some(Leaving::Stay(save)) => self.tell_of_save(Saves::InBin, save),
                Some(Leaving::StayGhost(held)) => {
                    let is_quiet = self.desk.links.was_quiet(file);
                    let ghost = self.push_ghost(held);
                    if !is_quiet {
                        self.tell_of_open_ghost(ghost, true);
                    }
                }
                Some(Leaving::Undone(number)) => {
                    self.desk.links.binned.insert(number, file.clone());
                    say("a drive that was undone is in the recycle bin");
                }
                Some(Leaving::Quiet) => say("a ghost that was replaced is in the recycle bin"),
                Some(Leaving::Close) | None => {
                    self.close_thing(file);
                    moved.push((id.clone(), bin_name(file)));
                }
            }
        }
        self.tell_of_moved(moved);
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
    }

    pub(super) fn has_not_moved(&mut self, items: Vec<Meant>, why: Trouble) {
        for (id, file) in &items {
            self.take_leaving(id);
            self.desk.links.was_quiet(file);
        }
        let text = HERE.not_done(why, "moved to the recycle bin");
        let text = format!("{text} It is still in your library.");
        // Deleting makes room where there is none at all.
        let what = match why {
            Trouble::Full | Trouble::TooMany | Trouble::Damaged => Do::AskDelete(items),
            _ => Do::OpenLibrary,
        };
        self.warn(text, Some(what));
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

    pub(super) fn has_put_back(&mut self, items: &[Meant]) {
        let (mut back, mut there, mut missing) = (Vec::new(), 0, 0);
        for (id, _) in items {
            let is_quiet = self.desk.bin.coming_back.remove(id) == Some(true);
            let index = self.desk.library.index();
            let Some(item) = index.and_then(|i| i.entry(id)).cloned() else {
                missing += 1;
                continue;
            };
            if item.is_in_bin() {
                there += 1;
                continue;
            }
            self.desk.unread.remove(id);
            self.desk.refused.remove(&item.file);
            if item.kind == GHOST {
                // It need not be in memory as well.
                self.desk.ghosts.retain(|g| g.held.file.sha1 != item.file);
                self.back_on_track(&item.file);
            }
            if !is_quiet {
                back.push(item);
            }
        }
        let mut text = match &back[..] {
            [] => String::new(),
            [one] => format!("\"{}\" is back.", one.name),
            all => format!("{} are back.", rules::list_of(&kinds(all))),
        };
        if there > 0 {
            text.push_str(match there {
                1 => " It is in your library already, so the one in the recycle bin stays there.",
                _ => " Some are in your library already, so those in the recycle bin stay there.",
            });
        }
        if missing > 0 {
            text.push_str(&format!(
                " {missing} {} not in the recycle bin any more.",
                if missing == 1 { "is" } else { "are" }
            ));
        }
        if text.is_empty() {
            return say("something came back out of the recycle bin");
        }
        let places = |i: &Item| self.places(&i.file, i.on.as_deref());
        let watch = match &back[..] {
            [one] if one.kind == GHOST && !places(one).is_empty() => {
                Some(Do::Watch(one.file.clone()))
            }
            _ => None,
        };
        say("things came back out of the recycle bin");
        self.name_it(
            text.trim_start().to_owned(),
            false,
            watch.into_iter().collect(),
        );
    }

    pub(super) fn has_not_put_back(&mut self, items: &[Meant], why: Trouble) {
        for (id, _) in items {
            self.desk.bin.coming_back.remove(id);
        }
        if why == Trouble::Changed {
            let text = "Another window has changed the recycle bin. Look at it again.";
            return self.warn(text.into(), Some(Do::OpenBin));
        }
        let text = HERE.not_done(why, "put back");
        let text = format!("{text} It is still in the recycle bin.");
        self.warn(text, Some(Do::OpenBin));
    }

    // --- for good -------------------------------------------------------------------------------------------

    /// First the question, whatever button it was.
    pub(super) fn ask_delete(&mut self, items: &[Meant]) {
        // One question at a time.
        let asks = |n: &Notice| matches!(n.what.first(), Some(Do::Delete(_)));
        self.desk.notices.retain(|n| !asks(n));
        let index = self.desk.library.index();
        let find = |(id, file): &Meant| index?.entry(id).filter(|i| i.file == *file);
        let items: Vec<Item> = items.iter().filter_map(find).cloned().collect();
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

    fn delete_question(&self, items: &[Item]) -> String {
        let on = |i: &Item| match self.places(i.own_file(), i.on.as_deref())[..] {
            [t] if i.own_kind() == GHOST => Some(t),
            _ => None,
        };
        let fastest = self.fastest_of(items, false);
        if let [one] = items {
            let time = one.ghost.map(|g| g.time_text());
            let about = match (time, on(one)) {
                (Some(time), Some(t)) => format!(" {time} on {}.", race_name(&t)),
                (Some(time), None) => format!(" {time}."),
                _ => String::new(),
            };
            let fastest = match fastest[..] {
                [] => "",
                _ => " None of your other ghosts there is faster.",
            };
            return format!(
                "Delete \"{}\" for good?{about}{fastest} Nobody can bring it back after that.",
                one.name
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
            [(t, time)] => format!(" Your fastest on {}, {time}, is one of them.", race_name(t)),
            all => {
                let all: Vec<TrackSource> = all.iter().map(|f| f.0).collect();
                format!(" Your fastest on {} are among them.", tracks_of(&all))
            }
        };
        format!(
            "Delete {} for good?{from}{fastest} Nobody can bring them back after that.",
            rules::list_of(&kinds(items))
        )
    }

    /// Those of these ghosts that are faster than every other one that is kept on their track, one for each track. `beside`: only where there are others.
    fn fastest_of(&self, items: &[Item], beside: bool) -> Vec<(TrackSource, String)> {
        let index = self.desk.library.index();
        let finish = |i: &Item| {
            let facts = i.ghost.filter(|g| g.time >= TICK.unsigned_abs())?;
            match self.places(i.own_file(), i.on.as_deref())[..] {
                [t] => Some((t, facts)),
                _ => None,
            }
        };
        let mut best: Vec<(TrackSource, Facts)> = Vec::new();
        for (t, facts) in items.iter().filter_map(finish) {
            match best.iter_mut().find(|b| b.0 == t) {
                Some(b) if b.1.time <= facts.time => {}
                Some(b) => b.1 = facts,
                None => best.push((t, facts)),
            }
        }
        let is_another = |i: &&Item| !items.iter().any(|g| g.id == i.id);
        let others = index.into_iter().flat_map(Index::kept).filter(is_another);
        let others: Vec<(TrackSource, Facts)> = others.filter_map(finish).collect();
        best.retain(|(t, facts)| {
            let mut there = others.iter().filter(|o| o.0 == *t).peekable();
            (!beside || there.peek().is_some()) && there.all(|o| facts.time < o.1.time)
        });
        let said = best.into_iter().map(|(t, facts)| (t, facts.time_text()));
        said.collect()
    }

    /// The person has said yes.
    pub(super) fn delete(&mut self, items: Vec<Meant>) {
        let index = self.desk.library.index();
        for (id, file) in &items {
            let item = index.and_then(|i| i.entry(id));
            if let Some(i) = item.filter(|i| i.file == *file) {
                self.desk.bin.deleting.push(Deleting {
                    id: id.clone(),
                    name: i.name.clone(),
                    kind: i.own_kind().to_owned(),
                    file: i.own_file().to_owned(),
                    was_in_bin: i.is_in_bin(),
                });
            }
        }
        self.desk.library.change(Edit::Delete(items), None);
    }

    pub(super) fn has_deleted(&mut self, items: &[Meant], answer: Answer<()>) {
        let is_it = |d: &Deleting| items.iter().any(|(id, _)| *id == d.id);
        let all = std::mem::take(&mut self.desk.bin.deleting);
        let (mine, others) = all.into_iter().partition(is_it);
        self.desk.bin.deleting = others;
        // `Left`: they are off the list, and the rest is tried again.
        if let Err(why) = answer
            && why != Trouble::Left
        {
            return self.warn(
                HERE.not_done(why, "deleted").into_owned(),
                Some(Do::OpenLibrary),
            );
        }
        let is_there = |d: &Deleting| {
            let index = self.desk.library.index();
            answer.is_ok() && index.is_some_and(|i| i.entry(&d.id).is_some())
        };
        let (still, gone): (Vec<Deleting>, Vec<Deleting>) = mine.into_iter().partition(is_there);
        for d in &gone {
            self.is_deleted(d);
        }
        say("deleted things for good");
        if answer.is_err() {
            return self.warn(
                HERE.not_done(Trouble::Left, "deleted").into_owned(),
                Some(Do::OpenLibrary),
            );
        }
        let left = self.desk.library.index();
        let left = left.map_or(0, |i| i.binned().count());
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
        if !still.is_empty() {
            text.push_str(&format!(
                " {} had been put back by another window, and {} still there.",
                still.len(),
                if still.len() == 1 { "is" } else { "are" }
            ));
        }
        if left > 0 && gone.len() > 1 {
            let is = if left == 1 { "is" } else { "are" };
            text.push_str(&format!(" {left} {is} still in the recycle bin."));
        }
        self.name_it(text, false, Vec::new());
    }

    /// Nothing in the window brings it back. A ghost that is on its track without being kept stays there: the line about it says so from now on.
    fn is_deleted(&mut self, d: &Deleting) {
        self.desk.unread.remove(&d.id);
        if !d.was_in_bin {
            self.close_thing(&d.file);
        }
        let index = self.desk.library.index();
        let has_it = |i: &Item| i.own_file() == d.file;
        // The same bytes can be there as another thing.
        if index.is_some_and(|i| i.items.iter().any(has_it)) {
            return;
        }
        for number in self.desk.links.let_go_of(&d.file) {
            self.host.shell().session().is_gone_for_good(number);
        }
    }

    // --- messages -------------------------------------------------------------------------------------------

    /// A message with the name of a thing in it. What is logged says nothing of that.
    fn name_it(&mut self, text: String, warn: bool, what: Vec<Do>) {
        self.desk.notices.retain(|n| n.text != text);
        self.desk.notices.push(Notice {
            text,
            warn,
            what,
            saves: None,
            ghosts: None,
        });
    }

    /// Several that go one after the other have one message together, and one Undo.
    pub(super) fn tell_of_moved(&mut self, new: Vec<Meant>) {
        if new.is_empty() {
            return;
        }
        say(&format!("moved {} into the recycle bin", new.len()));
        let mut all = Vec::new();
        self.desk.notices.retain_mut(|n| {
            let Some(Do::PutBack(before)) = n.what.first_mut() else {
                return true;
            };
            all.append(before);
            false
        });
        all.retain(|m| !new.contains(m));
        all.extend(new);
        self.say_moved(&all);
    }

    fn say_moved(&mut self, all: &[Meant]) {
        let index = self.desk.library.index();
        let find = |(id, file): &Meant| index?.entry(id).filter(|i| i.file == *file);
        let items: Vec<Item> = all.iter().filter_map(find).cloned().collect();
        let saves: Vec<Meant> = items
            .iter()
            .filter(|i| i.own_kind() == SAVE)
            .map(Item::meant)
            .collect();
        let mut text = match &items[..] {
            [] => return,
            [one] => format!("\"{}\" is in the recycle bin.", one.name),
            all => format!("{} are in the recycle bin.", rules::list_of(&kinds(all))),
        };
        match (saves.len(), items.len()) {
            (0, _) => {}
            (1, 1) => text.push_str(" It still holds player names there."),
            _ => text.push_str(" Saves still hold player names there."),
        }
        let fastest = self.fastest_of(&items, true);
        let tracks: Vec<TrackSource> = fastest.iter().map(|f| f.0).collect();
        match (&tracks[..], items.len()) {
            ([], _) => {}
            (t, 1) => text.push_str(&format!(" It was your fastest on {}.", tracks_of(t))),
            (t, _) => text.push_str(&format!(" Your fastest on {} went, too.", tracks_of(t))),
        }
        let mut what = vec![Do::PutBack(items.iter().map(Item::meant).collect())];
        if !saves.is_empty() {
            what.push(Do::AskDelete(saves));
        }
        self.name_it(text, false, what);
    }

    /// What messages offer may not be there any more: another window, or Ctrl+Z, has been faster.
    pub(super) fn review_bin(&mut self) {
        let index = self.desk.library.index();
        let is_there = |(id, file): &Meant, in_bin: bool| {
            let item = index.and_then(|i| i.entry(id));
            item.is_some_and(|i| i.file == *file && (!in_bin || i.is_in_bin()))
        };
        let (mut moved, mut asked) = (None, None);
        self.desk.notices.retain_mut(|n| {
            let (all, in_bin) = match n.what.first_mut() {
                Some(Do::PutBack(all)) => (all, true),
                Some(Do::Delete(all)) => (all, false),
                _ => return true,
            };
            let before = all.len();
            all.retain(|m| is_there(m, in_bin));
            if all.len() == before {
                return true;
            }
            let left = if in_bin { &mut moved } else { &mut asked };
            *left = Some(std::mem::take(all));
            false
        });
        if let Some(all) = moved {
            self.say_moved(&all);
        }
        if let Some(all) = asked {
            self.ask_delete(&all);
        }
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
        let index = self.desk.library.index();
        let binned = index.map_or(0, |i| Index::len_of(i.binned()));
        let mut what = Do::OpenLibrary;
        if binned > 0 {
            text.push_str(&format!(" The recycle bin holds {}.", rules::size(binned)));
            what = Do::OpenBin;
        }
        self.warn(text, Some(what));
    }

    // --- the page -------------------------------------------------------------------------------------------

    pub(super) fn bin_page(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        let index = self.desk.library.index();
        let mut items: Vec<&Item> = index.into_iter().flat_map(Index::binned).collect();
        items.sort_by_key(|i| std::cmp::Reverse(i.binned_at()));
        let now = now();
        let most = ROWS + self.desk.bin.more;
        let rows = items.iter().take(most).map(|i| {
            let on = i.on.as_deref();
            let what = match i.own_kind() {
                GHOST => self.ghost_text(i.own_file(), i.ghost, on, i.len),
                SAVE => format!("Save · {} · holds player names", rules::size(i.len)),
                MODEL => format!("Model · {}", rules::size(i.len)),
                SCRIPT => format!("Script · {}", rules::size(i.len)),
                _ => format!("File · {}", rules::size(i.len)),
            };
            let since = ago(i.binned_at(), now);
            let since = match by(i) {
                "" => since,
                by => format!("{by} {since}"),
            };
            pages::BinRow {
                meant: i.meant(),
                name: &i.name,
                what: format!("{what} · {since}"),
            }
        });
        let shown = pages::BinShown {
            what: rules::list_of(&items.iter().map(|i| i.own_kind()).collect::<Vec<_>>()),
            len: Index::len_of(items.iter().copied()),
            left_out: items.len().saturating_sub(most),
            rows: rows.collect(),
            all: items.iter().map(|i| i.meant()).collect(),
            changing: self.desk.library.is_changing(),
            trouble: self.desk.library.trouble(),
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
