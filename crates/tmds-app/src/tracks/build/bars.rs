//! The builder's buttons above the picture, and the line below it, which says what the track still needs.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_core::build::MAX_BLOCKS;
use tmds_core::pieces::EnvCatalog;
use tmds_session::build::{LAPS, TrackKept};
use tmds_session::{
    BuildClose, BuildCopy, BuildGoBack, BuildSet, EditRedo, EditUndo, Studio, Wish,
};

use super::words::{self, Help};
use super::{Act, TracksView, Work};
use crate::library::store;
use crate::widgets::{Scale, Widgets};

/// The one large button.
const DRIVE: egui::Color32 = egui::Color32::from_rgb(0, 96, 150);
const NEEDS: egui::Color32 = egui::Color32::from_rgb(255, 196, 80);
const READY: egui::Color32 = egui::Color32::from_rgb(120, 230, 150);

/// Why nobody can drive on it yet.
const NO_DRIVE: &str = "Driving on a track of your own comes with the next step.";

fn drive_button(w: &mut Widgets<'_>, is_narrow: bool) {
    let text = egui::RichText::new("Test drive").strong();
    let text = if is_narrow { text } else { text.size(16.0) };
    w.enabled = false;
    w.button_here(egui::Button::new(text).fill(DRIVE), NO_DRIVE);
    w.enabled = true;
}

impl TracksView {
    pub(super) fn builder_top(&mut self, ui: &mut egui::Ui, is_narrow: bool, _: &mut Vec<Act>) {
        let studio = self.playback.studio.clone();
        let Some(w) = &self.builder.work else { return };
        let (can_undo, can_redo, kept) = {
            let s = self.playback.state();
            let kept = s.building.record(w.number).map(|r| r.kept());
            (s.building.can_undo(), s.building.can_redo(), kept)
        };
        let name = w.track.name.to_string();
        let env = w.env();
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            let back = if is_narrow { "<" } else { "< Tracks" };
            let hover = "Back to the tracks. This one is kept by itself.";
            Widgets::new(ui, &studio).button(egui::Button::new(back), hover, || BuildClose {});
            if !is_narrow {
                ui.separator();
            }
            // From the right, so that the name has what is left.
            let right = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(right, |ui| {
                let mut w = Widgets::new(ui, &studio);
                drive_button(&mut w, is_narrow);
                w.enabled = can_redo;
                w.button(egui::Button::new("Redo"), "Ctrl+Y", || EditRedo {});
                w.enabled = can_undo;
                w.button(egui::Button::new("Undo"), "Ctrl+Z", || EditUndo {});
                w.enabled = true;
                w.menu("More", "Copy it, go back to an earlier state, laps", |w| {
                    self.more_of_the_track(w, is_narrow);
                });
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.with_layout(left, |ui| {
                    if !is_narrow && self.builder.typed.is_some() {
                        self.rename(&mut Widgets::new(ui, &studio), &name);
                        return;
                    }
                    let title = egui::RichText::new(&name).strong().size(17.0);
                    let title = egui::Label::new(title).truncate().selectable(false);
                    ui.add(title);
                    if is_narrow {
                        return;
                    }
                    self.rename(&mut Widgets::new(ui, &studio), &name);
                    let (text, color) = match kept {
                        Some(TrackKept::Open) => ("Not kept yet", ui.visuals().warn_fg_color),
                        Some(TrackKept::Waits) => ("", ui.visuals().weak_text_color()),
                        _ => ("Kept on this device", ui.visuals().weak_text_color()),
                    };
                    let text = match text {
                        "" => env.name().to_owned(),
                        t => format!("{} · {t}", env.name()),
                    };
                    let text = egui::RichText::new(text).color(color);
                    ui.add(egui::Label::new(text).truncate().selectable(false));
                });
            });
        });
        ui.add_space(3.0);
    }

    fn rename(&mut self, w: &mut Widgets<'_>, now: &str) {
        w.rename(&mut self.builder.typed, now, 64, |name| BuildSet {
            name: Some(name),
            ..BuildSet::of()
        });
    }

    /// What is seldom wanted.
    fn more_of_the_track(&mut self, w: &mut Widgets<'_>, is_narrow: bool) {
        w.ui.set_max_width(300.0);
        let Some(work) = &self.builder.work else {
            return;
        };
        let (number, laps) = (work.number, work.track.laps);
        let is_multilap = work.kit.starts_multilap(&work.track.layout);
        let now = store::now();
        let before: Vec<(u64, usize)> = {
            let s = self.playback.state();
            let record = s.building.record(number);
            let all = record.into_iter().flat_map(|r| r.before.iter().rev());
            all.map(|b| (b.when, b.layout.len())).collect()
        };
        let details = details(work);
        let name = work.track.name.to_string();
        if is_narrow {
            self.rename(w, &name);
            w.ui.separator();
        }
        let copy = egui::Button::new("Make a copy");
        w.button(copy, "Another track with the same blocks", || BuildCopy {
            open: true,
            ..BuildCopy::of()
        });
        if is_multilap {
            let scale = Scale {
                limits: (LAPS.0.into(), LAPS.1.into()),
                logarithmic: false,
                decimals: 0,
                unit: "",
            };
            w.slider(("Laps", ""), laps.into(), &scale, |v| BuildSet {
                laps: Some(v as i32),
                ..BuildSet::of()
            });
        }
        w.ui.separator();
        w.ui.strong("Go back to how it was before");
        if before.is_empty() {
            let text = "Its state is kept here before the first change of each visit.";
            w.ui.vertical(|ui| ui.weak(text));
        }
        for (when, n) in before {
            let ago = store::ago(when, now);
            let text = format!("{}, {ago}", words::blocks(n));
            let hover = "Undo takes that back, too";
            w.button(egui::Button::new(text), hover, || {
                BuildGoBack::of(when.try_into().unwrap_or(u32::MAX))
            });
        }
        w.ui.separator();
        w.ui.strong("In the real game");
        // A list spreads its words over the whole width otherwise.
        w.ui.vertical(|ui| ui.weak(details));
        w.ui.separator();
        let bin = egui::Button::new("Move to the recycle bin");
        if w.button_here(bin, "It can be put back from there") {
            w.studio().wish(Wish::BinTrack(number));
        }
    }

    /// What the track still needs, or what was just to be said, and how many blocks it has.
    pub(super) fn builder_line(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let studio: Studio = self.playback.studio.clone();
        let Some(w) = &self.builder.work else { return };
        let best = {
            let s = self.playback.state();
            let record = s.building.record(w.number);
            record.and_then(|r| r.best(w.kit.fingerprint(&w.track)).map(|b| b.time_raw))
        };
        let (mut text, button, help) = words::needs(&w.missing);
        let mut color = if help == Help::Drive { READY } else { NEEDS };
        if let (Help::Drive, Some(raw)) = (help, best) {
            text = format!("Your time: {}.", super::super::ghost_ui::raw_time(raw));
        }
        let said = w.said.clone();
        let has_said = said.is_some();
        if let Some(s) = said {
            (text, color) = (s, NEEDS);
        }
        let n = w.track.layout.len();
        ui.add_space(2.0);
        let count = if crate::viewers::on_a_phone(ui) {
            format!("{n} of {MAX_BLOCKS}")
        } else {
            format!("{n} of {MAX_BLOCKS} blocks")
        };
        // From the right, so that the sentence and its button have what is left, in two lines if need be.
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                ui.weak(count);
                let left = egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true);
                ui.with_layout(left, |ui| {
                    ui.colored_label(color, text);
                    let mut w = Widgets::new(ui, &studio);
                    // Test drive is above.
                    let has_button = !has_said && help != Help::Drive;
                    if has_button && w.button_here(egui::Button::new(button), "") {
                        acts.push(Act::Help(help));
                    }
                });
            });
        });
        ui.add_space(2.0);
    }
}

/// What the game itself makes of the track: its two budgets and its shop end once everything is unlocked, and no finished track is refused for them.
fn details(w: &Work) -> String {
    let cat: &EnvCatalog = w.catalog();
    let ids = || w.track.layout.blocks().map(|(_, b)| b.id);
    let mut sold: Vec<u8> = ids().filter(|id| cat.shop_entry(*id).is_some()).collect();
    sold.sort_unstable();
    sold.dedup();
    let cost: u32 = ids()
        .filter_map(|id| cat.pieces.get(&id))
        .map(|p| u32::from(p.cost))
        .sum();
    let sold = match sold.len() {
        0 => "The game has all of its blocks from the start.".to_owned(),
        1 => "It has 1 block that the game sells in its shop.".to_owned(),
        n => format!("It has {n} blocks that the game sells in its shop."),
    };
    format!(
        "{sold} It costs {cost} of the 260 that its editor allows before everything is unlocked."
    )
}
