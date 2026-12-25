//! The blocks to choose from: those that go on from the chosen end, or all of them, by kind or by what somebody types. Beside the picture, and on a phone
//! in one row below it.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_session::Studio;

use super::hand::Hand;
use super::names::{Group, Named};
use super::words::Help;
use super::{Act, Builder, TracksView, Work};
use crate::blocks::icons::{Icons, SIDE};
use crate::widgets::Widgets;

/// So many of the blocks that fit come first, as those that are the most likely.
const FIRST: usize = 8;
/// The game's pictures, twice as large as they are.
const PICTURE: f32 = 2.0 * SIDE as f32;
/// A picture with its name, two lines of it.
const TILE: egui::Vec2 = egui::vec2(PICTURE + 8.0, PICTURE + 34.0);
pub const GAP: f32 = 6.0;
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

    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn look_for(&mut self, text: &str) {
        (self.page, self.group, self.typed) = (Page::All, None, text.to_owned());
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
/// `in_hand`: whether it is there, and whether somebody has put it there by hand. `left`: in a puzzle, how many of them are left, and of how many.
pub fn tile(
    w: &mut Widgets<'_>,
    icons: Option<&Icons>,
    block: &Named,
    (in_hand, is_theirs): (bool, bool),
    left: Option<(usize, usize)>,
) -> bool {
    let name = &block.name;
    let hint = block.hint;
    let hover = match (in_hand, is_theirs) {
        (true, true) => format!("{name}{hint}. It is in the hand: a click puts it back"),
        (true, false) => format!("{name}{hint}. It is in the hand"),
        (false, _) => format!("{name}{hint}"),
    };
    let hover = match left {
        Some((n, all)) => format!("{hover}. {}", super::words::left(n, all)),
        None => hover,
    };
    let is_gone = left.is_some_and(|(n, _)| n == 0);
    let visuals = w.ui.visuals();
    let color = match is_gone {
        true => visuals.weak_text_color(),
        false => visuals.strong_text_color(),
    };
    let called = match left {
        Some((n, all)) => format!("{name}, {}", super::words::left(n, all)),
        None => name.clone(),
    };
    w.picture_here(TILE, in_hand, &called, &hover, |p, rect| {
        let at = rect.min + egui::vec2(4.0, 4.0);
        let picture = egui::Rect::from_min_size(at, egui::Vec2::splat(PICTURE));
        if let Some((texture, uv)) = icons.and_then(|i| i.get(block.id)) {
            let tint = match is_gone {
                true => egui::Color32::from_white_alpha(60),
                false => egui::Color32::WHITE,
            };
            p.image(texture, picture, uv, tint);
        }
        if let Some((n, _)) = left {
            let font = egui::FontId::proportional(17.0);
            let text = p.layout_no_wrap(n.to_string(), font, color);
            let size = text.size() + egui::vec2(10.0, 2.0);
            let corner = egui::pos2(picture.right() - size.x, picture.top());
            let sign = egui::Rect::from_min_size(corner, size);
            p.rect_filled(sign, 5.0, egui::Color32::from_black_alpha(190));
            p.galley(corner + egui::vec2(5.0, 1.0), text, color);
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
    in_hand: Option<Hand>,
    acts: &'a mut Vec<Act>,
}

impl Tiles<'_> {
    fn one(&mut self, ui: &mut egui::Ui, block: &Named) {
        let icons = self.builder.icons.as_ref();
        let hand = self.in_hand.filter(|h| h.id == block.id);
        let in_hand = (hand.is_some(), hand.is_some_and(|h| h.is_theirs));
        let w = &mut Widgets::new(ui, self.studio);
        if tile(w, icons, block, in_hand, None) {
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

/// Nothing is missing, and no road is open.
fn is_ready(w: &Work) -> bool {
    w.is_known && w.ends.is_empty() && w.missing.is_empty()
}

/// The blocks that go on from the chosen end, the most likely first.
fn that_fit<'a>(w: &Work, names: &'a [Named]) -> Vec<&'a Named> {
    let of = |id: u8| names.iter().find(|n| n.id == id);
    w.offers.iter().filter_map(|o| of(o.id)).collect()
}

/// What somebody has just used stays among the first: whoever builds a chicane wants the curve again. It takes the last of their places.
fn with_used<'a>(mut blocks: Vec<&'a Named>, used: &[u8]) -> Vec<&'a Named> {
    const MOST: usize = 2;
    let is_behind = |id: &&u8| blocks.iter().position(|b| b.id == **id) >= Some(FIRST);
    let again: Vec<u8> = used.iter().filter(is_behind).take(MOST).copied().collect();
    for (i, id) in again.iter().rev().enumerate() {
        if let Some(at) = blocks.iter().position(|b| b.id == *id) {
            let block = blocks.remove(at);
            blocks.insert(FIRST - again.len() + i, block);
        }
    }
    blocks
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
        if self
            .builder
            .work
            .as_ref()
            .is_some_and(|w| w.solves.is_some())
        {
            ui.add_space(4.0);
            return self.stock_list(ui, in_a_row, acts);
        }
        let studio = self.playback.studio.clone();
        let mut shows = std::mem::take(&mut self.builder.shows);
        ui.add_space(4.0);
        self.pages(ui, &studio, &mut shows, in_a_row);
        let mut goes_on = false;
        if let Some(w) = &self.builder.work {
            let mut tiles = Tiles {
                studio: &studio,
                builder: &self.builder,
                in_hand: w.hand,
                acts,
            };
            let names = &self.builder.names;
            let is_fits = shows.page == Page::Fits && shows.typed.is_empty();
            if in_a_row {
                let blocks = if is_fits {
                    with_used(that_fit(w, names), &w.used)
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
                        if is_ready(w) && is_fits {
                            goes_on = self.ready(ui, w, tiles.acts);
                        } else if blocks.is_empty() {
                            ui.weak(self.nothing(w, is_fits));
                        }
                    });
                });
            } else {
                egui::ScrollArea::vertical()
                    .id_salt(("builder_list", is_fits, shows.group))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if is_ready(w) && is_fits {
                            goes_on = self.ready(ui, w, tiles.acts);
                            return;
                        }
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
        if goes_on {
            shows.page = Page::All;
        }
        self.builder.shows = shows;
    }

    /// The track is whole: that is worth more than an empty list. Whether somebody wants to see all blocks.
    fn ready(&self, ui: &mut egui::Ui, w: &Work, acts: &mut Vec<Act>) -> bool {
        let studio = &self.playback.studio;
        let has_finish = {
            let is_finish = |id: u8| {
                self.builder
                    .names
                    .iter()
                    .any(|n| n.id == id && n.group == Group::Finish)
            };
            w.track.layout.blocks().any(|(_, b)| is_finish(b.id))
        };
        // On its side a phone has no height for words that also stand below the picture.
        let is_lying = crate::phone::held(ui.ctx()) == crate::phone::Held::Lying;
        let is_beside = ui.layout().is_vertical() && !is_lying;
        if is_beside {
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("Your track is ready.")
                    .strong()
                    .size(17.0),
            );
            ui.label("It has all it needs. Drive it to the finish:");
            ui.add_space(4.0);
        }
        let mut w = Widgets::new(ui, studio);
        w.ui.spacing_mut().button_padding = egui::vec2(16.0, 9.0);
        self.test_drive_button(&mut w, 20.0, acts);
        w.ui.reset_style();
        if is_beside {
            w.ui.add_space(14.0);
            w.ui.weak("Or go on building:");
        }
        let into = "Pick one, and click on a piece of road: it takes its place";
        if w.button_here(egui::Button::new("Put a checkpoint into the road"), into) {
            acts.push(Act::Help(Help::Blocks(Group::Checkpoint)));
        }
        let longer = "Takes the finish away, and goes on from there";
        if has_finish && w.button_here(egui::Button::new("Make it longer"), longer) {
            acts.push(Act::Help(Help::Longer));
        }
        w.button_here(egui::Button::new("See all blocks"), "")
    }

    /// What is shown, and the search.
    fn pages(&self, ui: &mut egui::Ui, studio: &Studio, s: &mut Shows, in_a_row: bool) {
        // On its side a phone has a narrow column, and little height: there the search comes with all blocks.
        let is_lying = crate::phone::held(ui.ctx()) == crate::phone::Held::Lying;
        let wraps = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(is_lying);
        let row = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(row, wraps, |ui| {
            if is_lying {
                ui.spacing_mut().button_padding.x = 7.0;
            }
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
            if in_a_row || is_lying && s.page == Page::All {
                let width = (ui.max_rect().right() - ui.cursor().left() - 12.0).max(50.0);
                self.search(ui, studio, s, width, "Search");
            }
        });
        if !in_a_row && !is_lying {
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
        if crate::phone::held(ui.ctx()) != crate::phone::Held::Lying {
            ui.weak("The game's own tracks go on like this most often:");
        }
        let blocks = with_used(blocks, &w.used);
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
            (true, None) if w.dead_end.is_some() => super::words::DEAD_END.into(),
            (true, None) if w.ends.is_empty() => {
                "No road is open any more. Pick any block under All blocks.".into()
            }
            (true, None) => "Nothing goes on from here. Pick any block under All blocks.".into(),
            (false, _) => "No block is called that.".into(),
        }
    }
}
