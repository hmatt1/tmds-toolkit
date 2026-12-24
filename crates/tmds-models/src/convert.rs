//! The models of a race with its colours: what a file is used as, the start's lamps, and the ground, which the game draws itself.

use std::collections::HashMap;
use std::rc::Rc;

use tmds_core::nsbmd::{Nsbmd, bind};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{self as core, TimeOfDay};
use tmds_render::presets::{Lamps, Preset, RaceConfig, SlotColors, apply_lamps, is_lamp_material};
use tmds_render::{self as tr, Rgb5, track as rt};

use crate::adapter::{self, AdaptCache, LampRule, ModelFiles};
use crate::place::{Bounds, extend};

/// The race's colours for an environment and time of day (`config/tracks`, §4.2) as the renderer's preset input.
pub fn race_config(p: &core::ScenePreset) -> RaceConfig {
    let c = |v: [i32; 3]| Rgb5::from_fx(v[0], v[1], v[2]);
    RaceConfig {
        car_slot: SlotColors {
            ambient: c(p.material0_ambient),
            diffuse: c(p.material0_diffuse),
            specular: c(p.material0_specular),
            light_mask: core::SLOT0_LIGHT_MASK,
        },
        track_slot: SlotColors {
            ambient: c(p.material1_ambient),
            diffuse: c(p.material1_diffuse),
            specular: c(p.material1_specular),
            light_mask: core::SLOT1_LIGHT_MASK,
        },
        fog_color: c(p.fog_color),
    }
}

/// The race's colours of each environment by day, for showing single models and blocks. `read` gives a game file's
/// bytes by game path.
///
/// # Errors
/// `config/tracks` is missing or cannot be read.
pub fn race_colours(read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<[RaceConfig; 3], String> {
    let path = core::TRACKS_CONFIG_PATH;
    let bytes = read(path).ok_or_else(|| format!("{path}: not in the game's files"))?;
    let ev = core::evaluate_chunk(path, &bytes).map_err(|e| e.to_string())?;
    let mut out = [RaceConfig::default(); 3];
    for env in Environment::ALL {
        let p = core::read_preset(&ev, env, TimeOfDay::Day).map_err(|e| e.to_string())?;
        out[env.index()] = race_config(&p);
    }
    Ok(out)
}

/// How a model file is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Use {
    /// The sky.
    Sky,
    /// Only the file's widest texture, on the code-drawn ground (§4.4).
    Ground,
    /// Surroundings, pieces, pillars.
    Model,
    /// The start piece, with its lamps (§5.4).
    StartGate,
}

/// A model to convert and upload once.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Spec {
    /// The `.nsbmd` game path, lower case.
    pub path: String,
    pub usage: Use,
}

/// The start's lamps before the countdown and in its first two seconds, in the last one, and once the cars may go
/// (`RaceState::updateCountdown`).
const RED: Lamps = Lamps {
    lamp0: 13,
    lamp1: 0,
    lamp2: 0,
};
const AMBER: Lamps = Lamps {
    lamp0: 0,
    lamp1: 13,
    lamp2: 0,
};
const GREEN: Lamps = Lamps {
    lamp0: 0,
    lamp1: 0,
    lamp2: 13,
};

/// A start piece's materials with the red lamp, the amber one and the green one.
pub fn with_lamps(materials: &[tr::Material]) -> [Vec<tr::Material>; 3] {
    [RED, AMBER, GREEN].map(|lamps| {
        let mut all = materials.to_vec();
        apply_lamps(&lamps, &mut all);
        all
    })
}

/// A converted model, ready to upload.
pub struct Converted {
    pub model: tr::RenderModel,
    /// A start piece with lamps (not every one has them): the model's materials with the amber lamp, and with the green one. The model
    /// itself has the red one.
    pub lit: Option<[Vec<tr::Material>; 2]>,
    /// Bounds in model space.
    pub bounds: Option<Bounds>,
    /// Problems worth showing (a shape that cannot be decoded, a texture not found, ...).
    pub problems: Vec<String>,
}

/// Parsed files of a load context, by name.
type Context = Rc<Vec<(String, Nsbmd)>>;

/// Converts models, keeping the parsed load-context files (an environment's texture batch) between them: every
/// piece of a track needs the same one.
#[derive(Default)]
pub struct Converter {
    contexts: HashMap<Vec<String>, Context>,
}

impl Converter {
    fn context(
        &mut self,
        path: &str,
        read: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Result<Context, String> {
        let names = bind::game_load_context(path);
        if let Some(c) = self.contexts.get(&names) {
            return Ok(Rc::clone(c));
        }
        let mut files = Vec::with_capacity(names.len());
        for n in &names {
            let p = format!("graphics/{n}.nsbmd");
            let bytes = read(&p).ok_or_else(|| format!("{p}: not in the game's files"))?;
            files.push((
                n.clone(),
                Nsbmd::parse(&bytes).map_err(|e| format!("{p}: {e}"))?,
            ));
        }
        // One environment's batch at a time: another track's environment replaces it.
        if !names.is_empty() {
            self.contexts.retain(|k, _| k.is_empty());
        }
        let c = Rc::new(files);
        self.contexts.insert(names, Rc::clone(&c));
        Ok(c)
    }

    /// Converts one model with the race's colours and the ground's. `read` gives a game file's bytes by game path.
    ///
    /// # Errors
    /// A missing or unreadable file, or a model the renderer refuses.
    pub fn convert(
        &mut self,
        (config, ground): (RaceConfig, Rgb5),
        spec: &Spec,
        read: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Result<Converted, String> {
        let path = spec.path.as_str();
        let fail = |e: String| format!("{path}: {e}");
        let bytes = read(path).ok_or_else(|| fail("not in the game's files".into()))?;
        let file = Nsbmd::parse(&bytes).map_err(|e| fail(e.to_string()))?;
        let context = self.context(path, read)?;
        let lamps = if spec.usage == Use::StartGate {
            LampRule::StartGate
        } else {
            LampRule::None
        };
        let adapted = adapter::adapt_with(
            &ModelFiles {
                name: path,
                file: &file,
                context: context.as_slice(),
            },
            &Preset::Race(config),
            lamps,
            &HashMap::new(),
            &mut AdaptCache::default(),
        )
        .map_err(|e| fail(e.to_string()))?;
        let mut lit = None;
        let mut model = adapted.model;
        let lamps = model.materials.iter().any(|m| is_lamp_material(&m.name));
        if spec.usage == Use::StartGate && lamps {
            let [red, amber, green] = with_lamps(&model.materials);
            model.materials = red;
            lit = Some([amber, green]);
        }
        let mut problems: Vec<String> = adapted.errors.iter().map(|e| fail(e.clone())).collect();
        if adapted.errors_suppressed > 0 {
            problems.push(fail(format!("{} more errors", adapted.errors_suppressed)));
        }
        for t in &adapted.unresolved {
            problems.push(fail(format!("texture {} not found", t.to_text())));
        }
        if spec.usage != Use::Ground {
            return Ok(Converted {
                model,
                lit,
                bounds: adapted.bounds,
                problems,
            });
        }
        // The game takes the model's widest bound texture (`particleContextFindTexture`) and draws its own quads.
        let mut widest: Option<tr::RgbaTexture> = None;
        for t in model.textures {
            if widest.as_ref().is_none_or(|w| t.width > w.width) {
                widest = Some(t);
            }
        }
        if widest.is_none() {
            problems.push(fail("no texture for the ground".into()));
        }
        let model = rt::ground_model(widest, ground);
        let mut bounds = None;
        for m in &model.meshes {
            for v in m.primitives.iter().flat_map(|p| &p.vertices) {
                let q = tr::math::transform_point(v.position, &m.matrix);
                extend(&mut bounds, [q[0], q[1], q[2]]);
            }
        }
        Ok(Converted {
            model,
            lit,
            bounds,
            problems,
        })
    }
}
