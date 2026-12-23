//! The made-up film in a browser, for `tests/browser/run.py`.

#[cfg(target_arch = "wasm32")]
#[path = "made_up/mod.rs"]
mod made_up;

fn main() {}

#[cfg(target_arch = "wasm32")]
mod page {
    use tmds_video::series::Series;
    use tmds_video::web::{Web, Zipped, look, look_at_any_size};
    use tmds_video::{
        Encoder, Film, Moment, Picture, PictureSource, Quality, Ratio, Settings, Turn,
    };
    use wasm_bindgen::prelude::*;
    use web_sys::Blob;

    use super::made_up::{Beeper, GpuPainter, Painter};

    #[wasm_bindgen]
    extern "C" {
        /// The page's: goes on when the browser has done what it had to do.
        #[wasm_bindgen(js_name = tmdsBreath, catch)]
        async fn breath() -> Result<JsValue, JsValue>;
        #[wasm_bindgen(js_namespace = performance, js_name = now)]
        fn now() -> f64;
    }

    enum Any {
        Memory(Painter),
        Gpu(GpuPainter),
    }

    impl PictureSource for Any {
        fn draw(&mut self, n: u64, at: Moment) -> Result<Picture, String> {
            match self {
                Self::Memory(p) => p.draw(n, at),
                Self::Gpu(p) => p.draw(n, at),
            }
        }
    }

    /// `[what the browser offers, the film, seconds it took, its pictures, megabytes of this program's memory]`. `cancel`: gives up after so many pictures; then there is no film.
    #[wasm_bindgen]
    #[allow(clippy::too_many_arguments)]
    pub async fn make(
        width: u32,
        height: u32,
        rate: u32,
        rate_den: u32,
        from: i32,
        to: i32,
        speed: u32,
        speed_den: u32,
        hard: bool,
        beyond: bool,
        gpu: bool,
        zipped: bool,
        cancel: Option<u32>,
    ) -> Result<js_sys::Array, JsValue> {
        let mut s = Settings {
            size: (width, height),
            rate: Ratio::new(rate, rate_den).ok_or("a rate above 0, please")?,
            quality: if hard { Quality::Best } else { Quality::Good },
            from_step: from.into(),
            to_step: to.into(),
            speed: Ratio::new(speed, speed_den).ok_or("a speed above 0, please")?,
            sound: true,
        };
        let choice = if beyond {
            look_at_any_size(&s).await
        } else {
            look(&s).await
        };
        s.sound = zipped || choice.offer.sound;
        let offer = format!("{choice:?}");
        let device = if gpu {
            let g = tmds_render::create_gpu().await;
            let g = g.map_err(|e| e.to_string())?;
            Some((g.device, g.queue))
        } else {
            None
        };
        let start = now();
        let made = if zipped {
            let encoder = Series::new(&s, Zipped::default());
            run(&s, encoder, device, hard, cancel).await?
        } else {
            let encoder = Web::new(&s, &choice).map_err(|e| e.to_string())?;
            run(&s, encoder, device, hard, cancel).await?
        };
        let out = js_sys::Array::new();
        out.push(&offer.into());
        out.push(&made.map_or(JsValue::NULL, Into::into));
        out.push(&((now() - start) / 1000.0).into());
        out.push(&(s.clock().pictures() as f64).into());
        let pages = core::arch::wasm32::memory_size(0);
        out.push(&(pages as f64 / 16.0).into());
        out.push(&s.sound.into());
        Ok(out)
    }

    async fn run<E: Encoder<Made = Blob>>(
        s: &Settings,
        encoder: E,
        device: Option<(wgpu::Device, wgpu::Queue)>,
        hard: bool,
        cancel: Option<u32>,
    ) -> Result<Option<Blob>, JsValue> {
        let painter = if hard {
            Painter::hard_to_pack(s.size)
        } else {
            Painter::new(s.size)
        };
        let pictures = match &device {
            Some((d, q)) => Any::Gpu(GpuPainter::of(d, q, painter)),
            None => Any::Memory(painter),
        };
        let sound = Some(Beeper { clock: s.clock() });
        let film = Film::new(s, pictures, sound, encoder, device);
        let mut film = film.map_err(|e| e.to_string())?;
        loop {
            // As the app would: some thousandths of a second, and then the browser's turn.
            let end = now() + 8.0;
            if cancel.is_some_and(|c| film.progress().pictures >= c.into()) {
                film.cancel().cancel();
            }
            match film.go(&mut || now() < end) {
                Ok(Turn::Done(made)) => return Ok(Some(made)),
                Ok(_) => {}
                Err(tmds_video::Error::Cancelled) if cancel.is_some() => return Ok(None),
                Err(e) => return Err(e.to_string().into()),
            }
            breath().await?;
        }
    }
}
