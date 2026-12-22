//! Render-path spike: a lit, rotating cube drawn by our own wgpu pipeline inside egui's render
//! pass, through an `egui_wgpu` paint callback.
//!
//! No depth buffer: egui's pass has none by default, and a convex cube with back-face culling
//! needs none. Later viewers (models, tracks) will render into their own texture with a depth
//! buffer instead. It uses only a 128-byte uniform buffer and plain vertex attributes, well within
//! WebGPU's default limits, so the same code runs on the web (WebGPU only) and natively (Vulkan,
//! DX12, Metal or GL).

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
use wgpu::util::DeviceExt as _;

const SHADER: &str = r"
struct Uniforms {
    mvp: mat4x4<f32>,
    model: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> u: Uniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
};

@vertex
fn vs_main(
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
) -> VsOut {
    var out: VsOut;
    out.pos = u.mvp * vec4<f32>(pos, 1.0);
    out.normal = (u.model * vec4<f32>(normal, 0.0)).xyz;
    out.color = color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let light = normalize(vec3<f32>(0.4, 0.8, 0.6));
    let diffuse = max(dot(normalize(in.normal), light), 0.0);
    return vec4<f32>(in.color * (0.25 + 0.75 * diffuse), 1.0);
}
";

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    mvp: [f32; 16],
    model: [f32; 16],
}

/// GPU objects, stored once in egui-wgpu's `callback_resources`.
struct CubeResources {
    pipeline: wgpu::RenderPipeline,
    vertices: wgpu::Buffer,
    vertex_count: u32,
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// Create the pipeline and buffers. Call once from the app constructor.
pub fn init(render_state: &egui_wgpu::RenderState) {
    let device = &render_state.device;

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("cube shader"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });

    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("cube bind group layout"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(size_of::<Uniforms>() as u64),
            },
            count: None,
        }],
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("cube pipeline layout"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    });

    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("cube pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3],
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Back),
            ..Default::default()
        },
        // Must match egui's render pass: no depth attachment, one sample.
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(render_state.target_format.into())],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    });

    let verts = cube_vertices();
    let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("cube vertices"),
        contents: bytemuck::cast_slice(&verts),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("cube uniforms"),
        size: size_of::<Uniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("cube bind group"),
        layout: &bind_group_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: uniforms.as_entire_binding(),
        }],
    });

    render_state
        .renderer
        .write()
        .callback_resources
        .insert(CubeResources {
            pipeline,
            vertices,
            vertex_count: verts.len() as u32,
            uniforms,
            bind_group,
        });
}

/// Paint the cube into `rect`, rotated by `angle` radians.
pub fn paint(ui: &egui::Ui, rect: egui::Rect, angle: f32) {
    let aspect = if rect.height() > 0.0 {
        rect.width() / rect.height()
    } else {
        1.0
    };
    ui.painter().add(egui_wgpu::Callback::new_paint_callback(
        rect,
        CubeCallback { angle, aspect },
    ));
}

/// One frame's draw. Only one cube viewport per frame is supported (single uniform buffer).
struct CubeCallback {
    angle: f32,
    aspect: f32,
}

impl CubeCallback {
    fn uniforms(&self) -> Uniforms {
        let model = mul(&rot_y(self.angle), &rot_x(self.angle * 0.7));
        let view = translate(0.0, 0.0, -2.6);
        let proj = perspective(45f32.to_radians(), self.aspect, 0.1, 10.0);
        Uniforms {
            mvp: mul(&proj, &mul(&view, &model)),
            model,
        }
    }
}

impl egui_wgpu::CallbackTrait for CubeCallback {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(res) = resources.get::<CubeResources>() {
            queue.write_buffer(&res.uniforms, 0, bytemuck::bytes_of(&self.uniforms()));
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        // egui-wgpu has already set the viewport to the callback rect and the scissor to its clip.
        if let Some(res) = resources.get::<CubeResources>() {
            render_pass.set_pipeline(&res.pipeline);
            render_pass.set_bind_group(0, &res.bind_group, &[]);
            render_pass.set_vertex_buffer(0, res.vertices.slice(..));
            render_pass.draw(0..res.vertex_count, 0..1);
        }
    }
}

// --- geometry -------------------------------------------------------------------------------

fn cube_vertices() -> Vec<Vertex> {
    // (normal, u, v, colour) with u x v = normal, so corners -u-v, +u-v, +u+v, -u+v are
    // counter-clockwise seen from outside.
    const X: [f32; 3] = [1.0, 0.0, 0.0];
    const Y: [f32; 3] = [0.0, 1.0, 0.0];
    const Z: [f32; 3] = [0.0, 0.0, 1.0];
    let neg = |a: [f32; 3]| [-a[0], -a[1], -a[2]];
    let faces = [
        (X, Y, Z, [0.90, 0.30, 0.25]),
        (neg(X), Z, Y, [0.30, 0.75, 0.35]),
        (Y, Z, X, [0.30, 0.50, 0.95]),
        (neg(Y), X, Z, [0.95, 0.80, 0.25]),
        (Z, X, Y, [0.80, 0.40, 0.90]),
        (neg(Z), Y, X, [0.30, 0.85, 0.85]),
    ];
    let mut out = Vec::with_capacity(36);
    for (n, u, v, color) in faces {
        let corner = |su: f32, sv: f32| Vertex {
            pos: std::array::from_fn(|i| 0.5 * (n[i] + su * u[i] + sv * v[i])),
            normal: n,
            color,
        };
        let c = [
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ];
        out.extend_from_slice(&[c[0], c[1], c[2], c[0], c[2], c[3]]);
    }
    out
}

// --- tiny column-major 4x4 math (no extra dependency) ----------------------------------------

type Mat4 = [f32; 16];

fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    std::array::from_fn(|i| {
        let (col, row) = (i / 4, i % 4);
        (0..4).map(|k| a[k * 4 + row] * b[col * 4 + k]).sum()
    })
}

fn rot_x(a: f32) -> Mat4 {
    let (s, c) = a.sin_cos();
    [
        1.0, 0.0, 0.0, 0.0, //
        0.0, c, s, 0.0, //
        0.0, -s, c, 0.0, //
        0.0, 0.0, 0.0, 1.0,
    ]
}

fn rot_y(a: f32) -> Mat4 {
    let (s, c) = a.sin_cos();
    [
        c, 0.0, -s, 0.0, //
        0.0, 1.0, 0.0, 0.0, //
        s, 0.0, c, 0.0, //
        0.0, 0.0, 0.0, 1.0,
    ]
}

fn translate(x: f32, y: f32, z: f32) -> Mat4 {
    [
        1.0, 0.0, 0.0, 0.0, //
        0.0, 1.0, 0.0, 0.0, //
        0.0, 0.0, 1.0, 0.0, //
        x, y, z, 1.0,
    ]
}

/// Right-handed perspective, depth 0..1 (wgpu clip space).
fn perspective(fovy: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fovy * 0.5).tan();
    let r = far / (near - far);
    [
        f / aspect,
        0.0,
        0.0,
        0.0, //
        0.0,
        f,
        0.0,
        0.0, //
        0.0,
        0.0,
        r,
        -1.0, //
        0.0,
        0.0,
        r * near,
        0.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }

    #[test]
    fn faces_wind_counter_clockwise_from_outside() {
        let v = cube_vertices();
        assert_eq!(v.len(), 36);
        let (tris, rest) = v.as_chunks::<3>();
        assert!(rest.is_empty());
        for tri in tris {
            let n = cross(sub(tri[1].pos, tri[0].pos), sub(tri[2].pos, tri[0].pos));
            let d: f32 = (0..3).map(|i| n[i] * tri[0].normal[i]).sum();
            assert!(d > 0.0, "triangle winds the wrong way");
            for p in tri {
                assert!(p.pos.iter().all(|c| c.abs() == 0.5));
            }
        }
    }

    #[test]
    fn matrix_basics() {
        let id = translate(0.0, 0.0, 0.0);
        let r = rot_y(0.3);
        assert_eq!(mul(&id, &r), r);
        let t = mul(&translate(1.0, 2.0, 3.0), &translate(1.0, 1.0, 1.0));
        assert_eq!(&t[12..15], &[2.0, 3.0, 4.0]);
    }
}
