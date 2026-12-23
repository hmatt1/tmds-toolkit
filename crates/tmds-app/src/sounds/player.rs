//! Playing one recording at a time.
//!
//! - Web: the browser's Web Audio. The context is made by the first click on a play button and closed when the view is
//!   left; the browser fits the recording's rate to its own.
//! - Windows and macOS: `cpal` on the default device, which is opened to play and let go of afterwards. [`Voice`] fits the
//!   recording to the device's rate.
//! - Other systems: no sound, said so ([`Player::play`] fails). On Linux `cpal` would need the ALSA development files for
//!   every build of this app.
//!
//! Nothing here makes a sound before [`Player::play`], and without a sound device only that fails.

use std::sync::Arc;

/// A recording to play.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    /// −1 to 1.
    pub samples: Vec<f32>,
    pub rate_hz: f64,
    /// Where it goes on after its end when it repeats.
    pub loop_start: usize,
}

impl Clip {
    pub fn new(samples: &[i16], rate_hz: f64, loop_start: usize) -> Self {
        Self {
            samples: samples.iter().map(|s| f32::from(*s) / 32768.0).collect(),
            rate_hz,
            loop_start: loop_start.min(samples.len().saturating_sub(1)),
        }
    }
}

pub trait Player {
    /// Stops what is playing and plays `clip`, over and over if `repeat`.
    ///
    /// # Errors
    /// Why there is no sound, for people.
    fn play(&mut self, clip: Arc<Clip>, repeat: bool) -> Result<(), String>;
    /// Whether what is playing goes on after its end.
    fn set_repeat(&mut self, repeat: bool);
    fn stop(&mut self);
    /// The sample that is playing, `None` when it has ended or was stopped.
    fn position(&mut self) -> Option<f64>;
    /// What went wrong since the start, once.
    fn take_error(&mut self) -> Option<String>;
    /// Nothing will be played for a while: lets go of the sound device.
    fn release(&mut self);
}

/// How long the device stays open after a recording's end: what was handed to it last is still on its way to the
/// loudspeaker.
#[cfg(any(test, windows, target_os = "macos", target_arch = "wasm32"))]
const TAIL_S: f64 = 0.25;

/// This system's player. Opens nothing yet.
pub fn player() -> Box<dyn Player> {
    #[cfg(any(windows, target_os = "macos"))]
    return Box::new(native::Native::default());
    #[cfg(target_arch = "wasm32")]
    return Box::new(web::Web::default());
    #[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
    return Box::new(Silent);
}

/// For systems without a way to play.
#[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
struct Silent;

#[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
impl Player for Silent {
    fn play(&mut self, _clip: Arc<Clip>, _repeat: bool) -> Result<(), String> {
        Err(
            "The desktop app cannot play sounds on this system. The version in the browser can, and you can save \
             the sound as a file."
                .to_owned(),
        )
    }
    fn set_repeat(&mut self, _repeat: bool) {}
    fn stop(&mut self) {}
    fn position(&mut self) -> Option<f64> {
        None
    }
    fn take_error(&mut self) -> Option<String> {
        None
    }
    fn release(&mut self) {}
}

/// Reads a clip at another rate, with straight lines between its samples.
#[cfg(any(test, windows, target_os = "macos"))]
struct Voice {
    clip: Arc<Clip>,
    /// In samples of the clip.
    at: f64,
    /// Samples of the clip per sample of the device.
    step: f64,
}

#[cfg(any(test, windows, target_os = "macos"))]
impl Voice {
    fn new(clip: Arc<Clip>, device_hz: f64) -> Self {
        let step = clip.rate_hz / device_hz;
        Self {
            // A rate that makes no sense plays nothing rather than forever.
            at: if step.is_finite() && step > 0.0 {
                0.0
            } else {
                clip.samples.len() as f64
            },
            step,
            clip,
        }
    }

    /// The next sample for the device, `None` after the end.
    fn next(&mut self, repeat: bool) -> Option<f32> {
        let samples = &self.clip.samples;
        let len = samples.len() as f64;
        if self.at >= len {
            if !repeat || samples.is_empty() {
                return None;
            }
            let start = self.clip.loop_start as f64;
            self.at = start + (self.at - start) % (len - start);
        }
        let i = self.at as usize;
        let here = samples.get(i).copied().unwrap_or(0.0);
        // After the last one comes the first of the next round, or nothing.
        let after = match samples.get(i + 1) {
            Some(s) => *s,
            None if repeat => samples.get(self.clip.loop_start).copied().unwrap_or(0.0),
            None => 0.0,
        };
        let part = self.at.fract() as f32;
        self.at += self.step;
        Some(here + (after - here) * part)
    }
}

#[cfg(any(windows, target_os = "macos"))]
mod native {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
    use std::sync::{Arc, Mutex};

    use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
    use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig};

    use super::{Clip, Player, TAIL_S, Voice};

    /// Between the window and the sound thread.
    #[derive(Default)]
    struct Shared {
        /// The bits of an `f64`.
        at: AtomicU64,
        repeat: AtomicBool,
        ended: AtomicBool,
        error: Mutex<Option<String>>,
    }

    #[derive(Default)]
    pub struct Native {
        playing: Option<(cpal::Stream, Arc<Shared>)>,
        error: Option<String>,
    }

    impl Player for Native {
        fn play(&mut self, clip: Arc<Clip>, repeat: bool) -> Result<(), String> {
            self.stop();
            self.error = None;
            let device = cpal::default_host().default_output_device();
            let device = device.ok_or(
                "No sound device was found. Everything else works, and you can save the sound as a file.",
            )?;
            let say = |e: cpal::Error| format!("The sound device could not be used: {e}");
            let config = device.default_output_config().map_err(say)?;
            let format = config.sample_format();
            let shared = Arc::new(Shared::default());
            shared.repeat.store(repeat, Relaxed);
            let config = StreamConfig::from(config);
            let s = Arc::clone(&shared);
            let stream = match format {
                SampleFormat::F32 => open::<f32>(&device, config, clip, s),
                SampleFormat::I16 => open::<i16>(&device, config, clip, s),
                SampleFormat::I32 => open::<i32>(&device, config, clip, s),
                other => {
                    return Err(format!(
                        "The sound device wants a format this app does not have ({other})."
                    ));
                }
            };
            let stream = stream.map_err(say)?;
            stream.play().map_err(say)?;
            self.playing = Some((stream, shared));
            Ok(())
        }

        fn set_repeat(&mut self, repeat: bool) {
            if let Some((_, s)) = &self.playing {
                s.repeat.store(repeat, Relaxed);
            }
        }

        fn stop(&mut self) {
            self.playing = None;
        }

        fn position(&mut self) -> Option<f64> {
            let (_, s) = self.playing.as_ref()?;
            let failed = s.error.lock().ok().and_then(|mut e| e.take());
            if failed.is_some() || s.ended.load(Relaxed) {
                self.error = failed;
                self.playing = None;
                return None;
            }
            Some(f64::from_bits(s.at.load(Relaxed)))
        }

        fn take_error(&mut self) -> Option<String> {
            self.error.take()
        }

        fn release(&mut self) {
            self.stop();
        }
    }

    fn open<T: SizedSample + FromSample<f32>>(
        device: &cpal::Device,
        config: StreamConfig,
        clip: Arc<Clip>,
        shared: Arc<Shared>,
    ) -> Result<cpal::Stream, cpal::Error> {
        let rate = f64::from(config.sample_rate);
        let channels = usize::from(config.channels).max(1);
        let mut voice = Voice::new(clip, rate);
        let mut tail = (rate * TAIL_S) as usize;
        let errors = Arc::clone(&shared);
        device.build_output_stream(
            config,
            move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
                let repeat = shared.repeat.load(Relaxed);
                for frame in out.chunks_mut(channels) {
                    let sample = voice.next(repeat).unwrap_or_else(|| {
                        tail = tail.saturating_sub(1);
                        0.0
                    });
                    frame.fill(T::from_sample(sample));
                }
                shared.at.store(voice.at.to_bits(), Relaxed);
                if tail == 0 {
                    shared.ended.store(true, Relaxed);
                }
            },
            move |e: cpal::Error| {
                // The others are only told: the sound goes on.
                let goes_on = matches!(
                    e.kind(),
                    ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied
                );
                if !goes_on && let Ok(mut slot) = errors.error.lock() {
                    *slot = Some(format!("The sound stopped: {e}"));
                }
            },
            None,
        )
    }
}

/// Where a recording is after some time, for a player that only tells the time.
#[cfg(any(test, target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Clock {
    /// When its first sample was, in seconds.
    started: f64,
    len: f64,
    loop_start: f64,
    rate_hz: f64,
    repeat: bool,
}

#[cfg(any(test, target_arch = "wasm32"))]
impl Clock {
    fn new(clip: &Clip, repeat: bool, now: f64) -> Self {
        Self {
            started: now,
            len: clip.samples.len() as f64,
            loop_start: clip.loop_start as f64,
            rate_hz: clip.rate_hz,
            repeat,
        }
    }

    /// In samples; `None` after the end.
    fn at(&self, now: f64) -> Option<f64> {
        let at = ((now - self.started) * self.rate_hz).max(0.0);
        if at < self.len {
            Some(at)
        } else if self.repeat && self.len > self.loop_start {
            Some(self.loop_start + (at - self.loop_start) % (self.len - self.loop_start))
        } else {
            None
        }
    }

    /// The same for as long as the device must run: at the end for [`TAIL_S`] more.
    fn at_or_tail(&self, now: f64) -> Option<f64> {
        let over = now - self.started - self.len / self.rate_hz;
        self.at(now).or((over < TAIL_S).then_some(self.len))
    }

    /// Changes whether it repeats, from where it is now. One that has ended stays so.
    fn set_repeat(&mut self, repeat: bool, now: f64) {
        if let Some(at) = self.at(now) {
            self.started = now - at / self.rate_hz;
            self.repeat = repeat;
        }
    }
}

/// Tells a browser that has not allowed sound yet from one that took it away, as for a phone call.
#[cfg(any(test, target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Watch {
    /// Seconds since the click at which it last ran.
    ran_at: f64,
    /// Whether anything of the sound was heard.
    heard: bool,
}

#[cfg(any(test, target_arch = "wasm32"))]
impl Watch {
    /// How long a browser may take to start.
    const PATIENCE_S: f64 = 2.5;
    /// How long a pause may be that nobody needs to hear of.
    const PAUSE_S: f64 = 0.5;
    /// Falling asleep after the last sound, it may still say that it runs; it does not play that long then.
    const PLAYED_S: f64 = 0.1;

    /// `running`: what the browser says, `played`: seconds of the sound, `since`: seconds since the click. What to say if it
    /// is no use to wait any longer.
    fn look(&mut self, running: bool, played: f64, since: f64) -> Option<&'static str> {
        if running {
            self.ran_at = since;
            self.heard |= played > Self::PLAYED_S;
            return None;
        }
        let silent = since - self.ran_at;
        if self.heard {
            (silent > Self::PAUSE_S).then_some("The sound was interrupted.")
        } else {
            (silent > Self::PATIENCE_S)
                .then_some("The browser has not allowed sound yet. Press Play again.")
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Arc;

    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast as _, JsValue};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::js_sys::Promise;
    use web_sys::{AudioBufferSourceNode, AudioContext, AudioContextState, Document};
    use web_time::Instant;

    use super::{Clip, Clock, Player, Watch};

    struct Playing {
        node: AudioBufferSourceNode,
        clock: Clock,
        watch: Watch,
        clicked: Instant,
    }

    /// What the page's own listener can stop, too: in a hidden tab the app draws no frames.
    #[derive(Default)]
    struct State {
        context: Option<AudioContext>,
        playing: Option<Playing>,
    }

    #[derive(Default)]
    pub struct Web {
        state: Rc<RefCell<State>>,
        /// There while there is a context.
        when_hidden: Option<WhenHidden>,
        error: Option<String>,
    }

    /// Stops the sound when the tab is hidden. Dropped, it leaves nothing at the page.
    struct WhenHidden {
        document: Document,
        listener: Closure<dyn FnMut()>,
    }

    const EVENT: &str = "visibilitychange";

    impl WhenHidden {
        fn new(state: &Rc<RefCell<State>>) -> Option<Self> {
            let document = web_sys::window()?.document()?;
            let (page, state) = (document.clone(), Rc::downgrade(state));
            let listener = Closure::<dyn FnMut()>::new(move || {
                if page.hidden()
                    && let Some(state) = state.upgrade()
                    && let Ok(mut state) = state.try_borrow_mut()
                {
                    state.stop();
                }
            });
            let f = listener.as_ref().unchecked_ref();
            document.add_event_listener_with_callback(EVENT, f).ok()?;
            Some(Self { document, listener })
        }
    }

    impl Drop for WhenHidden {
        fn drop(&mut self) {
            let f = self.listener.as_ref().unchecked_ref();
            let _ = self.document.remove_event_listener_with_callback(EVENT, f);
        }
    }

    /// Waits for a promise nobody needs the answer of, or the browser would report its failure as unhandled.
    fn forget(promise: Result<Promise, JsValue>) {
        if let Ok(p) = promise {
            wasm_bindgen_futures::spawn_local(async move {
                let _ = JsFuture::from(p).await;
            });
        }
    }

    impl State {
        fn start(&mut self, clip: &Clip, repeat: bool) -> Result<(), JsValue> {
            let context = match &self.context {
                Some(c) => c.clone(),
                None => self.context.insert(AudioContext::new()?).clone(),
            };
            // It is asleep between two sounds (see `stop`), and at first unless it comes from a click, as here. Falling
            // asleep takes a moment in which it still says that it runs, so it is always woken.
            forget(context.resume());
            let rate = clip.rate_hz as f32;
            let len = u32::try_from(clip.samples.len()).map_err(|_| "the sound is too long")?;
            let buffer = context.create_buffer(1, len, rate)?;
            buffer.copy_to_channel(&clip.samples, 0)?;
            let node = context.create_buffer_source()?;
            node.set_buffer(Some(&buffer));
            node.set_loop(repeat);
            node.set_loop_start(clip.loop_start as f64 / clip.rate_hz);
            node.set_loop_end(f64::from(len) / clip.rate_hz);
            node.connect_with_audio_node(&context.destination())?;
            node.start()?;
            self.playing = Some(Playing {
                node,
                clock: Clock::new(clip, repeat, context.current_time()),
                watch: Watch::default(),
                clicked: Instant::now(),
            });
            Ok(())
        }

        fn stop(&mut self) {
            if let Some(p) = self.playing.take() {
                #[allow(deprecated)]
                let _ = p.node.stop();
                let _ = p.node.disconnect();
                // Or the device would be kept busy with silence.
                if let Some(c) = &self.context {
                    forget(c.suspend());
                }
            }
        }
    }

    impl Player for Web {
        fn play(&mut self, clip: Arc<Clip>, repeat: bool) -> Result<(), String> {
            self.stop();
            self.error = None;
            if self.when_hidden.is_none() {
                self.when_hidden = WhenHidden::new(&self.state);
            }
            let started = self.state.borrow_mut().start(&clip, repeat);
            started.map_err(|e| {
                let e = e.as_string().unwrap_or_else(|| format!("{e:?}"));
                format!("The browser cannot play this sound: {e}")
            })
        }

        fn set_repeat(&mut self, repeat: bool) {
            let state = &mut *self.state.borrow_mut();
            if let (Some(p), Some(c)) = (&mut state.playing, &state.context) {
                p.node.set_loop(repeat);
                p.clock.set_repeat(repeat, c.current_time());
            }
        }

        fn stop(&mut self) {
            self.state.borrow_mut().stop();
        }

        fn position(&mut self) -> Option<f64> {
            let state = &mut *self.state.borrow_mut();
            let (p, c) = (state.playing.as_mut()?, state.context.as_ref()?);
            let now = c.current_time();
            let running = c.state() == AudioContextState::Running;
            let since = p.clicked.elapsed().as_secs_f64();
            if let Some(why) = p.watch.look(running, now - p.clock.started, since) {
                self.error = Some(why.to_owned());
                state.stop();
                return None;
            }
            let at = p.clock.at_or_tail(now);
            if at.is_none() {
                state.stop();
            }
            at
        }

        fn take_error(&mut self) -> Option<String> {
            self.error.take()
        }

        fn release(&mut self) {
            self.when_hidden = None;
            let state = &mut *self.state.borrow_mut();
            state.stop();
            if let Some(c) = state.context.take() {
                forget(c.close());
            }
        }
    }

    impl Drop for Web {
        fn drop(&mut self) {
            self.release();
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// What a made-up player was told, for the view's tests. No test makes a sound.
    #[derive(Default)]
    pub struct Heard {
        pub playing: Option<(Arc<Clip>, bool)>,
        pub plays: usize,
        pub released: usize,
        pub at: f64,
        /// Why the next one does not play.
        pub fault: Option<String>,
        /// What goes wrong while playing.
        pub error: Option<String>,
    }

    pub struct Fake(pub Rc<RefCell<Heard>>);

    impl Player for Fake {
        fn play(&mut self, clip: Arc<Clip>, repeat: bool) -> Result<(), String> {
            let mut h = self.0.borrow_mut();
            h.playing = None;
            if let Some(e) = &h.fault {
                return Err(e.clone());
            }
            h.plays += 1;
            h.at = 0.0;
            h.playing = Some((clip, repeat));
            Ok(())
        }
        fn set_repeat(&mut self, repeat: bool) {
            if let Some(p) = &mut self.0.borrow_mut().playing {
                p.1 = repeat;
            }
        }
        fn stop(&mut self) {
            self.0.borrow_mut().playing = None;
        }
        fn position(&mut self) -> Option<f64> {
            let mut h = self.0.borrow_mut();
            let (clip, repeat) = h.playing.as_ref()?;
            let over = h.at >= clip.samples.len() as f64 && !repeat;
            if over || h.error.is_some() {
                h.playing = None;
                return None;
            }
            Some(h.at)
        }
        fn take_error(&mut self) -> Option<String> {
            self.0.borrow_mut().error.take()
        }
        fn release(&mut self) {
            self.stop();
            self.0.borrow_mut().released += 1;
        }
    }

    fn clip(samples: &[f32], rate_hz: f64, loop_start: usize) -> Arc<Clip> {
        Arc::new(Clip {
            samples: samples.to_vec(),
            rate_hz,
            loop_start,
        })
    }

    #[test]
    fn samples_become_fractions() {
        let c = Clip::new(&[i16::MIN, 0, 16384, i16::MAX], 1.0, 9);
        assert_eq!(c.samples[..3], [-1.0, 0.0, 0.5]);
        assert!(c.samples[3] < 1.0);
        assert_eq!(c.loop_start, 3, "within the sound");
        assert_eq!(Clip::new(&[], 1.0, 9).loop_start, 0);
    }

    #[test]
    fn a_voice_fits_the_devices_rate() {
        // At the same rate every sample as it is.
        let c = clip(&[0.1, 0.2, 0.3], 100.0, 0);
        let mut v = Voice::new(Arc::clone(&c), 100.0);
        let all: Vec<f32> = std::iter::from_fn(|| v.next(false)).collect();
        assert_eq!(all, [0.1, 0.2, 0.3]);
        // At twice the rate one between each two, falling to nothing at the end.
        let c = clip(&[0.0, 1.0, 0.5], 100.0, 0);
        let mut v = Voice::new(Arc::clone(&c), 200.0);
        let all: Vec<f32> = std::iter::from_fn(|| v.next(false)).collect();
        assert_eq!(all, [0.0, 0.5, 1.0, 0.75, 0.5, 0.25]);
        // As long as the recording, whatever the rates.
        let c = clip(&vec![0.5; 22_050], 22_050.0, 0);
        let mut v = Voice::new(c, 48_000.0);
        let n = std::iter::from_fn(|| v.next(false)).count();
        assert!((47_999..=48_001).contains(&n), "{n}");
    }

    #[test]
    fn a_voice_repeats_from_the_loop_point() {
        let c = clip(&[0.1, 0.2, 0.3, 0.4], 100.0, 1);
        let mut v = Voice::new(Arc::clone(&c), 100.0);
        let some: Vec<f32> = (0..9).filter_map(|_| v.next(true)).collect();
        assert_eq!(some, [0.1, 0.2, 0.3, 0.4, 0.2, 0.3, 0.4, 0.2, 0.3]);
        // Told to stop repeating, it plays to the end.
        assert_eq!(v.next(false), Some(0.4));
        assert_eq!(v.next(false), None);
        // Between the last sample and the loop point there is no gap.
        let mut v = Voice::new(c, 200.0);
        let last = (0..8).filter_map(|_| v.next(true)).last().expect("sound");
        assert!((last - 0.3).abs() < 1e-6, "{last}");
    }

    #[test]
    fn odd_clips_end() {
        for c in [
            clip(&[], 100.0, 0),
            clip(&[0.5], 0.0, 0),
            clip(&[0.5], f64::NAN, 0),
            clip(&[0.5], f64::INFINITY, 0),
        ] {
            let mut v = Voice::new(Arc::clone(&c), 48_000.0);
            assert_eq!(v.next(false), None, "{c:?}");
        }
    }

    #[test]
    fn a_clock_follows_the_loop() {
        let c = clip(&[0.0; 100], 10.0, 20);
        let mut k = Clock::new(&c, true, 5.0);
        assert_eq!(k.at(5.0), Some(0.0));
        assert_eq!(k.at(4.0), Some(0.0), "not before its start");
        assert_eq!(k.at(14.0), Some(90.0));
        assert_eq!(k.at(16.0), Some(30.0), "the second round starts at 20");
        assert_eq!(k.at(24.0), Some(30.0));
        // It ends with the round it is in.
        k.set_repeat(false, 24.0);
        assert_eq!(k.at(24.0), Some(30.0));
        assert_eq!(k.at(30.9).map(f64::round), Some(99.0));
        assert_eq!(k.at(31.1), None);
        let mut once = Clock::new(&c, false, 0.0);
        assert_eq!(once.at(10.0), None);
        // The device goes on for a moment, or the last samples would be cut off.
        assert_eq!(once.at_or_tail(9.0), Some(90.0));
        assert_eq!(once.at_or_tail(10.0 + TAIL_S - 0.01), Some(100.0));
        assert_eq!(once.at_or_tail(10.0 + TAIL_S + 0.01), None);
        // What has ended does not start again.
        once.set_repeat(true, 10.1);
        assert_eq!(once.at(10.1), None);
        assert_eq!(Clock::new(&clip(&[], 10.0, 0), true, 0.0).at(1.0), None);
    }

    /// A browser that waits for permission is not one that was interrupted.
    #[test]
    fn silence_is_explained() {
        const NOT_YET: Option<&str> =
            Some("The browser has not allowed sound yet. Press Play again.");
        const INTERRUPTED: Option<&str> = Some("The sound was interrupted.");
        let mut w = Watch::default();
        assert_eq!(w.look(false, 0.0, 2.0), None, "it may take a while");
        assert_eq!(w.look(false, 0.0, 2.6), NOT_YET);
        // It runs late, then for a long time, then it is taken away.
        let mut w = Watch::default();
        assert_eq!(w.look(false, 0.0, 2.0), None);
        for s in 0..10 {
            assert_eq!(w.look(true, f64::from(s), 2.0 + f64::from(s)), None);
        }
        assert_eq!(w.look(false, 9.1, 11.3), None, "a short pause");
        assert_eq!(w.look(true, 9.1, 11.6), None);
        assert_eq!(w.look(false, 9.1, 12.2), INTERRUPTED);
        // Still falling asleep after the sound before, it says for a moment that it runs.
        let mut w = Watch::default();
        assert_eq!(w.look(true, 0.01, 0.02), None);
        assert_eq!(w.look(false, 0.01, 1.0), None);
        assert_eq!(w.look(false, 0.01, 2.6), NOT_YET);
    }

    /// The real device, with silence, so that nobody hears it. Without a device the reason is one for people.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    #[ignore = "opens the sound device (plays silence)"]
    fn silence_plays_on_the_real_device() {
        let mut p = player();
        assert_eq!(p.position(), None);
        let quiet = clip(&[0.0; 2205], 22_050.0, 0);
        if let Err(e) = p.play(Arc::clone(&quiet), true) {
            println!("SKIPPED, no sound device: {e}");
            assert!(e.contains("sound device"), "{e}");
            return;
        }
        let wait = |p: &mut Box<dyn Player>, done: &dyn Fn(Option<f64>) -> bool| {
            let start = std::time::Instant::now();
            loop {
                let at = p.position();
                if done(at) {
                    return start.elapsed();
                }
                assert!(start.elapsed().as_secs() < 5, "still at {at:?}");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        wait(&mut p, &|at| at.is_some_and(|a| a > 0.0));
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert!(p.position().is_some(), "0.1 s long, and it repeats");
        p.set_repeat(false);
        let took = wait(&mut p, &|at| at.is_none());
        println!("played to its end in {took:?}");
        assert_eq!(p.take_error(), None);
        p.play(quiet, false).expect("plays again");
        p.stop();
        assert_eq!(p.position(), None);
        p.release();
    }
}
