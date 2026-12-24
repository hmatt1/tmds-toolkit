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
//! Every formula has a CPU reference in [`formula`] that the shader mirrors. Deviations from the
//! hardware are listed in `docs/render.md`.

mod gpu;
mod headless;
// The shared test device is written against the public API, as the integration tests use it.
#[cfg(test)]
extern crate self as tmds_render;
#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/common/mod.rs"]
mod test_gpu;

pub mod formula;
pub mod math;
pub mod model;
pub mod over;
pub mod overlay;
pub mod presets;
pub mod ribbon;
pub mod scene;
pub mod track;

pub use gpu::{
    COLOR_FORMAT, DEPTH_EQUAL_TOLERANCE, DrawInstance, GpuImage, GpuModel, GpuWork,
    MAX_TARGET_SIDE, ModelStats, OffscreenTarget, Renderer, RgbaImage, SceneStats, png_rgba,
    validate_instances, validate_model,
};
#[cfg(not(target_arch = "wasm32"))]
pub use headless::render_to_rgba_blocking;
pub use headless::{HeadlessGpu, create_device, create_gpu, render_to_rgba};
pub use model::limits;
pub use model::{
    Material, MaterialTexture, Mesh, PolygonMode, Primitive, PrimitiveKind, RenderModel, Rgb5,
    RgbaTexture, TexGen, Vertex,
};
pub use over::{DS_SCREEN, OverDraw, OverFit};
pub use overlay::{
    Filled, GpuOverlay, Line, LineOverlay, OverlayDraw, surface_color, validate_overlay,
};
pub use presets::Preset;
pub use ribbon::{Along, RibbonLook, RibbonPoint, RibbonWidth};
pub use scene::{Camera, Fog, Light, ModelTransform, Scene, ToonShading, ViewMode, Wireframe};

/// Re-export of the wgpu this crate is built against.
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

/// Device-wide GPU failures, recorded instead of panicking: errors no error scope caught (wgpu's
/// default handler panics on native) and the loss of the device. Install once per device
/// ([`GpuHealth::install`]); the app shows what it records.
#[derive(Clone, Default)]
pub struct GpuHealth {
    inner: std::sync::Arc<std::sync::Mutex<HealthState>>,
    /// Called after something is recorded (an app requests a repaint, so the failure shows even when
    /// nothing else redraws; on the web these callbacks arrive asynchronously).
    wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
}

impl std::fmt::Debug for GpuHealth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuHealth")
            .field("inner", &self.inner)
            .field("wake", &self.wake.is_some())
            .finish()
    }
}

#[derive(Debug, Default)]
struct HealthState {
    lost: Option<String>,
    errors: Vec<String>,
    suppressed: usize,
}

/// Uncaptured errors kept until read ([`GpuHealth::take_errors`]); later ones are only counted.
pub const MAX_KEPT_GPU_ERRORS: usize = 16;

impl GpuHealth {
    /// Installs the uncaptured-error handler and the device-lost callback on `device` (replacing
    /// any installed before). Install it before creating anything on the device, so no error can
    /// reach wgpu's default (panicking) handler first.
    pub fn install(device: &wgpu::Device) -> Self {
        Self::install_waking(device, None)
    }

    /// For tests: as if the device were lost now, without taking it from whoever shares it.
    pub fn simulate_loss(&self) {
        self.with(|s| s.lost = Some("simulated".into()));
        self.wake();
    }

    /// [`GpuHealth::install`], and `wake` is called after every recorded error or device loss. It runs
    /// inside wgpu's callback: keep it short and non-blocking (requesting a repaint is right), and it
    /// must not panic.
    pub fn install_waking(
        device: &wgpu::Device,
        wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    ) -> Self {
        let health = Self {
            wake,
            ..Self::default()
        };
        let h = health.clone();
        device.on_uncaptured_error(std::sync::Arc::new(move |e: wgpu::Error| {
            h.record_error(e.to_string());
            h.wake();
        }));
        let h = health.clone();
        device.set_device_lost_callback(move |reason, message| {
            // `Destroyed` is an explicit `Device::destroy`, not a failure.
            if reason != wgpu::DeviceLostReason::Destroyed {
                h.with(|s| s.lost = Some(format!("{reason:?}: {message}")));
                h.wake();
            }
        });
        health
    }

    fn wake(&self) {
        if let Some(w) = &self.wake {
            w();
        }
    }

    fn with<R>(&self, f: impl FnOnce(&mut HealthState) -> R) -> R {
        let mut s = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&mut s)
    }

    fn record_error(&self, e: String) {
        self.with(|s| {
            if s.errors.len() < MAX_KEPT_GPU_ERRORS {
                s.errors.push(e);
            } else {
                s.suppressed += 1;
            }
        });
    }

    /// Why the device was lost, if it was. Nothing can be drawn on it afterwards.
    #[must_use]
    pub fn device_lost(&self) -> Option<String> {
        self.with(|s| s.lost.clone())
    }

    /// Records the loss of the device as the callback would, for code that learns of it another way (and tests, which
    /// cannot lose a device they share).
    pub fn mark_lost(&self, reason: &str) {
        self.with(|s| s.lost = Some(reason.to_owned()));
        self.wake();
    }

    /// The uncaptured errors recorded since the last call, and how many more were dropped.
    #[must_use]
    pub fn take_errors(&self) -> (Vec<String>, usize) {
        self.with(|s| {
            (
                std::mem::take(&mut s.errors),
                std::mem::take(&mut s.suppressed),
            )
        })
    }
}
