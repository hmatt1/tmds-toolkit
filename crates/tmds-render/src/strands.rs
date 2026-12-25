//! Strands: thousands of driven lines in a few draws. Ribbons ([`crate::ribbon`]) are for a few lines that are looked at from nearby: each has a draw, a look and an
//! order of its own. These have one look together and a colour for each point, they are thin, and where many are over each other they get denser.
//!
//! All strands lie one after the other in buffers of a fixed size, so that more can come in at any time. Between two points that follow each other a line is drawn if
//! the second one has a **later step**: where a strand begins, and where a car was put back, it has not.

use std::cell::Cell;
use std::num::NonZeroU64;

use crate::gpu::GpuWork;
use crate::math::Mat4;

/// The points of one buffer: 1 MiB, and a quarter of that for their colours.
pub const STRAND_POINTS: usize = 1 << 16;

/// A place on a strand, and the step at which the car was there.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct StrandPoint {
    /// In the world.
    pub at: [f32; 3],
    /// Not counted from the clock.
    pub step: f32,
}

/// How all strands of a draw look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrandLook {
    /// In pixels.
    pub width: f32,
    /// 0 to 1, for each of them.
    pub opacity: f32,
    /// What is left of that behind something; 0 for nothing, 1 for all.
    pub hidden: f32,
    /// The steps that are shown, from the first to the last. `None`: all.
    pub part: Option<[f32; 2]>,
    /// They get fainter towards the first step of the part.
    pub fades: bool,
}

impl Default for StrandLook {
    fn default() -> Self {
        Self {
            width: 1.5,
            opacity: 1.0,
            hidden: 0.0,
            part: None,
            fades: false,
        }
    }
}

/// A buffer with strands, up to [`STRAND_POINTS`] points.
pub struct GpuStrands {
    points: wgpu::Buffer,
    colors: wgpu::Buffer,
    count: Cell<usize>,
    pub(crate) work: GpuWork,
}

impl Drop for GpuStrands {
    fn drop(&mut self) {
        self.points.destroy();
        self.colors.destroy();
    }
}

impl GpuStrands {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let make = |label, each: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: (STRAND_POINTS * each) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Self {
            points: make("tmds-render strands", size_of::<StrandPoint>()),
            colors: make("tmds-render strands' colours", 4),
            count: Cell::new(0),
            work: GpuWork::default(),
        }
    }

    /// What became of its room.
    #[must_use]
    pub fn work(&self) -> &GpuWork {
        &self.work
    }

    /// The points that are in it.
    #[must_use]
    pub fn len(&self) -> usize {
        self.count.get()
    }

    /// Whether nothing is in it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn push(
        &self,
        queue: &wgpu::Queue,
        points: &[StrandPoint],
        colors: &[[u8; 4]],
    ) -> usize {
        let from = self.count.get();
        let some = points.len().min(colors.len()).min(STRAND_POINTS - from);
        if some > 0 {
            let at = |each: usize| (from * each) as u64;
            let points = bytemuck::cast_slice(&points[..some]);
            queue.write_buffer(&self.points, at(size_of::<StrandPoint>()), points);
            queue.write_buffer(&self.colors, at(4), bytemuck::cast_slice(&colors[..some]));
            self.count.set(from + some);
        }
        some
    }

    pub(crate) fn paint(&self, queue: &wgpu::Queue, colors: &[[u8; 4]]) {
        let some = colors.len().min(self.count.get());
        queue.write_buffer(&self.colors, 0, bytemuck::cast_slice(&colors[..some]));
    }
}

/// Strands in a frame.
#[derive(Clone, Copy)]
pub struct StrandsDraw<'a> {
    /// All buffers with this look.
    pub strands: &'a [GpuStrands],
    /// See [`StrandLook`].
    pub look: StrandLook,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    view_proj: Mat4,
    size: [f32; 2],
    half_width: f32,
    opacity: f32,
    first: f32,
    last: f32,
    fade: f32,
    near: f32,
}

/// Further than any step.
const EVER: f32 = 1.0e9;
/// The stencil's bit for what is a car ([`crate::gpu`]).
const A_CAR: u32 = 0x40;

#[derive(Clone, Copy, PartialEq)]
enum Step {
    /// What nothing hides.
    Seen,
    /// The rest, but not on cars: there it would look like paint.
    Behind,
    /// Both at once.
    All,
}

pub(crate) struct StrandGpu {
    pipelines: [wgpu::RenderPipeline; 3],
    layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    stride: usize,
    room: usize,
}

/// The frame they are drawn over.
pub(crate) struct Over<'a> {
    pub color: &'a wgpu::TextureView,
    pub depth: &'a wgpu::TextureView,
    pub size: [u32; 2],
    pub view_proj: Mat4,
    pub near: f32,
}

impl StrandGpu {
    pub fn new(
        device: &wgpu::Device,
        depth_format: wgpu::TextureFormat,
        color_format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tmds-render strand shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("strands.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tmds-render strand layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(size_of::<Uniform>() as u64),
                },
                count: None,
            }],
        });
        let align = device.limits().min_uniform_buffer_offset_alignment.max(1) as usize;
        let stride = size_of::<Uniform>().next_multiple_of(align);
        let room = 4;
        let (uniforms, bind_group) = uniforms(device, &layout, stride * room);
        Self {
            pipelines: [Step::Seen, Step::Behind, Step::All]
                .map(|s| pipeline(device, &shader, &layout, s, (depth_format, color_format))),
            layout,
            uniforms,
            bind_group,
            stride,
            room,
        }
    }

    pub fn encode(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        over: &Over<'_>,
        draws: &[StrandsDraw<'_>],
    ) {
        // For what is seen, and for what is behind something.
        let count = 2 * draws.len();
        if count > self.room {
            self.room = count.next_power_of_two();
            let (buffer, group) = uniforms(device, &self.layout, self.stride * self.room);
            // Earlier frames that used the old one are submitted.
            std::mem::replace(&mut self.uniforms, buffer).destroy();
            self.bind_group = group;
        }
        let mut bytes = vec![0; self.stride * count];
        for (i, d) in draws.iter().enumerate() {
            let l = &d.look;
            let [first, last] = l.part.unwrap_or([-EVER, EVER]);
            for (k, share) in [1.0, l.hidden.clamp(0.0, 1.0)].into_iter().enumerate() {
                let u = Uniform {
                    view_proj: over.view_proj,
                    size: over.size.map(|v| v.max(1) as f32),
                    half_width: l.width.max(0.5) / 2.0,
                    opacity: l.opacity.clamp(0.0, 1.0) * share,
                    first,
                    last,
                    fade: if l.fades && last - first < EVER {
                        1.0 / (last - first).max(1.0e-3)
                    } else {
                        0.0
                    },
                    near: over.near,
                };
                let at = (2 * i + k) * self.stride;
                bytes[at..at + size_of::<Uniform>()].copy_from_slice(bytemuck::bytes_of(&u));
            }
        }
        queue.write_buffer(&self.uniforms, 0, &bytes);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("tmds-render pass (strands)"),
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
        });
        for (i, d) in draws.iter().enumerate() {
            let steps: &[(Step, usize)] = match d.look.hidden {
                h if h <= 0.0 => &[(Step::Seen, 0)],
                h if h >= 1.0 => &[(Step::All, 0)],
                _ => &[(Step::Behind, 1), (Step::Seen, 0)],
            };
            for (step, k) in steps {
                pass.set_pipeline(&self.pipelines[*step as usize]);
                // Not where a car is; the others do not look.
                pass.set_stencil_reference(0);
                let at = ((2 * i + k) * self.stride) as u32;
                pass.set_bind_group(0, &self.bind_group, &[at]);
                for s in d.strands.iter().filter(|s| s.len() > 1) {
                    pass.set_vertex_buffer(0, s.points.slice(..));
                    pass.set_vertex_buffer(1, s.points.slice(size_of::<StrandPoint>() as u64..));
                    pass.set_vertex_buffer(2, s.colors.slice(..));
                    pass.draw(0..4, 0..s.len() as u32 - 1);
                }
            }
        }
    }
}

fn uniforms(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    bytes: usize,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("tmds-render strand looks"),
        size: bytes as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tmds-render strand bind group"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &buffer,
                offset: 0,
                size: NonZeroU64::new(size_of::<Uniform>() as u64),
            }),
        }],
    });
    (buffer, group)
}

fn pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::BindGroupLayout,
    step: Step,
    (depth_format, color_format): (wgpu::TextureFormat, wgpu::TextureFormat),
) -> wgpu::RenderPipeline {
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("tmds-render strand pipeline layout"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    let points = |attributes: &'static [wgpu::VertexAttribute]| {
        Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<StrandPoint>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes,
        })
    };
    const A: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![0 => Float32x4];
    const B: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![1 => Float32x4];
    let colors = Some(wgpu::VertexBufferLayout {
        array_stride: 4,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &wgpu::vertex_attr_array![2 => Unorm8x4],
    });
    let face = wgpu::StencilFaceState {
        compare: if step == Step::Behind {
            wgpu::CompareFunction::Equal
        } else {
            wgpu::CompareFunction::Always
        },
        ..wgpu::StencilFaceState::IGNORE
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("tmds-render strand pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_strand"),
            buffers: &[points(&A), points(&B), colors],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: depth_format,
            depth_write_enabled: Some(false),
            depth_compare: Some(match step {
                Step::Seen => wgpu::CompareFunction::LessEqual,
                Step::Behind => wgpu::CompareFunction::Greater,
                Step::All => wgpu::CompareFunction::Always,
            }),
            stencil: wgpu::StencilState {
                front: face,
                back: face,
                read_mask: A_CAR,
                write_mask: 0,
            },
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_strand"),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                // As the other overlays.
                blend: Some(crate::overlay::BLEND),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_shader_parses_and_validates() {
        let module = naga::front::wgsl::parse_str(include_str!("strands.wgsl"));
        let module = module.unwrap_or_else(|e| panic!("WGSL: {e}"));
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        );
        validator.validate(&module).expect("valid WGSL");
        assert_eq!(size_of::<super::Uniform>(), 64 + 32);
    }
}
