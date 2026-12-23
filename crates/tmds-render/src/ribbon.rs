//! Ribbons: overlay lines with a thickness, an opacity, and colours by a value.
//!
//! A [`crate::LineOverlay`] whose lines know more about themselves ([`Along`]) is uploaded as a ribbon instead of hair lines. Lines that
//! follow each other, the end of one being the start of the next, are one ribbon without gaps. How it looks ([`RibbonLook`]) is said by
//! [`crate::GpuOverlay::set_look`] and is only a few numbers in a uniform: thickness, colours, opacity and what part of it is shown change
//! without touching the points. The values that the colours stand for have a buffer of their own ([`crate::Renderer::set_values`]).
//!
//! **How it is drawn**, after everything else and in this order (`docs/render.md`):
//!
//! 1. what is hidden behind the model, of every ribbon that shows through ([`RibbonLook::hidden`]), but not on a car, which would look painted;
//! 2. the opaque ribbons, which write depth, so that of two strands the nearer one is seen, as in a loop;
//! 3. the translucent ones, each in two steps: first only its depth, then the colours of what is nearest. The stencil sees to it that a
//!    ribbon covers a pixel once, however many of its stretches overlap there: else every bend would be darker.

use std::num::NonZeroU64;

use crate::math::{Mat4, mul4};
use crate::overlay::{LineOverlay, OverlayDraw};

/// Colours of a ribbon's scale.
pub const RAMP: usize = 64;
/// A ribbon is never thinner than this on the screen (pixels).
const LEAST_WIDTH: f32 = 1.0;
/// See [`RibbonWidth::World`] (u). Less than from the road to the bottom of a car.
pub const FLAT_NEAR_BY: f32 = 0.3;
/// From this opacity on it is drawn as an opaque one: the picture has 8 bits.
const OPAQUE: f32 = 0.998;

/// What a line of a ribbon knows besides its ends: each a pair, for its start and its end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Along {
    /// The way up there: a ribbon with a width in the world lies flat on what is below.
    pub up: [[f32; 3]; 2],
    /// When it is there, in steps, for showing a part of it.
    pub step: [f32; 2],
    /// What its colour stands for.
    pub value: [f32; 2],
}

/// How thick a ribbon is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RibbonWidth {
    /// In pixels, everywhere the same.
    Screen(f32),
    /// In world units: it lies flat, and is thinner farther away, but never thinner than a pixel. `lift`: how far it is moved up (u). What is
    /// in front of it by less than [`FLAT_NEAR_BY`] does not hide it: a road is made of flat pieces, and a drive is not.
    World { width: f32, lift: f32 },
}

/// How a ribbon looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RibbonLook {
    pub width: RibbonWidth,
    /// 0 to 1.
    pub opacity: f32,
    /// How much of the opacity is left where something is in front of it: 0 hides it there, 1 shows it over everything. Below 1 nothing of it is
    /// seen on what has the polygon ID 2, the cars and their shadows.
    pub hidden: f32,
    /// The part that is shown, in steps before (below 0) and after the clock ([`crate::GpuOverlay::set_clock`]); `None` for all of it.
    pub part: Option<[f32; 2]>,
    /// The clock at step 0 of the ribbon.
    pub start: f32,
    /// The values of the first and of the last colour.
    pub range: [f32; 2],
    /// RGB, evenly along the range.
    pub colors: [[u8; 3]; RAMP],
}

impl Default for RibbonLook {
    /// A white hair line.
    fn default() -> Self {
        Self {
            width: RibbonWidth::Screen(LEAST_WIDTH),
            opacity: 1.0,
            hidden: 0.0,
            part: None,
            start: 0.0,
            range: [0.0, 1.0],
            colors: [[255; 3]; RAMP],
        }
    }
}

/// A look, and the step that the picture shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RibbonDraw {
    pub look: RibbonLook,
    pub clock: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Point {
    pos: [f32; 3],
    step: f32,
    up: [i16; 3],
    /// 32767 if the line comes here from the point before, else 0.
    joined: i16,
}

const POINT_SIZE: u64 = size_of::<Point>() as u64;
const VALUE_SIZE: u64 = size_of::<f32>() as u64;
/// Bytes per line at most, for the check against the device's limit: each has two points of its own.
pub(crate) const MOST_BYTES_PER_LINE: u64 = 2 * POINT_SIZE;

/// What has become of a line of the overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Became {
    /// It has no length, so it is not there.
    Nothing,
    /// It goes on from the one before: one more point.
    More,
    /// Two points.
    Start,
}

/// A ribbon's points on the GPU.
pub(crate) struct GpuRibbon {
    points: wgpu::Buffer,
    values: wgpu::Buffer,
    /// Stretches between points, with the ones that nobody has driven.
    stretches: u32,
    lines: Vec<Became>,
}

impl Drop for GpuRibbon {
    fn drop(&mut self) {
        self.points.destroy();
        self.values.destroy();
    }
}

fn snorm(v: f32) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

/// The points of an overlay's lines, with one more at each end, so that every stretch has neighbours.
fn points_of(o: &LineOverlay) -> (Vec<Point>, Vec<Became>) {
    let mut points: Vec<Point> = Vec::with_capacity(o.lines.len() + 3);
    let mut became = Vec::with_capacity(o.lines.len());
    let mut last = None;
    for (l, along) in o.lines.iter().zip(&o.along) {
        if l.a == l.b {
            became.push(Became::Nothing);
            continue;
        }
        let point = |i: usize, pos, joined| Point {
            pos,
            step: along.step[i],
            up: along.up[i].map(snorm),
            joined,
        };
        if last == Some(l.a) {
            became.push(Became::More);
        } else {
            became.push(Became::Start);
            points.push(point(0, l.a, 0));
        }
        points.push(point(1, l.b, i16::MAX));
        last = Some(l.b);
    }
    if let (Some(first), Some(last)) = (points.first().copied(), points.last().copied()) {
        points.insert(0, Point { joined: 0, ..first });
        points.push(Point { joined: 0, ..last });
    }
    (points, became)
}

/// The values at the points, without the two at the ends.
fn values_of(lines: &[Became], values: impl Iterator<Item = [f32; 2]>) -> Vec<f32> {
    let mut out = Vec::with_capacity(lines.len() + 1);
    for (became, [a, b]) in lines.iter().zip(values) {
        match became {
            Became::Nothing => {}
            Became::More => out.push(b),
            Became::Start => out.extend([a, b]),
        }
    }
    out
}

/// Uploads an overlay's lines as a ribbon. `None` if there is nothing of it.
pub(crate) fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    overlay: &LineOverlay,
) -> Option<GpuRibbon> {
    let (points, lines) = points_of(overlay);
    // Two points and the two at the ends.
    let stretches = points.len().checked_sub(3)?;
    let values = values_of(&lines, overlay.along.iter().map(|a| a.value));
    let buffer = |label, bytes: &[u8]| {
        crate::gpu::filled_buffer(device, queue, label, wgpu::BufferUsages::VERTEX, bytes)
    };
    Some(GpuRibbon {
        points: buffer("tmds-render ribbon points", bytemuck::cast_slice(&points)),
        values: buffer("tmds-render ribbon values", bytemuck::cast_slice(&values)),
        // At most 2 * MAX_OVERLAY_LINES.
        stretches: stretches as u32,
        lines,
    })
}

impl GpuRibbon {
    /// Other values in the same places.
    pub fn set_values(&self, queue: &wgpu::Queue, values: impl Iterator<Item = [f32; 2]>) {
        let values = values_of(&self.lines, values);
        let fits = values.len() as u64 * VALUE_SIZE == self.values.size();
        if fits {
            queue.write_buffer(&self.values, 0, bytemuck::cast_slice(&values));
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniform {
    view_proj: Mat4,
    eye: [f32; 3],
    clock: f32,
    forward: [f32; 3],
    near: f32,
    pixel: f32,
    pad: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LookUniform {
    model: Mat4,
    half_width: f32,
    on_screen: f32,
    least: f32,
    lift: f32,
    first_step: f32,
    last_step: f32,
    opacity: f32,
    hidden: f32,
    low: f32,
    per_value: f32,
    near_by: f32,
    pad: f32,
    colors: [[u8; 4]; RAMP],
}

/// Further than any step.
const EVER: f32 = 1.0e9;

impl LookUniform {
    /// `clock`: the one in the frame's uniform. A ribbon that is drawn at another one is moved by the difference. `in_front`: of everything.
    fn new(d: &RibbonDraw, model: Mat4, in_front: bool, clock: f32) -> Self {
        let l = &d.look;
        let (half_width, on_screen, lift) = match l.width {
            RibbonWidth::Screen(px) => (px / 2.0, 1.0, 0.0),
            RibbonWidth::World { width, lift } => (width / 2.0, 0.0, lift),
        };
        // The clock itself is not in here: then nothing has to be written again while it runs.
        let start = l.start - (d.clock - clock);
        let [first_step, last_step] = l.part.map_or([-EVER, EVER], |p| p.map(|s| s - start));
        let [low, high] = l.range;
        let long = high - low;
        Self {
            model,
            half_width,
            on_screen,
            least: LEAST_WIDTH / 2.0,
            lift,
            first_step,
            last_step,
            opacity: l.opacity.clamp(0.0, 1.0),
            hidden: if in_front {
                1.0
            } else {
                l.hidden.clamp(0.0, 1.0)
            },
            low,
            per_value: if long.abs() > 1.0e-6 { 1.0 / long } else { 0.0 },
            near_by: if on_screen > 0.0 { 0.0 } else { FLAT_NEAR_BY },
            pad: 0.0,
            colors: l.colors.map(|[r, g, b]| [r, g, b, 255]),
        }
    }
}

/// A pipeline for each of the steps above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// Takes the numbers out of the stencil.
    Wipe,
    /// Not on cars.
    Hidden,
    /// On everything.
    InFront,
    Opaque,
    Depth,
    Nearest,
}

impl Step {
    const ALL: [Self; 6] = [
        Self::Wipe,
        Self::Hidden,
        Self::InFront,
        Self::Opaque,
        Self::Depth,
        Self::Nearest,
    ];
}

/// The stencil's bits for the ribbons' numbers: those that polygon IDs of translucent pixels had. The ones above still say what is a car.
const NUMBERS: u32 = 0x3F;

/// The frame that ribbons are drawn over.
pub(crate) struct Over<'a> {
    pub color: &'a wgpu::TextureView,
    pub depth: &'a wgpu::TextureView,
    pub height: u32,
    pub base: &'a Mat4,
    pub view_proj: Mat4,
    /// The projection's scale: 1 / tan of half the field of view.
    pub zoom: f32,
    pub eye: [f32; 3],
    /// Where the camera looks, one long, and from which distance on it sees.
    pub forward: [f32; 3],
    pub near: f32,
}

/// Pipelines and uniforms, created on first use.
pub(crate) struct RibbonGpu {
    pipelines: [wgpu::RenderPipeline; 6],
    layout: wgpu::BindGroupLayout,
    frame: wgpu::Buffer,
    looks: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    stride: usize,
    capacity: usize,
    /// What the buffer of the looks holds: only what differs is written.
    written: Vec<u8>,
    /// For tests: bytes of looks written so far.
    pub look_bytes: usize,
}

const FIRST_LOOKS: usize = 8;

impl RibbonGpu {
    pub fn new(
        device: &wgpu::Device,
        depth_format: wgpu::TextureFormat,
        color_format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tmds-render ribbon shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ribbon.wgsl").into()),
        });
        let entry = |binding, visibility, size, has_dynamic_offset| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset,
                min_binding_size: NonZeroU64::new(size),
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tmds-render ribbon layout"),
            entries: &[
                entry(
                    0,
                    wgpu::ShaderStages::VERTEX,
                    size_of::<FrameUniform>() as u64,
                    false,
                ),
                entry(
                    1,
                    wgpu::ShaderStages::VERTEX_FRAGMENT,
                    size_of::<LookUniform>() as u64,
                    true,
                ),
            ],
        });
        let pipelines = Step::ALL.map(|step| {
            create_pipeline(device, &shader, &layout, step, depth_format, color_format)
        });
        let frame = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tmds-render ribbon frame"),
            size: size_of::<FrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let align = device.limits().min_uniform_buffer_offset_alignment.max(1) as usize;
        let stride = size_of::<LookUniform>().next_multiple_of(align);
        let (looks, bind_group) = create_looks(device, &layout, &frame, stride * FIRST_LOOKS);
        Self {
            pipelines,
            layout,
            frame,
            looks,
            bind_group,
            stride,
            capacity: FIRST_LOOKS,
            written: Vec::new(),
            look_bytes: 0,
        }
    }

    /// Room for so many looks. A new buffer is empty.
    fn ensure_capacity(&mut self, device: &wgpu::Device, looks: usize) {
        if looks <= self.capacity {
            return;
        }
        self.capacity = looks.next_power_of_two();
        let bytes = self.stride * self.capacity;
        let (buffer, group) = create_looks(device, &self.layout, &self.frame, bytes);
        // Earlier frames that used the old one are submitted.
        std::mem::replace(&mut self.looks, buffer).destroy();
        self.bind_group = group;
        self.written.clear();
    }

    /// Writes the looks that differ from what is there, as one piece.
    fn write_looks(
        &mut self,
        queue: &wgpu::Queue,
        looks: impl Iterator<Item = (RibbonDraw, Mat4, bool)>,
        clock: f32,
    ) {
        let mut changed: Option<(usize, usize)> = None;
        for (i, (draw, model, in_front)) in looks.enumerate() {
            let look = LookUniform::new(&draw, model, in_front, clock);
            let bytes = bytemuck::bytes_of(&look);
            let at = i * self.stride;
            let is_new = self.written.len() < at + self.stride;
            if is_new {
                self.written.resize(at + self.stride, 0);
            }
            let there = &mut self.written[at..at + bytes.len()];
            if is_new || *there != *bytes {
                there.copy_from_slice(bytes);
                changed = Some((changed.map_or(at, |c| c.0), at + self.stride));
            }
        }
        if let Some((from, to)) = changed {
            queue.write_buffer(&self.looks, from as u64, &self.written[from..to]);
            self.look_bytes += to - from;
        }
    }

    /// Draws the ribbons among `overlays` over a finished frame. The depth buffer has theirs afterwards.
    pub fn encode(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        over: &Over<'_>,
        overlays: &[OverlayDraw<'_>],
    ) {
        let ribbons = || {
            let with = overlays.iter().filter_map(|o| {
                let ribbon = o.overlay.ribbon.as_ref()?;
                Some((o, ribbon, o.overlay.draw.get()))
            });
            with.enumerate()
        };
        let Some(clock) = ribbons().next().map(|(_, (_, _, d))| d.clock) else {
            return;
        };
        self.ensure_capacity(device, ribbons().count());
        let looks =
            ribbons().map(|(_, (o, _, draw))| (draw, mul4(&o.matrix, over.base), !o.depth_test));
        self.write_looks(queue, looks, clock);
        let frame = FrameUniform {
            view_proj: over.view_proj,
            eye: over.eye,
            clock,
            forward: over.forward,
            near: over.near,
            pixel: 2.0 / (over.zoom * over.height.max(1) as f32),
            pad: [0.0; 3],
        };
        queue.write_buffer(&self.frame, 0, bytemuck::bytes_of(&frame));

        let mut pass = begin(encoder, over);
        // Each ribbon has a number of its own in the stencil, higher than those before it.
        let mut number = 0;
        let mut draw = |step: Step, new_number: bool, i: usize, r: &GpuRibbon| {
            pass.set_bind_group(0, &self.bind_group, &[(i * self.stride) as u32]);
            if new_number && (number == 0 || number == NUMBERS) {
                number = 0;
                pass.set_pipeline(&self.pipelines[Step::Wipe as usize]);
                pass.set_stencil_reference(0);
                pass.draw(0..3, 0..1);
            }
            number += u32::from(new_number);
            pass.set_pipeline(&self.pipelines[step as usize]);
            pass.set_stencil_reference(number);
            for slot in 0..4u32 {
                pass.set_vertex_buffer(slot, r.points.slice(u64::from(slot) * POINT_SIZE..));
            }
            pass.set_vertex_buffer(4, r.values.slice(..));
            pass.set_vertex_buffer(5, r.values.slice(VALUE_SIZE..));
            pass.draw(0..4, 0..r.stretches);
        };
        let is_seen = |d: &RibbonDraw| d.look.opacity > 0.0;
        for (i, (o, r, d)) in ribbons() {
            if !is_seen(&d) {
                continue;
            }
            if !o.depth_test || d.look.hidden >= OPAQUE {
                draw(Step::InFront, true, i, r);
            } else if d.look.hidden > 0.0 {
                draw(Step::Hidden, true, i, r);
            }
        }
        for (i, (_, r, d)) in ribbons() {
            if d.look.opacity >= OPAQUE {
                draw(Step::Opaque, false, i, r);
            }
        }
        for (i, (_, r, d)) in ribbons() {
            if is_seen(&d) && d.look.opacity < OPAQUE {
                draw(Step::Depth, true, i, r);
                draw(Step::Nearest, false, i, r);
            }
        }
    }
}

fn begin<'e>(encoder: &'e mut wgpu::CommandEncoder, over: &Over<'_>) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("tmds-render pass D (ribbons)"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: over.color,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: over.depth,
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

fn create_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::BindGroupLayout,
    step: Step,
    depth_format: wgpu::TextureFormat,
    color_format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    use wgpu::CompareFunction::{Always, Equal, Greater, LessEqual, NotEqual};
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("tmds-render ribbon pipeline layout"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    // The third: which pixels, by the ribbon's number and what the stencil has there.
    let (compare, writes_depth, (stencil, read_mask)) = match step {
        Step::Wipe => (Always, false, (Always, 0)),
        // Where a lower number is, but not where a car is: that has a bit above all numbers.
        Step::Hidden => (Greater, false, (Greater, 0xFF)),
        Step::InFront => (Greater, false, (NotEqual, NUMBERS)),
        Step::Opaque | Step::Depth => (LessEqual, true, (Always, 0)),
        Step::Nearest => (Equal, false, (NotEqual, NUMBERS)),
    };
    let numbers = !matches!(step, Step::Opaque | Step::Depth);
    let face = wgpu::StencilFaceState {
        compare: stencil,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: wgpu::StencilOperation::Keep,
        pass_op: if numbers {
            wgpu::StencilOperation::Replace
        } else {
            wgpu::StencilOperation::Keep
        },
    };
    let points = |attributes: &'static [wgpu::VertexAttribute]| {
        Some(wgpu::VertexBufferLayout {
            array_stride: POINT_SIZE,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes,
        })
    };
    let values = |attributes: &'static [wgpu::VertexAttribute]| {
        Some(wgpu::VertexBufferLayout {
            array_stride: VALUE_SIZE,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes,
        })
    };
    // One buffer, bound four times: each a point further.
    const BEFORE: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![0 => Float32x4, 1 => Snorm16x4];
    const A: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![2 => Float32x4, 3 => Snorm16x4];
    const B: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![4 => Float32x4, 5 => Snorm16x4];
    const AFTER: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![6 => Float32x4, 7 => Snorm16x4];
    const A_VALUE: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![8 => Float32];
    const B_VALUE: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![9 => Float32];
    let buffers = [
        points(&BEFORE),
        points(&A),
        points(&B),
        points(&AFTER),
        values(&A_VALUE),
        values(&B_VALUE),
    ];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("tmds-render ribbon pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(if step == Step::Wipe {
                "vs_wipe"
            } else {
                "vs_ribbon"
            }),
            buffers: if step == Step::Wipe { &[] } else { &buffers },
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: depth_format,
            depth_write_enabled: Some(writes_depth),
            depth_compare: Some(compare),
            stencil: wgpu::StencilState {
                front: face,
                back: face,
                read_mask,
                write_mask: if numbers { NUMBERS } else { 0 },
            },
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(match step {
                Step::Wipe => "fs_wipe",
                Step::Hidden | Step::InFront => "fs_hidden",
                _ => "fs_ribbon",
            }),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                // As the other overlays.
                blend: Some(crate::overlay::BLEND),
                write_mask: if matches!(step, Step::Depth | Step::Wipe) {
                    wgpu::ColorWrites::empty()
                } else {
                    wgpu::ColorWrites::ALL
                },
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn create_looks(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    frame: &wgpu::Buffer,
    bytes: usize,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let looks = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("tmds-render ribbon looks"),
        size: bytes as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tmds-render ribbon bind group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: frame.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &looks,
                    offset: 0,
                    size: NonZeroU64::new(size_of::<LookUniform>() as u64),
                }),
            },
        ],
    });
    (looks, group)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: [f32; 3] = [0.0, 1.0, 0.0];

    fn overlay(lines: &[([f32; 3], [f32; 3])]) -> LineOverlay {
        let mut o = LineOverlay::new();
        for (i, (a, b)) in lines.iter().enumerate() {
            let i = i as f32;
            o.push_along(
                *a,
                *b,
                [255; 4],
                Along {
                    up: [UP; 2],
                    step: [i, i + 1.0],
                    value: [10.0 * i, 10.0 * i + 5.0],
                },
            );
        }
        o
    }

    #[test]
    fn the_shader_parses_and_validates() {
        let src = include_str!("ribbon.wgsl");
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
        for entry in ["vs_ribbon", "fs_ribbon", "fs_hidden", "vs_wipe", "fs_wipe"] {
            assert!(module.entry_points.iter().any(|e| e.name == entry));
        }
        // The structs are as large there as here.
        let size = |name: &str| {
            let mut all = module.types.iter().map(|(_, t)| t);
            let found = all.find(|t| t.name.as_deref() == Some(name));
            match found.map(|t| &t.inner) {
                Some(naga::TypeInner::Struct { span, .. }) => *span as usize,
                other => panic!("{name}: {other:?}"),
            }
        };
        assert_eq!(size("Frame"), size_of::<FrameUniform>());
        assert_eq!(size("Look"), size_of::<LookUniform>());
        assert_eq!(POINT_SIZE, 24);
    }

    #[test]
    fn lines_that_follow_each_other_share_their_points() {
        let p = |x: f32| [x, 0.0, 0.0];
        // Two, one of no length, one more, a gap, and one.
        let o = overlay(&[
            (p(0.0), p(1.0)),
            (p(1.0), p(2.0)),
            (p(2.0), p(2.0)),
            (p(2.0), p(3.0)),
            (p(7.0), p(8.0)),
        ]);
        let (points, lines) = points_of(&o);
        let x: Vec<f32> = points.iter().map(|p| p.pos[0]).collect();
        assert_eq!(x, [0.0, 0.0, 1.0, 2.0, 3.0, 7.0, 8.0, 8.0]);
        let joined: Vec<bool> = points.iter().map(|p| p.joined > 0).collect();
        assert_eq!(
            joined,
            [false, false, true, true, true, false, true, false],
            "not across the gap, nor to the ones at the ends"
        );
        use Became::{More, Nothing, Start};
        assert_eq!(lines, [Start, More, Nothing, More, Start]);
        let values = values_of(&lines, o.along.iter().map(|a| a.value));
        assert_eq!(values, [0.0, 5.0, 15.0, 35.0, 40.0, 45.0]);
        assert_eq!(values.len() + 2, points.len());
        // Nothing at all.
        assert!(points_of(&overlay(&[(p(1.0), p(1.0))])).0.is_empty());
    }

    /// While the clock runs nothing of a look changes, so nothing is written: the clock is the frame's.
    #[test]
    fn the_clock_is_not_in_the_look() {
        let look = RibbonLook {
            part: Some([-EVER, 0.0]),
            start: 12.0,
            ..RibbonLook::default()
        };
        let at = |clock: f32, frame: f32| {
            LookUniform::new(
                &RibbonDraw { look, clock },
                crate::math::IDENTITY4,
                false,
                frame,
            )
        };
        let (a, b) = (at(100.25, 100.25), at(777.7, 777.7));
        assert_eq!(bytemuck::bytes_of(&a), bytemuck::bytes_of(&b));
        assert_eq!(a.last_step, -12.0, "its own step is 12 behind the clock");
        // One that is drawn at another moment than the first of the frame.
        assert_eq!(at(110.0, 100.0).last_step, -2.0);
    }
}
