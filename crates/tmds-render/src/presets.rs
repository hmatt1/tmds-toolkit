//! Scene presets and the game's material edits (`nds-3d.md` §10, §11).
//!
//! A preset is a [`Scene`] (lights, fog, clear colour) plus the colour slots the game's
//! `Model::setupMaterials` applies to materials at load ([`apply_material_edits`]). The car viewer
//! and race presets also move lights every frame from the camera ([`Preset::update`]).

use crate::formula::{self, fx_direction};
use crate::math::normalize;
use crate::model::{Material, PolygonMode, Rgb5};
use crate::scene::{Camera, Fog, Light, ModelTransform, Scene, ToonShading, ViewMode, Wireframe};

/// fx32 one.
const FX_ONE: f32 = 4096.0;

/// Fog depth units per view-space unit in the race: 0x7FFF over the race camera's far plane (1400 units).
pub const RACE_FOG_DEPTH_PER_UNIT: f32 = 32767.0 / 1400.0;

/// One of the game's material colour slots (`setMaterialColors`, §10.1), colours already
/// converted to 5 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotColors {
    /// Ambient.
    pub ambient: Rgb5,
    /// Diffuse.
    pub diffuse: Rgb5,
    /// Specular.
    pub specular: Rgb5,
    /// Light mask.
    pub light_mask: u8,
}

impl Default for SlotColors {
    /// The start-up value: white, light mask 1 (§10.1).
    fn default() -> Self {
        Self {
            ambient: Rgb5::WHITE,
            diffuse: Rgb5::WHITE,
            specular: Rgb5::WHITE,
            light_mask: 1,
        }
    }
}

/// Which rule of `Model::setupMaterials` applies (by the model's path, §10.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelKind {
    /// Path contains `cars`.
    Car,
    /// Path contains `tracks` or `misc`.
    TrackOrMisc,
    /// Anything else (sky, env maps, particles, HUD…): file colours.
    Other,
}

impl ModelKind {
    /// From a model path (case-insensitive).
    #[must_use]
    pub fn from_path(path: &str) -> Self {
        let p = path.to_ascii_lowercase();
        if p.contains("cars") {
            Self::Car
        } else if p.contains("tracks") || p.contains("misc") {
            Self::TrackOrMisc
        } else {
            Self::Other
        }
    }
}

/// Track material names whose specular becomes 0 (`model_resource.cpp:406-411`): the game goes by the whole name, in whatever case.
pub const NO_SPECULAR: [&str; 11] = [
    "Cliff",
    "DirtRoad_LOD",
    "DirtRoad",
    "RallyGrass",
    "RallyTroncs",
    "Trunk2",
    "Trunk",
    "WoodToDirt",
    "Foliage",
    "GrassBorder1",
    "GrassBorder2",
];

/// `Model::setupMaterials` (§10.2), applied to a model's materials with the slots as they are when
/// it loads: slot 0 for light masks and cars, slot 1 for tracks and misc models.
pub fn apply_material_edits(
    kind: ModelKind,
    slot0: &SlotColors,
    slot1: &SlotColors,
    materials: &mut [Material],
) {
    for m in materials {
        let name = m.name.as_str();
        let is = |s: &str| name.eq_ignore_ascii_case(s);
        // 1. Non-zero light masks become slot 0's.
        if m.light_mask != 0 {
            m.light_mask = slot0.light_mask & 0xF;
        }
        // 2. Fog and far-plane bits, except sky materials (case-sensitive prefixes).
        if !(name.starts_with("sky0") || name.starts_with("Sky0") || name.starts_with("SKY0")) {
            m.fog = true;
            m.far_plane = true;
        }
        match kind {
            // 3. Cars.
            ModelKind::Car => {
                m.polygon_id = 2;
                m.ambient = slot0.ambient;
                m.specular = slot0.specular;
                m.diffuse = slot0.diffuse;
                m.shininess_table = true;
                if is("lights") || is("light") {
                    m.alpha = 4;
                } else if is("underside") {
                    m.ambient = Rgb5::from_gx(0x0842);
                    m.specular = Rgb5::BLACK;
                    m.diffuse = Rgb5::from_gx(0x0842);
                }
            }
            // 4. Tracks and misc: slot 1, mask 0xC unconditionally.
            ModelKind::TrackOrMisc => {
                let mut spec = slot1.specular;
                if NO_SPECULAR.iter().any(|s| is(s)) {
                    spec = Rgb5::BLACK;
                } else if is("dunes") {
                    spec = Rgb5::new(spec.r >> 1, spec.g >> 1, spec.b >> 1);
                }
                m.ambient = slot1.ambient;
                m.specular = spec;
                m.diffuse = slot1.diffuse;
                m.light_mask = 0xC;
            }
            ModelKind::Other => {}
        }
        // 5. Any model.
        if is("tracklight") {
            m.diffuse = Rgb5::WHITE;
            m.ambient = Rgb5::WHITE;
            m.vertex_color = false;
        } else if is("shadowback") || is("shadowfront") {
            m.polygon_mode = PolygonMode::Shadow;
            m.alpha = 12;
            m.light_mask = 0;
            if is("shadowback") {
                m.render_back = true;
                m.render_front = true;
                m.polygon_id = 3;
            } else {
                m.render_back = true;
                m.render_front = false;
                m.polygon_id = 0;
            }
        }
    }
}

/// The shader's lamp bytes (§11) for visuals that have a `VisualShader` (race cars, start gates).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lamps {
    /// `lampAlpha0` (`blight`, `StartRed`).
    pub lamp0: u8,
    /// `lampAlpha1` (`rlight`, `StartAmber`).
    pub lamp1: u8,
    /// `lampAlpha2` (`hlight`, `StartGreen`).
    pub lamp2: u8,
}

impl Lamps {
    /// A race car at rest: Desert (10, 0, 19), Stadium and Rally (0, 0, 0) (§11).
    #[must_use]
    pub fn race_car_at_rest(desert: bool) -> Self {
        if desert {
            Self {
                lamp0: 10,
                lamp1: 0,
                lamp2: 19,
            }
        } else {
            Self::default()
        }
    }
}

/// `LampMaterial::applyMaterial` (§11): for the six lamp material names, polygon ID 49 − kind,
/// alpha = the lamp byte (0 → not drawn), all four colours = the lamp colour, vertex-colour and
/// shininess-table bits cleared. Only for visuals with a shader; the car viewer and shops have
/// none.
/// The six lamp materials `LampMaterial` handles: (name, lamp kind 0-2, colour).
const LAMP_TABLE: [(&str, u8, u16); 6] = [
    ("blight", 0, 0x001F),
    ("rlight", 1, 0x7FFF),
    ("hlight", 2, 0x7FFF),
    ("StartRed", 0, 0x001F),
    ("StartAmber", 1, 0x03EF),
    ("StartGreen", 2, 0x03E0),
];

/// Whether `name` is one of the six lamp materials (case-insensitive, as the game compares).
#[must_use]
pub fn is_lamp_material(name: &str) -> bool {
    LAMP_TABLE
        .iter()
        .any(|(n, _, _)| name.eq_ignore_ascii_case(n))
}

pub fn apply_lamps(lamps: &Lamps, materials: &mut [Material]) {
    for m in materials {
        let Some(&(_, kind, color)) = LAMP_TABLE
            .iter()
            .find(|(n, _, _)| m.name.eq_ignore_ascii_case(n))
        else {
            continue;
        };
        let alpha = match kind {
            0 => lamps.lamp0,
            1 => lamps.lamp1,
            _ => lamps.lamp2,
        };
        let c = Rgb5::from_gx(color);
        m.polygon_id = 49 - kind;
        m.alpha = alpha & 31;
        m.diffuse = c;
        m.ambient = c;
        m.specular = c;
        m.emission = c;
        m.vertex_color = false;
        m.shininess_table = false;
    }
}

/// The lights at start-up (`GraphicsManager::initialize`, §10.1), directions as passed (fx/4096).
#[must_use]
pub fn startup_lights() -> [Light; 4] {
    let d = 0x93D as f32 / FX_ONE;
    [
        Light {
            direction: [-d, -d, -d],
            color: Rgb5::WHITE,
        },
        Light {
            direction: [d, d, d],
            color: Rgb5::from_fx(0x666, 0x666, 0x666),
        },
        Light {
            direction: [0.0, -1.0, 0.0],
            color: Rgb5::from_fx(0x19A, 0x19A, 0x19A),
        },
        Light {
            direction: [0.0, 0xFFF as f32 / FX_ONE, 0.0],
            color: Rgb5::from_fx(0x19A, 0x19A, 0x19A),
        },
    ]
}

fn base_scene(camera: Camera) -> Scene {
    Scene {
        lights: startup_lights(),
        shininess_table: formula::game_shininess_table(),
        toon_table: [Rgb5::BLACK; 32],
        toon_shading: ToonShading::Toon,
        fog: Fog::default(),
        clear_color: Rgb5::BLACK,
        clear_alpha: 0,
        camera,
        model: ModelTransform::default(),
        view: ViewMode::Shaded,
        wireframe: Wireframe::Off,
        wire_color: [255, 255, 0, 255],
    }
}

/// Neutral: the start-up lights and tables, fog off, a dark grey opaque clear colour. Not a game
/// screen; use with file colours (no material edits).
#[must_use]
pub fn neutral(camera: Camera) -> Scene {
    Scene {
        clear_color: Rgb5::gray(4),
        clear_alpha: 31,
        ..base_scene(camera)
    }
}

/// The car viewer's colour slot 0 (`CarViewerScreen::enter`): ambient 2, diffuse 16, specular 31,
/// mask 3. The skin shop sets the same.
#[must_use]
pub fn car_viewer_slot() -> SlotColors {
    SlotColors {
        ambient: Rgb5::from_fx(0x148, 0x148, 0x148),
        diffuse: Rgb5::from_fx(0x852, 0x852, 0x852),
        specular: Rgb5::WHITE,
        light_mask: 3,
    }
}

/// The car viewer's per-frame lights 0 and 1 from the camera (`updateCarView`, §10.3):
/// f = the horizontal forward, light 0 = normalize(f.x, −0x1665, f.z) colour 30,
/// light 1 = normalize(f.z, −0x2CCC, f.x) colour 10.
pub fn car_viewer_update_lights(scene: &mut Scene) {
    let f = scene.camera.horizontal_forward();
    scene.lights[0] = Light {
        direction: normalize([f[0], -(0x1665 as f32) / FX_ONE, f[2]]),
        color: Rgb5::from_fx(0xFD7, 0xFAE, 0xFAE),
    };
    scene.lights[1] = Light {
        direction: normalize([f[2], -(0x2CCC as f32) / FX_ONE, f[0]]),
        color: Rgb5::from_fx(0x59A, 0x59A, 0x59A),
    };
}

/// Car viewer (§10.3): clear white alpha 31, light 0 from `enter`, then lights 0 and 1 from the
/// camera. Lights 2 and 3 keep the start-up values (they do not light cars there: mask 3).
#[must_use]
pub fn car_viewer(camera: Camera) -> Scene {
    let mut scene = base_scene(camera);
    scene.clear_color = Rgb5::WHITE;
    scene.clear_alpha = 31;
    scene.lights[0] = Light {
        direction: fx_direction(0, -0x17FF, -0x0FFF),
        color: Rgb5::WHITE,
    };
    car_viewer_update_lights(&mut scene);
    scene
}

/// The car viewer's camera at steady state for an angle (radians) around the car: eye at
/// distance 0x519A rotated by `MTX_RotY43`, height 0x800 + 0x1333, looking at (0, 0x733, 0)
/// (`updateCarView`, `vehicle_select.cpp:339-366` in the decomp as of 2026-12-22). Field of view
/// 0x37000 = 55°, set by `VehicleSelectScreen::enter` (`:158`) and passed to `setFov` each frame
/// (`:352`).
#[must_use]
pub fn car_viewer_camera(angle: f32) -> Camera {
    let d = 0x519A as f32 / FX_ONE;
    let (s, c) = angle.sin_cos();
    Camera {
        eye: [d * c, (0x800 + 0x1333) as f32 / FX_ONE, -d * s],
        target: [0.0, 0x733 as f32 / FX_ONE, 0.0],
        up: [0.0, 1.0, 0.0],
        fov_y: 55f32.to_radians(),
        near: 0.1,
        far: 100.0,
    }
}

/// Race inputs that come from `config/tracks` (`trackSceneLoadConfig`, §10.3) for an environment
/// and time of day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RaceConfig {
    /// Slot 0 (cars), numbers 3-11; the game forces mask 3.
    pub car_slot: SlotColors,
    /// Slot 1 (tracks, misc), numbers 15-23; the game forces mask 0xC.
    pub track_slot: SlotColors,
    /// Fog colour, numbers 0-2.
    pub fog_color: Rgb5,
}

impl Default for RaceConfig {
    /// Stand-ins for when `config/tracks` is not at hand: the colours `Model::setupMaterials` initialises its locals with before
    /// reading the slots (`model_resource.cpp:371-372, 402-404`); the game always overwrites them
    /// with `config/tracks` values. Fog colour mid grey.
    fn default() -> Self {
        Self {
            car_slot: SlotColors {
                ambient: Rgb5::from_fx(0x11F, 0x11F, 0x11F),
                diffuse: Rgb5::from_fx(0x9EC, 0x9EC, 0x9EC),
                specular: Rgb5::WHITE,
                light_mask: 3,
            },
            track_slot: SlotColors {
                ambient: Rgb5::from_fx(0x4A4, 0x4A4, 0x4A4),
                diffuse: Rgb5::from_fx(0x51F, 0x51F, 0x51F),
                specular: Rgb5::from_fx(0x5EC, 0x5EC, 0x68F),
                light_mask: 0xC,
            },
            fog_color: Rgb5::gray(16),
        }
    }
}

/// The race's per-frame lights 1 and 2 (`trackSceneUpdate`, §10.3): light 1 =
/// normalize(f.x, −0x2665, f.z) colour 6, light 2 = normalize(f.x, −0x0665, f.z) colour 12.
pub fn race_update_lights(scene: &mut Scene) {
    let f = scene.camera.horizontal_forward();
    scene.lights[1] = Light {
        direction: normalize([f[0], -(0x2665 as f32) / FX_ONE, f[2]]),
        color: Rgb5::from_fx(0x385, 0x385, 0x385),
    };
    scene.lights[2] = Light {
        direction: normalize([f[0], -(0x665 as f32) / FX_ONE, f[2]]),
        color: Rgb5::from_fx(0x68F, 0x68F, 0x68F),
    };
}

/// Race (§10.3): `trackSceneSetLights` (lights 0-1 and 2-3, white), fog on with slope 1 and
/// offset 0x60, clear black alpha 0, then the per-frame lights 1 and 2.
#[must_use]
pub fn race(camera: Camera, config: &RaceConfig) -> Scene {
    let mut scene = base_scene(camera);
    let d01 = fx_direction(-0xFFF, -0x13FF, 0);
    let d23 = fx_direction(0x800, -0x1A65, 0x800);
    scene.lights = [
        Light {
            direction: d01,
            color: Rgb5::WHITE,
        },
        Light {
            direction: d01,
            color: Rgb5::WHITE,
        },
        Light {
            direction: d23,
            color: Rgb5::WHITE,
        },
        Light {
            direction: d23,
            color: Rgb5::WHITE,
        },
    ];
    scene.fog = Fog {
        enabled: true,
        color: config.fog_color,
        alpha: 0,
        shift: 1,
        offset: 0x60,
        // The race camera's far plane is 0x578000 = 1400 units (`ov002_track_scene.cpp:306`): fog depth is
        // scaled to it whatever camera the viewer uses (docs/render.md, fog depth).
        depth_per_unit: Some(RACE_FOG_DEPTH_PER_UNIT),
        ..Fog::default()
    };
    race_update_lights(&mut scene);
    scene
}

/// The presets a viewer offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    /// Start-up lights, file colours.
    #[default]
    Neutral,
    /// Car viewer / skin shop.
    CarViewer,
    /// Race with the given configuration.
    Race(RaceConfig),
}

impl Preset {
    /// The scene for this preset with a camera.
    #[must_use]
    pub fn scene(&self, camera: Camera) -> Scene {
        match self {
            Self::Neutral => neutral(camera),
            Self::CarViewer => car_viewer(camera),
            Self::Race(cfg) => race(camera, cfg),
        }
    }

    /// Per-frame updates after the camera moved (the lights that follow the camera).
    pub fn update(&self, scene: &mut Scene) {
        match self {
            Self::Neutral => {}
            Self::CarViewer => car_viewer_update_lights(scene),
            Self::Race(_) => race_update_lights(scene),
        }
    }

    /// The material edits this preset implies (§10.2) for a model of the given kind. Neutral
    /// keeps the file colours. Lamps are not touched (see [`apply_lamps`]).
    pub fn edit_materials(&self, kind: ModelKind, materials: &mut [Material]) {
        match self {
            Self::Neutral => {}
            Self::CarViewer => {
                // Slot 1 is whatever an earlier screen left; the start-up value stands in.
                apply_material_edits(kind, &car_viewer_slot(), &SlotColors::default(), materials);
            }
            Self::Race(cfg) => {
                apply_material_edits(kind, &cfg.car_slot, &cfg.track_slot, materials)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
    }

    #[test]
    fn car_viewer_lights_follow_the_camera() {
        // Camera on +X looking at the origin: f = (−1, 0, 0).
        let cam = Camera {
            eye: [5.0, 1.0, 0.0],
            target: [0.0, 0.0, 0.0],
            ..Camera::default()
        };
        let scene = car_viewer(cam);
        let y0 = -(0x1665 as f32) / FX_ONE;
        assert!(close(scene.lights[0].direction, normalize([-1.0, y0, 0.0])));
        assert_eq!(scene.lights[0].color, Rgb5::gray(30));
        // Light 1 swaps x and z: (f.z, −0x2CCC, f.x) = (0, −2.8, −1).
        let y1 = -(0x2CCC as f32) / FX_ONE;
        assert!(close(scene.lights[1].direction, normalize([0.0, y1, -1.0])));
        assert_eq!(scene.lights[1].color, Rgb5::gray(10));
        assert_eq!(scene.clear_color, Rgb5::WHITE);
        assert_eq!(scene.clear_alpha, 31);
    }

    #[test]
    fn race_preset() {
        let cam = Camera {
            eye: [0.0, 1.0, 5.0],
            target: [0.0, 1.0, 0.0],
            ..Camera::default()
        };
        let scene = race(cam, &RaceConfig::default());
        assert!(scene.fog.enabled);
        assert_eq!(
            (scene.fog.shift, scene.fog.offset, scene.fog.alpha),
            (1, 0x60, 0)
        );
        assert_eq!(scene.lights[1].color, Rgb5::gray(6));
        assert_eq!(scene.lights[2].color, Rgb5::gray(12));
        // f = (0, 0, −1).
        assert!(close(
            scene.lights[2].direction,
            normalize([0.0, -(0x665 as f32) / FX_ONE, -1.0])
        ));
        assert_eq!(scene.lights[0].color, Rgb5::WHITE);
    }

    #[test]
    fn startup_lights_colours() {
        let l = startup_lights();
        assert_eq!(l[0].color, Rgb5::WHITE);
        assert_eq!(l[1].color, Rgb5::gray(12));
        assert_eq!(l[2].color, Rgb5::gray(3));
        assert_eq!(l[3].color, Rgb5::gray(3));
    }

    #[test]
    fn material_edits_follow_setup_materials() {
        let mut mats = vec![
            Material {
                name: "body".into(),
                light_mask: 1,
                ..Material::default()
            },
            Material {
                name: "lights".into(),
                light_mask: 0,
                ..Material::default()
            },
            Material {
                name: "sky01".into(),
                ..Material::default()
            },
        ];
        apply_material_edits(
            ModelKind::Car,
            &car_viewer_slot(),
            &SlotColors::default(),
            &mut mats,
        );
        assert_eq!(mats[0].light_mask, 3);
        assert_eq!(mats[0].diffuse, Rgb5::gray(16));
        assert_eq!(mats[0].ambient, Rgb5::gray(2));
        assert_eq!(mats[0].polygon_id, 2);
        assert!(mats[0].shininess_table && mats[0].fog && mats[0].far_plane);
        assert_eq!(mats[1].light_mask, 0, "zero masks stay zero for cars");
        assert_eq!(mats[1].alpha, 4);
        assert!(!mats[2].fog);

        let mut track = vec![
            Material {
                name: "dunes".into(),
                light_mask: 0,
                ..Material::default()
            },
            Material {
                name: "cliff".into(),
                ..Material::default()
            },
        ];
        let slot1 = SlotColors {
            specular: Rgb5::new(20, 21, 22),
            ..SlotColors::default()
        };
        apply_material_edits(
            ModelKind::TrackOrMisc,
            &SlotColors::default(),
            &slot1,
            &mut track,
        );
        assert_eq!(track[0].light_mask, 0xC, "0xC even when the file mask is 0");
        assert_eq!(track[0].specular, Rgb5::new(10, 10, 11));
        assert_eq!(track[1].specular, Rgb5::BLACK);
    }

    #[test]
    fn lamps() {
        let mut mats = vec![
            Material {
                name: "hlight".into(),
                ..Material::default()
            },
            Material {
                name: "blight".into(),
                ..Material::default()
            },
        ];
        apply_lamps(&Lamps::race_car_at_rest(true), &mut mats);
        assert_eq!((mats[0].alpha, mats[0].polygon_id), (19, 47));
        assert_eq!(mats[0].diffuse, Rgb5::WHITE);
        assert!(!mats[0].vertex_color && !mats[0].shininess_table);
        assert_eq!((mats[1].alpha, mats[1].polygon_id), (10, 49));
        assert_eq!(mats[1].emission, Rgb5::new(31, 0, 0));
        apply_lamps(&Lamps::race_car_at_rest(false), &mut mats);
        assert_eq!(mats[0].alpha, 0);
    }

    #[test]
    fn register_roundtrip() {
        let mut m = Material::default();
        for (da, se, pa) in [
            (0x7FFF_7FFFu32, 0x0842_8421u32, 0x3F1F_F8FFu32),
            (0x1234_9ABC & 0x7FFF_FFFF, 0x0000_8000, 0x0204_00C3),
        ] {
            m.set_dif_amb(da);
            m.set_spe_emi(se);
            m.set_polygon_attr(pa);
            assert_eq!(m.dif_amb(), da);
            assert_eq!(m.spe_emi(), se);
            assert_eq!(m.polygon_attr(), pa & 0x3F1F_F8FF);
        }
    }

    #[test]
    fn model_kind() {
        assert_eq!(
            ModelKind::from_path("graphics/Cars/stadium/0/lod0"),
            ModelKind::Car
        );
        assert_eq!(
            ModelKind::from_path("graphics/tracks/sta/road"),
            ModelKind::TrackOrMisc
        );
        assert_eq!(
            ModelKind::from_path("graphics/sky/day/sky_day"),
            ModelKind::Other
        );
    }
}
