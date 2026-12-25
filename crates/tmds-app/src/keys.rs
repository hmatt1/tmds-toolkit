//! The keys of views that have moved to the session: which key sends which command. No other file of theirs reads keys.

#![allow(clippy::disallowed_methods)]

use eframe::egui::{self, Key, Modifiers};
use tmds_session::build::TrackRef;
use tmds_session::own_blocks::BlockRef;
use tmds_session::{
    BuildOpen, Buttons, Caller, CameraChoose, Command, Does, DriveBack, DriveHold, DrivePause,
    DriveRestart, DriveResume, DriveStart, Driving, EditRedo, EditUndo, OwnOpen, PhysicsStep,
    PlaybackPause, PlaybackPlay, PlaybackStep, Report, Session, Status, Studio, Wheel, WhenHidden,
    WhichCar,
};

use crate::host::pads::{Pad, Pads};
use crate::touch;

/// A step of the arrow keys with Shift: about a second.
const LONG_STEP: i32 = 60;

/// A race's: Space plays and pauses, comma and full stop go one moment back and on. So do the arrow keys, unless the picture has the
/// keyboard, where they move the camera. Not while a text field, a button or a list has the keyboard: Space and the arrows are theirs.
/// Ctrl+Z (Cmd+Z) undoes, and Ctrl+Y or Ctrl+Shift+Z does it again; only a text field has those for itself.
///
/// The key for a restart begins a drive, if `may_drive`: whatever has the keyboard, but for a text field.
pub fn race(
    ctx: &egui::Context,
    studio: &Studio,
    timeline: egui::Id,
    picture: Option<egui::Id>,
    may_drive: bool,
) {
    if ctx.text_edit_focused() {
        return;
    }
    if wants_to_drive(ctx, studio, may_drive) {
        ctx.data_mut(|d| d.insert_temp(begun_id(), true));
        let short = {
            let s = studio.read();
            // The first time on a track there is something to look at.
            s.wants_short_countdown() && s.has_tried_here()
        };
        studio.send(DriveStart {
            short,
            ..DriveStart::of()
        });
        return;
    }
    for undoes in undo_presses(ctx) {
        if undoes {
            studio.send(undo(studio));
        } else {
            studio.send(EditRedo {});
        }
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

fn begun_id() -> egui::Id {
    egui::Id::unique("a drive was begun by a key")
}

fn asks_id() -> egui::Id {
    egui::Id::unique("something waits for an answer")
}

/// A card or a question is there, and whoever has it open means that: the key for a restart begins no drive under it. To be called in every pass in which it
/// is seen.
pub fn waits_for_an_answer(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(asks_id(), pass));
}

/// Whether one is there now.
pub fn is_asked(ctx: &egui::Context) -> bool {
    let last = ctx.data(|d| d.get_temp::<u64>(asks_id()));
    last.is_some_and(|last| ctx.cumulative_pass_nr() <= last + 1)
}

/// Whether the key for a restart was pressed. Not one that a card, a list or the browser wants for itself.
fn wants_to_drive(ctx: &egui::Context, studio: &Studio, may: bool) -> bool {
    if !may || is_asked(ctx) || egui::Popup::is_any_open(ctx) {
        return false;
    }
    let s = studio.read();
    let mut is_pressed = false;
    ctx.input_mut(|i| {
        i.events.retain(|e| match e {
            egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                repeat: false,
                modifiers: m,
            } if !(m.ctrl || m.alt || m.command || m.mac_cmd)
                && does(&s.keys, *key, *physical_key) == Some(Does::Restart) =>
            {
                is_pressed = true;
                false
            }
            _ => true,
        });
    });
    is_pressed
}

/// What a key does in the editor of a run, besides those of [`race`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorKey {
    Delete,
    Copy,
    Cut,
    /// With what is in the clipboard.
    Paste(String),
    /// Everything is chosen, or nothing.
    All,
    Nothing,
}

/// The editor's keys: Delete, Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+A, Escape. Not while a text field, a button or a list has the keyboard.
pub fn editor(
    ctx: &egui::Context,
    timeline: egui::Id,
    picture: Option<egui::Id>,
) -> Vec<EditorKey> {
    let focused = ctx.memory(|m| m.focused());
    let elsewhere = focused.is_some_and(|f| f != timeline && Some(f) != picture);
    let is_free = !ctx.text_edit_focused() && !elsewhere;
    // A field that gives up the keyboard in this frame does so for a key that is still its own: Escape leaves what was there.
    let of_last_frame = egui::Id::unique("editor_keys_were_free");
    let was_free = ctx.data_mut(|d| {
        let was = d.get_temp::<bool>(of_last_frame).unwrap_or(true);
        d.insert_temp(of_last_frame, is_free);
        was
    });
    if !is_free || !was_free {
        return Vec::new();
    }
    let mut keys = Vec::new();
    ctx.input_mut(|i| {
        i.events.retain(|e| {
            let key = match e {
                egui::Event::Copy => EditorKey::Copy,
                egui::Event::Cut => EditorKey::Cut,
                egui::Event::Paste(text) => EditorKey::Paste(text.clone()),
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers: m,
                    ..
                } => match key {
                    Key::Delete | Key::Backspace if m.is_none() => EditorKey::Delete,
                    Key::Escape if m.is_none() => EditorKey::Nothing,
                    Key::A if m.matches_exact(Modifiers::COMMAND) => EditorKey::All,
                    _ => return true,
                },
                _ => return true,
            };
            keys.push(key);
            false
        });
    });
    keys
}

/// What undoes the last step. If that was in a track that is built here and nobody sees it, the track is opened first, and the next press undoes it. The same
/// for a block that is changed here.
pub fn undo(studio: &Studio) -> Command {
    let unseen = studio.block_of_last_step();
    if let Some(n) = unseen.filter(|n| studio.read().building.blocks.open() != Some(*n)) {
        return OwnOpen::of(BlockRef::Number(n)).into();
    }
    let unseen = studio.track_of_last_step();
    let unseen = unseen.filter(|n| studio.read().building.open() != Some(*n));
    match unseen {
        Some(n) => BuildOpen::of(TrackRef::Number(n)).into(),
        None => EditUndo {}.into(),
    }
}

/// What a key does where somebody builds a track, besides undo and redo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuilderKey {
    /// R, and with Shift the other way round.
    Turn {
        back: bool,
    },
    Higher,
    Lower,
    TakeAway,
    /// Nothing in the hand.
    Nothing,
    NextEnd,
    FromAbove,
    ShowAll,
    /// Space, for whoever builds without a mouse.
    Put,
    /// Enter.
    TestDrive,
    /// The same with Shift.
    FromHere,
    /// Ctrl+Z while a block is being moved.
    LetGo,
}

/// Whether any key is down, whatever it was pressed for.
pub fn is_any_down(ctx: &egui::Context) -> bool {
    ctx.input(|i| !i.keys_down.is_empty())
}

/// The builder's keys. Not while a text field, a button or a list has the keyboard.
///
/// `moves`: a block that stands there is in the hand. Ctrl+Z lets go of that first.
pub fn builder(
    ctx: &egui::Context,
    studio: &Studio,
    picture: egui::Id,
    mut moves: bool,
) -> Vec<BuilderKey> {
    if ctx.text_edit_focused() {
        return Vec::new();
    }
    let mut keys = Vec::new();
    // Only what was done to this track: nothing happens where nobody sees it.
    for undoes in undo_presses(ctx) {
        if undoes && std::mem::take(&mut moves) {
            keys.push(BuilderKey::LetGo);
            continue;
        }
        let (can_undo, can_redo) = {
            let s = studio.read();
            (s.building.can_undo(), s.building.can_redo())
        };
        if undoes && can_undo {
            studio.send(EditUndo {});
        } else if !undoes && can_redo {
            studio.send(EditRedo {});
        }
    }
    let focused = ctx.memory(|m| m.focused());
    if focused.is_some_and(|f| f != picture) || egui::Popup::is_any_open(ctx) {
        return keys;
    }
    ctx.input_mut(|i| {
        i.events.retain(|e| {
            let egui::Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers: m,
                ..
            } = e
            else {
                return true;
            };
            if *key == Key::R && (m.is_none() || m.shift_only()) {
                keys.push(BuilderKey::Turn { back: m.shift });
                return false;
            }
            if *key == Key::Enter && m.shift_only() {
                if !repeat {
                    keys.push(BuilderKey::FromHere);
                }
                return false;
            }
            if !m.is_none() {
                return true;
            }
            let does = match key {
                Key::PageUp => BuilderKey::Higher,
                Key::PageDown => BuilderKey::Lower,
                Key::Delete | Key::Backspace => BuilderKey::TakeAway,
                Key::Escape => BuilderKey::Nothing,
                Key::N => BuilderKey::NextEnd,
                Key::T => BuilderKey::FromAbove,
                Key::F => BuilderKey::ShowAll,
                Key::Space => BuilderKey::Put,
                Key::Enter => BuilderKey::TestDrive,
                _ => return true,
            };
            // Held down, only the height goes on. Others may be down still from the way into a test drive, or out of it.
            if !repeat || matches!(does, BuilderKey::Higher | BuilderKey::Lower) {
                keys.push(does);
            }
            false
        });
    });
    keys
}

/// What a key does where somebody changes a block, besides undo and redo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaperKey {
    /// Page up. `small`: with Shift.
    Higher {
        small: bool,
    },
    Lower {
        small: bool,
    },
    /// No point is chosen.
    Nothing,
    FromAbove,
    ShowAll,
    /// Enter.
    TestDrive,
    /// 1, 2, 3: with which of the trial cars, counted from 0.
    Speed(usize),
}

/// The keys of the block editor. Not while a text field, a button or a list has the keyboard.
pub fn shaper(ctx: &egui::Context, studio: &Studio, picture: egui::Id) -> Vec<ShaperKey> {
    if ctx.text_edit_focused() {
        return Vec::new();
    }
    for undoes in undo_presses(ctx) {
        let (can_undo, can_redo) = {
            let s = studio.read();
            let b = &s.building.blocks;
            (b.can_undo(), b.can_redo())
        };
        if undoes && can_undo {
            studio.send(EditUndo {});
        } else if !undoes && can_redo {
            studio.send(EditRedo {});
        }
    }
    let focused = ctx.memory(|m| m.focused());
    if focused.is_some_and(|f| f != picture) || egui::Popup::is_any_open(ctx) {
        return Vec::new();
    }
    let mut keys: Vec<ShaperKey> = speed(ctx).map(ShaperKey::Speed).into_iter().collect();
    ctx.input_mut(|i| {
        i.events.retain(|e| {
            let egui::Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers: m,
                ..
            } = e
            else {
                return true;
            };
            let small = m.shift_only();
            let does = match key {
                Key::PageUp if small || m.is_none() => ShaperKey::Higher { small },
                Key::PageDown if small || m.is_none() => ShaperKey::Lower { small },
                _ if !m.is_none() => return true,
                Key::Escape => ShaperKey::Nothing,
                Key::T => ShaperKey::FromAbove,
                Key::F => ShaperKey::ShowAll,
                Key::Enter => ShaperKey::TestDrive,
                _ => return true,
            };
            let goes_on = matches!(does, ShaperKey::Higher { .. } | ShaperKey::Lower { .. });
            if !repeat || goes_on {
                keys.push(does);
            }
            false
        });
    });
    keys
}

/// 1, 2 or 3, counted from 0: how fast somebody comes to the block that they change.
pub fn speed(ctx: &egui::Context) -> Option<usize> {
    let mut found = None;
    ctx.input_mut(|i| {
        for (n, key) in [Key::Num1, Key::Num2, Key::Num3].into_iter().enumerate() {
            if i.consume_key(Modifiers::NONE, key) {
                found = Some(n);
            }
        }
    });
    found
}

/// Undo (`true`) and doing again, in the order they were pressed: Ctrl+Z, and Ctrl+Y or Ctrl+Shift+Z. AltGr is Ctrl+Alt, and writes a letter.
fn undo_presses(ctx: &egui::Context) -> Vec<bool> {
    let with_shift = Modifiers::COMMAND | Modifiers::SHIFT;
    let mut presses = Vec::new();
    ctx.input_mut(|i| {
        i.events.retain(|e| {
            let egui::Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers: m,
                ..
            } = e
            else {
                return true;
            };
            let undo = match key {
                Key::Z if m.matches_exact(Modifiers::COMMAND) => true,
                Key::Z if m.matches_exact(with_shift) => false,
                Key::Y if m.matches_exact(Modifiers::COMMAND) => false,
                _ => return true,
            };
            // Held down, it is one step, not all of them.
            if !repeat {
                presses.push(undo);
            }
            false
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
/// The buttons of a pad that count as soon as the race goes on, if they are still held.
const PEDALS_AND_WHEEL: Buttons =
    Buttons(Buttons::ACCELERATE.0 | Buttons::BRAKE.0 | Buttons::LEFT.0 | Buttons::RIGHT.0);

/// Which finger it is, for as long as it is down.
pub type Finger = (egui::TouchDeviceId, egui::TouchId);

/// What a finger has done.
#[derive(Clone, Copy, Debug)]
pub struct Touch {
    pub finger: Finger,
    pub phase: egui::TouchPhase,
    pub pos: egui::Pos2,
}

/// What fingers have done since the last turn, in order.
#[cfg(target_arch = "wasm32")]
fn touches(_ctx: &egui::Context) -> Vec<Touch> {
    crate::touch_web::take()
}

#[cfg(not(target_arch = "wasm32"))]
fn touches(ctx: &egui::Context) -> Vec<Touch> {
    ctx.input(|i| {
        let all = i.raw.events.iter().filter_map(|e| match e {
            egui::Event::Touch {
                device_id,
                id,
                phase,
                pos,
                ..
            } => Some(Touch {
                finger: (*device_id, *id),
                phase: *phase,
                pos: *pos,
            }),
            _ => None,
        });
        all.collect()
    })
}

/// Whether the page was hidden since the last turn. In a browser nothing runs meanwhile, and afterwards everything looks as before.
fn was_hidden() -> bool {
    #[cfg(target_arch = "wasm32")]
    return crate::touch_web::was_hidden();
    #[cfg(not(target_arch = "wasm32"))]
    false
}

/// Where the mouse was pressed in this turn, and when it is.
pub fn mouse_down(ctx: &egui::Context) -> (Option<egui::Pos2>, f64) {
    ctx.input(|i| {
        let at = i.raw.events.iter().find_map(|e| match e {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                ..
            } => Some(*pos),
            _ => None,
        });
        (at, i.time)
    })
}

/// Whether the window has the keyboard, and whether it can be seen, as far as the system tells.
fn is_in_front(ctx: &egui::Context) -> [bool; 2] {
    ctx.input(|i| [i.focused, i.viewport().visible() != Some(false)])
}

/// The hands of the person who drives: what of the keyboard, of the gamepad and of the fields for the thumbs is held. It is read at the
/// beginning of a turn, before time goes by, so what is pressed in a frame is driven in that frame.
#[derive(Default)]
pub struct Hands {
    /// The keys that are down and were pressed for driving, by the names that egui gives them, and what they do.
    down: Vec<(Key, Does)>,
    /// Keys that are still down but were pressed for something else: they count when they are pressed anew.
    ignored: Vec<Key>,
    pad: Option<Pad>,
    pad_holds: Buttons,
    /// This drive has been driven with a pad.
    pad_drives: bool,
    /// Somebody drives, or is about to.
    are_on: bool,
    fingers: touch::Fingers,
}

/// What a key does. It goes by its place on the keyboard, if the system tells; a key without a letter also by what it means, since a number pad
/// can have arrows.
fn does(keys: &tmds_session::Keys, key: Key, place: Option<Key>) -> Option<Does> {
    let by_place = keys.does(place.unwrap_or(key).name());
    by_place.or_else(|| {
        let has_meaning = key.name().len() > 1;
        has_meaning.then(|| keys.does(key.name())).flatten()
    })
}

/// The keys for the pedals and the steering that are down already. The system only tells the places of keys as they go down, so they are known by what is
/// printed on them.
fn held_pedals(ctx: &egui::Context, keys: &tmds_session::Keys) -> Vec<(Key, Does)> {
    let known = ctx.data(|d| d.get_temp::<Printed>(printed_id()));
    let place = |key: Key| {
        let mut known = known.iter().flat_map(|k| k.iter());
        let place = known.find(|(_, letter)| **letter == key.name());
        place.and_then(|(place, _)| Key::from_name(place))
    };
    ctx.input(|i| {
        let all = i.keys_down.iter().filter_map(|k| {
            let d = does(keys, *k, place(*k))?;
            let is_held = d.button().is_some_and(|b| PEDALS_AND_WHEEL.has(b));
            is_held.then_some((*k, d))
        });
        all.collect()
    })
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
        let touches = touches(ctx);
        let was_hidden = was_hidden();
        touch::notice(ctx, &touches);
        if s.state().drive.who() != Some(Caller::Person) {
            self.fingers.forget(ctx);
            *self = Self::default();
            return false;
        }
        if !std::mem::replace(&mut self.are_on, true)
            && ctx
                .data_mut(|d| d.remove_temp::<bool>(begun_id()))
                .is_some()
        {
            // Whoever holds the gas and presses the key that begins a drive means the gas.
            self.down = held_pedals(ctx, &s.state().keys);
        }
        if was_hidden {
            self.fingers.forget(ctx);
        }
        let touched = self.fingers.turn(ctx, &touches, is_in_front(ctx));
        let pad = pads.read();
        let before = std::mem::replace(&mut self.pad, pad);
        if pad.is_none() && is_with_pad(ctx) {
            // It is gone, and so are the names of its buttons.
            ctx.data_mut(|d| d.insert_temp(pad_id(), false));
        }
        let pad_before = self.pad_holds;
        self.pad_holds = pad.unwrap_or_default().buttons(pad_before);
        let is_here =
            (ctx.input(|i| i.focused) || touched.is_here) && seen.picture.is_some() && !was_hidden;
        if !is_here || ctx.text_edit_focused() || is_choosing(ctx) {
            self.down.clear();
            self.ignored.clear();
            ctx.input(|i| self.ignored.extend(&i.keys_down));
            s.let_go(!is_here);
            return is_here;
        }

        let closes = closes_with_escape(ctx);
        // Taken away from everybody else, or the arrows would also move from button to button, and Space would press one.
        let mut changes = [None; MOST];
        let mut free = changes.iter_mut();
        ctx.input_mut(|i| {
            let keys = &s.state().keys;
            i.events.retain(|e| {
                let egui::Event::Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    modifiers: m,
                } = e
                else {
                    return true;
                };
                if !pressed {
                    self.ignored.retain(|k| k != key);
                    let Some(at) = self.down.iter().position(|(k, _)| k == key) else {
                        return true;
                    };
                    let (_, does) = self.down.swap_remove(at);
                    if let Some(free) = free.next() {
                        *free = Some((does, false));
                    }
                    return false;
                }
                if *key == Key::Escape && closes {
                    return true;
                }
                let Some(does) = does(keys, *key, *physical_key) else {
                    return true;
                };
                // Ctrl+W is the browser's.
                if m.ctrl || m.alt || m.command || m.mac_cmd {
                    return true;
                }
                let is_new = !repeat && !self.ignored.contains(key);
                if is_new && let Some(free) = free.next() {
                    self.down.push((*key, does));
                    *free = Some((does, true));
                }
                false
            });
            // What went up while nobody told: no key ever sticks.
            self.down.retain(|(k, _)| i.keys_down.contains(k));
            self.ignored.retain(|k| i.keys_down.contains(k));
        });
        let down = self.down.iter().filter_map(|(_, d)| d.button());
        let holds = down.fold(self.pad_holds | touched.holds, |a, b| a | b);
        for (does, pressed) in changes.iter().copied().flatten() {
            match (does.button(), pressed) {
                (Some(b), true) => s.press(b),
                // Not while another key for the same thing is held.
                (Some(b), false) if !holds.has(b) => s.release(b),
                (None, true) => command(s, does),
                _ => {}
            }
        }
        press(s, self.pad_holds.without(pad_before));
        press(s, touched.pressed);
        touched.does.iter().for_each(|d| command(s, *d));
        self.pad_drives |= self.pad_holds != Buttons::NONE;
        let on_pad = self.pad_holds.without(pad_before) != Buttons::NONE
            || pad.is_some_and(|p| p.commands(&before.unwrap_or_default()).next().is_some());
        if on_pad {
            ctx.data_mut(|d| d.insert_temp(pad_id(), true));
            touch::set_used(ctx, false);
        } else if changes.iter().flatten().any(|(_, pressed)| *pressed) {
            ctx.data_mut(|d| d.insert_temp(pad_id(), false));
            touch::set_used(ctx, false);
        }
        match (&pad, before) {
            (Some(now), before) => {
                for does in now.commands(&before.unwrap_or_default()) {
                    command(s, does);
                }
            }
            // It has been unplugged, or its battery is empty.
            (None, Some(_)) if self.pad_drives => {
                self.pad_drives = false;
                pause(s);
            }
            _ => {}
        }
        let (held, has_begun, runs) = match &s.state().drive {
            Driving::At(w) => (w.held(), w.has_begun(), w.is_running()),
            _ => return pads.need_watching(pad),
        };
        release(s, held.without(holds));
        if !has_begun {
            // What was held before there was a car counts from the beginning.
            press(s, holds.without(held));
        } else if runs {
            // A trigger that has been held all the while, also when everything else was let go.
            let pedals = Buttons((self.pad_holds | touched.holds).0 & PEDALS_AND_WHEEL.0);
            press(s, pedals.without(held));
        }
        pads.need_watching(pad)
    }
}

fn press(s: &mut Session, b: Buttons) {
    if b != Buttons::NONE {
        s.press(b);
    }
}

fn release(s: &mut Session, b: Buttons) {
    if b != Buttons::NONE {
        s.release(b);
    }
}

/// Holds the race if it goes on: whoever has lost their pad cannot drive. Never the other way round, as the key for it does.
fn pause(s: &mut Session) {
    let wheel = s.state().drive.wheel();
    let runs = wheel.is_some_and(|w| w.has_begun() && w.status() == Status::Driving);
    if runs && let Err(e) = s.run(Caller::Person, DrivePause {}.into()) {
        log::warn!("the race did not stop: {e}");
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
    let can_change = s.state().can_change_camera();
    let looks_back = looks_back(s.state());
    let is_short = s.state().wants_short_countdown();
    let mut run = |c: Command| {
        if let Err(e) = s.run(Caller::Person, c) {
            log::warn!("a driving key did nothing: {e}");
        }
    };
    match (does, status) {
        (Does::Pause, Status::Driving) => run(DrivePause {}.into()),
        (Does::Pause, Status::Paused) if !refused => run(DriveResume {}.into()),
        (Does::Restart, _) => again(is_short).into_iter().for_each(run),
        (Does::Back, _) => back(looks_back).into_iter().for_each(run),
        // As in the game, not in a loop, where the camera is on board anyway, nor when it stands still after the finish.
        (Does::Camera, _) if can_change => run(next_camera().into()),
        _ => {}
    }
}

/// What the game's SELECT does.
fn next_camera() -> CameraChoose {
    CameraChoose {
        camera: Some(WhichCar::Next),
        ..CameraChoose::of()
    }
}

/// From the countdown, which runs at once whatever was before. `short`: from its last second, as [`tmds_session::State::wants_short_countdown`] has it.
pub fn again(short: bool) -> [Command; 2] {
    let restart = DriveRestart {
        short,
        ..DriveRestart::of()
    };
    [restart.into(), DriveResume {}.into()]
}

/// What goes on after a pause.
pub const GOES_ON: &str = "Steer, accelerate or brake to go on.";

/// Goes back two seconds and waits there: nobody is ready for what comes the moment they have pressed that. Whoever looks back in the physics lab only looks
/// further back: the drive stays whole.
pub fn back(looks_back: bool) -> [Command; 2] {
    let back = if looks_back {
        PhysicsStep { steps: -BACK }.into()
    } else {
        DriveBack { steps: BACK }.into()
    };
    [DrivePause {}.into(), back]
}

pub fn looks_back(s: &tmds_session::State) -> bool {
    let wheel = s.drive.wheel();
    wheel.is_some_and(|w| w.looks_back().is_some())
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

fn card_id() -> egui::Id {
    egui::Id::unique("a card lies over the race")
}

/// A card lies over the race of whoever drives: Escape closes it and does nothing else. To be called at the end of every pass in which that is so.
pub fn card_is_open(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(card_id(), pass));
}

/// Whether Escape is for a list or a card, not for driving.
fn closes_with_escape(ctx: &egui::Context) -> bool {
    let last = ctx.data(|d| d.get_temp::<u64>(card_id()));
    let has_card = last.is_some_and(|last| ctx.cumulative_pass_nr() <= last + 1);
    has_card || egui::Popup::is_any_open(ctx)
}

/// Escape was pressed for the card that lies over the race. An open list comes first, and closes by itself. To be called before anything is drawn.
pub fn leaves_card(ctx: &egui::Context) -> bool {
    let list_is_open = egui::Popup::is_any_open(ctx);
    !list_is_open && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
}

/// A key that somebody was asked to press.
pub enum Chosen {
    NotYet,
    /// The name of its place.
    Key(String),
    /// Ctrl and the like: nobody could drive with those.
    System,
    /// Escape: it stays as it was.
    Never,
}

pub fn chosen(ctx: &egui::Context) -> Chosen {
    let mut key = None;
    ctx.input_mut(|i| {
        i.events.retain(|e| match e {
            egui::Event::Key {
                key: k,
                physical_key,
                pressed: true,
                repeat: false,
                ..
            } => {
                key = key.or(Some((*k, *physical_key)));
                false
            }
            _ => true,
        });
    });
    let Some((key, place)) = key else {
        choose(ctx);
        return Chosen::NotYet;
    };
    let name = place.unwrap_or(key).name();
    if key == Key::Escape {
        Chosen::Never
    } else if tmds_session::is_modifier(name) {
        choose(ctx);
        Chosen::System
    } else {
        learn(ctx, key, place);
        Chosen::Key(name.to_owned())
    }
}

/// What is printed on keys that are elsewhere than on an American keyboard, by the names of their places. Nobody tells before one is pressed.
type Printed = std::sync::Arc<std::collections::BTreeMap<&'static str, &'static str>>;

fn printed_id() -> egui::Id {
    egui::Id::unique("what is printed on keys")
}

fn learn(ctx: &egui::Context, key: Key, place: Option<Key>) {
    let Some(place) = place.filter(|p| p.name().len() == 1) else {
        return;
    };
    ctx.data_mut(|d| {
        let known = d.get_temp_mut_or_default::<Printed>(printed_id());
        if known.get(place.name()) != Some(&key.name()) {
            std::sync::Arc::make_mut(known).insert(place.name(), key.name());
        }
    });
}

/// What is known of the letters on this keyboard that are elsewhere than on an American one: for the keys that are used for driving.
pub fn printed(
    ctx: &egui::Context,
    keys: &tmds_session::Keys,
) -> std::collections::BTreeMap<String, String> {
    let known = ctx.data(|d| d.get_temp::<Printed>(printed_id()));
    let known = known.into_iter().flat_map(|k| (*k).clone());
    known
        .filter(|(place, letter)| place != letter && keys.does(place).is_some())
        .map(|(place, letter)| (place.to_owned(), letter.to_owned()))
        .collect()
}

/// The same from another time. What has been pressed since counts more. Only letters and digits: anything else is no key of ours.
pub fn remember_printed<'a>(ctx: &egui::Context, all: impl Iterator<Item = (&'a str, &'a str)>) {
    let key = |name: &str| {
        let key = Key::from_name(name).filter(|k| k.name().len() == 1);
        key.map(Key::name)
    };
    for (place, letter) in all.filter_map(|(p, l)| Some((key(p)?, key(l)?))) {
        ctx.data_mut(|d| {
            let known = d.get_temp_mut_or_default::<Printed>(printed_id());
            if !known.contains_key(place) {
                std::sync::Arc::make_mut(known).insert(place, letter);
            }
        });
    }
}

/// Learns from every key that is pressed.
pub fn learn_all(ctx: &egui::Context) {
    let mut pressed = [None; 4];
    let mut free = pressed.iter_mut();
    ctx.input(|i| {
        for e in &i.raw.events {
            if let egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                ..
            } = e
                && let Some(free) = free.next()
            {
                *free = Some((*key, *physical_key));
            }
        }
    });
    for (key, place) in pressed.into_iter().flatten() {
        learn(ctx, key, place);
    }
}

fn pad_id() -> egui::Id {
    egui::Id::unique("driven with a pad")
}

fn is_with_pad(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(pad_id())).unwrap_or(false)
}

/// What somebody has to press for this, in the words of what they drive with: the pad, if that was used last, else the first key they have for it. Buttons for
/// fingers say themselves what they do.
pub fn shown(ctx: &egui::Context, keys: &tmds_session::Keys, d: Does) -> Option<String> {
    if touch::is_used(ctx) {
        return None;
    }
    if is_with_pad(ctx) {
        return Pad::name(d).map(str::to_owned);
    }
    keys.of(d).first().map(|key| label(ctx, key))
}

/// Back to the last checkpoint: the game's button, pressed for a moment.
pub fn checkpoint() -> [Command; 2] {
    let hold = |on| DriveHold {
        respawn: Some(on),
        ..DriveHold::of()
    };
    [hold(true).into(), hold(false).into()]
}

/// What a key is called on the screen: by what is printed on it, as far as that is known.
pub fn label(ctx: &egui::Context, key: &str) -> String {
    match key {
        "Up" | "Down" | "Left" | "Right" => format!("{key} arrow"),
        "Escape" => "Esc".into(),
        _ => {
            let known = ctx.data(|d| d.get_temp::<Printed>(printed_id()));
            let known = known.and_then(|k| k.get(key).copied());
            known.unwrap_or(key).to_owned()
        }
    }
}
