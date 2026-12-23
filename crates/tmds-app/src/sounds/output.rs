//! Where the mixer's samples go: the sound device.
//!
//! - Windows and macOS: `cpal`. Its thread owns the mixer and is told the steps through a channel, so that a slow picture never holds it up.
//! - Web: the samples of each step are put into an `AudioBuffer` and started exactly where the one before ends. That needs neither a
//!   thread nor `SharedArrayBuffer`, which a page gets only if its server isolates it from others, and GitHub Pages cannot.
//! - Other systems: no sound, and it says so.

use std::sync::Arc;

use tmds_session::heard::Heard;
use web_time::Duration;

#[cfg(any(test, target_arch = "wasm32"))]
use super::feed::FADE_S;
use super::mixer::Bank;

/// What has become of a device, and why, for people.
// Elsewhere there is none to which all of it could happen.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// It played, and is gone.
    Lost(String),
    /// It could not be opened.
    Refused(String),
    /// It was let go, because nothing had come for long.
    Slept,
}

/// Asks for another picture.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub trait Output {
    /// Opens the device, if it is not open yet, and plays with these recordings from now on. That can take a moment, in which it plays nothing;
    /// if nothing comes of it, [`Output::take_fault`] tells.
    ///
    /// # Errors
    /// Why there is no sound, for people, if that is known at once.
    fn open(&mut self, bank: &Arc<Bank>, volume: f32) -> Result<(), String>;
    fn set_volume(&mut self, volume: f32);
    /// Somebody drives, and feels every delay.
    fn set_driving(&mut self, driving: bool);
    /// What is heard in the next step of the race.
    fn push(&mut self, step: &[Heard]);
    /// Nothing is heard any more, after a short fade. What is pushed after this is another moment.
    fn silence(&mut self);
    /// What has become of the device since the last call.
    fn take_fault(&mut self) -> Option<Fault>;
    /// Why nothing is heard yet although nothing is wrong.
    fn waits_for(&mut self) -> Option<&'static str> {
        None
    }
    /// How long from now [`Output::waits_for`] may have something to say.
    fn looks_again(&self) -> Option<Duration> {
        None
    }
    /// To be called when [`Output::take_fault`] has something, from any thread: else it is only seen with the next picture.
    fn wake_by(&mut self, _: Wake) {}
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

/// The person's pointer or keyboard is on what switches the sound on. A browser may let nothing be heard that does not come out of the click
/// itself, and by the time the app has understood a finger or a key, that is over ([`web`]).
#[cfg_attr(not(target_arch = "wasm32"), expect(unused_variables))]
pub fn about_to_play(is_near: bool) {
    #[cfg(target_arch = "wasm32")]
    web::about_to_play(is_near);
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
    fn take_fault(&mut self) -> Option<Fault> {
        None
    }
    fn close(&mut self) {}
}

/// The device has a thread that opens it, keeps it, and closes it: opening takes 15 to 30 ms on a good computer, which nobody who drives
/// should wait for. A driver that hangs never comes back from it, and a thread cannot be stopped. So there is never a second one before the
/// first has got through, however often somebody switches the sound off and on.
#[cfg(any(windows, target_os = "macos"))]
mod native {
    use std::any::Any;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
    use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
    use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig};
    use tmds_session::heard::Heard;

    use super::{Fault, Output, Wake};
    use crate::sounds::feed::{DRIVING, Feed, Step, WATCHING};
    use crate::sounds::mixer::{Bank, Mixer};

    /// All of it lies in the channel itself: the device's thread neither asks for memory nor gives any back.
    #[allow(clippy::large_enum_variant)]
    enum Word {
        Step(Step),
        Silence,
    }

    /// More than comes in the longest time between two looks of a device.
    const WORDS: usize = 64;

    /// So long what the device has been given already is on its way: a fade among it.
    const CLOSES: Duration = Duration::from_millis(120);
    /// After so long without a step the device is let go, whatever has become of whoever should have said so: in a window that is minimised
    /// nobody asks for the sound any more. The second is for whoever has paused a drive.
    const IDLE: [Duration; 2] = [Duration::from_secs(15), Duration::from_secs(300)];
    /// How long a device may take to open before anything is said.
    const PATIENCE: Duration = Duration::from_secs(3);

    struct Shared {
        /// The thread has not got through opening it.
        opening: AtomicBool,
        since: Instant,
        wake: Option<Wake>,
        /// It asks for samples: from now on it can be told steps.
        ready: AtomicBool,
        /// Of an `f32`.
        volume: AtomicU32,
        driving: AtomicBool,
        /// Steps it has been told.
        steps: AtomicU32,
        fault: Mutex<Option<Fault>>,
    }

    impl Shared {
        fn fail(&self, f: Fault) {
            let mut slot = self.fault.lock().unwrap_or_else(PoisonError::into_inner);
            slot.get_or_insert(f);
            drop(slot);
            if let Some(wake) = &self.wake {
                wake();
            }
        }
    }

    struct Open {
        to: SyncSender<Word>,
        bank: Arc<Bank>,
        shared: Arc<Shared>,
        /// Dropped, it lets go of the device.
        _life: Sender<()>,
    }

    /// Opens the device; what comes of it lets go of it when it is dropped.
    type Begin = fn(Arc<Bank>, Receiver<Word>, &Arc<Shared>) -> Result<Box<dyn Any>, String>;

    pub struct Native {
        open: Option<Open>,
        /// A thread that is still opening the device although nobody wants what comes of it any more.
        stuck: Option<Arc<Shared>>,
        /// What is to be opened when it has got through.
        next: Option<(Arc<Bank>, f32)>,
        driving: bool,
        wake: Option<Wake>,
        begin: Begin,
        /// [`PATIENCE`].
        patience: Duration,
    }

    impl Default for Native {
        fn default() -> Self {
            Self::by(|bank, from, shared| Ok(Box::new(begin(bank, from, shared)?)))
        }
    }

    impl Native {
        fn by(begin: Begin) -> Self {
            Self {
                open: None,
                stuck: None,
                next: None,
                driving: false,
                wake: None,
                begin,
                patience: PATIENCE,
            }
        }

        /// Nobody wants this device any more.
        fn drop_open(&mut self) {
            let old = self.open.take();
            let old = old.filter(|o| o.shared.opening.load(Relaxed));
            if let Some(o) = old {
                self.stuck = Some(o.shared);
            }
        }

        /// The thread that is still opening the device, whoever wants it.
        fn opening(&self) -> Option<&Arc<Shared>> {
            let all = self.open.iter().map(|o| &o.shared).chain(&self.stuck);
            all.into_iter().find(|s| s.opening.load(Relaxed))
        }

        fn start(&mut self, bank: Arc<Bank>, volume: f32) -> Result<(), String> {
            let (to, from) = sync_channel(WORDS);
            let (life, ends) = channel();
            let shared = Arc::new(Shared {
                opening: AtomicBool::new(true),
                since: Instant::now(),
                wake: self.wake.clone(),
                ready: AtomicBool::new(false),
                volume: AtomicU32::new(volume.to_bits()),
                driving: AtomicBool::new(self.driving),
                steps: AtomicU32::new(0),
                fault: Mutex::new(None),
            });
            let (b, s, begin) = (Arc::clone(&bank), Arc::clone(&shared), self.begin);
            let thread = std::thread::Builder::new().name("sound".into());
            let run = move || keep(begin, b, from, &s, &ends);
            thread
                .spawn(run)
                .map_err(|e| format!("The sound device could not be used: {e}"))?;
            self.stuck = None;
            self.open = Some(Open {
                to,
                bank,
                shared,
                _life: life,
            });
            Ok(())
        }

        fn tell(&self, w: Word) {
            // Until it is ready nothing is heard, and each step says everything that is.
            if let Some(o) = self.open.as_ref().filter(|o| o.shared.ready.load(Relaxed)) {
                // A device that does not look any more has left its reason in `fault`, or is about to.
                let _ = o.to.try_send(w);
            }
        }
    }

    impl Output for Native {
        fn open(&mut self, bank: &Arc<Bank>, volume: f32) -> Result<(), String> {
            if (self.open.as_ref()).is_some_and(|o| Arc::ptr_eq(&o.bank, bank)) {
                return Ok(());
            }
            self.drop_open();
            if self.opening().is_some() {
                self.next = Some((Arc::clone(bank), volume));
                return Ok(());
            }
            self.start(Arc::clone(bank), volume)
        }

        fn set_volume(&mut self, volume: f32) {
            if let Some(o) = &self.open {
                o.shared.volume.store(volume.to_bits(), Relaxed);
            }
            if let Some(next) = &mut self.next {
                next.1 = volume;
            }
        }

        fn set_driving(&mut self, driving: bool) {
            self.driving = driving;
            if let Some(o) = &self.open {
                o.shared.driving.store(driving, Relaxed);
            }
        }

        fn push(&mut self, step: &[Heard]) {
            if let Some(o) = &self.open {
                o.shared.steps.fetch_add(1, Relaxed);
            }
            self.tell(Word::Step(Step::new(step)));
        }

        fn silence(&mut self) {
            self.tell(Word::Silence);
        }

        fn take_fault(&mut self) -> Option<Fault> {
            if self.opening().is_none()
                && let Some((bank, volume)) = self.next.take()
                && let Err(e) = self.start(bank, volume)
            {
                return Some(Fault::Refused(e));
            }
            let slot = &self.open.as_ref()?.shared.fault;
            let fault = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
            if fault.is_some() {
                self.open = None;
            }
            fault
        }

        fn waits_for(&mut self) -> Option<&'static str> {
            if self.open.is_none() && self.next.is_none() {
                return None;
            }
            let since = self.opening()?.since;
            (since.elapsed() >= self.patience).then_some(
                "The sound device of this computer does not answer. If it does later, the sound begins.",
            )
        }

        fn looks_again(&self) -> Option<Duration> {
            let left = self
                .patience
                .saturating_sub(self.opening()?.since.elapsed());
            // After that, now and then: whoever hangs may get through.
            Some(if left.is_zero() {
                Duration::from_secs(1)
            } else {
                left
            })
        }

        fn wake_by(&mut self, wake: Wake) {
            self.wake = Some(wake);
        }

        fn close(&mut self) {
            self.silence();
            self.next = None;
            self.drop_open();
        }
    }

    /// The device's life, from its opening on.
    fn keep(
        begin: Begin,
        bank: Arc<Bank>,
        from: Receiver<Word>,
        shared: &Arc<Shared>,
        ends: &Receiver<()>,
    ) {
        let begun = begin(bank, from, shared);
        shared.opening.store(false, Relaxed);
        let _stream = match begun {
            Ok(s) => s,
            Err(e) => return shared.fail(Fault::Refused(e)),
        };
        shared.ready.store(true, Relaxed);
        let (mut told, mut since) = (0, Instant::now());
        loop {
            match ends.recv_timeout(Duration::from_secs(1)) {
                Err(RecvTimeoutError::Timeout) => {}
                _ => {
                    // Closed in the middle of a wave it would click.
                    std::thread::sleep(CLOSES);
                    return;
                }
            }
            let now = shared.steps.load(Relaxed);
            if std::mem::replace(&mut told, now) != now {
                since = Instant::now();
            }
            if since.elapsed() > IDLE[usize::from(shared.driving.load(Relaxed))] {
                return shared.fail(Fault::Slept);
            }
        }
    }

    fn begin(
        bank: Arc<Bank>,
        from: Receiver<Word>,
        shared: &Arc<Shared>,
    ) -> Result<cpal::Stream, String> {
        let device = cpal::default_host().default_output_device();
        let device = device.ok_or("No sound device was found. Everything else works.")?;
        let say = |e: cpal::Error| format!("The sound device could not be used: {e}");
        let config = device.default_output_config().map_err(say)?;
        let format = config.sample_format();
        let config = StreamConfig::from(config);
        let volume = f32::from_bits(shared.volume.load(Relaxed));
        let mixer = Mixer::new(bank, f64::from(config.sample_rate), volume);
        let (feed, s) = (Feed::new(mixer), Arc::clone(shared));
        let stream = match format {
            SampleFormat::F32 => start::<f32>(&device, config, feed, from, s),
            SampleFormat::I16 => start::<i16>(&device, config, feed, from, s),
            SampleFormat::I32 => start::<i32>(&device, config, feed, from, s),
            other => {
                return Err(format!(
                    "The sound device wants a format this app does not have ({other})."
                ));
            }
        };
        let stream = stream.map_err(say)?;
        stream.play().map_err(say)?;
        Ok(stream)
    }

    fn start<T: SizedSample + FromSample<f32>>(
        device: &cpal::Device,
        config: StreamConfig,
        mut feed: Feed,
        from: Receiver<Word>,
        shared: Arc<Shared>,
    ) -> Result<cpal::Stream, cpal::Error> {
        let channels = usize::from(config.channels).max(1);
        let told = Arc::clone(&shared);
        device.build_output_stream(
            config,
            move |out: &mut [T], _info: &cpal::OutputCallbackInfo| {
                #[cfg(test)]
                super::tests::note_delay(_info, out.len() / channels);
                feed.set_volume(f32::from_bits(told.volume.load(Relaxed)));
                feed.set_delay(if told.driving.load(Relaxed) {
                    DRIVING
                } else {
                    WATCHING
                });
                while let Ok(w) = from.try_recv() {
                    match w {
                        Word::Step(s) => feed.push(s),
                        Word::Silence => feed.silence(),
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
                if !goes_on {
                    shared.fail(Fault::Lost(format!("The sound stopped: {e}")));
                }
            },
            None,
        )
    }

    #[cfg(test)]
    mod tests {
        use std::sync::atomic::AtomicUsize;

        use super::*;

        /// Drivers of these tests: how many hang now, and how many have been asked.
        static HANG: AtomicUsize = AtomicUsize::new(0);
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        static LET_GO: AtomicBool = AtomicBool::new(false);

        fn hangs(
            _: Arc<Bank>,
            from: Receiver<Word>,
            _: &Arc<Shared>,
        ) -> Result<Box<dyn Any>, String> {
            ASKED.fetch_add(1, Relaxed);
            HANG.fetch_add(1, Relaxed);
            while !LET_GO.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
            HANG.fetch_sub(1, Relaxed);
            // As a stream does.
            Ok(Box::new(from))
        }

        fn until(mut is_so: impl FnMut() -> bool) {
            let patience = crate::test_ui::Patience::new();
            while !is_so() {
                std::thread::sleep(Duration::from_millis(1));
                patience.check("the device");
            }
        }

        /// A driver that never answers: after three seconds that is said, and however often the sound is switched off and on, only one thread hangs.
        #[test]
        fn a_device_that_hangs_is_told_of_and_hangs_once() {
            let bank = Arc::new(Bank::default());
            let mut n = Native::by(hangs);
            assert_eq!(n.open(&bank, 0.5), Ok(()));
            until(|| HANG.load(Relaxed) == 1);
            assert_eq!((n.waits_for(), n.take_fault()), (None, None), "not at once");
            let left = n.looks_again().expect("somebody has to look");
            assert!(left > Duration::ZERO && left <= PATIENCE);
            // Three seconds later.
            n.patience = Duration::ZERO;
            assert!(n.waits_for().is_some_and(|t| t.contains("does not answer")));
            assert!(n.looks_again().is_some_and(|d| d > Duration::ZERO));
            for _ in 0..20 {
                n.close();
                assert_eq!((n.waits_for(), n.take_fault()), (None, None), "it is off");
                // Another kind of car has other recordings.
                assert_eq!(n.open(&Arc::new(Bank::default()), 0.5), Ok(()));
                assert!(n.waits_for().is_some(), "that is known already");
                assert_eq!(n.take_fault(), None);
            }
            assert_eq!((HANG.load(Relaxed), ASKED.load(Relaxed)), (1, 1));
            // It answers after all: the one that is wanted now is opened.
            LET_GO.store(true, Relaxed);
            until(|| {
                assert_eq!(n.take_fault(), None);
                n.open
                    .as_ref()
                    .is_some_and(|o| o.shared.ready.load(Relaxed))
            });
            assert_eq!(n.waits_for(), None);
            assert_eq!(n.looks_again(), None);
            assert_eq!(ASKED.load(Relaxed), 2);
            // Switched off while the thread was still busy, nothing is opened afterwards.
            n.close();
            assert!(n.take_fault().is_none() && n.open.is_none() && n.next.is_none());
        }

        /// A device that is refused is told of although nothing moves.
        #[test]
        fn a_fault_asks_for_a_picture() {
            let woken = Arc::new(AtomicUsize::new(0));
            let w = Arc::clone(&woken);
            let mut n = Native::by(|_, _, _| Err("No.".into()));
            n.wake_by(Arc::new(move || {
                w.fetch_add(1, Relaxed);
            }));
            assert_eq!(n.open(&Arc::new(Bank::default()), 0.5), Ok(()));
            until(|| woken.load(Relaxed) == 1);
            assert_eq!(n.take_fault(), Some(Fault::Refused("No.".into())));
            assert!(n.open.is_none());
        }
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

/// What a browser is told about the height of everything (`AudioParam`), in seconds of its clock.
#[cfg(any(test, target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tell {
    /// `cancelScheduledValues`: forgets everything from this moment on.
    Cancel(f64),
    /// `setValueAtTime`.
    Set(f32, f64),
    /// `linearRampToValueAtTime`: in a straight line from what was told before.
    Ramp(f32, f64),
}

/// The fades on the web. Every step ends with one, in case no other follows; one that follows takes it back. What the browser has been told is
/// known here as well, because not every browser tells how high it stands in the middle of a fade.
#[cfg(any(test, target_arch = "wasm32"))]
#[derive(Clone, Debug, Default)]
struct Fades {
    /// In the order of time: all told that is not over.
    told: Vec<Tell>,
    /// Where it has risen to its full height, while that is still in the last step that was put.
    rises: Option<f64>,
}

#[cfg(any(test, target_arch = "wasm32"))]
impl Fades {
    /// A step that follows silence, or one that has faded.
    fn first(&mut self, begin: f64, end: f64) -> Vec<Tell> {
        let up = begin + FADE_S;
        self.rises = Some(up);
        // Only from there on: a fade that is still going on before it has to come to its end.
        let mut all = vec![
            Tell::Cancel(begin),
            Tell::Set(0.0, begin),
            Tell::Ramp(1.0, up),
        ];
        all.push(Tell::Ramp(0.0, end));
        self.tell(all)
    }

    /// A step that follows another one, which ends at `begin`.
    fn next(&mut self, begin: f64, end: f64) -> Vec<Tell> {
        let mut all = vec![Tell::Cancel(begin - FADE_S)];
        // A step is shorter than two fades: in the first one the end of the rise goes with its fade, and has to come back.
        all.extend(self.rises.take().map(|up| Tell::Ramp(1.0, up)));
        all.extend([Tell::Set(1.0, end - FADE_S), Tell::Ramp(0.0, end)]);
        self.tell(all)
    }

    /// Everything fades, from wherever it stands.
    fn silence(&mut self, now: f64) -> Vec<Tell> {
        let from = self.at(now);
        self.rises = None;
        self.tell(vec![
            Tell::Cancel(now),
            Tell::Set(from, now),
            Tell::Ramp(0.0, now + FADE_S),
        ])
    }

    fn tell(&mut self, all: Vec<Tell>) -> Vec<Tell> {
        for t in &all {
            match *t {
                Tell::Cancel(from) => self.told.retain(|t| t.when() < from),
                t => self.told.push(t),
            }
        }
        all
    }

    /// Forgets what is over, but for the last of it, from which a ramp may still go on.
    fn forget(&mut self, now: f64) {
        let over = self.told.iter().filter(|t| t.when() <= now).count();
        self.told.drain(..over.saturating_sub(1));
    }

    /// How high it stands.
    fn at(&self, now: f64) -> f32 {
        let after = self.told.iter().position(|t| t.when() > now);
        let before = after
            .unwrap_or(self.told.len())
            .checked_sub(1)
            .map(|i| self.told[i]);
        let (from, since) = before.map_or((0.0, 0.0), |t| (t.value(), t.when()));
        match after.map(|i| self.told[i]) {
            Some(Tell::Ramp(to, until)) => {
                from + (to - from) * ((now - since) / (until - since)) as f32
            }
            _ => from,
        }
    }
}

#[cfg(any(test, target_arch = "wasm32"))]
impl Tell {
    fn when(self) -> f64 {
        match self {
            Self::Cancel(at) | Self::Set(_, at) | Self::Ramp(_, at) => at,
        }
    }

    fn value(self) -> f32 {
        match self {
            Self::Cancel(_) => 0.0,
            Self::Set(v, _) | Self::Ramp(v, _) => v,
        }
    }
}

/// # When a browser lets something be heard
///
/// All of them want a click or a key first. Chrome and Firefox are content if there has been one at any time. Safari was not: until not long
/// ago `resume()` had to be called inside the click's own handler (WebKit `AudioContext::willBeginPlayback`,
/// `processingUserGestureForMedia`). Newer versions ask whether there was one a few seconds ago (`hasTransientActivation`). What a context has
/// been allowed once it may do for good. eframe runs the app inside of `pointerup`, but a finger's `touchend` and a key wait for the next
/// picture.
///
/// So the page has **one** context, which is made or woken inside the page's own handler, as soon as somebody presses the sound's button
/// ([`about_to_play`]) or while the sound is on. It is never closed, only put to sleep.
#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;
    use std::sync::Arc;

    use tmds_session::heard::Heard;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast as _, JsValue};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::js_sys::Promise;
    use web_sys::{AudioBufferSourceNode, AudioContext, AudioContextState, AudioParam, GainNode};
    use web_time::{Duration, Instant};

    use super::{Ahead, FADE_S, Fades, Fault, Output, Place, Tell};
    use crate::sounds::mixer::{Bank, Mixer, STEP};

    /// How long a browser may take to start before anything is said.
    const PATIENCE: Duration = Duration::from_secs(1);
    /// What a browser counts as a click.
    const CLICKS: [&str; 3] = ["pointerup", "touchend", "keydown"];
    /// After so long the last fade is over, and the context can sleep, in milliseconds.
    const SLEEPS_MS: i32 = 50;
    /// So long after a click that seemed to be for the sound, it is known whether it was.
    const KNOWN_MS: i32 = 1000;

    /// What the page has once.
    #[derive(Default)]
    struct Page {
        context: Option<AudioContext>,
        /// The sound is on, and there is something to be heard.
        wanted: bool,
        /// See [`super::about_to_play`].
        about: bool,
        listens: bool,
    }

    thread_local! {
        static PAGE: RefCell<Page> = RefCell::default();
    }

    pub fn about_to_play(is_near: bool) {
        PAGE.with(|p| p.borrow_mut().about = is_near);
    }

    impl Page {
        fn context(&mut self) -> Result<AudioContext, JsValue> {
            let old = self.context.take();
            let old = old.filter(|c| c.state() != AudioContextState::Closed);
            let c = old.map_or_else(AudioContext::new, Ok)?;
            Ok(self.context.insert(c).clone())
        }

        /// A click or a key, anywhere on the page.
        fn clicked(&mut self) {
            if self.about || self.wanted {
                // What does not work here is said by whoever wants to play.
                if let Ok(c) = self.context()
                    && c.state() != AudioContextState::Running
                {
                    forget(c.resume());
                    if !self.wanted {
                        // It may have been a key that has nothing to do with it.
                        sleep_after(KNOWN_MS);
                    }
                }
            }
        }

        /// The tab is behind another one, or there again. The app draws nothing meanwhile, so nothing is heard either.
        fn seen(&self, hidden: bool) {
            let Some(c) = &self.context else { return };
            if hidden {
                later(SLEEPS_MS, || {
                    let is_hidden = web_sys::window().and_then(|w| w.document());
                    if is_hidden.is_some_and(|d| d.hidden()) {
                        with_context(|_, c| forget(c.suspend()));
                    }
                });
            } else if self.wanted {
                forget(c.resume());
            }
        }
    }

    fn with_context(run: impl FnOnce(&Page, &AudioContext)) {
        PAGE.with(|p| {
            let p = p.borrow();
            if let Some(c) = &p.context {
                run(&p, c);
            }
        });
    }

    fn later(ms: i32, run: impl FnOnce() + 'static) {
        let run = Closure::once_into_js(run);
        if let Some(w) = web_sys::window() {
            let run = run.unchecked_ref();
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(run, ms);
        }
    }

    /// Puts it to sleep, unless somebody wants it by then.
    fn sleep_after(ms: i32) {
        later(ms, || {
            with_context(|p, c| {
                if !p.wanted {
                    forget(c.suspend());
                }
            });
        });
    }

    /// Listens for clicks from now on, for as long as the page is there.
    fn listen() {
        if PAGE.with(|p| std::mem::replace(&mut p.borrow_mut().listens, true)) {
            return;
        }
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let listener = Closure::<dyn FnMut()>::new(|| {
            PAGE.with(|p| {
                if let Ok(mut p) = p.try_borrow_mut() {
                    p.clicked();
                }
            });
        });
        let f = listener.as_ref().unchecked_ref();
        for event in CLICKS {
            // Before the app sees it, which may keep it to itself.
            let _ = document.add_event_listener_with_callback_and_bool(event, f, true);
        }
        listener.forget();
        let page = document.clone();
        let listener = Closure::<dyn FnMut()>::new(move || {
            let hidden = page.hidden();
            PAGE.with(|p| {
                if let Ok(p) = p.try_borrow() {
                    p.seen(hidden);
                }
            });
        });
        let f = listener.as_ref().unchecked_ref();
        let _ = document.add_event_listener_with_callback("visibilitychange", f);
        listener.forget();
    }

    struct Open {
        context: AudioContext,
        /// Everything goes through this one, which fades it.
        gain: GainNode,
        bank: Arc<Bank>,
        mixer: Mixer,
        ahead: Ahead,
        fades: Fades,
        /// What sounded is over, and not only held up.
        over: bool,
        /// What was started, with its end.
        started: Vec<(AudioBufferSourceNode, f64)>,
        /// Since when the browser has not let it run.
        asleep: Option<Instant>,
    }

    pub struct Web {
        open: Option<Open>,
        driving: bool,
        error: Option<String>,
    }

    impl Default for Web {
        fn default() -> Self {
            listen();
            Self {
                open: None,
                driving: false,
                error: None,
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

    fn tell(param: &AudioParam, all: Vec<Tell>) -> Result<(), JsValue> {
        for t in all {
            match t {
                Tell::Cancel(from) => param.cancel_scheduled_values(from)?,
                Tell::Set(v, at) => param.set_value_at_time(v, at)?,
                Tell::Ramp(v, at) => param.linear_ramp_to_value_at_time(v, at)?,
            };
        }
        Ok(())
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
            let place = self.ahead.place(now, usual);
            let begin = match place {
                Place::First(at) => {
                    if std::mem::take(&mut self.over) {
                        self.mixer.clear();
                    } else {
                        // After a gap a crash goes on where it was held up. It does not begin again.
                        self.mixer.resume(step);
                    }
                    at
                }
                Place::Next(at) => at,
                Place::None => return Ok(()),
            };
            let mut both = Vec::new();
            self.mixer.step(step, &mut both);
            let frames = (both.len() / 2) as u64;
            self.ahead.put(begin, frames);
            let (begin, end) = (seconds(begin), seconds(begin + frames));
            self.fades.forget(now);
            // If nothing follows, because the tab is hidden or the page is busy, it ends without a click.
            let fades = match place {
                Place::First(_) => self.fades.first(begin, end),
                _ => self.fades.next(begin, end),
            };
            tell(&self.gain.gain(), fades)?;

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
            let _ = tell(&self.gain.gain(), self.fades.silence(now));
            self.over = true;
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
            let context = PAGE.with(|p| {
                let mut p = p.borrow_mut();
                p.wanted = true;
                p.context()
            });
            let context = context.map_err(|e| say(&e))?;
            forget(context.resume());
            let gain = context.create_gain().map_err(|e| say(&e))?;
            gain.gain().set_value(0.0);
            gain.connect_with_audio_node(&context.destination())
                .map_err(|e| say(&e))?;
            let rate = f64::from(context.sample_rate());
            let mut open = Open {
                context,
                gain,
                bank: Arc::clone(bank),
                mixer: Mixer::new(Arc::clone(bank), rate, volume),
                ahead: Ahead::new(rate),
                fades: Fades::default(),
                over: true,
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

        fn take_fault(&mut self) -> Option<Fault> {
            self.error.take().map(Fault::Lost)
        }

        fn waits_for(&mut self) -> Option<&'static str> {
            let o = self.open.as_mut()?;
            if o.is_awake() {
                return None;
            }
            let since = o.asleep.map_or(Duration::ZERO, |t| t.elapsed());
            (since >= PATIENCE).then_some(
                "Your browser holds the sound back. Click or press a key anywhere on this page.",
            )
        }

        fn looks_again(&self) -> Option<Duration> {
            let left = PATIENCE.saturating_sub(self.open.as_ref()?.asleep?.elapsed());
            (!left.is_zero()).then_some(left)
        }

        fn close(&mut self) {
            let Some(mut o) = self.open.take() else {
                return;
            };
            o.silence();
            PAGE.with(|p| p.borrow_mut().wanted = false);
            let gain = o.gain;
            later(SLEEPS_MS, move || {
                let _ = gain.disconnect();
            });
            sleep_after(SLEEPS_MS);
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

    use super::super::feed::{DRIVING, Feed, Step, WATCHING};
    use super::super::mixer::Mixer;
    use super::*;

    /// What a made-up device was told. No test makes a sound.
    #[derive(Default)]
    pub struct Told {
        /// The recordings it plays with: it takes nothing that is not in them.
        bank: Option<Arc<Bank>>,
        /// Mixes what it is told, as the native device's thread does.
        feed: Option<Feed>,
        /// What came out of it, left, for as long as a test has called [`Told::run`].
        pub samples: Vec<f32>,
        pub opened: usize,
        pub steps: Vec<Vec<Heard>>,
        pub silences: usize,
        pub volume: f32,
        pub is_open: bool,
        pub driving: bool,
        pub waits_for: Option<&'static str>,
        /// Why it cannot be opened. As with a real one that is known only after a moment.
        pub fault: Option<String>,
        /// What goes wrong while it plays.
        pub error: Option<String>,
    }

    impl Told {
        pub const RATE: f64 = 48_000.0;

        /// The device goes on for so many steps.
        pub fn run(&mut self, steps: f64) {
            let n = (steps * Self::RATE * 512.0 / 30_631.0) as usize;
            for _ in 0..n {
                let s = self.feed.as_mut().map_or(0.0, |f| f.next()[0]);
                self.samples.push(s);
            }
        }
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
        fn take_fault(&mut self) -> Option<Fault> {
            None
        }
        fn close(&mut self) {}
    }

    impl Output for Fake {
        fn open(&mut self, bank: &Arc<Bank>, volume: f32) -> Result<(), String> {
            let mut t = self.0.borrow_mut();
            if t.fault.is_some() {
                (t.bank, t.feed) = (Some(Arc::clone(bank)), None);
                t.is_open = true;
                return Ok(());
            }
            let is_same = t.bank.as_ref().is_some_and(|b| Arc::ptr_eq(b, bank));
            if t.is_open && is_same {
                return Ok(());
            }
            assert!(!t.is_open, "its old recordings are cut off");
            t.opened += 1;
            (t.is_open, t.volume) = (true, volume);
            t.bank = Some(Arc::clone(bank));
            t.feed = Some(Feed::new(Mixer::new(Arc::clone(bank), Told::RATE, volume)));
            Ok(())
        }
        fn set_volume(&mut self, volume: f32) {
            let mut t = self.0.borrow_mut();
            t.volume = volume;
            if let Some(f) = &mut t.feed {
                f.set_volume(volume);
            }
        }
        fn set_driving(&mut self, driving: bool) {
            let mut t = self.0.borrow_mut();
            t.driving = driving;
            if let Some(f) = &mut t.feed {
                f.set_delay(if driving { DRIVING } else { WATCHING });
            }
        }
        fn push(&mut self, step: &[Heard]) {
            let mut t = self.0.borrow_mut();
            assert!(t.is_open, "nobody plays this");
            let bank = t.bank.as_ref().expect("open");
            let strange = step.iter().find(|h| !bank.has(h.sound));
            assert_eq!(strange, None, "not among its recordings");
            if t.feed.is_none() {
                return;
            }
            t.steps.push(step.to_vec());
            if let Some(f) = &mut t.feed {
                f.push(Step::new(step));
            }
        }
        fn waits_for(&mut self) -> Option<&'static str> {
            let t = self.0.borrow();
            t.waits_for.filter(|_| t.is_open)
        }
        fn silence(&mut self) {
            let mut t = self.0.borrow_mut();
            t.silences += 1;
            if let Some(f) = &mut t.feed {
                f.silence();
            }
        }
        fn take_fault(&mut self) -> Option<Fault> {
            let mut t = self.0.borrow_mut();
            let refused = t.fault.clone().filter(|_| t.is_open && t.feed.is_none());
            let fault = match refused {
                Some(e) => Fault::Refused(e),
                None => Fault::Lost(t.error.take()?),
            };
            (t.is_open, t.feed) = (false, None);
            Some(fault)
        }
        fn close(&mut self) {
            self.silence();
            let mut t = self.0.borrow_mut();
            t.silences -= 1;
            t.is_open = false;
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

    /// What is heard of a loud sound that is put with these fades, sample by sample: steps begin and end hard, as nodes of the browser do.
    struct Browser {
        ahead: Ahead,
        fades: Fades,
        /// From when to when something sounds.
        nodes: Vec<(f64, f64)>,
        all: Vec<f32>,
        /// Samples so far.
        now: usize,
    }

    impl Browser {
        const RATE: f64 = 48_000.0;
        const STEP: u64 = 802;

        fn new() -> Self {
            Self {
                ahead: Ahead::new(Self::RATE),
                fades: Fades::default(),
                nodes: Vec::new(),
                all: Vec::new(),
                now: 0,
            }
        }

        fn seconds(&self) -> f64 {
            self.now as f64 / Self::RATE
        }

        fn step(&mut self) {
            let place = self.ahead.place(self.seconds(), Self::STEP);
            let (Place::First(at) | Place::Next(at)) = place else {
                return;
            };
            self.ahead.put(at, Self::STEP);
            self.fades.forget(self.seconds());
            let seconds = |s: u64| s as f64 / Self::RATE;
            let (begin, end) = (seconds(at), seconds(at + Self::STEP));
            match place {
                Place::First(_) => self.fades.first(begin, end),
                _ => self.fades.next(begin, end),
            };
            self.nodes.push((begin, end));
        }

        fn silence(&mut self) {
            let now = self.seconds();
            self.fades.silence(now);
            for n in &mut self.nodes {
                n.1 = n.1.min(now + 1.5 * FADE_S);
            }
            self.ahead.end = None;
        }

        fn go(&mut self, seconds: f64) {
            for _ in 0..(seconds * Self::RATE) as usize {
                let t = self.seconds() + 0.5 / Self::RATE;
                let sounds = self.nodes.iter().any(|n| (n.0..n.1).contains(&t));
                self.all.push(if sounds { self.fades.at(t) } else { 0.0 });
                self.now += 1;
            }
        }

        fn steps(&mut self, n: usize) {
            for _ in 0..n {
                self.step();
                self.go(512.0 / 30_631.0);
            }
        }

        fn roughest(&self) -> f32 {
            let jump = |w: &[f32]| (w[1] - w[0]).abs();
            self.all.windows(2).map(jump).fold(0.0, f32::max)
        }
    }

    /// Nothing jumps, whatever happens: a restart in the middle, a pause, a step that comes a little too late or much too late. Each has
    /// clicked before.
    #[test]
    fn the_webs_fades_never_jump() {
        // A fade, or a bit steeper in a step that has room for no more.
        let allowed = 2.0 / (FADE_S * Browser::RATE) as f32;
        let begun = |delay: f64| {
            let mut b = Browser::new();
            b.ahead.delay_s = delay;
            b.steps(20);
            let last = b.all.len() - 1;
            assert_eq!(b.all[last], 1.0, "at its full height");
            b
        };
        for delay in [Ahead::WATCHING_S, Ahead::DRIVING_S] {
            // One that goes on stays at its height.
            let mut b = begun(delay);
            let from = b.all.len();
            b.steps(100);
            assert!(b.all[from..].iter().all(|v| *v == 1.0));
            assert!(b.roughest() < allowed);

            // Something else in the same pass, at any moment of a step.
            for k in 0..17 {
                let mut b = begun(delay);
                b.go(f64::from(k) * 0.001);
                let from = b.all.len();
                b.silence();
                b.steps(20);
                assert!(b.roughest() < allowed, "{k}: {}", b.roughest());
                let after = &b.all[from + (FADE_S * Browser::RATE) as usize + 1..];
                assert_eq!(after[0], 0.0, "the old moment is over");
                assert_eq!(after.last(), Some(&1.0), "and the new one there");
            }
            // The next step is late by so many milliseconds.
            for late in 0..200 {
                let mut b = begun(delay);
                b.go(f64::from(late) * 0.001);
                b.steps(20);
                assert!(b.roughest() < allowed, "{late} ms: {}", b.roughest());
                assert_eq!(b.all.last(), Some(&1.0));
            }
            // And none at all.
            let mut b = begun(delay);
            b.go(0.5);
            assert!(b.roughest() < allowed && b.all.last() == Some(&0.0));
        }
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

    /// Nobody asks for the sound any more, as in a window that is minimised: the device goes by itself.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    #[ignore = "opens the sound device (plays silence), and takes 17 seconds"]
    fn a_real_device_that_is_forgotten_goes_by_itself() {
        let mut o = system();
        assert_eq!(o.open(&Arc::new(Bank::default()), 0.0), Ok(()));
        let start = std::time::Instant::now();
        let fault = loop {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if let Some(f) = o.take_fault() {
                break f;
            }
            assert!(start.elapsed().as_secs() < 20, "it is still there");
        };
        if let Fault::Refused(e) = fault {
            return println!("SKIPPED, no sound device: {e}");
        }
        assert_eq!(fault, Fault::Slept);
        println!("gone after {:?}", start.elapsed());
        assert!(start.elapsed().as_secs() >= 15);
    }

    /// The real device, with nothing to be heard: no recordings, and volume 0.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    #[ignore = "opens the sound device (plays silence)"]
    fn silence_goes_to_the_real_device() {
        let mut o = system();
        let bank = Arc::new(Bank::default());
        let start = std::time::Instant::now();
        assert_eq!(o.open(&bank, 0.0), Ok(()));
        println!("the caller waits {:?} for its opening", start.elapsed());
        for _ in 0..35 {
            o.push(&[]);
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        match o.take_fault() {
            None => {}
            Some(Fault::Refused(e)) => {
                println!("SKIPPED, no sound device: {e}");
                assert!(e.contains("sound device"), "{e}");
                return;
            }
            Some(other) => panic!("{other:?}"),
        }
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
