//! Windows' own encoder, **Media Foundation**, by way of the Windows Runtime (`MediaStreamSource` and `MediaTranscoder`). The `windows` crate declares those
//! functions as safe, so there is no `unsafe` here.
//!
//! Windows asks for pictures and sound from threads of its own, whenever it likes. What it asks for and what we have meet in two [`Lane`]s.
//!
//! **Its file is not the film.** Windows shows the first picture a picture too late, puts the index at the end and does not say the colours
//! in the stream. So its file is only read ([`crate::mp4::read`]), and what it encoded is put into one of ours.
//!
//! **It is not told which colours it gets.** Told that they are BT.709, it turns those of films below 720 lines into BT.601, and still writes BT.709 into its
//! file. Told nothing, it leaves them as they are; the file and the stream say it in our own words ([`crate::avc`]).
//!
//! **Files are for other threads** ([`crate::beside`]): opening them, putting the film together, and waiting until it is on the disk. [`MediaFoundation`] itself
//! never waits for a disk.
//!
//! **Now and then it stands still for ever:** with several films at once on a busy computer all of its threads wait for each other, ours has pictures and sound ready, and
//! nobody asks for them. Nothing says so. So a film gives up on it after a while ([`crate::film::GIVE_UP`]).
//!
//! **In software only.** Windows would use the graphics card if it were told to. On the one computer where that was tried it refused every
//! size, and a card's encoder that works a little differently would be noticed by nobody. The software one is the same everywhere.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::Core::{
    AudioStreamDescriptor, MediaStreamSample, MediaStreamSource, MediaStreamSourceSampleRequest,
    MediaStreamSourceSampleRequestDeferral, MediaStreamSourceSampleRequestedEventArgs,
    VideoStreamDescriptor,
};
use windows::Media::MediaProperties::{
    AudioEncodingProperties, ContainerEncodingProperties, H264ProfileIds, MediaEncodingProfile,
    MediaEncodingSubtypes, VideoEncodingProperties,
};
use windows::Media::Transcoding::{MediaTranscoder, PrepareTranscodeResult};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Storage::FileAccessMode;
use windows::Storage::Streams::{
    FileRandomAccessStream, IRandomAccessStream, InMemoryRandomAccessStream,
};
use windows::core::{HSTRING, Interface, Ref};

use crate::beside::{Verdict, answer, beside, settle};
use crate::clock::SAMPLE_RATE;
use crate::mp4::write::PACKET;
use crate::mp4::{Index, Kind, find_index, read_index};
use crate::settings::SOUND_BITS;
use crate::working::{Kind as Working, Part, Saved, free_room, plain};
use crate::{Encoder, Error, IfThere, Offer, Pixels, Settings, avc, there_already};

/// Pictures that wait for Windows. Each has 3 MB at 1920 x 1080.
const PICTURES: usize = 4;
/// Blocks of sound that wait: a second.
const BLOCKS: usize = 48;
/// Bytes copied at once when the film is put together. Between two of them it can be cancelled.
const SLICE: u64 = 4 << 20;

type Request = (
    MediaStreamSourceSampleRequest,
    MediaStreamSourceSampleRequestDeferral,
);

/// Pictures or sound on their way to Windows.
#[derive(Default)]
struct Lane {
    ready: VecDeque<MediaStreamSample>,
    /// Windows has asked, and there was nothing.
    asked: Option<Request>,
    ended: bool,
}

#[derive(Default)]
struct Lanes {
    pictures: Lane,
    sound: Lane,
}

type Shared = Arc<Mutex<Lanes>>;

fn lock(s: &Shared) -> MutexGuard<'_, Lanes> {
    s.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Lane {
    /// Windows asks. A request that is left without a sample says that the lane has ended.
    fn ask(&mut self, r: MediaStreamSourceSampleRequest) -> windows::core::Result<()> {
        if let Some(sample) = self.ready.pop_front() {
            r.SetSample(&sample)?;
        } else if !self.ended {
            let wait = r.GetDeferral()?;
            self.asked = Some((r, wait));
        }
        Ok(())
    }
}

/// Gives a sample, or the end, to whoever waits for it, or keeps it. Windows may ask for the next one before `Complete` returns, so nothing is locked then.
fn give(
    shared: &Shared,
    lane: impl Fn(&mut Lanes) -> &mut Lane,
    sample: Option<MediaStreamSample>,
) -> windows::core::Result<()> {
    let asked = {
        let mut lanes = lock(shared);
        let lane = lane(&mut lanes);
        lane.ended |= sample.is_none();
        match (lane.asked.take(), sample) {
            (None, None) => return Ok(()),
            (None, Some(s)) => {
                lane.ready.push_back(s);
                return Ok(());
            }
            (Some(r), s) => (r, s),
        }
    };
    let ((request, wait), sample) = asked;
    if let Some(s) = sample {
        request.SetSample(&s)?;
    }
    wait.Complete()
}

/// What Windows says, in words of ours where we know what to do about it.
fn said(e: &windows::core::Error) -> Error {
    match e.code().0 as u32 {
        0x8007_0070 | 0x8007_0027 => Error::File(io::ErrorKind::StorageFull.into()),
        // A name that it does not take, or that is too long for it.
        0x8007_007B | 0x8007_00A1 | 0x8007_00CE => {
            let why = "Windows cannot save a video under this path. Choose a shorter or simpler one";
            Error::File(io::Error::new(io::ErrorKind::InvalidFilename, why))
        }
        // No such class, no such codec, no such encoder.
        0x8004_0154 | 0xC00D_5212 | 0xC00D_A412 => Error::NoEncoder(
            "Windows has none. The editions with an N in their name need Microsoft's free Media Feature Pack"
                .into(),
        ),
        code => Error::System(format!("{} ({code:08X})", e.message())),
    }
}

type Preparing = windows_future::IAsyncOperation<PrepareTranscodeResult>;
type Encoding = windows_future::IAsyncActionWithProgress<f64>;

/// Gets Windows ready to encode into `to`.
fn prepare(
    s: &Settings,
    shared: &Shared,
    to: &IRandomAccessStream,
) -> windows::core::Result<Preparing> {
    let (w, h) = s.size;
    let nv12 = MediaEncodingSubtypes::Nv12()?;
    let from = VideoEncodingProperties::CreateUncompressed(&nv12, w, h)?;
    let video = VideoEncodingProperties::CreateH264()?;
    video.SetWidth(w)?;
    video.SetHeight(h)?;
    video.SetBitrate(s.video_bits())?;
    video.SetProfileId(H264ProfileIds::High()?)?;
    for v in [&from, &video] {
        v.FrameRate()?.SetNumerator(s.rate.num)?;
        v.FrameRate()?.SetDenominator(s.rate.den)?;
        v.PixelAspectRatio()?.SetNumerator(1)?;
        v.PixelAspectRatio()?.SetDenominator(1)?;
    }
    let profile = MediaEncodingProfile::new()?;
    let container = ContainerEncodingProperties::new()?;
    container.SetSubtype(&MediaEncodingSubtypes::Mpeg4()?)?;
    profile.SetContainer(&container)?;
    profile.SetVideo(&video)?;
    let pictures = VideoStreamDescriptor::Create(&from)?;
    let source = if s.sound {
        let aac = AudioEncodingProperties::CreateAac(SAMPLE_RATE, 2, SOUND_BITS)?;
        profile.SetAudio(&aac)?;
        let pcm = AudioEncodingProperties::CreatePcm(SAMPLE_RATE, 2, 16)?;
        MediaStreamSource::CreateFromDescriptors(&pictures, &AudioStreamDescriptor::Create(&pcm)?)?
    } else {
        MediaStreamSource::CreateFromDescriptor(&pictures)?
    };
    source.SetBufferTime(TimeSpan::default())?;
    let lanes = Arc::clone(shared);
    source.SampleRequested(&TypedEventHandler::new(
        move |_, e: Ref<MediaStreamSourceSampleRequestedEventArgs>| {
            let request = e.ok()?.Request()?;
            let of = request.StreamDescriptor()?;
            let mut lanes = lock(&lanes);
            if of.cast::<VideoStreamDescriptor>().is_ok() {
                lanes.pictures.ask(request)
            } else {
                lanes.sound.ask(request)
            }
        },
    ))?;
    let transcoder = MediaTranscoder::new()?;
    transcoder.SetHardwareAccelerationEnabled(false)?;
    transcoder.SetAlwaysReencode(true)?;
    transcoder.PrepareMediaStreamSourceTranscodeAsync(&source, to, &profile)
}

/// Whether Windows can do this. It waits for the answer.
#[must_use]
pub fn look(settings: &Settings) -> Offer {
    let try_it = |sound| -> Result<(), Error> {
        let settings = Settings {
            sound,
            ..settings.clone()
        };
        let ready = InMemoryRandomAccessStream::new()
            .and_then(|m| m.cast())
            .and_then(|to| prepare(&settings, &Shared::default(), &to))
            .and_then(|p| p.join())
            .map_err(|e| said(&e))?;
        can(&ready)
    };
    let loud = settings.sound.then(|| try_it(true));
    if let Some(Ok(())) = loud {
        return Offer {
            video: true,
            sound: true,
            why: None,
        };
    }
    match (try_it(false), loud) {
        (Ok(()), None) => Offer {
            video: true,
            sound: false,
            why: None,
        },
        (Ok(()), Some(_)) => Offer {
            video: true,
            sound: false,
            why: Some("Windows cannot encode sound here, so the video will be silent.".into()),
        },
        (Err(e), _) => Offer {
            video: false,
            sound: false,
            why: Some(e.to_string()),
        },
    }
}

fn can(ready: &PrepareTranscodeResult) -> Result<(), Error> {
    if ready.CanTranscode().map_err(|e| said(&e))? {
        return Ok(());
    }
    let why = ready.FailureReason().map_or(-1, |r| r.0);
    Err(Error::NoEncoder(match why {
        // CodecNotFound
        3 => "Windows has none for H.264".into(),
        2 => "Windows does not take these settings".into(),
        _ => format!("Windows does not say why ({why})"),
    }))
}

/// What Windows writes into. It is closed before it is removed: an open file could be removed on the disks that Windows formats today, but not on every USB
/// stick.
struct Encoded {
    stream: Option<FileRandomAccessStream>,
    file: Option<Part>,
}

impl Encoded {
    fn close(&mut self) {
        if let Some(s) = self.stream.take() {
            let _ = s.Close();
        }
    }
}

impl Drop for Encoded {
    fn drop(&mut self) {
        self.close();
    }
}

/// Windows' errors do not say that a disk has gone: a pulled out stick is "the encoder gave up" to it. Whether its file is still there does.
fn is_gone(file: &Path) -> Option<Error> {
    std::fs::metadata(file).err().map(|e| {
        let why = "its folder can't be reached any more. Was a disk or a stick taken out?";
        Error::File(io::Error::new(e.kind(), why))
    })
}

enum Stage {
    Opening(Receiver<Result<(Encoded, Preparing), Error>>),
    Preparing(Preparing),
    Encoding(Encoding),
    Finishing(Receiver<Result<Saved, Error>>),
    /// Windows has failed. A thread looks for the cause: a disk that has gone may let it wait.
    Failed(Receiver<Result<Saved, Error>>),
    Over,
}

/// How far the thread is that puts the film together.
#[derive(Default)]
struct Finish {
    done: AtomicU64,
    of: AtomicU64,
    verdict: Verdict,
}

/// See the module's text.
pub struct MediaFoundation {
    settings: Settings,
    shared: Shared,
    stage: Stage,
    encoded: Option<Encoded>,
    finish: Arc<Finish>,
    to: PathBuf,
    if_there: IfThere,
    /// Samples of sound given so far, with the silence before them.
    heard: u64,
}

impl MediaFoundation {
    /// Will make the film `to`. While it works, there are two more files beside it, which need about as much room each. Whether they can be written, and whether
    /// there is enough room ([`Error::NoRoom`]), is found out on a thread and said by [`Encoder::poll`].
    ///
    /// # Errors
    /// [`Error::Invalid`] for settings that cannot be, [`Error::File`] for a path that is none.
    pub fn new(settings: &Settings, to: &Path, if_there: IfThere) -> Result<Self, Error> {
        Self::after(settings, to, if_there, || Ok(()))
    }

    /// The same, but `look` runs first, on the thread that opens the files: it may ask the disk whether this is still the right place.
    ///
    /// # Errors
    /// As [`MediaFoundation::new`]. What `look` says is told by [`Encoder::poll`].
    pub fn after(
        settings: &Settings,
        to: &Path,
        if_there: IfThere,
        look: impl FnOnce() -> Result<(), Error> + Send + 'static,
    ) -> Result<Self, Error> {
        settings.check()?;
        let to = plain(std::path::absolute(to)?);
        let shared = Shared::default();
        let open = (settings.clone(), Arc::clone(&shared), to.clone());
        let opening = beside(move || {
            look()?;
            open_files(&open.0, &open.1, &open.2, if_there)
        })?;
        let mut new = Self {
            settings: settings.clone(),
            shared,
            stage: Stage::Opening(opening),
            encoded: None,
            finish: Arc::default(),
            to,
            if_there,
            heard: 0,
        };
        if settings.sound {
            // Windows leaves out the first packet, in which its encoder only gets going, and the next one is spoiled by that. So a packet of
            // silence goes first, and the film begins after it.
            new.sound(&[[0.0; 2]; PACKET as usize])?;
        }
        Ok(new)
    }

    fn sample(&self, bytes: &[u8], from: u64, to: u64) -> windows::core::Result<MediaStreamSample> {
        let time = |t: u64| TimeSpan { Duration: t as i64 };
        let buffer = CryptographicBuffer::CreateFromByteArray(bytes)?;
        let sample = MediaStreamSample::CreateFromBuffer(&buffer, time(from))?;
        sample.SetDuration(time(to - from))?;
        Ok(sample)
    }

    /// Windows cannot go on.
    fn failed(&self, e: Error) -> Result<Stage, Error> {
        let path = self.encoded.as_ref().and_then(|e| e.file.as_ref());
        let (Error::System(_), Some(path)) = (&e, path.map(|f| f.path.clone())) else {
            return Err(e);
        };
        Ok(Stage::Failed(beside(move || {
            Err(is_gone(&path).unwrap_or(e))
        })?))
    }

    /// Windows is done. A thread makes our film of what it has written.
    fn finish(&mut self) -> Result<Stage, Error> {
        let mut encoded = self.encoded.take();
        let file = encoded.as_mut().and_then(|e| {
            e.close();
            e.file.take()
        });
        let file = file.ok_or_else(|| Error::Encoder("its file is gone".into()))?;
        let (settings, to) = (self.settings.clone(), self.to.clone());
        let (if_there, finish) = (self.if_there, Arc::clone(&self.finish));
        let work = move || {
            let saved = put_together(&settings, &file, &to, if_there, &finish);
            drop(file);
            // Here and not where there is a window: a folder can have thousands of files, and a drive in a network answers when it likes.
            saved.map(Saved::with_what_was_left)
        };
        Ok(Stage::Finishing(beside(work)?))
    }
}

/// Makes the file that Windows writes into, and gets Windows ready.
fn open_files(
    settings: &Settings,
    shared: &Shared,
    to: &Path,
    if_there: IfThere,
) -> Result<(Encoded, Preparing), Error> {
    if if_there == IfThere::Refuse && to.exists() {
        return Err(there_already());
    }
    // Windows may not say how much there is, as for some network drives. Then it is tried.
    if let Some(free) = to.parent().and_then(free_room) {
        enough(settings, free)?;
    }
    let (part, file) = Part::new(to, Working::Encoding)?;
    drop(file);
    let name = HSTRING::from(part.path.as_path());
    let mut encoded = Encoded {
        stream: None,
        file: Some(part),
    };
    let mut open = || -> windows::core::Result<_> {
        let stream = FileRandomAccessStream::OpenAsync(&name, FileAccessMode::ReadWrite)?.join()?;
        let stream = stream.cast::<FileRandomAccessStream>()?;
        let stream = encoded.stream.insert(stream);
        prepare(settings, shared, &stream.cast()?)
    };
    let preparing = open().map_err(|e| said(&e))?;
    Ok((encoded, preparing))
}

/// Puts the film together from what Windows has written, waits until it is on the disk, and gives it its name.
fn put_together(
    settings: &Settings,
    encoded: &Part,
    to: &Path,
    if_there: IfThere,
    finish: &Finish,
) -> Result<Saved, Error> {
    let mut from = File::open(&encoded.path)?;
    let (index, places) = index_of(settings, &mut from)?;
    let all: u64 = places.iter().map(|p| p.1).sum();
    finish.of.store(all, Ordering::Relaxed);
    let head = index.head()?;
    let (mut film, file) = Part::new(to, Working::Film)?;
    let mut file = BufWriter::new(file);
    file.write_all(&head)?;
    for (at, bytes) in places {
        from.seek(SeekFrom::Start(at))?;
        let mut left = bytes;
        while left > 0 {
            if finish.verdict.is_stopped() {
                return Err(Error::Cancelled);
            }
            let now = left.min(SLICE);
            if io::copy(&mut (&mut from).take(now), &mut file)? != now {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
            left -= now;
            finish.done.fetch_add(now, Ordering::Relaxed);
        }
    }
    let file = file.into_inner().map_err(io::IntoInnerError::into_error)?;
    // Before it gets its name, which may be that of a good one.
    settle(&file)?;
    drop(file);
    if !finish.verdict.keep() {
        return Err(Error::Cancelled);
    }
    // Every byte is on the disk. From here on nothing can make the film disappear.
    film.is_finished();
    Ok(film.name(to, if_there, head.len() as u64 + all)?)
}

/// The film's index, and where in Windows' file its pictures and its sound are, and how many bytes each has: neighbours as one.
fn index_of(settings: &Settings, from: &mut File) -> Result<(Index, Vec<(u64, u64)>), Error> {
    let wrong = |what: &str| Error::Encoder(what.into());
    let clock = settings.clock();
    let tracks = read_index(&find_index(from)?)?;
    let mut index = Index::new(settings.size, settings.rate);
    // Where it lies, how many bytes, and for a picture its time and whether it is a whole one.
    let mut all = Vec::new();
    for t in tracks {
        match t.kind {
            Kind::Video => {
                index.avc = avc::with_colours(&t.config);
                let pictures = t.samples.iter();
                all.extend(pictures.map(|s| (s.at, s.bytes, Some((s.time, s.key)))));
            }
            Kind::Sound => {
                if t.unit != SAMPLE_RATE {
                    return Err(wrong("the sound has another rate"));
                }
                index.aac = t.config;
                index.delay = PACKET;
                index.samples = clock.samples();
                all.extend(t.samples.iter().map(|s| (s.at, s.bytes, None)));
            }
        }
    }
    all.sort_unstable_by_key(|s| s.0);
    let mut places: Vec<(u64, u64)> = Vec::new();
    for (at, bytes, picture) in all {
        match picture {
            Some((time, key)) => index.picture(bytes, key, time),
            None => index.packet(bytes),
        }
        match places.last_mut() {
            Some(l) if l.0 + l.1 == at => l.1 += u64::from(bytes),
            _ => places.push((at, bytes.into())),
        }
    }
    if index.pictures() as u64 != clock.pictures() {
        return Err(wrong("it left out pictures"));
    }
    if index.aac.is_empty() == settings.sound {
        return Err(wrong("it left out the sound"));
    }
    Ok((index, places))
}

/// Whether a film fits, for as long as it is there twice. The estimate is more than most films need, so there is no reserve.
fn enough(settings: &Settings, free: u64) -> Result<(), Error> {
    let needed = 2 * settings.about_bytes();
    if needed <= free {
        return Ok(());
    }
    Err(Error::NoRoom { needed, free })
}

/// `AsyncStatus` of work that still goes on.
const STARTED: i32 = 0;

impl Encoder for MediaFoundation {
    type Made = Saved;

    fn pixels(&self) -> Pixels {
        Pixels::Nv12
    }

    fn wants_picture(&self) -> bool {
        lock(&self.shared).pictures.ready.len() < PICTURES
    }

    fn wants_sound(&self) -> bool {
        lock(&self.shared).sound.ready.len() < BLOCKS
    }

    fn picture(&mut self, number: u64, pixels: &[u8]) -> Result<(), Error> {
        // In units of 100 ns, each worked out from the picture's number.
        let rate = self.settings.rate;
        let time = |n: u64| {
            (u128::from(n) * 10_000_000 * u128::from(rate.den) / u128::from(rate.num)) as u64
        };
        self.sample(pixels, time(number), time(number + 1))
            .and_then(|s| give(&self.shared, |l| &mut l.pictures, Some(s)))
            .map_err(|e| said(&e))
    }

    fn sound(&mut self, samples: &[[f32; 2]]) -> Result<(), Error> {
        let whole = |v: &f32| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        let bytes: Vec<u8> = samples
            .as_flattened()
            .iter()
            .flat_map(|v| whole(v).to_le_bytes())
            .collect();
        let time = |k: u64| k * 10_000_000 / u64::from(SAMPLE_RATE);
        let from = self.heard;
        self.heard += samples.len() as u64;
        self.sample(&bytes, time(from), time(self.heard))
            .and_then(|s| give(&self.shared, |l| &mut l.sound, Some(s)))
            .map_err(|e| said(&e))
    }

    fn end_of_pictures(&mut self) -> Result<(), Error> {
        give(&self.shared, |l| &mut l.pictures, None).map_err(|e| said(&e))
    }

    fn end_of_sound(&mut self) -> Result<(), Error> {
        give(&self.shared, |l| &mut l.sound, None).map_err(|e| said(&e))
    }

    fn saving(&self) -> Option<(u64, u64)> {
        match &self.stage {
            // Also when it is done: it may have been so quick that nobody has seen the numbers before.
            Stage::Finishing(_) | Stage::Over => {
                let of = |v: &AtomicU64| v.load(Ordering::Relaxed);
                Some((of(&self.finish.done), of(&self.finish.of)))
            }
            _ => None,
        }
    }

    /// Its file grows, also after the last picture.
    fn pulse(&self) -> u64 {
        let stream = self.encoded.as_ref().and_then(|e| e.stream.as_ref());
        let size = stream.and_then(|s| s.Size().ok());
        size.unwrap_or(0) ^ u64::from(matches!(self.stage, Stage::Preparing(_))) << 63
    }

    fn is_encoding(&self) -> bool {
        matches!(self.stage, Stage::Preparing(_) | Stage::Encoding(_))
    }

    fn poll(&mut self) -> Result<Option<Saved>, Error> {
        match &mut self.stage {
            Stage::Opening(o) => {
                if let Some((encoded, preparing)) = answer(o)? {
                    self.encoded = Some(encoded);
                    self.stage = Stage::Preparing(preparing);
                }
            }
            Stage::Preparing(p) => {
                let ready = || -> windows::core::Result<_> {
                    if p.Status()?.0 == STARTED {
                        return Ok(None);
                    }
                    p.GetResults().map(Some)
                };
                if let Some(ready) = ready().map_err(|e| said(&e))? {
                    can(&ready)?;
                    self.stage = Stage::Encoding(ready.TranscodeAsync().map_err(|e| said(&e))?);
                }
            }
            Stage::Encoding(e) => {
                let done = || -> windows::core::Result<bool> {
                    if e.Status()?.0 == STARTED {
                        return Ok(false);
                    }
                    e.GetResults().map(|()| true)
                };
                match done() {
                    Ok(false) => {}
                    Ok(true) => {
                        self.stage = Stage::Over;
                        self.stage = self.finish()?;
                    }
                    Err(e) => self.stage = self.failed(said(&e))?,
                }
            }
            Stage::Finishing(f) | Stage::Failed(f) => {
                if let Some(saved) = answer(f)? {
                    self.stage = Stage::Over;
                    return Ok(Some(saved));
                }
            }
            Stage::Over => return Err(Error::Encoder("it is over already".into())),
        }
        Ok(None)
    }

    fn can_stop(&mut self) -> bool {
        self.finish.verdict.stop()
    }

    fn stop(&mut self) {
        // The thread that opens or finishes the files removes them itself.
        self.finish.verdict.stop();
        match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Preparing(p) => _ = p.Cancel(),
            Stage::Encoding(e) => _ = e.Cancel(),
            _ => {}
        }
        // Windows' threads do not notice while they wait for a picture.
        let _ = self.end_of_pictures();
        let _ = self.end_of_sound();
        // Nobody waits for them: what they still want to write fails, as the file is closed.
        self.encoded = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::tests::some;

    /// Windows cannot write any more in the middle of a film. It is noticed although its queue may stay full, and a disk that has gone is no fault of the encoder.
    #[test]
    #[ignore = "needs Windows' encoder"]
    fn what_windows_cannot_write_ends_the_film() {
        for (is_gone, said) in [
            (false, "The video encoder gave up."),
            (
                true,
                "The video could not be written: its folder can't be reached any more.",
            ),
        ] {
            let e = cannot_write(is_gone).to_string();
            assert!(e.starts_with(said), "{e}");
        }
    }

    fn cannot_write(and_is_gone: bool) -> Error {
        let s = Settings {
            size: (640, 360),
            sound: false,
            ..some()
        };
        let folder = std::env::temp_dir().join(format!("tmds-video-lost-{}", std::process::id()));
        std::fs::create_dir(&folder).expect("a folder");
        let mut film =
            MediaFoundation::new(&s, &folder.join("a.mp4"), IfThere::Refuse).expect("a film");
        let picture = vec![128; film.pixels().bytes(s.size)];
        let start = std::time::Instant::now();
        let (mut given, mut is_closed) = (0, false);
        let e = loop {
            match film.poll() {
                Ok(None) => {}
                Ok(Some(_)) => panic!("a film without its file"),
                Err(e) => break e,
            }
            if given < s.clock().pictures() && film.wants_picture() {
                film.picture(given, &picture).expect("a picture");
                given += 1;
                if given == s.clock().pictures() {
                    film.end_of_pictures().expect("the end");
                }
            }
            if given == 100 && !is_closed {
                assert!(matches!(film.stage, Stage::Encoding(_)));
                let encoded = film.encoded.as_mut().expect("its file");
                encoded.close();
                if and_is_gone {
                    let file = encoded.file.as_ref().expect("its file");
                    std::fs::remove_file(&file.path).expect("it is closed");
                }
                is_closed = true;
            }
            assert!(
                start.elapsed().as_secs() < 60,
                "it waits for ever, after {given} pictures"
            );
            std::thread::yield_now();
        };
        assert!(is_closed);
        film.stop();
        drop(film);
        assert!(crate::beside::wait_for_all(std::time::Duration::from_secs(
            60
        )));
        assert_eq!(std::fs::read_dir(&folder).expect("the folder").count(), 0);
        std::fs::remove_dir(&folder).expect("the folder");
        e
    }

    #[test]
    fn a_film_that_may_not_fit_is_refused_with_both_numbers() {
        let s = some();
        let needed = 2 * s.about_bytes();
        enough(&s, needed).expect("just enough");
        let e = enough(&s, needed - 1).expect_err("not enough");
        assert!(matches!(e, Error::NoRoom { needed: n, .. } if n == needed));
        assert!(e.to_string().contains("up to 31 MB"), "{e}");
    }
}
