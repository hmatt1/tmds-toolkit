//! A puzzle in the builder (`docs/studio/more-tracks.md` 3.5): its blocks with how many of each are left, what is said of it, the card at the finish, and what
//! stands beside the puzzle itself. The rules are the session's (`tmds_session::build`, `solve.rs`), and so is what counts as solved.

#![forbid(clippy::disallowed_methods)]

use std::sync::Arc;

use eframe::egui;
use tmds_core::build::{Block, End, Puzzle};
use tmds_core::pieces::Role;
use tmds_core::tracks::{HudTime, Stock, Track, TrackKind, TrackLibrary, TrackSource};
use tmds_session::build::{BestTime, BlockKit, BuiltTrack, Record, medal_of};
use tmds_session::{BuildClear, BuildSolve, Caller, Does, DriveStop, Fate, TrackName, track_title};

use super::super::drive::{card, result, small};
use super::super::finish_line::become_of;
use super::super::ghost_ui::raw_time;
use super::super::own::medal_grid;
use super::super::{Opened, TracksView, scene};
use super::hand::next_end;
use super::list::two_lines;
use super::{Act, BACK, Work, open, words};
use crate::rom_source::RomSource;
use crate::touch::SMALL;
use crate::widgets::Widgets;

/// The puzzle that the track in the builder is to solve.
pub struct Solves {
    pub puzzle: Arc<Puzzle>,
    /// What is left of its blocks, in the order of the game's bar.
    left: Vec<Stock>,
}

impl Solves {
    pub fn new(puzzle: Arc<Puzzle>) -> Self {
        Self {
            puzzle,
            left: Vec::new(),
        }
    }

    pub fn count(&mut self, kit: &BlockKit, t: &BuiltTrack) {
        let left = self.puzzle.left(&kit.rules(), &t.layout);
        self.left = left.unwrap_or_default();
    }

    pub fn left_of(&self, id: u8) -> usize {
        let mut all = self.left.iter();
        all.find(|s| s.id == id).map_or(0, |s| s.count.into())
    }

    /// How many blocks are left, and how many the puzzle gives.
    fn left_of_all(&self) -> (usize, usize) {
        let sum = |all: &[Stock]| all.iter().map(|s| usize::from(s.count)).sum();
        (sum(&self.left), sum(&self.puzzle.stock))
    }
}

impl Work {
    pub(super) fn puzzle(&self) -> Option<&Puzzle> {
        self.solves.as_ref().map(|s| &*s.puzzle)
    }

    /// Whether this block belongs to the puzzle: nobody can move it or take it away.
    pub(super) fn is_given(&self, b: Block) -> bool {
        self.puzzle().is_some_and(|p| p.given.contains(&b))
    }

    /// Whether there is another one of these. In a track of one's own there always is.
    pub(super) fn has_more_of(&self, id: u8) -> bool {
        self.solves.as_ref().is_none_or(|s| s.left_of(id) > 0)
    }

    /// Where a puzzle begins: at its start, as long as nothing is placed.
    pub(super) fn first_end(&self, ends: &[End]) -> Option<End> {
        let l = &self.track.layout;
        let puzzle = self.puzzle().filter(|p| p.given.len() == l.len())?;
        let cat = self.catalog();
        let is_start = |b: &&Block| cat.roles_of(b.id).contains(&Role::Start);
        let start = puzzle.given.iter().find(is_start)?;
        next_end(ends, l, *start, None)
    }
}

/// The track to drive on, with the puzzle's rules and goals.
pub(super) fn placed(
    kit: &BlockKit,
    (track, record): (&BuiltTrack, &Record),
    (library, rom): (&TrackLibrary, &RomSource),
    options: tmds_core::tracks::PlaceOptions,
) -> Result<Option<Track>, String> {
    let Some(puzzle) = kit.puzzle_of(record).map_err(|e| e.message)? else {
        return Ok(None);
    };
    let placed = rom.with_views(|_, vfs| library.solution(vfs, puzzle, &track.layout, options))?;
    placed.map(Some).map_err(|e| e.to_string())
}

/// The puzzle after this one, in the game's order.
fn next_puzzle(of: TrackSource) -> Option<TrackSource> {
    let all = TrackSource::with_track_table().into_iter();
    let puzzles = all.filter(|t| t.kind == TrackKind::Puzzle);
    puzzles.skip_while(|t| *t != of).nth(1)
}

/// Whether a program has made it, since the app was opened: it goes on with that one, and the person with their own.
pub fn is_by_program(record: &Record) -> bool {
    matches!(record.made_by(), Some(Caller::Connection(_)))
}

/// `0:09.84, bronze`, or that there is none yet.
fn time_and_medal(puzzle: &Puzzle, best: Option<&BestTime>) -> String {
    let Some(best) = best else {
        return "not driven yet".to_owned();
    };
    let time = raw_time(best.time_raw);
    match (best.is_one_go(), medal_of(puzzle, best)) {
        (false, _) => format!("{time} with going back"),
        (true, Some(medal)) => format!("{time}, {medal}"),
        (true, None) => format!("{time}, no medal"),
    }
}

/// A solution on the list below its puzzle.
pub struct Listed {
    pub of: TrackSource,
    number: u32,
    name: String,
    small: String,
}

impl TracksView {
    /// All solutions that are here, the oldest first.
    pub(in crate::tracks) fn solutions(&self) -> Vec<Listed> {
        let s = self.playback.state();
        let Some(kit) = s.building.kit() else {
            return Vec::new();
        };
        let line = |(number, t): (u32, &Arc<BuiltTrack>)| {
            let record = s.building.record(number)?;
            let puzzle = kit.puzzle_of(record).ok()??;
            let own = t.layout.len().saturating_sub(puzzle.given.len());
            let how = time_and_medal(puzzle, record.best(kit.fingerprint(t)));
            // Another name is one that somebody has given it, as the copy of one has.
            let usual = words::my_solution(&track_title(&puzzle.source));
            let name = match (*t.name == *usual, is_by_program(record)) {
                (true, false) => "Your solution".to_owned(),
                (true, true) => "A program's solution".to_owned(),
                (false, _) => t.name.to_string(),
            };
            Some(Listed {
                of: puzzle.source,
                number,
                name,
                small: format!("{} \u{b7} {how}", words::blocks(own)),
            })
        };
        s.doc.all_built().filter_map(line).collect()
    }

    /// The solutions of a puzzle, below it on the list. `reveal`: the one that is shown is still to be scrolled to.
    pub(in crate::tracks) fn solutions_below(
        ui: &mut egui::Ui,
        studio: &tmds_session::Studio,
        all: &[Listed],
        shown: Option<u32>,
        reveal: &mut bool,
    ) {
        for l in all {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                let row = egui::Layout::top_down_justified(egui::Align::LEFT);
                ui.with_layout(row, |ui| {
                    let mut w = Widgets::new(ui, studio);
                    let text = two_lines(w.ui, &l.name, &l.small);
                    let button = egui::Button::selectable(shown == Some(l.number), text);
                    let at = w.button(button, "Build on it, or drive on it", || open(l.number));
                    if shown == Some(l.number) && std::mem::take(reveal) {
                        w.ui.scroll_to_rect(at, Some(egui::Align::Center));
                    }
                });
            });
        }
    }

    /// Into the builder with a puzzle, or on with what is there already.
    pub(in crate::tracks) fn solve_button(&self, ui: &mut egui::Ui, puzzle: TrackSource) {
        let has_begun = {
            let s = self.playback.state();
            let has_blocks = |(n, t): (u32, &Arc<BuiltTrack>)| {
                let record = s.building.record(n)?;
                let puzzle = s.building.kit()?.puzzle_of(record).ok()??;
                Some((puzzle.source, t.layout.len() > puzzle.given.len()))
            };
            let is_persons = |n: u32| s.building.record(n).is_some_and(|r| !is_by_program(r));
            let all = s.doc.all_built().filter(|(n, _)| is_persons(*n));
            all.filter_map(has_blocks).any(|x| x == (puzzle, true))
        };
        let (text, hover) = match has_begun {
            true => (
                words::GO_ON_SOLVING,
                "Leads back to your solution, as you left it",
            ),
            false => (
                words::SOLVE,
                "With the blocks that the game gives you for it. What stands there already stays",
            ),
        };
        let text = egui::RichText::new(text).strong();
        let button = egui::Button::new(text).fill(super::bars::DRIVE);
        Widgets::new(ui, &self.playback.studio).button(button, hover, || solve(puzzle));
    }

    /// A solution that is only looked at, in plain words.
    pub(in crate::tracks) fn solution_about(
        &self,
        ui: &mut egui::Ui,
        o: &Opened,
        number: Option<u32>,
    ) {
        let t = &o.track;
        let Some(of) = t.source.puzzle() else { return };
        if let Some(number) = number {
            self.built_heading(ui, number);
        } else {
            ui.heading(track_title(&t.source));
            ui.label("As it was laid out when this was driven. It is here to watch and to drive on, and not in the builder.");
            self.solve_button(ui, of);
        }
        let given = {
            let s = self.playback.state();
            let puzzle = s.building.kit().and_then(|k| k.puzzle(of));
            puzzle.map_or(0, |p| p.given.len())
        };
        ui.add_space(4.0);
        egui::Grid::new("tracks_solution_about")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                let own = t.placement.pieces.len().saturating_sub(given);
                for (k, v) in [
                    ("Environment", t.table.environment.name().to_owned()),
                    ("Checkpoints", t.placement.checkpoints.len().to_string()),
                    ("Blocks of the puzzle", given.to_string()),
                    ("Blocks of yours", own.to_string()),
                ] {
                    ui.label(k);
                    ui.label(v);
                    ui.end_row();
                }
            });
        if let Some((how, goals)) = scene::goals(&t.medals) {
            medal_grid(ui, &goals);
            ui.weak(how);
        }
        ui.add_space(6.0);
        ui.strong("Ghosts");
        ui.label(
            "What you drive here and keep belongs to this solution as it is now: with another block it is another one.",
        );
    }

    /// The puzzle's blocks, in the place of the list of all blocks.
    pub(super) fn stock_list(&self, ui: &mut egui::Ui, in_a_row: bool, acts: &mut Vec<Act>) {
        let Some(work) = &self.builder.work else {
            return;
        };
        let Some(solves) = &work.solves else { return };
        let studio = &self.playback.studio;
        let (left, all) = solves.left_of_all();
        ui.horizontal_wrapped(|ui| {
            crate::phone::dress_text(ui);
            ui.strong("Blocks of this puzzle");
            ui.weak(words::left(left, all));
        });
        let tiles = |ui: &mut egui::Ui, acts: &mut Vec<Act>| {
            ui.spacing_mut().item_spacing = egui::Vec2::splat(super::list::GAP);
            for s in &solves.puzzle.stock {
                let mut names = self.builder.names.iter();
                let Some(block) = names.find(|n| n.id == s.id) else {
                    continue;
                };
                let hand = work.hand.filter(|h| h.id == s.id);
                let in_hand = (hand.is_some(), hand.is_some_and(|h| h.is_theirs));
                let left = Some((solves.left_of(s.id), usize::from(s.count)));
                let icon = self.builder.icons.as_ref().and_then(|i| i.get(s.id));
                let w = &mut Widgets::new(ui, studio);
                if super::list::tile(w, icon, block, in_hand, left) {
                    acts.push(Act::Pick(s.id.into()));
                }
            }
        };
        if in_a_row {
            egui::ScrollArea::horizontal()
                .id_salt("builder_stock_row")
                .auto_shrink([false, true])
                .show(ui, |ui| ui.horizontal(|ui| tiles(ui, acts)));
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("builder_stock")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| tiles(ui, acts));
                ui.add_space(6.0);
                ui.weak(
                    "What stands there from the beginning, with the blue edges, stays where it is. You need not use all of these.",
                );
                if let Some((how, goals)) = scene::goals(&solves.puzzle.medals) {
                    medal_grid(ui, &goals);
                    ui.weak(how);
                }
                ui.add_space(8.0);
                self.clear_button(&mut Widgets::new(ui, studio));
            });
    }

    /// As the game has it, but undo takes it back, so nobody is asked.
    pub(super) fn clear_button(&self, w: &mut Widgets<'_>) {
        let work = self.builder.work.as_ref();
        let has_own = |w: &Work| {
            w.puzzle()
                .is_some_and(|p| w.track.layout.len() > p.given.len())
        };
        let before = std::mem::replace(&mut w.enabled, work.is_some_and(has_own));
        let hover = "All of them can be used again then. Undo brings them back";
        w.button(egui::Button::new(words::CLEAR), hover, BuildClear::of);
        w.enabled = before;
    }

    /// The line below the picture: what the best time is worth, or what is to be done. Whether that is good news.
    pub(super) fn solving_line(&self, work: &Work) -> Option<(String, bool)> {
        let solves = work.solves.as_ref()?;
        let s = self.playback.state();
        let record = s.building.record(work.number)?;
        let Some(best) = record.best(work.kit.fingerprint(&work.track)) else {
            let cat = work.catalog();
            let is_checkpoint = |b: &Block| cat.roles_of(b.id).contains(&Role::Checkpoint);
            let has_checkpoints = solves.puzzle.given.iter().any(is_checkpoint);
            return Some((words::to_solve(has_checkpoints).to_owned(), false));
        };
        let time = raw_time(best.time_raw);
        let medal = medal_of(&solves.puzzle, best);
        Some((
            words::solved(&time, medal, best.is_one_go()),
            best.is_one_go(),
        ))
    }

    /// The card of a drive on a puzzle in the builder. Whether there is one: otherwise the drive was on a track of one's own.
    pub(super) fn solved_card(&self, ui: &egui::Ui, rect: egui::Rect) -> bool {
        let work = self.builder.work.as_ref();
        let Some(puzzle) = work.and_then(Work::puzzle).map(|p| p.source) else {
            return false;
        };
        let is_short = self.playback.state().wants_short_countdown();
        let (title, lines, again_key, stored) = {
            let s = self.playback.state();
            let Some(w) = s.drive.wheel() else {
                return false;
            };
            let again = crate::keys::shown(ui.ctx(), &s.keys, Does::Restart);
            // Nobody has to do anything for it, but whoever looks for the drive later has read what it is called.
            let is_stored = s.at_finish().is_some() || s.stores_finished();
            let stored = (is_stored && w.score().is_some()).then(|| {
                let is_only_here = s.at_finish().is_some_and(|a| a.fate == Fate::OnlyHere);
                (become_of(&s), is_only_here)
            });
            let (title, lines) = match (w.score(), &s.race) {
                (Some(score), Some(race)) => {
                    let time = HudTime::from_raw(score.time_raw).to_string();
                    if w.is_one_go() {
                        let won = race.grade_of(score);
                        let (title, more) = result(score, won, &race.goals());
                        // The finish is what counts, and a medal is more than that.
                        let title = won.map_or_else(|| "Puzzle solved".to_owned(), |_| title);
                        (title, [Some(time), more])
                    } else {
                        let why = words::NOT_IN_ONE_GO.to_owned();
                        ("Not solved yet".to_owned(), [Some(time), Some(why)])
                    }
                }
                _ => ("The drive ends here".to_owned(), [None, None]),
            };
            (title, lines, again, stored)
        };
        let next = next_puzzle(puzzle);
        let by_touch = crate::touch::is_used(ui.ctx());
        card(ui, rect, "tracks_trial_end", |ui| {
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new(title).size(24.0).strong());
                for (i, l) in lines.iter().flatten().enumerate() {
                    let text = egui::RichText::new(l).size(if i == 0 { 20.0 } else { 14.0 });
                    ui.label(if i == 0 { text.strong() } else { text });
                }
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let size = egui::vec2(96.0, if by_touch { SMALL } else { 32.0 });
                let big = |t: &str| egui::RichText::new(t.to_owned()).size(16.0);
                let w = &mut Widgets::new(ui, &self.playback.studio);
                let mut back = egui::Button::new(big(BACK).strong()).min_size(size);
                if !by_touch {
                    back = back.shortcut_text(small("Esc"));
                }
                w.button(back, "To your blocks, as they stand", DriveStop::of);
                let mut again = egui::Button::new(big("Drive again")).min_size(size);
                if let Some(key) = &again_key {
                    again = again.shortcut_text(small(key));
                }
                w.button_for_all(again, "", crate::keys::again(is_short));
                if let Some(next) = next {
                    let button = egui::Button::new(big("Next puzzle")).min_size(size);
                    let both = [DriveStop::of().into(), solve(next).into()];
                    w.button_for_all(button, &track_title(&next), both);
                }
            });
            ui.add_space(4.0);
            match &stored {
                Some((text, true)) => {
                    ui.colored_label(ui.visuals().warn_fg_color, text);
                }
                Some((text, false)) => {
                    ui.weak(text);
                }
                None => {}
            }
            ui.weak("Your best time stays with this solution.");
        });
        true
    }
}

fn solve(puzzle: TrackSource) -> BuildSolve {
    BuildSolve {
        open: true,
        ..BuildSolve::of(TrackName(puzzle))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_puzzle_leads_to_the_next() {
        let named = |n: &str| TrackSource::parse(n).expect("a puzzle");
        let after = |n: &str| next_puzzle(named(n)).map(|t| t.name());
        assert_eq!(after("puz/practice/0").as_deref(), Some("puz/practice/1"));
        assert_eq!(after("puz/practice/2").as_deref(), Some("puz/easy/0"));
        assert_eq!(after("puz/extreme/2"), None);
        let mut at = Some(named("puz/practice/0"));
        let mut all = 0;
        while let Some(t) = at {
            (at, all) = (next_puzzle(t), all + 1);
        }
        assert_eq!(all, 15);
    }
}
