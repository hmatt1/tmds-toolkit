//! Driving with two thumbs (`docs/studio/touch.md`): where the fields and buttons are, what the fingers on them hold, and what they look like.
//!
//! [`crate::keys::Hands`] asks [`Fingers`] once a turn, beside the keys and the pad. So whoever drives like this presses the same buttons.

use std::sync::Arc;

use eframe::egui::text::LayoutJob;
use eframe::egui::{self, Color32, FontId, Pos2, Rect, TouchPhase, vec2};
use tmds_session::{Buttons, Does};

use crate::keys::{Finger, Touch};

/// How far back a thumb slides for the other side, in points: about 4 mm.
const REACH: f32 = 26.0;
/// How far over the border between gas and brake it has to be: a thumb is never quite still.
const OVER: f32 = 6.0;
/// The height of a small button. Less is hard to hit.
pub const SMALL: f32 = 44.0;
const GAP: f32 = 6.0;
/// What the way back to the builder is called here: in two lines it fits everywhere.
pub const LEAVES: &str = "Back to\nbuilding";
/// So far beside a field a thumb still means it: nobody looks where it lands.
const BESIDE: f32 = 48.0;
/// The iPhone's swipe back begins at the edge, and no page can switch it off.
const EDGE: f32 = 20.0;
/// Above the lower edge, where phones have a bar of their own.
const BELOW: f32 = 20.0;

/// Something that a finger can be on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Steer,
    Gas,
    Brake,
    /// With the gas by itself: steers to the left, or to the right.
    Side {
        right: bool,
    },
    /// The brake above it.
    SideBrake {
        right: bool,
    },
    Button(Does),
    /// The bar's *Stop*, or *Back to building* in a test drive. egui presses its buttons with one finger only.
    Stop,
    /// It does nothing now, and nothing beside it is meant.
    Off,
}

impl Part {
    /// A large one, which a thumb means that lands beside it.
    fn is_field(self) -> bool {
        !matches!(self, Self::Button(_) | Self::Stop | Self::Off)
    }
}

/// Where the picture and all parts are. None lies over another, nor over the picture: the game's clock and speed are in its corners.
#[derive(Clone, Debug)]
pub struct Layout {
    pub picture: Rect,
    pub parts: Vec<(Part, Rect)>,
    /// Whether the car has the gas by itself now.
    gives_gas: bool,
    /// What the way back is called: [`LEAVES`], if nobody says otherwise.
    pub leaves: &'static str,
}

/// The row above, and the one next to the fields. What costs time, or on a platform track a medal, is above: a thumb lands too high now and then.
const ROWS: [&[Does]; 2] = [
    &[Does::Restart, Does::Back, Does::Respawn],
    &[Does::Pause, Does::Camera, Does::Horn],
];
/// The same on its side, at the left and at the right of the picture. A row there has two small ones, or a wide one.
const SIDES: [[&[Does]; 2]; 2] = [
    [&[Does::Restart, Does::Back], &[Does::Camera]],
    [&[Does::Respawn], &[Does::Pause, Does::Horn]],
];

impl Layout {
    #[cfg(test)]
    pub fn of(all: Rect) -> Self {
        Self::with(all, false)
    }

    /// `leaves`: there is one more button, the way back to the builder. It is above as well, and beside the others of its row, which get narrower.
    pub fn with(all: Rect, leaves: bool) -> Self {
        if all.width() > all.height() {
            Self::lying(all, leaves)
        } else {
            Self::upright(all, leaves)
        }
    }

    /// Something else is in the place of this one. Where that is.
    pub fn gives_up(&mut self, part: Part) -> Option<Rect> {
        let found = self.parts.iter_mut().find(|(p, _)| *p == part)?;
        found.0 = Part::Off;
        Some(found.1)
    }

    /// Behind the finish: gas and brake do nothing any more, and all of their field drives again.
    pub fn is_all_restart(&mut self) {
        let is_pedal = |p: &Part| {
            matches!(
                p,
                Part::Gas
                    | Part::Brake
                    | Part::Side { right: true }
                    | Part::SideBrake { right: true }
            )
        };
        let pedals = self.parts.extract_if(.., |(p, _)| is_pedal(p));
        let field = pedals.map(|(_, r)| r).reduce(Rect::union);
        let restart = field.map(|r| (Part::Button(Does::Restart), r));
        self.parts.extend(restart);
    }

    /// *Gas by itself*: a field for each thumb, with the brake above it. `gives_gas`: not behind the finish.
    pub fn has_gas_by_itself(&mut self, gives_gas: bool) {
        self.gives_gas = gives_gas;
        for right in [false, true] {
            let is_here = |p: &Part| match p {
                Part::Steer => !right,
                Part::Gas | Part::Brake => right,
                _ => false,
            };
            let old = self.parts.extract_if(.., |(p, _)| is_here(p));
            let Some(field) = old.map(|(_, r)| r).reduce(Rect::union) else {
                continue;
            };
            let border = field.top() + field.height() * BRAKES;
            let brake = Part::SideBrake { right };
            self.parts.push((brake, field.with_max_y(border)));
            self.parts
                .push((Part::Side { right }, field.with_min_y(border)));
        }
    }

    /// Beside the picture, which gets the shape of the game's screen if there is room for that.
    fn lying(all: Rect, leaves: bool) -> Self {
        let side = ((all.width() - all.height() * 4.0 / 3.0) / 2.0).clamp(130.0, 210.0);
        let picture = all.shrink2(vec2(side, 0.0));
        let half = (side - GAP - GAP) / 2.0;
        let mut parts = Vec::new();
        let mut field = [Rect::NOTHING; 2];
        for (i, does) in SIDES.into_iter().enumerate() {
            let left = if i == 0 {
                all.left()
            } else {
                picture.right() + GAP
            };
            // A tablet is higher than a thumb is long: the fields end below, and the buttons are above them.
            let rows = 2.0 * (SMALL + GAP);
            let top = (all.top() + rows).max(all.bottom() - BELOW - 300.0);
            for (row, does) in does.into_iter().enumerate() {
                let leaves = leaves && does.contains(&Does::Respawn);
                let is_alone = does.len() == 1 && !leaves;
                let wide = if is_alone { side - GAP } else { half };
                if leaves {
                    let at = egui::pos2(left + half + GAP, top - rows);
                    parts.push((Part::Stop, Rect::from_min_size(at, vec2(half, SMALL))));
                }
                for (column, d) in does.iter().enumerate() {
                    let at = egui::pos2(
                        left + column as f32 * (half + GAP),
                        top - rows + row as f32 * (SMALL + GAP),
                    );
                    parts.push((Part::Button(*d), Rect::from_min_size(at, vec2(wide, SMALL))));
                }
            }
            field[i] = Rect::from_min_max(
                egui::pos2(left, top),
                egui::pos2(left + side - GAP, all.bottom() - BELOW),
            );
        }
        fields(&mut parts, field[0], field[1]);
        Self {
            picture,
            parts,
            gives_gas: false,
            leaves: LEAVES,
        }
    }

    /// Below it.
    fn upright(all: Rect, leaves: bool) -> Self {
        let high = (all.height() * 0.24).clamp(140.0, 260.0);
        let field = Rect::from_min_max(
            egui::pos2(all.left(), all.bottom() - BELOW - high),
            egui::pos2(all.right(), all.bottom() - BELOW),
        );
        let buttons = field.top() - 2.0 * (SMALL + GAP);
        let mut parts = Vec::new();
        for (row, does) in ROWS.into_iter().enumerate() {
            let own = does.iter().map(|d| Part::Button(*d));
            let first = (leaves && row == 0).then_some(Part::Stop);
            let all_of_it: Vec<Part> = first.into_iter().chain(own).collect();
            let n = all_of_it.len() as f32;
            let wide = (all.width() - (n - 1.0) * GAP) / n;
            for (column, part) in all_of_it.into_iter().enumerate() {
                let at = egui::pos2(
                    all.left() + column as f32 * (wide + GAP),
                    buttons + row as f32 * (SMALL + GAP),
                );
                parts.push((part, Rect::from_min_size(at, vec2(wide, SMALL))));
            }
        }
        let middle = all.center().x;
        let mut steer = field.with_max_x(middle - GAP);
        steer.min.x += EDGE;
        fields(&mut parts, steer, field.with_min_x(middle + GAP));
        let picture = all.with_max_y(buttons - GAP);
        Self {
            picture,
            parts,
            gives_gas: false,
            leaves: LEAVES,
        }
    }
}

/// The brake's share of its field.
const BRAKES: f32 = 0.4;

/// The large ones. The gas has most of its side, and is where the thumb rests.
fn fields(parts: &mut Vec<(Part, Rect)>, steer: Rect, pedals: Rect) {
    let border = pedals.top() + pedals.height() * BRAKES;
    parts.push((Part::Steer, steer));
    parts.push((Part::Brake, pedals.with_max_y(border)));
    parts.push((Part::Gas, pedals.with_min_y(border)));
}

/// What a finger does, from where it has come down until it is lifted, wherever it slides.
#[derive(Clone, Copy, Debug)]
enum Role {
    Steers {
        border: f32,
        right: bool,
    },
    /// `border`: above it is the brake.
    Pedals {
        border: f32,
        brakes: bool,
    },
    /// One of the two that steer when the gas is by itself. The same border.
    Side {
        right: bool,
        border: f32,
        brakes: bool,
    },
    Holds(Buttons),
}

impl Role {
    fn new(part: Part, rect: Rect, at: Pos2) -> Option<Self> {
        let mut role = match part {
            Part::Steer => Self::Steers {
                border: rect.center().x,
                right: false,
            },
            Part::Gas => Self::Pedals {
                border: rect.top(),
                brakes: false,
            },
            Part::Brake => Self::Pedals {
                border: rect.bottom(),
                brakes: true,
            },
            Part::Side { right } => Self::Side {
                right,
                border: rect.top(),
                brakes: false,
            },
            Part::SideBrake { right } => Self::Side {
                right,
                border: rect.bottom(),
                brakes: true,
            },
            Part::Button(d) => Self::Holds(d.button()?),
            Part::Stop | Part::Off => return None,
        };
        role.moves(at);
        Some(role)
    }

    fn moves(&mut self, at: Pos2) {
        match self {
            // The border comes along, so the way back is never longer than this.
            Self::Steers { border, right } => {
                *border = border.clamp(at.x - REACH, at.x + REACH);
                if at.x != *border {
                    *right = at.x > *border;
                }
            }
            Self::Pedals { border, brakes } | Self::Side { border, brakes, .. } => {
                let over = if *brakes { OVER } else { -OVER };
                *brakes = at.y < *border + over;
            }
            Self::Holds(_) => {}
        }
    }

    fn buttons(self) -> Buttons {
        match self {
            Self::Steers { right: false, .. } => Buttons::LEFT,
            Self::Steers { right: true, .. } => Buttons::RIGHT,
            Self::Pedals { brakes: false, .. } => Buttons::ACCELERATE,
            Self::Pedals { brakes: true, .. } | Self::Side { brakes: true, .. } => Buttons::BRAKE,
            Self::Side { right: false, .. } => Buttons::LEFT,
            Self::Side { right: true, .. } => Buttons::RIGHT,
            Self::Holds(b) => b,
        }
    }
}

/// What the fingers have done in a turn.
#[derive(Debug, Default)]
pub struct Touched {
    /// Went down in it, also what is up again: a tap can be shorter than a picture is seen.
    pub pressed: Buttons,
    /// Are down at its end.
    pub holds: Buttons,
    /// What is no button of the console.
    pub does: Vec<Does>,
    /// A finger is on one of the parts: whoever drives is here, though a page has no focus before the first finger is lifted.
    pub is_here: bool,
    stops: bool,
}

impl Touched {
    fn presses(&mut self, part: Part) {
        self.is_here = true;
        match part {
            Part::Button(d) if d.button().is_none() => self.does.push(d),
            Part::Stop => self.stops = true,
            _ => {}
        }
    }
}

#[derive(Default)]
pub struct Fingers {
    down: Vec<(Finger, Role)>,
    /// Also those that are on nothing.
    all: Vec<Finger>,
    had_focus: bool,
    /// When the last one has done something.
    last: Option<f64>,
    /// The window in the last turn.
    window: Option<Rect>,
}

/// So long after a finger a press of the mouse is no mouse's: browsers and systems tell of fingers as if they were one, too.
const NO_MOUSE: f64 = 1.0;

impl Fingers {
    pub fn turn(
        &mut self,
        ctx: &egui::Context,
        touches: &[Touch],
        [has_focus, is_seen]: [bool; 2],
    ) -> Touched {
        let placed = placed(ctx);
        let mut touched = Touched::default();
        // Whoever has gone to another app has no finger here any more, whether somebody has told of its end or not.
        let has_left = self.had_focus && !has_focus || !is_seen;
        self.had_focus = has_focus;
        // Nor is it where it was once the phone has been turned: a thumb on the gas could be on the brake then.
        let window = Some(ctx.content_rect());
        let is_turned = std::mem::replace(&mut self.window, window) != window;
        if has_left || is_turned {
            self.forget(ctx);
        }
        for t in touches {
            let Touch { finger, phase, pos } = *t;
            self.all.retain(|f| *f != finger);
            if matches!(phase, TouchPhase::Start | TouchPhase::Move) {
                self.all.push(finger);
            }
            let known = self.down.iter().position(|(f, _)| *f == finger);
            let before = self.holds();
            match (phase, known) {
                (TouchPhase::Start, _) => {
                    // One whose end nobody has told.
                    self.down.retain(|(f, _)| *f != finger);
                    let on = placed.as_ref().filter(|_| !is_on_a_list(ctx, pos));
                    let on = on.and_then(|p| p.meant(pos));
                    let Some((part, rect)) = on else { continue };
                    touched.presses(part);
                    let role = Role::new(part, rect, pos);
                    self.down.extend(role.map(|r| (finger, r)));
                }
                (TouchPhase::Move, Some(k)) => self.down[k].1.moves(pos),
                // Taken away by the system counts as lifted.
                (TouchPhase::End | TouchPhase::Cancel, Some(k)) => {
                    self.down.remove(k);
                }
                _ => {}
            }
            touched.pressed = touched.pressed | self.holds().without(before);
        }
        let (mouse, now) = crate::keys::mouse_down(ctx);
        if !touches.is_empty() || !self.all.is_empty() {
            self.last = Some(now);
        }
        let is_mouse = self.last.is_none_or(|last| now - last > NO_MOUSE);
        // For a laptop whose screen can be touched, too. Driving with a mouse makes no sense, but the small buttons are there to be pressed.
        if let Some(at) = mouse.filter(|at| is_mouse && !is_on_a_list(ctx, *at))
            && let Some((part @ (Part::Button(_) | Part::Stop), _)) =
                placed.as_ref().and_then(|p| p.on(at))
        {
            touched.presses(part);
            if let Part::Button(d) = part {
                touched.pressed = touched.pressed | d.button().unwrap_or_default();
            }
        }
        if touched.stops {
            let pass = ctx.cumulative_pass_nr();
            ctx.data_mut(|d| d.insert_temp(stops_id(), pass));
        }
        self.tell(ctx);
        touched.holds = self.holds();
        // The game knows only its own buttons, so this is the gas as a thumb would hold it. Never with the brake.
        let gives_gas = placed.is_some_and(|p| p.gives_gas) && is_used(ctx);
        if gives_gas && !touched.holds.has(Buttons::BRAKE) && !self.lets_go() {
            touched.holds = touched.holds | Buttons::ACCELERATE;
        }
        touched.is_here |= !self.down.is_empty();
        touched
    }

    /// None is there any more, as far as anybody knows.
    pub fn forget(&mut self, ctx: &egui::Context) {
        self.down.clear();
        if !self.all.is_empty() {
            self.all.clear();
            self.tell(ctx);
        }
    }

    fn tell(&self, ctx: &egui::Context) {
        let is_down = !self.all.is_empty();
        if is_down != any_down(ctx) {
            ctx.data_mut(|d| d.insert_temp(down_id(), is_down));
        }
    }

    fn holds(&self) -> Buttons {
        let steers = self.sides().next();
        let all = self.down.iter().map(|(_, r)| match r {
            // The first one steers on while the second one lets go of the gas.
            Role::Side {
                right,
                brakes: false,
                ..
            } if Some(*right) != steers => Buttons::NONE,
            r => r.buttons(),
        });
        all.fold(Buttons::NONE, |a, b| a | b)
    }

    /// With the gas by itself: the sides of the thumbs that steer, the first one first.
    fn sides(&self) -> impl Iterator<Item = bool> {
        self.down.iter().filter_map(|(_, r)| match r {
            Role::Side {
                right,
                brakes: false,
                ..
            } => Some(*right),
            _ => None,
        })
    }

    /// Whether there is a thumb on either side.
    fn lets_go(&self) -> bool {
        self.sides().any(|r| r) && self.sides().any(|r| !r)
    }
}

// --- who drives with fingers ------------------------------------------------------------------------------------

fn used_id() -> egui::Id {
    egui::Id::unique("driven with fingers")
}

/// Whether a finger was used last, and not a driving key or a pad.
pub fn is_used(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(used_id())).unwrap_or(false)
}

pub fn set_used(ctx: &egui::Context, yes: bool) {
    if is_used(ctx) != yes {
        ctx.data_mut(|d| d.insert_temp(used_id(), yes));
    }
}

/// Once in every turn, whether somebody drives or not: the button **Drive** is touched before.
pub fn notice(ctx: &egui::Context, touches: &[Touch]) {
    if touches.iter().any(|t| t.phase == TouchPhase::Start) {
        set_used(ctx, true);
    }
}

fn down_id() -> egui::Id {
    egui::Id::unique("a finger is down")
}

fn any_down(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(down_id())).unwrap_or(false)
}

fn stops_id() -> egui::Id {
    egui::Id::unique("a finger has pressed Stop")
}

/// Whether a finger has just pressed *Stop*.
pub fn stops(ctx: &egui::Context) -> bool {
    let pass = ctx.data_mut(|d| d.remove_temp::<u64>(stops_id()));
    pass.is_some_and(|p| ctx.cumulative_pass_nr() <= p + 1)
}

/// Whether a card that is shown now has come up under somebody's fingers, and they have not all been lifted since: whoever still drives does not mean its
/// buttons. To be asked in every pass in which it is there.
pub fn waits_for_fingers(ctx: &egui::Context, card: &str) -> bool {
    let id = egui::Id::unique(("a card under fingers", card));
    let pass = ctx.cumulative_pass_nr();
    let before = ctx.data(|d| d.get_temp::<(u64, bool)>(id));
    let has_waited = before.is_none_or(|(last, waits)| waits || last + 1 < pass);
    let waits = has_waited && any_down(ctx);
    ctx.data_mut(|d| d.insert_temp(id, (pass, waits)));
    waits
}

/// An open list lies over the fields there: whoever chooses something in it does not drive.
fn is_on_a_list(ctx: &egui::Context, at: Pos2) -> bool {
    let layer = ctx.layer_id_at(at);
    egui::Popup::is_any_open(ctx) && layer.is_some_and(|l| l.order > egui::Order::Middle)
}

struct There {
    picture: Rect,
    parts: Vec<(Part, Rect)>,
    stands: bool,
    gives_gas: bool,
}

impl There {
    fn on(&self, at: Pos2) -> Option<(Part, Rect)> {
        self.parts.iter().find(|(_, r)| r.contains(at)).copied()
    }

    /// What a finger that comes down here is meant for: what it is on, or the field it has just missed. A small button has to be hit.
    fn meant(&self, at: Pos2) -> Option<(Part, Rect)> {
        self.on(at).or_else(|| {
            let all = self.parts.iter().filter(|(p, _)| *p != Part::Stop);
            let far = |r: &Rect| r.distance_to_pos(at);
            let (part, rect) = all.min_by(|a, b| far(&a.1).total_cmp(&far(&b.1)))?;
            let is_near = far(rect) <= BESIDE && !self.picture.contains(at);
            (part.is_field() && is_near).then_some((*part, *rect))
        })
    }
}

type Placed = Arc<There>;

fn placed_id() -> egui::Id {
    egui::Id::unique("where the fields for the thumbs are")
}

/// The parts, if they are on the screen.
fn placed(ctx: &egui::Context) -> Option<Placed> {
    let (pass, parts) = ctx.data(|d| d.get_temp::<(u64, Placed)>(placed_id()))?;
    (ctx.cumulative_pass_nr() <= pass + 1).then_some(parts)
}

/// Whether the race has all of the window, since nothing else fits beside it on a phone; and whether it stands.
pub fn has_the_window(ctx: &egui::Context) -> Option<bool> {
    placed(ctx).map(|p| p.stands)
}

// --- what is seen -----------------------------------------------------------------------------------------------

/// How a small button is now.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Now {
    Usual,
    /// It does nothing.
    Pale,
    /// It is what helps now.
    Lit,
}

/// Paints the parts, and remembers where they are. `held`: what is pressed now. Whether the race `stands`, and where *Stop* is then. `word`: what a small
/// button says, and how it is.
pub fn show(
    ui: &egui::Ui,
    layout: Layout,
    held: Buttons,
    (stands, stop): (bool, Option<Rect>),
    word: impl Fn(Does) -> (&'static str, Now),
) {
    let p = ui.painter();
    let mut there: Vec<_> = stop.map(|r| (Part::Stop, r)).into_iter().collect();
    // A thumb on either side.
    let lets_go = layout.gives_gas
        && !stands
        && [Buttons::ACCELERATE, Buttons::BRAKE]
            .iter()
            .all(|b| !held.has(*b));
    for (part, rect) in layout.parts {
        let (word, now) = match part {
            Part::Button(d) => word(d),
            Part::Gas => ("Gas", Now::Usual),
            Part::Brake | Part::SideBrake { .. } => ("Brake", Now::Usual),
            Part::Stop => (layout.leaves, Now::Usual),
            Part::Side { .. } | Part::Steer | Part::Off => ("", Now::Usual),
        };
        let is_on = now != Now::Pale;
        there.push((if is_on { part } else { Part::Off }, rect));
        let ground = |on: bool| Color32::from_gray(if on { 90 } else { 45 });
        let text = Color32::from_gray(if is_on { 230 } else { 100 });
        if part == Part::Steer {
            for (b, side) in [
                (Buttons::LEFT, rect.with_max_x(rect.center().x - 1.0)),
                (Buttons::RIGHT, rect.with_min_x(rect.center().x + 1.0)),
            ] {
                p.rect_filled(side, 10.0, ground(held.has(b)));
                arrow(p, side.center(), b == Buttons::RIGHT, text);
            }
            continue;
        }
        if let Part::Side { right } = part {
            let steers = held.has(if right { Buttons::RIGHT } else { Buttons::LEFT });
            let seen = rect.with_min_y(rect.top() + 1.0);
            p.rect_filled(seen, 10.0, ground(steers || lets_go));
            if lets_go && !steers {
                let font = FontId::proportional(14.0);
                p.text(
                    seen.center(),
                    egui::Align2::CENTER_CENTER,
                    "No gas",
                    font,
                    text,
                );
            } else {
                arrow(p, seen.center(), right, text);
            }
            continue;
        }
        let (is_held, size) = match part {
            Part::Button(d) => {
                let size = if rect.height() > 2.0 * SMALL {
                    24.0
                } else {
                    14.0
                };
                (d.button().is_some_and(|b| held.has(b)), size)
            }
            Part::Stop => (false, 14.0),
            Part::Brake | Part::SideBrake { .. } => (held.has(Buttons::BRAKE), 20.0),
            _ => (held.has(Buttons::ACCELERATE), 20.0),
        };
        // They touch each other, for a thumb that slides.
        let seen = match part {
            Part::Brake | Part::SideBrake { .. } => rect.with_max_y(rect.bottom() - 1.0),
            Part::Gas => rect.with_min_y(rect.top() + 1.0),
            _ => rect,
        };
        let ground = match now {
            Now::Lit => ui.visuals().selection.bg_fill,
            _ => ground(is_held),
        };
        p.rect_filled(seen, 10.0, ground);
        let of = |size| {
            let mut job =
                LayoutJob::simple(word.into(), FontId::proportional(size), text, f32::MAX);
            job.halign = egui::Align::Center;
            p.layout_job(job)
        };
        // On the smallest phones a longer word gets smaller instead of reaching over its button.
        let (as_usual, room) = (of(size), seen.width() - 6.0);
        let galley = match as_usual.size().x > room {
            true => of(size * room / as_usual.size().x),
            false => as_usual,
        };
        let at = seen.center() - galley.rect.center().to_vec2();
        p.galley(at, galley, text);
    }
    let pass = ui.ctx().cumulative_pass_nr();
    let placed: Placed = Arc::new(There {
        picture: layout.picture,
        parts: there,
        stands,
        gives_gas: layout.gives_gas,
    });
    ui.ctx()
        .data_mut(|d| d.insert_temp(placed_id(), (pass, placed)));
}

fn arrow(p: &egui::Painter, at: Pos2, right: bool, color: Color32) {
    let x = if right { 14.0 } else { -14.0 };
    let points = vec![
        at + vec2(x, 0.0),
        at + vec2(-x * 0.6, -16.0),
        at + vec2(-x * 0.6, 16.0),
    ];
    p.add(egui::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::NONE,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{TouchDeviceId, TouchId};

    /// Phones with and without the browser's own bars, small and large, and tablets.
    const SIZES: [[f32; 2]; 10] = [
        [390.0, 844.0],
        [390.0, 664.0],
        [375.0, 553.0],
        [360.0, 640.0],
        [430.0, 932.0],
        [844.0, 390.0],
        [750.0, 340.0],
        [667.0, 290.0],
        [820.0, 1180.0],
        [1180.0, 820.0],
    ];

    #[test]
    fn nothing_lies_over_anything_else() {
        for [w, h] in SIZES {
            let all = Rect::from_min_size(egui::pos2(8.0, 8.0), vec2(w - 16.0, h - 16.0));
            for leaves in [false, true] {
                let l = Layout::with(all, leaves);
                assert!(
                    l.picture.width() > 220.0 && l.picture.height() > 180.0,
                    "{w} x {h}: {l:?}"
                );
                assert_eq!(l.parts.len(), if leaves { 10 } else { 9 });
                // The way back is no neighbour of the fields.
                let is_field = |p: &Part| matches!(p, Part::Steer | Part::Gas | Part::Brake);
                for (_, stop) in l.parts.iter().filter(|(p, _)| *p == Part::Stop) {
                    let mut fields = l.parts.iter().filter(|(p, _)| is_field(p));
                    assert!(fields.all(|(_, f)| f.distance_to_pos(stop.center_bottom()) > SMALL));
                }
                let mut rects = vec![l.picture];
                for (part, r) in &l.parts {
                    assert!(
                        all.expand(0.01).contains_rect(*r),
                        "{w} x {h}: {part:?} is outside"
                    );
                    let least = if *part == Part::Steer { 110.0 } else { 44.0 };
                    assert!(
                        r.width() >= least && r.height() >= 43.9,
                        "{w} x {h}: {part:?} {r:?}"
                    );
                    for other in &rects {
                        let both = r.intersect(*other);
                        let is_over = both.width() > 0.1 && both.height() > 0.1;
                        assert!(!is_over, "{w} x {h}: {part:?} over {other:?}");
                    }
                    rects.push(*r);
                }
            }
        }
        // A thumb that is on the fields of a tablet reaches the small buttons, too.
        for [w, h] in SIZES {
            let l = Layout::of(Rect::from_min_size(Pos2::ZERO, vec2(w, h)));
            let of = |part| l.parts.iter().find(|(p, _)| *p == part).expect("there").1;
            let lowest = of(Part::Button(Does::Camera)).bottom();
            assert!(of(Part::Steer).top() - lowest < 60.0, "{w} x {h}");
            // What costs something is not next to a field.
            for d in [Does::Restart, Does::Back, Does::Respawn] {
                let far = of(Part::Steer).top() - of(Part::Button(d)).bottom();
                assert!(far > SMALL, "{w} x {h}: {d:?}");
            }
        }
        // On its side the picture has the shape of the game's screen.
        let l = Layout::of(Rect::from_min_size(Pos2::ZERO, vec2(844.0, 390.0)));
        assert!((l.picture.width() / l.picture.height() - 4.0 / 3.0).abs() < 0.01);
    }

    /// One turn after the other, each with these touches.
    struct Phone {
        ctx: egui::Context,
        fingers: Fingers,
        layout: Layout,
        /// Whether the window has the keyboard, and can be seen.
        front: [bool; 2],
        stands: bool,
        size: egui::Vec2,
        mouse: Vec<egui::Event>,
        time: f64,
    }

    use TouchPhase::{Cancel, End, Move, Start};

    impl Phone {
        fn new() -> Self {
            let all = Rect::from_min_size(Pos2::ZERO, vec2(844.0, 390.0));
            let mut new = Self {
                ctx: egui::Context::default(),
                fingers: Fingers::default(),
                layout: Layout::of(all),
                front: [true; 2],
                stands: false,
                size: vec2(844.0, 390.0),
                mouse: Vec::new(),
                time: 0.0,
            };
            // Before anything is there to be touched.
            let t = new.turn(&[(1, Start, egui::pos2(60.0, 300.0))]);
            assert!(!t.is_here && t.holds == Buttons::NONE);
            new.turn(&[(1, End, egui::pos2(60.0, 300.0))]);
            new
        }

        fn turn(&mut self, touches: &[(u64, TouchPhase, Pos2)]) -> Touched {
            let touches = touches.iter().map(|(id, phase, pos)| Touch {
                finger: (TouchDeviceId(0), TouchId(*id)),
                phase: *phase,
                pos: *pos,
            });
            let touches: Vec<Touch> = touches.collect();
            self.time += 1.0 / 60.0;
            let input = egui::RawInput {
                events: std::mem::take(&mut self.mouse),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.time),
                ..Default::default()
            };
            let mut touched = Touched::default();
            let mut out = self.ctx.run_ui(input, |ui| {
                notice(ui.ctx(), &touches);
                touched = self.fingers.turn(ui.ctx(), &touches, self.front);
                let word = |d| match d {
                    Does::Respawn if self.stands => ("a word", Now::Pale),
                    _ => ("a word", Now::Usual),
                };
                show(
                    ui,
                    self.layout.clone(),
                    touched.holds,
                    (self.stands, None),
                    word,
                );
            });
            out.textures_delta.clear();
            touched
        }

        fn at(&self, part: Part) -> Pos2 {
            let mut all = self.layout.parts.iter();
            all.find(|(p, _)| *p == part).expect("there").1.center()
        }
    }

    #[test]
    fn a_thumb_slides_from_left_to_right() {
        let mut p = Phone::new();
        let middle = p.at(Part::Steer);
        let x = |by: f32| middle + vec2(by, 0.0);
        assert_eq!(p.turn(&[(1, Start, x(-60.0))]).holds, Buttons::LEFT);
        // It trembles.
        assert_eq!(p.turn(&[(1, Move, x(-50.0))]).holds, Buttons::LEFT);
        // The border has come along: it is no longer in the middle.
        let t = p.turn(&[(1, Move, x(-30.0))]);
        assert_eq!((t.holds, t.pressed), (Buttons::RIGHT, Buttons::RIGHT));
        assert_eq!(p.turn(&[(1, Move, x(50.0))]).holds, Buttons::RIGHT);
        assert_eq!(p.turn(&[(1, Move, x(30.0))]).holds, Buttons::RIGHT);
        assert_eq!(p.turn(&[(1, Move, x(20.0))]).holds, Buttons::LEFT);
        // Over the picture and out of the window it is still the same finger.
        let away = egui::pos2(500.0, -90.0);
        assert_eq!(p.turn(&[(1, Move, away)]).holds, Buttons::RIGHT);
        let t = p.turn(&[(1, End, away)]);
        assert!(!t.is_here && t.holds == Buttons::NONE);
        // Lifted, it begins anew: where it lands is the side.
        assert_eq!(p.turn(&[(1, Start, x(5.0))]).holds, Buttons::RIGHT);
    }

    #[test]
    fn both_thumbs_at_once() {
        let mut p = Phone::new();
        let [gas, brake, steer] = [Part::Gas, Part::Brake, Part::Steer].map(|x| p.at(x));
        let left = steer - vec2(40.0, 0.0);
        let t = p.turn(&[(7, Start, gas), (3, Start, left)]);
        assert_eq!(t.holds, Buttons::ACCELERATE | Buttons::LEFT);
        // From the gas to the brake and back, and never both.
        let t = p.turn(&[(7, Move, brake)]);
        assert_eq!(
            (t.holds, t.pressed),
            (Buttons::BRAKE | Buttons::LEFT, Buttons::BRAKE)
        );
        assert_eq!(p.turn(&[(3, End, left)]).holds, Buttons::BRAKE);
        assert_eq!(p.turn(&[(7, Move, gas)]).holds, Buttons::ACCELERATE);
        // At the border it does not flutter.
        let border = brake.y.midpoint(gas.y);
        let border = p
            .layout
            .parts
            .iter()
            .find(|(x, _)| *x == Part::Gas)
            .map_or(border, |g| g.1.top());
        for by in [1.0, -1.0, 4.0, -4.0] {
            let t = p.turn(&[(7, Move, egui::pos2(gas.x, border + by))]);
            assert_eq!(t.holds, Buttons::ACCELERATE, "{by}");
        }
        // A call comes in.
        let t = p.turn(&[(7, Cancel, gas)]);
        assert!(!t.is_here && t.holds == Buttons::NONE);
        // A finger whose end nobody has told is not there twice.
        p.turn(&[(9, Start, gas)]);
        assert_eq!(p.turn(&[(9, Start, brake)]).holds, Buttons::BRAKE);
    }

    #[test]
    fn a_tap_within_one_picture_counts() {
        let mut p = Phone::new();
        let checkpoint = p.at(Part::Button(Does::Respawn));
        let t = p.turn(&[(1, Start, checkpoint), (1, End, checkpoint)]);
        assert_eq!((t.pressed, t.holds), (Buttons::RESPAWN, Buttons::NONE));
        assert!(t.is_here);
        let pause = p.at(Part::Button(Does::Pause));
        let t = p.turn(&[(1, Start, pause)]);
        assert_eq!(
            (t.does.as_slice(), t.holds),
            (&[Does::Pause][..], Buttons::NONE)
        );
        // Once, however long it is held.
        assert!(p.turn(&[(1, Move, pause)]).does.is_empty());
        assert!(is_used(&p.ctx) && has_the_window(&p.ctx) == Some(false));
    }

    /// Nobody looks where a thumb lands. What is just beside a field belongs to it.
    #[test]
    fn a_thumb_beside_a_field_means_it() {
        for [w, h] in SIZES {
            let all = Rect::from_min_size(egui::pos2(8.0, 8.0), vec2(w - 16.0, h - 16.0));
            let mut p = Phone::new();
            p.layout = Layout::of(all);
            p.turn(&[]);
            let mut lands = |at: Pos2| {
                let t = p.turn(&[(1, Start, at)]);
                p.turn(&[(1, End, at)]);
                (t.holds, t.does)
            };
            let rect = |part| {
                let mut parts = Layout::of(all).parts.into_iter();
                parts.find(|(p, _)| *p == part).expect("there").1
            };
            let (steer, gas) = (rect(Part::Steer), rect(Part::Gas));
            let none: Vec<Does> = Vec::new();
            for (at, holds) in [
                // Below, where phones have a bar of their own, down to the edge of the window.
                (egui::pos2(steer.left() + 5.0, h - 2.0), Buttons::LEFT),
                (egui::pos2(steer.right() - 5.0, h - 2.0), Buttons::RIGHT),
                (egui::pos2(gas.center().x, h - 2.0), Buttons::ACCELERATE),
                // At the left and the right edge.
                (egui::pos2(1.0, steer.center().y), Buttons::LEFT),
                (egui::pos2(w - 1.0, gas.center().y), Buttons::ACCELERATE),
                // Between the fields, or between one and the picture.
                (
                    egui::pos2(steer.right() + 2.0, steer.bottom() - 9.0),
                    Buttons::RIGHT,
                ),
                (
                    egui::pos2(gas.left() - 2.0, gas.center().y),
                    Buttons::ACCELERATE,
                ),
            ] {
                assert_eq!(lands(at), (holds, none.clone()), "{w} x {h}: {at:?}");
            }
            // Not in the picture, and a small button has to be hit.
            let picture = Layout::of(all).picture;
            assert_eq!(lands(picture.center()).0, Buttons::NONE);
            let restart = rect(Part::Button(Does::Restart));
            let above = restart.center_top() - vec2(0.0, 2.0);
            assert_eq!(lands(above), (Buttons::NONE, none), "{w} x {h}");
        }
    }

    /// *Gas by itself*: a thumb for each side. The first one steers on while the second one lets go of the gas, and the brake is above both.
    #[test]
    fn the_gas_by_itself() {
        const GAS: Buttons = Buttons::ACCELERATE;
        let mut p = Phone::new();
        p.layout.has_gas_by_itself(true);
        p.turn(&[]);
        let [left, right] = [false, true].map(|right| p.at(Part::Side { right }));
        let [brake, other_brake] = [false, true].map(|right| p.at(Part::SideBrake { right }));
        // Nobody touches anything. Nothing was pressed, so a race that waits is not begun by that.
        let t = p.turn(&[]);
        assert_eq!((t.holds, t.pressed, t.is_here), (GAS, Buttons::NONE, false));
        let t = p.turn(&[(1, Start, left)]);
        assert_eq!((t.holds, t.pressed), (GAS | Buttons::LEFT, Buttons::LEFT));
        // The second one lets go of the gas in the middle of a corner.
        assert_eq!(p.turn(&[(2, Start, right)]).holds, Buttons::LEFT);
        assert_eq!(p.turn(&[(2, End, right)]).holds, GAS | Buttons::LEFT);
        // From one side to the other: they overlap for a moment, and that brakes nothing.
        assert_eq!(p.turn(&[(3, Start, right)]).holds, Buttons::LEFT);
        assert_eq!(p.turn(&[(1, End, left)]).holds, GAS | Buttons::RIGHT);
        // Braking in a corner, then up to the brake with the same thumb: never with the gas.
        assert_eq!(
            p.turn(&[(4, Start, brake)]).holds,
            Buttons::BRAKE | Buttons::RIGHT
        );
        assert_eq!(p.turn(&[(3, Move, other_brake)]).holds, Buttons::BRAKE);
        assert_eq!(p.turn(&[(4, End, brake)]).holds, Buttons::BRAKE);
        assert_eq!(p.turn(&[(3, Move, right)]).holds, GAS | Buttons::RIGHT);
        // Two fingers on one side are one thumb.
        assert_eq!(p.turn(&[(5, Start, right)]).holds, GAS | Buttons::RIGHT);
        let t = p.turn(&[(3, Cancel, right), (5, Cancel, right)]);
        assert_eq!(t.holds, GAS);
        // Keys have their own gas.
        set_used(&p.ctx, false);
        assert_eq!(p.turn(&[]).holds, Buttons::NONE);
        // Behind the finish there is none.
        p.layout.gives_gas = false;
        p.turn(&[(6, Start, left)]);
        assert_eq!(p.turn(&[]).holds, Buttons::LEFT);
    }

    /// Where a button does nothing now, a thumb does not mean the field beside it.
    #[test]
    fn a_pale_button_does_nothing() {
        let mut p = Phone::new();
        p.stands = true;
        p.turn(&[]);
        let t = p.turn(&[(1, Start, p.at(Part::Button(Does::Respawn)))]);
        assert_eq!((t.holds, t.pressed), (Buttons::NONE, Buttons::NONE));
        assert_eq!(has_the_window(&p.ctx), Some(true));
    }

    /// Browsers and systems don't always tell of the end of a finger.
    #[test]
    fn a_finger_that_never_ends_is_forgotten() {
        let gas = Phone::new().at(Part::Gas);
        let holds = |then: &dyn Fn(&mut Phone)| {
            let mut p = Phone::new();
            assert_eq!(p.turn(&[(1, Start, gas)]).holds, Buttons::ACCELERATE);
            then(&mut p);
            let t = p.turn(&[]);
            (t.holds, t.is_here, any_down(&p.ctx))
        };
        let forgotten = (Buttons::NONE, false, false);
        assert_eq!(holds(&|_| {}), (Buttons::ACCELERATE, true, true));
        assert_eq!(
            holds(&|p| p.front = [false, true]),
            forgotten,
            "another app"
        );
        assert_eq!(holds(&|p| p.front = [true, false]), forgotten, "hidden");
        // The phone is turned. The same place is on another field now, and the thumb still moves a little.
        let turned = |p: &mut Phone| {
            p.size = vec2(390.0, 844.0);
            p.layout = Layout::of(Rect::from_min_size(Pos2::ZERO, p.size));
            for _ in 0..3 {
                let t = p.turn(&[(1, Move, gas + vec2(0.0, -150.0))]);
                assert_eq!(t.holds, Buttons::NONE);
            }
            p.turn(&[(1, End, gas)]);
        };
        assert_eq!(holds(&turned), forgotten, "turned");
        // A page that never had the focus keeps its fingers.
        let mut p = Phone::new();
        p.fingers = Fingers::default();
        p.front = [false, true];
        p.turn(&[(1, Start, gas)]);
        assert_eq!(p.turn(&[]).holds, Buttons::ACCELERATE);
    }
}
