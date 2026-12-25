//! The gaps of a track that was made out of one of TrackMania Nations Forever (`docs/studio/tmnf-import.md` 8): where a block is missing, and the nearest one that could go there. **It is
//! only offered:** nothing is put there before somebody says so, kind by kind or one after the other. Whether a gap is closed the track says, so undo opens it again by itself.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_core::build::Block;
use tmds_core::nations::{Gap, Kind};
use tmds_session::BuildCloseGaps;
use tmds_session::build::Filler;

use super::heard::Cue;
use super::{Act, TracksView, Work};
use crate::widgets::Widgets;

/// A place where nothing stands yet.
pub struct Open {
    pub gap: Gap,
}

/// What could be done about the one that somebody looks at. Each is just what its button does.
#[derive(Default)]
struct Could {
    /// The block that goes there, and the cells and names of all gaps that are closed for it: from the end of the road up to this one.
    here: Option<(Block, Vec<Gap>)>,
    /// In how many places of the same name a block would be put, and how many there are.
    same: (usize, usize),
}

/// What of it is this window's.
#[derive(Default)]
pub struct Gaps {
    /// All that the track had when it was made.
    all: Vec<Gap>,
    /// Those that are left: one kind after the other, the most frequent first.
    pub open: Vec<Open>,
    /// The one that somebody looks at, by its cell.
    at: Option<[u8; 3]>,
    could: Could,
    /// Those that somebody wants to leave as they are, by their cells. Only until the track is opened again: whether a gap is closed the blocks say.
    left: Vec<[u8; 3]>,
    /// So many of these are open.
    left_open: usize,
}

impl Gaps {
    /// The one that somebody looks at, and its place in the list.
    pub fn chosen(&self) -> Option<(usize, &Open)> {
        let mut all = self.open.iter().enumerate();
        all.find(|(_, o)| Some(o.gap.cell) == self.at)
    }
}

/// What these blocks are, in few words. They are only of these two kinds.
fn called(b: Block) -> &'static str {
    const PLATFORM: u8 = 0x73;
    if b.id == PLATFORM {
        "platform"
    } else {
        "plain road"
    }
}

fn gaps(n: usize) -> String {
    match n {
        1 => "1 gap".to_owned(),
        n => format!("{n} gaps"),
    }
}

/// The middle of a cell in u.
fn middle(cell: [u8; 3]) -> [f32; 3] {
    let [x, y, z] = cell.map(f32::from);
    [x * 32.0, y * 8.0 + 4.0, z * 32.0]
}

impl Work {
    /// Those that its file tells of.
    pub fn take_gaps(&mut self, all: Vec<Gap>) {
        if all.is_empty() {
            return;
        }
        self.gaps.all = all;
        self.see_gaps();
        // Whoever opens it wants to see first what has come.
        (self.hand, self.shows_all) = (None, true);
    }

    /// After every change of the track.
    pub fn see_gaps(&mut self) {
        if self.gaps.all.is_empty() {
            return;
        }
        let mut open = self.still_open();
        let all = open.len();
        open.retain(|g| !self.gaps.left.contains(&g.cell));
        self.gaps.left_open = all - open.len();
        let count = |g: &Gap| open.iter().filter(|o| o.name == g.name).count();
        let mut order: Vec<usize> = (0..open.len()).collect();
        order.sort_by_key(|i| {
            (
                std::cmp::Reverse(count(&open[*i])),
                open[*i].name.clone(),
                *i,
            )
        });
        let one = |i: usize| Open {
            gap: open[i].clone(),
        };
        self.gaps.open = order.into_iter().map(one).collect();
        self.see_what_could_go_there();
    }

    /// Also those that are left open on purpose: a road may lead there.
    fn still_open(&self) -> Vec<Gap> {
        let all = self.gaps.all.clone();
        self.kit.still_open(&self.track.layout, all)
    }

    /// Works it out by trying it, for the one that somebody looks at.
    fn see_what_could_go_there(&mut self) {
        self.gaps.could = Could::default();
        let Some((_, open)) = self.gaps.chosen() else {
            return;
        };
        let Gap { name, cell, .. } = open.gap.clone();
        let (layout, there) = (&self.track.layout, self.still_open());
        let fillers = self.kit.fillers(layout, &there, |i| there[i].cell == cell);
        let filler = fillers.into_iter().flatten().flatten().next();
        let here = filler.map(|Filler { block, row }| {
            let row = row.iter().map(|i| there[*i].clone()).collect();
            (block, row)
        });
        let is_same = |g: &Gap| g.name == name && !self.gaps.left.contains(&g.cell);
        let same = (
            self.kit.would_close(layout, &there, is_same),
            there.iter().filter(|g| is_same(g)).count(),
        );
        self.gaps.could = Could { here, same };
    }

    /// The one that somebody looks at stays as it is, and the next one comes into view.
    pub fn leave_gap(&mut self) {
        let Some((i, o)) = self.gaps.chosen() else {
            return;
        };
        let cell = o.gap.cell;
        // What comes after it has its place in the list then.
        let next = self.gaps.open.get(i + 1).or(self.gaps.open.first());
        let next = next.map(|o| o.gap.cell).filter(|c| *c != cell);
        self.gaps.left.push(cell);
        self.gaps.at = None;
        self.see_gaps();
        match next {
            Some(cell) => self.look_at_gap(cell),
            None => self.changes += 1,
        }
    }

    /// Those that were left open count again.
    pub fn count_gaps_again(&mut self) {
        self.gaps.left.clear();
        self.see_gaps();
        self.changes += 1;
    }

    /// The next gap comes into view, and the road that ends there is the one that goes on.
    pub fn next_gap(&mut self) {
        let next = self.gaps.chosen().map_or(0, |(i, _)| i + 1);
        let Some(o) = self.gaps.open.get(next % self.gaps.open.len().max(1)) else {
            return;
        };
        self.look_at_gap(o.gap.cell);
    }

    fn look_at_gap(&mut self, cell: [u8; 3]) {
        self.gaps.at = Some(cell);
        self.see_what_could_go_there();
        self.glides_to = Some(middle(cell));
        let leads_there = |e: &&tmds_core::build::End| {
            let [dx, dz] = e.onwards();
            let next = [i32::from(e.cell[0]) + dx, i32::from(e.cell[2]) + dz];
            next == [cell[0], cell[2]].map(i32::from) && e.cell[1].abs_diff(cell[1]) <= 1
        };
        let end = self.ends.iter().find(leads_there).copied();
        if self.moved().is_none() {
            if end.is_some() {
                self.choose_end(end);
            }
            // What fits is in the list. With a block in the hand there would be two buttons that put something there.
            (self.hand, self.chosen) = (None, None);
        }
        self.changes += 1;
    }
}

impl TracksView {
    /// Puts the nearest blocks where one of this kind is missing: where somebody looks, with what has to be closed before it, or in all places that a road leads to.
    pub(super) fn close_gaps(&mut self, only_here: bool) {
        let Some(w) = &mut self.builder.work else {
            return;
        };
        let Some((_, open)) = w.gaps.chosen() else {
            return;
        };
        let name = open.gap.name.clone();
        let these: Vec<Gap> = if only_here {
            let here = w.gaps.could.here.iter();
            here.flat_map(|(_, row)| row.iter().cloned()).collect()
        } else {
            let same = w.gaps.open.iter().filter(|o| o.gap.name == name);
            same.map(|o| o.gap.clone()).collect()
        };
        if these.is_empty() {
            return;
        }
        let mut names: Vec<String> = these.iter().map(|g| g.name.clone()).collect();
        names.sort_unstable();
        names.dedup();
        let close = BuildCloseGaps {
            cells: these.iter().map(|g| g.cell.map(i32::from)).collect(),
            ..BuildCloseGaps::of(names)
        };
        (w.said, w.does) = (None, Some(Cue::Place));
        self.playback.studio.send(close);
    }

    /// Above the line that says what the track needs: how many gaps are left, and what could be done about the one that somebody looks at.
    pub(super) fn gaps_line(&self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let Some(w) = &self.builder.work else { return };
        let all = &w.gaps.open;
        let left = w.gaps.left_open;
        if all.is_empty() && left == 0 {
            return;
        }
        let studio = &self.playback.studio;
        if all.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let is = if left == 1 { "is" } else { "are" };
                ui.weak(format!("{} {is} left open.", gaps(left)));
                count_again(&mut Widgets::new(ui, studio), acts);
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let Some((i, open)) = w.gaps.chosen() else {
                let mut kinds: Vec<(Kind, usize)> = Vec::new();
                for o in all {
                    match kinds.iter_mut().find(|(k, _)| *k == o.gap.kind) {
                        Some((_, n)) => *n += 1,
                        None => kinds.push((o.gap.kind, 1)),
                    }
                }
                let word = |(k, n): &(Kind, usize)| match n {
                    1 => format!("1 {}", k.word()),
                    n => format!("{n} {}", k.words()),
                };
                let is_new = w.gaps.all.len() == all.len();
                let others = match left {
                    0 => String::new(),
                    n => format!(" {n} more left open."),
                };
                let kinds: Vec<String> = kinds.iter().map(word).collect();
                let sum = gaps(all.len());
                ui.label(format!("{sum}: {}.{others}", kinds.join(", ")));
                let mut w = Widgets::new(ui, studio);
                let hover = "Where a block of the other game has none here";
                if w.button_here(
                    egui::Button::new(if is_new {
                        "Show the first gap"
                    } else {
                        "Show the next gap"
                    }),
                    hover,
                ) {
                    acts.push(Act::NextGap);
                }
                if left > 0 {
                    count_again(&mut w, acts);
                }
                return;
            };
            let gap = &open.gap;
            let what = format!(
                "Gap {} of {}: {} ({}).",
                i + 1,
                all.len(),
                gap.name,
                gap.kind.word()
            );
            let could = &w.gaps.could;
            let here = could.here.as_ref().map(|(b, row)| (called(*b), row.len() - 1));
            let text = match here {
                Some((block, 0)) => {
                    format!("{what} The nearest is {block}, which drives differently.")
                }
                Some((block, before)) => format!(
                    "{what} No road leads there yet: {} before it. The nearest is {block}, which drives differently.",
                    match before {
                        1 => "a gap is".to_owned(),
                        n => format!("{n} gaps are"),
                    }
                ),
                None => format!(
                    "{what} Nothing goes on there by itself: put a block of your choice there."
                ),
            };
            ui.label(text);
            let mut wi = Widgets::new(ui, studio);
            if all.len() > 1 && wi.button_here(egui::Button::new("Next gap"), "") {
                acts.push(Act::NextGap);
            }
            let hover = "One undo takes it back";
            if let Some((block, before)) = here {
                let text = match before {
                    0 => format!("Put {block} here"),
                    1 => format!("Put {block} here and close the gap before it"),
                    n => format!("Put {block} here and close the {n} gaps before it"),
                };
                if wi.button_here(egui::Button::new(text), hover) {
                    acts.push(Act::CloseGaps { only_here: true });
                }
            }
            let (same, all_same) = could.same;
            if same > 1 {
                let text = match same == all_same {
                    true => format!("In all {same} places"),
                    // No road leads to the others, as long as gaps of another kind are before them.
                    false => format!("In {same} of {all_same} places"),
                };
                if wi.button_here(egui::Button::new(text), hover) {
                    acts.push(Act::CloseGaps { only_here: false });
                }
            }
            let hover = "It doesn't count any more, until you open the track again";
            if wi.button_here(egui::Button::new("Leave it open"), hover) {
                acts.push(Act::LeaveGap);
            }
        });
    }
}

fn count_again(w: &mut Widgets<'_>, acts: &mut Vec<Act>) {
    let hover = "Marks them again";
    if w.button_here(egui::Button::new("Show them again"), hover) {
        acts.push(Act::CountGapsAgain);
    }
}
