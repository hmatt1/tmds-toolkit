//! Global state for a frame: lights, tables, fog, clear colour, camera, view options
//! (`nds-3d.md` §5, §8, §9, §10).

use crate::formula;
use crate::math::{IDENTITY3, Mat3};
use crate::model::Rgb5;

/// One of the four lights (`LIGHT_VECTOR` + `LIGHT_COLOR`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Direction the light travels, in world space, as the game passes it (usually unit length;
    /// the renderer does not renormalise, as the hardware does not). The renderer transforms it
    /// by the camera rotation (§4.1).
    pub direction: [f32; 3],
    /// Colour.
    pub color: Rgb5,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            direction: [0.0, 0.0, -1.0],
            color: Rgb5::BLACK,
        }
    }
}

/// Toon table use for polygon mode 2 (DISP3DCNT bit 1, §8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToonShading {
    /// The table colour replaces the vertex colour (the game's setting).
    #[default]
    Toon,
    /// The table colour is added after texture blending.
    Highlight,
}

/// Fog (§9).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    /// Master switch (the game's `fogEnabled`); materials still need their fog bit.
    pub enabled: bool,
    /// Fog colour.
    pub color: Rgb5,
    /// Fog alpha (0-31).
    pub alpha: u8,
    /// Density table, 32 entries 0-127.
    pub table: [u8; 32],
    /// `FOG_SHIFT`: each table entry spans `0x400 >> shift` depth units.
    pub shift: u8,
    /// `FOG_OFFSET` in depth units (0-0x7FFF).
    pub offset: u16,
    /// Depth units per view-space unit of distance (W). `None` = `0x7FFF / far`, i.e. the far
    /// plane at the end of the depth range. An approximation: see `docs/render.md`.
    pub depth_per_unit: Option<f32>,
}

impl Default for Fog {
    /// The game's start-up state: disabled, table 4·i, slope 3, offset 0x400 (§9).
    fn default() -> Self {
        Self {
            enabled: false,
            color: Rgb5::BLACK,
            alpha: 0,
            table: formula::game_fog_table(),
            shift: 3,
            offset: 0x400,
            depth_per_unit: None,
        }
    }
}

/// Camera: a look-at view and a perspective projection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Eye position (world).
    pub eye: [f32; 3],
    /// Point looked at (world).
    pub target: [f32; 3],
    /// Up vector.
    pub up: [f32; 3],
    /// Vertical field of view, radians.
    pub fov_y: f32,
    /// Near plane distance (> 0).
    pub near: f32,
    /// Far plane distance (> near).
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            eye: [0.0, 0.0, 4.0],
            target: [0.0; 3],
            up: [0.0, 1.0, 0.0],
            fov_y: 45f32.to_radians(),
            near: 0.1,
            far: 100.0,
        }
    }
}

impl Camera {
    /// The horizontal forward direction `normalize(f.x, 0, f.z)` with f = eye → target (row 2 of
    /// the game's camera matrix, `mtxLookAt`), as the per-frame light updates use it (§10.3).
    #[must_use]
    pub fn horizontal_forward(&self) -> [f32; 3] {
        let f = crate::math::sub(self.target, self.eye);
        crate::math::normalize([f[0], 0.0, f[2]])
    }
}

/// The visual's base transform (§4.1 step 6): `v · Scale(scale) · [rotation | translation]`,
/// normals by `rotation` only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelTransform {
    /// Rotation (row-vector convention).
    pub rotation: Mat3,
    /// Translation.
    pub translation: [f32; 3],
    /// Scale.
    pub scale: [f32; 3],
    /// Swap the front/back culling bits (the visual's `swapCulling`, §6).
    pub swap_culling: bool,
}

impl Default for ModelTransform {
    fn default() -> Self {
        Self {
            rotation: IDENTITY3,
            translation: [0.0; 3],
            scale: [1.0; 3],
            swap_culling: false,
        }
    }
}

/// What the fragment colour shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ViewMode {
    /// The DS shading.
    #[default]
    Shaded,
    /// View-space normals as colours (unlit, opaque).
    Normals,
    /// The per-vertex colour after lighting, without texture (opaque).
    VertexColors,
    /// The texture coordinates (after texgen) as red/green, fractional part of texels / size.
    Uvs,
    /// The texel only, unlit (opaque, texel alpha 0 still dropped).
    Texture,
}

/// Wireframe drawing (edges of the DS polygons: triangles and quads, not the split triangles).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Wireframe {
    /// No edges.
    #[default]
    Off,
    /// Edges over the shaded model (depth-tested).
    Overlay,
    /// Edges only, over the clear colour, not depth-tested.
    Only,
}

/// Everything global for one frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    /// Lights 0-3.
    pub lights: [Light; 4],
    /// Shininess table (128 bytes; the game's, §5).
    pub shininess_table: [u8; 128],
    /// Toon table (32 colours; all zero in the game, §8).
    pub toon_table: [Rgb5; 32],
    /// Toon or highlight.
    pub toon_shading: ToonShading,
    /// Fog.
    pub fog: Fog,
    /// Clear colour.
    pub clear_color: Rgb5,
    /// Clear alpha (0-31).
    pub clear_alpha: u8,
    /// Camera.
    pub camera: Camera,
    /// The visual's base transform.
    pub model: ModelTransform,
    /// Debug view.
    pub view: ViewMode,
    /// Wireframe.
    pub wireframe: Wireframe,
    /// Wireframe colour (RGBA8).
    pub wire_color: [u8; 4],
}

impl Default for Scene {
    /// The game's start-up state (§10.1), clear colour black alpha 31, default camera.
    fn default() -> Self {
        crate::presets::neutral(Camera::default())
    }
}
