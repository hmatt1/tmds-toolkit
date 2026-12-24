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
//!    ribbon covers a pixel once, however many of its stretches overlap there: else every bend would be darker. One that fades
//!    ([`RibbonLook::fades`]) leaves no depth, or its end that is nearly gone would hide what is behind it; where it crosses itself its later
//!    part is seen: it is drawn in pieces that cannot cross themselves, the last one first ([`Piece`]).
//!
//! **A ribbon that grows** ([`crate::Renderer::growing_ribbon`]) has room for so many points from the beginning, and gets a few at a time.

use std::num::NonZeroU64;
use std::ops::Range;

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
/// Points of a growing ribbon that are nearer to each other than this are one (u).
const NEARER: f32 = 0.2;
/// A piece ends where the line goes on more than about 84 degrees away from how the piece began (the cosine of that). See [`Piece`].
const ACROSS: f32 = 0.1;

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
    /// Never thinner than this on the screen (pixels), at least a hair line.
    pub least: f32,
    /// 0 to 1.
    pub opacity: f32,
    /// How much of the opacity is left where something is in front of it: 0 hides it there, 1 shows it over everything. Below 1 nothing of it is
    /// seen on what has the polygon ID 2, the cars and their shadows.
    pub hidden: f32,
    /// The part that is shown, in steps before (below 0) and after the clock ([`crate::GpuOverlay::set_clock`]); `None` for all of it.
    pub part: Option<[f32; 2]>,
    /// It gets thinner and fainter towards the beginning of `part`, where nothing is left of it. Not without a part.
    pub fades: bool,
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
            least: LEAST_WIDTH,
            opacity: 1.0,
            hidden: 0.0,
            part: None,
            fades: false,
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

/// A place on a ribbon that grows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RibbonPoint {
    pub at: [f32; 3],
    pub up: [f32; 3],
    /// Never less than the one before.
    pub step: f32,
    pub value: f32,
    /// The line comes here from the point before; else it begins here.
    pub joined: bool,
}

/// What a growing ribbon has, as it is on the GPU: with one more point at each end.
struct Growing {
    /// So many points stay.
    most: usize,
    points: Vec<Point>,
    values: Vec<f32>,
}

/// A ribbon's points on the GPU.
pub(crate) struct GpuRibbon {
    points: wgpu::Buffer,
    values: wgpu::Buffer,
    /// Of each point, for finding the stretches of a part. Between two points is a stretch, also where nobody has driven.
    steps: Vec<f32>,
    /// The piece that the stretch before each point belongs to.
    pieces: Vec<Piece>,
    /// The steps only grow.
    is_ordered: bool,
    lines: Vec<Became>,
    growing: Option<Growing>,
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

/// A piece of a ribbon that goes the same way all along, but for less than a quarter turn: so it always gets on, and cannot cross itself. Which
/// stretches it has is the line's alone, and does not depend on what part of it is shown: else what is seen of a crossing would change
/// while the part moves on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Piece {
    number: u32,
    /// How it began, one long; 0 if it has not yet.
    way: [f32; 3],
}

impl Piece {
    /// The piece of the stretch between the last two of these points. `before`: that of the stretch before it.
    fn after(before: Option<Self>, points: &[Point]) -> Self {
        const NO_WAY: [f32; 3] = [0.0; 3];
        let Some(before) = before else {
            return Self {
                number: 0,
                way: NO_WAY,
            };
        };
        let [.., a, b] = points else { return before };
        let next = before.number + 1;
        if b.joined == 0 {
            // Nobody has driven here, and it may begin anywhere.
            return Self {
                number: next,
                way: NO_WAY,
            };
        }
        let way: [f32; 3] = std::array::from_fn(|k| b.pos[k] - a.pos[k]);
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let long = dot(way, way).sqrt();
        if long < 1.0e-6 {
            return before;
        }
        let way = way.map(|v| v / long);
        if before.way == NO_WAY {
            return Self { way, ..before };
        }
        if dot(way, before.way) < ACROSS {
            return Self { number: next, way };
        }
        before
    }
}

/// Stretches by the pieces they belong to, the last piece first. `pieces`: that of the stretch before each point.
fn pieces_of(pieces: &[Piece], stretches: Range<u32>) -> impl Iterator<Item = Range<u32>> + '_ {
    let mut end = stretches.end;
    std::iter::from_fn(move || {
        if end <= stretches.start {
            return None;
        }
        // A stretch ends at the point after it.
        let number = pieces.get(end as usize)?.number;
        let first = pieces.partition_point(|p| p.number < number) as u32;
        let from = first.saturating_sub(1).max(stretches.start);
        Some(from..std::mem::replace(&mut end, from))
    })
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
    let steps = points.get(1..points.len().checked_sub(1)?)?;
    let steps: Vec<f32> = steps.iter().map(|p| p.step).collect();
    let mut pieces = Vec::with_capacity(steps.len());
    for i in 0..steps.len() {
        // Without the one at the beginning.
        pieces.push(Piece::after(pieces.last().copied(), &points[1..i + 2]));
    }
    let values = values_of(&lines, overlay.along.iter().map(|a| a.value));
    let buffer = |label, bytes: &[u8]| {
        crate::gpu::filled_buffer(device, queue, label, wgpu::BufferUsages::VERTEX, bytes)
    };
    Some(GpuRibbon {
        points: buffer("tmds-render ribbon points", bytemuck::cast_slice(&points)),
        values: buffer("tmds-render ribbon values", bytemuck::cast_slice(&values)),
        is_ordered: steps.is_sorted(),
        steps,
        pieces,
        lines,
        growing: None,
    })
}

/// How large the buffers of a growing ribbon are: it is moved to their beginning again once half of it is old.
pub(crate) fn growing_bytes(most: usize) -> [u64; 2] {
    let points = 2 * most as u64;
    [(points + 2) * POINT_SIZE, points * VALUE_SIZE]
}

/// An empty ribbon that can hold `most` points and grows.
pub(crate) fn growing(device: &wgpu::Device, most: usize) -> GpuRibbon {
    let [points, values] = growing_bytes(most);
    let buffer = |label, size| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    };
    GpuRibbon {
        points: buffer("tmds-render growing ribbon points", points),
        values: buffer("tmds-render growing ribbon values", values),
        steps: Vec::with_capacity(2 * most),
        pieces: Vec::with_capacity(2 * most),
        is_ordered: true,
        lines: Vec::new(),
        growing: Some(Growing {
            most,
            points: Vec::with_capacity(2 * most + 2),
            values: Vec::with_capacity(2 * most),
        }),
    }
}

impl Growing {
    /// Adds a point. The first one that is another now, counted without the one at the end.
    fn push(&mut self, steps: &mut Vec<f32>, pieces: &mut Vec<Piece>, p: &RibbonPoint) -> usize {
        let point = Point {
            pos: p.at,
            step: p.step,
            up: p.up.map(snorm),
            joined: if p.joined && !steps.is_empty() {
                i16::MAX
            } else {
                0
            },
        };
        // The one at the end is made anew.
        self.points.pop();
        let mut changed = steps.len();
        // A car that stands, or nearly, would make many points of one place.
        if let [.., before, last] = &self.points[..]
            && steps.len() > 1
            && last.joined > 0
            && point.joined > 0
            && (0..3)
                .map(|k| (before.pos[k] - point.pos[k]).powi(2))
                .sum::<f32>()
                < NEARER * NEARER
        {
            self.points.pop();
            self.values.pop();
            steps.pop();
            pieces.pop();
            changed -= 1;
        } else if steps.len() == 2 * self.most {
            let old = steps.len() - self.most;
            self.points.drain(1..=old);
            self.values.drain(..old);
            steps.drain(..old);
            pieces.drain(..old);
            self.points[1].joined = 0;
            self.points[0] = self.points[1];
            changed = 0;
        }
        if self.points.is_empty() {
            self.points.push(Point { joined: 0, ..point });
        }
        self.points.push(point);
        pieces.push(Piece::after(pieces.last().copied(), &self.points[1..]));
        self.points.push(Point { joined: 0, ..point });
        self.values.push(p.value);
        steps.push(p.step);
        changed
    }
}

impl GpuRibbon {
    /// Adds points to a ribbon that grows, and forgets the oldest if there is no more room. `anew`: these are all there are.
    pub fn grow(
        &mut self,
        queue: &wgpu::Queue,
        anew: bool,
        points: impl Iterator<Item = RibbonPoint>,
    ) {
        let Some(g) = &mut self.growing else { return };
        if anew {
            g.points.clear();
            g.values.clear();
            self.steps.clear();
            self.pieces.clear();
        }
        let mut changed = usize::MAX;
        for p in points {
            changed = changed.min(g.push(&mut self.steps, &mut self.pieces, &p));
        }
        if changed == usize::MAX {
            return;
        }
        // Before the first there is one more.
        let from = if changed == 0 { 0 } else { changed + 1 };
        let write = |to, at: u64, bytes: &[u8]| queue.write_buffer(to, at, bytes);
        let bytes = bytemuck::cast_slice(&g.points[from..]);
        write(&self.points, from as u64 * POINT_SIZE, bytes);
        let bytes = bytemuck::cast_slice(&g.values[changed..]);
        write(&self.values, changed as u64 * VALUE_SIZE, bytes);
    }

    /// The stretches that have something of the steps from `first` to `last`.
    fn stretches(&self, first: f32, last: f32) -> Range<u32> {
        let all = self.steps.len().saturating_sub(1);
        if !self.is_ordered {
            return 0..all as u32;
        }
        // One more on both sides: the shader reckons with other roundings.
        let from = self.steps.partition_point(|s| *s < first);
        let to = self.steps.partition_point(|s| *s <= last);
        // At most 2 * MAX_OVERLAY_LINES.
        from.saturating_sub(2).min(all) as u32..(to + 1).min(all) as u32
    }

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
    fade: f32,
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
            least: l.least.max(LEAST_WIDTH) / 2.0,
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
            fade: if l.fades && last_step - first_step < EVER {
                1.0 / (last_step - first_step).max(1.0e-3)
            } else {
                0.0
            },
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
    Fading,
}

impl Step {
    const ALL: [Self; 7] = [
        Self::Wipe,
        Self::Hidden,
        Self::InFront,
        Self::Opaque,
        Self::Depth,
        Self::Nearest,
        Self::Fading,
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
    pipelines: [wgpu::RenderPipeline; Step::ALL.len()],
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
        let mut draw =
            |step: Step, new_number: bool, i: usize, (r, d): (&GpuRibbon, &RibbonDraw)| {
                // The same steps as in its look.
                let l = &d.look;
                let shown = l
                    .part
                    .map_or([-EVER, EVER], |p| p.map(|s| s + d.clock - l.start));
                let stretches = r.stretches(shown[0], shown[1]);
                if stretches.is_empty() {
                    return;
                }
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
                // What shines through faintly need not be in pieces.
                if !l.fades || step == Step::Hidden {
                    pass.draw(0..4, stretches);
                    return;
                }
                for piece in pieces_of(&r.pieces, stretches) {
                    pass.draw(0..4, piece);
                }
            };
        let is_seen = |d: &RibbonDraw| d.look.opacity > 0.0;
        for (i, (o, r, d)) in ribbons() {
            if !is_seen(&d) {
                continue;
            }
            if !o.depth_test || d.look.hidden >= OPAQUE {
                draw(Step::InFront, true, i, (r, &d));
            } else if d.look.hidden > 0.0 {
                draw(Step::Hidden, true, i, (r, &d));
            }
        }
        for (i, (_, r, d)) in ribbons() {
            if d.look.opacity >= OPAQUE && !d.look.fades {
                draw(Step::Opaque, false, i, (r, &d));
            }
        }
        for (i, (_, r, d)) in ribbons() {
            if d.look.fades {
                draw(Step::Fading, true, i, (r, &d));
            } else if is_seen(&d) && d.look.opacity < OPAQUE {
                draw(Step::Depth, true, i, (r, &d));
                draw(Step::Nearest, false, i, (r, &d));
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
        Step::Fading => (LessEqual, false, (NotEqual, NUMBERS)),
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

    /// A growing ribbon has the points of one that is uploaded whole, with one more at each end, whatever it has forgotten.
    #[test]
    fn a_growing_ribbon_has_the_same_points() {
        const MOST: usize = 5;
        let mut g = Growing {
            most: MOST,
            points: Vec::new(),
            values: Vec::new(),
        };
        let (mut steps, mut pieces) = (Vec::new(), Vec::new());
        let point = |i: usize, x: f32| RibbonPoint {
            at: [x, 0.0, 0.0],
            up: UP,
            step: i as f32,
            value: 10.0 * i as f32,
            // One gap.
            joined: i != 7,
        };
        for i in 0..40 {
            let changed = g.push(&mut steps, &mut pieces, &point(i, i as f32));
            let n = steps.len();
            assert!(n <= 2 * MOST && n > i.min(MOST - 1), "{i}: {n}");
            assert!(changed == n - 1 || (changed == 0 && n == MOST + 1), "{i}");
            let last: Vec<f32> = (i + 1 - n..=i).map(|k| k as f32).collect();
            assert_eq!(steps, last);
            assert_eq!(pieces.len(), n);
            assert_eq!(g.values, last.iter().map(|s| s * 10.0).collect::<Vec<_>>());
            let x: Vec<f32> = g.points.iter().map(|p| p.pos[0]).collect();
            let around = [&last[..1], &last[..], &last[n - 1..]].concat();
            assert_eq!(x, around);
            let joined = |k: usize| g.points[k].joined > 0;
            assert!(!joined(0) && !joined(1) && !joined(n + 1), "{i}: its ends");
            for k in 2..=n {
                assert_eq!(joined(k), last[k - 1] != 7.0, "{i}");
            }
        }
        // A car that stands is one place, from when it came to when it goes; and not across a gap.
        g.push(&mut steps, &mut pieces, &point(40, 39.01));
        let n = steps.len();
        for i in 41..50 {
            let changed = g.push(
                &mut steps,
                &mut pieces,
                &point(i, 39.0 + (i - 39) as f32 * 0.01),
            );
            assert_eq!((changed, steps.len()), (n - 1, n));
        }
        assert_eq!(steps[n - 2..], [39.0, 49.0]);
        g.push(&mut steps, &mut pieces, &point(50, 41.0));
        let put = RibbonPoint {
            joined: false,
            ..point(51, 41.0)
        };
        g.push(&mut steps, &mut pieces, &put);
        assert_eq!(steps.last(), Some(&51.0));
        assert_eq!(g.points[g.points.len() - 2].joined, 0);
    }

    /// No piece crosses itself, however the line goes, and where the pieces end does not depend on the part that is shown, on how the line got its
    /// points or on what it has forgotten.
    #[test]
    fn a_ribbon_is_cut_where_it_turns() {
        // Straight on, round in circles that get larger, trembling a little, and a gap.
        let place = |i: usize| -> [f32; 3] {
            let a = i.saturating_sub(10) as f32 * 0.13;
            let r = 4.0 + 0.2 * a;
            let shake = if i.is_multiple_of(2) { 0.02 } else { 0.0 };
            let aside = if i >= 120 { 3.0 } else { 0.0 };
            [
                i.min(10) as f32 + r * a.sin() + shake,
                0.0,
                r - r * a.cos() + aside,
            ]
        };
        let is_gap = |i: usize| i == 120;
        const N: usize = 200;
        let mut o = LineOverlay::new();
        let mut g = Growing {
            most: 60,
            points: Vec::new(),
            values: Vec::new(),
        };
        let (mut steps, mut grown) = (Vec::new(), Vec::new());
        for i in 0..N {
            if i > 0 && !is_gap(i) {
                let along = Along {
                    up: [UP; 2],
                    step: [i as f32 - 1.0, i as f32],
                    value: [0.0; 2],
                };
                o.push_along(place(i - 1), place(i), [255; 4], along);
            }
            let point = RibbonPoint {
                at: place(i),
                up: UP,
                step: i as f32,
                value: 0.0,
                joined: !is_gap(i),
            };
            g.push(&mut steps, &mut grown, &point);
        }
        let (points, _) = points_of(&o);
        let mut whole = Vec::new();
        for i in 0..N {
            whole.push(Piece::after(whole.last().copied(), &points[1..i + 2]));
        }
        assert!(steps.len() < N, "it has forgotten some");
        assert_eq!(whole[N - steps.len()..], grown);

        let of = |stretches| pieces_of(&whole, stretches).collect::<Vec<Range<u32>>>();
        let all = of(0..N as u32 - 1);
        assert_eq!(all.first().map(|r| r.end), Some(N as u32 - 1));
        assert_eq!(all.last().map(|r| r.start), Some(0));
        assert!(all.windows(2).all(|w| w[0].start == w[1].end), "{all:?}");
        // 190 steps of 0.13 are nearly four times round. Trembling is no turning.
        assert!((14..=20).contains(&all.len()), "{}", all.len());
        // In every piece, but where nobody has driven, it gets on in one direction all the time.
        for r in &all {
            let way = whole[r.end as usize].way;
            for i in r.clone().filter(|i| !is_gap(*i as usize + 1)) {
                let (a, b) = (place(i as usize), place(i as usize + 1));
                let on: f32 = (0..3).map(|k| (b[k] - a[k]) * way[k]).sum();
                assert!(on > 0.0, "{r:?} at {i}");
            }
        }
        // Behind a gap it may go anywhere.
        assert!(whole[120].number > whole[119].number);
        // Whatever part is shown, it is cut at the same places.
        for from in (0..100).step_by(7) {
            for r in of(from..from + 90) {
                let is_end =
                    |at: u32| at == from || at == from + 90 || all.iter().any(|a| a.end == at);
                assert!(is_end(r.start) && is_end(r.end), "{r:?} of {from}");
            }
        }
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
