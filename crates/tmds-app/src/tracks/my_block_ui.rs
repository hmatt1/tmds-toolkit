//! What the Tracks view does with a block of somebody's own ([`super::my_block`]): it finds a track that has it, goes there, and says above the picture whose look it is.

use std::rc::Rc;

use eframe::egui;
use tmds_core::tracks::{self as core, Track, TrackSource};
use tmds_models::open::{Game, StandsFor};
use tmds_models::race_colours;

use super::camera::{self, Mode};
use super::my_block::{ChangedBlock, MyBlock};
use super::{DataState, TracksView, scene};
use crate::model_view::camera::Orbit;

/// With more triangles than this, all of its places together, a computer without a graphics card of its own does not manage 60 pictures a second for long: a new one
/// takes 8 ms for a picture with 1.1 million of them, and 35 ms with 6.5 million (measured, `docs/studio/model-import.md` 13).
const MANY: usize = 2_000_000;

/// So many times, in words.
fn times(n: usize) -> String {
    match n {
        1 => "once".into(),
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

impl TracksView {
    /// Shows it wherever the block stands: on the open track, or else on the first of the game's that has it.
    pub(super) fn show_my_block(&mut self, file: Rc<ChangedBlock>) {
        if matches!(self.state, DataState::NotRead | DataState::Reading) {
            self.read_data();
        }
        let DataState::Ready(data) = &self.state else {
            return;
        };
        let catalog = &data.library.catalog;
        let Some(stands_for) = StandsFor::new(&file.subject, catalog) else {
            return;
        };
        let road_has_moved = self.has_moved_the_road(&file);
        self.screen.picture.my_block = Some(MyBlock::new(file, stands_for, road_has_moved));
        self.screen.render_needed = true;
        if self.opened.is_none()
            && let Some(last) = TrackSource::parse(&self.last_track)
        {
            self.open(last);
            self.reveal = true;
        }
        // Nobody is taken off a track on which they drive.
        if self.is_driving() {
            return;
        }
        if self.my_block_stands(self.opened.as_ref().map(|o| &*o.track)) == 0
            && let Some(first) = self.first_with_my_block()
        {
            self.own.leave();
            self.open(first);
            self.reveal = true;
        }
        self.look_at_my_block(0);
    }

    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(super) fn my_block_count(&self) -> usize {
        self.my_block_stands(self.opened.as_ref().map(|o| &*o.track))
    }

    fn has_moved_the_road(&self, file: &ChangedBlock) -> bool {
        let DataState::Ready(data) = &self.state else {
            return false;
        };
        let read = |p: &str| self.library.read(p);
        let Ok(colours) = race_colours(&read) else {
            return false;
        };
        let cars = self.rom.as_ref().and_then(|r| {
            r.with_views(|_, vfs| tmds_core::cars::CarLibrary::from_vfs(vfs).ok())
                .ok()?
        });
        let Some(cars) = cars else { return false };
        let game = Game {
            catalog: &data.library.catalog,
            cars: &cars,
            colours: &colours,
            read: &read,
        };
        // Without a shape to drive on there is nothing that could have moved.
        file.opened
            .road_has_moved(&file.subject, &game)
            .unwrap_or(false)
    }

    fn my_block_stands(&self, on: Option<&Track>) -> usize {
        let block = self.screen.picture.my_block.as_ref();
        block.zip(on).map_or(0, |(b, t)| b.count(t)[0])
    }

    /// The first of the game's tracks, in the order of the list, that has the block in this form.
    fn first_with_my_block(&self) -> Option<TrackSource> {
        let DataState::Ready(data) = &self.state else {
            return None;
        };
        let block = self.screen.picture.my_block.as_ref()?;
        let here = Some(block.stands_for.environment);
        let has_it = |s: &TrackSource| {
            let track = self.rom.as_ref()?.with_views(|_, vfs| {
                // The table is read much faster than a track is placed.
                let path = core::resolve_script(vfs, &s.name())?;
                let bytes = vfs.read_path(&path).ok()?;
                let table = core::evaluate_chunk(&path, &bytes).ok()?;
                let table = core::read_track_table(&table, &path).ok()?;
                let is_there = table.pieces.iter().any(|p| p.id == block.stands_for.id);
                let track = is_there.then(|| data.library.load(vfs, s, self.options));
                track?.ok()
            });
            (block.count(&track.ok()??)[0] > 0).then_some(())
        };
        let all = data.entries.iter();
        let all = all.filter(|e| e.header.as_ref().ok().map(|h| h.environment) == here);
        let mut all = all.map(|e| e.source);
        all.find(|s| has_it(s).is_some())
    }

    /// Puts the camera in front of the nth of them.
    fn look_at_my_block(&mut self, n: usize) {
        let (Some(o), Some(block)) = (&self.opened, &self.screen.picture.my_block) else {
            return;
        };
        let environment = o.track.table.environment;
        let pieces = o.track.placement.pieces.iter();
        let mut mine = pieces.filter(|p| block.is_worn_by(environment, p));
        let Some(piece) = mine.nth(n) else { return };
        // The cells that it fills: it need not have been drawn yet.
        let at = scene::transform(&piece.matrix).translation;
        let half = [24.0, 10.0, 24.0];
        let around = (
            std::array::from_fn(|k| at[k] - if k == 1 { 0.0 } else { half[k] }),
            std::array::from_fn(|k| at[k] + half[k]),
        );
        self.set_mode(Mode::Overview);
        self.orbit = Orbit::fitted(Some(around));
        camera::keep_above_ground(&mut self.orbit);
        self.orbit_untouched = false;
        self.camera_chosen = true;
        self.screen.render_needed = true;
    }

    /// The quiet line above the picture: that a block here is somebody's own, what that means, and the way back.
    pub(super) fn my_block_line(&mut self, ui: &mut egui::Ui) {
        let Some(block) = &self.screen.picture.my_block else {
            return;
        };
        let Some(track) = self.opened.as_ref().map(|o| &o.track) else {
            return;
        };
        let [here, others] = block.count(track);
        let (is_shown, road_has_moved) = (block.is_shown, block.road_has_moved);
        let all = here * block.triangles;
        let error = block.error.clone();
        enum Click {
            Switch,
            Next,
            Go,
            Away,
        }
        let mut click = None;
        ui.horizontal_wrapped(|ui| {
            let mut button = |ui: &mut egui::Ui, text: &str, hover: &str, what: Click| {
                if ui.small_button(text).on_hover_text(hover).clicked() {
                    click = Some(what);
                }
            };
            if here == 0 {
                ui.label("Your block isn't on this track.");
                let hover = "Open the first of the game's tracks that has it";
                button(ui, "Go to one that has it", hover, Click::Go);
            } else {
                // As long in both cases, so that the picture stays where it is while somebody compares.
                let is = if is_shown {
                    "Your block is here"
                } else {
                    "Hidden for now: your block is here"
                };
                ui.label(format!(
                    "{is} {}. Only the look is yours: cars drive on the game's block, and times and medals stay.",
                    times(here)
                ));
                let (text, hover) = match is_shown {
                    true => ("Show the game's", "Show the game's own block again, to compare"),
                    false => ("Show yours", "Show your block again"),
                };
                button(ui, text, hover, Click::Switch);
                if here > 1 {
                    let hover = "Put the camera in front of the next place where it stands";
                    button(ui, "Next one", hover, Click::Next);
                }
            }
            button(ui, "Take it away", "Show the game's own blocks only", Click::Away);
        });
        // Also while it is hidden: the picture below is not to jump.
        if here > 0 {
            if road_has_moved {
                ui.label(
                    "What one drives on isn't where you see it any more: you have changed that part. Cars still drive on the game's road, which is not \
                     drawn, and go through what you have added.",
                );
            }
            if others > 0 {
                ui.weak(format!(
                    "The same block is here {} more in its other form, on the ground or above it. That one stays the game's.",
                    times(others)
                ));
            }
            if all > MANY {
                let warn = ui.visuals().warn_fg_color;
                ui.colored_label(
                    warn,
                    format!(
                        "All of them together have {:.1} million triangles. That is too much for many computers: the picture can stutter.",
                        all as f64 / 1e6
                    ),
                );
            }
        }
        if let Some(e) = error {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
        match click {
            None => {}
            Some(Click::Switch) => {
                if let Some(b) = &mut self.screen.picture.my_block {
                    b.is_shown = !b.is_shown;
                }
            }
            Some(Click::Next) => {
                self.my_block_seen = (self.my_block_seen + 1) % here.max(1);
                self.look_at_my_block(self.my_block_seen);
            }
            Some(Click::Go) => {
                if let Some(first) = self.first_with_my_block() {
                    self.own.leave();
                    self.open(first);
                    self.reveal = true;
                    self.look_at_my_block(0);
                }
            }
            Some(Click::Away) => self.screen.picture.my_block = None,
        }
        self.screen.render_needed |= click.is_some();
    }

    /// Whether somebody's own block is in the picture now.
    pub(super) fn has_my_block(&self) -> bool {
        let is_shown = self.screen.picture.my_block.as_ref();
        is_shown.is_some_and(|b| b.is_shown)
            && self.my_block_stands(self.opened.as_ref().map(|o| &*o.track)) > 0
    }
}
