//! Pictures over a finished frame: the game's 2D pictures and texts ([`crate::Renderer::draw_over`]). They are part of the frame, so they are also in a
//! picture for a file or a video, where there is no window.
//!
//! Places are the DS's: pixels of a screen of 256 x 192. [`OverFit`] tells where that screen lies in a frame of another size or shape.

use bytemuck::{Pod, Zeroable};

use crate::RenderError;
use crate::gpu::GpuImage;

/// The size of a DS screen, in pixels.
pub const DS_SCREEN: [f32; 2] = [256.0, 192.0];

/// Limits checked before anything reaches the GPU.
pub mod limits {
    /// Most pictures in one call: a screen full of letters many times over.
    pub const MAX_OVER_DRAWS: usize = 4096;
}

/// Where a DS screen lies in a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverFit {
    /// The frame's pixels for one of the DS's.
    pub scale: f32,
    /// The screen's upper left corner, in the frame's pixels.
    pub left: f32,
    /// See `left`.
    pub top: f32,
}

impl OverFit {
    /// As large as fits into a frame of this size. `room`: which share of the room that is left over lies to the left of the screen and above it, so
    /// `[0.5, 0.5]` is in the middle, and `[1.0, 1.0]` in the lower right corner, where the game has its speedometer.
    #[must_use]
    pub fn new(frame: [u32; 2], room: [f32; 2]) -> Self {
        let size = frame.map(|v| v as f32);
        let scale = (size[0] / DS_SCREEN[0]).min(size[1] / DS_SCREEN[1]);
        let left_over = |k: usize| (size[k] - DS_SCREEN[k] * scale) * room[k];
        Self {
            scale,
            left: left_over(0),
            top: left_over(1),
        }
    }
}

/// A picture, or a part of one, over the frame.
#[derive(Clone, Copy)]
pub struct OverDraw<'a> {
    /// [`crate::Renderer::upload_texture`].
    pub image: &'a GpuImage,
    /// Which part of it, in its pixels: left, top, width, height. A text takes one letter after the other out of a font's picture.
    pub part: [u32; 4],
    /// Where the part's upper left corner lies on the DS screen. It may be outside.
    pub at: [i32; 2],
    /// See [`OverFit::new`].
    pub room: [f32; 2],
    /// The colour in the middle of the part covers the whole frame, whatever its shape: for a fade. `at` and `room` do not matter then.
    pub fills: bool,
}

impl<'a> OverDraw<'a> {
    /// All of a picture, in the middle's room.
    #[must_use]
    pub fn new(image: &'a GpuImage, at: [i32; 2]) -> Self {
        let [width, height] = image.size();
        Self {
            image,
            part: [0, 0, width, height],
            at,
            room: [0.5, 0.5],
            fills: false,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct OverVertex {
    pos: [f32; 2],
    at: [f32; 2],
    part: [f32; 4],
    scale: f32,
}

const VERTEX_SIZE: u64 = size_of::<OverVertex>() as u64;

/// Two triangles for one picture. They are one of its pixels larger on every side, for the soft rim.
fn quad(frame: [u32; 2], part: [u32; 4], at: [i32; 2], room: [f32; 2]) -> [OverVertex; 6] {
    let fit = OverFit::new(frame, room);
    let [left, top, width, height] = part.map(|v| v as f32);
    let part = [left, top, left + width, top + height];
    let corner = |right: bool, down: bool| {
        // From the part's upper left corner.
        let x = if right { width + 1.0 } else { -1.0 };
        let y = if down { height + 1.0 } else { -1.0 };
        let px = fit.left + (at[0] as f32 + x) * fit.scale;
        let py = fit.top + (at[1] as f32 + y) * fit.scale;
        OverVertex {
            pos: [
                px / frame[0] as f32 * 2.0 - 1.0,
                1.0 - py / frame[1] as f32 * 2.0,
            ],
            at: [left + x, top + y],
            part,
            scale: fit.scale,
        }
    };
    let (a, b) = (corner(false, false), corner(true, false));
    let (c, d) = (corner(false, true), corner(true, true));
    [a, b, c, c, b, d]
}

/// Two triangles over all of the frame, in one colour.
fn cover(part: [u32; 4]) -> [OverVertex; 6] {
    let [left, top, width, height] = part.map(|v| v as f32);
    let corner = |x: f32, y: f32| OverVertex {
        pos: [x, y],
        at: [left + width / 2.0, top + height / 2.0],
        part: [left, top, left + width, top + height],
        scale: 1.0,
    };
    let (a, b) = (corner(-1.0, 1.0), corner(1.0, 1.0));
    let (c, d) = (corner(-1.0, -1.0), corner(1.0, -1.0));
    [a, b, c, c, b, d]
}

/// Two triangles with a frame of this size over all of a larger one, with colours in between where the pixels don't meet. From the middles of its outermost
/// pixels on: outside of them there is nothing to go over to.
pub(crate) fn enlarged([width, height]: [u32; 2]) -> [OverVertex; 6] {
    let [width, height] = [width as f32, height as f32];
    let corner = |right: bool, down: bool| OverVertex {
        pos: [
            if right { 1.0 } else { -1.0 },
            if down { -1.0 } else { 1.0 },
        ],
        at: [
            if right { width - 0.5 } else { 0.5 },
            if down { height - 0.5 } else { 0.5 },
        ],
        part: [0.0, 0.0, width, height],
        scale: 1.0,
    };
    let (a, b) = (corner(false, false), corner(true, false));
    let (c, d) = (corner(false, true), corner(true, true));
    [a, b, c, c, b, d]
}

/// The corners of all draws, six for each.
///
/// # Errors
/// [`RenderError::TooLarge`] past [`limits::MAX_OVER_DRAWS`].
pub(crate) fn vertices(
    frame: [u32; 2],
    draws: &[OverDraw<'_>],
) -> Result<Vec<OverVertex>, RenderError> {
    if draws.len() > limits::MAX_OVER_DRAWS {
        return Err(RenderError::TooLarge {
            what: "pictures over the frame",
            count: draws.len(),
            max: limits::MAX_OVER_DRAWS,
        });
    }
    let quads = draws.iter().map(|d| {
        if d.fills {
            cover(d.part)
        } else {
            quad(frame, d.part, d.at, d.room)
        }
    });
    Ok(quads.flatten().collect())
}

/// The pipeline and the corners' buffer, made on first use.
pub(crate) struct OverGpu {
    pipeline: wgpu::RenderPipeline,
    pub buffer: wgpu::Buffer,
    /// In corners.
    capacity: u64,
}

impl OverGpu {
    pub fn new(
        device: &wgpu::Device,
        texture_layout: &wgpu::BindGroupLayout,
        color_format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tmds-render over shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("over.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tmds-render over pipeline layout"),
            bind_group_layouts: &[Some(texture_layout)],
            immediate_size: 0,
        });
        // The colours are multiplied with their alpha already.
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tmds-render over pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_over"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: VERTEX_SIZE,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32],
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_over"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState {
                        color: over,
                        alpha: over,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let capacity = 6 * 8;
        Self {
            pipeline,
            buffer: buffer(device, capacity),
            capacity,
        }
    }

    /// Makes room for so many corners.
    pub fn ensure_capacity(&mut self, device: &wgpu::Device, corners: usize) {
        let corners = corners as u64;
        if corners <= self.capacity {
            return;
        }
        self.capacity = corners.next_power_of_two();
        // Earlier frames that used the old one are submitted.
        std::mem::replace(&mut self.buffer, buffer(device, self.capacity)).destroy();
    }

    /// Draws them one after the other, the last one on top.
    pub fn draw<'a>(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        images: impl Iterator<Item = &'a wgpu::BindGroup>,
    ) {
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        let mut last: Option<*const wgpu::BindGroup> = None;
        for (i, image) in (0u32..).zip(images) {
            // Of a text all letters are in one picture.
            if last.replace(std::ptr::from_ref(image)) != Some(std::ptr::from_ref(image)) {
                pass.set_bind_group(0, image, &[]);
            }
            pass.draw(6 * i..6 * (i + 1), 0..1);
        }
    }
}

fn buffer(device: &wgpu::Device, corners: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("tmds-render over corners"),
        size: corners * VERTEX_SIZE,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn over_shader_parses_and_validates() {
        let src = include_str!("over.wgsl");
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
        assert_eq!(VERTEX_SIZE, 36);
    }

    #[test]
    fn the_screen_fits_into_any_frame() {
        let fit = |frame, room| {
            let f = OverFit::new(frame, room);
            (f.scale, f.left, f.top)
        };
        assert_eq!(fit([256, 192], [0.5, 0.5]), (1.0, 0.0, 0.0));
        assert_eq!(fit([512, 384], [1.0, 0.0]), (2.0, 0.0, 0.0));
        // Wide: the room is at the sides.
        assert_eq!(fit([1920, 960], [0.5, 0.5]), (5.0, 320.0, 0.0));
        assert_eq!(fit([1920, 960], [1.0, 1.0]), (5.0, 640.0, 0.0));
        // A phone: above and below.
        assert_eq!(fit([256, 592], [0.5, 0.25]), (1.0, 0.0, 100.0));
        // Not a whole number of pixels.
        assert_eq!(fit([1600, 480], [0.0, 0.0]).0, 2.5);
    }
}
