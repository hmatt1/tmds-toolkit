//! The cars on the GPU, shared by all that drive and by the tracks opened one after another: at most the two looks
//! of one environment's car in one light, and that car's paints.

use std::collections::HashMap;

use tmds_core::cars::{CarParts, Look};
use tmds_core::pieces::Environment;
use tmds_render::presets::{Preset, RaceConfig};
use tmds_render::{DrawInstance, Renderer};

use crate::cars::draw::{self, CarDraw, CarModel, Glass, Paint, Read};

/// A car in a frame.
#[derive(Clone, Copy)]
pub struct Car {
    pub skin: u8,
    pub parts: CarParts,
    pub shadow: bool,
    /// How solid it is, in percent.
    pub solid: u8,
}

impl Car {
    /// How far it is from a place in u, squared.
    fn far(&self, from: [f32; 3]) -> f32 {
        let at = self.parts.body.m[3].map(|v| v as f32 / 4096.0);
        (0..3).map(|k| (at[k] - from[k]).powi(2)).sum()
    }
}

/// The look of a car in a race.
pub fn look(detailed: bool) -> Look {
    if detailed {
        Look::RaceNear
    } else {
        Look::RaceFar
    }
}

/// Each car with how it is drawn if it can be seen through.
fn numbered<'p>(
    cars: impl IntoIterator<Item = &'p Car>,
) -> impl Iterator<Item = (&'p Car, Option<Glass>)> {
    let mut thin = 0;
    cars.into_iter().map(move |c| {
        let glass = Glass::new(c.solid, thin);
        thin += usize::from(glass.is_some());
        (c, glass)
    })
}

/// The cars, those that can be seen through by how far they are from `eye`: what is behind one shines through it.
pub fn far_first(cars: &[Car], eye: [f32; 3]) -> Vec<Car> {
    let (mut all, mut thin): (Vec<Car>, Vec<Car>) =
        cars.iter().partition(|c| Glass::new(c.solid, 0).is_none());
    thin.sort_by(|a, b| b.far(eye).total_cmp(&a.far(eye)));
    all.append(&mut thin);
    all
}

#[derive(Default)]
pub struct Garage {
    env: Option<Environment>,
    /// By [`look`]: simple, detailed; each with the light it was made for.
    models: [Option<(RaceConfig, CarModel)>; 2],
    paints: HashMap<u8, Paint>,
}

impl Garage {
    /// Loads one thing that is missing for cars with these skins in this light; whether there was one. What another
    /// environment needed is freed first; the cars in another light only when the new one is there, so that it can be shown
    /// until then ([`Garage::draws`]).
    pub fn step(
        &mut self,
        env: Environment,
        config: RaceConfig,
        detailed: bool,
        skins: impl IntoIterator<Item = u8>,
        read: Read<'_>,
        renderer: Option<&mut Renderer>,
    ) -> bool {
        if self.env != Some(env) {
            *self = Self {
                env: Some(env),
                ..Self::default()
            };
        }
        let i = usize::from(detailed);
        let there = self.models[i].as_ref().is_some_and(|(c, _)| *c == config);
        if !there {
            let light = Preset::Race(config);
            let model = CarModel::load(env, look(detailed), true, &light, read, renderer);
            self.models[i] = Some((config, model));
            for m in &mut self.models {
                m.take_if(|(c, _)| *c != config);
            }
            return true;
        }
        let missing = skins.into_iter().find(|s| !self.paints.contains_key(s));
        if let Some(s) = missing {
            let paint = Paint::load(env, s, look(detailed), read, renderer);
            self.paints.insert(s, paint);
        }
        missing.is_some()
    }

    /// Whether a skin has been loaded, or tried in vain.
    pub fn has_paint(&self, skin: u8) -> bool {
        self.paints.contains_key(&skin)
    }

    /// Which model is there for a look and a light or, until that is loaded, the one shown before it.
    fn shown(&self, config: RaceConfig, detailed: bool) -> Option<usize> {
        let [want, other] = [detailed, !detailed].map(usize::from);
        let is_there = |i: &usize| self.models[*i].is_some();
        let is_right = |i: &usize| self.models[*i].as_ref().is_some_and(|m| m.0 == config);
        let right = [want, other].into_iter().find(is_right);
        right.or_else(|| [want, other].into_iter().find(is_there))
    }

    /// Makes what cars that can be seen through need, before [`Garage::draws`] of the same ones.
    pub fn prepare(&mut self, config: RaceConfig, detailed: bool, cars: &[Car]) {
        let needed: Vec<Glass> = numbered(cars).filter_map(|(_, g)| g).collect();
        if needed.is_empty() {
            return;
        }
        if let Some(i) = self.shown(config, detailed)
            && let Some((_, model)) = &mut self.models[i]
        {
            model.need(&needed);
        }
    }

    /// The draws of the cars of `env` with their `drawOrder`, in the game's order. Those that can be seen through come last, in the order in which they
    /// are given: the farthest should be the first ([`far_first`]). `eye`: from where they are seen.
    pub fn draws<'a, 'p>(
        &'a self,
        env: Option<Environment>,
        config: RaceConfig,
        detailed: bool,
        (cars, eye): (impl IntoIterator<Item = &'p Car>, [f32; 3]),
    ) -> Vec<(u8, DrawInstance<'a>)> {
        let shown = self.shown(config, detailed).filter(|_| self.env == env);
        let Some((_, model)) = shown.and_then(|i| self.models[i].as_ref()) else {
            return Vec::new();
        };
        draw::draws(numbered(cars).map(|(c, glass)| CarDraw {
            model,
            paint: self.paints.get(&c.skin).and_then(|p| p.image.as_ref()),
            parts: &c.parts,
            materials: None,
            shadow: c.shadow,
            glass: glass.map(|g| (g, eye)),
        }))
    }

    /// Leaves out what turned out not to fit; whether there was anything.
    pub fn drop_failed(&mut self) -> bool {
        let mut any = false;
        for (_, m) in self.models.iter_mut().flatten() {
            any |= m.drop_failed();
        }
        for p in self.paints.values_mut() {
            any |= p.drop_failed();
        }
        any
    }

    /// Lets what failed be tried again: something else is about to be shown.
    pub fn retry(&mut self) {
        for m in &mut self.models {
            m.take_if(|(_, m)| m.problems().next().is_some());
        }
        self.paints.retain(|_, p| p.error.is_none());
    }

    /// Why cars, or parts or paints of them, are missing.
    pub fn problems(&self) -> impl Iterator<Item = &str> {
        let models = self.models.iter().flatten().flat_map(|(_, m)| m.problems());
        models.chain(self.paints.values().filter_map(|p| p.error.as_deref()))
    }

    /// Models and paints that are held.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn held(&self) -> (usize, usize) {
        (self.models.iter().flatten().count(), self.paints.len())
    }

    /// Whose car they are.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn env(&self) -> Option<Environment> {
        self.env
    }

    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn model(&self, detailed: bool) -> Option<&CarModel> {
        self.models[usize::from(detailed)].as_ref().map(|(_, m)| m)
    }
}
