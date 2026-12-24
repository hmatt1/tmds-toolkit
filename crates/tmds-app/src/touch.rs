//! Driving with two thumbs (`docs/studio/touch.md`): where the fields and buttons are, what the fingers on them hold, and what they look like.
//!
//! [`crate::keys::Hands`] asks [`Fingers`] once a turn, beside the keys and the pad. So whoever drives like this presses the same buttons.

use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, TouchPhase, vec2};
use tmds_session::{Buttons, Does};

use crate::keys::Finger;

/// How far back a thumb slides for the other side, in points: about 4 mm.
const REACH: f32 = 26.0;
/// How far over the border between gas and brake it has to be: a thumb is never quite still.
const OVER: f32 = 6.0;
/// The height of a small button. Less is hard to hit.
const SMALL: f32 = 44.0;
const GAP: f32 = 6.0;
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
    Button(Does),
}

/// Where the picture and all parts are. None lies over another, nor over the picture: the game's clock and speed are in its corners.
#[derive(Clone, Debug)]
pub struct Layout {
    pub picture: Rect,
    pub parts: Vec<(Part, Rect)>,
}

/// On the side of the steering, whose field is high, and on that of the pedals. The horn is next to the brake: it does no harm if a thumb lands too high.
const LEFT: [Does; 3] = [Does::Restart, Does::Back, Does::Respawn];
const RIGHT: [Does; 3] = [Does::Pause, Does::Camera, Does::Horn];

impl Layout {
    pub fn of(all: Rect) -> Self {
        if all.width() > all.height() {
            Self::lying(all)
        } else {
            Self::upright(all)
        }
    }

    /// Beside the picture, which gets the shape of the game's screen if there is room for that.
    fn lying(all: Rect) -> Self {
        let side = ((all.width() - all.height() * 4.0 / 3.0) / 2.0).clamp(130.0, 210.0);
        let picture = all.shrink2(vec2(side, 0.0));
        let half = (side - GAP - GAP) / 2.0;
        let mut parts = Vec::new();
        let mut field = [Rect::NOTHING; 2];
        for (i, does) in [LEFT, RIGHT].into_iter().enumerate() {
            let left = if i == 0 {
                all.left()
            } else {
                picture.right() + GAP
            };
            let at = |column: f32, row: f32| {
                egui::pos2(
                    left + column * (half + GAP),
                    all.top() + row * (SMALL + GAP),
                )
            };
            let [a, b, wide] = does;
            parts.push((
                Part::Button(a),
                Rect::from_min_size(at(0.0, 0.0), vec2(half, SMALL)),
            ));
            parts.push((
                Part::Button(b),
                Rect::from_min_size(at(1.0, 0.0), vec2(half, SMALL)),
            ));
            let size = vec2(side - GAP, SMALL);
            parts.push((Part::Button(wide), Rect::from_min_size(at(0.0, 1.0), size)));
            // A tablet is higher than a thumb is long.
            let top = at(0.0, 2.0).y.max(all.bottom() - BELOW - 300.0);
            field[i] = Rect::from_min_max(
                egui::pos2(left, top),
                egui::pos2(left + side - GAP, all.bottom() - BELOW),
            );
        }
        fields(&mut parts, field[0], field[1]);
        Self { picture, parts }
    }

    /// Below it.
    fn upright(all: Rect) -> Self {
        let high = (all.height() * 0.24).clamp(140.0, 260.0);
        let field = Rect::from_min_max(
            egui::pos2(all.left(), all.bottom() - BELOW - high),
            egui::pos2(all.right(), all.bottom() - BELOW),
        );
        let buttons = field.top() - 2.0 * (SMALL + GAP);
        let wide = (all.width() - 2.0 * GAP) / 3.0;
        let mut parts = Vec::new();
        for (row, does) in [LEFT, RIGHT].into_iter().enumerate() {
            for (column, d) in does.into_iter().enumerate() {
                let at = egui::pos2(
                    all.left() + column as f32 * (wide + GAP),
                    buttons + row as f32 * (SMALL + GAP),
                );
                parts.push((Part::Button(d), Rect::from_min_size(at, vec2(wide, SMALL))));
            }
        }
        let middle = all.center().x;
        let mut steer = field.with_max_x(middle - GAP);
        steer.min.x += EDGE;
        fields(&mut parts, steer, field.with_min_x(middle + GAP));
        let picture = all.with_max_y(buttons - GAP);
        Self { picture, parts }
    }
}

/// The large ones. The gas has most of its side, and is where the thumb rests.
fn fields(parts: &mut Vec<(Part, Rect)>, steer: Rect, pedals: Rect) {
    let border = pedals.top() + pedals.height() * 0.4;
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
            Part::Button(d) => Self::Holds(d.button()?),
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
            Self::Pedals { border, brakes } => {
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
            Self::Pedals { brakes: true, .. } => Buttons::BRAKE,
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
}

#[derive(Default)]
pub struct Fingers {
    down: Vec<(Finger, Role)>,
}

impl Fingers {
    pub fn turn(&mut self, ctx: &egui::Context) -> Touched {
        let parts = placed(ctx).unwrap_or_default();
        let mut touched = Touched::default();
        for (finger, phase, pos) in crate::keys::touches(ctx) {
            let known = self.down.iter().position(|(f, _)| *f == finger);
            let before = self.holds();
            match (phase, known) {
                (TouchPhase::Start, _) => {
                    // One whose end nobody has told.
                    self.down.retain(|(f, _)| *f != finger);
                    let on = parts.iter().find(|(_, r)| r.contains(pos));
                    let Some((part, rect)) = on else { continue };
                    touched.is_here = true;
                    match part {
                        Part::Button(d) if d.button().is_none() => touched.does.push(*d),
                        _ => {}
                    }
                    let role = Role::new(*part, *rect, pos);
                    self.down.extend(role.map(|r| (finger, r)));
                }
                (TouchPhase::Move, Some(k)) => self.down[k].1.moves(pos),
                // Taken away by the system counts as lifted.
                (TouchPhase::End | TouchPhase::Cancel, Some(k)) => {
                    self.down.swap_remove(k);
                }
                _ => {}
            }
            touched.pressed = touched.pressed | self.holds().without(before);
        }
        touched.holds = self.holds();
        touched.is_here |= !self.down.is_empty();
        touched
    }

    fn holds(&self) -> Buttons {
        let all = self.down.iter().map(|(_, r)| r.buttons());
        all.fold(Buttons::NONE, |a, b| a | b)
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
pub fn notice(ctx: &egui::Context) {
    let mut all = crate::keys::touches(ctx).into_iter();
    let is_touched = all.any(|(_, phase, _)| phase == TouchPhase::Start);
    if is_touched {
        set_used(ctx, true);
    }
}

type Placed = Arc<Vec<(Part, Rect)>>;

fn placed_id() -> egui::Id {
    egui::Id::unique("where the fields for the thumbs are")
}

/// The parts, if they are on the screen.
fn placed(ctx: &egui::Context) -> Option<Placed> {
    let (pass, parts) = ctx.data(|d| d.get_temp::<(u64, Placed)>(placed_id()))?;
    (ctx.cumulative_pass_nr() <= pass + 1).then_some(parts)
}

/// Whether the race has all of the window: nothing else fits beside it on a phone.
pub fn has_the_window(ctx: &egui::Context) -> bool {
    placed(ctx).is_some()
}

// --- what is seen -----------------------------------------------------------------------------------------------

/// Paints the parts, and remembers where they are. `held`: what is pressed now. `word`: what a small button says; `None`: it is not there now.
pub fn show(
    ui: &egui::Ui,
    layout: Layout,
    held: Buttons,
    word: impl Fn(Does) -> Option<&'static str>,
) {
    let p = ui.painter();
    let mut there = Vec::with_capacity(layout.parts.len());
    for (part, rect) in layout.parts {
        let word = match part {
            Part::Button(d) => match word(d) {
                Some(w) => w,
                None => continue,
            },
            Part::Gas => "Gas",
            Part::Brake => "Brake",
            Part::Steer => "",
        };
        there.push((part, rect));
        let ground = |on: bool| Color32::from_gray(if on { 90 } else { 45 });
        let text = Color32::from_gray(230);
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
        let (is_held, size) = match part {
            Part::Button(d) => (d.button().is_some_and(|b| held.has(b)), 14.0),
            Part::Brake => (held.has(Buttons::BRAKE), 20.0),
            _ => (held.has(Buttons::ACCELERATE), 20.0),
        };
        // They touch each other, for a thumb that slides.
        let seen = match part {
            Part::Brake => rect.with_max_y(rect.bottom() - 1.0),
            Part::Gas => rect.with_min_y(rect.top() + 1.0),
            _ => rect,
        };
        p.rect_filled(seen, 10.0, ground(is_held));
        let font = FontId::proportional(size);
        p.text(seen.center(), Align2::CENTER_CENTER, word, font, text);
    }
    let pass = ui.ctx().cumulative_pass_nr();
    let placed: Placed = Arc::new(there);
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
            let l = Layout::of(all);
            assert!(
                l.picture.width() > 220.0 && l.picture.height() > 180.0,
                "{w} x {h}: {l:?}"
            );
            assert_eq!(l.parts.len(), 9);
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
        // On its side the picture has the shape of the game's screen.
        let l = Layout::of(Rect::from_min_size(Pos2::ZERO, vec2(844.0, 390.0)));
        assert!((l.picture.width() / l.picture.height() - 4.0 / 3.0).abs() < 0.01);
    }

    /// One turn after the other, each with these touches.
    struct Phone {
        ctx: egui::Context,
        fingers: Fingers,
        layout: Layout,
    }

    use TouchPhase::{Cancel, End, Move, Start};

    impl Phone {
        fn new() -> Self {
            let all = Rect::from_min_size(Pos2::ZERO, vec2(844.0, 390.0));
            let mut new = Self {
                ctx: egui::Context::default(),
                fingers: Fingers::default(),
                layout: Layout::of(all),
            };
            // Before anything is there to be touched.
            let t = new.turn(&[(1, Start, egui::pos2(60.0, 300.0))]);
            assert!(!t.is_here && t.holds == Buttons::NONE);
            new.turn(&[(1, End, egui::pos2(60.0, 300.0))]);
            new
        }

        fn turn(&mut self, touches: &[(u64, TouchPhase, Pos2)]) -> Touched {
            let events = touches.iter().map(|(id, phase, pos)| egui::Event::Touch {
                device_id: TouchDeviceId(0),
                id: TouchId(*id),
                phase: *phase,
                pos: *pos,
                force: None,
            });
            let input = egui::RawInput {
                events: events.collect(),
                ..Default::default()
            };
            let mut touched = Touched::default();
            let mut out = self.ctx.run_ui(input, |ui| {
                notice(ui.ctx());
                touched = self.fingers.turn(ui.ctx());
                show(ui, self.layout.clone(), touched.holds, |_| Some("a word"));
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
        assert!(is_used(&p.ctx) && has_the_window(&p.ctx));
    }
}
