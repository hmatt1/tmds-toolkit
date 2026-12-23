//! The keys of views that have moved to the session: which key sends which command. No other file of theirs reads keys.

#![allow(clippy::disallowed_methods)]

use eframe::egui::{self, Key, Modifiers};
use tmds_session::{
    Buttons, Caller, Command, Does, DriveBack, DrivePause, DriveRestart, DriveResume, Driving,
    EditUndo, PlaybackPause, PlaybackPlay, PlaybackStep, Report, Session, Status, Studio, Wheel,
    WhenHidden,
};

use crate::host::pads::{Pad, Pads};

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

/// Steps that the key for it goes back: two seconds.
pub const BACK: i32 = 120;
/// Keys that go down or up in one frame, at most. Nobody has more fingers.
const MOST: usize = 32;

/// The hands of the person who drives: what of the keyboard and of the gamepad is held. It is read at the beginning of a turn, before time
/// goes by, so what is pressed in a frame is driven in that frame.
#[derive(Default)]
pub struct Hands {
    held: Buttons,
    pad: Pad,
    pad_holds: Buttons,
}

impl Hands {
    /// Whether to come again soon although nothing moves: a pad does not say when it is touched.
    pub fn turn(
        &mut self,
        ctx: &egui::Context,
        s: &mut Session,
        pads: &mut Pads,
        seen: Report,
    ) -> bool {
        if s.state().drive.who() != Some(Caller::Person) {
            *self = Self::default();
            return false;
        }
        let pad = pads.read();
        let before = std::mem::replace(&mut self.pad, pad.unwrap_or_default());
        let pad_before = self.pad_holds;
        self.pad_holds = self.pad.buttons(pad_before);
        let is_here = ctx.input(|i| i.focused) && seen.picture.is_some();
        if !is_here || ctx.text_edit_focused() || is_choosing(ctx) {
            self.held = Buttons::NONE;
            s.let_go(!is_here);
            return is_here;
        }

        // Taken away from everybody else, or the arrows would also move from button to button, and Space would press one.
        let mut changes = [None; MOST];
        let mut free = changes.iter_mut();
        let mut down = Buttons::NONE;
        ctx.input_mut(|i| {
            let keys = &s.state().keys;
            i.events.retain(|e| {
                let egui::Event::Key {
                    key,
                    pressed,
                    repeat,
                    modifiers: m,
                    ..
                } = e
                else {
                    return true;
                };
                let Some(does) = keys.does(key.name()) else {
                    return true;
                };
                // Ctrl+W is the browser's.
                if *pressed && (m.ctrl || m.alt || m.command || m.mac_cmd) {
                    return true;
                }
                if !repeat && let Some(free) = free.next() {
                    *free = Some((does, *pressed));
                }
                false
            });
            let held = i.keys_down.iter().filter_map(|k| keys.does(k.name()));
            down = held.filter_map(Does::button).fold(down, |a, b| a | b);
        });
        let holds = down | self.pad_holds;
        for (does, pressed) in changes.into_iter().flatten() {
            match (does.button(), pressed) {
                (Some(b), true) => self.press(s, b),
                // Not while another key for the same thing is held.
                (Some(b), false) if !holds.has(b) => self.release(s, b),
                (None, true) => command(s, does),
                _ => {}
            }
        }
        self.press(s, self.pad_holds.without(pad_before));
        for does in self.pad.commands(&before) {
            command(s, does);
        }
        // What went up while nobody told: no key ever sticks.
        self.release(s, self.held.without(holds));
        match &s.state().drive {
            // What was held before there was a car counts from the beginning.
            Driving::At(w) if !w.has_begun() => self.press(s, holds.without(self.held)),
            Driving::At(_) => {}
            _ => self.held = Buttons::NONE,
        }
        pads.need_watching(pad)
    }

    fn press(&mut self, s: &mut Session, b: Buttons) {
        if b != Buttons::NONE {
            s.press(b);
            self.held = self.held | b;
        }
    }

    fn release(&mut self, s: &mut Session, b: Buttons) {
        if b != Buttons::NONE {
            s.release(b);
            self.held = self.held.without(b);
        }
    }
}

/// What a key does that is no button of the console.
fn command(s: &mut Session, does: Does) {
    let status = {
        let wheel = s.state().drive.wheel().filter(|w| w.has_begun());
        wheel.map(|w| (w.status(), w.refused().is_some()))
    };
    let Some((status, refused)) = status else {
        return;
    };
    let mut run = |c: Command| {
        if let Err(e) = s.run(Caller::Person, c) {
            log::warn!("a driving key did nothing: {e}");
        }
    };
    match (does, status) {
        (Does::Pause, Status::Driving) => run(DrivePause {}.into()),
        (Does::Pause, Status::Paused) if !refused => run(DriveResume {}.into()),
        (Does::Restart, _) => run(DriveRestart::of().into()),
        (Does::Back, _) => back().into_iter().for_each(run),
        _ => {}
    }
}

/// Goes back two seconds and waits there: nobody is ready for what comes the moment they have pressed that.
pub fn back() -> [Command; 2] {
    [DrivePause {}.into(), DriveBack { steps: BACK }.into()]
}

/// Whether the drive waits for the person.
pub fn is_waiting(w: &Wheel) -> bool {
    w.has_begun() && w.status() == Status::Paused
}

fn choosing_id() -> egui::Id {
    egui::Id::unique("a key is being chosen")
}

/// The next key is not for driving, but for the list of keys. To be called in every pass in which that is so.
fn choose(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(choosing_id(), pass));
}

fn is_choosing(ctx: &egui::Context) -> bool {
    let last = ctx.data(|d| d.get_temp::<u64>(choosing_id()));
    last.is_some_and(|last| ctx.cumulative_pass_nr() <= last + 1)
}

/// A key that somebody was asked to press.
pub enum Chosen {
    NotYet,
    Key(String),
    /// Escape: it stays as it was.
    Never,
}

pub fn chosen(ctx: &egui::Context) -> Chosen {
    let mut key = None;
    ctx.input_mut(|i| {
        i.events.retain(|e| match e {
            egui::Event::Key {
                key: k,
                pressed: true,
                repeat: false,
                ..
            } => {
                key = key.or(Some(*k));
                false
            }
            _ => true,
        });
    });
    match key {
        Some(Key::Escape) => Chosen::Never,
        Some(k) => Chosen::Key(k.name().to_owned()),
        None => {
            choose(ctx);
            Chosen::NotYet
        }
    }
}

/// What a key is called on the screen.
pub fn label(key: &str) -> String {
    match key {
        "Up" | "Down" | "Left" | "Right" => format!("{key} arrow"),
        "Escape" => "Esc".into(),
        _ => key.to_owned(),
    }
}
