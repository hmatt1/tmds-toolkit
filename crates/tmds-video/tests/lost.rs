//! The graphics device goes away in the middle of a film. A test of its own, with a device of its own.
#![cfg(not(target_arch = "wasm32"))]

#[path = "../examples/made_up/mod.rs"]
mod made_up;

use std::cell::Cell;
use std::rc::Rc;

use made_up::{Beeper, GpuPainter};
use tmds_video::{
    Encoder, Error, Film, Moment, Picture, PictureSource, Pixels, Quality, Ratio, Settings,
};

/// Loses the device before the tenth picture.
struct Loses(GpuPainter, wgpu::Device);

impl PictureSource for Loses {
    fn draw(&mut self, number: u64, at: Moment) -> Result<Picture, String> {
        if number == 10 {
            self.1.destroy();
        }
        self.0.draw(number, at)
    }
}

/// Counts.
struct Counts {
    pictures: u64,
    ended: bool,
    stopped: Rc<Cell<u32>>,
}

impl Encoder for Counts {
    type Made = u64;

    fn pixels(&self) -> Pixels {
        Pixels::Nv12
    }
    fn wants_picture(&self) -> bool {
        true
    }
    fn wants_sound(&self) -> bool {
        true
    }
    fn picture(&mut self, _: u64, _: &[u8]) -> Result<(), Error> {
        self.pictures += 1;
        Ok(())
    }
    fn sound(&mut self, _: &[[f32; 2]]) -> Result<(), Error> {
        Ok(())
    }
    fn end_of_pictures(&mut self) -> Result<(), Error> {
        self.ended = true;
        Ok(())
    }
    fn end_of_sound(&mut self) -> Result<(), Error> {
        Ok(())
    }
    fn poll(&mut self) -> Result<Option<u64>, Error> {
        Ok(self.ended.then_some(self.pictures))
    }
    fn stop(&mut self) {
        self.stopped.set(self.stopped.get() + 1);
    }
}

#[test]
#[ignore = "needs a GPU"]
fn a_lost_device_ends_the_film_with_a_word() {
    let g = pollster::block_on(tmds_render::create_gpu()).expect("this test needs a GPU");
    // The app has a handler like this as well; without one wgpu panics.
    g.device
        .on_uncaptured_error(std::sync::Arc::new(|_: wgpu::Error| {}));
    let size = (640, 360);
    let s = Settings {
        size,
        rate: Ratio { num: 60, den: 1 },
        quality: Quality::Good,
        from_step: 0,
        to_step: 100,
        speed: Ratio::ONE,
        sound: false,
    };
    let stopped = Rc::new(Cell::new(0));
    let encoder = Counts {
        pictures: 0,
        ended: false,
        stopped: Rc::clone(&stopped),
    };
    let pictures = Loses(GpuPainter::new(&g.device, &g.queue, size), g.device.clone());
    let gpu = Some((g.device, g.queue));
    let film = Film::new(&s, pictures, None::<Beeper>, encoder, gpu);
    let e = film.expect("a film").run().expect_err("the device is gone");
    assert!(matches!(e, Error::Gpu(_)), "{e:?}");
    assert!(e.to_string().starts_with("The graphics card"), "{e}");
    assert_eq!(stopped.get(), 1);
}
