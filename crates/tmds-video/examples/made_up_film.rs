//! Makes the made-up film with this computer's own encoder and says how fast that was.
//!
//! cargo run -p tmds-video --release --example made_up_film -- film.mp4 [width height rate seconds] [memory]
//!
//! With `memory` the pictures do not go by way of the GPU. If the name does not end in .mp4, numbered pictures go into a folder of that name.

#[path = "made_up/mod.rs"]
mod made_up;

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), String> {
    use std::path::Path;
    use tmds_video::series::{Folder, Series};
    use tmds_video::{Quality, Ratio, Settings};

    let words: Vec<String> = std::env::args().skip(1).collect();
    let numbers: Vec<u32> = words.iter().filter_map(|w| w.parse().ok()).collect();
    let (w, h, rate, seconds) = match numbers[..] {
        [w, h, rate, seconds] => (w, h, rate, seconds),
        _ => (1920, 1080, 60, 10),
    };
    let to = Path::new(words.first().ok_or("a name for the film, please")?);
    let settings = Settings {
        size: (w, h),
        rate: Ratio::new(rate, 1).ok_or("a rate above 0, please")?,
        quality: Quality::Good,
        from_step: 0,
        to_step: (f64::from(seconds) * tmds_video::UPDATES.as_f64()) as i64,
        sound: true,
    };
    let gpu = words.last().is_none_or(|w| w != "memory");
    if to.extension().is_some_and(|e| e == "mp4") {
        let offer = tmds_video::look(&settings);
        println!("{offer:?}");
        #[cfg(windows)]
        {
            use tmds_video::media_foundation::MediaFoundation;
            let encoder = MediaFoundation::new(&settings, to, true).map_err(|e| e.to_string())?;
            return make(&settings, encoder, gpu);
        }
        #[cfg(not(windows))]
        return Err(offer.why.unwrap_or_default());
    }
    let folder = Folder::new(to).map_err(|e| e.to_string())?;
    make(&settings, Series::new(&settings, folder), gpu)
}

#[cfg(not(target_arch = "wasm32"))]
fn make<E: tmds_video::Encoder<Made = std::path::PathBuf>>(
    settings: &tmds_video::Settings,
    encoder: E,
    gpu: bool,
) -> Result<(), String> {
    use tmds_video::{Film, PictureSource};

    let device = gpu.then(|| pollster::block_on(tmds_render::create_gpu()));
    let device = device.transpose().map_err(|e| e.to_string())?;
    let device = device.map(|g| (g.device, g.queue));
    let pictures: Box<dyn PictureSource> = match &device {
        Some((d, q)) => Box::new(made_up::GpuPainter::new(d, q, settings.size)),
        None => Box::new(made_up::Painter {
            size: settings.size,
        }),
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
    let start = std::time::Instant::now();
    let made = film.and_then(|mut f| f.run()).map_err(|e| e.to_string())?;
    let took = start.elapsed().as_secs_f64();
    println!(
        "{} pictures in {took:.2} s, {:.0} a second",
        clock.pictures(),
        clock.pictures() as f64 / took
    );
    if let Ok(m) = std::fs::metadata(&made)
        && m.is_file()
    {
        println!(
            "{} bytes, about {} expected",
            m.len(),
            settings.about_bytes()
        );
    }
    Ok(())
}
