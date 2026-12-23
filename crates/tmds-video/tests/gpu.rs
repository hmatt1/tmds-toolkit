//! Reading back from the GPU: the shader gives the same bytes as `colour.rs`, and pictures come in order although the texture is used again at once.
#![cfg(not(target_arch = "wasm32"))]

#[path = "../../tmds-render/tests/common/mod.rs"]
mod common;
#[path = "../examples/made_up/mod.rs"]
mod made_up;

use made_up::{Beeper, texture, upload};
use tmds_video::colour::to_nv12;
use tmds_video::gpu::Reader;
use tmds_video::{
    Encoder, Error, Film, Moment, Picture, PictureSource, Pixels, Quality, Ratio, Settings,
};

/// Any colours, without a pattern that could hide a mistake.
fn noise((w, h): (u32, u32), mut seed: u32) -> Vec<u8> {
    let next = |_| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    };
    (0..4 * w * h).map(next).collect()
}

/// Sends pictures as fast as there is room for them, always in the same texture.
fn back(g: &common::Gpu, size: (u32, u32), pixels: Pixels, all: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let picture = texture(&g.device, size);
    let mut reader = Reader::new(&g.device, &g.queue, size, pixels);
    let mut got: Vec<Vec<u8>> = Vec::new();
    let mut sent = 0;
    while got.len() < all.len() {
        if sent < all.len() && reader.has_room() {
            upload(&g.queue, &picture, &all[sent]);
            reader.send(sent as u64, &picture).expect("sent");
            sent += 1;
            continue;
        }
        let take = |n, bytes: &[u8]| {
            assert_eq!(n, got.len() as u64);
            got.push(bytes.into());
            Ok(())
        };
        if !reader.next(take).expect("a picture") {
            std::thread::yield_now();
        }
    }
    assert!(reader.is_empty());
    got
}

#[test]
fn the_shader_and_the_processor_give_the_same_bytes() {
    let Some(g) = common::gpu("nv12") else {
        return;
    };
    for size in [(64, 64), (66, 70), (642, 362), (1920, 1080)] {
        let all: Vec<Vec<u8>> = (1..6).map(|n| noise(size, n)).collect();
        for (rgba, got) in all.iter().zip(back(&g, size, Pixels::Nv12, &all)) {
            let mut want = Vec::new();
            assert!(to_nv12(size, rgba, &mut want));
            assert_eq!(want.len(), got.len());
            let off = want.iter().zip(&got).position(|(a, b)| a != b);
            assert_eq!(off, None, "{size:?}");
        }
    }
}

#[test]
fn whole_pictures_come_back_as_they_are() {
    let Some(g) = common::gpu("rgba") else {
        return;
    };
    // 65 x 4 bytes are no multiple of the 256 that a row has in a buffer.
    for size in [(65, 67), (64, 64)] {
        let all: Vec<Vec<u8>> = (1..8).map(|n| noise(size, n)).collect();
        assert!(back(&g, size, Pixels::Rgba, &all) == all, "{size:?}");
    }
}

#[test]
fn another_texture_than_agreed_is_an_error() {
    let Some(g) = common::gpu("wrong textures") else {
        return;
    };
    let mut reader = Reader::new(&g.device, &g.queue, (64, 64), Pixels::Nv12);
    let small = texture(&g.device, (64, 62));
    assert!(matches!(reader.send(0, &small), Err(Error::Source(_))));
    let right = texture(&g.device, (64, 64));
    upload(&g.queue, &right, &noise((64, 64), 1));
    for n in 0..3 {
        reader.send(n, &right).expect("there is room");
    }
    assert!(!reader.has_room());
    assert!(matches!(reader.send(3, &right), Err(Error::Source(_))));
}

/// Every third picture is not on the GPU.
struct Both {
    queue: wgpu::Queue,
    texture: wgpu::Texture,
}

impl PictureSource for Both {
    fn draw(&mut self, number: u64, _: Moment) -> Result<Picture, String> {
        let rgba = noise((64, 64), number as u32);
        if number % 3 == 2 {
            return Ok(Picture::Rgba(rgba));
        }
        upload(&self.queue, &self.texture, &rgba);
        Ok(Picture::Texture(self.texture.clone()))
    }
}

/// Keeps the pictures.
#[derive(Default)]
struct Keeps(Vec<(u64, Vec<u8>)>, bool);

impl Encoder for Keeps {
    type Made = Vec<(u64, Vec<u8>)>;

    fn pixels(&self) -> Pixels {
        Pixels::Nv12
    }
    fn wants_picture(&self) -> bool {
        true
    }
    fn wants_sound(&self) -> bool {
        true
    }
    fn picture(&mut self, number: u64, pixels: &[u8]) -> Result<(), Error> {
        self.0.push((number, pixels.into()));
        Ok(())
    }
    fn sound(&mut self, _: &[[f32; 2]]) -> Result<(), Error> {
        Ok(())
    }
    fn end(&mut self) -> Result<(), Error> {
        self.1 = true;
        Ok(())
    }
    fn poll(&mut self) -> Result<Option<Self::Made>, Error> {
        Ok(self.1.then(|| std::mem::take(&mut self.0)))
    }
    fn stop(&mut self) {}
}

#[test]
fn pictures_from_both_places_stay_in_order() {
    let Some(g) = common::gpu("both places") else {
        return;
    };
    let size = (64, 64);
    let s = Settings {
        size,
        rate: Ratio { num: 60, den: 1 },
        quality: Quality::Good,
        from_step: 0,
        to_step: 50,
        sound: false,
    };
    let pictures = Both {
        queue: g.queue.clone(),
        texture: texture(&g.device, size),
    };
    let gpu = Some((g.device.clone(), g.queue.clone()));
    let film = Film::new(&s, pictures, None::<Beeper>, Keeps::default(), gpu);
    let made = film.expect("a film").run().expect("pictures");
    assert_eq!(made.len() as u64, s.clock().pictures());
    for (want, (n, got)) in (0..).zip(made) {
        assert_eq!(n, want);
        let mut nv12 = Vec::new();
        assert!(to_nv12(size, &noise(size, n as u32), &mut nv12));
        assert!(got == nv12, "picture {n}");
    }
}

/// Without a GPU, as in CI.
#[test]
fn the_shader_is_valid() {
    let module = naga::front::wgsl::parse_str(include_str!("../src/nv12.wgsl"));
    let module = module.expect("the shader can be read");
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .expect("the shader is valid");
}
