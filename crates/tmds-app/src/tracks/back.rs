//! What a phone's "back" does in a race (`docs/studio/touch.md`, `back_web.rs`). Whatever opens over the rest has to be known here.

use tmds_session::{DrivePause, DriveStop, TimelineClose, Wheel};

use super::TracksView;
use super::finish_line::needs_no_card;
use crate::viewers::Panels;

impl TracksView {
    /// The last thing that has opened, which a phone's "back" closes; a race that runs is paused. Whether there is such a thing. `does`: do it.
    pub(super) fn closes_the_last(&mut self, does: bool) -> bool {
        let is_driving = self.is_driving();
        let (runs, is_stored) = {
            let s = self.playback.state();
            let runs = s.drive.wheel().is_some_and(Wheel::is_running);
            (runs, needs_no_card(&s))
        };
        let studio = self.playback.studio.clone();
        if self.film_card.is_open.get() && !is_driving {
            self.film_card.is_open.set(!does);
        } else if self.sound_open.get() {
            self.sound_open.set(!does);
        } else if is_driving && self.driving.keys_open {
            self.driving.keys_open = !does;
        } else if is_driving && self.driving.stopping {
            self.driving.stopping = !does;
        } else if is_driving && self.is_testing() {
            // Out of the builder: nothing counts there, and it leads back to where somebody has built.
            if does {
                studio.send(DriveStop::of());
            }
        } else if !is_driving && self.shaper.is_open() {
            if does {
                self.shaper_goes_back();
            }
        } else if !is_driving && self.builder.is_open() {
            if does {
                self.builder_goes_back();
            }
        } else if is_stored {
            // Behind the finish there is nothing to pause, also while the car still rolls: as *Stop*, which asks nothing there.
            if does {
                studio.send(DriveStop::of());
            }
        } else if runs {
            if does {
                studio.send(DrivePause {});
            }
        } else if is_driving {
            // It waits, and nothing is lost by leaving that the browser does not ask about.
            return false;
        } else if self.is_editing() {
            if does {
                studio.send(TimelineClose {});
            }
        } else if self.panels.is_some_and(|p| p.list || p.info) {
            if does {
                self.panels = Some(Panels::CLOSED);
            }
        } else {
            return false;
        }
        true
    }

    /// How many times there is something to close. In the builder each step leads to another one: out of a test drive, a block that is being moved, the builder,
    /// and the list below it, which upright is there after each track but a puzzle (`leave_the_builder`). So it is in the block editor, which can lie over the builder. Where that leads
    /// if it does not, only the app knows.
    pub(super) fn closes_one_after_the_other(&mut self) -> usize {
        let is_any = usize::from(self.closes_the_last(false));
        let (is_building, is_shaping) = (self.builder.is_open(), self.shaper.is_open());
        if !is_building && !is_shaping {
            return is_any;
        }
        let is_testing = self.is_driving() && self.is_testing();
        let d = &self.driving;
        let has_card = self.sound_open.get()
            || self.film_card.is_open.get() && !is_testing
            || is_testing && (d.keys_open || d.stopping);
        let has_list = match self.width < Panels::ONE {
            true => !self.builder.is_solving(),
            false => self.panels.is_some_and(|p| p.list || p.info),
        };
        let steps = [
            has_card,
            is_testing,
            self.shaper.has_a_step_back(),
            is_shaping,
            is_building && self.builder.moves_a_block(),
            is_building,
            is_building && has_list && !self.builder.leads_out(),
        ];
        steps.into_iter().filter(|is| *is).count()
    }
}
