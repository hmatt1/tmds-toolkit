//! Line overlays: unlit coloured segments drawn over a model (footprint grid cells, trigger boxes, collision-mesh
//! edges coloured by surface type). Plain types, no dependency on the file decoders; an adapter builds them.
//!
//! Lines are given in the model's root space (the space [`crate::Mesh::matrix`] maps vertices into), optionally moved
//! by a per-draw matrix ([`OverlayDraw::matrix`]), then by the scene's [`crate::ModelTransform`], the camera and the
//! projection, exactly as the model. They are drawn in a third pass after the model's two passes, depth-tested against
//! the model (hidden behind it) or on top. They are validated and bounded the way models are
//! ([`validate_overlay`], [`limits::MAX_OVERLAY_LINES`]): everything is checked before anything is allocated, buffers
//! are checked against the device's limit, and GPU errors go to the renderer's error scopes.

use std::cell::Cell;
use std::collections::HashMap;

use crate::RenderError;
use crate::math::{IDENTITY4, Mat4};
use crate::ribbon::{Along, GpuRibbon, RibbonDraw, RibbonLook};

/// Limits for overlays, checked before anything is allocated.
pub mod limits {
    /// Most line segments in one overlay. In brackets the largest the block viewer builds from the ROM: a collision
    /// mesh has at most 372 triangles (≤ 1 116 edges, `docs/formats/hzc.md` §7); the largest collision grid has
    /// 10 080 cells (12 edges each, 120 960 lines). At 32 bytes per line this is 32 MiB, far inside WebGPU's default
    /// 256 MiB `maxBufferSize`.
    pub const MAX_OVERLAY_LINES: usize = 1 << 20;
    /// Most different matrices among the overlays of one frame (one 256-byte uniform slot each). Overlays with the same matrix share a
    /// slot, so there can be any number of those: the driven lines of hundreds of ghosts are all in world space.
    pub const MAX_OVERLAY_MATRICES: usize = 256;
}

/// A line segment with an RGBA8 colour (alpha blends over what is drawn).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// Start point.
    pub a: [f32; 3],
    /// End point.
    pub b: [f32; 3],
    /// Colour, RGBA8, not premultiplied.
    pub color: [u8; 4],
}

/// A filled triangle, seen from both sides, with an RGBA8 colour (alpha blends over what is drawn).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filled {
    /// The corners.
    pub corners: [[f32; 3]; 3],
    /// Colour, RGBA8, not premultiplied.
    pub color: [u8; 4],
}

/// A set of line segments, and of filled triangles below them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineOverlay {
    /// The segments.
    pub lines: Vec<Line>,
    /// What makes a ribbon of them ([`crate::ribbon`]): as many as there are lines. Empty for hair lines.
    pub along: Vec<Along>,
    /// Drawn before the lines, one over the other in this order: they write no depth. A ribbon has none.
    pub filled: Vec<Filled>,
}

/// The 12 edges of an axis-aligned box, as corner index pairs (corner bit 0 = x max, bit 1 = y max, bit 2 = z max).
pub const BOX_EDGES: [(usize, usize); 12] = [
    (0, 1),
    (2, 3),
    (4, 5),
    (6, 7),
    (0, 2),
    (1, 3),
    (4, 6),
    (5, 7),
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
];

impl LineOverlay {
    /// An empty overlay.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one segment.
    pub fn push(&mut self, a: [f32; 3], b: [f32; 3], color: [u8; 4]) {
        self.lines.push(Line { a, b, color });
    }

    /// Adds one segment of a ribbon. All of them have to be added like this. The colour is for as long as nobody says another one
    /// ([`GpuOverlay::set_look`]).
    pub fn push_along(&mut self, a: [f32; 3], b: [f32; 3], color: [u8; 4], along: Along) {
        self.push(a, b, color);
        self.along.push(along);
    }

    /// Adds the 12 edges of the axis-aligned box `min`..`max`.
    pub fn add_box(&mut self, min: [f32; 3], max: [f32; 3], color: [u8; 4]) {
        let corner = |i: usize| {
            [
                if i & 1 != 0 { max[0] } else { min[0] },
                if i & 2 != 0 { max[1] } else { min[1] },
                if i & 4 != 0 { max[2] } else { min[2] },
            ]
        };
        for (i, j) in BOX_EDGES {
            self.push(corner(i), corner(j), color);
        }
    }

    /// Adds the 12 edges of a box given by its 8 corners (indexed as in [`BOX_EDGES`]), e.g. a rotated trigger box.
    pub fn add_box_corners(&mut self, corners: &[[f32; 3]; 8], color: [u8; 4]) {
        for (i, j) in BOX_EDGES {
            self.push(corners[i], corners[j], color);
        }
    }

    /// Adds a filled triangle.
    pub fn fill(&mut self, corners: [[f32; 3]; 3], color: [u8; 4]) {
        self.filled.push(Filled { corners, color });
    }

    /// Adds the three edges of a triangle.
    pub fn add_triangle(&mut self, a: [f32; 3], b: [f32; 3], c: [f32; 3], color: [u8; 4]) {
        self.push(a, b, color);
        self.push(b, c, color);
        self.push(c, a, color);
    }
}

/// Colours for the car's surface types 0..=11 (Tarmac, Grass, Gravel, Sand, Rumble, Dirt, Wood, SpeedBoost,
/// SpeedTrap, LoopDeLoop, HalfLoop, Stone; `docs/formats/hzc.md` §5), chosen to be told apart, not taken from the
/// game (which has none).
pub const SURFACE_COLORS: [[u8; 4]; 12] = [
    [170, 170, 170, 255], // Tarmac: grey
    [60, 200, 60, 255],   // Grass: green
    [200, 160, 90, 255],  // Gravel: tan
    [240, 220, 120, 255], // Sand: yellow sand
    [240, 60, 60, 255],   // Rumble: red
    [150, 100, 50, 255],  // Dirt: brown
    [210, 130, 40, 255],  // Wood: orange
    [40, 220, 240, 255],  // SpeedBoost: cyan
    [240, 40, 200, 255],  // SpeedTrap: magenta
    [120, 90, 255, 255],  // LoopDeLoop: violet
    [80, 140, 255, 255],  // HalfLoop: blue
    [235, 235, 235, 255], // Stone: white
];
/// Colour for "no surface" (−1, or a mesh without materials).
pub const NO_SURFACE_COLOR: [u8; 4] = [255, 255, 0, 255];
/// Colour for a value with no surface type (< −1 or ≥ 12).
pub const BAD_SURFACE_COLOR: [u8; 4] = [255, 0, 0, 255];

/// The colour of a per-triangle surface value.
#[must_use]
pub fn surface_color(value: i16) -> [u8; 4] {
    match usize::try_from(value) {
        Ok(i) => SURFACE_COLORS.get(i).copied().unwrap_or(BAD_SURFACE_COLOR),
        Err(_) if value == -1 => NO_SURFACE_COLOR,
        Err(_) => BAD_SURFACE_COLOR,
    }
}

/// Checks an overlay as [`crate::Renderer::upload_overlay`] does, without a GPU: at most
/// [`limits::MAX_OVERLAY_LINES`] lines, every coordinate finite, and of a ribbon everything about every line. Returns the line count.
///
/// # Errors
/// [`RenderError::TooLarge`] or [`RenderError::BadOverlay`].
pub fn validate_overlay(overlay: &LineOverlay) -> Result<usize, RenderError> {
    let n = overlay.lines.len();
    if n > limits::MAX_OVERLAY_LINES {
        return Err(RenderError::TooLarge {
            what: "overlay lines",
            count: n,
            max: limits::MAX_OVERLAY_LINES,
        });
    }
    if !overlay.along.is_empty() && overlay.along.len() != n {
        return Err(RenderError::BadOverlay {
            line: overlay.along.len().min(n),
            reason: "a ribbon needs to know as much about every line",
        });
    }
    let triangles = overlay.filled.len();
    if triangles > limits::MAX_OVERLAY_LINES {
        return Err(RenderError::TooLarge {
            what: "overlay triangles",
            count: triangles,
            max: limits::MAX_OVERLAY_LINES,
        });
    }
    if triangles > 0 && !overlay.along.is_empty() {
        return Err(RenderError::BadOverlay {
            line: 0,
            reason: "a ribbon has no filled triangles",
        });
    }
    let finite = |f: &Filled| f.corners.iter().flatten().all(|v| v.is_finite());
    if let Some(line) = overlay.filled.iter().position(|f| !finite(f)) {
        return Err(RenderError::BadOverlay {
            line,
            reason: "a corner of a triangle is not finite",
        });
    }
    for (i, a) in overlay.along.iter().enumerate() {
        let numbers = a.up.iter().flatten().chain(&a.step).chain(&a.value);
        if !numbers.copied().all(f32::is_finite) {
            return Err(RenderError::BadOverlay {
                line: i,
                reason: "a number of a ribbon is not finite",
            });
        }
    }
    for (i, l) in overlay.lines.iter().enumerate() {
        if !l.a.iter().chain(&l.b).all(|v| v.is_finite()) {
            return Err(RenderError::BadOverlay {
                line: i,
                reason: "a coordinate is not finite",
            });
        }
    }
    Ok(n)
}

/// One overlay to draw in a frame.
#[derive(Clone, Copy)]
pub struct OverlayDraw<'a> {
    /// The uploaded lines.
    pub overlay: &'a GpuOverlay,
    /// Extra transform applied to the lines (row-vector convention), e.g. a piece's rotation. [`IDENTITY4`] for
    /// none. With [`crate::Renderer::render_with_overlays`] the scene's model transform follows it; with
    /// [`crate::Renderer::render_scene`] nothing does, so the result is in world space
    /// ([`crate::Scene::model`] is not used there).
    pub matrix: Mat4,
    /// Hidden behind the model (depth-tested, no depth write) or drawn on top. A ribbon has it finer in [`RibbonLook::hidden`], which counts
    /// if it is tested.
    pub depth_test: bool,
}

impl<'a> OverlayDraw<'a> {
    /// Depth-tested, no extra transform.
    #[must_use]
    pub fn new(overlay: &'a GpuOverlay) -> Self {
        Self {
            overlay,
            matrix: IDENTITY4,
            depth_test: true,
        }
    }
}

/// The different matrices of a frame's overlays, and which of them each overlay has. Ribbons do not count: each has its own beside its look.
///
/// # Errors
/// [`RenderError::TooLarge`] for more than [`limits::MAX_OVERLAY_MATRICES`].
pub(crate) fn overlay_slots(
    overlays: &[OverlayDraw<'_>],
) -> Result<(Vec<Mat4>, Vec<usize>), RenderError> {
    let mut matrices: Vec<Mat4> = Vec::new();
    let mut slots = Vec::new();
    if overlays.iter().all(|d| d.overlay.ribbon.is_some()) {
        return Ok((matrices, slots));
    }
    slots.reserve(overlays.len());
    for d in overlays {
        if d.overlay.ribbon.is_some() {
            slots.push(usize::MAX);
            continue;
        }
        // Mostly the one before has the same.
        let known = matrices.iter().rposition(|m| *m == d.matrix);
        slots.push(known.unwrap_or(matrices.len()));
        if known.is_none() {
            matrices.push(d.matrix);
        }
        if matrices.len() > limits::MAX_OVERLAY_MATRICES {
            return Err(RenderError::TooLarge {
                what: "overlay matrices",
                count: matrices.len(),
                max: limits::MAX_OVERLAY_MATRICES,
            });
        }
    }
    Ok((matrices, slots))
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct LineVertex {
    pos: [f32; 3],
    color: [u8; 4],
}

/// An overlay uploaded to the GPU.
pub struct GpuOverlay {
    /// The hair lines; `None` for a ribbon.
    pub(crate) buffer: Option<wgpu::Buffer>,
    pub(crate) vertices: u32,
    /// The filled triangles, if there are any, and how many corners they have.
    pub(crate) filled: Option<(wgpu::Buffer, u32)>,
    pub(crate) ribbon: Option<GpuRibbon>,
    /// How a ribbon is drawn from now on.
    pub(crate) draw: Cell<RibbonDraw>,
    pub(crate) work: crate::GpuWork,
}

/// Frees the lines now instead of at the web's next garbage collection (see [`crate::GpuModel`]'s).
impl Drop for GpuOverlay {
    fn drop(&mut self) {
        let filled = self.filled.as_ref().map(|(b, _)| b);
        for b in self.buffer.iter().chain(filled) {
            b.destroy();
        }
    }
}

impl GpuOverlay {
    /// What became of its upload.
    #[must_use]
    pub fn work(&self) -> &crate::GpuWork {
        &self.work
    }

    /// How a ribbon looks from now on, until it is said anew: a few numbers, nothing is uploaded again. Until the first time it is a hair line
    /// in the colour of its first line. For hair lines it means nothing.
    pub fn set_look(&self, look: RibbonLook) {
        let clock = self.draw.get().clock;
        self.draw.set(RibbonDraw { look, clock });
    }

    /// The step that the next picture shows, for a ribbon of which only a part is seen ([`RibbonLook::part`]).
    pub fn set_clock(&self, clock: f32) {
        let look = self.draw.get().look;
        self.draw.set(RibbonDraw { look, clock });
    }

    /// Number of lines.
    #[must_use]
    pub fn line_count(&self) -> u32 {
        self.vertices / 2
    }
}

/// Over what is there, by the colour's alpha; the picture keeps the larger alpha.
pub(crate) const BLEND: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::SrcAlpha,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Max,
    },
};

/// See [`GpuOverlay::set_look`].
pub(crate) fn plain(overlay: &LineOverlay) -> RibbonDraw {
    let color = overlay.lines.first().map_or([255; 4], |l| l.color);
    let [r, g, b, a] = color;
    let look = RibbonLook {
        opacity: f32::from(a) / 255.0,
        colors: [[r, g, b]; crate::ribbon::RAMP],
        ..RibbonLook::default()
    };
    RibbonDraw { look, clock: 0.0 }
}

pub(crate) const LINE_VERTEX_SIZE: u64 = size_of::<LineVertex>() as u64;

pub(crate) fn line_vertices(overlay: &LineOverlay) -> Vec<LineVertex> {
    let mut v = Vec::with_capacity(overlay.lines.len() * 2);
    for l in &overlay.lines {
        v.push(LineVertex {
            pos: l.a,
            color: l.color,
        });
        v.push(LineVertex {
            pos: l.b,
            color: l.color,
        });
    }
    v
}

pub(crate) fn filled_vertices(overlay: &LineOverlay) -> Vec<LineVertex> {
    let corners = |f: &Filled| {
        f.corners.map(|pos| LineVertex {
            pos,
            color: f.color,
        })
    };
    overlay.filled.iter().flat_map(corners).collect()
}

pub(crate) fn upload_vertices(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    v: &[LineVertex],
) -> Option<wgpu::Buffer> {
    (!v.is_empty()).then(|| {
        crate::gpu::filled_buffer(
            device,
            queue,
            "tmds-render overlay lines",
            wgpu::BufferUsages::VERTEX,
            bytemuck::cast_slice(v),
        )
    })
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct OverlayUniform {
    pub mvp: [[f32; 4]; 4],
}

/// Pipelines and the uniform buffer with the overlays' matrices, created on first use.
pub(crate) struct OverlayGpu {
    shader: wgpu::ShaderModule,
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    /// By whether they are depth-tested, and whether they draw triangles and not lines.
    pipelines: HashMap<(bool, bool), wgpu::RenderPipeline>,
    pub buffer: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
    pub stride: u64,
    capacity: u64,
}

fn uniform_size() -> u64 {
    size_of::<OverlayUniform>() as u64
}

impl OverlayGpu {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tmds-render overlay shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("overlay.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tmds-render overlay layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(uniform_size()),
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tmds-render overlay pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let align = u64::from(device.limits().min_uniform_buffer_offset_alignment).max(1);
        let stride = uniform_size().div_ceil(align) * align;
        let capacity = 8;
        let (buffer, bind_group) = create_uniforms(device, &layout, stride, capacity);
        Self {
            shader,
            layout,
            pipeline_layout,
            pipelines: HashMap::new(),
            buffer,
            bind_group,
            stride,
            capacity,
        }
    }

    /// Grows the uniform buffer to hold `slots` matrices (`slots` ≤ [`limits::MAX_OVERLAY_MATRICES`], checked by the
    /// caller).
    pub fn ensure_capacity(&mut self, device: &wgpu::Device, slots: u64) {
        if slots <= self.capacity {
            return;
        }
        let cap = slots.next_power_of_two();
        let (b, g) = create_uniforms(device, &self.layout, self.stride, cap);
        // Earlier frames that used the old one are submitted.
        std::mem::replace(&mut self.buffer, b).destroy();
        self.bind_group = g;
        self.capacity = cap;
    }

    /// A pipeline created by [`OverlayGpu::pipeline`].
    pub fn get(&self, kind: (bool, bool)) -> Option<&wgpu::RenderPipeline> {
        self.pipelines.get(&kind)
    }

    pub fn pipeline(
        &mut self,
        device: &wgpu::Device,
        (depth_test, fills): (bool, bool),
        depth_format: wgpu::TextureFormat,
        color_format: wgpu::TextureFormat,
    ) -> &wgpu::RenderPipeline {
        let (shader, layout) = (&self.shader, &self.pipeline_layout);
        let kind = (depth_test, fills);
        self.pipelines.entry(kind).or_insert_with(|| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("tmds-render overlay pipeline"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_line"),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: LINE_VERTEX_SIZE,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4],
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: if fills {
                        wgpu::PrimitiveTopology::TriangleList
                    } else {
                        wgpu::PrimitiveTopology::LineList
                    },
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(if depth_test {
                        wgpu::CompareFunction::LessEqual
                    } else {
                        wgpu::CompareFunction::Always
                    }),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_line"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color_format,
                        blend: Some(BLEND),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        })
    }
}

fn create_uniforms(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    stride: u64,
    slots: u64,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("tmds-render overlay uniforms"),
        size: stride * slots,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tmds-render overlay bind group"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &buffer,
                offset: 0,
                size: wgpu::BufferSize::new(uniform_size()),
            }),
        }],
    });
    (buffer, bind_group)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_shader_parses_and_validates() {
        let src = include_str!("overlay.wgsl");
        let module = match naga::front::wgsl::parse_str(src) {
            Ok(m) => m,
            Err(e) => panic!("WGSL parse error:\n{}", e.emit_to_string(src)),
        };
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        );
        if let Err(e) = validator.validate(&module) {
            panic!("WGSL validation error: {e:?}");
        }
        for entry in ["vs_line", "fs_line"] {
            assert!(module.entry_points.iter().any(|e| e.name == entry));
        }
    }

    #[test]
    fn layouts() {
        assert_eq!(LINE_VERTEX_SIZE, 16);
        assert_eq!(uniform_size(), 64);
    }

    #[test]
    fn boxes_and_triangles() {
        let mut o = LineOverlay::new();
        o.add_box([0.0; 3], [1.0, 2.0, 3.0], [255; 4]);
        assert_eq!(o.lines.len(), 12);
        // Every edge is axis-aligned and has the box's extent on its axis.
        for l in &o.lines {
            let d: Vec<f32> = (0..3).map(|i| (l.b[i] - l.a[i]).abs()).collect();
            assert_eq!(d.iter().filter(|&&x| x > 0.0).count(), 1);
        }
        o.add_triangle([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1, 2, 3, 4]);
        assert_eq!(o.lines.len(), 15);
        assert_eq!(validate_overlay(&o).ok(), Some(15));
    }

    #[test]
    fn validation() {
        let mut o = LineOverlay::new();
        o.push([0.0, f32::NAN, 0.0], [0.0; 3], [0; 4]);
        assert!(matches!(
            validate_overlay(&o),
            Err(RenderError::BadOverlay { line: 0, .. })
        ));
        let big = LineOverlay {
            lines: vec![
                Line {
                    a: [0.0; 3],
                    b: [0.0; 3],
                    color: [0; 4]
                };
                limits::MAX_OVERLAY_LINES + 1
            ],
            ..LineOverlay::default()
        };
        assert!(matches!(
            validate_overlay(&big),
            Err(RenderError::TooLarge { .. })
        ));
        let mut o = LineOverlay::new();
        o.fill([[0.0; 3], [1.0; 3], [2.0; 3]], [255; 4]);
        assert_eq!(validate_overlay(&o).ok(), Some(0));
        o.fill([[0.0; 3], [1.0, f32::NAN, 0.0], [2.0; 3]], [255; 4]);
        assert!(matches!(
            validate_overlay(&o),
            Err(RenderError::BadOverlay { line: 1, .. })
        ));
        // A ribbon knows the same about every line, all of it numbers.
        let along = |v: f32| Along {
            up: [[0.0, 1.0, 0.0]; 2],
            step: [0.0, v],
            value: [0.0; 2],
        };
        let mut o = LineOverlay::new();
        o.push_along([0.0; 3], [1.0; 3], [255; 4], along(1.0));
        assert_eq!(validate_overlay(&o).ok(), Some(1));
        o.push_along([1.0; 3], [2.0; 3], [255; 4], along(f32::INFINITY));
        assert!(matches!(
            validate_overlay(&o),
            Err(RenderError::BadOverlay { line: 1, .. })
        ));
        o.along.pop();
        assert!(matches!(
            validate_overlay(&o),
            Err(RenderError::BadOverlay { line: 1, .. })
        ));
        let bytes = limits::MAX_OVERLAY_LINES as u64 * crate::ribbon::MOST_BYTES_PER_LINE;
        assert!(bytes + 1024 <= wgpu::Limits::default().max_buffer_size);
        // The largest overlay fits WebGPU's default buffer limit.
        let bytes = limits::MAX_OVERLAY_LINES as u64 * 2 * LINE_VERTEX_SIZE;
        assert!(bytes <= wgpu::Limits::default().max_buffer_size);
    }

    #[test]
    fn surface_colours() {
        assert_eq!(surface_color(-1), NO_SURFACE_COLOR);
        assert_eq!(surface_color(0), SURFACE_COLORS[0]);
        assert_eq!(surface_color(11), SURFACE_COLORS[11]);
        assert_eq!(surface_color(12), BAD_SURFACE_COLOR);
        assert_eq!(surface_color(-2), BAD_SURFACE_COLOR);
        // All distinct.
        let mut all: Vec<[u8; 4]> = SURFACE_COLORS.to_vec();
        all.push(NO_SURFACE_COLOR);
        all.push(BAD_SURFACE_COLOR);
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n);
    }
}
