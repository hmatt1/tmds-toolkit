//! The scene beyond the pieces (`docs/formats/tracks.md` §4): the `config/tracks` preset, sky, ground plane,
//! surroundings, lights, fog and clip planes. Geometry is plain data; a renderer adapts it.

use super::TrackError;
use super::fx::{self, Mtx43};
use super::source::{TimeOfDay, env_short, ground_name};
use crate::lua::{Evaluated, Value};
use crate::pieces::Environment;

/// VFS path of the preset chunk.
pub const TRACKS_CONFIG_PATH: &str = "Scripts/config/tracks.luac";
/// Numbers per preset entry.
pub const PRESET_NUMBERS: usize = 26;
/// The sky's scale (`trackSceneLoad`): (0x1B85, 0x1800, 0x1B85) ≈ (1.72, 1.5, 1.72).
pub const SKY_SCALE: [i32; 3] = [0x1B85, 0x1800, 0x1B85];
pub const SKY_DRAW_ORDER: u8 = 11;
/// `skySpinSpeed = FX_Mul([25], 0x29)` (fx32 raw, no unit).
pub const SKY_SPIN_FACTOR: i32 = 0x29;
pub const GROUND_DRAW_ORDER: u8 = 4;
pub const SURROUNDINGS_DRAW_ORDER: u8 = 21;
/// Layer 0's camera clip planes: 1400.0 and 1.0 (fx32 raw, world units).
pub const FAR_CLIP: i32 = 0x57_8000;
pub const NEAR_CLIP: i32 = 0x1000;
/// The ground quads' polygon alpha (0..31).
pub const GROUND_ALPHA: u8 = 31;
/// Divisor from an fx32 raw colour to 5 bits (`GX_RGB(c / 132, ...)`; a plain integer).
pub const COLOR_DIVISOR: i32 = 132;
/// Fog slope as `trackSceneSetLights` passes it to `setFog` (a plain integer; nds-3d.md §9).
pub const FOG_SLOPE: i32 = 1;
/// Fog offset as `trackSceneSetLights` passes it to `setFog` (a plain integer; nds-3d.md §9).
pub const FOG_OFFSET: i32 = 0x60;
/// Light masks of material slots 0 (cars) and 1 (track and misc models).
pub const SLOT0_LIGHT_MASK: u8 = 3;
pub const SLOT1_LIGHT_MASK: u8 = 0xC;
/// The constructor's colour (`TrackScene::TrackScene`) for fog and slot 0 without an entry.
pub const DEFAULT_GREY: [i32; 3] = [0xE14, 0xD9A, 0xFD7];

/// An entry of `Scripts/config/tracks` (§4.2). Colours are r, g, b, fx32 raw with 1.0 = full intensity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScenePreset {
    /// Fog colour (r, g, b; fx32 raw, 1.0 = full).
    pub fog_color: [i32; 3],
    /// Slot 0 (cars) ambient colour (r, g, b; fx32 raw, 1.0 = full).
    pub material0_ambient: [i32; 3],
    /// Slot 0 (cars) diffuse colour (r, g, b; fx32 raw, 1.0 = full).
    pub material0_diffuse: [i32; 3],
    /// Slot 0 (cars) specular colour (r, g, b; fx32 raw, 1.0 = full).
    pub material0_specular: [i32; 3],
    /// The ground quads' vertex colour (r, g, b; fx32 raw, 1.0 = full).
    pub ground_color: [i32; 3],
    /// Slot 1 (track and misc models) ambient colour (r, g, b; fx32 raw, 1.0 = full).
    pub material1_ambient: [i32; 3],
    /// Slot 1 diffuse colour (r, g, b; fx32 raw, 1.0 = full).
    pub material1_diffuse: [i32; 3],
    /// Slot 1 specular colour (r, g, b; fx32 raw, 1.0 = full).
    pub material1_specular: [i32; 3],
    /// `[25]` as stored (fx32 raw).
    pub sky_spin_raw: i32,
    /// `skySpinSpeed = FX_Mul([25], 0x29)`: added to the sky angle every frame (fx32 raw radians
    /// per frame).
    pub sky_spin_speed: i32,
    /// `[26]`: the sky's starting Y angle (fx32 raw, radians).
    pub sky_angle: i32,
    /// Whether an entry matched (else these are the constructor's defaults).
    pub from_config: bool,
}

impl Default for ScenePreset {
    /// The constructor's values: fog and slot 0 (0xE14, 0xD9A, 0xFD7), slot 1 and ground white, sky speed 1,
    /// angle 0.
    fn default() -> Self {
        let white = [fx::ONE; 3];
        Self {
            fog_color: DEFAULT_GREY,
            material0_ambient: DEFAULT_GREY,
            material0_diffuse: DEFAULT_GREY,
            material0_specular: DEFAULT_GREY,
            ground_color: white,
            material1_ambient: white,
            material1_diffuse: white,
            material1_specular: white,
            sky_spin_raw: 0,
            sky_spin_speed: 1,
            sky_angle: 0,
            from_config: false,
        }
    }
}

impl ScenePreset {
    /// The 26 numbers in entry order (`[1]..[26]`), with `[25]` as stored.
    pub fn numbers(&self) -> [i32; PRESET_NUMBERS] {
        let mut out = [0; PRESET_NUMBERS];
        let groups = [
            self.fog_color,
            self.material0_ambient,
            self.material0_diffuse,
            self.material0_specular,
            self.ground_color,
            self.material1_ambient,
            self.material1_diffuse,
            self.material1_specular,
        ];
        for (g, c) in groups.iter().enumerate() {
            out[g * 3..g * 3 + 3].copy_from_slice(c);
        }
        out[24] = self.sky_spin_raw;
        out[25] = self.sky_angle;
        out
    }
}

/// The preset key `"<env>_<tod>"` (`trackSceneLoadConfig`).
pub fn preset_key(env: Environment, tod: TimeOfDay) -> String {
    format!("{}_{}", env_short(env), tod.name())
}

/// A colour component (fx32 raw, 1.0 = full) as the hardware gets it: integer division by 132 (nds-3d.md §5), clamped to 0..31.
pub fn color5(raw: i32) -> u8 {
    (raw / COLOR_DIVISOR).clamp(0, 31) as u8
}

/// Reads the `"<env>_<tod>"` entry of an evaluated `config/tracks` as `trackSceneLoadConfig` does: every entry of
/// global `tracks` whose string key equals the name ignoring case is read (the last one wins), numbers `[1]..[26]`
/// with nil as 0. Without a match, the defaults.
pub fn read_preset(
    ev: &Evaluated,
    env: Environment,
    tod: TimeOfDay,
) -> Result<ScenePreset, TrackError> {
    let key = preset_key(env, tod);
    let schema = |reason: String| TrackError::Schema {
        path: TRACKS_CONFIG_PATH.into(),
        at: format!("tracks.{key}"),
        reason,
    };
    let mut out = ScenePreset::default();
    let Some(Value::Table(t)) = ev.global(b"tracks") else {
        return Ok(out);
    };
    for (k, v) in ev.entries(t) {
        let Value::String(s) = k else { continue };
        if !ev.str(s).eq_ignore_ascii_case(key.as_bytes()) {
            continue;
        }
        let Value::Table(entry) = v else {
            return Err(schema(format!("is a {}, expected a table", v.type_name())));
        };
        let mut n = [0i32; PRESET_NUMBERS];
        for (ek, ev_) in ev.entries(entry) {
            let idx = match ek {
                Value::Number(r) if r & 0xFFF == 0 => usize::try_from(r >> 12).ok(),
                _ => None,
            };
            let Some(i) = idx.filter(|&i| (1..=PRESET_NUMBERS).contains(&i)) else {
                continue;
            };
            n[i - 1] = match ev_ {
                Value::Number(x) => x,
                Value::Nil => 0,
                other => {
                    return Err(schema(format!(
                        "[{i}] is a {}, expected a number",
                        other.type_name()
                    )));
                }
            };
        }
        let c = |i: usize| [n[i], n[i + 1], n[i + 2]];
        out = ScenePreset {
            fog_color: c(0),
            material0_ambient: c(3),
            material0_diffuse: c(6),
            material0_specular: c(9),
            ground_color: c(12),
            material1_ambient: c(15),
            material1_diffuse: c(18),
            material1_specular: c(21),
            sky_spin_raw: n[24],
            sky_spin_speed: fx::mul(n[24], SKY_SPIN_FACTOR),
            sky_angle: n[25],
            from_config: true,
        };
    }
    Ok(out)
}

/// The sky (§4.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sky {
    /// `Sky/<env>/sky_<tod>`.
    pub model: String,
    /// The visual's scale (fx32 raw, a factor), not included in [`Sky::matrix`].
    pub scale: [i32; 3],
    pub draw_order: u8,
    /// Y angle before the first frame (fx32 raw, radians).
    pub start_angle: i32,
    /// Added every frame (fx32 raw, radians per frame of 1/60 s).
    pub spin_per_frame: i32,
}

impl Sky {
    pub fn new(env: Environment, tod: TimeOfDay, preset: &ScenePreset) -> Self {
        Self {
            model: format!("Sky/{}/sky_{}", env_short(env), tod.name()),
            scale: SKY_SCALE,
            draw_order: SKY_DRAW_ORDER,
            start_angle: preset.sky_angle,
            spin_per_frame: preset.sky_spin_speed,
        }
    }

    /// One frame of `trackSceneUpdateSky`: `angle` + the spin, back to 0 once ≥ 0x6488 (2π). fx32 raw radians. A
    /// viewer that animates the sky keeps the angle and calls this once per 1/60 s.
    pub fn next_angle(&self, angle: i32) -> i32 {
        let a = angle.wrapping_add(self.spin_per_frame);
        if a >= fx::TWO_PI { 0 } else { a }
    }

    /// The angle after `frames` updates from [`Sky::start_angle`] (fx32 raw, radians). It steps frame by frame, so
    /// it stops at [`Sky::MAX_FRAMES`] (almost five hours) and returns the angle reached there for more. To
    /// animate, use [`Sky::next_angle`].
    pub fn angle_after(&self, frames: u32) -> i32 {
        (0..frames.min(Self::MAX_FRAMES)).fold(self.start_angle, |a, _| self.next_angle(a))
    }

    /// The most frames [`Sky::angle_after`] steps.
    pub const MAX_FRAMES: u32 = 1 << 20;

    /// The sky's world matrix for an angle (fx32 raw, radians) and the camera's position (fx32 raw, world units):
    /// rotation about Y by the folded table rule,
    /// at the camera's x and z with y = 0 (the scale is applied by the model's own scale, [`Sky::scale`]).
    pub fn matrix(angle: i32, camera: [i32; 3]) -> Option<Mtx43> {
        let (s, c) = fx::sin_cos_folded(angle)?;
        let mut m = Mtx43::rot_y(s, c);
        m.m[3] = [camera[0], 0, camera[2]];
        Some(m)
    }
}

/// One ground quad (§4.4), in world space: corners (−x, +z), (−x, −z), (+x, −z), (+x, +z).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroundQuad {
    /// fx32 raw, world units.
    pub corners: [[i32; 3]; 4],
    /// The texture coordinates as `G3_TexCoord` gets them (fx32 raw, texels).
    pub texcoords_fx: [[i32; 2]; 4],
    /// The same as the hardware stores them, `(s16)(v >> 8)` in 1.11.4 (texels × 16): 0x900000 wraps to
    /// −28672, i.e. −1792 texels.
    pub texcoords_packed: [[i16; 2]; 4],
}

/// The ground plane (§4.4): code-drawn quads with the widest texture of `misc/<ground>/<ground>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ground {
    /// `misc/<ground>/<ground>`: its widest bound texture, repeat in S and T, colour 0 transparent.
    pub texture_model: String,
    /// The preset's ground colour as `GX_RGB(c / 132, ...)` components.
    pub color5: [u8; 3],
    pub draw_order: u8,
    pub alpha: u8,
}

/// The quad's texture coordinate value (fx32 raw, texels).
pub const GROUND_TEXCOORD: i32 = 0x90_0000;
/// `GroundParticles::draw`'s x and z scale (fx32 raw, a factor).
pub const GROUND_SCALE_XZ: i32 = 0x10002;
/// Its corners before scaling and its translation in y (fx32 raw).
pub const GROUND_CORNER_XZ: i32 = 0x7FFE;
pub const GROUND_CORNER_Y: i32 = -0xF32;
pub const GROUND_Y: i32 = 0xF9A;

impl Ground {
    pub fn new(env: Environment, preset: &ScenePreset) -> Self {
        let g = ground_name(env);
        Self {
            texture_model: format!("misc/{g}/{g}"),
            color5: preset.ground_color.map(color5),
            draw_order: GROUND_DRAW_ORDER,
            alpha: GROUND_ALPHA,
        }
    }

    /// How far the plane sinks for a camera height, both fx32 raw world units: `c = clamp((camera y − 0x2666) >> 2, 0, 0x2000)`.
    pub fn sink(camera_y: i32) -> i32 {
        (camera_y.wrapping_sub(0x2666) >> 2).clamp(0, 0x2000)
    }

    /// The 25 quads for a camera height (fx32 raw, world units), i, j = 0..4 in the game's order (i outer).
    pub fn quads(camera_y: i32) -> Vec<GroundQuad> {
        let y = GROUND_Y - Self::sink(camera_y);
        let wrap = |v: i32| (v >> 8) as i16;
        let tc = [
            [GROUND_TEXCOORD, 0],
            [GROUND_TEXCOORD, GROUND_TEXCOORD],
            [0, GROUND_TEXCOORD],
            [0, 0],
        ];
        let local = [
            [-GROUND_CORNER_XZ, GROUND_CORNER_Y, GROUND_CORNER_XZ],
            [-GROUND_CORNER_XZ, GROUND_CORNER_Y, -GROUND_CORNER_XZ],
            [GROUND_CORNER_XZ, GROUND_CORNER_Y, -GROUND_CORNER_XZ],
            [GROUND_CORNER_XZ, GROUND_CORNER_Y, GROUND_CORNER_XZ],
        ];
        let mut out = Vec::with_capacity(25);
        for i in 0..5 {
            for j in 0..5 {
                let t = [i * 0xFFFC - 0xC000, y, j * 0xFFFC - 0xC000];
                let corners = local.map(|v| {
                    [
                        fx::mul(v[0] + t[0], GROUND_SCALE_XZ),
                        v[1] + t[1],
                        fx::mul(v[2] + t[2], GROUND_SCALE_XZ),
                    ]
                });
                out.push(GroundQuad {
                    corners,
                    texcoords_fx: tc,
                    texcoords_packed: tc.map(|c| [wrap(c[0]), wrap(c[1])]),
                });
            }
        }
        out
    }
}

/// One surroundings instance (§4.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Surrounding {
    /// The model name as the game writes it.
    pub model: String,
    /// World matrix (fx32 raw).
    pub matrix: Mtx43,
    pub draw_order: u8,
}

/// The four instances of the environment's two surroundings models. The names and offsets are constants in the code
/// of `trackSceneCreateStadiumBackdrop`, `trackSceneCreateDesertBackdrop` and `trackSceneCreateRallyBackdrop`, which
/// all add (320, 0, 320) (fx32 raw world units here).
pub fn surroundings(env: Environment) -> Option<[Surrounding; 4]> {
    let (names, offsets): ([&str; 2], [[i32; 3]; 4]) = match env {
        Environment::Stadium => (
            ["tracks/sta/StadiumSide", "tracks/sta/StadiumScreen"],
            [
                [0x1E_0000, 0, 0],
                [-0x1F_FFFF, 0, 0],
                [0, 0, -0x1D_7FFF],
                [0, 0, 0x1D_8000],
            ],
        ),
        Environment::Desert => (
            ["misc/desertsand/lg_dune", "misc/desertsand/sm_dune"],
            [
                [0x27_1000, 0, 0],
                [-0x27_0FFF, 0, 0],
                [0, 0, -0x27_0FFF],
                [0, 0, 0x27_1000],
            ],
        ),
        Environment::Rally => (
            ["misc/rallygrass/bighill", "misc/rallygrass/smallhill"],
            [
                [0x24_E000, 0, 0],
                [-0x24_DFFF, 0, 0],
                [0, 0, -0x24_3FFF],
                [0, 0, 0x24_4000],
            ],
        ),
    };
    let (s, c) = fx::sin_cos_folded(0x3244)?;
    let turned = Mtx43::rot_y(s, c);
    Some(std::array::from_fn(|i| {
        let mut m = if i == 1 || i == 3 {
            turned
        } else {
            Mtx43::IDENTITY
        };
        let o = offsets[i];
        m.m[3] = [o[0] + 0x14_0000, o[1], o[2] + 0x14_0000];
        Surrounding {
            model: names[i >> 1].to_owned(),
            matrix: m,
            draw_order: SURROUNDINGS_DRAW_ORDER,
        }
    }))
}

/// The four lights of `trackSceneSetLights` (§4.6): directions (fx32 raw unit vectors, normalised as the game does), all white.
/// Lights 1 and 2 are re-aimed every frame by [`camera_lights`].
pub fn fixed_lights() -> Option<[[i32; 3]; 4]> {
    let a = fx::normalize([-0xFFF, -0x13FF, 0])?;
    let b = fx::normalize([0x800, -0x1A65, 0x800])?;
    Some([a, a, b, b])
}

/// `trackSceneUpdate`'s lights 1 and 2 for a camera's **world** matrix (row 2 = forward, as
/// [`super::CameraPose::matrix`]): direction (fx32 raw unit vector) and grey level (fx32 raw, 1.0 = full: 0x385 and
/// 0x68F).
pub fn camera_lights(camera: &Mtx43) -> Option<[([i32; 3], i32); 2]> {
    let d = fx::normalize([camera.m[2][0], 0, camera.m[2][2]])?;
    let l1 = fx::normalize([d[0], -0x2665, d[2]])?;
    let l2 = fx::normalize([d[0], -0x665, d[2]])?;
    Some([(l1, 0x385), (l2, 0x68F)])
}

/// Everything of §4 for one environment and time of day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scene {
    pub environment: Environment,
    pub time_of_day: TimeOfDay,
    pub preset: ScenePreset,
    pub sky: Sky,
    pub ground: Ground,
    pub surroundings: [Surrounding; 4],
    /// `Tracks/<env>/textureBatch`, kept loaded; piece models take their textures from it.
    pub texture_batch: String,
    /// fx32 raw, world units.
    pub near_clip: i32,
    /// fx32 raw, world units.
    pub far_clip: i32,
    /// Light directions 0..3 at load, fx32 raw unit vectors (lights 1 and 2 then follow the camera).
    pub lights: [[i32; 3]; 4],
}

impl Scene {
    /// Builds the scene from a preset.
    pub fn new(env: Environment, tod: TimeOfDay, preset: ScenePreset) -> Result<Self, TrackError> {
        let math = |w: &str| TrackError::Math(format!("{w}: sine table or normalisation failed"));
        Ok(Self {
            environment: env,
            time_of_day: tod,
            sky: Sky::new(env, tod, &preset),
            ground: Ground::new(env, &preset),
            surroundings: surroundings(env).ok_or_else(|| math("surroundings"))?,
            texture_batch: format!("Tracks/{}/textureBatch", env_short(env)),
            near_clip: NEAR_CLIP,
            far_clip: FAR_CLIP,
            lights: fixed_lights().ok_or_else(|| math("lights"))?,
            preset,
        })
    }

    /// Every model file name the scene needs (sky, ground texture model, surroundings, texture batch).
    pub fn models(&self) -> Vec<String> {
        let mut v = vec![
            self.sky.model.clone(),
            self.ground.texture_model.clone(),
            self.texture_batch.clone(),
        ];
        for s in &self.surroundings {
            if !v.contains(&s.model) {
                v.push(s.model.clone());
            }
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_covers_the_documented_square() {
        let q = Ground::quads(0);
        assert_eq!(q.len(), 25);
        let xs: Vec<i32> = q
            .iter()
            .flat_map(|q| q.corners.iter().map(|c| c[0]))
            .collect();
        let (lo, hi) = (
            xs.iter().min().unwrap() >> 12,
            xs.iter().max().unwrap() >> 12,
        );
        assert!(
            (-321..=-319).contains(&lo) && (959..=961).contains(&hi),
            "{lo} {hi}"
        );
        assert_eq!(q[0].corners[0][1], 0x68);
        assert_eq!(q[0].texcoords_packed[1], [-1792 * 16, -1792 * 16]);
        // The plane sinks by (y − 0x2666) >> 2, at most 0x2000 (camera at 10.4 and above).
        assert_eq!(
            Ground::quads(10 << 12)[0].corners[0][1],
            0x68 - ((10 << 12) - 0x2666) / 4
        );
        assert_eq!(Ground::quads(11 << 12)[0].corners[0][1], 0x68 - 0x2000);
    }

    #[test]
    fn surroundings_are_placed_around_the_centre() {
        let s = surroundings(Environment::Desert).unwrap();
        assert_eq!(s[0].matrix.m[3], [0x27_1000 + 0x14_0000, 0, 0x14_0000]);
        assert_eq!(s[1].matrix.m[0], [-fx::ONE, 0, -6]);
        assert_eq!(s[3].model, "misc/desertsand/sm_dune");
    }

    #[test]
    fn colours_divide_by_132() {
        assert_eq!(color5(4096), 31);
        assert_eq!(color5(2662), 20);
        assert_eq!(color5(-5), 0);
    }
}
