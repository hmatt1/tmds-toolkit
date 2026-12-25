//! Test drive (`docs/studio/track-builder.md` 2.4): from the builder onto the track and back.
//!
//! The builder stays as it is behind the drive: nothing of it is put away, so nothing has to be put back. Only the picture and the open race are the
//! drive's meanwhile. What is driven is in the session a drive like any other; that it leaves nothing but its best time is decided there
//! (`tmds_session::build::TestDrive`).

#![forbid(clippy::disallowed_methods)]

use std::sync::Arc;

use eframe::egui;
use tmds_core::build::{Block, Cells};
use tmds_core::custom::Missing;
use tmds_core::tracks::{CustomSource, HudTime, Track};
use tmds_session::build::PlaceAt;
use tmds_session::{Buttons, Does, DriveStart, DriveStop, Wheel};

use super::super::drive::card;
use super::super::hills::Hills;
use super::super::{DataState, Opened, TracksView, scene};
use super::{Work, hand, solving, words};
use crate::touch::SMALL;
use crate::widgets::Widgets;

/// Why nobody can drive on it yet.
pub const NO_START: &str = "A track needs a start first.";
pub const BACK: &str = "Back to building";

/// Somebody drives on the track in the builder.
#[derive(Default)]
pub struct Trial {
    /// Where the car last touched a block.
    on_the_road: Option<[f32; 3]>,
    /// It is beside the road, and has not finished.
    pub(super) is_off: bool,
    /// Where it could not go on, because too many blocks were near.
    pub(super) refused_at: Option<[f32; 3]>,
    /// The line with the keys has done its work, or has been there for long enough.
    has_steered: bool,
    is_late: bool,
    /// It has begun in the middle of the track.
    is_from_here: bool,
}

/// So many steps after the start the line with the keys goes, also if nobody has steered: about five seconds.
const LINE: i64 = 300;
/// Whoever is so much lower than the road (u) without touching anything has fallen off it.
const FALLS: f32 = 4.0;

impl Trial {
    fn follow(&mut self, w: &Wheel, cells: &Cells) {
        let (at, touches) = (w.position(), w.drive().state().car.on_ground);
        self.has_steered |= w.held().has(Buttons::LEFT | Buttons::RIGHT);
        self.is_late = w.step_now() > LINE;
        if w.refused().is_some() {
            self.refused_at = Some(at);
        }
        if touches && is_on_a_block(cells, at) {
            (self.on_the_road, self.is_off) = (Some(at), false);
        } else if let Some(last) = self.on_the_road {
            // A jump is none.
            self.is_off = touches || at[1] < last[1] - FALLS;
        }
        self.is_off &= w.finish_raw().is_none();
    }
}

/// Whether a car here is on a block. The road at the upper end of a slope is where the next row begins.
fn is_on_a_block(cells: &Cells, [x, y, z]: [f32; 3]) -> bool {
    let cell = |v: f32| (0.0..20.0).contains(&v).then_some(v as u8);
    let column = cell((x / 32.0).round()).zip(cell((z / 32.0).round()));
    let row = cell((y / 8.0).floor().max(0.0));
    column.zip(row).is_some_and(|((x, z), row)| {
        let mut rows = [Some(row), row.checked_sub(1)].into_iter().flatten();
        rows.any(|y| cells.get([x, y, z]).is_some())
    })
}

impl Work {
    /// Whether there is somewhere to put the car. A finish is not needed.
    pub fn has_start(&self) -> bool {
        let none = |m: &Missing| matches!(m, Missing::Blocks | Missing::Start);
        !self.missing.iter().any(none)
    }

    /// The track to drive on.
    fn placed_to_drive(&self, v: &TracksView) -> Result<Track, String> {
        let (DataState::Ready(data), Some(rom)) = (&v.state, &v.rom) else {
            return Err("no game is open".into());
        };
        let built = {
            let s = v.playback.state();
            let record = s.building.record(self.number).ok_or("it is gone")?;
            let (track, game) = ((&*self.track, record), (&*data.library, &**rom));
            if let Some(solution) = solving::placed(&self.kit, track, game, v.options)? {
                return Ok(solution);
            }
            self.kit.to_place(&self.track, record)
        };
        let built = built.map_err(|e| e.message)?;
        let (from, time) = (CustomSource::PackedFile, built.packed.header.time_of_day);
        let placed =
            rom.with_views(|_, vfs| built.load(&data.library, vfs, from, time, v.options))?;
        Ok(placed.map_err(|e| e.to_string())?.track)
    }
}

impl TracksView {
    /// Whether there is a line over the picture. `wants_keys`: they drive with keys and have never raced here. Those are shown until somebody has steered once, or for some seconds. The gas alone is no sign that they know them.
    pub(in crate::tracks) fn trial_has_line(&self, wants_keys: bool) -> bool {
        if let Some(t) = &self.shaper.drive {
            return !t.is_late;
        }
        let b = &self.builder;
        let Some(t) = b.trial.as_ref().filter(|t| !t.is_late) else {
            return false;
        };
        // That nothing counts is news to everybody.
        t.is_from_here || wants_keys && !(b.has_steered || t.has_steered)
    }

    /// Whether somebody drives on the track in the builder or over the block in the editor, or is about to.
    pub(in crate::tracks) fn is_testing(&self) -> bool {
        self.builder.trial.is_some() || self.shaper.drive.is_some()
    }

    /// Behind the builder's last frame: from the next one on the drive has the view.
    pub(super) fn begin_test_drive(&mut self, ctx: &egui::Context) {
        let from = self.builder.from.take();
        let Some(w) = self.builder.work.as_ref().filter(|w| w.has_start()) else {
            return;
        };
        let begun = w.placed_to_drive(self).and_then(|track| {
            let track = Arc::new(track);
            let on_it = self.drive_on(Arc::clone(&track));
            on_it.map_err(|e| e.message).map(|()| track)
        });
        let track = match begun {
            Ok(track) => track,
            Err(e) => {
                if let Some(w) = &mut self.builder.work {
                    w.said = Some(format!("Nobody can drive on it just now: {e}"));
                }
                return;
            }
        };
        let from = match from.map(|(block, ahead)| self.where_on(&track, block, ahead)) {
            Some(None) => {
                self.open_ghosts();
                if let Some(w) = &mut self.builder.work {
                    w.said = Some(words::NOT_ON_THIS_BLOCK.to_owned());
                }
                return;
            }
            place => place.flatten(),
        };
        self.time_of_day = track.table.time_of_day;
        let work = self.builder.work.as_ref();
        let hills = work.map(|w| Hills::of(&w.track.layout)).unwrap_or_default();
        let bare = track;
        // Whoever tries out what they build drives on what the track says: with a block from *Use it on a track* it would be another one.
        let track = self.dressed_in_looks(&bare);
        let (markers, labels) = scene::markers(&track);
        let marked = (Arc::clone(&track), markers);
        self.screen.picture.set_track(Some(marked));
        self.opened = Some(Opened {
            bounds: scene::track_bounds(&track),
            points: scene::track_points(&track),
            labels,
            stock: None,
            own: None,
            hills,
            track,
            bare,
        });
        self.bring_cameras();
        // What the builder shows stays until this is complete. Nearly all of its models are there.
        self.load_stage(true);
        self.trial_begins_heard();
        self.playback.studio.send(DriveStart {
            place: from,
            ..DriveStart::of()
        });
        self.builder.trial = Some(Trial {
            is_from_here: from.is_some(),
            ..Trial::default()
        });
        crate::keys::card_is_open(ctx);
        ctx.request_repaint();
    }

    /// Where on this block the car is put down. It is tried on the track as it is.
    fn where_on(&self, track: &Arc<Track>, block: Block, ahead: [f32; 2]) -> Option<PlaceAt> {
        let kit = &self.builder.work.as_ref()?.kit;
        let balloon = self.options.balloon_variant;
        let ground = self.ground_of(Arc::clone(track), balloon)?;
        let world = ground(balloon).ok()?().ok()?;
        let all = hand::from_here(kit, track.table.environment, block, ahead);
        let place = hand::stands_there(&world, block, &all)?;
        Some(PlaceAt {
            cell: place.cell.map(i32::from),
            rotation: place.turn.into(),
        })
    }

    /// Nobody drives any more. The builder is as it was; only its picture has to be made again.
    pub(super) fn end_test_drive(&mut self, ctx: &egui::Context) {
        let Some(trial) = self.builder.trial.take() else {
            return;
        };
        self.builder.has_steered |= trial.has_steered;
        self.opened = None;
        self.screen.picture.set_track(None);
        self.open_ghosts();
        if let Some(w) = &mut self.builder.work {
            (w.staged, w.marks) = (None, None);
            w.drove = true;
            let left = trial.on_the_road.filter(|_| trial.is_off);
            let refused = trial.refused_at.map(|at| (at, words::REFUSED_HERE));
            w.left_at = refused.or(left.map(|at| (at, words::LEFT_HERE)));
            // The mouse is wherever the button was: the hand does not go there before it moves.
            w.rests_at = ctx.pointer_latest_pos();
        }
        self.screen.render_needed = true;
    }

    /// In every frame of the drive, before anything is drawn: Escape leads back, unless it closes a card.
    pub(in crate::tracks) fn follow_the_trial(&mut self, ctx: &egui::Context) {
        if self.shaper.drive.is_some() {
            return self.follow_the_shape_drive(ctx);
        }
        let has_card = self.has_card();
        let Some(t) = &mut self.builder.trial else {
            return;
        };
        let cells = self.builder.work.as_ref().and_then(|w| w.cells.as_ref());
        let s = self.playback.studio.read();
        if let Some((w, cells)) = s.drive.wheel().zip(cells) {
            t.follow(w, cells);
        }
        drop(s);
        if !has_card && crate::keys::leaves_card(ctx) {
            self.playback.studio.send(DriveStop::of());
        }
    }

    /// Which keys drive, in one line, for whoever has not driven yet: a card would be in the way.
    pub(in crate::tracks) fn trial_keys(&self, ui: &egui::Ui, knows: bool) -> String {
        if self.shaper.drive.is_some() {
            return self.shape_drive_keys(ui);
        }
        // In a narrow window they are below each other.
        let between = match crate::viewers::on_a_phone(ui) {
            true => "\n",
            false => "     ",
        };
        let s = self.playback.state();
        let of = |all: &[Does]| {
            let keys = all
                .iter()
                .filter_map(|d| crate::keys::shown(ui.ctx(), &s.keys, *d));
            keys.collect::<Vec<_>>().join(", ")
        };
        let trial = self.builder.trial.as_ref();
        let by_touch = crate::touch::is_used(ui.ctx());
        let knows = knows || self.builder.has_steered || trial.is_some_and(|t| t.has_steered);
        let part = |all: &[Does], what: &str| {
            let keys = of(all);
            (!knows && !by_touch && !keys.is_empty()).then(|| format!("{keys}: {what}"))
        };
        let wheel = s.drive.wheel().filter(|w| w.is_from_here());
        let from_here = wheel.map(|w| {
            let track = &w.world().track;
            let is_platform = track.id.as_ref().is_some_and(|id| id.is_platform);
            let new_line = if between.starts_with('\n') {
                between
            } else {
                " "
            };
            let back = match by_touch {
                true => "Restart".to_owned(),
                false => of(&[Does::Restart]),
            };
            let said = words::from_here(track.laps > 1, is_platform, new_line);
            match back.is_empty() {
                true => said,
                false => format!("{said}{between}{back}: back here"),
            }
        });
        let all = [
            part(&[Does::Accelerate], "accelerate"),
            part(&[Does::Left, Does::Right], "steer"),
            part(&[Does::Brake], "brake"),
            (!by_touch).then(|| "Esc: back to building".into()),
        ];
        let all = all.into_iter().flatten().collect::<Vec<_>>().join(between);
        // In a line of its own: with the keys it is too long for a small window.
        let all = Some(all).filter(|a| !a.is_empty());
        from_here
            .into_iter()
            .chain(all)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// After the finish: the time, and where to go. Nothing is asked.
    pub(in crate::tracks) fn trial_card(&self, ui: &egui::Ui, rect: egui::Rect) {
        if self.solved_card(ui, rect) {
            return;
        }
        let is_short = self.playback.state().wants_short_countdown();
        let (time, again_key) = {
            let s = self.playback.state();
            let Some(w) = s.drive.wheel() else { return };
            let time = w.finish_raw().map(|t| HudTime::from_raw(t).to_string());
            (time, crate::keys::shown(ui.ctx(), &s.keys, Does::Restart))
        };
        let by_touch = crate::touch::is_used(ui.ctx());
        card(ui, rect, "tracks_trial_end", |ui| {
            let big = |t: &str| egui::RichText::new(t.to_owned()).size(16.0);
            ui.vertical_centered(|ui| {
                let text = time.as_deref().unwrap_or("The drive ends here.");
                ui.label(egui::RichText::new(text).size(30.0).strong());
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let size = egui::vec2(96.0, if by_touch { SMALL } else { 32.0 });
                let small = |key: &str| super::super::drive::small(key);
                let w = &mut Widgets::new(ui, &self.playback.studio);
                let mut back = egui::Button::new(big(BACK).strong()).min_size(size);
                if !by_touch {
                    back = back.shortcut_text(small("Esc"));
                }
                w.button(back, "", DriveStop::of);
                let mut again = egui::Button::new(big("Drive again")).min_size(size);
                if let Some(key) = &again_key {
                    again = again.shortcut_text(small(key));
                }
                w.button_for_all(again, "", crate::keys::again(is_short));
                let race = egui::Button::new(big("Race it")).min_size(size);
                if w.button_here(race, words::RACE_IT) {
                    // Behind the drive is the builder, and from there it goes on.
                    self.playback.studio.send(DriveStop::of());
                    self.builder.wants_race.set(true);
                }
            });
            ui.add_space(4.0);
            ui.weak("Only your best time stays, with the track. Race it, and your drives stay, too, with their ghosts.");
        });
    }
}
