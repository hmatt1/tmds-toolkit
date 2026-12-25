//! The gaps of a track that was made out of one of TrackMania Nations Forever (`docs/studio/tmnf-import.md` 8): where a block is missing, and the nearest one that could go there. **It is
//! only offered:** nothing is put there before somebody says so, kind by kind or one after the other. Whether a gap is closed the track says, so undo opens it again by itself.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_core::build::Block;
use tmds_core::nations::{Gap, Kind};
use tmds_session::BuildCloseGaps;

use super::heard::Cue;
use super::{Act, TracksView, Work};
use crate::widgets::Widgets;

/// A place where nothing stands yet.
pub struct Open {
    pub gap: Gap,
    /// What goes on there best, if anything does.
    nearest: Option<Block>,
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
}

impl Gaps {
    /// The one that somebody looks at, and its place in the list.
    pub fn chosen(&self) -> Option<(usize, &Open)> {
        let mut all = self.open.iter().enumerate();
        all.find(|(_, o)| Some(o.gap.cell) == self.at)
    }

    fn of_name<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Open> {
        self.open.iter().filter(move |o| o.gap.name == name)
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
        let layout = &self.track.layout;
        let open = self.kit.still_open(layout, self.gaps.all.clone());
        let nearest = self.kit.nearest(layout, &open, |_| true);
        let nearest = nearest.unwrap_or_else(|| vec![None; open.len()]);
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
            nearest: nearest[i],
        };
        self.gaps.open = order.into_iter().map(one).collect();
    }

    /// The next gap comes into view, and the road that ends there is the one that goes on.
    pub fn next_gap(&mut self) {
        let next = self.gaps.chosen().map_or(0, |(i, _)| i + 1);
        let Some(o) = self.gaps.open.get(next % self.gaps.open.len().max(1)) else {
            return;
        };
        let cell = o.gap.cell;
        self.gaps.at = Some(cell);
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
    /// Puts the nearest blocks where one of this kind is missing: where somebody looks, or in all places.
    pub(super) fn close_gaps(&mut self, only_here: bool) {
        let Some(w) = &mut self.builder.work else {
            return;
        };
        let Some((_, open)) = w.gaps.chosen() else {
            return;
        };
        let cell = open.gap.cell.map(i32::from);
        let close = BuildCloseGaps {
            cells: if only_here { vec![cell] } else { Vec::new() },
            ..BuildCloseGaps::of(vec![open.gap.name.clone()])
        };
        (w.said, w.does) = (None, Some(Cue::Place));
        self.playback.studio.send(close);
    }

    /// Above the line that says what the track needs: how many gaps are left, and what could be done about the one that somebody looks at.
    pub(super) fn gaps_line(&self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let Some(w) = &self.builder.work else { return };
        let all = &w.gaps.open;
        if all.is_empty() {
            return;
        }
        let studio = &self.playback.studio;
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
                let kinds: Vec<String> = kinds.iter().map(word).collect();
                ui.label(format!("{}: {}.", gaps(all.len()), kinds.join(", ")));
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
            let nearest = open.nearest.map(called);
            let text = match nearest {
                Some(block) => format!("{what} The nearest is {block}, which drives differently."),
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
            if let Some(block) = nearest {
                let text = format!("Put {block} here");
                if wi.button_here(egui::Button::new(text), hover) {
                    acts.push(Act::CloseGaps { only_here: true });
                }
            }
            let same = w.gaps.of_name(&gap.name).filter(|o| o.nearest.is_some());
            let same = same.count();
            if same > 1 {
                let text = format!("In all {same} places");
                if wi.button_here(egui::Button::new(text), hover) {
                    acts.push(Act::CloseGaps { only_here: false });
                }
            }
        });
    }
}
