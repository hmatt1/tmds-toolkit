//! The page of a track of TrackMania Nations Forever, a `.Challenge.Gbx` that somebody has (`docs/studio/tmnf-import.md` 8): how much of it there is here, what is missing and where, and the way
//! into the builder with the rest. Everything in such a file can be a stranger's. Nothing is opened before somebody says so.

use std::collections::BTreeMap;
use std::rc::Rc;

use eframe::egui;
use tmds_core::build::Fits;
use tmds_core::nations::{
    Converted, Counted, Kind, Left, MOST_BLOCKS, Part, RoadFound, SpotKind, plain_name,
};
use tmds_core::pieces::Environment;
use tmds_core::tracks::GRID_SIZE;
use tmds_session::build::{BlockKit, FromNations, TrackFromFile, is_gbx, read_nations};

use super::track::sentence;
use super::{OpenContext, Tabs, Viewer, extension};

/// How such a file ends.
const ENDING: &str = "gbx";
/// So many names are listed of each kind.
const NAMES: usize = 6;
/// The map is no larger than this, and only drawn for a track with no more squares.
const MAP: f32 = 300.0;
const MOST_ON_MAP: usize = 5000;

const ROAD: egui::Color32 = egui::Color32::from_rgb(110, 160, 210);
const FAR_ROAD: egui::Color32 = egui::Color32::from_rgb(70, 82, 96);
/// As in the builder.
const MISSING: egui::Color32 = egui::Color32::from_rgb(235, 110, 220);
const FAR_MISSING: egui::Color32 = egui::Color32::from_rgb(115, 65, 110);
const START: egui::Color32 = egui::Color32::from_rgb(90, 230, 130);
const FINISH: egui::Color32 = egui::Color32::from_rgb(250, 90, 90);

pub fn matches(path: &str, bytes: &[u8]) -> bool {
    is_gbx(bytes) || extension(path) == ENDING
}

/// Whether it can be read, for whoever has it before any page.
///
/// # Errors
/// Why not, as a sentence without anything out of the file.
pub fn can_be_read(bytes: &[u8]) -> Result<(), String> {
    let read = read_nations(bytes).map(drop);
    read.map_err(|e| format!("This track can't be opened: {}.", e.message))
}

pub fn open(cx: &OpenContext<'_>) -> Tabs {
    vec![Box::new(NationsPage::new(cx))]
}

struct NationsPage {
    /// `None`: there is no game yet, and the blocks come from there.
    is: Option<Result<(BlockKit, FromNations), String>>,
    /// Which part somebody has chosen.
    part: usize,
    wanted: bool,
    /// Why it could not be made, although it is on the page.
    trouble: Option<String>,
}

fn blocks(n: usize) -> String {
    match n {
        1 => "1 block".to_owned(),
        n => format!("{n} blocks"),
    }
}

/// `5 dirt, 2 trenches and 1 water`.
fn listed(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// What is missing, by its kind, the most first.
fn by_kind(is: &Counted) -> Vec<(Kind, usize, Vec<&Left>)> {
    let mut by: BTreeMap<Kind, Vec<&Left>> = BTreeMap::new();
    for l in &is.left {
        by.entry(l.kind).or_default().push(l);
    }
    let sum = |v: &[&Left]| v.iter().map(|l| l.count).sum();
    let mut all: Vec<_> = by.into_iter().map(|(k, v)| (k, sum(&v), v)).collect();
    all.sort_by_key(|(_, n, _): &(Kind, usize, _)| std::cmp::Reverse(*n));
    all
}

fn names(all: &[&Left]) -> String {
    let some = all.iter().take(NAMES);
    let mut some: Vec<String> = some
        .map(|l| format!("{} {}", plain_name(&l.name), l.count))
        .collect();
    if all.len() > NAMES {
        some.push(format!("{} more names", all.len() - NAMES));
    }
    some.join(", ")
}

/// How far one gets.
fn road_in_words(is: &Counted) -> String {
    let Some(r) = &is.road else {
        return match is.has_start {
            true => "It has too many blocks for its road to be followed.".into(),
            false => "It has no start here, so nobody can say how far its road goes.".into(),
        };
    };
    let RoadFound { jumps, .. } = r;
    let over = match jumps {
        0 => String::new(),
        1 => ", over 1 jump".to_owned(),
        n => format!(", over {n} jumps"),
    };
    let on = blocks(r.blocks);
    let mut text = match (&r.stop, r.has_finish) {
        (_, true) => format!("The road goes from the start to the finish: {on}{over}."),
        (Some(stop), false) => {
            let what = match &stop.missing {
                Some(name) => format!("{} is missing there", plain_name(name)),
                None => {
                    "nothing goes on there: a long jump, or a large block that is missing".into()
                }
            };
            format!(
                "From the start the road goes on for {}{over}. Then {what}.",
                blocks(stop.after)
            )
        }
        (None, false) => format!("The road goes on for {on}{over}, and no finish is on it."),
    };
    if !r.is_likely() {
        text.push_str(" Don't rely on that: its roads don't go together well here.");
    }
    text
}

/// What a part is called on its button.
fn part_in_words((n, p): (usize, &Part)) -> String {
    let where_from = match (p.has_start, p.begins_after) {
        (true, _) => "from the start".to_owned(),
        (false, 0) => "the first of them".to_owned(),
        (false, n) => format!("after the first {n}"),
    };
    format!("{}: {}, {where_from}", n + 1, blocks(p.layout.len()))
}

/// The blocks that nobody gets, whichever part they open.
fn in_no_part(c: &Converted) -> Option<String> {
    let n = c.in_no_part;
    let of_them = match c.parts.len() {
        1 => "it",
        _ => "any of them",
    };
    let is = if n == 1 { "is" } else { "are" };
    let why = "too few of them have room together";
    (n > 0).then(|| format!("{} {is} not in {of_them}: {why}.", blocks(n)))
}

/// What is worth knowing, a sentence or two each.
fn notes(one: &FromNations, c: &Converted, part: &Part) -> Vec<String> {
    let mut all = Vec::new();
    if one.is_extended {
        all.push("It was made with TMUnlimiter, which keeps the real track elsewhere in the file. So most of it may be missing here.".into());
    }
    if !c.unsure_ways.is_empty() {
        let ways = c.unsure_ways.iter().take(NAMES);
        let ways: Vec<String> = ways.map(|(n, _)| plain_name(n).to_owned()).collect();
        all.push(format!(
            "This file doesn't tell for certain which way these look: {}. If one is the wrong way round, turn it in the builder.",
            listed(&ways)
        ));
    }
    let too_high = c.counted.misplaced.iter().flatten();
    let too_high: usize = too_high.map(|l| l.count).sum();
    if too_high > 0 {
        all.push(format!(
            "{} can't stand at that height here, and {} left out as well.",
            blocks(too_high),
            if too_high == 1 { "is" } else { "are" }
        ));
    }
    match part.crowded.len() {
        0 => {}
        n => all.push(format!(
            "{} had no room: another one is there, or its pillars.",
            blocks(n)
        )),
    }
    if c.counted.unsure > 0 {
        all.push(format!(
            "{} may be higher or lower here than there.",
            blocks(c.counted.unsure)
        ));
    }
    if one.has_mod {
        all.push("It has a look of its own there, which doesn't come along.".into());
    }
    all.push("Blocks are compared by their names, not by their shapes. And your car is another one: a jump that was made for theirs can be impossible here.".into());
    all.push(
        "It is its author's work. You can build and drive on it here, but not share it.".into(),
    );
    all
}

impl NationsPage {
    fn new(cx: &OpenContext<'_>) -> Self {
        let is = cx.game.as_ref().map(|game| {
            let no_blocks = || "The blocks of your game can't be read.".to_owned();
            let kit = super::track::kit(game).ok_or_else(no_blocks)?;
            let fits = game.with_views(|_, vfs| {
                Fits::from_game(kit.library(), vfs, Environment::Stadium).ok()
            });
            kit.set_fits(fits.ok().flatten().ok_or_else(no_blocks)?);
            let one = kit.look_at_nations(cx.bytes, &[]);
            let one = one.map_err(|e| sentence(&e.message))?;
            Ok((kit, one))
        });
        Self {
            is,
            part: 0,
            wanted: false,
            trouble: None,
        }
    }
}

fn wrapped(ui: &mut egui::Ui, text: impl Into<egui::RichText>) {
    ui.add(egui::Label::new(text.into()).wrap());
}

/// Until somebody has opened a track of theirs and said how that went (`docs/backlog.md`).
const NEW: &str =
    "This is new, and was tried with made-up files only. Is something wrong with yours?";

fn heading(ui: &mut egui::Ui, one: &FromNations) {
    let name = one.name.as_deref().unwrap_or("A track without a name");
    wrapped(ui, egui::RichText::new(name).heading());
    let by = one.author.as_ref().map(|a| format!("by {a}, "));
    let text = format!("{}for TrackMania Nations Forever", by.unwrap_or_default());
    wrapped(ui, egui::RichText::new(sentence(&text)).weak());
    wrapped(ui, NEW);
    let page = crate::site::Page::Issues;
    let hover = "Opens the page where everybody can say what is wrong. It is public";
    crate::widgets::link(ui, "Tell us", page, hover);
    ui.add_space(4.0);
}

/// The track from above: what is there, what is missing, and the part that would be opened. As in the builder x goes to the left and z ahead.
fn map(ui: &mut egui::Ui, c: &Converted, chosen: usize) {
    let Some(part) = c.parts.get(chosen) else {
        return;
    };
    if c.spots.len() > MOST_ON_MAP {
        return;
    }
    let grid = i32::from(GRID_SIZE);
    let corner = part.corner;
    let all = c.spots.iter().map(|s| s.at);
    let with_area = all.chain([corner, corner.map(|v| v + grid - 1)]);
    let ends = with_area.fold([[i32::MAX, i32::MIN]; 2], |e, at| {
        [0, 1].map(|k| [e[k][0].min(at[k]), e[k][1].max(at[k])])
    });
    let long = |[from, to]: [i32; 2]| (to - from + 1) as f32;
    let side = ui.available_width().min(MAP);
    let step = side / long(ends[0]).max(long(ends[1]));
    let size = egui::vec2(long(ends[0]) * step, long(ends[1]) * step);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter().with_clip_rect(rect.expand(2.0));
    p.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    // The square with the corner x, z and so many squares wide.
    let square = |[x, z]: [i32; 2], wide: i32| {
        let right = rect.right() - (x - ends[0][0]) as f32 * step;
        let bottom = rect.bottom() - (z - ends[1][0]) as f32 * step;
        let wide = wide as f32 * step;
        egui::Rect::from_min_max(
            egui::pos2(right - wide, bottom - wide),
            egui::pos2(right, bottom),
        )
    };
    for s in &c.spots {
        let is_in = s.part == Some(chosen);
        let color = match (s.is, is_in) {
            (SpotKind::Start, _) => START,
            (SpotKind::Finish, _) => FINISH,
            (SpotKind::Missing, true) => MISSING,
            (SpotKind::Missing, false) => FAR_MISSING,
            (SpotKind::Block, true) => ROAD,
            (SpotKind::Block, false) => FAR_ROAD,
        };
        let gap = if step > 5.0 { 0.5 } else { 0.0 };
        p.rect_filled(square(s.at, 1).shrink(gap), 0.0, color);
    }
    let line = egui::Stroke::new(1.5, ui.visuals().strong_text_color());
    p.rect_stroke(square(corner, grid), 0.0, line, egui::StrokeKind::Inside);
    ui.horizontal_wrapped(|ui| {
        let is = |kind| c.spots.iter().any(|s| s.is == kind);
        for (color, text, kind) in [
            (START, "Start", SpotKind::Start),
            (FINISH, "Finish", SpotKind::Finish),
            (ROAD, "Fits", SpotKind::Block),
            (MISSING, "Missing", SpotKind::Missing),
        ] {
            if is(kind) {
                let [r, g, b, _] = color.to_array();
                super::swatch(ui, [r, g, b]);
                ui.label(text);
            }
        }
    });
    wrapped(
        ui,
        egui::RichText::new(format!(
            "The frame is the building area: {GRID_SIZE} x {GRID_SIZE} squares."
        ))
        .weak(),
    );
}

impl Viewer for NationsPage {
    fn title(&self) -> &str {
        "Track"
    }

    fn wants_track(&mut self) -> Option<Rc<TrackFromFile>> {
        if !std::mem::take(&mut self.wanted) {
            return None;
        }
        let Some(Ok((kit, one))) = &self.is else {
            return None;
        };
        match kit.part_of_nations(one, self.part) {
            Ok(track) => Some(Rc::new(track)),
            Err(e) => {
                self.trouble = Some(sentence(&e.message));
                None
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _bytes: &[u8]) {
        let page = egui::ScrollArea::vertical().id_salt("track_of_nations");
        page.auto_shrink([false, false]).show(ui, |ui| {
            let one = match &self.is {
                None => {
                    ui.heading("A track of TrackMania Nations Forever");
                    wrapped(ui, "Add your DS game, and you can see how much of it there is here: the blocks come from there.");
                    return;
                }
                Some(Err(why)) => {
                    ui.heading("This track can't be opened");
                    wrapped(ui, why);
                    return;
                }
                Some(Ok((_, one))) => one,
            };
            heading(ui, one);
            let c = match &one.converted {
                Ok(c) => c,
                Err(why) => {
                    wrapped(ui, sentence(&why.message));
                    return;
                }
            };
            let is = &c.counted;
            let missing = by_kind(is);
            let (scenery, missing): (Vec<_>, Vec<_>) =
                missing.into_iter().partition(|(k, ..)| *k == Kind::Scenery);
            let text = format!("{} of {} fit.", is.fit, blocks(is.blocks));
            wrapped(ui, egui::RichText::new(text).strong());
            if !missing.is_empty() {
                let all: Vec<String> = missing
                    .iter()
                    .map(|(k, n, _)| format!("{n} {}", if *n == 1 { k.word() } else { k.words() }))
                    .collect();
                wrapped(ui, format!("There is nothing here for {}.", listed(&all)));
            }
            // With those that there are here, too.
            let scenery = scenery.first().map_or(0, |(_, n, _)| *n) + is.fit - is.driven_on;
            if scenery > 0 {
                let stay = if scenery == 1 { "stays" } else { "stay" };
                let text = format!("{} of scenery {stay} away: nobody drives there.", blocks(scenery));
                wrapped(ui, text);
            }
            wrapped(ui, road_in_words(is));
            let part = &c.parts[self.part.min(c.parts.len() - 1)];
            if !c.has_room {
                ui.add_space(6.0);
                let [x, y, z] = is.size;
                let text = format!(
                    "It is too large for the DS: {} on {x} x {z} squares, {y} high. There is room for {MOST_BLOCKS} blocks on {GRID_SIZE} x {GRID_SIZE}, {GRID_SIZE} high.",
                    blocks(is.driven_on)
                );
                wrapped(ui, egui::RichText::new(text).color(ui.visuals().warn_fg_color));
                match c.parts.len() {
                    1 => wrapped(ui, "So only a part of it can be opened."),
                    n => wrapped(ui, format!("So one of these {n} parts can be opened, each as a track of its own:")),
                }
                if c.parts.len() > 1 {
                    let least = egui::vec2(0.0, crate::phone::at_least(ui, 0.0));
                    ui.horizontal_wrapped(|ui| {
                        for (n, p) in c.parts.iter().enumerate() {
                            let text = part_in_words((n, p));
                            let button = egui::Button::selectable(self.part == n, text);
                            if ui.add(button.min_size(least)).clicked() {
                                self.part = n;
                            }
                        }
                    });
                }
                if let Some(text) = in_no_part(c) {
                    wrapped(ui, text);
                }
                if !part.has_start {
                    wrapped(ui, "This part has no start. Put one there in the builder.");
                }
            }
            ui.add_space(6.0);
            let text = match (c.has_room, part.gaps.is_empty()) {
                (false, _) => "Open this part",
                (true, false) => "Open what fits",
                (true, true) => "Open this track",
            };
            let high = ui.spacing().interact_size.y.max(32.0);
            let button = egui::Button::new(egui::RichText::new(text).strong())
                .fill(crate::tracks::DRIVE)
                .min_size(egui::vec2(160.0, high));
            self.wanted |= ui.add(button).clicked();
            wrapped(ui, match part.gaps.len() {
                0 => "It becomes a track of yours, in the builder.".to_owned(),
                1 => "It becomes a track of yours, in the builder. The place where a block is missing has a mark there, and you choose what goes there.".to_owned(),
                n => format!("It becomes a track of yours, in the builder. The {n} places where a block is missing have a mark there, and you choose what goes there."),
            });
            if let Some(why) = &self.trouble {
                let color = ui.visuals().warn_fg_color;
                wrapped(ui, egui::RichText::new(why).color(color));
            }
            ui.add_space(8.0);
            map(ui, c, self.part);
            if !missing.is_empty() {
                ui.add_space(8.0);
                ui.strong("What is missing");
                for (kind, n, all) in &missing {
                    wrapped(ui, format!("{}: {}", sentence(&format!("{n} {}", kind.words())).trim_end_matches('.'), names(all)));
                }
            }
            ui.add_space(8.0);
            ui.strong("Good to know");
            for note in notes(one, c, part) {
                wrapped(ui, note);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_said_as_people_do() {
        let of = |all: &[&str]| listed(&all.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert_eq!(of(&["5 dirt"]), "5 dirt");
        assert_eq!(of(&["5 dirt", "2 water"]), "5 dirt and 2 water");
        assert_eq!(of(&["a", "b", "c"]), "a, b and c");
    }

    #[test]
    fn it_is_told_by_its_first_letters_or_its_ending() {
        assert!(matches("whatever", b"GBX\x06\x00BUCR") && matches("a.Challenge.Gbx", b""));
        assert!(!matches("a.tmdstrack", b"{}"));
        let why = can_be_read(b"GBX").expect_err("cut off");
        assert!(
            why.starts_with("This track can't be opened: it is cut off"),
            "{why}"
        );
    }
}
