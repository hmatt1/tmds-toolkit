//! The person's best drive on the open track, whose the ghosts there are, which of them are switched on, and which drives can go when the library is full
//! (`docs/studio/hunting.md` 6 and 7). A part of `flow.rs`.
//!
//! **A best is never guessed.** It is one that the list says the person has driven, and that its own file says was driven in one go. What is in a file is
//! looked up when a drive would be the best, and until that is known nobody is told of a best. A file that cannot be read just now is no reason to forget its
//! time: that is on the list. Without the list itself nobody says that there is no best.
//!
//! **Before the version of the physics is ever raised (`tmds_sim::SIM_VERSION`) this needs a rule:** a best that was driven with the older one may be one that
//! nobody can drive any more, and its buttons give another drive. Now all of them are compared, whatever version is in their files.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use tmds_core::ghosts::Ghost;
use tmds_core::tracks::TrackSource;
use tmds_session::{Best, GhostKey, Retries, Score, Whence, drive_number};
use tmds_sim::ghost::{Extra, is_one_go, read_extra};

use super::*;
use crate::library::ghost::Facts;
use crate::library::index::{ASKED, DRIVE, FILE, PROGRAM};

/// What counts as one track when drives go.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Judged {
    On(TrackSource),
    /// All solutions of this puzzle together, those that have been changed since as well: with every block that somebody moves, a solution is another track. The
    /// puzzle as it is given is a track of its own.
    Solving(TrackSource),
}

impl Judged {
    /// By whose rules a drive there is rated.
    fn track(&self) -> &TrackSource {
        match self {
            Self::On(t) | Self::Solving(t) => t,
        }
    }
}

/// As many of the best drives of each track stay when drives go.
const BEST_ONES_STAY: usize = 10;
/// So many go at once.
pub const AT_ONCE: usize = 100;

/// Whether a ghost's file says that it was driven in one go. Without a word about it, as in all from before there was one, it counts: whoever says that such
/// a drive is theirs knows.
pub fn is_in_one_go(file: &[u8]) -> bool {
    let Ok(ghost) = Ghost::decode(file) else {
        return false;
    };
    match read_extra(file, &ghost) {
        Extra::Good(b) => b.not_in_one_go().is_none_or(is_one_go),
        _ => true,
    }
}

/// What there is to know of the open track. It hangs on the lists alone, which are long, so it is worked out once for each.
#[derive(Clone, Default)]
pub struct Here {
    of: Option<Looked>,
    /// The best one's file, and its finish.
    pub best: Option<(String, Score)>,
    /// A file has to be read first.
    pub waits_for: Option<String>,
    /// The retries of one are not known yet, or how it was driven, and its file cannot be read just now: nobody can say which is the best.
    is_unclear: bool,
    /// Finished ghosts that are stored, and of which nobody has said whose they are.
    unknown: Vec<Meant>,
}

/// The track, and what was known.
type Looked = (TrackSource, Known);

/// Lists, what is only open, what is known of files, and of places.
pub type Known = (u64, usize, u32, [usize; 5]);

/// One that can be a best, if its file agrees.
struct Runner {
    file: String,
    score: Score,
    id: Option<String>,
}

impl TmdsApp {
    /// Whether a ghost was driven in one go. `None`: nobody has looked into its file yet.
    pub(super) fn is_one_go(&self, file: &str, facts: &Facts) -> Option<bool> {
        let told = facts.going.map(is_one_go);
        told.or_else(|| self.desk.links.going.get(file).copied())
    }

    /// Where this one is from, as far as anybody has said.
    pub(in crate::app) fn whence(&self, file: &str) -> Option<&str> {
        let item = self.desk.library.with_file(file);
        let item = item.and_then(|i| i.from.as_deref());
        item.or_else(|| self.desk.links.whence(file))
    }

    /// In every frame, before ghosts are brought onto their track, also while somebody drives.
    pub(super) fn follow_best(&mut self) {
        let Some(track) = self.open_race() else {
            return;
        };
        self.look_who_is_here(track);
        let has_list = self.desk.library.index().is_some();
        let here = &self.desk.links.here;
        if let Some(file) = here.waits_for.clone() {
            self.look_into(&file);
        } else if !here.is_unclear {
            let best = here.best.as_ref().map(|(file, score)| Best {
                score: *score,
                ghost: self.desk.links.number_of(file),
            });
            // Without the list there may be a better one: it is raced, but nobody is told that there is none.
            if has_list || best.is_some() && self.desk.library.has_no_place() {
                self.host.shell().session().set_best(track, best);
            }
        } else {
            self.host.shell().session().best_is_unclear(track);
        }
        let mut all = BTreeMap::new();
        for (number, file) in self.desk.links.there() {
            let whence = match self.whence(file) {
                Some(DRIVE) => Whence::Mine,
                Some(FILE) => Whence::File,
                Some(PROGRAM) => Whence::Program,
                _ => Whence::Unknown,
            };
            all.insert(number, whence);
        }
        let unknown = self.desk.links.here.unknown.len();
        self.host.shell().session().tell_whence(all, unknown);
        self.tick_drives();
    }

    /// What has to change before another drive can be the best.
    fn known_now(&self) -> Known {
        let desk = &self.desk;
        let damaged = desk.unread.values().filter(|w| **w == Trouble::Damaged);
        let files = [
            desk.links.going.len(),
            desk.links.known.len(),
            desk.links.places.len(),
            desk.unread.len(),
            damaged.count(),
        ];
        (
            desk.library.lists,
            desk.ghosts.len(),
            desk.last_ghost,
            files,
        )
    }

    /// The person's best on every track, for the page *Tracks*. Nothing is read for it, so one of which nobody has found out yet whether it was driven in one go
    /// is not among them: that is looked up as soon as its track is open.
    pub(super) fn tell_best_ones(&mut self) {
        let known = self.known_now();
        if self.desk.game.is_none() || self.desk.links.told_best.replace(known) == Some(known) {
            return;
        }
        let mut best: HashMap<TrackSource, Score> = HashMap::new();
        let items = self.desk.library.index().into_iter();
        for i in items.flat_map(|i| &i.items).filter(|i| i.kind == GHOST) {
            let is_damaged = self.desk.unread.get(&i.id) == Some(&Trouble::Damaged);
            let Some(facts) = i.ghost.as_ref().filter(|_| !is_damaged) else {
                continue;
            };
            let is_mine = self.whence(&i.file) == Some(DRIVE);
            if !is_mine || self.is_one_go(&i.file, facts) != Some(true) {
                continue;
            }
            let places = self.places(&i.file, i.on.as_deref());
            let [track] = places[..] else { continue };
            let Some(score) = facts.score_on(&track) else {
                continue;
            };
            if score.retries == Retries::Unknown {
                continue;
            }
            let there = best.entry(track).or_insert(score);
            if score.rank() < there.rank() {
                *there = score;
            }
        }
        let best = Rc::new(best);
        for v in &mut self.source_views {
            v.best_ones(&best);
        }
    }

    fn look_who_is_here(&mut self, track: TrackSource) {
        let desk = &self.desk;
        let is_damaged = |why: &Trouble| *why == Trouble::Damaged;
        let looked: Looked = (track, self.known_now());
        if desk.links.here.of == Some(looked) {
            return;
        }
        let is_here = |file: &str, on: Option<&str>| self.places(file, on)[..] == [track];
        let mut runners = Vec::new();
        let mut unknown = Vec::new();
        let mut is_unclear = false;
        let items = desk.library.index().into_iter().flat_map(|i| &i.items);
        // What is damaged is no drive any more. All others are, whether their files can be read just now or not.
        let is_whole = |i: &&Item| !desk.unread.get(&i.id).is_some_and(is_damaged);
        for i in items.filter(|i| i.kind == GHOST).filter(is_whole) {
            let score = i.ghost.as_ref().and_then(|g| g.score_on(&track));
            let Some(mut score) = score else {
                continue;
            };
            let known = desk.links.known.get(&i.file);
            if let (Retries::Unknown, Some(known)) = (score.retries, known) {
                // It has just been read, and the list does not have it yet.
                score.retries = Retries::on(&track, known.retries);
            }
            if !is_here(&i.file, i.on.as_deref()) {
                continue;
            }
            match self.whence(&i.file) {
                // Nobody knows its retries: as long as its file has not been read, it could be the best.
                Some(DRIVE) if score.retries == Retries::Unknown => {
                    is_unclear |= known.is_none();
                }
                Some(DRIVE) => runners.push(Runner {
                    file: i.file.clone(),
                    score,
                    id: Some(i.id.clone()),
                }),
                None => unknown.push(i.meant()),
                Some(_) => {}
            }
        }
        for g in &desk.ghosts {
            let file = &g.held.file.sha1;
            let Some(score) = g.held.file.facts.score_on(&track) else {
                continue;
            };
            let is_mine = self.whence(file) == Some(DRIVE);
            let is_stored = desk.library.with_file(file).is_some();
            if is_mine && !is_stored && is_here(file, g.held.on.as_deref()) {
                runners.push(Runner {
                    file: file.clone(),
                    score,
                    id: None,
                });
            }
        }
        // Of two that are alike the earlier one, which is the first on the list.
        runners.sort_by_key(|r| r.score.rank());
        let mut here = Here {
            of: Some(looked),
            unknown,
            is_unclear,
            ..Here::default()
        };
        for r in runners {
            match self.is_known_to_be_one_go(&r) {
                Some(true) => {
                    here.best = Some((r.file, r.score));
                    break;
                }
                Some(false) => {}
                None => {
                    // It is asked for once, and not in every frame.
                    let is_lost = |id: &String| self.desk.unread.contains_key(id);
                    here.is_unclear |= r.id.as_ref().is_some_and(is_lost);
                    here.waits_for = r.id.filter(|_| !here.is_unclear);
                    break;
                }
            }
        }
        self.desk.links.here = here;
    }

    fn is_known_to_be_one_go(&self, r: &Runner) -> Option<bool> {
        let item = self.desk.library.with_file(&r.file);
        let item = item.and_then(|i| i.ghost.as_ref());
        let known = item.and_then(|facts| self.is_one_go(&r.file, facts));
        let known = known.or_else(|| self.desk.links.going.get(&r.file).copied());
        known.or_else(|| {
            let mut open = self.desk.ghosts.iter();
            let open = open.find(|g| g.held.file.sha1 == r.file)?;
            Some(is_in_one_go(&open.held.file.bytes))
        })
    }

    /// Has a file read that nobody has looked into: `ghost_out_of_library` notes what it says.
    fn look_into(&mut self, id: &str) {
        if !self.desk.wanted.iter().any(|(w, _)| w == id) {
            self.want(id.to_owned(), Want::Show);
        }
    }

    /// Drives that were stored by themselves are there without a tick, but for the best: only whom one races drives along. What the person has ticked
    /// stays so, also if the ghost has been away from its track in between.
    fn tick_drives(&mut self) {
        let best = self.desk.links.here.best.as_ref().map(|b| b.0.clone());
        let there: Vec<(u32, String)> = {
            let there = self.desk.links.there();
            let there = there.filter(|(_, f)| self.is_finished_drive(f));
            there.map(|(n, f)| (n, f.to_owned())).collect()
        };
        for (number, file) in there {
            let mut session = self.host.shell().session();
            if let Some(ticked) = session.ticked(number) {
                self.desk.links.ticked.insert(file, ticked);
                continue;
            }
            let known = self.desk.links.ticked.get(&file).copied();
            let is_watched = session.state().stage.followed == GhostKey::Number(number)
                || self.desk.links.is_watched(&file);
            let on = known.unwrap_or(is_watched || best.as_deref() == Some(&file));
            session.tick_brought(number, on);
        }
    }

    /// One of the person's that has finished.
    fn is_finished_drive(&self, file: &str) -> bool {
        let item = self.desk.library.with_file(file);
        let item = item.and_then(|i| i.ghost.as_ref());
        let mut open = self.desk.ghosts.iter();
        let open = open.find(|g| g.held.file.sha1 == file);
        let facts = item.or(open.map(|g| &g.held.file.facts));
        facts.is_some_and(Facts::has_finished) && self.whence(file) == Some(DRIVE)
    }

    // --- whose they are -------------------------------------------------------------------------------------

    /// The person says whether they have driven this one.
    pub(super) fn is_mine(&mut self, number: u32, yes: bool) {
        let from = Some(if yes { DRIVE } else { FILE });
        let file = self.desk.links.there().find(|(n, _)| *n == number);
        let Some(file) = file.map(|(_, f)| f.to_owned()) else {
            return;
        };
        self.desk.links.is_really_from(&file, from);
        if let Some(item) = self.desk.library.with_file(&file) {
            let items = vec![item.meant()];
            self.desk.library.change(Edit::From { items, from }, None);
        }
    }

    /// All of the open track that nobody has said anything of are theirs; or they say it one by one, and are not asked again.
    pub(super) fn are_mine(&mut self, yes: bool) {
        let items = self.desk.links.here.unknown.clone();
        let from = Some(if yes { DRIVE } else { ASKED });
        if items.is_empty() {
            return;
        }
        let all = items.clone();
        self.desk.library.change(Edit::From { items, from }, None);
        if yes {
            self.are_yours_now(all.len(), all, None);
        }
    }

    // --- when the library is full ---------------------------------------------------------------------------

    /// The oldest drives that were stored by themselves and that nobody has touched since, of all tracks. What stays: a name of its own, looks, tags, a lock;
    /// what was put back out of the bin, kept by a click, or is a file; what is on its track now, or on its way there; the best ones of each track; and every drive that was the best when it was
    /// driven, and so the first of each medal; and the very first finish. **Only what is known to be driven in one go takes one of these places,** and nothing goes
    /// of which nobody knows how it was driven. All solutions of a puzzle are one track here ([`Judged`]).
    pub(in crate::app) fn untouched_drives(&self) -> Vec<Item> {
        let items = self.desk.library.index().into_iter().flat_map(|i| &i.items);
        let mine = items.filter(|i| i.kind == GHOST && i.from.as_deref() == Some(DRIVE));
        let mut tracks: BTreeMap<Judged, Vec<&Item>> = BTreeMap::new();
        for i in mine {
            if let Some(on) = self.judged_on(i) {
                tracks.entry(on).or_default().push(i);
            }
        }
        let mut stay: HashSet<&str> = HashSet::new();
        for (on, all) in &tracks {
            let track = on.track();
            let finished = || {
                let all = all.iter().copied();
                all.filter_map(|i| Some((i.ghost.as_ref()?.score_on(track)?, i)))
            };
            stay.extend(finished().next().map(|f| f.1.id.as_str()));
            let finished = || {
                let is_one_go = |i: &Item| self.is_one_go(&i.file, i.ghost.as_ref()?);
                let known = finished().filter(|f| f.0.retries != Retries::Unknown);
                let known = known.filter(move |f| is_one_go(f.1) == Some(true));
                known.map(|(score, i)| (score.rank(), i))
            };
            let mut ranks: Vec<_> = finished().map(|(rank, _)| rank).collect();
            ranks.sort_unstable();
            // And whatever is as good as the last of them.
            let last = ranks.get(BEST_ONES_STAY - 1);
            let stays = finished().filter(|f| last.is_none_or(|last| f.0 <= *last));
            stay.extend(stays.map(|f| f.1.id.as_str()));
            let mut best = None;
            for (rank, i) in finished() {
                if best.is_none_or(|b| rank < b) {
                    best = Some(rank);
                    stay.insert(&i.id);
                }
            }
            // And of each solution as it is laid out now the best one there: that is the one to race.
            if let Judged::Solving(puzzle) = on {
                for is in self.solutions_now().filter(|t| t.puzzle() == Some(*puzzle)) {
                    let is_there = |i: &Item| {
                        let print = i.ghost.as_ref().and_then(|g| g.track);
                        print.map(|p| p.0) == is.layout
                    };
                    let there = finished().filter(|f| is_there(f.1));
                    stay.extend(there.min_by_key(|f| f.0).map(|f| f.1.id.as_str()));
                }
            }
        }
        let links = &self.desk.links;
        let is_rated = |i: &Item| {
            let on = self.judged_on(i);
            let score = i.ghost.as_ref().and_then(|g| g.score_on(on?.track()));
            score.is_some_and(|s| s.retries != Retries::Unknown)
        };
        let can_go = |i: &&&Item| {
            i.is_untouched_drive()
                && is_rated(i)
                && !stay.contains(i.id.as_str())
                && !links.have_files.contains(&i.file)
                && links.number_of(&i.file).is_none()
                && !links.is_watched(&i.file)
                && !self.desk.wanted.iter().any(|(id, _)| *id == i.id)
        };
        let mut all: Vec<Item> = tracks
            .values()
            .flatten()
            .filter(can_go)
            .map(|i| (**i).clone())
            .collect();
        all.sort_by_key(|i| i.added);
        all
    }

    /// Beside which drives this one is judged. `None`: nobody can say now where it was driven.
    fn judged_on(&self, i: &Item) -> Option<Judged> {
        let (facts, on) = (i.ghost.as_ref()?, i.on.as_deref());
        match self.places(&i.file, on)[..] {
            [track] => {
                let puzzle = track.puzzle().filter(|_| track.layout.is_some());
                Some(puzzle.map_or(Judged::On(track), Judged::Solving))
            }
            // The solution is another one by now, or is gone. Before it is known where a drive belongs, nothing is said of it.
            [] => {
                let is_known =
                    self.desk.races.is_some() && self.desk.links.places.contains_key(&i.file);
                let puzzle = is_known.then(|| self.puzzle_solved(facts, on))?;
                puzzle.map(Judged::Solving)
            }
            _ => None,
        }
    }

    /// How many drives that nobody has touched can't be judged: the track they were made on is in no open save, in the recycle bin, or was changed since.
    fn not_judged(&self) -> usize {
        let items = self.desk.library.index().into_iter().flat_map(|i| &i.items);
        let mine = items.filter(|i| i.is_untouched_drive());
        mine.filter(|i| self.judged_on(i).is_none()).count()
    }

    /// Shows which would go. Nothing has gone yet.
    pub(in crate::app) fn offer_room(&mut self) {
        let mut all = self.untouched_drives();
        all.truncate(AT_ONCE);
        self.desk.room = Some(all.iter().map(Item::meant).collect());
        self.desk.page = Page::Library;
    }

    /// The card at the top of the Library page: what goes, and the button that does it. One change, with one Undo.
    pub(super) fn room_card(&mut self, ui: &mut egui::Ui) {
        let Some(wanted) = &self.desk.room else {
            return;
        };
        // Whatever has happened to one since, it stays: opened, watched, raced, or the best by now.
        let there = self.untouched_drives().into_iter();
        let there: Vec<Item> = there.filter(|i| wanted.contains(&i.meant())).collect();
        let is_a_solutions = |i: &Item| matches!(self.judged_on(i), Some(Judged::Solving(_)));
        let with_solutions = there.iter().any(is_a_solutions);
        let has_game = self.desk.game.is_some();
        let not_judged = match self.not_judged() {
            0 => None,
            1 => Some("1 more stays: the track it was driven on is not open now, so nobody can say how good it is there.".to_owned()),
            n => Some(format!("{n} more stay: the tracks they were driven on are not open now, so nobody can say which are the best there.")),
        };
        let mut done = false;
        let mut goes = false;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !has_game {
                ui.strong("Add your game first.");
                ui.label("Without it nobody can tell on which track a drive was driven, and which are your best there.");
                done = ui.button("OK").clicked();
                return;
            }
            if there.is_empty() {
                ui.strong("There are no drives here that nobody would miss.");
                ui.label("Every one has a name, looks or a tag of its own, was your best once, or is one of the ten best on its track. Move to the bin what you don't need.");
                if let Some(text) = &not_judged {
                    ui.label(text);
                }
                done = ui.button("OK").clicked();
                return;
            }
            ui.strong(match there.len() {
                1 => "Move this drive to the recycle bin?".to_owned(),
                n => format!("Move your {n} oldest untouched drives to the recycle bin?"),
            });
            ui.label("They were stored by themselves, and you have not named, painted or tagged them. On each track your ten best stay, and every drive that was your best when you drove it.");
            if with_solutions {
                ui.label("All your solutions of one puzzle count as one track.");
            }
            if let Some(text) = &not_judged {
                ui.label(text);
            }
            egui::ScrollArea::vertical()
                .id_salt("library_room")
                .max_height(180.0)
                .auto_shrink([false, true])
                .show_rows(ui, 18.0, there.len(), |ui, rows| {
                    for i in &there[rows] {
                        let time = i.ghost.as_ref().map(Facts::time_text);
                        let time = time.unwrap_or_default();
                        let on = i.on.as_deref();
                        let solution = i.ghost.as_ref().filter(|_| is_a_solutions(i));
                        let place = solution.and_then(|facts| self.solution_of(facts, on));
                        let place = place.unwrap_or_else(|| names(&self.places(&i.file, on)));
                        ui.weak(format!("{} \u{b7} {time} \u{b7} {place}", i.name));
                    }
                });
            ui.horizontal_wrapped(|ui| {
                let can = !self.desk.library.is_changing();
                let text = egui::Button::new("Move them to the bin");
                goes = ui.add_enabled(can, text).clicked();
                done = ui.button("Not now").clicked();
            });
        });
        if goes {
            let all = there.into_iter().map(|i| (i, Leaving::Close)).collect();
            self.move_to_bin(all, how::MOVED);
        }
        if goes || done {
            self.desk.room = None;
        }
    }
}

impl Item {
    /// It was stored by itself after its finish, and nobody has done anything with it since. A version that does not know the mark may have given it a name.
    pub fn is_untouched_drive(&self) -> bool {
        self.kind == GHOST
            && self.from.as_deref() == Some(DRIVE)
            && self.by_itself
            && self
                .ghost
                .as_ref()
                .is_some_and(|g| g.has_finished() && g.going.is_some())
            && drive_number(&self.name).is_some()
            && self.look.is_none()
            && self.put_back.is_none()
    }
}
