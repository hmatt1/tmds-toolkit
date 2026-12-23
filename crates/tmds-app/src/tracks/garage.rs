//! The cars of the ghosts on the GPU, shared by all ghosts and by the tracks opened one after another: at most the two looks
//! of one environment's car in one light, and that car's paints (a ghost wears one of 13 skins).

use std::collections::HashMap;

use tmds_core::cars::{CarParts, Look};
use tmds_core::pieces::Environment;
use tmds_render::presets::{Preset, RaceConfig};
use tmds_render::{DrawInstance, Renderer};

use crate::cars::draw::{self, CarDraw, CarModel, Paint, Read};

/// The look of a ghost's car.
pub fn look(detailed: bool) -> Look {
    if detailed {
        Look::RaceNear
    } else {
        Look::RaceFar
    }
}

/// A ghost's car in a frame.
#[derive(Clone, Copy)]
pub struct Placed {
    pub skin: u8,
    pub parts: CarParts,
    pub shadow: bool,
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

    /// The model for a look and a light or, until that is loaded, the one shown before it.
    fn shown(&self, config: RaceConfig, detailed: bool) -> Option<&CarModel> {
        let [want, other] = [detailed, !detailed].map(|d| self.models[usize::from(d)].as_ref());
        let right = |m: &&(RaceConfig, CarModel)| m.0 == config;
        let all = [want.filter(right), other.filter(right), want, other];
        all.into_iter().flatten().next().map(|(_, m)| m)
    }

    /// The draws of the cars of `env` with their `drawOrder`, in the game's order.
    pub fn draws<'a, 'p>(
        &'a self,
        env: Option<Environment>,
        config: RaceConfig,
        detailed: bool,
        cars: impl IntoIterator<Item = &'p Placed>,
    ) -> Vec<(u8, DrawInstance<'a>)> {
        let model = self.shown(config, detailed).filter(|_| self.env == env);
        let Some(model) = model else {
            return Vec::new();
        };
        draw::draws(cars.into_iter().map(|c| CarDraw {
            model,
            paint: self.paints.get(&c.skin).and_then(|p| p.image.as_ref()),
            parts: &c.parts,
            materials: None,
            shadow: c.shadow,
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
