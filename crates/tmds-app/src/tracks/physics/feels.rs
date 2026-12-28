//! *How the car feels the track*: what stands behind the parts of a step, for whoever wonders why a wheel is in the road or what a crash is. The lines
//! that the game sends out, wheels as springs, what a hit of the body costs, and where all of that is different (`docs/studio/physics-lab.md` 6).

#![forbid(clippy::disallowed_methods)]

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, pos2, vec2};
use tmds_core::ghosts::trigger_look_ahead;
use tmds_session::record::Phase;
use tmds_session::{Force, Known, SeenStep, Who};
use tmds_sim::RayKind;
use tmds_sim::math::to_f64;

use super::super::TracksView;
use super::draw::force_color;
use crate::widgets::Widgets;

const PLACES: [&str; 4] = ["front left", "front right", "rear left", "rear right"];
/// What the drawing shows while no wheel is pressed far enough to see anything (m).
const EXAMPLE: f64 = 0.25;
/// A recording holds no wheel that is lifted further: 510 of 4096 (`docs/formats/ghosts.md` 2.3).
const RECORDED: f32 = 510.0 / 4096.0;
const SEEN_FROM: f64 = 0.03;

const BODY: Color32 = Color32::from_rgb(76, 140, 190);
const TYRE: Color32 = Color32::from_rgb(112, 120, 130);
const ROAD: Color32 = Color32::from_rgb(150, 156, 164);
const STRUCK: Color32 = Color32::from_rgb(255, 80, 80);

/// How far each wheel's spring is pressed (m), as the game has it; `None` for one that does not touch.
pub(super) fn deep(seen: &SeenStep) -> [Option<f64>; 4] {
    if let Some(r) = seen.record() {
        let wheels = r.car_after(Phase::Contacts).wheels;
        return wheels.map(|w| w.touches.then(|| to_f64(w.compression)));
    }
    // A spring goes no further than half its travel.
    let travel = seen.world.as_ref().map(|w| w.car.numbers.wheel_travel_phys);
    let most = travel.map_or(f64::MAX, |t| to_f64(t / 2));
    let mut all = [None; 4];
    for f in seen.felt() {
        if let (RayKind::Wheel(i), Some(hit)) = (f.ray.kind, f.hit)
            && let Some(one) = all.get_mut(usize::from(i))
        {
            // The ray begins 1.5 m above the wheel's lowest point.
            *one = Some(1.5 - to_f64(hit.distance))
                .filter(|d| *d > 0.0)
                .map(|d| d.min(most));
        }
    }
    all
}

fn cm(metres: f64) -> String {
    format!("{:.0} cm", metres * 100.0)
}

/// What of a car the drawing needs, in metres.
struct Size {
    radius: f32,
    /// From the lowest point of the wheels up to the front corners of the body.
    room: f32,
    /// So far the picture lifts a wheel into the car.
    lift: f32,
}

fn say(ui: &mut egui::Ui, text: impl Into<egui::RichText>) {
    ui.add(egui::Label::new(text.into()).wrap());
}

fn title(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    say(ui, egui::RichText::new(text).strong());
}

impl TracksView {
    pub(super) fn lab_feels(&mut self, ui: &mut egui::Ui) {
        let mut is_open = self.lab.feels;
        let Some(seen) = self.seen_step() else { return };
        let sign = if is_open { "v" } else { ">" };
        let name = egui::RichText::new(format!("{sign} How the car feels the track")).strong();
        let hover =
            "Why a wheel can be in the road, what counts as a crash, and what the car's hitbox is";
        let w = &mut Widgets::new(ui, &self.playback.studio);
        if w.button_here(egui::Button::new(name).selected(is_open), hover) {
            is_open = !is_open;
        }
        if is_open {
            lines(ui);
            let (stands, phase) = {
                let s = self.playback.state();
                (s.stands(), s.lab_phase())
            };
            // In a part of a step the car stands as the game has it there, and not as it was recorded.
            let is_recorded = matches!(seen.who, Who::Ghost(_)) && phase.is_none();
            springs(ui, seen, stands, is_recorded);
            crashes(ui);
            special(ui, seen, stands);
        }
        self.lab.feels = is_open;
    }
}

fn lines(ui: &mut egui::Ui) {
    title(ui, "Lines, and no box around the car");
    say(
        ui,
        "The game does not feel the track with the shape you see, but with lines. \"Hit lines\" above shows them. What no line meets, the car goes through.",
    );
    say(
        ui,
        "4 wheel lines: down through each wheel, from 1.5 m above its lowest point to 1.2 m below it. They find the road and press the springs.",
    );
    say(
        ui,
        "4 body lines: from inside the car, under the roof, out to four corners near the wheels. If one meets the road, a wall or anything else that can be hit, that is a crash.",
    );
}

fn springs(ui: &mut egui::Ui, seen: &SeenStep, stands: bool, is_recorded: bool) {
    let Some(world) = &seen.world else { return };
    let car = &world.car;
    let metres = |raw: i32| to_f64(raw) as f32;
    let lift = metres(car.numbers.wheel_travel_visual_max).max(0.0);
    let most = metres(car.numbers.wheel_travel_phys / 2);
    let size = Size {
        radius: metres(car.wheel_radius[0]),
        // Within the drawing, whatever car it is.
        room: (metres(car.corners[0][1]) - metres(car.wheels[0][1]) + metres(car.wheel_radius[0]))
            .clamp(0.0, 1.1),
        lift: if is_recorded {
            lift.min(RECORDED)
        } else {
            lift
        },
    };
    title(ui, "Wheels are springs");
    say(
        ui,
        format!(
            "A wheel is not solid. How deep the game has it in the road is how far its spring is pressed: the deeper, the harder it pushes, up to {}. The picture hides some of that: it lifts the wheel into the car, by {} at most. Deeper than that, you see it in the road.{}",
            cm(most.into()),
            cm(lift.into()),
            if is_recorded {
                format!(
                    " A recorded ghost's wheels are lifted by {} at most.",
                    cm(RECORDED.into())
                )
            } else {
                String::new()
            }
        ),
    );
    // While the race runs nobody could read numbers.
    let now = if stands { deep(seen) } else { [None; 4] };
    let most = (0..4).filter_map(|i| now[i].map(|d| (d, i)));
    let most = most.max_by(|a, b| a.0.total_cmp(&b.0));
    let (deep, of) = match most.filter(|(d, _)| *d >= SEEN_FROM) {
        Some((d, i)) => (d, format!("The {} wheel in this step:", PLACES[i])),
        None => (EXAMPLE, format!("For example, pressed by {}:", cm(EXAMPLE))),
    };
    ui.weak(of);
    ui.columns(2, |c| {
        for (ui, is_game) in c.iter_mut().zip([false, true]) {
            // Columns would stretch the words to both edges.
            let layout = egui::Layout::top_down(egui::Align::LEFT);
            ui.with_layout(layout, |ui| {
                ui.strong(if is_game { "This game" } else { "A real car" });
                picture(ui, &size, deep as f32, is_game);
                say(
                    ui,
                    if is_game {
                        let hidden = deep.min(size.lift.into());
                        format!(
                            "The spring is pressed by {}. You see about {} of the wheel in the road.",
                            cm(deep),
                            cm(deep - hidden)
                        )
                    } else {
                        format!(
                            "The wheel stays on the road, and its spring gets {} shorter.",
                            cm(deep)
                        )
                    },
                );
            });
        }
    });
    if stands {
        let one = |i: usize| match now[i] {
            Some(d) => format!("{} {}", PLACES[i], cm(d)),
            None => format!("{} in the air", PLACES[i]),
        };
        ui.weak(format!(
            "Pressed in this step: {}.",
            [0, 1, 2, 3].map(one).join(", ")
        ));
    }
    say(
        ui,
        "There is damping, too, against bobbing: while the car goes up, it pushes down. The game has one for the whole car. The arrows of the springs share it out among the wheels on the ground, so the arrow of a wheel that is hardly pressed can point down. It does not tilt the car: only the springs do.",
    );
    let nose = egui::RichText::new(format!(
        "Drawn level: then the front corners of the body are {} above the lowest point of the wheels. With the nose down they have less room.",
        cm(size.room.into())
    ));
    say(ui, nose.weak());
}

/// One wheel and the body beside it, on a level road: pressed by as much in both drawings.
fn picture(ui: &mut egui::Ui, size: &Size, deep: f32, is_game: bool) {
    let wide = ui.available_width();
    // The drawing is 2.4 m wide: 1.35 m above the road, 0.65 m below it.
    let m = wide / 2.4;
    let deep = deep.min(0.65);
    let (rect, _) = ui.allocate_exact_size(vec2(wide, 2.0 * m), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let at = |x: f32, up: f32| pos2(rect.left() + x * m, rect.top() + (1.35 - up) * m);
    let below = Rect::from_min_max(at(0.0, 0.0), rect.max);
    let in_the_road = p.with_clip_rect(below.intersect(p.clip_rect()));
    let [r, g, b] = force_color(Force::Springs);
    let spring = Color32::from_rgb(r, g, b);
    p.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
    p.rect_filled(below, 0.0, ROAD.gamma_multiply(0.25));
    // A real body lies on the road at last; the game's goes into it.
    let down = if is_game { deep } else { deep.min(size.room) };
    let (wheel, radius) = (0.5, size.radius * m);
    let lifted = if is_game { deep.min(size.lift) } else { deep };
    let sunk = if is_game { deep - lifted } else { 0.0 };
    p.circle_filled(at(wheel, size.radius - sunk), radius, TYRE);
    let bar = Rect::from_min_max(at(0.1, 1.3 - down), at(2.3, 1.15 - down));
    let block = Rect::from_min_max(at(1.1, 1.3 - down), at(2.3, size.room - down));
    for part in [bar, block] {
        p.rect_filled(part, 0.0, BODY);
        in_the_road.rect_filled(part, 0.0, STRUCK);
    }
    if is_game {
        let felt = at(wheel, size.radius - deep);
        in_the_road.circle_filled(felt, radius, spring.gamma_multiply(0.55));
        p.circle_stroke(felt, radius, Stroke::new(1.0, spring));
        let (top, foot) = (at(1.0, 0.0), at(1.0, -deep));
        p.line_segment([top, foot], Stroke::new(3.0, spring));
    } else {
        let coil = coil(at(wheel, 1.15 - down), at(wheel, size.radius), 0.12 * m);
        p.line(coil, Stroke::new(2.5, spring));
    }
    p.line_segment(
        [below.left_top(), below.right_top()],
        Stroke::new(1.5, ROAD),
    );
}

fn coil(from: Pos2, to: Pos2, half: f32) -> Vec<Pos2> {
    const TURNS: usize = 9;
    (0..=TURNS)
        .map(|i| {
            let side = match i {
                0 | TURNS => 0.0,
                i if i % 2 == 0 => half,
                _ => -half,
            };
            from.lerp(to, i as f32 / TURNS as f32) + vec2(side, 0.0)
        })
        .collect()
}

fn crashes(ui: &mut egui::Ui) {
    title(ui, "The body has no springs");
    say(
        ui,
        "In every step in which a body line meets something, the car loses the part of its speed that goes into it, and bounces off a little. Then 6.5 % of all that is left goes, too, also of the speed ahead. (The Desert car keeps its speed up and down. A car that rests on its roof loses none of the 6.5 %.)",
    );
    say(
        ui,
        "For a moment the car is also pushed away from what it hit. That push fades by 5 % in a step. The display counts it, so it can show much less than the car's own speed.",
    );
}

fn special(ui: &mut egui::Ui, seen: &SeenStep, stands: bool) {
    let sent = |is: fn(RayKind) -> bool| seen.felt().iter().any(|f| is(f.ray.kind));
    // Of a ghost without buttons nobody knows which lines there were.
    let is_known = stands && matches!(seen.known, Known::Exact(_));
    let now = |is: bool| {
        if is_known && is {
            " That is so in this step."
        } else {
            ""
        }
    };
    title(ui, "Where it is different");
    let no_body = !sent(|k| matches!(k, RayKind::Corner(_)));
    say(
        ui,
        format!(
            "In a loop there are no body lines, and in a half loop none after 6 steps: nothing is a crash there.{}",
            now(no_body)
        ),
    );
    let held = sent(|k| k == RayKind::Loop);
    say(
        ui,
        format!(
            "In both, one more line goes 1 m down from the car and holds it to the track.{}",
            now(held)
        ),
    );
    let roof = sent(|k| k == RayKind::Roof);
    say(
        ui,
        format!(
            "Upside down, one more line goes 2 m out through the roof and finds what the car lies on.{}",
            now(roof)
        ),
    );
    if let Some(world) = &seen.world {
        let ahead = to_f64(trigger_look_ahead(world.car.car));
        say(
            ui,
            format!(
                "Checkpoints and the finish do not ask for the car's shape either. They count when a single point goes through them: {ahead} m from the car's middle, the way it moves."
            ),
        );
    }
}
