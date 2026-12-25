//! A made-up film, whose pictures and sound say themselves which they are: used by the examples and the tests.
//!
//! From the top: the picture's number as 24 black and white fields; eight colours; a pattern that moves; a strip that is white for 6 steps from every 60th
//! step on. At the beginning of those steps there is a short beep.

// Not every user needs all of it.
#![allow(dead_code)]

use tmds_video::{Clock, Filled, Moment, Picture, PictureSource, SoundSource};

/// Every so many steps there is a beep and a flash.
pub const EVERY: i64 = 60;
/// How many steps the strip stays white.
pub const FLASH: i64 = 6;
pub const BITS: usize = 24;
pub const COLOURS: [[u8; 3]; 8] = [
    [255, 0, 0],
    [0, 255, 0],
    [0, 0, 255],
    [255, 255, 255],
    [0, 0, 0],
    [128, 128, 128],
    [230, 140, 30],
    [40, 90, 160],
];

pub fn flashes(at: Moment) -> bool {
    at.step.rem_euclid(EVERY) < FLASH
}

/// Picture `n` in memory.
pub fn paint((w, h): (u32, u32), n: u64, at: Moment) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let row = |of: &dyn Fn(usize) -> [u8; 3]| -> Vec<u8> {
        let all = (0..w).flat_map(|x| {
            let [r, g, b] = of(x);
            [r, g, b, 255]
        });
        all.collect()
    };
    let number = row(&|x| [if n >> (x * BITS / w) & 1 == 1 { 255 } else { 0 }; 3]);
    let colours = row(&|x| COLOURS[x * 8 / w]);
    let strip = row(&|_| [if flashes(at) { 255 } else { 0 }; 3]);
    let shift = n as usize * 5;
    // Longer than a row by one round of the pattern, so that each row is a piece of it.
    let wave: Vec<u8> = (0..w + 256)
        .flat_map(|x| {
            let v = (x + shift) % 256;
            [v as u8, 255 - v as u8, if v < 128 { 200 } else { 60 }, 255]
        })
        .collect();
    let mut out = Vec::with_capacity(4 * w * h);
    for y in 0..h {
        match y * 8 / h {
            0 | 1 => out.extend(&number),
            2 | 3 => out.extend(&colours),
            7 => out.extend(&strip),
            _ => out.extend(&wave[4 * (y % 256)..][..4 * w]),
        }
    }
    out
}

/// Sample `i` of a beep, from its beginning: a tone that rises, so that it fits onto itself in one place only.
pub fn beep(i: u64) -> f32 {
    const LONG: f32 = 2400.0;
    let i = i as f32;
    if i >= LONG {
        return 0.0;
    }
    let turn = std::f32::consts::TAU;
    let seconds = i / 48_000.0;
    let fade = (i / 48.0).min(1.0) * ((LONG - i) / 480.0).min(1.0);
    0.5 * fade * (turn * (900.0 * seconds + 30_000.0 * seconds * seconds)).sin()
}

/// The pictures, from memory.
pub struct Painter {
    pub size: (u32, u32),
    /// Rows of rustle in place of the pattern: nobody can pack it, so films get as big as they may.
    rustle: Vec<u8>,
}

/// How many rows more of rustle there are than a picture has, so that each has others.
const SPARE: usize = 64;

impl Painter {
    pub fn new(size: (u32, u32)) -> Self {
        let rustle = Vec::new();
        Self { size, rustle }
    }

    pub fn hard_to_pack(size: (u32, u32)) -> Self {
        let mut seed = 1_u32;
        let next = |_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        let bytes = 4 * size.0 as usize * (size.1 as usize + SPARE);
        let rustle = (0..bytes).map(next).collect();
        Self { size, rustle }
    }

    fn paint(&self, number: u64, at: Moment) -> Vec<u8> {
        let mut all = paint(self.size, number, at);
        if !self.rustle.is_empty() {
            let (row, h) = (4 * self.size.0 as usize, self.size.1 as usize);
            let (from, to) = ((h / 2 + 1) * row, h * 7 / 8 * row);
            let shift = (number as usize * 29 % SPARE) * row;
            all[from..to].copy_from_slice(&self.rustle[shift..][..to - from]);
        }
        all
    }
}

impl PictureSource for Painter {
    fn draw(&mut self, number: u64, at: Moment) -> Result<Picture, String> {
        Ok(Picture::Rgba(self.paint(number, at)))
    }
}

/// The same pictures on the GPU, always in the same texture, as the app draws them.
pub struct GpuPainter {
    queue: wgpu::Queue,
    texture: wgpu::Texture,
    painter: Painter,
}

impl GpuPainter {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, size: (u32, u32)) -> Self {
        Self::of(device, queue, Painter::new(size))
    }

    pub fn of(device: &wgpu::Device, queue: &wgpu::Queue, painter: Painter) -> Self {
        Self {
            queue: queue.clone(),
            texture: texture(device, painter.size),
            painter,
        }
    }
}

pub fn texture(device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("made-up picture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

pub fn upload(queue: &wgpu::Queue, texture: &wgpu::Texture, rgba: &[u8]) {
    let layout = wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(4 * texture.width()),
        rows_per_image: None,
    };
    queue.write_texture(texture.as_image_copy(), rgba, layout, texture.size());
}

impl PictureSource for GpuPainter {
    fn draw(&mut self, number: u64, at: Moment) -> Result<Picture, String> {
        upload(&self.queue, &self.texture, &self.painter.paint(number, at));
        Ok(Picture::Texture(self.texture.clone()))
    }
}

/// The beeps. The right side is half as loud.
pub struct Beeper {
    pub clock: Clock,
}

impl SoundSource for Beeper {
    fn fill(&mut self, first: u64, out: &mut [[f32; 2]]) -> Result<Filled, String> {
        for (k, o) in (first..).zip(out) {
            let step = self.clock.sample(k).step;
            let begin = step - step.rem_euclid(EVERY);
            // One that began before the film is not heard: it would be cut.
            let v = if begin < self.clock.picture(0).step {
                0.0
            } else {
                beep(k - self.clock.first_sample_of(begin))
            };
            *o = [v, v / 2.0];
        }
        Ok(Filled::Yes)
    }
}
