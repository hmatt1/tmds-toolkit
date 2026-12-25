//! The wgpu side: uploaded models, the offscreen target, pipelines and the frame's passes.
//!
//! Frame structure (see `docs/render.md`):
//! 1. pass A: clear; opaque pixels of every drawable mesh except depth-equal ones. Writes colour,
//!    depth+stencil, and each pixel's view distance W into a second target;
//! 2. copy that W target to a sampled texture;
//! 3. pass B: depth-equal opaque meshes (tested against the copy with a tolerance), translucent
//!    pixels in submission order (alpha blending, the polygon-ID rule in the stencil), wireframe;
//! 4. pass C: line overlays; pass D: ribbons, before them the depth of what hides them.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::ops::Range;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use crate::RenderError;
use crate::check::{check_texture, too_large, validate_model};
use crate::formula;
use crate::math::{
    IDENTITY3, IDENTITY4, Mat3, Mat4, extend3, look_at, mul3, mul4, perspective, scale4,
    transform_dir, upper3,
};
use crate::model::{Material, PolygonMode, RenderModel, RgbaTexture, TexGen, limits};
use crate::over::{OverDraw, OverGpu};
use crate::overlay::{
    GpuOverlay, LINE_VERTEX_SIZE, LineOverlay, OverlayDraw, OverlayGpu, OverlayUniform,
    filled_vertices, line_vertices, overlay_slots, upload_vertices, validate_overlay,
};
use crate::ribbon::{self, RibbonGpu};
use crate::scene::{ModelTransform, Scene, ViewMode, Wireframe};
use crate::strands::{self, GpuStrands, StrandGpu, StrandPoint, StrandsDraw};

/// Colour target format: the DS's 6-bit values scaled to 0-255, not sRGB-encoded (shown as is).
pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const W_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
/// Relative tolerance of the depth-equal test on the view distance W (`docs/render.md`).
pub const DEPTH_EQUAL_TOLERANCE: f32 = 1.0 / 512.0;
/// Largest target side.
pub const MAX_TARGET_SIDE: u32 = 8192;

const FLAG_VTXCOLOR: u32 = 1;
const FLAG_SHININESS: u32 = 2;
const FLAG_TEXTURED: u32 = 4;
const FLAG_DEPTH_EQUAL: u32 = 8;
const FLAG_FOG: u32 = 16;
const FLAG_TRANSLUCENT_PASS: u32 = 32;
const FLAG_ENVMAP: u32 = 64;

/// The polygon ID of shadow volumes, and of everything they do not darken: cars (`drawShadowVolume`,
/// `nds-3d.md` §10.2, §11).
const SHADOW_POLYGON_ID: u8 = 2;
/// Stencil bits 0-5: the polygon ID + 1 of the last translucent pixel, 0 for none. (IDs 62 and 63 share a value; the
/// game uses neither for polygons.)
const STENCIL_TRANSLUCENT: u32 = 0x3F;
/// Bit 6: the pixel has polygon ID 2, by the last polygon that was drawn there before the last shadow, or by a shadow. After the last shadow: it is
/// one of a car or of a shadow.
const STENCIL_SHADOW_ID: u32 = 0x40;
/// Bit 7: the shadow mask, the pixel's surface is in front of the volume's back.
const STENCIL_SHADOW_MASK: u32 = 0x80;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuVertex {
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
    st: [f32; 2],
    flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniform {
    proj: [[f32; 4]; 4],
    light_dir: [[f32; 4]; 4],
    light_color: [[f32; 4]; 4],
    shininess: [[f32; 4]; 32],
    toon: [[f32; 4]; 32],
    fog_table: [[f32; 4]; 8],
    fog_color: [f32; 4],
    fog_params: [f32; 4],
    wire_color: [f32; 4],
    misc: [u32; 4],
    view: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DrawUniform {
    model_view: [[f32; 4]; 4],
    normal_view: [[f32; 4]; 4],
    tex_matrix: [[f32; 4]; 4],
    diffuse: [f32; 4],
    ambient: [f32; 4],
    specular: [f32; 4],
    emission: [f32; 4],
    p0: [u32; 4],
    p1: [u32; 4],
    p2: [f32; 4],
    tint: [f32; 4],
}

/// An RGBA8 image read back from a target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width · height · 4` bytes, rows top to bottom. Alpha is the DS framebuffer alpha (0-31
    /// scaled to 0-255).
    pub rgba: Vec<u8>,
}

impl RgbaImage {
    /// The image as an uncompressed (stored-deflate) RGBA8 PNG file. No dependency: only CRC-32 and Adler-32
    /// are needed.
    ///
    /// # Errors
    /// As [`png_rgba`].
    pub fn to_png(&self) -> Result<Vec<u8>, RenderError> {
        png_rgba(self.width, self.height, &self.rgba)
    }

    /// Whether every pixel is the same (an empty render).
    #[must_use]
    pub fn is_uniform(&self) -> bool {
        let px = self.rgba.as_chunks::<4>().0;
        px.first().is_none_or(|first| px.iter().all(|p| p == first))
    }

    /// The pixel at (x, y), or `None` outside.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = ((y as usize) * (self.width as usize) + x as usize) * 4;
        let p = self.rgba.get(i..i + 4)?;
        Some([p[0], p[1], p[2], p[3]])
    }
}

/// Largest PNG [`png_rgba`] builds: the image data (filter bytes included) must fit in this many bytes.
pub const MAX_PNG_BYTES: usize = 1 << 30;

/// An RGBA8 PNG with stored (uncompressed) deflate blocks. Missing pixel data (`rgba` shorter than
/// `width · height · 4`) is written as zeros.
///
/// # Errors
/// [`RenderError::TooLarge`] when the image data would exceed [`MAX_PNG_BYTES`] (sizes are checked
/// arithmetic, so this holds on 32-bit wasm too).
pub fn png_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, RenderError> {
    let too_large = || RenderError::TooLarge {
        what: "PNG bytes",
        count: usize::MAX,
        max: MAX_PNG_BYTES,
    };
    let row = usize::try_from(width)
        .ok()
        .and_then(|w| w.checked_mul(4))
        .ok_or_else(too_large)?;
    let total = row
        .checked_add(1)
        .and_then(|r| r.checked_mul(usize::try_from(height).ok()?))
        .filter(|&t| t <= MAX_PNG_BYTES)
        .ok_or_else(too_large)?;
    let mut raw = Vec::with_capacity(total);
    for y in 0..height as usize {
        raw.push(0); // filter: none
        // `y · row` and `(y + 1) · row` are at most `total`, which fits: no overflow.
        let line = rgba.get(y * row..(y + 1) * row).unwrap_or(&[]);
        raw.extend_from_slice(line);
        raw.resize(raw.len() + (row - line.len()), 0);
    }
    let mut z = vec![0x78, 0x01];
    let mut chunks = raw.chunks(0xFFFF).peekable();
    if chunks.peek().is_none() {
        z.extend([1, 0, 0, 0xFF, 0xFF]);
    }
    while let Some(c) = chunks.next() {
        z.push(u8::from(chunks.peek().is_none()));
        let len = c.len() as u16;
        z.extend(len.to_le_bytes());
        z.extend((!len).to_le_bytes());
        z.extend_from_slice(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend(((b << 16) | a).to_be_bytes());

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend(width.to_be_bytes());
    ihdr.extend(height.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    for (kind, data) in [(b"IHDR", &ihdr), (b"IDAT", &z), (b"IEND", &Vec::new())] {
        out.extend((data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend(crc.to_be_bytes());
    }
    Ok(out)
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                (c >> 1) ^ 0xEDB8_8320
            } else {
                c >> 1
            };
        }
    }
    !c
}

struct GpuTexture {
    width: u32,
    height: u32,
    has_partial_alpha: bool,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

/// On the web, dropping a wgpu handle frees nothing until JavaScript's garbage collector finds the object, which
/// may take many track switches; `destroy` frees the memory now. It is safe while the GPU still works on submitted
/// frames: WebGPU and wgpu finish those first. A command that would use it *later* is an error, so nothing may keep
/// using it: a [`GpuTexture`] belongs to one [`GpuModel`], which every draw borrows, and draws are submitted before
/// the borrow ends.
impl Drop for GpuTexture {
    fn drop(&mut self) {
        self.texture.destroy();
    }
}

/// A texture uploaded on its own ([`Renderer::upload_texture`]), to be drawn in place of one of a model's
/// ([`DrawInstance::texture`]): a car's skins are one model with 16 images.
pub struct GpuImage {
    texture: GpuTexture,
    work: GpuWork,
}

impl GpuImage {
    /// What became of its upload.
    #[must_use]
    pub fn work(&self) -> &GpuWork {
        &self.work
    }

    /// Width and height in pixels.
    #[must_use]
    pub fn size(&self) -> [u32; 2] {
        [self.texture.width, self.texture.height]
    }
}

struct GpuMesh {
    material: usize,
    triangles: Range<u32>,
    edges: Range<u32>,
    matrix: Mat4,
    normal_matrix: Mat3,
    billboard: bool,
}

/// A model uploaded to the GPU.
pub struct GpuModel {
    vertices: Option<wgpu::Buffer>,
    edges: Option<wgpu::Buffer>,
    meshes: Vec<GpuMesh>,
    materials: Vec<Material>,
    textures: Vec<GpuTexture>,
    work: GpuWork,
}

/// Frees the buffers now (the textures free themselves), for the same reason and with the same safety.
impl Drop for GpuModel {
    fn drop(&mut self) {
        for b in self.vertices.iter().chain(&self.edges) {
            b.destroy();
        }
    }
}

impl GpuModel {
    /// What became of its upload.
    #[must_use]
    pub fn work(&self) -> &GpuWork {
        &self.work
    }

    /// The materials as uploaded (edit them with [`GpuModel::materials_mut`]; colours and flags are
    /// read every frame, texture bindings are fixed at upload).
    #[must_use]
    pub fn materials(&self) -> &[Material] {
        &self.materials
    }

    /// Mutable materials (e.g. to apply a preset's edits without re-uploading). Changing a
    /// material's texture index is ignored if out of range.
    pub fn materials_mut(&mut self) -> &mut [Material] {
        &mut self.materials
    }

    /// Number of triangles drawn (after splitting quads and strips).
    #[must_use]
    pub fn triangle_count(&self) -> u32 {
        self.meshes
            .iter()
            .map(|m| (m.triangles.end - m.triangles.start) / 3)
            .sum()
    }
}

/// One uploaded model placed in a scene drawn by [`Renderer::render_scene`]. One [`GpuModel`] can be
/// drawn by any number of instances (a track's repeated pieces upload their model once).
#[derive(Clone, Copy)]
pub struct DrawInstance<'a> {
    /// The uploaded model.
    pub model: &'a GpuModel,
    /// Model → world: `v · Scale(scale) · [rotation | translation]`, normals by `rotation` (the visual's matrix
    /// and scale, `nds-3d.md` §4.1 step 6), and the visual's `swapCulling`.
    pub transform: ModelTransform,
    /// Materials for this instance instead of the model's ([`GpuModel::materials`]), e.g. a start gate's lamps
    /// on one of several pieces sharing a model. Same length as the model's; texture bindings are those of the
    /// upload (an index out of range draws untextured, as for [`GpuModel::materials_mut`]).
    pub materials: Option<&'a [Material]>,
    /// Draws this image in place of the model's texture with that index. It may have another size: texture
    /// coordinates are in texels, as on the DS.
    pub texture: Option<(usize, &'a GpuImage)>,
    /// The model is a closed shadow volume, drawn as the game does (`drawShadowVolume`, `nds-3d.md` §11): it darkens
    /// what is inside it, except what has polygon ID 2 (every part of a car). Its materials only decide about fog.
    /// It takes its place among the translucent draws, by the list's order.
    pub shadow: bool,
    /// Its translucent pixels write their depth after all else is drawn, just before the ribbons: those behind it are not painted over it. What is drawn
    /// before that is seen through it as always.
    pub hides_ribbons: bool,
    /// A colour, and how much of it (0 to 255), as [`CrowdPlace::tinted`].
    pub tint: [u8; 4],
}

impl<'a> DrawInstance<'a> {
    /// An instance with the model's own materials.
    #[must_use]
    pub fn new(model: &'a GpuModel, transform: ModelTransform) -> Self {
        Self {
            model,
            transform,
            materials: None,
            texture: None,
            shadow: false,
            hides_ribbons: false,
            tint: [0; 4],
        }
    }
}

/// Where one of a [`Crowd`] stands.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CrowdPlace {
    /// The rotation's rows, each with a part of the translation behind it.
    rows: [[f32; 4]; 3],
    tint: [u8; 4],
}

impl CrowdPlace {
    /// A model that is turned and moved. A crowd is neither scaled nor mirrored.
    #[must_use]
    pub fn new(rotation: &Mat3, translation: [f32; 3]) -> Self {
        let row = |r: usize| {
            let [x, y, z] = rotation[r];
            [x, y, z, translation[r]]
        };
        Self {
            rows: [row(0), row(1), row(2)],
            tint: [0; 4],
        }
    }

    /// In a colour, and how much of it (0 to 255). Light and shade stay.
    #[must_use]
    pub fn tinted(self, [r, g, b]: [u8; 3], share: u8) -> Self {
        Self {
            tint: [r, g, b, share],
            ..self
        }
    }
}

/// One model at any number of places, with the same materials and textures: a few draws for all of them together.
///
/// Opaque pixels are those that [`DrawInstance`]s at these places would have. Translucent ones come mesh by mesh, and not one after the other. There are no
/// shadow volumes: those have to be drawn one by one.
#[derive(Clone, Copy)]
pub struct Crowd<'a> {
    /// The uploaded model. It has no billboards.
    pub model: &'a GpuModel,
    /// Where they stand.
    pub places: &'a [CrowdPlace],
    /// As [`DrawInstance::materials`].
    pub materials: Option<&'a [Material]>,
    /// As [`DrawInstance::texture`].
    pub texture: Option<(usize, &'a GpuImage)>,
    /// Drawn before the instance with this number, or after all of them.
    pub before: usize,
}

/// What there can be thousands of in a scene. By default nothing.
#[derive(Clone, Copy, Default)]
pub struct Many<'a> {
    /// Models.
    pub crowds: &'a [Crowd<'a>],
    /// Driven lines, over the overlays and below the ribbons.
    pub strands: &'a [StrandsDraw<'a>],
}

/// As [`validate_instances`].
fn validate_crowds(crowds: &[Crowd<'_>]) -> Result<(), RenderError> {
    let bad = |instance, reason| Err(RenderError::BadInstance { instance, reason });
    let mut places = 0usize;
    let mut meshes = 0usize;
    for (i, c) in crowds.iter().enumerate() {
        places = places.saturating_add(c.places.len());
        if places > limits::MAX_CROWD_PLACES {
            let max = limits::MAX_CROWD_PLACES;
            return Err(too_large("places of crowds", places, max));
        }
        if c.materials
            .is_some_and(|m| m.len() != c.model.materials.len())
        {
            return bad(i, "material override length differs from the model's");
        }
        if c.texture.is_some_and(|(k, _)| k >= c.model.textures.len()) {
            return bad(i, "the model has no texture to replace at that index");
        }
        if c.model.meshes.iter().any(|m| m.billboard) {
            return bad(i, "a crowd has no billboards");
        }
        let finite = |p: &CrowdPlace| p.rows.iter().flatten().all(|v| v.is_finite());
        if !c.places.iter().all(finite) {
            return bad(i, "a place is not finite");
        }
        meshes = check_scene_meshes(meshes, c.model.meshes.len())?;
    }
    Ok(())
}

/// What a scene expands to, checked by [`Renderer::render_scene`] before any GPU work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SceneStats {
    /// Instances.
    pub instances: usize,
    /// Meshes over all instances (each is one draw per pass it appears in).
    pub meshes: usize,
}

/// Checks a scene's counts against [`limits::MAX_INSTANCES`] and [`limits::MAX_SCENE_MESHES`] (counting as
/// it goes, so a huge list is refused early), every instance's material override length and that every
/// transform is finite. No GPU work.
///
/// # Errors
/// [`RenderError::TooLarge`] or [`RenderError::BadInstance`].
pub fn validate_instances(instances: &[DrawInstance<'_>]) -> Result<SceneStats, RenderError> {
    if instances.len() > limits::MAX_INSTANCES {
        return Err(too_large(
            "instances",
            instances.len(),
            limits::MAX_INSTANCES,
        ));
    }
    let mut meshes = 0usize;
    for (i, inst) in instances.iter().enumerate() {
        if let Some(m) = inst.materials
            && m.len() != inst.model.materials.len()
        {
            return Err(RenderError::BadInstance {
                instance: i,
                reason: "material override length differs from the model's",
            });
        }
        if inst
            .texture
            .is_some_and(|(k, _)| k >= inst.model.textures.len())
        {
            return Err(RenderError::BadInstance {
                instance: i,
                reason: "the model has no texture to replace at that index",
            });
        }
        let t = &inst.transform;
        let finite = t
            .rotation
            .iter()
            .flatten()
            .chain(&t.translation)
            .chain(&t.scale)
            .all(|v| v.is_finite());
        if !finite {
            return Err(RenderError::BadInstance {
                instance: i,
                reason: "transform is not finite",
            });
        }
        meshes = check_scene_meshes(meshes, inst.model.meshes.len())?;
    }
    Ok(SceneStats {
        instances: instances.len(),
        meshes,
    })
}

/// `total + add` meshes, checked against [`limits::MAX_SCENE_MESHES`].
fn check_scene_meshes(total: usize, add: usize) -> Result<usize, RenderError> {
    let sum = total.saturating_add(add);
    if sum > limits::MAX_SCENE_MESHES {
        return Err(too_large("scene meshes", sum, limits::MAX_SCENE_MESHES));
    }
    Ok(sum)
}

/// An instance as the planner sees it (the single-model path makes one from the scene's transform).
struct Inst<'a> {
    model: &'a GpuModel,
    transform: ModelTransform,
    materials: &'a [Material],
    texture: Option<(usize, &'a GpuImage)>,
    shadow: bool,
    hides_ribbons: bool,
    tint: [u8; 4],
    /// Of a crowd: which of all places are its own.
    many: Option<Range<u32>>,
}

impl<'a> Inst<'a> {
    /// `first`: its first place among those of all crowds, and then that of the next one.
    fn of_crowd(c: &Crowd<'a>, first: &mut u32) -> Self {
        let from = *first;
        *first += c.places.len() as u32;
        Self {
            model: c.model,
            transform: ModelTransform::default(),
            materials: c.materials.unwrap_or(&c.model.materials),
            texture: c.texture,
            shadow: false,
            hides_ribbons: false,
            tint: [0; 4],
            many: Some(from..*first),
        }
    }

    /// The texture drawn for the model's texture `index`.
    fn texture(&self, index: usize) -> Option<&'a GpuTexture> {
        match self.texture {
            Some((k, image)) if k == index => Some(&image.texture),
            _ => self.model.textures.get(index),
        }
    }
}

/// The offscreen colour + depth target a frame is drawn into. The colour texture can be shown by
/// the app (e.g. registered with egui-wgpu as a native texture: [`OffscreenTarget::color_view`]). Dropping
/// it destroys its textures: whoever shows the colour must stop (free or replace the registered texture) before the
/// next submission that would draw it.
pub struct OffscreenTarget {
    width: u32,
    height: u32,
    color: wgpu::Texture,
    color_view: wgpu::TextureView,
    w: wgpu::Texture,
    w_view: wgpu::TextureView,
    w_copy: wgpu::Texture,
    depth: wgpu::Texture,
    depth_view: wgpu::TextureView,
    frame_bind_group: wgpu::BindGroup,
    /// Where the frame is shown larger than it is drawn.
    sheet: Option<Sheet>,
    work: GpuWork,
    /// The last frame drawn into it.
    frame: RefCell<GpuWork>,
}

/// A larger picture of a frame, with the pictures over it in their full sharpness ([`Renderer::draw_over`]).
struct Sheet {
    size: [u32; 2],
    color: wgpu::Texture,
    view: wgpu::TextureView,
    /// The frame, to be read.
    from: wgpu::BindGroup,
}

impl Drop for OffscreenTarget {
    fn drop(&mut self) {
        for t in [&self.color, &self.w, &self.w_copy, &self.depth] {
            t.destroy();
        }
        if let Some(s) = &self.sheet {
            s.color.destroy();
        }
    }
}

impl OffscreenTarget {
    /// What became of its allocation.
    #[must_use]
    pub fn work(&self) -> &GpuWork {
        &self.work
    }

    /// What became of the last frame drawn into it.
    #[must_use]
    pub fn frame(&self) -> std::cell::Ref<'_, GpuWork> {
        self.frame.borrow()
    }

    /// Width in pixels.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The size in which it is shown: larger than it is drawn if it was made so ([`Renderer::create_target_shown`]).
    #[must_use]
    pub fn shown_size(&self) -> [u32; 2] {
        let sheet = self.sheet.as_ref();
        sheet.map_or([self.width, self.height], |s| s.size)
    }

    /// The colour texture that is shown ([`COLOR_FORMAT`], usable as a texture binding and copy source).
    #[must_use]
    pub fn color_texture(&self) -> &wgpu::Texture {
        self.sheet.as_ref().map_or(&self.color, |s| &s.color)
    }

    /// A view of the colour texture that is shown.
    #[must_use]
    pub fn color_view(&self) -> &wgpu::TextureView {
        self.sheet.as_ref().map_or(&self.color_view, |s| &s.view)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Cull {
    None,
    Back,
    Front,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum PipeKind {
    Opaque {
        depth_equal: bool,
    },
    Translucent {
        depth_equal: bool,
        depth_write: bool,
        /// A shadow is still to come, and goes by this polygon's ID.
        before_shadow: bool,
    },
    /// What is translucent on a car once more, after the last shadow and without colours: the ribbons have to know that it is one.
    CarMark {
        depth_equal: bool,
    },
    /// The depth of what is translucent, once everything but the ribbons is drawn ([`DrawInstance::hides_ribbons`]).
    Depth {
        depth_equal: bool,
    },
    Wire {
        depth_test: bool,
    },
    Shadow(ShadowStep),
}

/// A shadow volume is drawn three times.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ShadowStep {
    /// Back faces: marks the pixels whose surface is in front of them.
    Mask,
    /// Both faces: darkens the marked pixels whose surface is behind one, unless they have the shadow's own polygon ID,
    /// which they then get. So overlapping faces, and other cars' shadows, darken a pixel once, as on the DS.
    Darken,
    /// Removes the marks that are left, for the next volume.
    Clear,
}

/// The renderer: shader, layouts, pipelines and per-frame buffers for one device.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    shader: wgpu::ShaderModule,
    frame_layout: wgpu::BindGroupLayout,
    draw_layout: wgpu::BindGroupLayout,
    texture_layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    /// The last part: for a crowd.
    pipelines: HashMap<(PipeKind, Cull, bool), wgpu::RenderPipeline>,
    frame_buffer: wgpu::Buffer,
    draw_buffer: wgpu::Buffer,
    draw_bind_group: wgpu::BindGroup,
    draw_stride: u64,
    draw_capacity: u64,
    /// What became of the draw buffer's allocation.
    draw_work: GpuWork,
    /// A number of slots there was no room for, and the error: not tried again until [`Renderer::retry`].
    no_room: Option<(u64, String)>,
    /// The per-draw uniforms' bytes before they are written to the GPU, reused between frames (a fresh vector
    /// per frame would churn the 32-bit wasm heap; at most 32 MiB, see [`limits::MAX_SCENE_MESHES`]).
    staging: Vec<u8>,
    blank_texture: wgpu::BindGroup,
    /// Where the crowds of the frame stand, and for how many there is room.
    places: Option<(wgpu::Buffer, usize)>,
    /// Popped error scopes not yet resolved.
    errors: PendingErrors,
    /// See [`Renderer::simulate`] and [`Renderer::targets_made`].
    fail_targets: bool,
    targets_made: usize,
    uploads_made: usize,
    /// Line-overlay pipelines and uniforms, created on first use.
    overlay: Option<OverlayGpu>,
    /// The same for ribbons.
    ribbon: Option<RibbonGpu>,
    /// The same for strands.
    strands: Option<StrandGpu>,
    /// The same for the pictures over the frame.
    over: Option<OverGpu>,
}

type PendingError = Pin<Box<dyn Future<Output = Option<wgpu::Error>>>>;

/// Out-of-memory and validation error scopes around a group of GPU calls, so a failure is reported
/// to their [`GpuWork`] instead of reaching the device's uncaptured-error handler (whose
/// default panics on native).
struct ErrorScopes {
    oom: wgpu::ErrorScopeGuard,
    validation: wgpu::ErrorScopeGuard,
}

impl ErrorScopes {
    fn push(device: &wgpu::Device) -> Self {
        let oom = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        Self { oom, validation }
    }

    /// Pops both (innermost first); what they catch goes to the returned [`GpuWork`].
    fn pop(self, errors: &mut PendingErrors) -> GpuWork {
        errors.watch([Box::pin(self.validation.pop()), Box::pin(self.oom.pop())])
    }

    /// The same for something that is a part of other work.
    fn pop_for(self, errors: &mut PendingErrors, work: &GpuWork) {
        errors.watch_for(
            [Box::pin(self.validation.pop()), Box::pin(self.oom.pop())],
            work,
        );
    }
}

/// What became of the GPU calls that made something. The thing itself holds it ([`GpuModel::work`],
/// [`GpuOverlay::work`], [`OffscreenTarget::work`]), so an error is found where it matters however late it arrives, and
/// nobody has to deal with it once the thing is gone.
#[derive(Debug, Default)]
pub struct GpuWork(Rc<WorkState>);

#[derive(Debug, Default)]
struct WorkState {
    /// Error scopes not resolved yet.
    waiting: Cell<usize>,
    error: RefCell<Option<String>>,
}

impl GpuWork {
    /// The first error known by now. Natively all are known at once, on the web from a later
    /// [`Renderer::poll_errors`] on.
    #[must_use]
    pub fn error(&self) -> Option<String> {
        self.0.error.borrow().clone()
    }

    /// Whether an error may still arrive.
    #[must_use]
    pub fn pending(&self) -> bool {
        self.0.waiting.get() > 0
    }

    /// Records an error (for tests too: a shared device cannot be made to run out of memory).
    pub fn fail(&self, error: String) {
        self.0.error.borrow_mut().get_or_insert(error);
    }
}

/// Unresolved error-scope futures kept per renderer. Natively they resolve at once; on the web when control returns
/// to the browser, so within one frame they pile up: two per upload or render.
const MAX_PENDING_ERRORS: usize = 1024;

/// The error scopes that have not resolved yet, each with the work it belongs to.
#[derive(Default)]
struct PendingErrors {
    waiting: Vec<Waiting>,
    /// The first error of any work since [`Renderer::take_error`].
    first: Option<String>,
    /// For tests: a result is only taken the second time it is asked for ([`Renderer::simulate`]).
    late: bool,
}

struct Waiting {
    work: GpuWork,
    scope: PendingError,
    polled: bool,
}

impl PendingErrors {
    fn watch<const N: usize>(&mut self, scopes: [PendingError; N]) -> GpuWork {
        let work = GpuWork::default();
        self.watch_for(scopes, &work);
        work
    }

    fn watch_for<const N: usize>(&mut self, scopes: [PendingError; N], work: &GpuWork) {
        for scope in scopes {
            work.0.waiting.set(work.0.waiting.get() + 1);
            self.waiting.push(Waiting {
                work: GpuWork(Rc::clone(&work.0)),
                scope,
                polled: false,
            });
        }
        if !self.late {
            self.harvest(Waker::noop());
        }
        let excess = self.waiting.len().saturating_sub(MAX_PENDING_ERRORS);
        for w in self.waiting.drain(..excess) {
            w.work.0.waiting.set(w.work.0.waiting.get() - 1);
            let e = "too many GPU calls at once: some errors were not read";
            w.work.fail(e.into());
            self.first.get_or_insert_with(|| e.into());
        }
    }

    /// Takes the resolved scopes out and tells their works. `waker` is woken when a waiting one resolves.
    fn harvest(&mut self, waker: &Waker) {
        let mut cx = Context::from_waker(waker);
        let (first, late) = (&mut self.first, self.late);
        self.waiting.retain_mut(|w| {
            if late && !std::mem::replace(&mut w.polled, true) {
                waker.wake_by_ref();
                return true;
            }
            let Poll::Ready(e) = w.scope.as_mut().poll(&mut cx) else {
                return true;
            };
            w.work.0.waiting.set(w.work.0.waiting.get() - 1);
            if let Some(e) = e {
                let e = e.to_string();
                w.work.fail(e.clone());
                first.get_or_insert(e);
            }
            false
        });
    }
}

/// A buffer holding `data` (its length a multiple of 4, as every vertex type's size is). Unlike wgpu's
/// `create_buffer_init`, which maps the new buffer and panics when it could not be allocated, a failure here only
/// reaches the error scopes.
pub(crate) fn filled_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    usage: wgpu::BufferUsages,
    data: &[u8],
) -> wgpu::Buffer {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: data.len() as u64,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buffer, 0, data);
    buffer
}

/// `count · per_item` bytes, checked against the device's `max_buffer_size`.
fn buffer_bytes(
    what: &'static str,
    count: usize,
    per_item: u64,
    max: u64,
) -> Result<u64, RenderError> {
    let bytes = u64::try_from(count)
        .ok()
        .and_then(|c| c.checked_mul(per_item))
        .filter(|&b| b <= max)
        .ok_or(RenderError::BufferTooLarge {
            what,
            count,
            per_item,
            max,
        })?;
    Ok(bytes)
}

/// Slots of the first draw buffer, and of the one after a larger one failed.
const FIRST_DRAW_SLOTS: u64 = 64;

/// Uniform slots to allocate for `slots` draws: the next power of two (so a growing scene does not reallocate
/// every frame), or exactly `slots` when only that fits. The buffer may take `max_buffer_size` bytes, and at most
/// `u32::MAX`, because each slot is addressed by a `u32` dynamic offset.
fn grown_slots(slots: u64, stride: u64, max_buffer_size: u64) -> Result<u64, RenderError> {
    let max = max_buffer_size.min(u64::from(u32::MAX));
    let fits = |n: u64| n.checked_mul(stride).is_some_and(|b| b <= max);
    if let Some(n) = slots.checked_next_power_of_two().filter(|&n| fits(n)) {
        return Ok(n);
    }
    buffer_bytes(
        "draw uniforms",
        usize::try_from(slots).unwrap_or(usize::MAX),
        stride,
        max,
    )?;
    Ok(slots)
}

fn draw_uniform_size() -> u64 {
    size_of::<DrawUniform>() as u64
}

fn align_up(v: u64, a: u64) -> u64 {
    v.div_ceil(a.max(1)) * a.max(1)
}

impl Renderer {
    /// Creates the renderer on an existing device (e.g. egui-wgpu's).
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tmds-render shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tmds-render frame layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(size_of::<FrameUniform>() as u64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let draw_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tmds-render draw layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(draw_uniform_size()),
                },
                count: None,
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tmds-render texture layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tmds-render pipeline layout"),
            bind_group_layouts: &[
                Some(&frame_layout),
                Some(&draw_layout),
                Some(&texture_layout),
            ],
            immediate_size: 0,
        });
        let frame_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tmds-render frame uniforms"),
            size: size_of::<FrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let draw_stride = align_up(
            draw_uniform_size(),
            u64::from(device.limits().min_uniform_buffer_offset_alignment),
        );
        let draw_capacity = FIRST_DRAW_SLOTS;
        let (draw_buffer, draw_bind_group) =
            create_draw_buffer(device, &draw_layout, draw_stride, draw_capacity);
        let (_, blank) =
            upload_texture(device, queue, &texture_layout, 1, 1, &[255, 255, 255, 255]);
        Self {
            device: device.clone(),
            queue: queue.clone(),
            shader,
            frame_layout,
            draw_layout,
            texture_layout,
            pipeline_layout,
            pipelines: HashMap::new(),
            frame_buffer,
            draw_buffer,
            draw_bind_group,
            draw_stride,
            draw_capacity,
            draw_work: GpuWork::default(),
            no_room: None,
            staging: Vec::new(),
            blank_texture: blank,
            places: None,
            errors: PendingErrors::default(),
            fail_targets: false,
            targets_made: 0,
            uploads_made: 0,
            overlay: None,
            ribbon: None,
            strands: None,
            over: None,
        }
    }

    /// The device.
    #[must_use]
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// The queue.
    #[must_use]
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Creates an offscreen target of the given size.
    ///
    /// # Errors
    /// [`RenderError::TargetSize`] when a side is 0 or larger than the device allows.
    pub fn create_target(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<OffscreenTarget, RenderError> {
        self.create_target_shown([width, height], [width, height])
    }

    /// One that is drawn with the pixels of `size` and shown with those of `shown`: for a device that is too slow for all of them. Each frame has to end with
    /// [`Renderer::draw_over`], also without a picture over it.
    ///
    /// # Errors
    /// As [`Renderer::create_target`], for both sizes.
    pub fn create_target_shown(
        &mut self,
        size: [u32; 2],
        shown: [u32; 2],
    ) -> Result<OffscreenTarget, RenderError> {
        let max = self
            .device
            .limits()
            .max_texture_dimension_2d
            .min(MAX_TARGET_SIDE);
        for [width, height] in [size, shown] {
            if width == 0 || height == 0 || width > max || height > max {
                return Err(RenderError::TargetSize { width, height, max });
            }
        }
        let scopes = ErrorScopes::push(&self.device);
        let mut target = self.create_target_unscoped(size[0], size[1]);
        if shown != size {
            target.sheet = Some(self.create_sheet(&target, shown));
        }
        target.work = scopes.pop(&mut self.errors);
        self.targets_made += 1;
        Ok(target)
    }

    fn create_sheet(&self, target: &OffscreenTarget, size: [u32; 2]) -> Sheet {
        let color = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("tmds-render shown colour"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let from = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tmds-render frame to be shown"),
            layout: &self.texture_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&target.color_view),
            }],
        });
        Sheet {
            size,
            view: color.create_view(&wgpu::TextureViewDescriptor::default()),
            color,
            from,
        }
    }

    fn create_target_unscoped(&self, width: u32, height: u32) -> OffscreenTarget {
        let size = wgpu::Extent3d {
            // Wider than any device allows: an error, and invalid textures.
            width: if self.fail_targets { u32::MAX } else { width },
            height,
            depth_or_array_layers: 1,
        };
        let make = |label: &str, format: wgpu::TextureFormat, usage: wgpu::TextureUsages| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let color = make(
            "tmds-render colour",
            COLOR_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let w = make(
            "tmds-render W",
            W_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let w_copy = make(
            "tmds-render W copy",
            W_FORMAT,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let depth = make(
            "tmds-render depth",
            DEPTH_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
        let w_view = w.create_view(&wgpu::TextureViewDescriptor::default());
        let w_copy_view = w_copy.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        let frame_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tmds-render frame bind group"),
            layout: &self.frame_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.frame_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&w_copy_view),
                },
            ],
        });
        OffscreenTarget {
            width,
            height,
            color,
            color_view,
            w,
            w_view,
            w_copy,
            depth,
            depth_view,
            frame_bind_group,
            sheet: None,
            work: GpuWork::default(),
            frame: RefCell::default(),
        }
    }

    /// Validates a model and uploads its geometry and textures.
    ///
    /// # Errors
    /// Index out of range, texture data of the wrong size, or a model past [`limits`].
    pub fn upload(&mut self, model: &RenderModel) -> Result<GpuModel, RenderError> {
        self.uploads_made += 1;
        // Everything is counted and checked before anything is allocated.
        let stats = validate_model(model)?;
        let lim = self.device.limits();
        let max_side = lim.max_texture_dimension_2d.min(limits::MAX_TEXTURE_SIDE);
        for (index, t) in model.textures.iter().enumerate() {
            if t.width > max_side || t.height > max_side {
                return Err(RenderError::TextureDims {
                    index,
                    name: t.name.clone(),
                    width: t.width,
                    height: t.height,
                    max: max_side,
                });
            }
        }
        let vertex = size_of::<GpuVertex>() as u64;
        let tri_bytes = buffer_bytes(
            "triangle buffer",
            stats.triangles,
            3 * vertex,
            lim.max_buffer_size,
        )?;
        let wire_bytes = buffer_bytes(
            "wireframe buffer",
            stats.edges,
            2 * vertex,
            lim.max_buffer_size,
        )?;

        let scopes = ErrorScopes::push(&self.device);
        let textures = model
            .textures
            .iter()
            .map(|t| self.make_texture(t))
            .collect();

        // Exact capacities from the counts; vertices are converted straight into the buffers.
        let as_usize = |b: u64| usize::try_from(b / vertex).unwrap_or(0);
        let mut tri: Vec<GpuVertex> = Vec::with_capacity(as_usize(tri_bytes));
        let mut wire: Vec<GpuVertex> = Vec::with_capacity(as_usize(wire_bytes));
        let mut meshes = Vec::with_capacity(model.meshes.len());
        for mesh in &model.meshes {
            let tri_start = tri.len();
            let wire_start = wire.len();
            for prim in &mesh.primitives {
                let v = &prim.vertices;
                for poly in formula::polygon_iter(prim.kind, v.len()) {
                    for t in poly.triangles() {
                        tri.extend(t.iter().map(|&i| to_gpu_vertex(&v[i])));
                    }
                    for e in poly.edges() {
                        wire.extend(e.iter().map(|&i| to_gpu_vertex(&v[i])));
                    }
                }
            }
            meshes.push(GpuMesh {
                material: mesh.material,
                triangles: tri_start as u32..tri.len() as u32,
                edges: wire_start as u32..wire.len() as u32,
                matrix: mesh.matrix,
                normal_matrix: mesh.normal_matrix,
                billboard: mesh.billboard,
            });
        }
        let make = |label: &str, data: &[GpuVertex]| {
            (!data.is_empty()).then(|| {
                filled_buffer(
                    &self.device,
                    &self.queue,
                    label,
                    wgpu::BufferUsages::VERTEX,
                    bytemuck::cast_slice(data),
                )
            })
        };
        let mut out = GpuModel {
            vertices: make("tmds-render triangles", &tri),
            edges: make("tmds-render edges", &wire),
            meshes,
            materials: model.materials.clone(),
            textures,
            work: GpuWork::default(),
        };
        out.work = scopes.pop(&mut self.errors);
        Ok(out)
    }

    /// Room for strands, with nothing in it. What becomes of it is known later ([`GpuStrands::work`]).
    #[must_use]
    pub fn new_strands(&mut self) -> GpuStrands {
        self.uploads_made += 1;
        let scopes = ErrorScopes::push(&self.device);
        let mut out = GpuStrands::new(&self.device);
        out.work = scopes.pop(&mut self.errors);
        out
    }

    /// Puts points behind those that are there, each with the colour of the stretch that begins there, as many as there is room for. How many that were.
    pub fn push_strands(
        &self,
        to: &GpuStrands,
        points: &[StrandPoint],
        colors: &[[u8; 4]],
    ) -> usize {
        to.push(&self.queue, points, colors)
    }

    /// Other colours, for all points from the first one on.
    pub fn paint_strands(&self, of: &GpuStrands, colors: &[[u8; 4]]) {
        of.paint(&self.queue, colors);
    }

    /// Uploads a texture on its own, for [`DrawInstance::texture`].
    ///
    /// # Errors
    /// Data of the wrong size, or a side past the device's limit or [`limits::MAX_TEXTURE_SIDE`].
    pub fn upload_texture(&mut self, image: &RgbaTexture) -> Result<GpuImage, RenderError> {
        self.uploads_made += 1;
        check_texture(0, image)?;
        let max = self.device.limits().max_texture_dimension_2d;
        if image.width.max(image.height) > max {
            return Err(RenderError::TextureDims {
                index: 0,
                name: image.name.clone(),
                width: image.width,
                height: image.height,
                max,
            });
        }
        let scopes = ErrorScopes::push(&self.device);
        let texture = self.make_texture(image);
        let work = scopes.pop(&mut self.errors);
        Ok(GpuImage { texture, work })
    }

    fn make_texture(&self, t: &RgbaTexture) -> GpuTexture {
        let has_partial_alpha = t.rgba.as_chunks::<4>().0.iter().any(|p| {
            let a = formula::rgba8_to_5(p[3]);
            a > 0 && a < 31
        });
        let (texture, bind_group) = upload_texture(
            &self.device,
            &self.queue,
            &self.texture_layout,
            t.width,
            t.height,
            &t.rgba,
        );
        GpuTexture {
            width: t.width,
            height: t.height,
            has_partial_alpha,
            texture,
            bind_group,
        }
    }

    /// Validates an overlay ([`validate_overlay`]) and uploads its lines.
    ///
    /// # Errors
    /// [`RenderError::TooLarge`] past [`crate::overlay::limits::MAX_OVERLAY_LINES`],
    /// [`RenderError::BadOverlay`] for a non-finite coordinate, [`RenderError::BufferTooLarge`] past the device's
    /// buffer limit. All checked before anything is allocated.
    pub fn upload_overlay(&mut self, overlay: &LineOverlay) -> Result<GpuOverlay, RenderError> {
        self.uploads_made += 1;
        let lines = validate_overlay(overlay)?;
        buffer_bytes(
            "overlay buffer",
            lines,
            2 * LINE_VERTEX_SIZE,
            self.device.limits().max_buffer_size,
        )?;
        buffer_bytes(
            "overlay triangle buffer",
            overlay.filled.len(),
            3 * LINE_VERTEX_SIZE,
            self.device.limits().max_buffer_size,
        )?;
        let is_ribbon = !overlay.along.is_empty();
        if is_ribbon {
            buffer_bytes(
                "ribbon buffer",
                // The two points at its ends.
                lines + 1,
                ribbon::MOST_BYTES_PER_LINE,
                self.device.limits().max_buffer_size,
            )?;
        }
        let scopes = ErrorScopes::push(&self.device);
        let vertices = if is_ribbon {
            Vec::new()
        } else {
            line_vertices(overlay)
        };
        let filled = filled_vertices(overlay);
        let ribbon = is_ribbon.then(|| ribbon::upload(&self.device, &self.queue, overlay));
        let mut out = GpuOverlay {
            buffer: upload_vertices(&self.device, &self.queue, &vertices),
            // ≤ 2 · MAX_OVERLAY_LINES, far below u32::MAX.
            vertices: 2 * lines as u32,
            filled: upload_vertices(&self.device, &self.queue, &filled)
                .map(|b| (b, filled.len() as u32)),
            ribbon: ribbon.flatten(),
            draw: Cell::new(crate::overlay::plain(overlay)),
            work: GpuWork::default(),
        };
        out.work = scopes.pop(&mut self.errors);
        Ok(out)
    }

    /// Gives a ribbon other values: a pair for each line that was uploaded, for its start and its end. Its places stay on the GPU. Another
    /// number of values changes nothing, nor do values for hair lines.
    pub fn set_values(
        &mut self,
        overlay: &GpuOverlay,
        values: impl ExactSizeIterator<Item = [f32; 2]>,
    ) {
        if let Some(r) = &overlay.ribbon
            && values.len() == overlay.line_count() as usize
        {
            r.set_values(&self.queue, values);
        }
    }

    /// An empty ribbon that grows ([`Renderer::grow`]) and has room for its last `most` points: afterwards nothing is allocated for it any more.
    ///
    /// # Errors
    /// [`RenderError::BufferTooLarge`] past the device's buffer limit.
    pub fn growing_ribbon(&mut self, most: usize) -> Result<GpuOverlay, RenderError> {
        let most = most.clamp(1, crate::overlay::limits::MAX_OVERLAY_LINES);
        let [bytes, _] = ribbon::growing_bytes(most);
        buffer_bytes(
            "growing ribbon buffer",
            1,
            bytes,
            self.device.limits().max_buffer_size,
        )?;
        self.uploads_made += 1;
        let scopes = ErrorScopes::push(&self.device);
        let mut out = GpuOverlay {
            buffer: None,
            vertices: 0,
            filled: None,
            ribbon: Some(ribbon::growing(&self.device, most)),
            draw: Cell::new(crate::overlay::plain(&LineOverlay::new())),
            work: GpuWork::default(),
        };
        out.work = scopes.pop(&mut self.errors);
        Ok(out)
    }

    /// Adds points to a ribbon that grows. `anew`: it has no others then. For one that was uploaded whole it does nothing.
    pub fn grow(
        &mut self,
        overlay: &mut GpuOverlay,
        anew: bool,
        points: impl Iterator<Item = ribbon::RibbonPoint>,
    ) {
        if let Some(r) = &mut overlay.ribbon {
            r.grow(&self.queue, anew, points);
        }
    }

    /// For tests: how many bytes of ribbons' looks have been written to the GPU so far.
    #[doc(hidden)]
    #[must_use]
    pub fn look_bytes_written(&self) -> usize {
        self.ribbon.as_ref().map_or(0, |r| r.look_bytes)
    }

    /// Looks for newly resolved error scopes without blocking and passes what they caught to the models, overlays and
    /// targets concerned ([`GpuWork`]). `waker` is woken when one that is still unresolved resolves (an app passes a
    /// waker that requests a repaint, so a late error shows even when nothing else redraws).
    pub fn poll_errors(&mut self, waker: &Waker) {
        self.errors.harvest(waker);
    }

    /// The first GPU error (out of memory, validation) caught by this renderer's error scopes since the last call,
    /// whatever it belongs to; later ones are dropped. Polls without blocking. For tests and one-off renders; an app
    /// asks the [`GpuWork`] of what it shows.
    pub fn take_error(&mut self) -> Option<String> {
        self.errors.harvest(Waker::noop());
        self.errors.first.take()
    }

    /// Waits for every pending error scope and returns the first error, if any. On the web the scopes
    /// only resolve after control returns to the browser, so [`Renderer::take_error`] right after a
    /// frame would miss them; this awaits them.
    pub async fn flush_errors(&mut self) -> Option<String> {
        let mut first = self.errors.first.take();
        for w in std::mem::take(&mut self.errors.waiting) {
            w.work.0.waiting.set(w.work.0.waiting.get() - 1);
            if let Some(e) = w.scope.await {
                let e = e.to_string();
                w.work.fail(e.clone());
                first.get_or_insert(e);
            }
        }
        first
    }

    /// For tests: `late` holds every result back until the second [`Renderer::poll_errors`] after the work, as on the web
    /// where none is known right after the call. (A view polls in more than one place: what was made before the last
    /// of them is known in the same frame, what the drawing itself does a frame later.) `fail_targets` makes the
    /// textures of new targets, and a larger buffer for the per-draw uniforms, really fail, as when the GPU's memory
    /// is full.
    #[doc(hidden)]
    pub fn simulate(&mut self, late: bool, fail_targets: bool) {
        self.errors.late = late;
        self.fail_targets = fail_targets;
    }

    /// For tests: how many models, textures and overlays have been uploaded so far.
    #[doc(hidden)]
    #[must_use]
    pub fn uploads_made(&self) -> usize {
        self.uploads_made
    }

    /// For tests: how many targets have been allocated so far.
    #[doc(hidden)]
    #[must_use]
    pub fn targets_made(&self) -> usize {
        self.targets_made
    }

    fn pipeline(&mut self, kind: PipeKind, cull: Cull, many: bool) -> &wgpu::RenderPipeline {
        let key = (kind, cull, many);
        if !self.pipelines.contains_key(&key) {
            let p = self.create_pipeline(kind, cull, many);
            self.pipelines.insert(key, p);
        }
        // Inserted above when missing.
        &self.pipelines[&key]
    }

    fn create_pipeline(&self, kind: PipeKind, cull: Cull, many: bool) -> wgpu::RenderPipeline {
        let replace = wgpu::BlendComponent::REPLACE;
        let (topology, vs, fs) = match kind {
            PipeKind::Wire { .. } => (wgpu::PrimitiveTopology::LineList, "vs_wire", "fs_wire"),
            PipeKind::Shadow(_) => (
                wgpu::PrimitiveTopology::TriangleList,
                "vs_main",
                "fs_shadow",
            ),
            _ => (wgpu::PrimitiveTopology::TriangleList, "vs_main", "fs_main"),
        };
        let (vs, fs) = match (many, kind) {
            (false, _) => (vs, fs),
            (true, PipeKind::Wire { .. }) => ("vs_wire_many", fs),
            (true, _) => ("vs_many", "fs_many"),
        };
        let vertices = Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<GpuVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x2, 4 => Uint32
            ],
        });
        let places = Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<CrowdPlace>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![
                5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Unorm8x4
            ],
        });
        let buffers = [vertices, places];
        let color_blend = match kind {
            PipeKind::Translucent { .. } | PipeKind::Shadow(_) => Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::SrcAlpha,
                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                    operation: wgpu::BlendOperation::Add,
                },
                // The framebuffer keeps the larger alpha (hw).
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Max,
                },
            }),
            _ => Some(wgpu::BlendState {
                color: replace,
                alpha: replace,
            }),
        };
        let color_writes = match kind {
            PipeKind::Shadow(ShadowStep::Mask | ShadowStep::Clear)
            | PipeKind::CarMark { .. }
            | PipeKind::Depth { .. } => wgpu::ColorWrites::empty(),
            _ => wgpu::ColorWrites::ALL,
        };
        let w_writes = match kind {
            PipeKind::Opaque { .. } => wgpu::ColorWrites::ALL,
            _ => wgpu::ColorWrites::empty(),
        };
        let (compare, write) = match kind {
            PipeKind::Opaque { depth_equal } => (
                if depth_equal {
                    wgpu::CompareFunction::Always
                } else {
                    wgpu::CompareFunction::Less
                },
                true,
            ),
            PipeKind::Translucent {
                depth_equal,
                depth_write,
                ..
            } => (
                if depth_equal {
                    wgpu::CompareFunction::Always
                } else {
                    wgpu::CompareFunction::Less
                },
                depth_write,
            ),
            // It may have written its own depth.
            PipeKind::CarMark { depth_equal } => (
                if depth_equal {
                    wgpu::CompareFunction::Always
                } else {
                    wgpu::CompareFunction::LessEqual
                },
                false,
            ),
            PipeKind::Depth { depth_equal } => (
                if depth_equal {
                    wgpu::CompareFunction::Always
                } else {
                    wgpu::CompareFunction::Less
                },
                true,
            ),
            PipeKind::Wire { depth_test } => (
                if depth_test {
                    wgpu::CompareFunction::LessEqual
                } else {
                    wgpu::CompareFunction::Always
                },
                false,
            ),
            PipeKind::Shadow(ShadowStep::Clear) => (wgpu::CompareFunction::Always, false),
            PipeKind::Shadow(_) => (wgpu::CompareFunction::Less, false),
        };
        use wgpu::StencilOperation::{Invert, Keep, Replace, Zero};
        let face = |compare, depth_fail_op, pass_op| wgpu::StencilFaceState {
            compare,
            fail_op: Keep,
            depth_fail_op,
            pass_op,
        };
        let always = wgpu::CompareFunction::Always;
        let shadow_bits = STENCIL_SHADOW_ID | STENCIL_SHADOW_MASK;
        let (stencil_face, read_mask, write_mask) = match kind {
            // Whether the topmost opaque pixel has the shadow's polygon ID.
            PipeKind::Opaque { .. } => (face(always, Keep, Replace), 0, STENCIL_SHADOW_ID),
            // A translucent pixel is not drawn over a translucent pixel with the same polygon ID. From then on it is its own ID that a shadow
            // goes by, not that of what is behind it: a lamp over the body of its car is darkened. After the last shadow the bit stays as it is:
            // the ribbons take it for what is a car, also behind smoke and leaves.
            PipeKind::Translucent { before_shadow, .. } => (
                face(wgpu::CompareFunction::NotEqual, Keep, Replace),
                STENCIL_TRANSLUCENT,
                if before_shadow {
                    STENCIL_TRANSLUCENT | STENCIL_SHADOW_ID
                } else {
                    STENCIL_TRANSLUCENT
                },
            ),
            PipeKind::CarMark { .. } => (face(always, Keep, Replace), 0, STENCIL_SHADOW_ID),
            PipeKind::Shadow(ShadowStep::Mask) => {
                (face(always, Replace, Keep), 0, STENCIL_SHADOW_MASK)
            }
            // Marked and of another ID; inverting both bits unmarks the pixel and gives it the ID.
            PipeKind::Shadow(ShadowStep::Darken) => (
                face(wgpu::CompareFunction::Equal, Keep, Invert),
                shadow_bits,
                shadow_bits,
            ),
            PipeKind::Shadow(ShadowStep::Clear) => {
                (face(always, Zero, Zero), 0, STENCIL_SHADOW_MASK)
            }
            PipeKind::Wire { .. } | PipeKind::Depth { .. } => {
                (wgpu::StencilFaceState::IGNORE, 0, 0)
            }
        };
        let cull_mode = match cull {
            Cull::None => None,
            Cull::Back => Some(wgpu::Face::Back),
            Cull::Front => Some(wgpu::Face::Front),
        };
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("tmds-render pipeline"),
                layout: Some(&self.pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &self.shader,
                    entry_point: Some(vs),
                    buffers: &buffers[..1 + usize::from(many)],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(compare),
                    stencil: wgpu::StencilState {
                        front: stencil_face,
                        back: stencil_face,
                        read_mask,
                        write_mask,
                    },
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some(fs),
                    targets: &[
                        Some(wgpu::ColorTargetState {
                            format: COLOR_FORMAT,
                            blend: color_blend,
                            write_mask: color_writes,
                        }),
                        Some(wgpu::ColorTargetState {
                            format: W_FORMAT,
                            blend: None,
                            write_mask: w_writes,
                        }),
                    ],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
    }

    fn ensure_draw_capacity(&mut self, slots: u64) -> Result<(), RenderError> {
        // On the web a buffer that did not fit is only known now, and there is no other one.
        if let Some(e) = self.draw_work.error() {
            self.no_room = Some((self.draw_capacity, e));
            self.draw_capacity = 0;
            self.draw_work = GpuWork::default();
        }
        if slots <= self.draw_capacity {
            return Ok(());
        }
        let cap = grown_slots(
            slots.max(FIRST_DRAW_SLOTS),
            self.draw_stride,
            self.device.limits().max_buffer_size,
        )?;
        if let Some((failed, e)) = &self.no_room
            && cap >= *failed
        {
            return Err(RenderError::DrawBuffer(e.clone()));
        }
        self.replace_draw_buffer(cap).map_err(|e| {
            self.no_room = Some((cap, e.clone()));
            RenderError::DrawBuffer(e)
        })
    }

    /// Lets a scene that had too many parts for the GPU's memory be tried again: something else is about to be shown, so
    /// memory may have been freed. Until then it fails without asking the GPU.
    pub fn retry(&mut self) {
        self.no_room = None;
    }

    /// Replaces the buffer of the per-draw uniforms, unless the new one is known not to fit.
    fn replace_draw_buffer(&mut self, slots: u64) -> Result<(), String> {
        let scopes = ErrorScopes::push(&self.device);
        // A size no device allows, as [`Renderer::simulate`] asks.
        let stride = if self.fail_targets && slots > FIRST_DRAW_SLOTS {
            1 << 40
        } else {
            self.draw_stride
        };
        let (buf, bg) = create_draw_buffer(&self.device, &self.draw_layout, stride, slots);
        let work = scopes.pop(&mut self.errors);
        if let Some(e) = work.error() {
            return Err(e);
        }
        // Earlier frames that used the old one are submitted.
        std::mem::replace(&mut self.draw_buffer, buf).destroy();
        self.draw_bind_group = bg;
        self.draw_capacity = slots;
        self.draw_work = work;
        Ok(())
    }

    /// Draws `model` with `scene` into `target` and submits the work. GPU errors during it are
    /// the target's ([`OffscreenTarget::frame`]).
    ///
    /// # Errors
    /// [`RenderError::BufferTooLarge`] when the per-draw uniforms exceed the device's buffer limit.
    pub fn render(
        &mut self,
        target: &OffscreenTarget,
        model: &GpuModel,
        scene: &Scene,
    ) -> Result<wgpu::SubmissionIndex, RenderError> {
        self.render_with_overlays(target, model, scene, &[])
    }

    /// [`Renderer::render`], then the overlays in a third pass, in order: each line `p` is drawn at
    /// `p · draw.matrix · ModelTransform · view · projection`, depth-tested against the model (no depth write) or
    /// on top, alpha-blended by its colour's alpha.
    ///
    /// # Errors
    /// As [`Renderer::render`]; [`RenderError::TooLarge`] for overlays with more than
    /// [`crate::overlay::limits::MAX_OVERLAY_MATRICES`] different matrices.
    pub fn render_with_overlays(
        &mut self,
        target: &OffscreenTarget,
        model: &GpuModel,
        scene: &Scene,
        overlays: &[OverlayDraw<'_>],
    ) -> Result<wgpu::SubmissionIndex, RenderError> {
        overlay_slots(overlays)?;
        let inst = [Inst {
            model,
            transform: scene.model,
            materials: &model.materials,
            texture: None,
            shadow: false,
            hides_ribbons: false,
            tint: [0; 4],
            many: None,
        }];
        let base = transform_matrix(&scene.model);
        self.render_scoped(target, &inst, scene, (overlays, &[]), &base)
    }

    /// Draws a whole scene: every instance with its own transform and materials, in one frame with one depth
    /// buffer, then the overlays (in world space: each line `p` at `p · draw.matrix · view · projection`).
    /// [`Scene::model`] is not used.
    ///
    /// **The caller decides the order.** Nothing is sorted: opaque pixels are drawn first and translucent ones after
    /// them, both in list order (instance by instance, mesh by mesh in the model's order), as the DS does with the
    /// manual sorting the game uses. A translucent pixel is not drawn over another with the same polygon ID, so where
    /// two overlap the **first** in the list shows. Pass the instances in the game's draw order.
    ///
    /// Everything is counted and checked before any GPU work ([`validate_instances`]), and the per-draw
    /// uniforms against the device's buffer limit.
    ///
    /// # Errors
    /// [`RenderError::TooLarge`] past [`limits::MAX_INSTANCES`], [`limits::MAX_SCENE_MESHES`] or
    /// [`crate::overlay::limits::MAX_OVERLAY_MATRICES`]; [`RenderError::BadInstance`]; [`RenderError::BufferTooLarge`]
    /// when the per-draw uniforms exceed the device's buffer limit.
    pub fn render_scene(
        &mut self,
        target: &OffscreenTarget,
        instances: &[DrawInstance<'_>],
        scene: &Scene,
        overlays: &[OverlayDraw<'_>],
    ) -> Result<wgpu::SubmissionIndex, RenderError> {
        self.render_crowd(target, instances, &Many::default(), scene, overlays)
    }

    /// [`Renderer::render_scene`] with models that stand at thousands of places.
    ///
    /// # Errors
    /// As there, and [`RenderError::TooLarge`] past [`limits::MAX_CROWD_PLACES`].
    pub fn render_crowd(
        &mut self,
        target: &OffscreenTarget,
        instances: &[DrawInstance<'_>],
        many: &Many<'_>,
        scene: &Scene,
        overlays: &[OverlayDraw<'_>],
    ) -> Result<wgpu::SubmissionIndex, RenderError> {
        let Many { crowds, strands } = *many;
        overlay_slots(overlays)?;
        validate_instances(instances)?;
        validate_crowds(crowds)?;
        let mut insts: Vec<Inst<'_>> = Vec::with_capacity(instances.len() + crowds.len());
        let mut first = 0;
        let mut order: Vec<&Crowd<'_>> = crowds.iter().filter(|c| !c.places.is_empty()).collect();
        order.sort_by_key(|c| c.before);
        let mut left = order.iter().peekable();
        for (k, i) in instances.iter().enumerate() {
            while let Some(c) = left.next_if(|c| c.before <= k) {
                insts.push(Inst::of_crowd(c, &mut first));
            }
            insts.push(Inst {
                model: i.model,
                transform: i.transform,
                materials: i.materials.unwrap_or(&i.model.materials),
                texture: i.texture,
                shadow: i.shadow,
                hides_ribbons: i.hides_ribbons,
                tint: i.tint,
                many: None,
            });
        }
        insts.extend(left.map(|c| Inst::of_crowd(c, &mut first)));
        let scopes = ErrorScopes::push(&self.device);
        self.write_places(&order);
        let places = scopes.pop(&mut self.errors);
        let drawn = self.render_scoped(target, &insts, scene, (overlays, strands), &IDENTITY4);
        if let Some(e) = places.error() {
            target.frame.borrow().fail(e);
        }
        drawn
    }

    /// Where the crowds stand, one after the other, in a buffer that grows with them.
    fn write_places(&mut self, crowds: &[&Crowd<'_>]) {
        let count: usize = crowds.iter().map(|c| c.places.len()).sum();
        if count == 0 {
            return;
        }
        if self.places.as_ref().is_none_or(|(_, room)| *room < count) {
            let room = count.next_power_of_two();
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("tmds-render places of crowds"),
                size: (room * size_of::<CrowdPlace>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            // Earlier frames that used the old one are submitted.
            if let Some((old, _)) = self.places.replace((buffer, room)) {
                old.destroy();
            }
        }
        let Some((buffer, _)) = &self.places else {
            return;
        };
        let mut at = 0;
        for c in crowds {
            let bytes: &[u8] = bytemuck::cast_slice(c.places);
            self.queue.write_buffer(buffer, at, bytes);
            at += bytes.len() as u64;
        }
    }

    fn render_scoped(
        &mut self,
        target: &OffscreenTarget,
        instances: &[Inst<'_>],
        scene: &Scene,
        over: (&[OverlayDraw<'_>], &[StrandsDraw<'_>]),
        overlay_base: &Mat4,
    ) -> Result<wgpu::SubmissionIndex, RenderError> {
        let scopes = ErrorScopes::push(&self.device);
        let out = self.render_unscoped(target, instances, scene, over, overlay_base);
        *target.frame.borrow_mut() = scopes.pop(&mut self.errors);
        out
    }

    fn render_unscoped(
        &mut self,
        target: &OffscreenTarget,
        instances: &[Inst<'_>],
        scene: &Scene,
        (overlays, strands): (&[OverlayDraw<'_>], &[StrandsDraw<'_>]),
        overlay_base: &Mat4,
    ) -> Result<wgpu::SubmissionIndex, RenderError> {
        let aspect = target.width as f32 / target.height as f32;
        let cam = sanitize_camera(scene);
        let view = look_at(cam.eye, cam.target, cam.up);
        let proj = perspective(cam.fov_y, aspect, cam.near, cam.far);
        let view_rot = upper3(&view);

        // Uniform slots: one per drawn mesh (opaque pass and wireframe), one more for meshes that can be
        // translucent. At most 2 · MAX_SCENE_MESHES (or 2 · MAX_MESHES on the single-model path), and the buffer
        // is checked against the device's limit before it grows.
        let plan = plan_draws(instances, scene, &view, &view_rot);
        self.ensure_draw_capacity((plan.uniforms.len() as u64).max(1))?;

        self.queue.write_buffer(
            &self.frame_buffer,
            0,
            bytemuck::bytes_of(&frame_uniform(scene, &proj, &view, &view_rot, cam.far)),
        );
        // The size fits: `ensure_draw_capacity` checked the slots against the device's buffer limit.
        let mut bytes = std::mem::take(&mut self.staging);
        bytes.clear();
        bytes.resize((self.draw_stride as usize) * plan.uniforms.len(), 0);
        for (i, u) in plan.uniforms.iter().enumerate() {
            let off = i * self.draw_stride as usize;
            bytes[off..off + size_of::<DrawUniform>()].copy_from_slice(bytemuck::bytes_of(u));
        }
        if !bytes.is_empty() {
            self.queue.write_buffer(&self.draw_buffer, 0, &bytes);
        }
        self.staging = bytes;

        // Make sure every pipeline exists before the passes borrow `self`.
        for d in plan.pass_a.iter().chain(&plan.pass_b).chain(&plan.depths) {
            self.pipeline(d.kind, d.cull, instances[d.instance].many.is_some());
        }

        let clear = wgpu::Color {
            r: f64::from(formula::expand6(scene.clear_color.r)) / 63.0,
            g: f64::from(formula::expand6(scene.clear_color.g)) / 63.0,
            b: f64::from(formula::expand6(scene.clear_color.b)) / 63.0,
            a: f64::from(scene.clear_alpha.min(31)) / 31.0,
        };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("tmds-render frame"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("tmds-render pass A"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &target.color_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(clear),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &target.w_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 1.0e30,
                                g: 0.0,
                                b: 0.0,
                                a: 0.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Store,
                    }),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.encode_draws(&mut pass, target, instances, &plan.pass_a);
        }
        encoder.copy_texture_to_texture(
            target.w.as_image_copy(),
            target.w_copy.as_image_copy(),
            wgpu::Extent3d {
                width: target.width,
                height: target.height,
                depth_or_array_layers: 1,
            },
        );
        {
            let mut pass = go_on(&mut encoder, target, "tmds-render pass B");
            self.encode_draws(&mut pass, target, instances, &plan.pass_b);
        }
        if overlays.iter().any(|d| d.overlay.ribbon.is_none()) {
            let base_view_proj = mul4(&mul4(overlay_base, &view), &proj);
            self.encode_overlays(&mut encoder, target, overlays, &base_view_proj);
        }
        if strands.iter().any(|d| !d.strands.is_empty()) {
            let make = || StrandGpu::new(&self.device, DEPTH_FORMAT, COLOR_FORMAT);
            let over = strands::Over {
                color: &target.color_view,
                depth: &target.depth_view,
                size: [target.width, target.height],
                view_proj: mul4(&view, &proj),
                near: cam.near,
            };
            let own = self.strands.get_or_insert_with(make);
            own.encode((&self.device, &self.queue), &mut encoder, &over, strands);
        }
        // Pass D: the ribbons, over the hair lines.
        if overlays.iter().any(|d| d.overlay.ribbon.is_some()) {
            if !plan.depths.is_empty() {
                let label = "tmds-render pass D (depth before the ribbons)";
                let mut pass = go_on(&mut encoder, target, label);
                self.encode_draws(&mut pass, target, instances, &plan.depths);
            }
            let device = &self.device;
            let make = || RibbonGpu::new(device, DEPTH_FORMAT, COLOR_FORMAT);
            let over = ribbon::Over {
                color: &target.color_view,
                depth: &target.depth_view,
                height: target.height,
                base: overlay_base,
                view_proj: mul4(&view, &proj),
                zoom: proj[1][1],
                eye: cam.eye,
                // The camera looks down -z.
                forward: [-view[0][2], -view[1][2], -view[2][2]],
                near: cam.near,
            };
            self.ribbon.get_or_insert_with(make).encode(
                (device, &self.queue),
                &mut encoder,
                &over,
                overlays,
            );
        }
        Ok(self.queue.submit([encoder.finish()]))
    }

    /// Pass C: the overlays over the finished frame (colour and depth loaded; depth not written).
    fn encode_overlays(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &OffscreenTarget,
        overlays: &[OverlayDraw<'_>],
        base_view_proj: &Mat4,
    ) {
        let device = &self.device;
        let ov = self.overlay.get_or_insert_with(|| OverlayGpu::new(device));
        // Checked by the caller already.
        let Ok((matrices, slots)) = overlay_slots(overlays) else {
            return;
        };
        ov.ensure_capacity(device, matrices.len() as u64);
        let stride = ov.stride as usize;
        let mut bytes = vec![0u8; stride * matrices.len()];
        for (i, m) in matrices.iter().enumerate() {
            let u = OverlayUniform {
                mvp: mul4(m, base_view_proj),
            };
            bytes[i * stride..i * stride + size_of::<OverlayUniform>()]
                .copy_from_slice(bytemuck::bytes_of(&u));
        }
        self.queue.write_buffer(&ov.buffer, 0, &bytes);
        for d in overlays {
            for fills in [false, true] {
                // Most overlays have no triangles, and need no pipeline for them.
                if !fills || d.overlay.filled.is_some() {
                    let kind = (d.depth_test, fills);
                    ov.pipeline(device, kind, DEPTH_FORMAT, COLOR_FORMAT);
                }
            }
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("tmds-render pass C (overlays)"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        // State that is set already is not set again: of hundreds of lines only the buffers differ.
        let (mut last_pipeline, mut last_slot) = (None, None);
        for (d, slot) in overlays.iter().zip(slots) {
            let filled = d.overlay.filled.as_ref().map(|(b, n)| (b, *n, true));
            let lines = d.overlay.buffer.as_ref();
            let lines = lines.map(|b| (b, d.overlay.vertices, false));
            for (buffer, vertices, fills) in filled.into_iter().chain(lines) {
                let kind = (d.depth_test, fills);
                let Some(pipeline) = ov.get(kind) else {
                    continue;
                };
                if last_pipeline.replace(kind) != Some(kind) {
                    pass.set_pipeline(pipeline);
                }
                if last_slot.replace(slot) != Some(slot) {
                    pass.set_bind_group(0, &ov.bind_group, &[(slot * stride) as u32]);
                }
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..vertices, 0..1);
            }
        }
    }

    fn encode_draws(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        target: &OffscreenTarget,
        instances: &[Inst<'_>],
        draws: &[DrawCall],
    ) {
        pass.set_bind_group(0, &target.frame_bind_group, &[]);
        // State already set, so a scene of many draws doesn't repeat it (pointer identity only).
        let mut last_pipeline: Option<(PipeKind, Cull, bool)> = None;
        let mut last_buffer: Option<*const wgpu::Buffer> = None;
        let mut last_texture: Option<*const wgpu::BindGroup> = None;
        let mut last_stencil: Option<u32> = None;
        for d in draws {
            let Some(inst) = instances.get(d.instance) else {
                continue;
            };
            let key = (d.kind, d.cull, inst.many.is_some());
            let Some(pipeline) = self.pipelines.get(&key) else {
                continue;
            };
            let model = inst.model;
            let Some(mesh) = model.meshes.get(d.mesh) else {
                continue;
            };
            let (buffer, range) = match d.kind {
                PipeKind::Wire { .. } => (model.edges.as_ref(), &mesh.edges),
                _ => (model.vertices.as_ref(), &mesh.triangles),
            };
            let Some(buffer) = buffer else { continue };
            if range.is_empty() {
                continue;
            }
            let texture = d
                .texture
                .and_then(|t| inst.texture(t))
                .map_or(&self.blank_texture, |t| &t.bind_group);
            if last_pipeline != Some(key) {
                pass.set_pipeline(pipeline);
                last_pipeline = Some(key);
            }
            let offset = (d.uniform as u64 * self.draw_stride) as u32;
            pass.set_bind_group(1, &self.draw_bind_group, &[offset]);
            if last_texture != Some(std::ptr::from_ref(texture)) {
                pass.set_bind_group(2, texture, &[]);
                last_texture = Some(std::ptr::from_ref(texture));
            }
            if last_stencil != Some(d.stencil) {
                pass.set_stencil_reference(d.stencil);
                last_stencil = Some(d.stencil);
            }
            if last_buffer != Some(std::ptr::from_ref(buffer)) {
                pass.set_vertex_buffer(0, buffer.slice(..));
                last_buffer = Some(std::ptr::from_ref(buffer));
            }
            match (&inst.many, &self.places) {
                (None, _) => pass.draw(range.clone(), 0..1),
                (Some(own), Some((places, _))) => {
                    // From its first place on, so that the draw begins at 0, as old graphics cards want it.
                    let from = u64::from(own.start) * size_of::<CrowdPlace>() as u64;
                    pass.set_vertex_buffer(1, places.slice(from..));
                    pass.draw(range.clone(), 0..own.end - own.start);
                }
                (Some(_), None) => {}
            }
        }
    }

    /// Draws pictures over the frame that is in `target`, in the DS's pixels ([`OverDraw`]), the last one on top. To be called after
    /// [`Renderer::render_scene`]; what goes wrong on the GPU is the frame's ([`OffscreenTarget::frame`]). A frame that is shown larger than it is drawn is
    /// enlarged first, so the pictures over it have all the pixels.
    ///
    /// # Errors
    /// [`RenderError::TooLarge`] past [`crate::over::limits::MAX_OVER_DRAWS`].
    pub fn draw_over(
        &mut self,
        target: &OffscreenTarget,
        draws: &[OverDraw<'_>],
    ) -> Result<(), RenderError> {
        let sheet = target.sheet.as_ref();
        if draws.is_empty() && sheet.is_none() {
            return Ok(());
        }
        let mut corners = Vec::new();
        if sheet.is_some() {
            corners.extend(crate::over::enlarged([target.width, target.height]));
        }
        corners.extend(crate::over::vertices(target.shown_size(), draws)?);
        let scopes = ErrorScopes::push(&self.device);
        let (device, layout) = (&self.device, &self.texture_layout);
        let over = self
            .over
            .get_or_insert_with(|| OverGpu::new(device, layout, COLOR_FORMAT));
        over.ensure_capacity(device, corners.len());
        self.queue
            .write_buffer(&over.buffer, 0, bytemuck::cast_slice(&corners));
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("tmds-render over"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("tmds-render pass D (over)"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target.color_view(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: match sheet {
                            // All of it is painted anew.
                            Some(_) => wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            None => wgpu::LoadOp::Load,
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let frame = sheet.map(|s| &s.from).into_iter();
            let images = draws.iter().map(|d| &d.image.texture.bind_group);
            over.draw(&mut pass, frame.chain(images));
        }
        self.queue.submit([encoder.finish()]);
        scopes.pop_for(&mut self.errors, &target.frame.borrow());
        Ok(())
    }

    /// Reads the target's colour back as RGBA8.
    ///
    /// # Errors
    /// [`RenderError::Readback`] when the buffer cannot be mapped, [`RenderError::BufferTooLarge`]
    /// when the image does not fit the device's buffer limit, and natively, where this blocks,
    /// [`RenderError::GpuTimeout`] when the GPU takes longer than [`READBACK_TIMEOUT`].
    pub async fn read_rgba(&self, target: &OffscreenTarget) -> Result<RgbaImage, RenderError> {
        let [width, height] = target.shown_size();
        let unpadded = u64::from(width) * 4;
        let padded = align_up(unpadded, u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT));
        let size = buffer_bytes(
            "readback buffer",
            height as usize,
            padded,
            self.device.limits().max_buffer_size,
        )?;
        let image_len = usize::try_from(unpadded * u64::from(height))
            .map_err(|_| RenderError::Readback("image larger than the address space".into()))?;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tmds-render readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("tmds-render readback"),
            });
        encoder.copy_texture_to_buffer(
            target.color_texture().as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded as u32),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);
        let shared = Arc::new(Mutex::new(MapShared::default()));
        let cb_shared = Arc::clone(&shared);
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let mut s = cb_shared
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            s.result = Some(r.map_err(|e| e.to_string()));
            if let Some(w) = s.waker.take() {
                w.wake();
            }
        });
        // Native: nothing else polls the device, so drive it here until the callback has run, for a limited time.
        // Web: the browser runs the callback; only await it.
        #[cfg(not(target_arch = "wasm32"))]
        wait_bounded(
            "reading back the frame",
            READBACK_TIMEOUT,
            |timeout| match self.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(timeout),
            }) {
                Ok(_) | Err(wgpu::PollError::Timeout) => Ok(()),
                Err(e) => Err(RenderError::Readback(e.to_string())),
            },
            || {
                let s = shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                s.result.is_some()
            },
        )?;
        MapFuture(shared).await.map_err(RenderError::Readback)?;
        let mut rgba = Vec::with_capacity(image_len);
        {
            let view = buffer
                .slice(..)
                .get_mapped_range()
                .map_err(|e| RenderError::Readback(e.to_string()))?;
            for row in view.chunks(padded as usize).take(height as usize) {
                rgba.extend_from_slice(&row[..unpadded as usize]);
            }
        }
        buffer.destroy();
        Ok(RgbaImage {
            width,
            height,
            rgba,
        })
    }
}

/// Longest native wait for a frame to be read back. Far above any real frame (a 8192 × 8192 one takes well under a
/// second); reaching it means the GPU or its driver is stuck.
#[cfg(not(target_arch = "wasm32"))]
pub const READBACK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Calls `drive` (which may block for up to the time it is given) until `done`, for at most `limit` in all.
#[cfg(not(target_arch = "wasm32"))]
fn wait_bounded(
    what: &'static str,
    limit: std::time::Duration,
    mut drive: impl FnMut(std::time::Duration) -> Result<(), RenderError>,
    mut done: impl FnMut() -> bool,
) -> Result<(), RenderError> {
    let start = std::time::Instant::now();
    loop {
        let left = limit.saturating_sub(start.elapsed());
        if left.is_zero() {
            return Err(RenderError::GpuTimeout {
                what,
                seconds: limit.as_secs(),
            });
        }
        drive(left)?;
        if done() {
            return Ok(());
        }
        // The callback is running on another thread that polls the same device: give it a moment.
        std::thread::sleep(std::time::Duration::from_millis(1).min(left));
    }
}

#[derive(Default)]
struct MapShared {
    result: Option<Result<(), String>>,
    waker: Option<Waker>,
}

/// Resolves when the buffer-map callback has run (std only, no executor dependency).
struct MapFuture(Arc<Mutex<MapShared>>);

impl Future for MapFuture {
    type Output = Result<(), String>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut s = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(r) = s.result.take() {
            Poll::Ready(r)
        } else {
            s.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

fn create_draw_buffer(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    stride: u64,
    slots: u64,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("tmds-render draw uniforms"),
        size: stride * slots,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tmds-render draw bind group"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &buffer,
                offset: 0,
                size: wgpu::BufferSize::new(draw_uniform_size()),
            }),
        }],
    });
    (buffer, bind_group)
}

fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> (wgpu::Texture, wgpu::BindGroup) {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("tmds-render texture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        size,
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tmds-render texture bind group"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&view),
        }],
    });
    (texture, bind_group)
}

/// Vertex flags for the shader: bit 0 lit (normal present and `lit`), bit 1 colour, bit 2
/// texcoord, bit 3 normal present (texgen 2).
fn to_gpu_vertex(v: &crate::model::Vertex) -> GpuVertex {
    let mut flags = 0;
    let normal = v.normal.inspect(|_| flags |= 8).unwrap_or([0.0; 3]);
    if v.lit && v.normal.is_some() {
        flags |= 1;
    }
    let color = v
        .color
        .inspect(|_| flags |= 2)
        .map_or([31.0; 3], |c| c.to_array().map(f32::from));
    let st = v.texcoord.inspect(|_| flags |= 4).unwrap_or([0.0; 2]);
    GpuVertex {
        pos: v.position,
        normal,
        color,
        st,
        flags,
    }
}

struct SaneCamera {
    eye: [f32; 3],
    target: [f32; 3],
    up: [f32; 3],
    fov_y: f32,
    near: f32,
    far: f32,
}

fn sanitize_camera(scene: &Scene) -> SaneCamera {
    let c = &scene.camera;
    let finite3 = |v: [f32; 3]| v.iter().all(|x| x.is_finite());
    let near = if c.near.is_finite() && c.near > 0.0 {
        c.near
    } else {
        0.1
    };
    let far = if c.far.is_finite() && c.far > near {
        c.far
    } else {
        near * 1000.0
    };
    let fov_y = if c.fov_y.is_finite() && c.fov_y > 0.01 && c.fov_y < 3.1 {
        c.fov_y
    } else {
        1.0
    };
    SaneCamera {
        eye: if finite3(c.eye) {
            c.eye
        } else {
            [0.0, 0.0, 4.0]
        },
        target: if finite3(c.target) {
            c.target
        } else {
            [0.0; 3]
        },
        up: if finite3(c.up) { c.up } else { [0.0, 1.0, 0.0] },
        fov_y,
        near,
        far,
    }
}

/// `Scale(scale) · [rotation | translation]` (§4.1 step 6).
fn transform_matrix(t: &ModelTransform) -> Mat4 {
    let mut rt = extend3(&t.rotation);
    rt[3][0] = t.translation[0];
    rt[3][1] = t.translation[1];
    rt[3][2] = t.translation[2];
    mul4(&scale4(t.scale), &rt)
}

fn rgb4(c: crate::model::Rgb5) -> [f32; 4] {
    [f32::from(c.r), f32::from(c.g), f32::from(c.b), 0.0]
}

fn frame_uniform(
    scene: &Scene,
    proj: &Mat4,
    seen: &Mat4,
    view_rot: &Mat3,
    far: f32,
) -> FrameUniform {
    let mut light_dir = [[0.0; 4]; 4];
    let mut light_color = [[0.0; 4]; 4];
    for (i, l) in scene.lights.iter().enumerate() {
        let d = transform_dir(l.direction, view_rot);
        light_dir[i] = [d[0], d[1], d[2], 0.0];
        light_color[i] = rgb4(l.color);
    }
    let shininess = std::array::from_fn(|i| {
        std::array::from_fn(|j| f32::from(scene.shininess_table[i * 4 + j]))
    });
    let toon = std::array::from_fn(|i| rgb4(scene.toon_table[i]));
    let fog_table = std::array::from_fn(|i| {
        std::array::from_fn(|j| f32::from(scene.fog.table[i * 4 + j].min(127)))
    });
    let fog = &scene.fog;
    let step = f32::from(0x400u16 >> fog.shift.min(10));
    let depth_per_unit = fog
        .depth_per_unit
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(32767.0 / far);
    let view = match scene.view {
        ViewMode::Shaded => 0,
        ViewMode::Normals => 1,
        ViewMode::VertexColors => 2,
        ViewMode::Uvs => 3,
        ViewMode::Texture => 4,
    };
    let toon_mode = match scene.toon_shading {
        crate::scene::ToonShading::Toon => 0,
        crate::scene::ToonShading::Highlight => 1,
    };
    let mut fog_color = rgb4(fog.color);
    fog_color[3] = f32::from(fog.alpha.min(31));
    FrameUniform {
        proj: *proj,
        light_dir,
        light_color,
        shininess,
        toon,
        fog_table,
        fog_color,
        fog_params: [
            if fog.enabled { 1.0 } else { 0.0 },
            f32::from(fog.offset.min(0x7FFF)),
            step,
            depth_per_unit,
        ],
        wire_color: scene.wire_color.map(|c| f32::from(c) / 255.0),
        misc: [view, toon_mode, 0, 0],
        view: *seen,
    }
}

/// A pass that goes on where the last one has stopped.
fn go_on<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    target: &OffscreenTarget,
    label: &'static str,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[
            Some(wgpu::RenderPassColorAttachment {
                view: &target.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            }),
            Some(wgpu::RenderPassColorAttachment {
                view: &target.w_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            }),
        ],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: &target.depth_view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            }),
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

struct DrawCall {
    instance: usize,
    mesh: usize,
    kind: PipeKind,
    cull: Cull,
    uniform: usize,
    texture: Option<usize>,
    stencil: u32,
}

struct DrawPlan {
    uniforms: Vec<DrawUniform>,
    pass_a: Vec<DrawCall>,
    pass_b: Vec<DrawCall>,
    /// Before the ribbons, if there are any.
    depths: Vec<DrawCall>,
}

fn cull_of(m: &Material, swap: bool) -> Option<Cull> {
    let (mut front, mut back) = (m.render_front, m.render_back);
    if swap && front != back {
        std::mem::swap(&mut front, &mut back);
    }
    match (front, back) {
        (true, true) => Some(Cull::None),
        (true, false) => Some(Cull::Back),
        (false, true) => Some(Cull::Front),
        (false, false) => None,
    }
}

fn plan_draws(instances: &[Inst<'_>], scene: &Scene, view: &Mat4, view_rot: &Mat3) -> DrawPlan {
    let mut plan = DrawPlan {
        uniforms: Vec::new(),
        pass_a: Vec::new(),
        pass_b: Vec::new(),
        depths: Vec::new(),
    };
    let mut translucent: Vec<DrawCall> = Vec::new();
    let mut wires: Vec<DrawCall> = Vec::new();
    for (instance, inst) in instances.iter().enumerate() {
        plan_instance(
            instance,
            inst,
            scene,
            view,
            view_rot,
            &mut plan,
            &mut translucent,
            &mut wires,
        );
    }
    for d in &translucent {
        if let PipeKind::Translucent { depth_equal, .. } = d.kind
            && instances[d.instance].hides_ribbons
        {
            plan.depths.push(DrawCall {
                kind: PipeKind::Depth { depth_equal },
                ..*d
            });
        }
    }
    // In submission order, as the game: it sorts by hand (`GX_SORTMODE_MANUAL`).
    let is_shadow = |d: &DrawCall| matches!(d.kind, PipeKind::Shadow(_));
    let last = translucent.iter().rposition(is_shadow).unwrap_or(0);
    let mut marks = Vec::new();
    for d in &mut translucent[..last] {
        let PipeKind::Translucent {
            depth_equal,
            before_shadow,
            ..
        } = &mut d.kind
        else {
            continue;
        };
        *before_shadow = true;
        // A lamp has taken the mark away from the car's pixels, and only where its shadow falls is it there again.
        let of_a_car = |m: &Material| m.polygon_id == SHADOW_POLYGON_ID;
        if d.stencil & STENCIL_SHADOW_ID == 0
            && instances[d.instance].materials.iter().any(of_a_car)
        {
            marks.push(DrawCall {
                kind: PipeKind::CarMark {
                    depth_equal: *depth_equal,
                },
                stencil: STENCIL_SHADOW_ID,
                ..*d
            });
        }
    }
    let after = translucent.split_off((last + 1).min(translucent.len()));
    plan.pass_b.extend(translucent);
    plan.pass_b.extend(marks);
    plan.pass_b.extend(after);
    plan.pass_b.extend(wires);
    plan
}

#[allow(clippy::too_many_arguments)]
fn plan_instance(
    instance: usize,
    inst: &Inst<'_>,
    scene: &Scene,
    view: &Mat4,
    view_rot: &Mat3,
    plan: &mut DrawPlan,
    translucent: &mut Vec<DrawCall>,
    wires: &mut Vec<DrawCall>,
) {
    let shaded = scene.view == ViewMode::Shaded;
    let model = inst.model;
    let is_crowd = inst.many.is_some();
    // Where each of a crowd stands and how the camera sees it, the shader works out.
    let (base_view, base_view_rot) = if is_crowd {
        (IDENTITY4, IDENTITY3)
    } else {
        (
            mul4(&transform_matrix(&inst.transform), view),
            mul3(&inst.transform.rotation, view_rot),
        )
    };
    for (index, mesh) in model.meshes.iter().enumerate() {
        let Some(mat) = inst.materials.get(mesh.material) else {
            continue;
        };
        let tex = mat
            .texture
            .as_ref()
            .and_then(|t| inst.texture(t.texture).map(|g| (t, g)));

        let mut mv = mul4(&mesh.matrix, &base_view);
        let mut nv = mul3(&mesh.normal_matrix, &base_view_rot);
        if mesh.billboard {
            mv = billboard(&mv);
            nv = IDENTITY3;
        }
        let (tex_matrix, texgen, default_st) = match tex {
            Some((t, _)) if t.envmap => (
                formula::envmap_matrix(
                    t.orig_size[0],
                    t.orig_size[1],
                    if is_crowd { &IDENTITY3 } else { &nv },
                    &t.matrix,
                ),
                TexGen::Normal,
                formula::envmap_texcoord(t.orig_size[0], t.orig_size[1]),
            ),
            Some((t, _)) => (t.matrix, t.texgen, [0.0, 0.0]),
            None => (IDENTITY4, TexGen::None, [0.0, 0.0]),
        };
        let mut flags = 0;
        if mat.vertex_color {
            flags |= FLAG_VTXCOLOR;
        }
        if mat.shininess_table {
            flags |= FLAG_SHININESS;
        }
        if tex.is_some() {
            flags |= FLAG_TEXTURED;
        }
        if is_crowd && tex.is_some_and(|(t, _)| t.envmap) {
            flags |= FLAG_ENVMAP;
        }
        if mat.depth_equal {
            flags |= FLAG_DEPTH_EQUAL;
        }
        if mat.fog {
            flags |= FLAG_FOG;
        }
        let mode = match mat.polygon_mode {
            PolygonMode::Modulate => 0,
            PolygonMode::Decal => 1,
            PolygonMode::Toon => 2,
            PolygonMode::Shadow => 3,
        };
        let wrap = tex.map_or(0, |(t, _)| {
            u32::from(t.repeat_s)
                | (u32::from(t.repeat_t) << 1)
                | (u32::from(t.flip_s) << 2)
                | (u32::from(t.flip_t) << 3)
        });
        let texgen_bits = match texgen {
            TexGen::None => 0,
            TexGen::TexCoord => 1,
            TexGen::Normal => 2,
            TexGen::Vertex => 3,
        };
        let uniform = DrawUniform {
            model_view: mv,
            normal_view: extend3(&nv),
            tex_matrix,
            diffuse: rgb4(mat.diffuse),
            ambient: rgb4(mat.ambient),
            specular: rgb4(mat.specular),
            emission: rgb4(mat.emission),
            p0: [
                u32::from(mat.light_mask & 0xF),
                flags,
                mode,
                u32::from(mat.alpha.min(31)),
            ],
            p1: [
                texgen_bits,
                tex.map_or(1, |(_, g)| g.width),
                tex.map_or(1, |(_, g)| g.height),
                wrap,
            ],
            p2: [default_st[0], default_st[1], DEPTH_EQUAL_TOLERANCE, 0.0],
            tint: inst.tint.map(|v| f32::from(v) / 255.0),
        };
        let texture = tex.map(|(t, _)| t.texture);
        if inst.shadow {
            if shaded && scene.wireframe != Wireframe::Only {
                let slot = plan.uniforms.len();
                plan.uniforms.push(uniform);
                let backs = if inst.transform.swap_culling {
                    Cull::Back
                } else {
                    Cull::Front
                };
                for (step, cull, stencil) in [
                    (ShadowStep::Mask, backs, STENCIL_SHADOW_MASK),
                    (ShadowStep::Darken, Cull::None, STENCIL_SHADOW_MASK),
                    (ShadowStep::Clear, Cull::None, 0),
                ] {
                    translucent.push(DrawCall {
                        instance,
                        mesh: index,
                        kind: PipeKind::Shadow(step),
                        cull,
                        uniform: slot,
                        texture: None,
                        stencil,
                    });
                }
            }
            continue;
        }
        let cull = cull_of(mat, inst.transform.swap_culling);
        // NitroSystem never draws alpha 0; shadow polygons are not drawn; both faces hidden.
        let drawn = cull.filter(|_| {
            mat.alpha != 0
                && mat.polygon_mode != PolygonMode::Shadow
                && scene.wireframe != Wireframe::Only
        });
        let wired = scene.wireframe != Wireframe::Off;
        if drawn.is_none() && !wired {
            continue;
        }
        let opaque_slot = plan.uniforms.len();
        plan.uniforms.push(uniform);
        if wired {
            wires.push(DrawCall {
                instance,
                mesh: index,
                kind: PipeKind::Wire {
                    depth_test: scene.wireframe == Wireframe::Overlay,
                },
                cull: Cull::None,
                uniform: opaque_slot,
                texture,
                stencil: 0,
            });
        }
        let Some(cull) = drawn else { continue };
        let shadow_id = if mat.polygon_id == SHADOW_POLYGON_ID {
            STENCIL_SHADOW_ID
        } else {
            0
        };
        let opaque = DrawCall {
            instance,
            mesh: index,
            kind: PipeKind::Opaque {
                depth_equal: mat.depth_equal,
            },
            cull,
            uniform: opaque_slot,
            texture,
            stencil: shadow_id,
        };
        if mat.depth_equal {
            plan.pass_b.push(opaque);
        } else {
            plan.pass_a.push(opaque);
        }
        let can_be_translucent = mat.alpha < 31
            || tex.is_some_and(|(_, g)| {
                g.has_partial_alpha && mat.polygon_mode != PolygonMode::Decal
            });
        if shaded && can_be_translucent {
            let translucent_slot = plan.uniforms.len();
            let mut tu = uniform;
            tu.p0[1] |= FLAG_TRANSLUCENT_PASS;
            plan.uniforms.push(tu);
            translucent.push(DrawCall {
                instance,
                mesh: index,
                kind: PipeKind::Translucent {
                    depth_equal: mat.depth_equal,
                    depth_write: mat.translucent_depth_update,
                    before_shadow: false,
                },
                cull,
                uniform: translucent_slot,
                texture,
                stencil: (u32::from(mat.polygon_id & 63) + 1).min(STENCIL_TRANSLUCENT) | shadow_id,
            });
        }
    }
}

/// `BB` (§4.2): identity rotation, the matrix's translation, a scale equal to the lengths of its
/// three rows.
fn billboard(m: &Mat4) -> Mat4 {
    let len = |r: usize| (m[r][0] * m[r][0] + m[r][1] * m[r][1] + m[r][2] * m[r][2]).sqrt();
    let mut out = scale4([len(0), len(1), len(2)]);
    out[3] = m[3];
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_parses_and_validates() {
        let module = match naga::front::wgsl::parse_str(include_str!("shader.wgsl")) {
            Ok(m) => m,
            Err(e) => panic!(
                "WGSL parse error:\n{}",
                e.emit_to_string(include_str!("shader.wgsl"))
            ),
        };
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        );
        if let Err(e) = validator.validate(&module) {
            panic!("WGSL validation error: {e:?}");
        }
        for entry in [
            "vs_main",
            "vs_wire",
            "vs_many",
            "vs_wire_many",
            "fs_main",
            "fs_many",
            "fs_wire",
        ] {
            assert!(
                module.entry_points.iter().any(|e| e.name == entry),
                "missing {entry}"
            );
        }
    }

    #[test]
    fn uniform_layouts_match_the_shader() {
        // Frame: proj 64 + lights 2·64 + shininess 512 + toon 512 + fog table 128 + 4 vec4 + view 64.
        assert_eq!(
            size_of::<FrameUniform>(),
            64 + 128 + 512 + 512 + 128 + 64 + 64
        );
        assert_eq!(size_of::<CrowdPlace>(), 52);
        // Draw: 3 mat4 + 4 colours + 3 vec4 + the tint.
        assert_eq!(size_of::<DrawUniform>(), 3 * 64 + 4 * 16 + 3 * 16 + 16);
        assert_eq!(size_of::<GpuVertex>(), 48);
    }

    #[test]
    fn culling_bits_and_swap() {
        let m = |front, back| Material {
            render_front: front,
            render_back: back,
            ..Material::default()
        };
        assert_eq!(cull_of(&m(true, false), false), Some(Cull::Back));
        assert_eq!(cull_of(&m(false, true), false), Some(Cull::Front));
        assert_eq!(cull_of(&m(true, true), false), Some(Cull::None));
        assert_eq!(cull_of(&m(false, false), false), None);
        // The game swaps only when exactly one bit is set.
        assert_eq!(cull_of(&m(true, false), true), Some(Cull::Front));
        assert_eq!(cull_of(&m(true, true), true), Some(Cull::None));
    }

    #[test]
    fn billboard_keeps_translation_and_scale() {
        let mut m = mul4(
            &scale4([2.0, 3.0, 4.0]),
            &extend3(&crate::math::rot_y3(0.7)),
        );
        m[3] = [1.0, 2.0, 3.0, 1.0];
        let b = billboard(&m);
        for (r, s) in [2.0f32, 3.0, 4.0].iter().enumerate() {
            assert!((b[r][r] - s).abs() < 1e-5);
        }
        assert_eq!(b[3], [1.0, 2.0, 3.0, 1.0]);
        assert_eq!(b[0][2], 0.0);
    }

    #[test]
    fn png_and_uniform() {
        let img = RgbaImage {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 255, 0, 128],
        };
        let png = img.to_png().expect("small PNG");
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        // Sizes are checked: no overflow, no huge allocation.
        assert!(png_rgba(u32::MAX, u32::MAX, &[]).is_err());
        assert!(png_rgba(1 << 15, 1 << 15, &[]).is_err());
        assert_eq!(&png[12..16], b"IHDR");
        assert!(png.ends_with(&[0xAE, 0x42, 0x60, 0x82]));
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert!(!img.is_uniform());
        let flat = RgbaImage {
            width: 2,
            height: 1,
            rgba: vec![1, 2, 3, 4, 1, 2, 3, 4],
        };
        assert!(flat.is_uniform());
    }

    #[test]
    fn stats_count_polygons() {
        use crate::model::{Mesh, Primitive, PrimitiveKind, Vertex};
        let model = RenderModel {
            meshes: vec![Mesh {
                primitives: vec![
                    Primitive {
                        kind: PrimitiveKind::Quads,
                        vertices: vec![Vertex::default(); 8],
                    },
                    Primitive {
                        kind: PrimitiveKind::TriangleStrip,
                        vertices: vec![Vertex::default(); 5],
                    },
                ],
                ..Mesh::default()
            }],
            materials: vec![Material::default()],
            textures: Vec::new(),
        };
        let s = validate_model(&model).expect("valid");
        assert_eq!(
            (s.meshes, s.vertices, s.polygons, s.triangles),
            (1, 13, 5, 7)
        );
    }

    #[test]
    fn validate_bounds() {
        let mut model = RenderModel::default();
        model.meshes.push(crate::model::Mesh {
            material: 0,
            ..Default::default()
        });
        assert!(matches!(
            validate_model(&model),
            Err(RenderError::BadMaterial { .. })
        ));
        model.materials.push(Material::default());
        assert!(validate_model(&model).is_ok());
        model.textures.push(crate::model::RgbaTexture {
            name: "t".into(),
            width: u32::MAX,
            height: u32::MAX,
            rgba: Vec::new(),
        });
        assert!(matches!(
            validate_model(&model),
            Err(RenderError::TextureDims { .. })
        ));
        model.textures[0].width = 8;
        model.textures[0].height = 8;
        assert!(matches!(
            validate_model(&model),
            Err(RenderError::TextureData { .. })
        ));
    }

    fn texture(side: u32) -> crate::model::RgbaTexture {
        crate::model::RgbaTexture {
            name: "t".into(),
            width: side,
            height: side,
            rgba: vec![0; (side * side * 4) as usize],
        }
    }

    #[test]
    fn texture_count_and_texel_budget() {
        // B4: many aliased textures are refused by count and by total texels, before upload.
        let mut model = RenderModel {
            textures: vec![texture(8); limits::MAX_TEXTURES + 1],
            ..RenderModel::default()
        };
        assert!(matches!(
            validate_model(&model),
            Err(RenderError::TooLarge {
                what: "textures",
                ..
            })
        ));
        let per = 1024 * 1024;
        model.textures = vec![texture(1024); limits::MAX_TOTAL_TEXELS / per + 1];
        assert!(matches!(
            validate_model(&model),
            Err(RenderError::TooLarge { what: "texels", .. })
        ));
        model.textures.truncate(limits::MAX_TOTAL_TEXELS / per);
        assert_eq!(
            validate_model(&model).expect("at the limit").texels,
            limits::MAX_TOTAL_TEXELS
        );
    }

    #[test]
    fn counts_are_closed_form_and_checked_incrementally() {
        use crate::model::{Mesh, Primitive, PrimitiveKind, Vertex};
        // B7: one strip just past the triangle limit is rejected by counting, not by assembling.
        let n = limits::MAX_TRIANGLES + 3;
        let model = RenderModel {
            meshes: vec![Mesh {
                primitives: vec![Primitive {
                    kind: PrimitiveKind::TriangleStrip,
                    vertices: vec![Vertex::default(); n],
                }],
                ..Mesh::default()
            }],
            materials: vec![Material::default()],
            textures: Vec::new(),
        };
        assert!(matches!(
            validate_model(&model),
            Err(RenderError::TooLarge {
                what: "triangles",
                ..
            })
        ));
        // Meshes are capped first.
        let many = RenderModel {
            meshes: vec![Mesh::default(); limits::MAX_MESHES + 1],
            materials: vec![Material::default()],
            textures: Vec::new(),
        };
        assert!(matches!(
            validate_model(&many),
            Err(RenderError::TooLarge { what: "meshes", .. })
        ));
    }

    #[test]
    fn limits_fit_webgpu_default_buffers() {
        // B5: the triangle and wireframe buffers at the limits fit WebGPU's default 256 MiB.
        let max = wgpu::Limits::default().max_buffer_size;
        let v = size_of::<GpuVertex>() as u64;
        assert!(buffer_bytes("t", limits::MAX_TRIANGLES, 3 * v, max).is_ok());
        // Worst case for edges: 3 per triangle (triangle lists).
        assert!(buffer_bytes("e", 3 * limits::MAX_TRIANGLES, 2 * v, max).is_ok());
        assert!(matches!(
            buffer_bytes("e", usize::MAX, 2 * v, max),
            Err(RenderError::BufferTooLarge { .. })
        ));
        assert!(matches!(
            buffer_bytes("e", 1 << 30, 96, max),
            Err(RenderError::BufferTooLarge { .. })
        ));
    }

    #[test]
    fn scene_limits_fit_webgpu_default_buffers() {
        // At most two uniform slots per mesh; the largest stride for the shader's DrawUniform (304 bytes) under
        // any alignment up to 256 is 512 bytes. The buffer grows to the next power of two of the slots.
        let slots = (2 * limits::MAX_SCENE_MESHES).next_power_of_two();
        let stride = align_up(draw_uniform_size(), 256);
        assert_eq!(stride, 512);
        let max = wgpu::Limits::default().max_buffer_size;
        assert!(buffer_bytes("draw uniforms", slots, stride, max).is_ok());
        // And the dynamic offsets fit u32.
        assert!((slots as u64) * stride <= u64::from(u32::MAX));
    }

    #[test]
    fn scene_limits_cover_the_largest_valid_track() {
        // docs/formats/tracks.md: at most 127 pieces (§2.4). A piece with pillars gets one part per set bit of its
        // grid row, which is at most 15, so at most four (§3.2); a part has no pillars of its own (a raised part
        // with combo parts is rejected). Beyond the pieces: one sky (§4.3), one ground (§4.4), four surroundings
        // (§4.5).
        const PIECES: usize = 127;
        const PILLAR_PARTS: usize = 15u8.count_ones() as usize;
        const BACKDROP: usize = 1 + 1 + 4;
        const INSTANCES: usize = PIECES * (1 + PILLAR_PARTS) + BACKDROP;
        const { assert!(INSTANCES == 641 && INSTANCES <= limits::MAX_INSTANCES) };
        // Every one of them the ROM's model with the most meshes (17). tmds-app's ROM test measures the real
        // maxima of the catalog (`track_limits_cover_the_rom`) and checks this number against them.
        const { assert!(INSTANCES * limits::ROM_MAX_MESHES <= limits::MAX_SCENE_MESHES) };
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn waits_are_bounded() {
        use std::time::{Duration, Instant};
        // Never done: a typed error soon after the limit, not a hang.
        let start = Instant::now();
        let e = wait_bounded("a test", Duration::from_millis(50), |_| Ok(()), || false);
        assert!(matches!(
            e,
            Err(RenderError::GpuTimeout { what: "a test", .. })
        ));
        assert!(start.elapsed() >= Duration::from_millis(50));
        assert!(start.elapsed() < Duration::from_secs(10));
        // Done late (the callback ran on another thread after the poll returned), and at once.
        let mut polls = 0;
        let r = wait_bounded(
            "a test",
            Duration::from_secs(10),
            |left| {
                assert!(left <= Duration::from_secs(10));
                polls += 1;
                Ok(())
            },
            {
                let mut n = 0;
                move || {
                    n += 1;
                    n == 3
                }
            },
        );
        assert!(r.is_ok() && polls == 3);
        // An error while polling ends the wait.
        let e = wait_bounded(
            "a test",
            Duration::from_secs(10),
            |_| Err(RenderError::Readback("lost".into())),
            || false,
        );
        assert!(matches!(e, Err(RenderError::Readback(_))));
    }

    #[test]
    fn unresolved_scopes_are_bounded_and_say_so() {
        // The web: nothing resolves within a frame.
        let never = || -> PendingError { Box::pin(std::future::pending()) };
        let mut errors = PendingErrors::default();
        let oldest = errors.watch([never()]);
        for _ in 1..MAX_PENDING_ERRORS {
            errors.watch([never()]);
        }
        assert!(oldest.pending() && oldest.error().is_none() && errors.first.is_none());
        let newest = errors.watch([never()]);
        assert_eq!(errors.waiting.len(), MAX_PENDING_ERRORS);
        assert!(!oldest.pending() && oldest.error().is_some() && errors.first.is_some());
        assert!(newest.pending() && newest.error().is_none());
    }

    #[test]
    fn uniform_slots_grow_within_the_limits() {
        // Powers of two while they fit.
        assert_eq!(grown_slots(65, 512, 1 << 20).ok(), Some(128));
        assert_eq!(grown_slots(128, 512, 1 << 20).ok(), Some(128));
        // The next power of two (2048 slots) is over the limit, the slots asked for are not.
        assert_eq!(grown_slots(1500, 512, 1_000_000).ok(), Some(1500));
        assert!(matches!(
            grown_slots(2000, 512, 1_000_000),
            Err(RenderError::BufferTooLarge { .. })
        ));
        // Dynamic offsets are u32: a device allowing larger buffers doesn't raise the limit past them.
        let most = u64::from(u32::MAX) / 512;
        assert_eq!(grown_slots(most, 512, u64::MAX).ok(), Some(most));
        assert!(grown_slots(most + 1, 512, u64::MAX).is_err());
        assert!(grown_slots(u64::MAX, 512, u64::MAX).is_err());
    }

    #[test]
    fn scene_mesh_count_is_checked_as_it_grows() {
        let mut total = 0;
        for _ in 0..8 {
            total = check_scene_meshes(total, limits::MAX_SCENE_MESHES / 8).expect("at the limit");
        }
        assert_eq!(total, limits::MAX_SCENE_MESHES);
        assert!(matches!(
            check_scene_meshes(total, 1),
            Err(RenderError::TooLarge {
                what: "scene meshes",
                count,
                ..
            }) if count == limits::MAX_SCENE_MESHES + 1
        ));
        // Saturating: no overflow on hostile counts.
        assert!(check_scene_meshes(usize::MAX, usize::MAX).is_err());
    }
}

/// Errors and freeing on a real device.
#[cfg(all(test, not(target_arch = "wasm32")))]
mod gpu_tests {
    use super::*;

    #[test]
    fn a_failed_buffer_is_an_error_not_a_panic() {
        // `create_buffer_init` panics here: the buffer is invalid, so mapping it fails.
        let Some(gpu) = crate::test_gpu::gpu("a_failed_buffer_is_an_error_not_a_panic") else {
            return;
        };
        let mut errors = PendingErrors::default();
        let scopes = ErrorScopes::push(&gpu.device);
        // Not a valid combination of usages, standing in for memory that cannot be had.
        let bad = wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::VERTEX;
        let _ = filled_buffer(&gpu.device, &gpu.queue, "bad", bad, &[0; 16]);
        scopes.pop(&mut errors);
        assert!(errors.first.is_some(), "the failure is reported");
    }

    #[test]
    fn an_unread_error_survives_many_later_scopes() {
        let Some(gpu) = crate::test_gpu::gpu("an_unread_error_survives_many_later_scopes") else {
            return;
        };
        let mut r = Renderer::new(&gpu.device, &gpu.queue);
        let scopes = ErrorScopes::push(&gpu.device);
        let bad = wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::VERTEX;
        let _ = filled_buffer(&gpu.device, &gpu.queue, "bad", bad, &[0; 16]);
        scopes.pop(&mut r.errors);
        // As loading a track without reading errors in between: two scopes per upload.
        for _ in 0..200 {
            r.upload(&RenderModel::default()).expect("upload");
        }
        assert!(r.errors.waiting.is_empty(), "native scopes resolve at once");
        assert!(r.take_error().is_some(), "the first error was dropped");
        assert_eq!(r.take_error(), None, "read once");
    }

    #[test]
    fn everything_knows_its_own_errors() {
        let Some(gpu) = crate::test_gpu::gpu("everything_knows_its_own_errors") else {
            return;
        };
        let mut r = Renderer::new(&gpu.device, &gpu.queue);
        let good = r.upload(&RenderModel::default()).expect("upload");
        r.simulate(false, true);
        let bad = r.create_target(8, 8).expect("a target");
        r.simulate(false, false);
        // Natively at once, and only where it belongs.
        assert!(bad.work().error().is_some() && !bad.work().pending());
        assert!(good.work().error().is_none() && !good.work().pending());
        let scene = crate::presets::neutral(crate::scene::Camera::default());
        r.render(&bad, &good, &scene).expect("submits");
        assert!(bad.frame().error().is_some(), "drawn into nothing");
        let target = r.create_target(8, 8).expect("a target");
        r.render(&target, &good, &scene).expect("submits");
        assert!(target.work().error().is_none() && target.frame().error().is_none());

        // As on the web: a frame later, also when other work was given up meanwhile.
        r.simulate(true, true);
        let late = r.create_target(8, 8).expect("a target");
        drop(r.create_target(8, 8));
        r.poll_errors(Waker::noop());
        assert!(late.work().pending() && late.work().error().is_none());
        r.poll_errors(Waker::noop());
        assert!(!late.work().pending() && late.work().error().is_some());
        assert!(
            r.errors.waiting.is_empty(),
            "nothing is kept for dropped work"
        );
    }

    /// Whether copying from a buffer or texture fails because it was destroyed.
    fn is_destroyed(
        gpu: &crate::test_gpu::Gpu,
        copy: impl FnOnce(&mut wgpu::CommandEncoder),
    ) -> bool {
        let mut errors = PendingErrors::default();
        let scopes = ErrorScopes::push(&gpu.device);
        let mut e = gpu.device.create_command_encoder(&Default::default());
        copy(&mut e);
        gpu.queue.submit([e.finish()]);
        scopes.pop(&mut errors);
        errors.first.is_some_and(|e| e.contains("destroyed"))
    }

    #[test]
    fn dropping_frees_gpu_memory_at_once() {
        use crate::model::{MaterialTexture, Mesh, Primitive, PrimitiveKind, RgbaTexture, Vertex};
        let Some(gpu) = crate::test_gpu::gpu("dropping_frees_gpu_memory_at_once") else {
            return;
        };
        let mut r = Renderer::new(&gpu.device, &gpu.queue);
        let model = RenderModel {
            meshes: vec![Mesh {
                primitives: vec![Primitive {
                    kind: PrimitiveKind::Triangles,
                    vertices: vec![Vertex::default(); 3],
                }],
                ..Mesh::default()
            }],
            materials: vec![Material {
                texture: Some(MaterialTexture {
                    texture: 0,
                    repeat_s: false,
                    repeat_t: false,
                    flip_s: false,
                    flip_t: false,
                    texgen: TexGen::None,
                    matrix: IDENTITY4,
                    envmap: false,
                    orig_size: [8, 8],
                }),
                ..Material::default()
            }],
            textures: vec![RgbaTexture {
                name: "t".into(),
                width: 8,
                height: 8,
                rgba: vec![255; 256],
            }],
        };
        let mut lines = LineOverlay::new();
        lines.push([0.0; 3], [1.0; 3], [255; 4]);
        let uploaded = r.upload(&model).expect("upload");
        let overlay = r.upload_overlay(&lines).expect("overlay");
        let target = r.create_target(8, 8).expect("target");
        let buffers = [
            uploaded.vertices.clone().expect("triangles"),
            uploaded.edges.clone().expect("edges"),
            overlay.buffer.clone().expect("lines"),
        ];
        let textures = [
            uploaded.textures[0].texture.clone(),
            target.color.clone(),
            target.w.clone(),
            target.w_copy.clone(),
            target.depth.clone(),
        ];
        // The frame is submitted, not waited for: dropping what it uses right away is fine.
        r.render_with_overlays(
            &target,
            &uploaded,
            &crate::presets::neutral(crate::scene::Camera::default()),
            &[OverlayDraw::new(&overlay)],
        )
        .expect("render");
        drop((uploaded, overlay));
        let img = pollster::block_on(r.read_rgba(&target)).expect("the frame finishes");
        assert_eq!(img.rgba.len(), 256);
        drop(target);
        assert_eq!(r.take_error(), None);

        // wgpu only checks a resource's state when a command uses it: a destroyed one is refused.
        let usage = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST;
        let live = filled_buffer(&gpu.device, &gpu.queue, "live", usage, &[0; 256]);
        let clear = |b: &wgpu::Buffer| {
            let b = b.clone();
            is_destroyed(&gpu, move |e| e.clear_buffer(&b, 0, None))
        };
        assert!(!clear(&live), "the check tells a live buffer apart");
        for (k, b) in buffers.iter().enumerate() {
            assert!(clear(b), "buffer {k} is still allocated");
        }
        for (k, t) in textures.iter().enumerate() {
            let mut errors = PendingErrors::default();
            let scopes = ErrorScopes::push(&gpu.device);
            let _ = t.create_view(&wgpu::TextureViewDescriptor::default());
            scopes.pop(&mut errors);
            assert!(
                errors.first.is_some_and(|e| e.contains("destroyed")),
                "texture {k} is still allocated"
            );
        }
    }
}
