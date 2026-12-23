//! Where the mixer's samples go: the sound device.
//!
//! - Windows and macOS: `cpal`. Its thread owns the mixer and is told the steps through a channel, so that a slow picture never holds it up.
//! - Web: the samples of each step are put into an `AudioBuffer` and started exactly where the one before ends. That needs neither a
//!   thread nor `SharedArrayBuffer`, which a page gets only if its server isolates it from others, and GitHub Pages cannot.
//! - Other systems: no sound, and it says so.

use std::sync::Arc;

use tmds_session::heard::Heard;

#[cfg(any(test, target_arch = "wasm32"))]
use super::feed::FADE_S;
use super::mixer::Bank;

pub trait Output {
    /// Opens the device, if it is not open yet, and plays with these recordings from now on.
    ///
    /// # Errors
    /// Why there is no sound, for people.
    fn open(&mut self, bank: &Arc<Bank>, volume: f32) -> Result<(), String>;
    fn set_volume(&mut self, volume: f32);
    /// Somebody drives, and feels every delay.
    fn set_driving(&mut self, driving: bool);
    /// What is heard in the next step of the race.
    fn push(&mut self, step: &[Heard]);
    /// Nothing is heard any more, after a short fade. What is pushed after this is another moment.
    fn silence(&mut self);
    /// What went wrong since the start, once.
    fn take_error(&mut self) -> Option<String>;
    /// Why nothing is heard yet although nothing is wrong.
    fn waits_for(&mut self) -> Option<&'static str> {
        None
    }
    /// Lets go of the device, once what sounds has faded.
    fn close(&mut self);
}

/// This system's. Opens nothing yet. In tests there is none, whatever a test does.
pub fn output() -> Box<dyn Output> {
    #[cfg(test)]
    return Box::new(tests::Nobody);
    #[cfg(not(test))]
    system()
}

fn system() -> Box<dyn Output> {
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
    fn set_driving(&mut self, _: bool) {}
    fn push(&mut self, _: &[Heard]) {}
    fn silence(&mut self) {}
    fn take_error(&mut self) -> Option<String> {
        None
    }
    fn close(&mut self) {}
}

#[cfg(any(windows, target_os = "macos"))]
mod native {
    use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::Duration;

    use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
    use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig};
    use tmds_session::heard::Heard;

    use super::Output;
    use crate::sounds::feed::{DRIVING, Feed, Step, WATCHING};
    use crate::sounds::mixer::{Bank, Mixer};

    /// All of it lies in the channel itself: the device's thread neither asks for memory nor gives any back.
    #[allow(clippy::large_enum_variant)]
    enum Word {
        Step(Step),
        Silence,
        Volume(f32),
        Delay(usize),
    }

    /// More than comes in the longest time between two looks of a device.
    const WORDS: usize = 64;

    /// So long what the device has been given already is on its way: a fade among it.
    const CLOSES: Duration = Duration::from_millis(120);

    struct Open {
        /// Dropped, it closes the device.
        _stream: cpal::Stream,
        to: SyncSender<Word>,
        bank: Arc<Bank>,
        error: Arc<Mutex<Option<String>>>,
    }

    #[derive(Default)]
    pub struct Native(Option<Open>);

    impl Native {
        fn tell(&self, w: Word) {
            if let Some(o) = &self.0 {
                // A device that does not look any more has left its reason in `error`, or is about to.
                let _ = o.to.try_send(w);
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
            let (to, from) = sync_channel(WORDS);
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

        fn set_driving(&mut self, driving: bool) {
            self.tell(Word::Delay(if driving { DRIVING } else { WATCHING }));
        }

        fn push(&mut self, step: &[Heard]) {
            self.tell(Word::Step(Step::new(step)));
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
            self.silence();
            let Some(open) = self.0.take() else { return };
            // Closed in the middle of a wave it would click. Without a thread it does.
            let wait = move || {
                std::thread::sleep(CLOSES);
                drop(open);
            };
            let _ = std::thread::Builder::new().name("sound".into()).spawn(wait);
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
            move |out: &mut [T], _info: &cpal::OutputCallbackInfo| {
                #[cfg(test)]
                super::tests::note_delay(_info, out.len() / channels);
                while let Ok(w) = from.try_recv() {
                    match w {
                        Word::Step(s) => feed.push(s),
                        Word::Silence => feed.silence(),
                        Word::Volume(v) => feed.set_volume(v),
                        Word::Delay(n) => feed.set_delay(n),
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

/// Where the samples of the next step are put, on a device's clock that only tells the time. It counts in whole samples, so that nothing is
/// between two steps.
#[cfg(any(test, target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug)]
struct Ahead {
    rate_hz: f64,
    /// So far ahead the first step is put, in seconds: pictures may come late by as much.
    delay_s: f64,
    /// Where the last step ends; `None` before the first one and after silence.
    end: Option<u64>,
    /// So many steps in a row have been put too far ahead.
    long: u32,
}

#[cfg(any(test, target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// It begins here, after silence.
    First(u64),
    /// It follows the one before, which ends here.
    Next(u64),
    /// It is left out: too many wait already, and the sound would lag behind the picture.
    None,
}

#[cfg(any(test, target_arch = "wasm32"))]
impl Ahead {
    const WATCHING_S: f64 = 0.080;
    const DRIVING_S: f64 = 0.040;
    /// Farther ahead than this nothing is put.
    const MOST_S: f64 = 0.25;

    fn new(rate_hz: f64) -> Self {
        Self {
            rate_hz,
            delay_s: Self::WATCHING_S,
            end: None,
            long: 0,
        }
    }

    fn sample_at(&self, seconds: f64) -> u64 {
        (seconds * self.rate_hz).ceil() as u64
    }

    /// For the next step, which is about `usual` samples long. [`Ahead::put`] tells how long it is.
    fn place(&mut self, now_s: f64, usual: u64) -> Place {
        // Later than that the end has begun to fade, or is over.
        let too_late = self.sample_at(now_s + FADE_S + 0.002);
        let Some(end) = self.end.filter(|end| *end > too_late) else {
            self.long = 0;
            return Place::First(self.sample_at(now_s + self.delay_s));
        };
        // More than a step and a half too far.
        let is_long = end > self.sample_at(now_s + self.delay_s) + usual * 3 / 2;
        self.long = if is_long { self.long + 1 } else { 0 };
        if self.long >= 8 || end > self.sample_at(now_s + Self::MOST_S) {
            self.long = 0;
            return Place::None;
        }
        Place::Next(end)
    }

    fn put(&mut self, begin: u64, frames: u64) {
        self.end = Some(begin + frames);
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::sync::Arc;

    use tmds_session::heard::Heard;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast as _, JsValue};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::js_sys::Promise;
    use web_sys::{AudioBufferSourceNode, AudioContext, AudioContextState, Document, GainNode};
    use web_time::Instant;

    use super::{Ahead, FADE_S, Output, Place};
    use crate::sounds::mixer::{Bank, Mixer, STEP};

    /// How long a browser may take to start before anything is said.
    const PATIENCE_S: f64 = 1.0;
    /// What a browser counts as a click.
    const CLICKS: [&str; 3] = ["pointerup", "touchend", "keydown"];

    struct Open {
        context: AudioContext,
        /// Everything goes through this one, which fades it.
        gain: GainNode,
        bank: Arc<Bank>,
        mixer: Mixer,
        ahead: Ahead,
        /// Where it has risen to its full height, while that is still in the last step that was put.
        rises: Option<f64>,
        /// What was started, with its end.
        started: Vec<(AudioBufferSourceNode, f64)>,
        /// Since when the browser has not let it run.
        asleep: Option<Instant>,
        _on_click: Option<OnClick>,
    }

    #[derive(Default)]
    pub struct Web {
        open: Option<Open>,
        driving: bool,
        error: Option<String>,
    }

    /// Wakes a context that sleeps, with every click or key anywhere on the page: only then a browser allows it. Dropped, it leaves nothing
    /// at the page.
    struct OnClick {
        document: Document,
        listener: Closure<dyn FnMut()>,
    }

    impl OnClick {
        fn new(context: &AudioContext) -> Option<Self> {
            let document = web_sys::window()?.document()?;
            let context = context.clone();
            let listener = Closure::<dyn FnMut()>::new(move || {
                let state = context.state();
                if state != AudioContextState::Running && state != AudioContextState::Closed {
                    forget(context.resume());
                }
            });
            let all = Self { document, listener };
            let f = all.listener.as_ref().unchecked_ref();
            for event in CLICKS {
                // Before the app sees it, which may keep it to itself.
                let d = &all.document;
                let _ = d.add_event_listener_with_callback_and_bool(event, f, true);
            }
            Some(all)
        }
    }

    impl Drop for OnClick {
        fn drop(&mut self) {
            let f = self.listener.as_ref().unchecked_ref();
            for event in CLICKS {
                let d = &self.document;
                let _ = d.remove_event_listener_with_callback_and_bool(event, f, true);
            }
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

    fn say(e: &JsValue) -> String {
        let e = e.as_string().unwrap_or_else(|| format!("{e:?}"));
        format!("The browser cannot play this sound: {e}")
    }

    impl Open {
        /// Whether the browser lets it run. While it does not, its clock stands, and nothing may be put on it.
        fn is_awake(&mut self) -> bool {
            if self.context.state() == AudioContextState::Running {
                self.asleep = None;
                return true;
            }
            self.asleep.get_or_insert_with(Instant::now);
            self.ahead.end = None;
            false
        }

        fn step(&mut self, step: &[Heard]) -> Result<(), JsValue> {
            if !self.is_awake() {
                return Ok(());
            }
            let now = self.context.current_time();
            self.started.retain(|(_, end)| *end > now);
            let rate = self.context.sample_rate();
            let seconds = |sample: u64| sample as f64 / f64::from(rate);
            let usual = (f64::from(rate) * STEP.0 / STEP.1) as u64;
            let fade = self.gain.gain();
            let begin = match self.ahead.place(now, usual) {
                Place::First(at) => {
                    self.mixer.clear();
                    let up = seconds(at) + FADE_S;
                    fade.cancel_scheduled_values(now)?;
                    fade.set_value_at_time(0.0, seconds(at))?;
                    fade.linear_ramp_to_value_at_time(1.0, up)?;
                    self.rises = Some(up);
                    at
                }
                Place::Next(at) => {
                    // It goes on, so the fade at its end is not wanted. A step is shorter than two fades: in the first one the end of the
                    // rise goes with it, and has to come back.
                    fade.cancel_scheduled_values(seconds(at) - FADE_S)?;
                    if let Some(up) = self.rises.take() {
                        fade.linear_ramp_to_value_at_time(1.0, up)?;
                    }
                    at
                }
                Place::None => return Ok(()),
            };
            let mut both = Vec::new();
            self.mixer.step(step, &mut both);
            let frames = (both.len() / 2) as u64;
            self.ahead.put(begin, frames);
            let (begin, end) = (seconds(begin), seconds(begin + frames));
            // If nothing follows, because the tab is hidden or the page is busy, it ends without a click.
            if self.rises.is_none() {
                fade.set_value_at_time(1.0, (end - FADE_S).max(now))?;
            }
            fade.linear_ramp_to_value_at_time(0.0, end)?;

            let buffer = self.context.create_buffer(2, frames as u32, rate)?;
            for side in 0..2 {
                let one: Vec<f32> = both.iter().skip(side).step_by(2).copied().collect();
                buffer.copy_to_channel(&one, side as i32)?;
            }
            let node = self.context.create_buffer_source()?;
            node.set_buffer(Some(&buffer));
            node.connect_with_audio_node(&self.gain)?;
            node.start_with_when(begin)?;
            self.started.push((node, end));
            Ok(())
        }

        fn silence(&mut self) {
            let now = self.context.current_time();
            let fade = self.gain.gain();
            let value = fade.value();
            let _ = fade.cancel_scheduled_values(now);
            let _ = fade.set_value_at_time(value, now);
            let _ = fade.linear_ramp_to_value_at_time(0.0, now + FADE_S);
            for (node, _) in self.started.drain(..) {
                #[allow(deprecated)]
                let _ = node.stop_with_when(now + 1.5 * FADE_S);
            }
            self.ahead.end = None;
        }

        fn set_driving(&mut self, driving: bool) {
            self.ahead.delay_s = if driving {
                Ahead::DRIVING_S
            } else {
                Ahead::WATCHING_S
            };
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
            let gain = context.create_gain().map_err(|e| say(&e))?;
            gain.gain().set_value(0.0);
            gain.connect_with_audio_node(&context.destination())
                .map_err(|e| say(&e))?;
            let rate = f64::from(context.sample_rate());
            let mut open = Open {
                _on_click: OnClick::new(&context),
                context,
                gain,
                bank: Arc::clone(bank),
                mixer: Mixer::new(Arc::clone(bank), rate, volume),
                ahead: Ahead::new(rate),
                rises: None,
                started: Vec::new(),
                asleep: None,
            };
            open.set_driving(self.driving);
            self.open = Some(open);
            Ok(())
        }

        fn set_volume(&mut self, volume: f32) {
            if let Some(o) = &mut self.open {
                o.mixer.set_volume(volume);
            }
        }

        fn set_driving(&mut self, driving: bool) {
            self.driving = driving;
            if let Some(o) = &mut self.open {
                o.set_driving(driving);
            }
        }

        fn push(&mut self, step: &[Heard]) {
            if let Some(o) = &mut self.open
                && let Err(e) = o.step(step)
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

        fn waits_for(&mut self) -> Option<&'static str> {
            let o = self.open.as_mut()?;
            if o.is_awake() {
                return None;
            }
            let since = o.asleep.map_or(0.0, |t| t.elapsed().as_secs_f64());
            (since > PATIENCE_S).then_some(
                "Your browser holds the sound back. Click or press a key anywhere on this page.",
            )
        }

        fn close(&mut self) {
            let Some(mut o) = self.open.take() else {
                return;
            };
            o.silence();
            let context = o.context.clone();
            let end = Closure::once_into_js(move || forget(context.close()));
            let end = end.unchecked_ref();
            let window = web_sys::window();
            let later =
                window.map(|w| w.set_timeout_with_callback_and_timeout_and_arguments_0(end, 50));
            if !matches!(later, Some(Ok(_))) {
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
        pub driving: bool,
        pub waits_for: Option<&'static str>,
        /// Why it cannot be opened.
        pub fault: Option<String>,
        /// What goes wrong while it plays.
        pub error: Option<String>,
    }

    pub struct Fake(pub Rc<RefCell<Told>>);

    /// For every test that does not ask for one: it takes everything, and nobody hears it.
    pub struct Nobody;

    impl Output for Nobody {
        fn open(&mut self, _: &Arc<Bank>, _: f32) -> Result<(), String> {
            Ok(())
        }
        fn set_volume(&mut self, _: f32) {}
        fn set_driving(&mut self, _: bool) {}
        fn push(&mut self, _: &[Heard]) {}
        fn silence(&mut self) {}
        fn take_error(&mut self) -> Option<String> {
            None
        }
        fn close(&mut self) {}
    }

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
        fn set_driving(&mut self, driving: bool) {
            self.0.borrow_mut().driving = driving;
        }
        fn push(&mut self, step: &[Heard]) {
            self.0.borrow_mut().steps.push(step.to_vec());
        }
        fn waits_for(&mut self) -> Option<&'static str> {
            self.0.borrow().waits_for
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

    /// Puts a step of so many samples. How far ahead it ends.
    fn put(a: &mut Ahead, now: f64, frames: u64) -> Place {
        let place = a.place(now, 737);
        if let Place::First(at) | Place::Next(at) = place {
            a.put(at, frames);
        }
        place
    }

    #[test]
    fn steps_are_put_end_to_end_on_whole_samples() {
        let rate = 44_100.0;
        let step = 512.0 / 30_631.0;
        let mut a = Ahead::new(rate);
        let mut now = 5.000_011;
        let Place::First(begin) = put(&mut a, now, 737) else {
            panic!("it begins");
        };
        assert!((begin as f64 / rate - now - Ahead::WATCHING_S).abs() < 1.0 / rate);
        let mut end = begin + 737;
        for i in 1..300 {
            // Pictures come unevenly, but never later than the delay.
            now = 5.0 + step * f64::from(i) + if i % 3 == 0 { 0.02 } else { 0.0 };
            let frames = 737 + u64::from(i % 25 < 3);
            assert_eq!(put(&mut a, now, frames), Place::Next(end), "no gap at {i}");
            end += frames;
        }
        // After a pause there is a new beginning.
        assert!(matches!(put(&mut a, now + 1.0, 737), Place::First(_)));
    }

    #[test]
    fn steps_do_not_pile_up() {
        let step = 737.0 / 44_100.0;
        for delay_s in [Ahead::WATCHING_S, Ahead::DRIVING_S] {
            let mut a = Ahead::new(44_100.0);
            a.delay_s = delay_s;
            // All at once: never too far ahead.
            for _ in 0..100 {
                put(&mut a, 5.0, 737);
            }
            let ahead = |a: &Ahead, now: f64| a.end.expect("an end") as f64 / 44_100.0 - now;
            assert!(ahead(&a, 5.0) < Ahead::MOST_S + 2.0 * step);
            // It comes back to its delay within two seconds.
            for i in 1..=120 {
                put(&mut a, 5.0 + step * f64::from(i), 737);
            }
            let is = ahead(&a, 5.0 + step * 120.0);
            assert!(is < delay_s + 3.0 * step, "{is} for {delay_s}");
        }
    }

    #[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
    #[test]
    fn a_system_without_sound_says_so() {
        let why = system().open(&Arc::new(Bank::default()), 1.0);
        assert!(why.is_err_and(|e| e.contains("browser")));
    }

    /// How far ahead of the loudspeaker the device asks for samples, and how many at once, the last time.
    #[cfg(any(windows, target_os = "macos"))]
    static DELAY: std::sync::Mutex<(std::time::Duration, usize, u32)> =
        std::sync::Mutex::new((std::time::Duration::ZERO, 0, 0));

    #[cfg(any(windows, target_os = "macos"))]
    pub fn note_delay(info: &cpal::OutputCallbackInfo, frames: usize) {
        let t = info.timestamp();
        let mut d = DELAY.lock().expect("nobody panics here");
        *d = (t.playback.duration_since(t.callback), frames, d.2 + 1);
    }

    /// The real device, with nothing to be heard: no recordings, and volume 0.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    #[ignore = "opens the sound device (plays silence)"]
    fn silence_goes_to_the_real_device() {
        let mut o = system();
        let bank = Arc::new(Bank::default());
        if let Err(e) = o.open(&bank, 0.0) {
            println!("SKIPPED, no sound device: {e}");
            assert!(e.contains("sound device"), "{e}");
            return;
        }
        for _ in 0..30 {
            o.push(&[]);
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        assert_eq!(o.take_error(), None);
        let (ahead, frames, times) = *DELAY.lock().expect("nobody panics here");
        println!("asks {ahead:?} ahead for {frames} samples, {times} times in half a second");
        assert!(times > 10);
        o.silence();
        assert_eq!(o.open(&bank, 0.0), Ok(()), "it is open already");
        o.close();
        assert_eq!(o.open(&bank, 0.0), Ok(()), "and again");
        o.close();
    }
}
