//! A wgpu renderer for DS-style 3D models, written from `docs/formats/nds-3d.md`.
//!
//! - Input: plain types ([`RenderModel`], [`Material`], [`Scene`]) mirroring what the DS geometry
//!   engine receives; no dependency on the file decoders (an adapter converts them).
//! - Shading: per-vertex lighting with the DS formula and units, modulate/decal blending with the
//!   DS bit widths, polygon and texel translucency, culling, texgen (incl. ENVMAP), the depth-equal
//!   test, fog, toon/highlight; wireframe and debug views.
//! - Overlays: [`LineOverlay`] line segments (grid cells, trigger boxes, collision edges coloured by
//!   [`surface_color`]) drawn after the model, depth-tested or on top ([`Renderer::render_with_overlays`]).
//! - Scenes: many uploaded models in one frame with one depth buffer ([`Renderer::render_scene`],
//!   [`DrawInstance`]), each with its own transform and materials; [`track`] has what a whole track adds
//!   (draw orders, the sky's placement, the code-drawn ground plane).
//! - Over the frame: the game's 2D pictures and texts in the DS's pixels ([`Renderer::draw_over`], [`over`]).
//! - Output: an [`OffscreenTarget`] (colour + depth) the app can show as a texture, or an
//!   [`RgbaImage`] through [`render_to_rgba`] (headless).
//!
//! Without the feature `gpu` only what needs no graphics card is there: the types, the formulas and presets, a track's sky and
//! ground, and [`validate_model`].
//!
//! Every formula has a CPU reference in [`formula`] that the shader mirrors. Deviations from the
//! hardware are listed in `docs/render.md`.

mod check;
#[cfg(feature = "gpu")]
mod gpu;
#[cfg(feature = "gpu")]
mod headless;
#[cfg(feature = "gpu")]
mod health;
// The shared test device is written against the public API, as the integration tests use it.
#[cfg(test)]
extern crate self as tmds_render;
#[cfg(all(test, feature = "gpu", not(target_arch = "wasm32")))]
#[path = "../tests/common/mod.rs"]
mod test_gpu;

pub mod formula;
pub mod math;
pub mod model;
#[cfg(feature = "gpu")]
pub mod over;
#[cfg(feature = "gpu")]
pub mod overlay;
pub mod presets;
#[cfg(feature = "gpu")]
pub mod ribbon;
pub mod scene;
#[cfg(feature = "gpu")]
pub mod strands;
mod surface;
pub mod track;

pub use check::{ModelStats, validate_model};
#[cfg(feature = "gpu")]
pub use gpu::{
    COLOR_FORMAT, Crowd, CrowdPlace, DEPTH_EQUAL_TOLERANCE, DrawInstance, GpuImage, GpuModel,
    GpuWork, MAX_TARGET_SIDE, Many, OffscreenTarget, Renderer, RgbaImage, SceneStats, png_rgba,
    validate_instances,
};
#[cfg(all(feature = "gpu", not(target_arch = "wasm32")))]
pub use headless::render_to_rgba_blocking;
#[cfg(feature = "gpu")]
pub use headless::{HeadlessGpu, create_device, create_gpu, render_to_rgba};
#[cfg(feature = "gpu")]
pub use health::{GpuHealth, MAX_KEPT_GPU_ERRORS};
pub use model::limits;
pub use model::{
    Material, MaterialTexture, Mesh, PolygonMode, Primitive, PrimitiveKind, RenderModel, Rgb5,
    RgbaTexture, TexGen, Vertex,
};
#[cfg(feature = "gpu")]
pub use over::{DS_SCREEN, OverDraw, OverFit};
#[cfg(feature = "gpu")]
pub use overlay::{Filled, GpuOverlay, Line, LineOverlay, OverlayDraw, validate_overlay};
pub use presets::Preset;
#[cfg(feature = "gpu")]
pub use ribbon::{Along, RibbonLook, RibbonPoint, RibbonWidth};
pub use scene::{Camera, Fog, Light, ModelTransform, Scene, ToonShading, ViewMode, Wireframe};
#[cfg(feature = "gpu")]
pub use strands::{GpuStrands, STRAND_POINTS, StrandLook, StrandPoint, StrandsDraw};
pub use surface::surface_color;

/// Re-export of the wgpu this crate is built against.
#[cfg(feature = "gpu")]
pub use wgpu;

/// Errors from uploading, rendering and reading back.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// No GPU adapter (headless path).
    #[error("no GPU adapter available: {0}")]
    NoAdapter(String),
    /// Device creation failed (headless path).
    #[error("could not create the GPU device: {0}")]
    Device(String),
    /// A mesh names a material that does not exist.
    #[error("mesh {mesh}: material {material} out of range ({count} materials)")]
    BadMaterial {
        /// Mesh index.
        mesh: usize,
        /// Material index it names.
        material: usize,
        /// Number of materials.
        count: usize,
    },
    /// A material names a texture that does not exist.
    #[error("material {material}: texture {texture} out of range ({count} textures)")]
    BadTexture {
        /// Material index.
        material: usize,
        /// Texture index it names.
        texture: usize,
        /// Number of textures.
        count: usize,
    },
    /// Texture data length does not match its size.
    #[error(
        "texture {index} ({name}): {width}x{height} RGBA8 needs width·height·4 bytes, has {actual}"
    )]
    TextureData {
        /// Texture index.
        index: usize,
        /// Name.
        name: String,
        /// Width.
        width: u32,
        /// Height.
        height: u32,
        /// Bytes given.
        actual: usize,
    },
    /// Texture size outside what the DS / the device allows.
    #[error("texture {index} ({name}): size {width}x{height} outside 1..={max}")]
    TextureDims {
        /// Texture index.
        index: usize,
        /// Name.
        name: String,
        /// Width.
        width: u32,
        /// Height.
        height: u32,
        /// Largest side.
        max: u32,
    },
    /// A model, scene, overlay or image is larger than the renderer accepts (`what` names what was counted).
    #[error("too large: {count} {what} (max {max})")]
    TooLarge {
        /// What was counted.
        what: &'static str,
        /// The count.
        count: usize,
        /// The limit.
        max: usize,
    },
    /// A scene instance that cannot be drawn ([`Renderer::render_scene`]).
    #[error("scene instance {instance}: {reason}")]
    BadInstance {
        /// Instance index.
        instance: usize,
        /// What is wrong.
        reason: &'static str,
    },
    /// An overlay line that cannot be drawn.
    #[error("overlay line {line}: {reason}")]
    BadOverlay {
        /// Line index.
        line: usize,
        /// What is wrong.
        reason: &'static str,
    },
    /// Target size of 0 or too large.
    #[error("target size {width}x{height} outside 1..={max}")]
    TargetSize {
        /// Width.
        width: u32,
        /// Height.
        height: u32,
        /// Largest side.
        max: u32,
    },
    /// The GPU did not finish in time (native only: the web never waits).
    #[error("the GPU did not finish {what} within {seconds} seconds")]
    GpuTimeout {
        /// What was waited for.
        what: &'static str,
        /// The limit.
        seconds: u64,
    },
    /// Reading the frame back failed.
    #[error("reading back the frame failed: {0}")]
    Readback(String),
    /// The GPU has no room for the buffer of the per-draw uniforms.
    #[error("no room on the GPU to draw this many parts: {0}")]
    DrawBuffer(String),
    /// A GPU buffer would exceed the device's `max_buffer_size`.
    #[error(
        "{what}: {count} items of {per_item} bytes exceed the device's buffer limit ({max} bytes)"
    )]
    BufferTooLarge {
        /// Which buffer.
        what: &'static str,
        /// Items.
        count: usize,
        /// Bytes per item.
        per_item: u64,
        /// The device's `max_buffer_size`.
        max: u64,
    },
}
