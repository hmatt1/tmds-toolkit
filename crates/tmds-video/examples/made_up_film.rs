//! Makes the made-up film with this computer's own encoder and says how fast that was.
//!
//! cargo run -p tmds-video --release --example made_up_film -- film.mp4 [width height rate seconds] [memory] [hard] [silent]
//!
//! `-- look` instead only says whether this computer has an encoder and a GPU, for CI.
//!
//! With `memory` the pictures do not go by way of the GPU. With `hard` they are full of noise and of the best quality, for big files. If the name does not end in .mp4, numbered pictures go into a folder of that name.

#[path = "made_up/mod.rs"]
mod made_up;

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), String> {
    use std::path::Path;
    use tmds_video::Ratio;
    use tmds_video::series::{Folder, Series};

    let words: Vec<String> = std::env::args().skip(1).collect();
    let numbers: Vec<u32> = words.iter().filter_map(|w| w.parse().ok()).collect();
    let (w, h, rate, seconds) = match numbers[..] {
        [w, h, rate, seconds] => (w, h, rate, seconds),
        _ => (1920, 1080, 60, 10),
    };
    if words.first().is_some_and(|w| w == "look") {
        let offer = tmds_video::look(&film_of((640, 360), Ratio { num: 60, den: 1 }, 60));
        println!("encoder: {} {offer:?}", offer.video && offer.sound);
        match pollster::block_on(tmds_render::create_gpu()) {
            Ok(g) => println!("gpu: true {:?}", g.adapter.get_info().name),
            Err(e) => println!("gpu: false {e}"),
        }
        return Ok(());
    }
    let to = Path::new(words.first().ok_or("a name for the film, please")?);
    let rate = Ratio::new(rate, 1).ok_or("a rate above 0, please")?;
    let steps = f64::from(seconds) * tmds_video::UPDATES.as_f64();
    let has = |word: &str| words.iter().any(|w| w == word);
    let (gpu, hard) = (!has("memory"), has("hard"));
    let mut settings = film_of((w, h), rate, steps as i64);
    settings.sound = !has("silent");
    if hard {
        settings.quality = tmds_video::Quality::Best;
    }
    if to.extension().is_some_and(|e| e == "mp4") {
        let offer = tmds_video::look(&settings);
        println!("{offer:?}");
        #[cfg(windows)]
        {
            use tmds_video::media_foundation::MediaFoundation;
            let encoder = MediaFoundation::new(&settings, to, tmds_video::IfThere::Replace)
                .map_err(|e| e.to_string())?;
            let saved = make(&settings, encoder, gpu, hard)?;
            let bytes = std::fs::metadata(&saved.path).map_or(0, |m| m.len());
            println!("{bytes} bytes, about {} expected", settings.about_bytes());
            println!("{}", saved.why.unwrap_or_default());
            return Ok(());
        }
        #[cfg(not(windows))]
        return Err(offer.why.unwrap_or_default());
    }
    let folder = Folder::new(to).map_err(|e| e.to_string())?;
    make(&settings, Series::new(&settings, folder), gpu, hard).map(drop)
}

#[cfg(not(target_arch = "wasm32"))]
fn film_of(size: (u32, u32), rate: tmds_video::Ratio, to_step: i64) -> tmds_video::Settings {
    tmds_video::Settings {
        size,
        rate,
        quality: tmds_video::Quality::Good,
        from_step: 0,
        to_step,
        speed: tmds_video::Ratio::ONE,
        sound: true,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn make<E: tmds_video::Encoder>(
    settings: &tmds_video::Settings,
    encoder: E,
    gpu: bool,
    hard: bool,
) -> Result<E::Made, String> {
    use std::time::{Duration, Instant};
    use tmds_video::{Film, PictureSource, Turn};

    let device = gpu.then(|| pollster::block_on(tmds_render::create_gpu()));
    let device = device.transpose().map_err(|e| e.to_string())?;
    let device = device.map(|g| (g.device, g.queue));
    let painter = if hard {
        made_up::Painter::hard_to_pack(settings.size)
    } else {
        made_up::Painter::new(settings.size)
    };
    let pictures: Box<dyn PictureSource> = match &device {
        Some((d, q)) => Box::new(made_up::GpuPainter::of(d, q, painter)),
        None => Box::new(painter),
    };
    struct Any(Box<dyn PictureSource>);
    impl PictureSource for Any {
        fn draw(&mut self, n: u64, at: tmds_video::Moment) -> Result<tmds_video::Picture, String> {
            self.0.draw(n, at)
        }
    }
    let clock = settings.clock();
    let sound = Some(made_up::Beeper { clock });
    let film = Film::new(settings, Any(pictures), sound, encoder, device);
    let mut film = film.map_err(|e| e.to_string())?;
    let start = Instant::now();
    let mut told = start;
    let made = loop {
        match film.go(&mut || true).map_err(|e| e.to_string())? {
            Turn::Done(made) => break made,
            Turn::Working => {}
            Turn::Waiting => std::thread::sleep(Duration::from_millis(1)),
        }
        if told.elapsed() > Duration::from_secs(10) {
            told = Instant::now();
            println!(
                "{:.0} s: {:?}",
                start.elapsed().as_secs_f64(),
                film.progress()
            );
        }
    };
    let took = start.elapsed().as_secs_f64();
    println!(
        "{} pictures in {took:.2} s, {:.0} a second",
        clock.pictures(),
        clock.pictures() as f64 / took
    );
    Ok(made)
}
