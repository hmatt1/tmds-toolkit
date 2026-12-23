//! The keys of views that have moved to the session: which key sends which command. No other file of theirs reads keys.

#![allow(clippy::disallowed_methods)]

use eframe::egui::{self, Key, Modifiers};
use tmds_session::{EditUndo, PlaybackPause, PlaybackPlay, PlaybackStep, Studio, WhenHidden};

/// A step of the arrow keys with Shift: about a second.
const LONG_STEP: i32 = 60;

/// A race's: Space plays and pauses, comma and full stop go one moment back and on. So do the arrow keys, unless the picture has the
/// keyboard, where they move the camera. Not while a text field, a button or a list has the keyboard: Space and the arrows are theirs.
/// Ctrl+Z (Cmd+Z) undoes; only a text field has that for itself.
pub fn race(ctx: &egui::Context, studio: &Studio, timeline: egui::Id, picture: Option<egui::Id>) {
    if ctx.text_edit_focused() {
        return;
    }
    for _ in 0..undo_presses(ctx) {
        studio.send(EditUndo {});
    }
    let focused = ctx.memory(|m| m.focused());
    if focused.is_some_and(|f| f != timeline && Some(f) != picture) {
        return;
    }
    let arrows = focused.is_none() || focused == Some(timeline);
    let (space, steps) = ctx.input_mut(|i| {
        let mut count = |m, k| i.count_and_consume_key(m, k) as i32;
        let mut steps = count(Modifiers::NONE, Key::Period) - count(Modifiers::NONE, Key::Comma);
        if arrows {
            let long =
                count(Modifiers::SHIFT, Key::ArrowRight) - count(Modifiers::SHIFT, Key::ArrowLeft);
            steps += long * LONG_STEP;
            steps +=
                count(Modifiers::NONE, Key::ArrowRight) - count(Modifiers::NONE, Key::ArrowLeft);
        }
        // Once per press: a key that is held repeats, and the race would start and stop all the time.
        let mut presses = 0;
        i.events.retain(|e| match e {
            egui::Event::Key {
                key: Key::Space,
                pressed: true,
                repeat,
                modifiers,
                ..
            } if modifiers.is_none() => {
                presses += u32::from(!repeat);
                false
            }
            _ => true,
        });
        (presses, steps)
    });
    if space % 2 == 1 {
        let (playing, anyone) = {
            let s = studio.read();
            (s.stage.transport.playing, s.focus().is_some())
        };
        if playing {
            studio.send(PlaybackPause {});
        } else if anyone {
            studio.send(play());
        }
    }
    if steps != 0 {
        studio.send(PlaybackStep { steps });
    }
}

/// How often Ctrl+Z was pressed, and nothing else with it: AltGr is Ctrl+Alt, and Ctrl+Shift+Z is redo. That does not exist yet, but it
/// must not undo, and nobody else gets it either.
fn undo_presses(ctx: &egui::Context) -> usize {
    let redo = Modifiers::COMMAND | Modifiers::SHIFT;
    let mut presses = 0;
    ctx.input_mut(|i| {
        i.events.retain(|e| match e {
            egui::Event::Key {
                key: Key::Z,
                pressed: true,
                modifiers,
                ..
            } => {
                let undo = modifiers.matches_exact(Modifiers::COMMAND);
                presses += usize::from(undo);
                !undo && !modifiers.matches_exact(redo)
            }
            _ => true,
        });
    });
    presses
}

/// How the person at the app plays: the race waits while they cannot see it, and the camera goes behind the car.
pub fn play() -> PlaybackPlay {
    PlaybackPlay {
        when_hidden: WhenHidden::Wait,
        go_behind: true,
    }
}
