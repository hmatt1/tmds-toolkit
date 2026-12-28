//! The physics lab in the Tracks view: the step that led to the picture, drawn into it ([`draw`]) and explained beside it ([`panel`]). What is known of the
//! step is the session's (`tmds-session`, `physics`); see `docs/studio/physics-lab.md`.

#![forbid(clippy::disallowed_methods)]

mod draw;
mod feels;
pub mod held;
mod panel;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(super) mod rom_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;

use eframe::egui;
use tmds_core::cars::{CarParts, CarPose, PoseSource};
use tmds_render::Camera;
use tmds_session::record::{Equation, Phase};
use tmds_session::{Force, GhostKey, Known, Placed, SeenStep, Who, forces, rolled};
use tmds_sim::math::{dot, to_f64};
use tmds_sim::{NearPieces, RayKind};

use super::TracksView;
use super::camera::Mode;
use super::garage::Car;
use super::over::{draw_label, project};
use crate::model_view::camera::Pointer;
use crate::stays::Stays;
use draw::{Tip, What, force_color};
use held::Layer;

/// What a layer of shapes was made of: the pieces, and whether they are lines and filled.
type Shapes = (NearPieces, [bool; 2]);

/// What of the lab is the view's own.
#[derive(Default)]
pub struct LabView {
    was_open: bool,
    /// The window has room for it: not a phone's.
    has_room: bool,
    /// The step that is shown, or why there is none, and what of the session it belongs to.
    seen: Option<Result<SeenStep, String>>,
    of: Option<(u64, u64, u8)>,
    equations: Vec<Equation>,
    tips: Vec<Tip>,
    camera: Option<Camera>,
    shapes: Option<Shapes>,
    /// What the game works out is shown, part by part. At first only the sentences are.
    parts: bool,
    /// How the car feels the track is explained.
    feels: bool,
    /// The equations are shown with their formulas.
    details: bool,
    /// Whose inputs are listed: its place among the step's equations.
    sources: Option<usize>,
}

impl LabView {
    /// Whether it can be opened here.
    pub fn has_room(&self) -> bool {
        self.has_room
    }

    /// How much of a step is unfolded. Whether the lab is open and what it draws is the session's.
    pub fn choices(&mut self, s: &mut Stays<'_>) {
        s.flag("tracks.physics_parts", &mut self.parts, false);
        s.flag("tracks.physics_formulas", &mut self.details, false);
        s.flag("tracks.physics_feels", &mut self.feels, false);
    }
}

impl TracksView {
    /// The panel, at the right of the picture.
    pub(super) fn lab_side(&mut self, ui: &mut egui::Ui) {
        egui::Panel::right("tracks_physics")
            .resizable(true)
            .default_size(340.0)
            .show(ui, |ui| self.lab_panel(ui));
    }

    /// Whether the lab is open and can be seen.
    pub(super) fn has_lab(&self) -> bool {
        self.lab.has_room && self.playback.state().stage.lab.is_open
    }

    /// To be called in every frame, before the panels.
    pub(super) fn begin_lab(&mut self, ui: &egui::Ui) {
        // Nor beside the fields for the thumbs.
        let by_touch = self.is_driving() && crate::touch::is_used(ui.ctx());
        self.lab.has_room =
            !crate::viewers::on_a_phone(ui) && !by_touch && self.playback.has_race();
        if !self.lab.has_room {
            // The camera then goes its own way.
            self.playback.studio.tell_no_room_for_the_lab();
        }
        let is_open = self.has_lab();
        if is_open && !self.lab.was_open {
            self.screen.render_needed = true;
            // From up there the car is a dot, and its arrows are nothing at all.
            if self.mode == Mode::Overview && !self.camera_chosen {
                self.set_mode(Mode::Follow);
            }
        }
        if !is_open && self.lab.was_open {
            self.screen.render_needed = true;
            self.screen.picture.lab.clear();
            self.lab = LabView {
                has_room: self.lab.has_room,
                parts: self.lab.parts,
                details: self.lab.details,
                feels: self.lab.feels,
                ..LabView::default()
            };
        }
        self.lab.was_open = is_open;
    }

    /// Looks into the step that the picture is about to show, if it is another one than before. For the car's own place in it, before the cars are
    /// placed.
    pub(super) fn look_into_the_step(&mut self) {
        if !self.has_lab() {
            return;
        }
        let key = self.playback.state().picture_key();
        if self.lab.of == Some(key) {
            return;
        }
        let seen = self.playback.state().look_into();
        self.lab.equations = match &seen {
            // Nobody can read them while the race runs.
            Ok(s) if self.playback.state().stands() => {
                let known = s.record().zip(s.world.as_ref());
                known.map_or_else(Vec::new, |(r, w)| r.equations(w))
            }
            _ => Vec::new(),
        };
        self.lab.seen = Some(seen.map_err(|e| e.message));
        self.lab.of = Some(key);
        self.lab.camera = None;
    }

    fn seen_step(&self) -> Option<&SeenStep> {
        self.lab.seen.as_ref()?.as_ref().ok()
    }

    /// Makes the lab's lines for this camera, if they are not there yet.
    pub(super) fn draw_the_step(&mut self, camera: &Camera) {
        if !self.has_lab() || self.lab.camera.as_ref() == Some(camera) {
            return;
        }
        let (show, phase) = {
            let s = self.playback.state();
            (s.stage.lab.overlays, s.lab_phase())
        };
        let shown = self.playback.focus_position();
        let Some(Ok(seen)) = &self.lab.seen else {
            self.screen.picture.lab.clear();
            self.lab.tips.clear();
            self.lab.shapes = None;
            self.lab.camera = Some(*camera);
            return;
        };
        // In slow motion the car glides from step to step, and its arrows with it. In a part of a step it is where that has it.
        let at = draw::fx(seen.frame(None).position);
        let shift = shown.filter(|_| phase.is_none());
        let shift = shift.map_or([0.0; 3], |p| std::array::from_fn(|k| p[k] - at[k]));
        let is_near = shift.iter().all(|v| v.abs() < 3.0);
        let shift = if is_near { shift } else { [0.0; 3] };
        let mut d = draw::step(seen, &show, phase, camera, shift);
        if show.checkpoints
            && let Some(o) = &self.opened
        {
            draw::planes(&mut d.behind, seen, &o.track);
        }
        let shapes = (show.collision || show.surface)
            .then(|| seen.near().copied())
            .flatten()
            .map(|near| (near, [show.collision, show.surface]));
        let new = (shapes != self.lab.shapes).then(|| match &shapes {
            Some((_, [lines, fill])) => draw::shapes(seen, *lines, *fill),
            None => tmds_render::LineOverlay::new(),
        });
        if let Some(new) = new {
            self.screen.put_lab(Layer::Shapes, &new);
        }
        self.lab.shapes = shapes;
        self.screen.put_lab(Layer::Behind, &d.behind);
        self.screen.put_lab(Layer::Over, &d.over);
        self.lab.tips = d.tips;
        self.lab.camera = Some(*camera);
        self.screen.render_needed = true;
    }

    /// The car where a part of the step has it, while such a part is looked at.
    fn staged(&self) -> Option<(Who, CarParts)> {
        let phase = self.playback.state().lab_phase()?;
        let seen = self.seen_step().filter(|_| self.has_lab())?;
        let car = seen.record()?.car_after(phase);
        let pose = CarPose {
            matrix: car.body.into(),
            body_roll: car.lean,
            steering: car.steering,
            // The wheels stand as the picture has them: the game rolls them once a step.
            spin: rolled(&self.playback.state(), seen.who, self.rig()?),
            compression: car.wheels.map(|w| w.compression),
        };
        let parts = self.rig()?.assemble(&pose, PoseSource::Physics).ok()?;
        Some((seen.who, parts))
    }

    /// See [`TracksView::staged`].
    pub(super) fn stage_the_ghosts(&self, cars: &mut [Placed]) {
        if let Some((Who::Ghost(key), parts)) = self.staged()
            && let Some(car) = cars.iter_mut().find(|c| c.key == key)
        {
            car.parts = parts;
        }
    }

    pub(super) fn stage_the_driver(&self, car: Option<Car>) -> Option<Car> {
        let mut car = car?;
        if let Some((Who::Driver, parts)) = self.staged() {
            car.parts = parts;
        }
        Some(car)
    }

    /// Whoever has paused their drive to look into a step can look at the car from all sides, too. When it goes on, the camera is the game's again.
    pub(super) fn can_turn_beside_the_drive(&self) -> bool {
        self.has_lab() && self.playback.state().stands()
    }

    /// With the mouse only: the arrow keys drive.
    pub(super) fn turn_beside_the_drive(&self, ui: &egui::Ui, picture: &egui::Response) {
        if !self.can_turn_beside_the_drive() {
            return;
        }
        let pointer = Pointer::read(ui, picture);
        let round = Pointer {
            turning: pointer.turning || pointer.panning,
            panning: false,
            ..pointer
        };
        let mut o = self.playback.behind();
        if o.apply(&round, 0.7, 1.0) {
            self.playback.studio.send(super::ghosts::set_behind(o));
        }
    }

    // --- over the picture -----------------------------------------------------------------------------------

    /// The key, always; and the arrows' names and numbers while the race stands.
    pub(super) fn lab_over(
        &self,
        ui: &egui::Ui,
        rect: egui::Rect,
        camera: &Camera,
        taken: &mut Vec<egui::Rect>,
    ) {
        if !self.has_lab() {
            return;
        }
        let stands = self.playback.state().stands();
        let key = self.key(ui, rect.shrink(8.0), stands);
        taken.push(key);
        if !stands {
            return;
        }
        let at = |t: &Tip| project(rect, camera, t.at);
        let places: Vec<_> = self.lab.tips.iter().map(|t| (t.what, at(t))).collect();
        for (i, t) in self.lab.tips.iter().enumerate() {
            let Some(at) = places[i].1.filter(|_| !is_crowded_out(i, &places)) else {
                continue;
            };
            let text = match t.what {
                What::Force(f, a) => format!("{} {a:.1}", f.label()),
                What::Speed(kmh) => format!("{kmh:.0} km/h"),
            };
            // Not on the arrow itself.
            let at = at + egui::vec2(0.0, if at.y < rect.center().y { -14.0 } else { 14.0 });
            taken.extend(draw_label(ui, rect, at, &text, t.color, taken));
        }
    }

    /// What the colours mean, in the upper left corner. Its rows stay where they are, so that nothing jumps while the race runs.
    fn key(&self, ui: &egui::Ui, place: egui::Rect, stands: bool) -> egui::Rect {
        let show = self.playback.state().stage.lab.overlays;
        let phase = self.playback.state().lab_phase();
        let Some(seen) = self.seen_step() else {
            return egui::Rect::from_min_size(place.min, egui::Vec2::ZERO);
        };
        let mut rows: Vec<([u8; 3], &str, Option<String>)> = Vec::new();
        if show.speed {
            let kmh = draw::velocity(seen, phase).map(|v| format!("{:.0} km/h", draw::kmh(v)));
            let kmh = kmh.filter(|_| stands);
            rows.push((draw::SPEED_COLOR, "Where it goes", kmh));
            rows.push((draw::HEADING_COLOR, "Where it looks", None));
        }
        let mut notes = Vec::new();
        if show.hit_lines && draw::has_felt(phase) {
            if seen.record().is_some() {
                let text = "Body line: a crash if it meets something";
                rows.push((draw::BODY_LINE, text, None));
            } else {
                notes.push("Body lines: unknown for this ghost".to_owned());
            }
            rows.push((draw::TOUCHES, "Wheel line: finds the road", None));
            let spring = force_color(Force::Springs);
            rows.push((spring, "So far a spring is pressed", None));
            let is_more = |k: RayKind| matches!(k, RayKind::Roof | RayKind::Loop);
            if seen.felt().iter().any(|f| is_more(f.ray.kind)) {
                let text = "Only in a loop or upside down";
                rows.push((draw::SPECIAL_LINE, text, None));
            }
        }
        match &seen.known {
            Known::Exact(r) if show.forces => {
                let all = forces(r, phase);
                for f in Force::ALL {
                    let of = || all.iter().filter(|p| p.force == f);
                    let is_usual = matches!(
                        f,
                        Force::Engine
                            | Force::Slowing
                            | Force::Grip
                            | Force::Gravity
                            | Force::Springs
                            | Force::Drag
                    );
                    if !is_usual && (!stands || of().next().is_none()) {
                        continue;
                    }
                    let sum =
                        of().fold([0.0; 3], |s, p| [0, 1, 2].map(|k| s[k] + p.acceleration[k]));
                    let size = sum.iter().map(|v| v * v).sum::<f64>().sqrt();
                    rows.push((
                        force_color(f),
                        f.legend(),
                        stands.then(|| format!("{size:.1}")),
                    ));
                }
                notes.push(format!(
                    "In m/s²: 1 m of arrow is {:.0}",
                    draw::ACCELERATION_PER_METRE
                ));
                notes.push("Two heads: longer than drawn".to_owned());
            }
            Known::Exact(_) => {}
            Known::Estimated(_) => notes.push("Forces: unknown for this ghost".to_owned()),
        }
        if stands && show.grip && seen.record().is_some_and(draw::is_grip_cut) {
            notes.push("Grip bar with an arrow: longer than drawn".to_owned());
        }
        let painter = ui.painter().with_clip_rect(place.expand(8.0));
        let font = egui::FontId::proportional(12.0);
        let white = egui::Color32::from_gray(235);
        let line = |text: &str| painter.layout_no_wrap(text.to_owned(), font.clone(), white);
        let height = font.size + 5.0;
        let notes: Vec<_> = notes.iter().map(|n| line(n)).collect();
        let widest = notes.iter().map(|n| n.size().x).fold(0.0, f32::max);
        // Room for the longest name and number, whatever they are now.
        let names = rows.iter().map(|r| line(r.1).size().x).fold(0.0, f32::max);
        let width = widest.max(names + 20.0 + font.size * 4.5) + 16.0;
        if rows.is_empty() && notes.is_empty() {
            return egui::Rect::from_min_size(place.min, egui::Vec2::ZERO);
        }
        let count = (rows.len() + notes.len()) as f32;
        let size = egui::vec2(width, count * height + 10.0);
        let card = egui::Rect::from_min_size(place.min, size);
        painter.rect_filled(card, 5.0, egui::Color32::from_black_alpha(170));
        let mut y = card.top() + 5.0;
        for ([r, g, b], name, value) in rows {
            let left = card.left() + 8.0;
            let swatch = egui::Rect::from_min_size(
                egui::pos2(left, y + height * 0.5 - 2.0),
                egui::vec2(14.0, 4.0),
            );
            painter.rect_filled(swatch, 1.0, egui::Color32::from_rgb(r, g, b));
            let middle = y + height * 0.5;
            let name = line(name);
            let at = egui::pos2(left + 20.0, middle - name.size().y * 0.5);
            painter.galley(at, name, white);
            if let Some(v) = value {
                let v = line(&v);
                let at = egui::pos2(card.right() - 8.0 - v.size().x, middle - v.size().y * 0.5);
                painter.galley(at, v, white);
            }
            y += height;
        }
        for n in notes {
            painter.galley(egui::pos2(card.left() + 8.0, y + 2.0), n, white);
            y += height;
        }
        card
    }

    /// Whose step it is, in words.
    fn whose(&self, who: Who) -> String {
        match who {
            Who::Driver => "Your drive".into(),
            Who::Ghost(key @ GhostKey::Medal(_)) => format!("{} ghost", self.playback.name(key)),
            Who::Ghost(key) => self.playback.name(key),
        }
    }
}

/// Whether the number at the arrow of the speed is another one than the display's.
fn differs_from_the_display(s: &SeenStep, phase: Option<Phase>) -> bool {
    let own = s.record().zip(draw::velocity(s, phase));
    own.is_some_and(|(r, v)| draw::kmh(v).round() as i32 != tmds_sim::math::kmh(r.shown_speed))
}

/// Whether what the car has hit in an earlier step still makes it come less far than its own speed says.
fn is_held_back(s: &SeenStep) -> bool {
    s.record().is_some_and(|r| {
        // A car that stands is not moved at all, whatever pushes it.
        let car = r.car_after(Phase::Move);
        let is_slower = |than: f64| draw::kmh(r.moving) < than - 1.0;
        !r.still && car.push != [0; 3] && is_slower(draw::kmh(car.velocity))
    })
}

/// How far a part of a step is from the whole of it, for the command.
fn stages_between(from: Option<Phase>, to: Phase) -> i32 {
    to as i32 - from.unwrap_or(Phase::Result) as i32
}

/// So near each other (points) the names of two arrows would cover each other.
const CROWD: egui::Vec2 = egui::vec2(90.0, 45.0);

/// Whether the tip of a larger force is so near on the screen, as from behind the car, that only that one is named. The key has all numbers.
fn is_crowded_out(i: usize, all: &[(What, Option<egui::Pos2>)]) -> bool {
    let (What::Force(f, size), Some(at)) = all[i] else {
        return false;
    };
    // The springs are at the wheels, and their number is that of all four.
    if f == Force::Springs {
        return false;
    }
    all.iter().enumerate().any(|(k, other)| {
        let (What::Force(f, larger), Some(there)) = *other else {
            return false;
        };
        let apart = (there - at).abs();
        let is_near = apart.x < CROWD.x && apart.y < CROWD.y;
        let counts = f != Force::Springs && (larger, i) > (size, k);
        k != i && is_near && counts
    })
}

/// Degrees between where a car goes and where it looks, as the two arrows have it: after the step, or after the part of it that is looked at.
fn slide_angle(s: &SeenStep, phase: Option<Phase>) -> f64 {
    let Some(velocity) = draw::velocity(s, phase) else {
        return 0.0;
    };
    let frame = s.frame(phase);
    let along = |way| to_f64(dot(velocity, way));
    let (side, ahead) = (along(frame.left), along(frame.forward));
    if side.hypot(ahead) < 0.5 {
        0.0
    } else {
        side.abs().atan2(ahead.abs()).to_degrees()
    }
}
