//! What is heard while somebody builds: the one place in the builder that has to do with sound (`docs/studio/sound.md`, *While somebody builds*).
//!
//! **For the merge with `music`:** the sounds themselves are there. Each function here says which call it is to make; nothing else in the builder changes,
//! but for the *Sound* button in `bars.rs`.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;

use super::TracksView;

/// What somebody has done, as the game's editor tells it apart. With `music` this is `BuildSound`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    /// Also for undo and redo, as in the game.
    Place,
    Delete,
    Rotate,
    NotPossible,
}

impl TracksView {
    /// Once for each thing that somebody has done, before [`TracksView::builder_heard`] of the same frame.
    pub(super) fn cue(&mut self, cue: Cue) {
        // With `music`: `self.sound.play(cue)`.
        self.builder.cues.push(cue);
    }

    /// In every frame in which the builder is shown and nobody drives.
    pub(super) fn builder_heard(&mut self, _: &egui::Context) {
        // With `music`: `self.builder_sound_turn(ctx, env)`, and no `cues` any more.
        #[cfg(test)]
        self.builder.heard.extend(&self.builder.cues);
        self.builder.cues.clear();
    }

    /// Once, before the race of a test drive is shown.
    pub(super) fn trial_begins_heard(&mut self) {
        // With `music`: `self.sound.test_drive()`.
    }

    /// Back to building.
    pub(super) fn trial_ends_heard(&mut self) {
        // With `music`: nothing. The next turn of the builder does it.
        self.sound.hide();
    }

    /// Nobody builds any more.
    pub(super) fn nobody_builds_heard(&mut self) {
        // With `music`: `self.sound.over()`.
        self.sound.hide();
    }
}
