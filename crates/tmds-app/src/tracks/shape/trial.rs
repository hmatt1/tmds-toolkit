//! The test drive over a changed block (`docs/studio/block-editor.md` 4.2): on the track of one of the trial cars. That car has driven up to one second before the block; there
//! the picture stands until somebody takes the wheel. Nothing counts, and nothing is asked.
//!
//! The editor stays as it is behind the drive, as the builder does behind its own.

#![forbid(clippy::disallowed_methods)]

use std::rc::Rc;
use std::sync::Arc;

use eframe::egui;
use tmds_session::{Does, DriveStart, DriveStop};
use tmds_sim::trial::{Course, Place, RUN_UPS};

use super::super::in_place::Worn;
use super::super::{Opened, TracksView, scene};

pub const BACK: &str = "Back to the block";
/// So many steps after somebody has got the wheel the line with the keys goes: before they are on the block.
const LINE: i64 = 40;

/// Somebody drives over the block in the editor.
#[derive(Default)]
pub struct TestDrive {
    /// It begins at full speed. Else from the start, as no road goes straight through the block.
    is_at_speed: bool,
    /// The line with the keys has been there for long enough.
    pub is_late: bool,
}

impl TracksView {
    /// Behind the editor's last frame: from the next one on the drive has the view. Again while somebody drives: with another speed.
    pub(super) fn begin_shape_drive(&mut self, ctx: &egui::Context) {
        let speed = self.shaper.speed();
        let Some(w) = &self.shaper.work else { return };
        let (block, raised) = (Arc::clone(&w.block), w.is_raised);
        let way = w.ways[usize::from(raised)].flatten();
        let own = match &w.tried {
            Some(Ok(tried)) => tried.own.clone(),
            // Its sentence says why.
            _ => return,
        };
        let made = self.with_the_game(|game| {
            let (env, id) = (block.base.environment, block.base.id);
            let place = way.unwrap_or(Place::beside_the_plain_road(env, id, raised));
            let run_up = RUN_UPS[speed.min(RUN_UPS.len() - 1)];
            let course = Course::new(game, place, own.as_ref(), run_up);
            let course = course.map_err(|e| e.to_string())?;
            let steps = way.map(|_| course.updates_before());
            Ok((course.track, course.piece, steps))
        });
        let begun = made.and_then(|(track, piece, steps)| {
            let on_it = self.drive_on(Arc::clone(&track));
            on_it.map_err(|e| e.message)?;
            Ok((track, piece, steps))
        });
        let (track, piece, steps) = match begun {
            Ok(all) => all,
            Err(e) => {
                // The block is still to be seen: that is said in the line below, until the next change.
                if let Some(w) = &mut self.shaper.work {
                    w.said = Some(format!("Nobody can drive on it just now: {e}."));
                }
                return;
            }
        };
        self.time_of_day = track.table.time_of_day;
        let (markers, labels) = scene::markers(&track);
        let marked = (Arc::clone(&track), markers);
        self.screen.picture.set_track(Some(marked));
        self.opened = Some(Opened {
            bounds: scene::track_bounds(&track),
            points: scene::track_points(&track),
            labels,
            stock: None,
            own: None,
            hills: Default::default(),
            bare: Arc::clone(&track),
            track,
        });
        self.bring_cameras();
        self.load_stage(true);
        // The same model on this track, where the block is another piece.
        let again = |w: &Worn| Worn {
            pieces: Rc::from([piece]),
            ..w.clone()
        };
        let worn = self.screen.picture.worn().iter().map(again).collect();
        self.screen.picture.wear(worn);
        self.sound.test_drive();
        let steps = steps.and_then(|n| i32::try_from(n).ok());
        self.playback.studio.send(DriveStart {
            run_up_steps: steps,
            short: steps.is_none(),
            ..DriveStart::of()
        });
        self.shaper.drive = Some(TestDrive {
            is_at_speed: steps.is_some(),
            is_late: false,
        });
        crate::keys::card_is_open(ctx);
        ctx.request_repaint();
    }

    /// Nobody drives any more. The editor is as it was; only its picture has to be made again.
    pub(super) fn end_shape_drive(&mut self) {
        if self.shaper.drive.take().is_none() {
            return;
        }
        self.sound.over();
        self.opened = None;
        self.screen.picture.set_track(None);
        self.open_ghosts();
        if let Some(w) = &mut self.shaper.work {
            (w.drawn, w.drove) = (None, true);
        }
        self.show_the_stand();
        self.dress_the_block();
        self.screen.render_needed = true;
    }

    /// In every frame of the drive, before anything is drawn: Escape leads back, unless it closes a card, and 1, 2 and 3 begin again with another speed.
    pub(in crate::tracks) fn follow_the_shape_drive(&mut self, ctx: &egui::Context) {
        let has_card = self.has_card();
        let step = {
            let s = self.playback.state();
            s.drive.wheel().map(|w| (w.step_now(), w.driven_from()))
        };
        if let (Some((now, from)), Some(t)) = (step, &mut self.shaper.drive) {
            t.is_late = now > from.unwrap_or(0) + LINE;
        }
        if has_card {
            return;
        }
        if crate::keys::leaves_card(ctx) {
            self.playback.studio.send(DriveStop::of());
        } else if let Some(n) = crate::keys::speed(ctx)
            && self.shaper.drive.as_ref().is_some_and(|t| t.is_at_speed)
        {
            self.shaper.speed = Some(n);
            self.begin_shape_drive(ctx);
        }
    }

    /// What there is to know at the wheel, in one line.
    pub(in crate::tracks) fn shape_drive_keys(&self, ui: &egui::Ui) -> String {
        let by_touch = crate::touch::is_used(ui.ctx());
        let between = match crate::viewers::on_a_phone(ui) {
            true => "\n",
            false => "     ",
        };
        let s = self.playback.state();
        let key = |d| crate::keys::shown(ui.ctx(), &s.keys, d);
        let is_at_speed = self.shaper.drive.as_ref().is_some_and(|t| t.is_at_speed);
        let first = match is_at_speed {
            true => "At full speed: steer, accelerate or brake, and it is yours",
            false => "From the start: nothing counts here",
        };
        let mut all = vec![first.to_owned()];
        if !by_touch {
            all.extend(key(Does::Restart).map(|k| format!("{k}: back here")));
            if is_at_speed {
                all.push("1, 2, 3: slower, faster".into());
            }
            all.push("Esc: back to the block".into());
        }
        all.join(between)
    }
}
