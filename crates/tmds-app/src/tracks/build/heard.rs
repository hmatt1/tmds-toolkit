//! What is heard while somebody builds: the one place in the builder that has to do with sound (`docs/studio/sound.md`, *While somebody builds*).

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
/// What somebody has done, as the game's editor tells it apart. *Place* is also for undo and redo, as there.
pub use tmds_session::heard::BuildSound as Cue;

use super::TracksView;

impl TracksView {
    /// Once for each thing that somebody has done, before [`TracksView::builder_heard`] of the same frame.
    pub(super) fn cue(&mut self, cue: Cue) {
        #[cfg(test)]
        self.builder.heard.push(cue);
        self.sound.play(cue);
    }

    /// In every frame in which the builder is shown and nobody drives. After a test drive this goes on by itself: nobody has to tell the sound of its end.
    pub(super) fn builder_heard(&mut self, ctx: &egui::Context) {
        if let Some(env) = self.builder.work.as_ref().map(super::Work::env) {
            self.builder_sound_turn(ctx, env);
        }
    }

    /// Once, before the race of a test drive is shown.
    pub(super) fn trial_begins_heard(&mut self) {
        self.sound.test_drive();
    }

    /// Nobody builds any more, nor drives there.
    pub(super) fn nobody_builds_heard(&mut self) {
        self.sound.over();
        self.sound_open.set(false);
    }

    /// The card behind the arrow beside *Sound*. Escape closes it before it does anything else.
    pub(super) fn builder_sound_card(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        if self.sound_open.get() {
            self.sound_card(ui, rect);
        } else {
            self.sound_trouble(ui, rect);
        }
    }
}
