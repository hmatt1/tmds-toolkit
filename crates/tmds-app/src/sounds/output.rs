//! Where the mixer's samples go: the sound device.
//!
//! - Windows and macOS: `cpal`. Its thread owns the mixer and is told the steps through a channel, so that a slow picture never holds it up.
//! - Web: the samples of each step are put into an `AudioBuffer` and started exactly where the one before ends. That needs neither a
//!   thread nor `SharedArrayBuffer`, which a page gets only if its server isolates it from others, and GitHub Pages cannot.
//! - Other systems: no sound, and it says so.

use std::sync::Arc;

use tmds_session::heard::Heard;

use super::mixer::Bank;

pub trait Output {
    /// Opens the device, if it is not open yet, and plays with these recordings from now on.
    ///
    /// # Errors
    /// Why there is no sound, for people.
    fn open(&mut self, bank: &Arc<Bank>, volume: f32) -> Result<(), String>;
    fn set_volume(&mut self, volume: f32);
    /// What is heard in the next step of the race.
    fn push(&mut self, step: Vec<Heard>);
    /// Nothing is heard any more, within a step.
    fn silence(&mut self);
    /// What went wrong since the start, once.
    fn take_error(&mut self) -> Option<String>;
    /// Lets go of the device.
    fn close(&mut self);
}

/// This system's. Opens nothing yet.
pub fn output() -> Box<dyn Output> {
    #[cfg(any(windows, target_os = "macos"))]
    return Box::new(native::Native::default());
    #[cfg(target_arch = "wasm32")]
    return Box::new(web::Web::default());
    #[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
    return Box::new(Silent);
}

#[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
struct Silent;

#[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
impl Output for Silent {
    fn open(&mut self, _: &Arc<Bank>, _: f32) -> Result<(), String> {
        Err(
            "The desktop app cannot play sounds on this system. The version in the browser can."
                .into(),
        )
    }
    fn set_volume(&mut self, _: f32) {}
    fn push(&mut self, _: Vec<Heard>) {}
    fn silence(&mut self) {}
    fn take_error(&mut self) -> Option<String> {
        None
    }
    fn close(&mut self) {}
}

#[cfg(any(windows, target_os = "macos"))]
mod native {
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::sync::{Arc, Mutex, PoisonError};

    use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
    use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig};
    use tmds_session::heard::Heard;

    use super::Output;
    use crate::sounds::feed::Feed;
    use crate::sounds::mixer::{Bank, Mixer};

    enum Word {
        Step(Vec<Heard>),
        Silence,
        Volume(f32),
    }

    struct Open {
        /// Dropped, it closes the device.
        _stream: cpal::Stream,
        to: Sender<Word>,
        bank: Arc<Bank>,
        error: Arc<Mutex<Option<String>>>,
    }

    #[derive(Default)]
    pub struct Native(Option<Open>);

    impl Native {
        fn tell(&self, w: Word) {
            if let Some(o) = &self.0 {
                // A thread that is gone has left its reason in `error`.
                let _ = o.to.send(w);
            }
        }
    }

    impl Output for Native {
        fn open(&mut self, bank: &Arc<Bank>, volume: f32) -> Result<(), String> {
            if self.0.as_ref().is_some_and(|o| Arc::ptr_eq(&o.bank, bank)) {
                return Ok(());
            }
            self.0 = None;
            let device = cpal::default_host().default_output_device();
            let device = device.ok_or("No sound device was found. Everything else works.")?;
            let say = |e: cpal::Error| format!("The sound device could not be used: {e}");
            let config = device.default_output_config().map_err(say)?;
            let format = config.sample_format();
            let config = StreamConfig::from(config);
            let (to, from) = channel();
            let mixer = Mixer::new(Arc::clone(bank), f64::from(config.sample_rate), volume);
            let feed = Feed::new(mixer);
            let error = Arc::new(Mutex::new(None));
            let e = Arc::clone(&error);
            let stream = match format {
                SampleFormat::F32 => start::<f32>(&device, config, feed, from, e),
                SampleFormat::I16 => start::<i16>(&device, config, feed, from, e),
                SampleFormat::I32 => start::<i32>(&device, config, feed, from, e),
                other => {
                    return Err(format!(
                        "The sound device wants a format this app does not have ({other})."
                    ));
                }
            };
            let stream = stream.map_err(say)?;
            stream.play().map_err(say)?;
            self.0 = Some(Open {
                _stream: stream,
                to,
                bank: Arc::clone(bank),
                error,
            });
            Ok(())
        }

        fn set_volume(&mut self, volume: f32) {
            self.tell(Word::Volume(volume));
        }

        fn push(&mut self, step: Vec<Heard>) {
            self.tell(Word::Step(step));
        }

        fn silence(&mut self) {
            self.tell(Word::Silence);
        }

        fn take_error(&mut self) -> Option<String> {
            let o = self.0.as_ref()?;
            let error = o
                .error
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if error.is_some() {
                self.0 = None;
            }
            error
        }

        fn close(&mut self) {
            self.0 = None;
        }
    }

    fn start<T: SizedSample + FromSample<f32>>(
        device: &cpal::Device,
        config: StreamConfig,
        mut feed: Feed,
        from: Receiver<Word>,
        error: Arc<Mutex<Option<String>>>,
    ) -> Result<cpal::Stream, cpal::Error> {
        let channels = usize::from(config.channels).max(1);
        device.build_output_stream(
            config,
            move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
                while let Ok(w) = from.try_recv() {
                    match w {
                        Word::Step(s) => feed.push(s),
                        Word::Silence => feed.silence(),
                        Word::Volume(v) => feed.set_volume(v),
                    }
                }
                for frame in out.chunks_mut(channels) {
                    let [l, r] = feed.next();
                    match frame {
                        [one] => *one = T::from_sample((l + r) / 2.0),
                        [left, right, others @ ..] => {
                            *left = T::from_sample(l);
                            *right = T::from_sample(r);
                            others.fill(T::from_sample(0.0));
                        }
                        [] => {}
                    }
                }
            },
            move |e: cpal::Error| {
                // The others are only told: the sound goes on.
                let goes_on = matches!(
                    e.kind(),
                    ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied
                );
                if !goes_on && let Ok(mut slot) = error.lock() {
                    *slot = Some(format!("The sound stopped: {e}"));
                }
            },
            None,
        )
    }
}

/// When the samples of the next step are to begin, on a clock that only tells the time (seconds).
#[cfg(any(test, target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Ahead {
    /// Where the last step ends; `None` before the first one and after silence.
    end: Option<f64>,
}

#[cfg(any(test, target_arch = "wasm32"))]
impl Ahead {
    /// So far ahead the first step is put: pictures may come late by as much.
    const DELAY_S: f64 = 0.08;
    /// Farther ahead than this the sound would lag behind the picture.
    const MOST_S: f64 = 0.25;

    /// Where a step of this length begins; `None` if it is to be left out because too many wait already.
    fn place(&mut self, now: f64, seconds: f64) -> Option<f64> {
        let begin = match self.end {
            // Late: there was a gap already, so there is a new beginning.
            Some(end) if end > now => end,
            _ => now + Self::DELAY_S,
        };
        if begin - now > Self::MOST_S {
            return None;
        }
        self.end = Some(begin + seconds);
        Some(begin)
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::sync::Arc;

    use tmds_session::heard::Heard;
    use wasm_bindgen::JsValue;
    use wasm_bindgen_futures::JsFuture;
    use web_sys::js_sys::Promise;
    use web_sys::{AudioBufferSourceNode, AudioContext};

    use super::{Ahead, Output};
    use crate::sounds::mixer::{Bank, Mixer};

    struct Open {
        context: AudioContext,
        bank: Arc<Bank>,
        mixer: Mixer,
        ahead: Ahead,
        /// What was started, with its end.
        started: Vec<(AudioBufferSourceNode, f64)>,
    }

    #[derive(Default)]
    pub struct Web {
        open: Option<Open>,
        error: Option<String>,
    }

    /// Waits for a promise nobody needs the answer of, or the browser would report its failure as unhandled.
    fn forget(promise: Result<Promise, JsValue>) {
        if let Ok(p) = promise {
            wasm_bindgen_futures::spawn_local(async move {
                let _ = JsFuture::from(p).await;
            });
        }
    }

    fn say(e: &JsValue) -> String {
        let e = e.as_string().unwrap_or_else(|| format!("{e:?}"));
        format!("The browser cannot play this sound: {e}")
    }

    impl Open {
        fn step(&mut self, step: &[Heard]) -> Result<(), JsValue> {
            let now = self.context.current_time();
            self.started.retain(|(_, end)| *end > now);
            let mut both = Vec::new();
            self.mixer.step(step, &mut both);
            let rate = self.context.sample_rate();
            let frames = both.len() / 2;
            let Some(begin) = self.ahead.place(now, frames as f64 / f64::from(rate)) else {
                return Ok(());
            };
            let buffer = self.context.create_buffer(2, frames as u32, rate)?;
            for side in 0..2 {
                let one: Vec<f32> = both.iter().skip(side).step_by(2).copied().collect();
                buffer.copy_to_channel(&one, side as i32)?;
            }
            let node = self.context.create_buffer_source()?;
            node.set_buffer(Some(&buffer));
            node.connect_with_audio_node(&self.context.destination())?;
            node.start_with_when(begin)?;
            self.started
                .push((node, begin + frames as f64 / f64::from(rate)));
            Ok(())
        }

        fn silence(&mut self) {
            for (node, _) in self.started.drain(..) {
                #[allow(deprecated)]
                let _ = node.stop();
                let _ = node.disconnect();
            }
            self.ahead = Ahead::default();
            // Its voices fade out in a step that nobody hears.
            self.mixer.step(&[], &mut Vec::new());
        }
    }

    impl Output for Web {
        fn open(&mut self, bank: &Arc<Bank>, volume: f32) -> Result<(), String> {
            if let Some(o) = &mut self.open {
                if !Arc::ptr_eq(&o.bank, bank) {
                    o.silence();
                    o.bank = Arc::clone(bank);
                    let rate = f64::from(o.context.sample_rate());
                    o.mixer = Mixer::new(Arc::clone(bank), rate, volume);
                }
                return Ok(());
            }
            let context = AudioContext::new().map_err(|e| say(&e))?;
            // It sleeps until a click allows it, and one has switched the sound on.
            forget(context.resume());
            let rate = f64::from(context.sample_rate());
            self.open = Some(Open {
                context,
                bank: Arc::clone(bank),
                mixer: Mixer::new(Arc::clone(bank), rate, volume),
                ahead: Ahead::default(),
                started: Vec::new(),
            });
            Ok(())
        }

        fn set_volume(&mut self, volume: f32) {
            if let Some(o) = &mut self.open {
                o.mixer.set_volume(volume);
            }
        }

        fn push(&mut self, step: Vec<Heard>) {
            if let Some(o) = &mut self.open
                && let Err(e) = o.step(&step)
            {
                self.error = Some(say(&e));
            }
        }

        fn silence(&mut self) {
            if let Some(o) = &mut self.open {
                o.silence();
            }
        }

        fn take_error(&mut self) -> Option<String> {
            self.error.take()
        }

        fn close(&mut self) {
            if let Some(mut o) = self.open.take() {
                o.silence();
                forget(o.context.close());
            }
        }
    }

    impl Drop for Web {
        fn drop(&mut self) {
            self.close();
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    /// What a made-up device was told. No test makes a sound.
    #[derive(Default)]
    pub struct Told {
        pub opened: usize,
        pub steps: Vec<Vec<Heard>>,
        pub silences: usize,
        pub volume: f32,
        pub is_open: bool,
        /// Why it cannot be opened.
        pub fault: Option<String>,
        /// What goes wrong while it plays.
        pub error: Option<String>,
    }

    pub struct Fake(pub Rc<RefCell<Told>>);

    impl Output for Fake {
        fn open(&mut self, _: &Arc<Bank>, volume: f32) -> Result<(), String> {
            let mut t = self.0.borrow_mut();
            if let Some(e) = &t.fault {
                return Err(e.clone());
            }
            t.opened += usize::from(!t.is_open);
            (t.is_open, t.volume) = (true, volume);
            Ok(())
        }
        fn set_volume(&mut self, volume: f32) {
            self.0.borrow_mut().volume = volume;
        }
        fn push(&mut self, step: Vec<Heard>) {
            self.0.borrow_mut().steps.push(step);
        }
        fn silence(&mut self) {
            self.0.borrow_mut().silences += 1;
        }
        fn take_error(&mut self) -> Option<String> {
            self.0.borrow_mut().error.take()
        }
        fn close(&mut self) {
            self.0.borrow_mut().is_open = false;
        }
    }

    #[test]
    fn steps_are_put_end_to_end() {
        let step = 512.0 / 30_631.0;
        let mut a = Ahead::default();
        assert_eq!(a.place(5.0, step), Some(5.0 + Ahead::DELAY_S));
        let mut now = 5.0;
        for i in 1..200 {
            // Pictures come unevenly, but never later than the delay.
            now = 5.0 + step * f64::from(i) + if i % 3 == 0 { 0.02 } else { 0.0 };
            let want = 5.0 + Ahead::DELAY_S + step * f64::from(i);
            let begin = a.place(now, step).expect("there is room");
            assert!((begin - want).abs() < 1e-9, "no gap at {i}");
        }
        // After a pause there is a new beginning.
        let late = now + 1.0;
        assert_eq!(a.place(late, step), Some(late + Ahead::DELAY_S));
        // Too many at once: some are left out.
        let placed = (0..100).filter(|_| a.place(late, step).is_some()).count();
        assert!((5..15).contains(&placed), "{placed}");
    }

    /// The real device, with nothing to be heard: no recordings, and volume 0.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    #[ignore = "opens the sound device (plays silence)"]
    fn silence_goes_to_the_real_device() {
        let mut o = output();
        let bank = Arc::new(Bank::default());
        if let Err(e) = o.open(&bank, 0.0) {
            println!("SKIPPED, no sound device: {e}");
            assert!(e.contains("sound device"), "{e}");
            return;
        }
        for _ in 0..30 {
            o.push(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        assert_eq!(o.take_error(), None);
        o.silence();
        assert_eq!(o.open(&bank, 0.0), Ok(()), "it is open already");
        o.close();
        assert_eq!(o.open(&bank, 0.0), Ok(()), "and again");
        o.close();
    }
}
