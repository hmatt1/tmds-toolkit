//! The blocks to choose from: those that go on from the chosen end, or all of them, by kind or by what somebody types. Beside the picture, and on a phone
//! in one row below it.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_session::Studio;

use super::names::{Group, Named};
use super::{Act, Builder, TracksView, Work};
use crate::blocks::icons::{Icons, SIDE};
use crate::widgets::Widgets;

/// So many of the blocks that fit come first, as those that are the most likely.
const FIRST: usize = 8;
/// The game's pictures, twice as large as they are.
const PICTURE: f32 = 2.0 * SIDE as f32;
/// A picture with its name, two lines of it.
const TILE: egui::Vec2 = egui::vec2(PICTURE + 8.0, PICTURE + 34.0);
const GAP: f32 = 6.0;
const NAME: f32 = 11.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Fits,
    All,
}

/// What the list shows.
#[derive(Default)]
pub struct Shows {
    page: Page,
    /// Only these.
    group: Option<Group>,
    typed: String,
    /// Only blocks that are on the track.
    pub only_used: bool,
    /// It shows a group because somebody has asked for help: afterwards it goes back.
    is_help: bool,
}

impl Shows {
    pub fn help_with(&mut self, group: Group) {
        *self = Self {
            page: Page::All,
            group: Some(group),
            is_help: true,
            ..Self::default()
        };
    }

    /// A block was put down.
    pub fn goes_on(&mut self) {
        if self.is_help {
            *self = Self::default();
        }
    }
}

/// A name, and something smaller below it.
pub fn two_lines(ui: &egui::Ui, name: &str, small: &str) -> egui::text::LayoutJob {
    let body = egui::TextStyle::Body.resolve(ui.style());
    let below = egui::FontId::new(body.size * 0.85, body.family.clone());
    let format = |font_id, color| egui::TextFormat {
        font_id,
        color,
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::default();
    job.append(name, 0.0, format(body, ui.visuals().strong_text_color()));
    let weak = format(below, ui.visuals().weak_text_color());
    job.append(&format!("\n{small}"), 0.0, weak);
    job
}

/// One block. Whether it was pressed.
fn tile(w: &mut Widgets<'_>, icons: Option<&Icons>, block: &Named, in_hand: bool) -> bool {
    let name = &block.name;
    let hover = if in_hand {
        format!("{name}. It is in the hand: another click puts it back.")
    } else {
        name.clone()
    };
    let color = w.ui.visuals().strong_text_color();
    w.picture_here(TILE, in_hand, name, &hover, |p, rect| {
        let at = rect.min + egui::vec2(4.0, 4.0);
        let picture = egui::Rect::from_min_size(at, egui::Vec2::splat(PICTURE));
        if let Some((texture, uv)) = icons.and_then(|i| i.get(block.id)) {
            p.image(texture, picture, uv, egui::Color32::WHITE);
        }
        let mut job = egui::text::LayoutJob::simple(
            name.clone(),
            egui::FontId::proportional(NAME),
            color,
            rect.width() - 4.0,
        );
        job.halign = egui::Align::Center;
        job.wrap.max_rows = 2;
        let text = p.layout_job(job);
        let at = egui::pos2(rect.center().x, picture.bottom() + 1.0);
        p.galley(at, text, color);
    })
}

/// What the parts of the list need.
struct Tiles<'a> {
    studio: &'a Studio,
    builder: &'a Builder,
    in_hand: Option<u8>,
    acts: &'a mut Vec<Act>,
}

impl Tiles<'_> {
    fn one(&mut self, ui: &mut egui::Ui, block: &Named) {
        let icons = self.builder.icons.as_ref();
        let in_hand = self.in_hand == Some(block.id);
        if tile(&mut Widgets::new(ui, self.studio), icons, block, in_hand) {
            self.acts.push(Act::Pick(block.id));
        }
    }

    fn many(&mut self, ui: &mut egui::Ui, blocks: &[&Named]) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::splat(GAP);
            for b in blocks {
                self.one(ui, b);
            }
        });
    }

    /// By their kinds, each below its name.
    fn by_group(&mut self, ui: &mut egui::Ui, blocks: &[&Named]) {
        for g in Group::ALL {
            let some: Vec<&Named> = blocks.iter().copied().filter(|b| b.group == g).collect();
            if some.is_empty() {
                continue;
            }
            ui.add_space(6.0);
            ui.strong(g.title());
            self.many(ui, &some);
        }
    }
}

/// The blocks that go on from the chosen end, the most likely first.
fn that_fit<'a>(w: &Work, names: &'a [Named]) -> Vec<&'a Named> {
    let of = |id: u8| names.iter().find(|n| n.id == id);
    w.offers.iter().filter_map(|o| of(o.id)).collect()
}

/// All that are asked for.
fn that_are_asked_for<'a>(w: &Work, names: &'a [Named], s: &Shows) -> Vec<&'a Named> {
    let is_used = |id: u8| w.track.layout.blocks().any(|(_, b)| b.id == id);
    let wanted = |n: &&Named| {
        s.group.is_none_or(|g| g == n.group)
            && n.is_found(&s.typed)
            && (!s.only_used || is_used(n.id))
    };
    names.iter().filter(wanted).collect()
}

impl TracksView {
    /// `in_a_row`: below the picture, as on a phone.
    pub(super) fn block_list(&mut self, ui: &mut egui::Ui, in_a_row: bool, acts: &mut Vec<Act>) {
        let studio = self.playback.studio.clone();
        let mut shows = std::mem::take(&mut self.builder.shows);
        ui.add_space(4.0);
        self.pages(ui, &studio, &mut shows, in_a_row);
        if let Some(w) = &self.builder.work {
            let mut tiles = Tiles {
                studio: &studio,
                builder: &self.builder,
                in_hand: w.hand.map(|h| h.id),
                acts,
            };
            let names = &self.builder.names;
            let is_fits = shows.page == Page::Fits && shows.typed.is_empty();
            if in_a_row {
                let blocks = if is_fits {
                    that_fit(w, names)
                } else {
                    that_are_asked_for(w, names, &shows)
                };
                let mut scroll = egui::ScrollArea::horizontal()
                    .id_salt(("builder_row", is_fits, shows.group))
                    .auto_shrink([false, true]);
                if is_fits && w.went_on {
                    scroll = scroll.horizontal_scroll_offset(0.0);
                }
                scroll.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_min_height(TILE.y);
                        ui.spacing_mut().item_spacing.x = GAP;
                        for b in &blocks {
                            tiles.one(ui, b);
                        }
                        if blocks.is_empty() {
                            ui.weak(self.nothing(w, is_fits));
                        }
                    });
                });
            } else {
                egui::ScrollArea::vertical()
                    .id_salt(("builder_list", is_fits, shows.group))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if is_fits {
                            self.fitting(ui, w, &mut tiles);
                            return;
                        }
                        let blocks = that_are_asked_for(w, names, &shows);
                        if blocks.is_empty() {
                            ui.weak(self.nothing(w, false));
                        }
                        tiles.by_group(ui, &blocks);
                    });
            }
        }
        self.builder.shows = shows;
    }

    /// What is shown, and the search.
    fn pages(&self, ui: &mut egui::Ui, studio: &Studio, s: &mut Shows, in_a_row: bool) {
        ui.horizontal(|ui| {
            let mut w = Widgets::new(ui, studio);
            for (page, text, hover) in [
                (
                    Page::Fits,
                    "Fits here",
                    "The blocks that go on from the green arrow, turned as they fit",
                ),
                (Page::All, "All blocks", "Every block of this environment"),
            ] {
                let on = s.page == page && s.typed.is_empty();
                if w.button_here(egui::Button::selectable(on, text), hover) {
                    let only_used = s.only_used;
                    *s = Shows {
                        page,
                        only_used,
                        ..Shows::default()
                    };
                }
            }
            if s.page == Page::All || !s.typed.is_empty() {
                let now = s.group.map_or("Every kind", Group::title);
                let mut chosen = None;
                w.chosen_list(now, "Show only one kind", |w| {
                    let all = std::iter::once(None).chain(Group::ALL.map(Some));
                    for g in all {
                        let text = g.map_or("Every kind", Group::title);
                        let button = egui::Button::selectable(s.group == g, text);
                        if w.button_here(button, "") {
                            chosen = Some(g);
                        }
                    }
                });
                if let Some(g) = chosen {
                    (s.group, s.is_help) = (g, false);
                }
            }
            if in_a_row {
                let width = (ui.available_width() - 12.0).max(50.0);
                self.search(ui, studio, s, width, "Search");
            }
        });
        if !in_a_row {
            let width = ui.available_width() - 12.0;
            self.search(ui, studio, s, width, "Search: curve, jump, checkpoint");
        }
        ui.add_space(2.0);
    }

    fn search(&self, ui: &mut egui::Ui, studio: &Studio, s: &mut Shows, width: f32, hint: &str) {
        let id = egui::Id::unique("builder_search");
        let was = s.typed.is_empty();
        Widgets::new(ui, studio).field_here(id, width, hint, &mut s.typed);
        if was && !s.typed.is_empty() {
            // Whoever looks for a name looks among all.
            (s.page, s.group, s.is_help) = (Page::All, None, false);
        }
    }

    fn fitting(&self, ui: &mut egui::Ui, w: &Work, tiles: &mut Tiles<'_>) {
        let blocks = that_fit(w, &self.builder.names);
        if blocks.is_empty() {
            ui.weak(self.nothing(w, true));
            return;
        }
        ui.weak("The game's own tracks go on like this most often:");
        let (first, more) = blocks.split_at(blocks.len().min(FIRST));
        tiles.many(ui, first);
        if !more.is_empty() {
            ui.add_space(8.0);
            ui.weak(format!("Also possible, {} more:", more.len()));
            tiles.by_group(ui, more);
        }
        ui.add_space(6.0);
        ui.weak("Worked out from the shape of the road, not by the game.");
    }

    /// Why the list is empty.
    fn nothing(&self, w: &Work, is_fits: bool) -> String {
        let broken = self.builder.broken[w.env().index()].as_ref();
        match (is_fits, broken) {
            (true, Some(e)) => format!("What fits can't be worked out: {e}. All blocks are there."),
            (true, None) if w.ends.is_empty() => {
                "No road is open any more. Pick any block under All blocks.".into()
            }
            (true, None) => "Nothing goes on from here. Pick any block under All blocks.".into(),
            (false, _) => "No block is called that.".into(),
        }
    }
}
