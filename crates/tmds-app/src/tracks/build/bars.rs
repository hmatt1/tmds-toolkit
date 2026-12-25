//! The builder's buttons above the picture, and the line below it, which says what the track still needs.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_core::build::MAX_BLOCKS;
use tmds_core::pieces::EnvCatalog;
use tmds_session::build::{LAPS, TrackKept};
use tmds_session::{
    BuildClose, BuildCopy, BuildGoBack, BuildSet, EditRedo, EditUndo, Studio, Wish,
};

use super::trial::NO_START;
use super::words::{self, Help};
use super::{Act, TracksView, Work};
use crate::library::store;
use crate::sounds::panel::{WITH_CARD, button_with_card};
use crate::viewers::track::KEEP;
use crate::widgets::{Scale, Widgets};

/// See [`Act::FromHere`].
const FROM_HERE: &str = "Shift+Enter. From the chosen block, or the one in the middle of the picture. Nothing counts then";
/// How wide the switch of the sound and its arrow are for a finger.
const FOR_FINGERS: f32 = 112.0;
/// The one large button.
pub const DRIVE: egui::Color32 = egui::Color32::from_rgb(0, 96, 150);
const NEEDS: egui::Color32 = egui::Color32::from_rgb(255, 196, 80);
const READY: egui::Color32 = egui::Color32::from_rgb(120, 230, 150);

impl TracksView {
    pub(super) fn test_drive_button(&self, w: &mut Widgets<'_>, size: f32, acts: &mut Vec<Act>) {
        let solves = self
            .builder
            .work
            .as_ref()
            .is_some_and(|w| w.solves.is_some());
        let text = if solves { "Drive" } else { "Test drive" };
        let text = egui::RichText::new(text).strong().size(size);
        w.enabled = self.builder.work.as_ref().is_some_and(Work::has_start);
        let hover = match w.enabled {
            true => "Enter. From the start; Esc leads back to where you are now",
            false => NO_START,
        };
        if w.button_here(egui::Button::new(text).fill(DRIVE), hover) {
            acts.push(Act::TestDrive);
        }
        w.enabled = true;
    }

    pub(super) fn builder_top(&mut self, ui: &mut egui::Ui, is_narrow: bool, acts: &mut Vec<Act>) {
        let studio = self.playback.studio.clone();
        let Some(w) = &self.builder.work else { return };
        let (can_undo, can_redo, kept) = {
            let s = self.playback.state();
            let kept = s.building.record(w.number).map(|r| r.kept());
            (s.building.can_undo(), s.building.can_redo(), kept)
        };
        let name = w.track.name.to_string();
        let env = w.env();
        let moves = w.moved().is_some();
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            if is_narrow {
                // All of them side by side on the narrowest phone.
                ui.spacing_mut().button_padding.x = 7.0;
            }
            let behind = self.builder.behind.as_deref().unwrap_or("Tracks");
            let back = match is_narrow {
                true => "<".to_owned(),
                false => format!("< {behind}"),
            };
            let hover = match kept {
                Some(TrackKept::Open) => {
                    "Out of the builder. This track is not stored: it goes with this window"
                }
                _ => "Out of the builder. This track is stored by itself",
            };
            let least = egui::vec2(crate::phone::at_least(ui, 0.0), 0.0);
            let back = egui::Button::new(back).min_size(least);
            Widgets::new(ui, &studio).button(back, hover, || BuildClose {});
            if !is_narrow {
                ui.separator();
            }
            // From the right, so that the name has what is left.
            let right = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(right, |ui| {
                let mut w = Widgets::new(ui, &studio);
                self.test_drive_button(&mut w, if is_narrow { 13.0 } else { 16.0 }, acts);
                w.enabled = can_redo;
                w.button(egui::Button::new("Redo"), "Ctrl+Y", || EditRedo {});
                w.enabled = can_undo || moves;
                let undo = egui::Button::new("Undo");
                if !moves {
                    w.button(undo, "Ctrl+Z", || EditUndo {});
                } else if w.button_here(undo, "Ctrl+Z") {
                    acts.push(Act::LetGo);
                }
                w.enabled = true;
                w.menu(
                    "More",
                    "Copy it, share it, race on it, go back to an earlier state, laps",
                    |w| {
                        self.more_of_the_track(w, is_narrow);
                    },
                );
                // On a phone it is in that menu.
                if !is_narrow {
                    self.sound_button(&mut w);
                }
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.with_layout(left, |ui| {
                    if !is_narrow && self.builder.typed.is_some() {
                        self.rename(&mut Widgets::new(ui, &studio), &name);
                        return;
                    }
                    if is_narrow && ui.available_width() < 48.0 {
                        // Less than a word of it says nothing. It is in the list under *More*.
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
                        Some(TrackKept::Open) => ("Not stored", ui.visuals().warn_fg_color),
                        Some(TrackKept::Waits) => ("", ui.visuals().weak_text_color()),
                        _ => ("Stored on this device", ui.visuals().weak_text_color()),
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

    fn sound_button(&self, w: &mut Widgets<'_>) {
        let (is_open, high) = (self.sound_open.get(), w.ui.spacing().interact_size.y);
        let studio = &self.playback.studio;
        // From the right to the left the arrow would come first.
        let row = egui::Layout::left_to_right(egui::Align::Center);
        // For a finger the arrow is as wide as it is high, and the switch has more room around its word.
        let wide = if high < crate::touch::SMALL {
            WITH_CARD
        } else {
            FOR_FINGERS
        };
        let size = egui::vec2(wide, high);
        let pressed = w.ui.allocate_ui_with_layout(size, row, |ui| {
            button_with_card(&mut Widgets::new(ui, studio), studio, is_open, high)
        });
        if pressed.inner {
            self.sound_open.set(!is_open);
        }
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
        let studio = self.playback.studio.clone();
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
        let kept = {
            let s = self.playback.state();
            s.building.record(number).map(|r| r.kept())
        };
        let has_start = work.has_start();
        // Into the game's save no solution can go.
        let details = work.solves.is_none().then(|| details(work));
        let is_empty = work.track.layout.is_empty();
        let solves = work.solves.is_some();
        let name = work.track.name.to_string();
        if is_narrow {
            self.rename(w, &name);
            // Not stored is said below the picture.
            if kept == Some(TrackKept::Kept) {
                w.ui.weak("Stored on this device");
            }
            w.ui.horizontal(|ui| self.sound_button(&mut Widgets::new(ui, &studio)));
            w.ui.separator();
        }
        let copy = egui::Button::new("Make a copy");
        w.button(copy, "Another track with the same blocks", || BuildCopy {
            open: true,
            ..BuildCopy::of()
        });
        let share = egui::Button::new(words::SHARE);
        if w.button_here(share, "As one small file, which you send yourself") {
            w.studio().wish(Wish::ShareTrack(number));
        }
        if !solves {
            w.enabled = !is_empty;
            let hover = "Into a copy of your save, for an emulator or your DS";
            if w.button_here(egui::Button::new(crate::app::INTO_THE_GAME), hover) {
                w.studio().wish(Wish::TrackIntoGame(number));
            }
        }
        w.enabled = has_start;
        let hover = match has_start {
            true => words::RACE_IT,
            false => super::trial::NO_START,
        };
        let from_here = if solves {
            "Drive from here"
        } else {
            "Test drive from here"
        };
        if w.button_here(egui::Button::new(from_here), FROM_HERE) {
            self.builder.wants_from_here = true;
        }
        if w.button_here(egui::Button::new("Race it"), hover) {
            self.builder.wants_race.set(true);
        }
        w.enabled = true;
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
        if solves {
            self.clear_button(w);
        }
        w.ui.separator();
        w.ui.strong("Go back to how it was before");
        if before.is_empty() {
            let text = "Its state is stored here before the first change of each visit.";
            w.ui.vertical(|ui| ui.weak(text));
        }
        // Whoever goes back loses nothing of today: that is on this list then, too.
        for (when, n) in before {
            let ago = store::ago(when, now);
            let text = format!("{}, {ago}", words::blocks(n));
            let hover = "Undo takes that back, too";
            w.button(egui::Button::new(text), hover, || {
                BuildGoBack::of(when.try_into().unwrap_or(u32::MAX))
            });
        }
        if let Some(details) = details {
            w.ui.separator();
            w.ui.strong("In the real game");
            // A list spreads its words over the whole width otherwise.
            w.ui.vertical(|ui| ui.weak(details));
        }
        self.keep_its_blocks(w);
        w.ui.separator();
        let bin = egui::Button::new("Move to the recycle bin");
        if w.button_here(bin, "It can be put back from there") {
            w.studio().wish(Wish::BinTrack(number));
        }
    }

    /// Those that have come with it, and are not in the library: *Yours* has them once they are.
    fn keep_its_blocks(&self, w: &mut Widgets<'_>) {
        let Some(work) = &self.builder.work else {
            return;
        };
        let yours = &self.builder.yours;
        let all = yours.not_kept(&work.track.layout);
        if all.is_empty() {
            return;
        }
        w.ui.separator();
        w.ui.strong("Blocks that only this track has");
        for own in all {
            w.ui.label(format!("\"{}\"", own.about().name));
            let hover = "Into your library, to build with it on your other tracks";
            if w.button_here(egui::Button::new(KEEP), hover)
                && let Ok(file) = work.kit.file_of(&own)
            {
                yours.keeps.replace(Some(std::rc::Rc::new(file)));
            }
        }
    }

    /// What the track still needs, or what was just to be said, and how many blocks it has.
    pub(super) fn builder_line(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let studio: Studio = self.playback.studio.clone();
        let Some(w) = &self.builder.work else { return };
        let (best, retries, kept, can_undo) = {
            let s = self.playback.state();
            let record = s.building.record(w.number);
            let best = record.and_then(|r| r.best(w.kit.fingerprint(&w.track)));
            (
                best.map(|b| (b.time_raw, b.is_one_go())),
                best.filter(|b| b.kind == tmds_core::tracks::TrackKind::Platform)
                    .map(|b| b.retries),
                record.map(|r| r.kept()),
                s.building.can_undo(),
            )
        };
        let (mut text, button, help) = words::needs(&w.missing);
        let mut color = if help == Help::Drive { READY } else { NEEDS };
        if let (Help::Drive, Some((raw, is_one_go))) = (help, best) {
            let time = super::super::ghost_ui::raw_time(raw).to_string();
            text = match retries {
                Some(n) => words::fewest_retries(n, &time, is_one_go),
                None => words::best_time(&time, is_one_go),
            };
        }
        if help == Help::Drive && !w.gaps.open.is_empty() && best.is_none() {
            // It can be driven perhaps, but it is not what it was.
            (text, color) = (words::STILL_HAS_GAPS.to_owned(), NEEDS);
        }
        if let Some((said, is_solved)) = self.solving_line(w) {
            (text, color) = (said, if is_solved { READY } else { NEEDS });
        }
        // It asks, and stands back behind whatever was just to be said.
        let newer = self.builder.yours.newer.first();
        let newer = newer.filter(|_| w.said.is_none() && w.solves.is_none());
        let asks = newer.is_some();
        if let Some(n) = newer {
            (text, color) = (words::newer(&n.name, n.count), NEEDS);
        }
        let is_dead_end = w.dead_end.is_some() && !asks;
        let dead_end = is_dead_end.then(|| words::DEAD_END.to_owned());
        let said = w.said.clone().or(dead_end);
        let has_said = said.is_some();
        if let Some(s) = said {
            (text, color) = (s, NEEDS);
        }
        let n = w.track.layout.len();
        // Not before there is a track, and only until somebody has looked at it.
        let crowd = w.crowd.as_ref().filter(|_| help == Help::Drive);
        let is_crowded = crowd.is_some_and(|c| w.crowd_seen != Some(c.cell));
        ui.add_space(2.0);
        if is_crowded {
            ui.horizontal_wrapped(|ui| {
                ui.weak(words::CROWDED);
                let mut w = Widgets::new(ui, &studio);
                if w.button_here(egui::Button::new("Show it"), "") {
                    acts.push(Act::Help(Help::Crowd));
                }
            });
        }
        self.gaps_line(ui, acts);
        let Some(w) = &self.builder.work else { return };
        // Only a time in one go can become the author's, and spare whoever has it the test drive in the game.
        let is_driven = best.is_some_and(|(_, is_one_go)| is_one_go);
        let memory = w.memory.filter(|_| w.solves.is_none());
        if let Some(memory) = memory.and_then(|m| m.warning(is_driven)) {
            ui.weak(memory);
        }
        let held = crate::phone::held(ui.ctx());
        let is_narrow = crate::viewers::on_a_phone(ui) || held != crate::phone::Held::No;
        let count = if w.solves.is_some() {
            // What counts there is what is left, and that stands with the blocks.
            String::new()
        } else if is_narrow {
            format!("{n} of {MAX_BLOCKS}")
        } else {
            format!("{n} of {MAX_BLOCKS} blocks")
        };
        let can_go_back = is_dead_end && can_undo;
        let has_button = !has_said && help != Help::Drive && !asks;
        let answers = |ui: &mut egui::Ui, acts: &mut Vec<Act>| {
            if !asks {
                return;
            }
            let mut w = Widgets::new(ui, &studio);
            let hover = "Wherever it stands on this track. One undo takes it back";
            if w.button_here(egui::Button::new("Use it here"), hover) {
                acts.push(Act::Newer(true));
            }
            if w.button_here(egui::Button::new("Leave it"), "This track stays as it is") {
                acts.push(Act::Newer(false));
            }
        };
        if held == crate::phone::Held::Upright && (can_go_back || has_button || asks) {
            // The sentence above: beside large buttons its lines would be far apart, and the count needs no row of its own.
            ui.colored_label(color, &text);
            text = String::new();
        }
        // From the right, so that the sentence and its button have what is left, in two lines if need be.
        ui.horizontal(|ui| {
            if held != crate::phone::Held::No {
                if text.is_empty() {
                    ui.spacing_mut().interact_size.y = crate::phone::FINGER;
                }
                let middle = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(middle, |ui| {
                    ui.weak(count);
                    if kept == Some(TrackKept::Open) {
                        ui.colored_label(ui.visuals().warn_fg_color, "Not stored");
                    }
                    let left = egui::Layout::left_to_right(egui::Align::Center);
                    ui.with_layout(left, |ui| {
                        let mut w = Widgets::new(ui, &studio);
                        if can_go_back {
                            w.button(egui::Button::new("Undo it"), "Ctrl+Z", || EditUndo {});
                        }
                        if has_button && w.button_here(egui::Button::new(button), "") {
                            acts.push(Act::Help(help));
                        }
                        answers(ui, acts);
                        if !text.is_empty() {
                            ui.add(egui::Label::new(egui::RichText::new(text).color(color)).wrap());
                        }
                    });
                });
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                ui.weak(count);
                // Beside the name there is no room for it on a phone.
                if is_narrow && kept == Some(TrackKept::Open) {
                    ui.colored_label(ui.visuals().warn_fg_color, "Not stored");
                }
                let left = egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true);
                ui.with_layout(left, |ui| {
                    ui.colored_label(color, text);
                    let mut w = Widgets::new(ui, &studio);
                    // Test drive is above.
                    if can_go_back {
                        w.button(egui::Button::new("Undo it"), "Ctrl+Z", || EditUndo {});
                    }
                    if has_button && w.button_here(egui::Button::new(button), "") {
                        acts.push(Act::Help(help));
                    }
                    answers(ui, acts);
                });
            });
        });
        ui.add_space(2.0);
    }
}

/// What the game itself makes of the track: its two budgets and its shop end once everything is unlocked, and no finished track is refused for them.
fn details(w: &Work) -> String {
    let cat: &EnvCatalog = w.catalog();
    if w.track.layout.has_own() {
        return words::WITH_YOUR_BLOCKS.to_owned();
    }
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
