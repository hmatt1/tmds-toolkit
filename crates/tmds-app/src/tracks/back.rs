//! What a phone's "back" does in a race (`docs/studio/touch.md`, `back_web.rs`). Whatever opens over the rest has to be known here.

use tmds_session::{DrivePause, TimelineClose, Wheel};

use super::TracksView;
use crate::viewers::Panels;

impl TracksView {
    /// The last thing that has opened, which a phone's "back" closes; a race that runs is paused. Whether there is such a thing. `does`: do it.
    pub(super) fn closes_the_last(&mut self, does: bool) -> bool {
        let is_driving = self.is_driving();
        let runs = {
            let s = self.playback.state();
            s.drive.wheel().is_some_and(Wheel::is_running)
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
}
