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
//! **In software only.** Windows would use the graphics card if it were told to. On the one computer where that was tried it refused every
//! size, and a card's encoder that works a little differently would be noticed by nobody. The software one is the same everywhere.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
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

use crate::clock::{Clock, SAMPLE_RATE};
use crate::mp4::write::PACKET;
use crate::mp4::{Index, Kind, find_index, read_index};
use crate::settings::SOUND_BITS;
use crate::{Encoder, Error, Offer, Pixels, Settings, avc};

/// Pictures that wait for Windows. Each has 3 MB at 1920 x 1080.
const PICTURES: usize = 4;
/// Blocks of sound that wait: a second.
const BLOCKS: usize = 48;
/// Bytes copied at once when the film is put together.
const SLICE: u64 = 8 << 20;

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
        // No such class, no such codec, no such encoder.
        0x8004_0154 | 0xC00D_5212 | 0xC00D_A412 => Error::NoEncoder(
            "Windows has none. The editions with an N in their name need Microsoft's free Media Feature Pack"
                .into(),
        ),
        code => Error::Encoder(format!("{} ({code:08X})", e.message())),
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
            why: Some("Windows cannot encode sound here, so the film will be silent.".into()),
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

/// A file of ours that is not finished. It goes when this goes, unless it has got its real name.
struct Part {
    path: PathBuf,
    kept: bool,
}

impl Part {
    /// A new file beside `to`. Nothing that is there already is touched.
    fn new(to: &Path, ending: &str) -> io::Result<(Self, File)> {
        let mut last = io::ErrorKind::AlreadyExists.into();
        for n in 1..100 {
            let mut name = to.as_os_str().to_owned();
            name.push(format!(".{ending}{n}"));
            let path = PathBuf::from(name);
            let mut options = OpenOptions::new();
            match options.read(true).write(true).create_new(true).open(&path) {
                Ok(f) => return Ok((Self { path, kept: false }, f)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = e,
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        if !self.kept {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// The film is put together from what Windows has written.
struct Joining {
    from: File,
    to: BufWriter<File>,
    /// Where the pictures and the sound are, and how many bytes each has: neighbours as one.
    left: VecDeque<(u64, u64)>,
}

enum Stage {
    Preparing(Preparing),
    Encoding(Encoding),
    Joining(Joining),
    Over,
}

/// See the module's text.
pub struct MediaFoundation {
    settings: Settings,
    clock: Clock,
    shared: Shared,
    stage: Stage,
    /// Before the files, so that it is let go before they are removed.
    stream: Option<IRandomAccessStream>,
    /// What Windows writes, and what we make of it.
    encoded: Option<Part>,
    film: Option<Part>,
    to: PathBuf,
    overwrite: bool,
    /// Samples of sound given so far, with the silence before them.
    heard: u64,
}

impl MediaFoundation {
    /// Will make the film `to`. While it works, there are two more files beside it, which need about as much room each.
    ///
    /// # Errors
    /// `to` cannot be written, or it is there already and `overwrite` is not set.
    pub fn new(settings: &Settings, to: &Path, overwrite: bool) -> Result<Self, Error> {
        settings.check()?;
        let to = std::path::absolute(to)?;
        if !overwrite && to.exists() {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
        }
        let (encoded, file) = Part::new(&to, "encoding")?;
        drop(file);
        let shared = Shared::default();
        let open = || -> windows::core::Result<_> {
            let name = HSTRING::from(encoded.path.as_path());
            let stream =
                FileRandomAccessStream::OpenAsync(&name, FileAccessMode::ReadWrite)?.join()?;
            let preparing = prepare(settings, &shared, &stream)?;
            Ok((stream, preparing))
        };
        let (stream, preparing) = open().map_err(|e| said(&e))?;
        let mut new = Self {
            settings: settings.clone(),
            clock: settings.clock(),
            shared,
            stage: Stage::Preparing(preparing),
            stream: Some(stream),
            encoded: Some(encoded),
            film: None,
            to,
            overwrite,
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

    /// Reads what Windows has written, and writes the film's index.
    fn join(&mut self) -> Result<Joining, Error> {
        let wrong = |what: &str| Error::Encoder(what.into());
        let part = self
            .encoded
            .as_ref()
            .ok_or_else(|| wrong("its file is gone"))?;
        let mut from = File::open(&part.path)?;
        let tracks = read_index(&find_index(&mut from)?)?;
        let mut index = Index::new(self.settings.size, self.settings.rate);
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
                    index.samples = self.clock.samples();
                    all.extend(t.samples.iter().map(|s| (s.at, s.bytes, None)));
                }
            }
        }
        all.sort_unstable_by_key(|s| s.0);
        let mut left: VecDeque<(u64, u64)> = VecDeque::new();
        for (at, bytes, picture) in all {
            match picture {
                Some((time, key)) => index.picture(bytes, key, time),
                None => index.packet(bytes),
            }
            match left.back_mut() {
                Some(l) if l.0 + l.1 == at => l.1 += u64::from(bytes),
                _ => left.push_back((at, bytes.into())),
            }
        }
        if index.pictures() as u64 != self.clock.pictures() {
            return Err(wrong("it left out pictures"));
        }
        if index.aac.is_empty() == self.settings.sound {
            return Err(wrong("it left out the sound"));
        }
        let (film, to) = Part::new(&self.to, "part")?;
        self.film = Some(film);
        let mut to = BufWriter::new(to);
        to.write_all(&index.head()?)?;
        Ok(Joining { from, to, left })
    }

    /// Gives the finished film its name.
    fn finish(&mut self, joining: Joining) -> Result<PathBuf, Error> {
        let file = joining
            .to
            .into_inner()
            .map_err(io::IntoInnerError::into_error)?;
        file.sync_all()?;
        drop(file);
        drop(joining.from);
        self.encoded = None;
        if !self.overwrite && self.to.exists() {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
        }
        if let Some(mut film) = self.film.take() {
            std::fs::rename(&film.path, &self.to)?;
            film.kept = true;
        }
        Ok(self.to.clone())
    }

    fn close(&mut self) {
        if let Some(s) = self.stream.take() {
            let _ = s.Close();
        }
    }
}

impl Joining {
    /// Copies a little more. Whether that was all.
    fn go(&mut self) -> Result<bool, Error> {
        let mut room = SLICE;
        while room > 0 {
            let Some((at, bytes)) = self.left.front_mut() else {
                return Ok(true);
            };
            let now = room.min(*bytes);
            self.from.seek(SeekFrom::Start(*at))?;
            let copied = io::copy(&mut (&mut self.from).take(now), &mut self.to)?;
            if copied != now {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
            *at += now;
            *bytes -= now;
            room -= now;
            if *bytes == 0 {
                self.left.pop_front();
            }
        }
        Ok(self.left.is_empty())
    }
}

/// `AsyncStatus` of work that still goes on.
const STARTED: i32 = 0;

impl Encoder for MediaFoundation {
    type Made = PathBuf;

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

    fn end(&mut self) -> Result<(), Error> {
        give(&self.shared, |l| &mut l.pictures, None)
            .and_then(|()| give(&self.shared, |l| &mut l.sound, None))
            .map_err(|e| said(&e))
    }

    fn poll(&mut self) -> Result<Option<PathBuf>, Error> {
        match &mut self.stage {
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
                if done().map_err(|e| said(&e))? {
                    self.close();
                    self.stage = Stage::Over;
                    self.stage = Stage::Joining(self.join()?);
                }
            }
            Stage::Joining(j) => {
                if j.go()?
                    && let Stage::Joining(j) = std::mem::replace(&mut self.stage, Stage::Over)
                {
                    return self.finish(j).map(Some);
                }
            }
            Stage::Over => return Err(Error::Encoder("it is over already".into())),
        }
        Ok(None)
    }

    fn stop(&mut self) {
        match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Preparing(p) => _ = p.Cancel(),
            Stage::Encoding(e) => _ = e.Cancel(),
            _ => {}
        }
        // Windows' threads do not notice while they wait for a picture.
        let _ = self.end();
        // Nobody waits for them: what they still want to write fails, as the file is closed. An open file could be removed on the disks that
        // Windows formats today, but not on every USB stick.
        self.close();
        self.encoded = None;
        self.film = None;
    }
}
