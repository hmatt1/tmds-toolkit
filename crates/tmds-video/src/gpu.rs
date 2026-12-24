//! Reads pictures back from the GPU without waiting for it.
//!
//! The GPU works through its orders by itself, a few pictures behind us. So there are several buffers: while one is being filled, the picture
//! before it is on its way, and the one before that can be read. The colours are worked out on the GPU too ([`crate::colour`]), so that less than half as many
//! bytes come back.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use crate::Error;
use crate::colour::Pixels;

/// Pictures on their way at once.
const SLOTS: usize = 3;

/// What became of a buffer that was to be read: nothing yet, or it can be, or why not.
type Mapped = Arc<Mutex<Option<Result<(), String>>>>;

struct Slot {
    buffer: wgpu::Buffer,
    mapped: Mapped,
}

struct Converter {
    pipeline: wgpu::ComputePipeline,
    /// Where the shader writes. A buffer that we can read cannot be written by a shader.
    result: wgpu::Buffer,
}

/// See the module's text.
pub struct Reader {
    device: wgpu::Device,
    queue: wgpu::Queue,
    size: (u32, u32),
    pixels: Pixels,
    /// Only for [`Pixels::Nv12`].
    converter: Option<Converter>,
    free: Vec<Slot>,
    /// On their way, the oldest first, each with its picture's number.
    coming: VecDeque<(u64, Slot)>,
}

impl Reader {
    /// For pictures of this size, which come back as `pixels`.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: (u32, u32),
        pixels: Pixels,
    ) -> Self {
        let bytes = match pixels {
            Pixels::Rgba => u64::from(row_bytes(size.0)) * u64::from(size.1),
            Pixels::Nv12 => (pixels.bytes(size) as u64).next_multiple_of(4),
        };
        let buffer = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes,
                usage,
                mapped_at_creation: false,
            })
        };
        let converter = (pixels == Pixels::Nv12).then(|| Converter {
            pipeline: pipeline(device),
            result: buffer(
                "tmds-video NV12",
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            ),
        });
        let read = wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST;
        let slot = |_| Slot {
            buffer: buffer("tmds-video readback", read),
            mapped: Mapped::default(),
        };
        Self {
            device: device.clone(),
            queue: queue.clone(),
            size,
            pixels,
            converter,
            free: (0..SLOTS).map(slot).collect(),
            coming: VecDeque::new(),
        }
    }

    /// Whether another picture can be sent.
    #[must_use]
    pub fn has_room(&self) -> bool {
        !self.free.is_empty()
    }

    /// Whether nothing is on its way.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.coming.is_empty()
    }

    /// Orders picture `number` back. What is drawn into the texture after this call does not change it.
    ///
    /// # Errors
    /// [`Error::Source`] if the texture is not as [`crate::Picture::Texture`] says, or there is no room.
    pub fn send(&mut self, number: u64, texture: &wgpu::Texture) -> Result<(), Error> {
        let bad = |what: &str| Err(Error::Source(what.into()));
        if (texture.width(), texture.height()) != self.size {
            return bad("the picture has another size than the video");
        }
        if texture.format() != wgpu::TextureFormat::Rgba8Unorm || texture.sample_count() != 1 {
            return bad("the picture is not a plain Rgba8Unorm texture");
        }
        let usage = match self.pixels {
            Pixels::Rgba => wgpu::TextureUsages::COPY_SRC,
            Pixels::Nv12 => wgpu::TextureUsages::TEXTURE_BINDING,
        };
        if !texture.usage().contains(usage) {
            return bad("the picture's texture cannot be read");
        }
        let Some(slot) = self.free.pop() else {
            return bad("too many pictures at once");
        };
        let label = Some("tmds-video readback");
        let mut orders = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label });
        if let Some(c) = &self.converter {
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label,
                layout: &c.pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: c.result.as_entire_binding(),
                    },
                ],
            });
            {
                let mut pass = orders.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label,
                    timestamp_writes: None,
                });
                pass.set_pipeline(&c.pipeline);
                pass.set_bind_group(0, &group, &[]);
                // 64 words of 4 bytes each.
                pass.dispatch_workgroups((c.result.size() as u32).div_ceil(256), 1, 1);
            }
            orders.copy_buffer_to_buffer(&c.result, 0, &slot.buffer, 0, c.result.size());
        } else {
            let (width, height) = self.size;
            orders.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &slot.buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row_bytes(width)),
                        rows_per_image: Some(height),
                    },
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.queue.submit([orders.finish()]);
        let mapped = Arc::clone(&slot.mapped);
        slot.buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| {
                *mapped.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(r.map_err(|e| e.to_string()));
            });
        self.coming.push_back((number, slot));
        Ok(())
    }

    /// Gives the oldest picture to `take`, with its number, if it has arrived. Whether it had.
    ///
    /// # Errors
    /// [`Error::Gpu`] if the GPU has lost it, or what `take` says.
    pub fn next(
        &mut self,
        take: impl FnOnce(u64, &[u8]) -> Result<(), Error>,
    ) -> Result<bool, Error> {
        // In a browser the page does this by itself.
        #[cfg(not(target_arch = "wasm32"))]
        self.device
            .poll(wgpu::PollType::Poll)
            .map_err(|e| Error::Gpu(e.to_string()))?;
        let Some((number, slot)) = self.coming.front() else {
            return Ok(false);
        };
        let arrived = slot
            .mapped
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        match arrived {
            None => return Ok(false),
            Some(Err(e)) => return Err(Error::Gpu(e)),
            Some(Ok(())) => {}
        }
        {
            let view = slot.buffer.slice(..).get_mapped_range();
            let view = view.map_err(|e| Error::Gpu(e.to_string()))?;
            match self.pixels {
                Pixels::Nv12 => take(*number, &view[..self.pixels.bytes(self.size)])?,
                Pixels::Rgba => {
                    let row = 4 * self.size.0 as usize;
                    let mut whole = Vec::with_capacity(self.pixels.bytes(self.size));
                    for r in view.chunks(row_bytes(self.size.0) as usize) {
                        whole.extend_from_slice(&r[..row]);
                    }
                    take(*number, &whole)?;
                }
            }
        }
        if let Some((_, slot)) = self.coming.pop_front() {
            slot.buffer.unmap();
            self.free.push(slot);
        }
        Ok(true)
    }
}

/// The bytes of a row in a buffer: wgpu wants a multiple of 256.
fn row_bytes(width: u32) -> u32 {
    (4 * width).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
}

fn pipeline(device: &wgpu::Device) -> wgpu::ComputePipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("tmds-video NV12"),
        source: wgpu::ShaderSource::Wgsl(include_str!("nv12.wgsl").into()),
    });
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("tmds-video NV12"),
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    })
}
