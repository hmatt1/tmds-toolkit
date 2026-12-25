//! A track's models at one time of day: loading them, and where each is drawn.

use std::collections::HashMap;
use std::rc::Rc;

use tmds_core::tracks::{self as core, TimeOfDay};
use tmds_render::{self as tr, Camera, DrawInstance, ModelTransform, Renderer};
use web_time::{Duration, Instant};

use super::in_place::{Stand, Worn};
use super::order::{DrawOrder, Order};
use super::scene::{self, Bounds, Converter, Lamp, Motion, Plan};
use crate::cars::draw::Read;

/// A converted and (with a GPU) uploaded model.
pub struct Loaded {
    /// Not shown at all: it could not be read, converted or uploaded (`problems` says why).
    pub failed: bool,
    pub gpu: Option<tr::GpuModel>,
    /// The start piece's materials with the other lamps ([`tmds_models::Converted::lit`]).
    pub lit: Option<[Vec<tr::Material>; 2]>,
    pub bounds: Option<Bounds>,
    pub problems: Vec<String>,
    pub stats: tr::ModelStats,
}

/// A track's models and draws at one time of day.
pub struct Stage {
    pub time_of_day: TimeOfDay,
    pub plan: Plan,
    /// The order of the plan's draws for the last camera ([`Stage::set_order`]).
    order: DrawOrder,
    /// One per spec; `None` until loaded.
    pub models: Vec<Option<Rc<Loaded>>>,
    /// The next spec to load.
    pub next: usize,
    /// The box around everything but the sky, and the sky's horizontal radius, of what has loaded.
    pub world: Option<Bounds>,
    pub sky_radius: f32,
    /// Which lamp of the start is lit.
    pub lamp: Lamp,
    /// The piece that is only held where it would stand, by its place in [`Plan::pieces`]. It can be seen through.
    pub held: Option<usize>,
    /// The materials of its models for that, by the model.
    faint: HashMap<usize, Vec<tr::Material>>,
    /// The blocks of one's own that the track carries, in this light and at these pieces ([`super::hills`]).
    pub worn: Vec<Worn>,
    /// Why some of them are not seen, for the person: the game's are there then.
    pub unworn: Option<String>,
}

/// How much of a held piece is seen, of 31.
const FAINT: u8 = 19;
/// No model of the game has this polygon ID: of all that is translucent, only a piece's own parts don't show through it.
const FAINT_ID: u8 = 61;

/// The materials of something that is only held.
pub fn faint(materials: &[tr::Material]) -> Vec<tr::Material> {
    let mut all = materials.to_vec();
    for m in &mut all {
        m.alpha = (u32::from(m.alpha) * u32::from(FAINT) / 31) as u8;
        (m.polygon_id, m.translucent_depth_update) = (FAINT_ID, true);
    }
    all
}

impl Stage {
    pub fn new(plan: Plan, time_of_day: TimeOfDay) -> Self {
        Self {
            time_of_day,
            models: vec![None; plan.specs.len()],
            next: 0,
            world: None,
            sky_radius: 0.0,
            lamp: Lamp::Red,
            held: None,
            faint: HashMap::new(),
            worn: Vec::new(),
            unworn: None,
            order: DrawOrder::default(),
            plan,
        }
    }

    /// The same track once more, with the models that are there: they are on the GPU once.
    pub fn shared(&self) -> Self {
        Self {
            models: self.models.clone(),
            next: self.next,
            world: self.world,
            sky_radius: self.sky_radius,
            worn: self.worn.clone(),
            unworn: self.unworn.clone(),
            ..Self::new(self.plan.clone(), self.time_of_day)
        }
    }

    /// Takes over the models another stage has already loaded with the same colours, where this one has none yet. Failed
    /// ones are left out, so they are tried again.
    pub fn reuse(&mut self, old: &Stage) {
        // A model's materials depend on the colours only, so equal colours and an equal spec mean an equal model.
        if (self.plan.config, self.plan.ground_color) != (old.plan.config, old.plan.ground_color) {
            return;
        }
        let have: HashMap<&scene::Spec, &Rc<Loaded>> = old
            .plan
            .specs
            .iter()
            .zip(&old.models)
            .filter_map(|(s, m)| m.as_ref().filter(|m| !m.failed).map(|m| (s, m)))
            .collect();
        for (s, slot) in self.plan.specs.iter().zip(&mut self.models) {
            if slot.is_none() {
                *slot = have.get(s).map(|m| Rc::clone(m));
            }
        }
        self.measure();
    }

    /// The models of the held piece, and those that are only waiting for it.
    pub fn held_specs(&self) -> Vec<scene::Spec> {
        let is_held = |o: Order| matches!(o, Order::Piece(i) if Some(i) == self.held);
        let drawn = |i: usize| self.plan.draws.iter().filter(move |d| d.spec == i);
        let all = self.plan.specs.iter().enumerate();
        let wanted = |(i, _): &(usize, &scene::Spec)| drawn(*i).all(|d| is_held(d.order));
        all.filter(wanted).map(|(_, s)| s.clone()).collect()
    }

    /// Leaves out the models whose upload turned out to have failed (on the web that is known later, when another track may
    /// already use the model). Whether there were any.
    pub fn drop_failed(&mut self) -> bool {
        let mut any = false;
        for (spec, slot) in self.plan.specs.iter().zip(&mut self.models) {
            let Some(m) = slot else { continue };
            let Some(e) = m.gpu.as_ref().and_then(|g| g.work().error()) else {
                continue;
            };
            let mut problems = m.problems.clone();
            problems.push(format!("{}: {e}", spec.path));
            *slot = Some(Rc::new(Loaded {
                failed: true,
                gpu: None,
                lit: None,
                bounds: m.bounds,
                problems,
                stats: m.stats,
            }));
            any = true;
        }
        if let Some(e) = self.worn.iter().find_map(Worn::error) {
            log::warn!("the look of a block of somebody's own on a track: {e}");
            self.worn.retain(|w| w.error().is_none());
            self.unworn = Some(super::hills::FLAT.into());
            any = true;
        }
        any
    }

    /// How many different models could not be loaded.
    pub fn failed(&self) -> usize {
        self.models.iter().flatten().filter(|m| m.failed).count()
    }

    pub fn is_loaded(&self) -> bool {
        self.next >= self.plan.specs.len()
    }

    /// Converts and, with a renderer, uploads the next models, for at most `budget` (at least one).
    pub fn load(
        &mut self,
        converter: &mut Converter,
        read: Read<'_>,
        mut renderer: Option<&mut Renderer>,
        budget: Duration,
    ) {
        let start = Instant::now();
        while let Some(spec) = self.plan.specs.get(self.next) {
            let slot = &mut self.models[self.next];
            self.next += 1;
            if slot.is_some() {
                continue;
            }
            let mut loaded = Loaded {
                failed: false,
                gpu: None,
                lit: None,
                bounds: None,
                problems: Vec::new(),
                stats: tr::ModelStats::default(),
            };
            match converter.convert(self.plan.colours(), spec, read) {
                Ok(c) => {
                    loaded.bounds = c.bounds;
                    loaded.lit = c.lit;
                    loaded.problems = c.problems;
                    // Natively the GPU's own errors are known at once: a model whose buffers could not be made is left
                    // out, or it would spoil every frame. On the web [`Stage::drop_failed`] does that when they arrive.
                    let up = tr::validate_model(&c.model)
                        .map_err(|e| e.to_string())
                        .and_then(|s| {
                            loaded.stats = s;
                            let Some(r) = renderer.as_deref_mut() else {
                                return Ok(None);
                            };
                            let m = r.upload(&c.model).map_err(|e| e.to_string())?;
                            m.work().error().map_or(Ok(Some(m)), Err)
                        });
                    match up {
                        Ok(m) => loaded.gpu = m,
                        Err(e) => {
                            loaded.failed = true;
                            loaded.problems.push(format!("{}: {e}", spec.path));
                        }
                    }
                }
                Err(e) => {
                    loaded.failed = true;
                    loaded.problems.push(e);
                }
            }
            *slot = Some(Rc::new(loaded));
            if start.elapsed() >= budget {
                break;
            }
        }
        self.measure();
    }

    /// Recomputes the scene's box and the sky's radius from the loaded models.
    fn measure(&mut self) {
        self.world = None;
        self.sky_radius = 0.0;
        for d in &self.plan.draws {
            let Some(b) = self.models[d.spec].as_ref().and_then(|m| m.bounds) else {
                continue;
            };
            match &d.motion {
                Motion::Fixed(t) => scene::extend_box(&mut self.world, b, t),
                Motion::Ground => {
                    scene::extend_box(&mut self.world, b, &ModelTransform::default());
                }
                Motion::Sky => {
                    let s = tr::track::sky_scale();
                    let x = b.0[0].abs().max(b.1[0].abs()) * s[0];
                    let z = b.0[2].abs().max(b.1[2].abs()) * s[2];
                    self.sky_radius = x.max(z);
                }
            }
        }
    }

    /// The transform of a draw for a camera.
    fn transform(
        &self,
        m: &Motion,
        camera: &Camera,
        sky_angle: Option<i32>,
        sky_scale: f32,
    ) -> ModelTransform {
        match m {
            Motion::Fixed(t) => *t,
            Motion::Ground => tr::track::ground_transform(camera.eye[1]),
            Motion::Sky => {
                let angle = sky_angle.unwrap_or(self.plan.sky_angle);
                let (s, c) = core::fx::sin_cos_folded(angle).unwrap_or((0, 4096));
                let mut t = tr::track::sky_transform(camera.eye, s, c);
                t.scale = t.scale.map(|v| v * sky_scale);
                t
            }
        }
    }

    /// Puts the draws in the game's order for a car (or a camera) at `from`; `game`: as the game's camera sees them.
    /// Nothing to do when neither has changed.
    pub fn set_order(&mut self, from: [f32; 3], game: bool) {
        let draws = &self.plan.draws;
        self.order.update(
            draws.len(),
            |i| draws[i].order,
            &self.plan.pieces,
            from,
            game,
        );
        self.make_faint();
    }

    /// The materials of the held piece, once its models are there.
    fn make_faint(&mut self) {
        let Some(held) = self.held else { return };
        let draws = self.plan.draws.iter();
        for d in draws.filter(|d| d.order == Order::Piece(held)) {
            let gpu = self.models[d.spec].as_ref().and_then(|m| m.gpu.as_ref());
            let Some(gpu) = gpu.filter(|_| !self.faint.contains_key(&d.spec)) else {
                continue;
            };
            let all = faint(gpu.materials());
            self.faint.insert(d.spec, all);
        }
    }

    /// The instances of the models loaded so far, in the order last set, with `cars` (their `drawOrder` first, in that order)
    /// where the game draws them: after the backdrop of the same value, before every piece (cars.md §2.7).
    /// `others`: what stands in the place of the game's models, and at which draws.
    pub fn instances<'a>(
        &'a self,
        camera: &Camera,
        sky_angle: Option<i32>,
        sky_scale: f32,
        cars: Vec<(u8, DrawInstance<'a>)>,
        others: &[Stand<'a>],
    ) -> Vec<DrawInstance<'a>> {
        let mut out = Vec::with_capacity(self.plan.draws.len() + cars.len());
        let mut cars = cars.into_iter().peekable();
        for &i in self.order.draws() {
            let Some(d) = self.plan.draws.get(i) else {
                continue;
            };
            let until = match d.order {
                Order::Backdrop(v) => v,
                Order::Piece(_) => u8::MAX,
            };
            while let Some((_, car)) = cars.next_if(|(order, _)| *order < until) {
                out.push(car);
            }
            if let Some(m) = &self.models[d.spec]
                && let Some(gpu) = &m.gpu
            {
                let place = self.transform(&d.motion, camera, sky_angle, sky_scale);
                let is_held = matches!(d.order, Order::Piece(i) if Some(i) == self.held);
                if let Some(other) = others.iter().find(|s| s.draws.contains(&i)) {
                    let is_gate = self.plan.specs[d.spec].usage == scene::Use::StartGate;
                    let gate = is_gate.then_some((m, self.lamp));
                    out.extend(match is_held {
                        true => other.who.held(place),
                        false => other.who.instances(place, gate),
                    });
                    continue;
                }
                let lit = m.lit.as_ref();
                let faint = self.faint.get(&d.spec).filter(|_| is_held);
                out.push(DrawInstance {
                    materials: match self.lamp {
                        _ if faint.is_some() => faint.map(Vec::as_slice),
                        Lamp::Red => None,
                        Lamp::Amber => lit.map(|[amber, _]| amber.as_slice()),
                        Lamp::Green => lit.map(|[_, green]| green.as_slice()),
                    },
                    ..DrawInstance::new(gpu, place)
                });
            }
        }
        out.extend(cars.map(|(_, car)| car));
        out
    }
}

#[cfg(test)]
mod tests {
    use tmds_core::pieces::Environment;

    use super::*;
    use crate::tracks::scene::Use;

    #[test]
    fn the_sky_steps_as_in_tmds_core() {
        let preset = core::ScenePreset {
            sky_spin_speed: 3,
            ..Default::default()
        };
        let sky = core::Scene::new(Environment::Stadium, TimeOfDay::Day, preset)
            .expect("a scene")
            .sky;
        let full = tr::track::SKY_FULL_TURN;
        for a in [0, 1, full - 4, full - 3, full - 1, full, -5] {
            assert_eq!(
                tr::track::advance_sky_angle(a, sky.spin_per_frame),
                sky.next_angle(a),
                "{a}"
            );
        }
    }

    #[test]
    fn stages_share_models_only_with_equal_colours() {
        let spec = |p: &str| scene::Spec {
            path: p.into(),
            usage: Use::Model,
        };
        let plan = |names: &[&str], fog: u8| Plan {
            specs: names.iter().map(|n| spec(n)).collect(),
            draws: Vec::new(),
            pieces: Vec::new(),
            config: tr::presets::RaceConfig {
                fog_color: tr::Rgb5::gray(fog),
                ..Default::default()
            },
            ground_color: tr::Rgb5::WHITE,
            sky_angle: 0,
            sky_spin: 0,
        };
        let mut old = Stage::new(plan(&["a", "b"], 20), TimeOfDay::Day);
        let loaded = |failed| {
            Some(Rc::new(Loaded {
                failed,
                gpu: None,
                lit: None,
                bounds: None,
                problems: Vec::new(),
                stats: tr::ModelStats::default(),
            }))
        };
        old.models[1] = loaded(false);
        let mut same = Stage::new(plan(&["b", "a", "c"], 20), TimeOfDay::Day);
        same.reuse(&old);
        let have: Vec<bool> = same.models.iter().map(Option::is_some).collect();
        assert_eq!(have, [true, false, false], "only b was loaded");
        let mut other = Stage::new(plan(&["b"], 21), TimeOfDay::Set);
        other.reuse(&old);
        assert!(other.models[0].is_none(), "other colours, other materials");

        // From two stages, as when a track is changed while it loads: the second, which has nothing, takes nothing
        // away.
        let empty = Stage::new(plan(&["a", "b"], 20), TimeOfDay::Day);
        let mut both = Stage::new(plan(&["b"], 20), TimeOfDay::Day);
        both.reuse(&old);
        both.reuse(&empty);
        assert!(both.models[0].is_some());
        // A failed model is tried again, not kept.
        let mut broken = Stage::new(plan(&["a", "b"], 20), TimeOfDay::Day);
        broken.models = vec![loaded(true), loaded(false)];
        assert_eq!(broken.failed(), 1);
        let mut again = Stage::new(plan(&["a", "b"], 20), TimeOfDay::Day);
        again.reuse(&broken);
        let have: Vec<bool> = again.models.iter().map(Option::is_some).collect();
        assert_eq!(have, [false, true]);
    }
}
