//! The browser's own encoders, by way of [WebCodecs](https://www.w3.org/TR/webcodecs/).
//!
//! **Ask first** ([`look`]). Browsers differ in what they have, and some say yes and then fail. So each encoder is tried with one picture
//! or a short sound before the visitor is promised anything.
//!
//! **The sound's delay is measured.** Every encoder of AAC puts some samples before the first one, each another number, and no browser says how many.
//! So a short sound goes through the browser's encoder and decoder, and where it comes out is the delay.
//!
//! The film is collected in pieces that the browser keeps ([`Pieces`]), not in the memory of this program. Whether it could really keep them is only
//! known when they are read: so the whole film is read once before it is handed over ([`Handover`]).
//!
//! `web-sys` has all of this only behind a switch for the whole build, because the standard is still a draft. The few functions used
//! here are declared below.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use js_sys::{Array, Float32Array, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Blob, BlobPropertyBag};

use crate::clock::{Clock, SAMPLE_RATE};
use crate::mp4::Index;
use crate::mp4::write::PACKET;
use crate::series::{Shelf, Zip};
use crate::settings::SOUND_BITS;
use crate::{Encoder, Error, Offer, Pixels, Settings, avc, in_words};

#[wasm_bindgen]
extern "C" {
    type VideoEncoder;
    #[wasm_bindgen(constructor, catch)]
    fn new(init: &Object) -> Result<VideoEncoder, JsValue>;
    #[wasm_bindgen(method, catch)]
    fn configure(this: &VideoEncoder, config: &Object) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch)]
    fn encode(this: &VideoEncoder, frame: &VideoFrame, how: &Object) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch)]
    fn flush(this: &VideoEncoder) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method, catch)]
    fn close(this: &VideoEncoder) -> Result<(), JsValue>;
    #[wasm_bindgen(method, getter, js_name = encodeQueueSize)]
    fn waiting(this: &VideoEncoder) -> u32;

    type VideoFrame;
    #[wasm_bindgen(constructor, catch)]
    fn new(data: &Uint8Array, init: &Object) -> Result<VideoFrame, JsValue>;
    #[wasm_bindgen(method)]
    fn close(this: &VideoFrame);

    type AudioEncoder;
    #[wasm_bindgen(constructor, catch)]
    fn new(init: &Object) -> Result<AudioEncoder, JsValue>;
    #[wasm_bindgen(method, catch)]
    fn configure(this: &AudioEncoder, config: &Object) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch)]
    fn encode(this: &AudioEncoder, data: &AudioData) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch)]
    fn flush(this: &AudioEncoder) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method, catch)]
    fn close(this: &AudioEncoder) -> Result<(), JsValue>;
    #[wasm_bindgen(method, getter, js_name = encodeQueueSize)]
    fn waiting(this: &AudioEncoder) -> u32;

    type AudioDecoder;
    #[wasm_bindgen(constructor, catch)]
    fn new(init: &Object) -> Result<AudioDecoder, JsValue>;
    #[wasm_bindgen(method, catch)]
    fn configure(this: &AudioDecoder, config: &Object) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch)]
    fn decode(this: &AudioDecoder, chunk: &Chunk) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch)]
    fn flush(this: &AudioDecoder) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method, catch)]
    fn close(this: &AudioDecoder) -> Result<(), JsValue>;

    type AudioData;
    #[wasm_bindgen(constructor, catch)]
    fn new(init: &Object) -> Result<AudioData, JsValue>;
    #[wasm_bindgen(method, getter, js_name = numberOfFrames)]
    fn samples(this: &AudioData) -> u32;
    #[wasm_bindgen(method, catch, js_name = copyTo)]
    fn copy_to(this: &AudioData, to: &Float32Array, how: &Object) -> Result<(), JsValue>;
    #[wasm_bindgen(method)]
    fn close(this: &AudioData);

    /// `EncodedVideoChunk` or `EncodedAudioChunk`.
    #[derive(Clone)]
    type Chunk;
    #[wasm_bindgen(method, getter, js_name = byteLength)]
    fn bytes(this: &Chunk) -> u32;
    #[wasm_bindgen(method, getter)]
    fn timestamp(this: &Chunk) -> f64;
    #[wasm_bindgen(method, getter, js_name = type)]
    fn kind(this: &Chunk) -> String;
    #[wasm_bindgen(method, catch, js_name = copyTo)]
    fn copy_to(this: &Chunk, to: &Uint8Array) -> Result<(), JsValue>;
}

/// The largest film that a browser is asked for, by the estimate: 21 minutes at 1920 x 1080, 60 pictures a second and *Good*.
///
/// A page cannot find out how much room there is: browsers tell it made-up numbers, so that nobody is recognised by them. Chrome made a film of 4.9 GB
/// here. But Firefox keeps films in memory, several times over: with that one it had 17 GB, and got stuck at 4 GB when it was to hand it on.
pub const MOST_BYTES: u64 = 2_000_000_000;

/// Pictures that wait for the browser.
const PICTURES: u32 = 4;
/// Blocks of sound that wait.
const BLOCKS: u32 = 48;

/// `{ name: value, ... }`
fn object(fields: &[(&str, JsValue)]) -> Object {
    let o = Object::new();
    for (name, value) in fields {
        // Only a frozen object refuses, and this is a new one.
        let _ = Reflect::set(&o, &(*name).into(), value);
    }
    o
}

/// What a browser says when something fails.
fn words(e: &JsValue) -> String {
    let field = |name: &str| Reflect::get(e, &name.into()).ok()?.as_string();
    let said = field("message").filter(|m| !m.is_empty());
    let said = said.or_else(|| field("name")).or_else(|| e.as_string());
    said.unwrap_or_else(|| "the browser does not say why".into())
}

fn failed(e: JsValue) -> Error {
    Error::System(words(&e))
}

/// The bytes of an `ArrayBuffer`, or of a view of one.
fn bytes_of(v: &JsValue) -> Vec<u8> {
    let at = |name: &str| Reflect::get(v, &name.into()).ok();
    let view = at("buffer").filter(JsValue::is_object);
    let number = |name: &str| at(name).and_then(|n| n.as_f64()).unwrap_or(0.0) as u32;
    match view {
        Some(b) => {
            let (from, long) = (number("byteOffset"), number("byteLength"));
            Uint8Array::new_with_byte_offset_and_length(&b, from, long).to_vec()
        }
        None => Uint8Array::new(v).to_vec(),
    }
}

/// What the browser calls when it has something. It must live as long as the encoder.
struct Calls {
    init: Object,
    _output: Closure<dyn FnMut(JsValue, JsValue)>,
    _error: Closure<dyn FnMut(JsValue)>,
}

fn calls(
    output: impl FnMut(JsValue, JsValue) + 'static,
    mut error: impl FnMut(String) + 'static,
) -> Calls {
    let output = Closure::<dyn FnMut(JsValue, JsValue)>::new(output);
    let error = Closure::<dyn FnMut(JsValue)>::new(move |e: JsValue| error(words(&e)));
    Calls {
        init: object(&[
            ("output", output.as_ref().clone()),
            ("error", error.as_ref().clone()),
        ]),
        _output: output,
        _error: error,
    }
}

/// The encoder's description of what it makes comes with its first piece.
fn description(about: &JsValue) -> Option<Vec<u8>> {
    let config = Reflect::get(about, &"decoderConfig".into()).ok()?;
    let d = Reflect::get(&config, &"description".into()).ok()?;
    d.is_object().then(|| bytes_of(&d))
}

/// The pieces of a file, in the browser's hands: it can put them on the disk, and they are not in the memory of the program, which
/// never gives any back.
#[derive(Default)]
struct Pieces {
    done: Array,
    now: Vec<u8>,
    /// How long each piece is, and its check value.
    sums: Vec<(usize, u32)>,
}

const PIECE: usize = 4 << 20;

impl Pieces {
    fn add(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        self.now.extend_from_slice(bytes);
        if self.now.len() >= PIECE {
            self.close()?;
        }
        Ok(())
    }

    fn close(&mut self) -> Result<(), JsValue> {
        let bytes = Array::of1(&Uint8Array::from(&self.now[..]));
        let piece = Blob::new_with_u8_array_sequence(&bytes)?;
        self.done.push(&piece);
        let sum = crc32fast::hash(&self.now);
        self.sums.push((self.now.len(), sum));
        self.now.clear();
        Ok(())
    }

    /// All of it as one file, behind `head`. It is read before it is handed over.
    fn file(&mut self, head: &[u8], kind: &str) -> Result<Handover, JsValue> {
        self.close()?;
        let first = Blob::new_with_u8_array_sequence(&Array::of1(&Uint8Array::from(head)))?;
        let how = BlobPropertyBag::new();
        how.set_type(kind);
        let all = Array::of1(&first).concat(&self.done);
        let film = Blob::new_with_blob_sequence_and_options(&all, &how)?;
        let mut sums = vec![(head.len(), crc32fast::hash(head))];
        sums.append(&mut self.sums);
        Ok(Handover::new(film, sums))
    }
}

/// How far a finished film has been read.
#[derive(Default)]
struct Reading {
    bytes: u64,
    /// It is through, or why it is not.
    end: Option<Result<(), String>>,
}

/// A finished film, while it is read once more and compared with what was put into it.
struct Handover {
    film: Blob,
    of: u64,
    reading: Rc<RefCell<Reading>>,
}

impl Handover {
    fn new(film: Blob, sums: Vec<(usize, u32)>) -> Self {
        let reading: Rc<RefCell<Reading>> = Rc::default();
        spawn_local(read(film.clone(), sums.clone(), Rc::downgrade(&reading)));
        Self {
            film,
            of: sums.iter().map(|s| s.0 as u64).sum(),
            reading,
        }
    }

    fn saving(&self) -> (u64, u64) {
        (self.reading.borrow().bytes, self.of)
    }

    /// The film, once it is known to be good.
    fn poll(&self) -> Result<Option<Blob>, Error> {
        match &self.reading.borrow().end {
            None => Ok(None),
            Some(Ok(())) => Ok(Some(self.film.clone())),
            // Why is for the browser's console.
            Some(Err(_)) => Err(Error::Encoder(
                "the browser could not keep the video, perhaps because its disk or memory is full"
                    .into(),
            )),
        }
    }
}

/// Reads a film piece by piece. Ends early if nobody waits for it any more.
async fn read(film: Blob, sums: Vec<(usize, u32)>, to: Weak<RefCell<Reading>>) {
    let mut at = 0.0;
    let mut end = Ok(());
    for (bytes, sum) in sums {
        if to.strong_count() == 0 {
            return;
        }
        let next = at + bytes as f64;
        let piece = async {
            let piece = film.slice_with_f64_and_f64(at, next)?;
            let read = JsFuture::from(piece.array_buffer()).await?;
            Ok::<_, JsValue>(crc32fast::hash(&Uint8Array::new(&read).to_vec()))
        };
        end = match piece.await {
            Ok(read) if read == sum => Ok(()),
            Ok(_) => Err("it has changed".into()),
            Err(e) => Err(words(&e)),
        };
        if end.is_err() {
            break;
        }
        at = next;
        if let Some(to) = to.upgrade() {
            to.borrow_mut().bytes = at as u64;
        }
    }
    if let Some(to) = to.upgrade() {
        to.borrow_mut().end = Some(end);
    }
}

/// The film so far.
struct Made {
    index: Index,
    data: Pieces,
    error: Option<String>,
    /// Encoders that have given everything.
    flushed: u32,
    /// The pieces they have given.
    chunks: u64,
}

type Shared = Rc<RefCell<Made>>;

fn fail(made: &Shared, why: String) {
    // The first one is the cause.
    made.borrow_mut().error.get_or_insert(why);
}

/// Puts a picture (with its time) or a packet of sound into the film.
fn keep(made: &Shared, chunk: &Chunk, time: Option<f64>) -> Result<(), JsValue> {
    let bytes = Uint8Array::new_with_length(chunk.bytes());
    chunk.copy_to(&bytes)?;
    let mut bytes = bytes.to_vec();
    if time.is_some() {
        bytes = avc::only_picture(bytes);
    }
    let long = bytes.len() as u32;
    let made = &mut *made.borrow_mut();
    made.chunks += 1;
    match time {
        Some(t) => made.index.picture(long, chunk.kind() == "key", t as i64),
        None => made.index.packet(long),
    }
    made.data.add(&bytes)
}

/// What a browser can do with some settings, tried out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub offer: Offer,
    /// The name of the codec, with profile and level.
    codec: String,
    /// Samples that its encoder of AAC puts before the first one.
    delay: u32,
}

fn video_config(s: &Settings, codec: &str) -> Object {
    object(&[
        ("codec", codec.into()),
        ("width", s.size.0.into()),
        ("height", s.size.1.into()),
        ("bitrate", s.video_bits().into()),
        ("framerate", s.rate.as_f64().into()),
        ("latencyMode", "quality".into()),
        ("avc", object(&[("format", "avc".into())]).into()),
    ])
}

fn sound_config() -> Object {
    object(&[
        ("codec", "mp4a.40.2".into()),
        ("sampleRate", SAMPLE_RATE.into()),
        ("numberOfChannels", 2.into()),
        ("bitrate", SOUND_BITS.into()),
        ("aac", object(&[("format", "aac".into())]).into()),
    ])
}

/// A picture for the browser. Times are in millionths of a second, each worked out from the picture's number.
fn frame(s: &Settings, number: u64, nv12: &[u8]) -> Result<VideoFrame, JsValue> {
    let data = Uint8Array::from(nv12);
    let colours = object(&[
        ("primaries", "bt709".into()),
        ("transfer", "iec61966-2-1".into()),
        ("matrix", "bt709".into()),
        ("fullRange", false.into()),
    ]);
    let at = micros(s, number);
    let init = object(&[
        ("format", "NV12".into()),
        ("codedWidth", s.size.0.into()),
        ("codedHeight", s.size.1.into()),
        ("timestamp", at.into()),
        ("duration", (micros(s, number + 1) - at).into()),
        ("colorSpace", colours.into()),
        // Not copied once more.
        ("transfer", Array::of1(&data.buffer()).into()),
    ]);
    VideoFrame::new(&data, &init)
}

fn micros(s: &Settings, number: u64) -> f64 {
    (number as f64 * 1e6 / s.rate.as_f64()).round()
}

fn audio(from: u64, samples: &[[f32; 2]]) -> Result<AudioData, JsValue> {
    let init = object(&[
        ("format", "f32".into()),
        ("sampleRate", SAMPLE_RATE.into()),
        ("numberOfFrames", (samples.len() as u32).into()),
        ("numberOfChannels", 2.into()),
        (
            "timestamp",
            (from as f64 * 1e6 / f64::from(SAMPLE_RATE)).round().into(),
        ),
        ("data", Float32Array::from(samples.as_flattened()).into()),
    ]);
    AudioData::new(&init)
}

/// Whether the browser knows all of these.
fn has(names: &[&str]) -> bool {
    let all = js_sys::global();
    let known = |n: &&str| Reflect::get(&all, &(**n).into()).is_ok_and(|v| v.is_function());
    names.iter().all(known)
}

/// Whether the browser can do this. Everything is tried once, which takes a part of a second. A film above [`MOST_BYTES`] is refused.
pub async fn look(settings: &Settings) -> Choice {
    let fits = not_too_big(&settings.as_far_as_heard());
    if let Err(e) = settings.as_far_as_heard().check().and(fits) {
        return Choice::none(e.to_string());
    }
    look_at_any_size(settings).await
}

impl Choice {
    fn none(why: String) -> Self {
        Self {
            offer: Offer {
                video: false,
                sound: false,
                why: Some(why),
            },
            codec: String::new(),
            delay: 0,
        }
    }
}

/// As [`look`], for somebody who knows that this browser can hold it.
pub async fn look_at_any_size(settings: &Settings) -> Choice {
    let mut choice = Choice {
        offer: Offer {
            video: false,
            sound: false,
            why: None,
        },
        codec: String::new(),
        delay: 0,
    };
    let settings = &settings.as_far_as_heard();
    let level = match settings.check() {
        // Checked: there is one.
        Ok(()) => settings.level().unwrap_or(52),
        Err(e) => {
            choice.offer.why = Some(e.to_string());
            return choice;
        }
    };
    if !has(&["VideoEncoder", "VideoFrame"]) {
        choice.offer.why = Some("This browser cannot make videos.".into());
        return choice;
    }
    // From the best packing to what nearly every encoder has.
    for profile in ["6400", "4d00", "42e0"] {
        let codec = format!("avc1.{profile}{level:02x}");
        if try_pictures(settings, &codec).await.is_ok() {
            choice.codec = codec;
            choice.offer.video = true;
            break;
        }
    }
    if !choice.offer.video {
        choice.offer.why = Some("This browser cannot make an .mp4 of this size and rate.".into());
        return choice;
    }
    if settings.sound {
        let known = has(&["AudioEncoder", "AudioDecoder", "AudioData"]);
        let delay = if known { try_sound().await.ok() } else { None };
        if let Some(delay) = delay {
            choice.delay = delay;
            choice.offer.sound = true;
        } else {
            choice.offer.why = Some(
                "This browser cannot put sound into an .mp4, so the video will be silent. Chrome and Edge can, on Windows or a Mac. The sound can be saved beside it as a WAV file.".into(),
            );
        }
    }
    choice.offer = choice.offer.at_speed(settings);
    choice
}

/// Whether a page may try a film of this length: below [`MOST_BYTES`].
///
/// # Errors
/// [`Error::Invalid`], with both sizes.
pub fn not_too_big(settings: &Settings) -> Result<(), Error> {
    let about = settings.about_bytes();
    if about <= MOST_BYTES {
        return Ok(());
    }
    Err(Error::Invalid {
        field: "to_step",
        why: format!(
            "This video may have up to {}, and in a browser the toolkit makes videos of up to {}. Choose a shorter one or a smaller size, or use the desktop version",
            in_words(about),
            in_words(MOST_BYTES)
        ),
    })
}

/// Encodes one grey picture.
async fn try_pictures(s: &Settings, codec: &str) -> Result<(), JsValue> {
    let got = Rc::new(RefCell::new((false, None)));
    let (a, b) = (Rc::clone(&got), Rc::clone(&got));
    let calls = calls(
        move |_, about| a.borrow_mut().0 |= description(&about).is_some(),
        move |e| b.borrow_mut().1 = Some(e),
    );
    let encoder = VideoEncoder::new(&calls.init)?;
    let run = async {
        encoder.configure(&video_config(s, codec))?;
        let f = frame(s, 0, &vec![128; Pixels::Nv12.bytes(s.size)])?;
        let sent = encoder.encode(&f, &object(&[("keyFrame", true.into())]));
        f.close();
        sent?;
        JsFuture::from(encoder.flush()?).await
    };
    let result = run.await;
    let _ = encoder.close();
    result?;
    match &*got.borrow() {
        (true, None) => Ok(()),
        (_, e) => Err(e.as_deref().unwrap_or("nothing came").into()),
    }
}

/// Where the short sound of [`try_sound`] begins, and how long it is.
const CLICK: (usize, usize) = (5000, 600);

/// Any number from -0.5 to 0.5: a rustle fits onto itself in one place only.
fn rustle(i: usize) -> f32 {
    let mut v = (i as u32 + 1).wrapping_mul(2_654_435_761);
    v ^= v >> 15;
    v = v.wrapping_mul(2_246_822_519);
    v ^= v >> 13;
    v as f32 / u32::MAX as f32 - 0.5
}

/// Sends a short sound through the browser's encoder and decoder. How many samples later it comes out.
async fn try_sound() -> Result<u32, JsValue> {
    let mut all = vec![[0.0; 2]; 16 * PACKET as usize];
    for (i, v) in all[CLICK.0..][..CLICK.1].iter_mut().enumerate() {
        *v = [rustle(i); 2];
    }
    type Packets = (Vec<Chunk>, Option<JsValue>);
    let packets: Rc<RefCell<Packets>> = Rc::default();
    let to = Rc::clone(&packets);
    let encoded = calls(
        move |chunk, about| {
            let mut to = to.borrow_mut();
            to.0.push(chunk.unchecked_into());
            if let Ok(c) = Reflect::get(&about, &"decoderConfig".into())
                && c.is_object()
            {
                to.1.get_or_insert(c);
            }
        },
        // Then `flush` fails too.
        |_| {},
    );
    let encoder = AudioEncoder::new(&encoded.init)?;
    let run = async {
        encoder.configure(&sound_config())?;
        let data = audio(0, &all)?;
        let sent = encoder.encode(&data);
        data.close();
        sent?;
        JsFuture::from(encoder.flush()?).await
    };
    let result = run.await;
    let _ = encoder.close();
    result?;

    let heard: Rc<RefCell<Vec<f32>>> = Rc::default();
    let to = Rc::clone(&heard);
    let decoded = calls(
        move |data, _| {
            let data: AudioData = data.unchecked_into();
            let side = Float32Array::new_with_length(data.samples());
            let how = object(&[("planeIndex", 0.into()), ("format", "f32-planar".into())]);
            if data.copy_to(&side, &how).is_ok() {
                to.borrow_mut().extend(side.to_vec());
            }
            data.close();
        },
        |_| {},
    );
    let decoder = AudioDecoder::new(&decoded.init)?;
    let run = async {
        let (packets, config) = packets.take();
        let config = config.ok_or("the sound is not described")?;
        decoder.configure(config.unchecked_ref())?;
        for p in &packets {
            decoder.decode(p)?;
        }
        JsFuture::from(decoder.flush()?).await
    };
    let result = run.await;
    let _ = decoder.close();
    result?;

    let heard = heard.borrow();
    let fits = |delay: usize| -> f32 {
        let from = heard.get(CLICK.0 + delay..).unwrap_or(&[]);
        let pairs = from.iter().take(CLICK.1).enumerate();
        pairs.map(|(i, v)| v * rustle(i)).sum()
    };
    let best = (0..4 * PACKET as usize).max_by(|a, b| fits(*a).total_cmp(&fits(*b)));
    let full: f32 = (0..CLICK.1).map(|i| rustle(i) * rustle(i)).sum();
    match best {
        Some(b) if fits(b) > full / 2.0 => Ok(b as u32),
        _ => Err("the sound did not come back".into()),
    }
}

/// See the module's text.
pub struct Web {
    settings: Settings,
    clock: Clock,
    video: VideoEncoder,
    sound: Option<AudioEncoder>,
    _calls: [Option<Calls>; 2],
    made: Shared,
    pictures: u64,
    /// Samples given so far, with the silence before them.
    heard: u64,
    /// Pictures from one whole one to the next. Players can jump to those.
    keys: u64,
    /// The finished film, while it is read once more.
    handover: Option<Handover>,
}

impl Web {
    /// `choice`: what [`look`] said to the same settings. Without sound in it the film is silent, and `settings.sound` has to be off.
    ///
    /// # Errors
    /// [`Error::NoEncoder`] if it said no, or the browser has changed its mind.
    pub fn new(settings: &Settings, choice: &Choice) -> Result<Self, Error> {
        settings.check()?;
        let offer = &choice.offer;
        if !offer.video || (settings.sound && !offer.sound) {
            let why = offer.why.clone();
            return Err(Error::NoEncoder(why.unwrap_or_default()));
        }
        let mut index = Index::new(settings.size, settings.rate);
        // As under Windows, the first packet is lost or spoiled in Chrome: a packet of silence goes first.
        index.delay = choice.delay + PACKET;
        let made = Rc::new(RefCell::new(Made {
            index,
            data: Pieces::default(),
            error: None,
            flushed: 0,
            chunks: 0,
        }));

        let (to, errors) = (Rc::clone(&made), Rc::clone(&made));
        let video_calls = calls(
            move |chunk, about| {
                if let Some(d) = description(&about) {
                    to.borrow_mut().index.avc = avc::with_colours(&d);
                }
                let chunk: Chunk = chunk.unchecked_into();
                if let Err(e) = keep(&to, &chunk, Some(chunk.timestamp())) {
                    fail(&to, words(&e));
                }
            },
            move |e| fail(&errors, e),
        );
        let video = VideoEncoder::new(&video_calls.init).map_err(failed)?;
        video
            .configure(&video_config(settings, &choice.codec))
            .map_err(failed)?;

        let (mut sound, mut sound_calls) = (None, None);
        if settings.sound {
            let (to, errors) = (Rc::clone(&made), Rc::clone(&made));
            let calls = calls(
                move |chunk, about| {
                    if let Some(d) = description(&about) {
                        to.borrow_mut().index.aac = d;
                    }
                    if let Err(e) = keep(&to, chunk.unchecked_ref(), None) {
                        fail(&to, words(&e));
                    }
                },
                move |e| fail(&errors, e),
            );
            let encoder = AudioEncoder::new(&calls.init).map_err(failed)?;
            encoder.configure(&sound_config()).map_err(failed)?;
            (sound, sound_calls) = (Some(encoder), Some(calls));
        }
        let mut new = Self {
            settings: settings.clone(),
            clock: settings.clock(),
            video,
            sound,
            _calls: [Some(video_calls), sound_calls],
            made,
            pictures: 0,
            heard: 0,
            keys: (2.0 * settings.rate.as_f64()).ceil() as u64,
            handover: None,
        };
        if settings.sound {
            new.sound(&[[0.0; 2]; PACKET as usize])?;
        }
        Ok(new)
    }

    fn check(&self) -> Result<(), Error> {
        match self.made.borrow_mut().error.take() {
            Some(e) => Err(Error::System(e)),
            None => Ok(()),
        }
    }

    /// Lets go of the encoders. Some computers have only a few.
    fn close(&self) {
        // One that has failed is closed already.
        let _ = self.video.close();
        if let Some(s) = &self.sound {
            let _ = s.close();
        }
    }

    /// Asks an encoder for the rest, and notes when it has come.
    fn flush(&mut self, promise: Result<Promise, JsValue>) -> Result<(), Error> {
        let promise = promise.map_err(failed)?;
        let made = Rc::clone(&self.made);
        spawn_local(async move {
            match JsFuture::from(promise).await {
                Ok(_) => made.borrow_mut().flushed += 1,
                Err(e) => fail(&made, words(&e)),
            }
        });
        Ok(())
    }
}

impl Drop for Web {
    /// The browser must not call what is gone.
    fn drop(&mut self) {
        self.close();
    }
}

impl Encoder for Web {
    /// The film. Hand it to the visitor as a download.
    type Made = Blob;

    fn pixels(&self) -> Pixels {
        Pixels::Nv12
    }

    fn wants_picture(&self) -> bool {
        self.video.waiting() < PICTURES
    }

    fn wants_sound(&self) -> bool {
        // A second ahead of the pictures at most, so that what belongs together lies together in the file.
        let ahead = self.clock.sample_at(self.pictures) + u64::from(SAMPLE_RATE);
        let waiting = self.sound.as_ref().map_or(0, AudioEncoder::waiting);
        self.heard < ahead && waiting < BLOCKS
    }

    fn picture(&mut self, number: u64, pixels: &[u8]) -> Result<(), Error> {
        self.check()?;
        let f = frame(&self.settings, number, pixels).map_err(failed)?;
        let key = number.is_multiple_of(self.keys);
        let sent = self.video.encode(&f, &object(&[("keyFrame", key.into())]));
        f.close();
        self.pictures += 1;
        sent.map_err(failed)
    }

    fn sound(&mut self, samples: &[[f32; 2]]) -> Result<(), Error> {
        self.check()?;
        if let Some(encoder) = &self.sound {
            let data = audio(self.heard, samples).map_err(failed)?;
            let sent = encoder.encode(&data);
            data.close();
            sent.map_err(failed)?;
        }
        self.heard += samples.len() as u64;
        Ok(())
    }

    fn end_of_pictures(&mut self) -> Result<(), Error> {
        self.flush(self.video.flush())
    }

    fn end_of_sound(&mut self) -> Result<(), Error> {
        if self.sound.is_some() {
            self.made.borrow_mut().index.samples = self.clock.samples();
            // Silence, so that the last sound comes out as well where the encoder has a delay (Chrome's and Edge's have none). The film
            // ends before it.
            self.sound(&[[0.0; 2]; 4 * PACKET as usize])?;
        }
        if let Some(p) = self.sound.as_ref().map(AudioEncoder::flush) {
            self.flush(p)?;
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Blob>, Error> {
        self.check()?;
        if let Some(h) = &self.handover {
            return h.poll();
        }
        let made = &mut *self.made.borrow_mut();
        // Each encoder has given everything.
        if made.flushed < 1 + u32::from(self.sound.is_some()) {
            return Ok(None);
        }
        if made.index.pictures() as u64 != self.clock.pictures() {
            return Err(Error::Encoder("it left out pictures".into()));
        }
        let head = made.index.head()?;
        let film = made.data.file(&head, "video/mp4").map_err(failed)?;
        self.close();
        self.handover = Some(film);
        Ok(None)
    }

    fn saving(&self) -> Option<(u64, u64)> {
        self.handover.as_ref().map(Handover::saving)
    }

    fn pulse(&self) -> u64 {
        self.made.borrow().chunks
    }

    fn stop(&mut self) {
        self.close();
        self.handover = None;
        self.made.borrow_mut().data = Pieces::default();
    }
}

/// Numbered pictures and the sound as one zip file, for [`crate::series::Series`].
#[derive(Default)]
pub struct Zipped {
    /// Of all files so far.
    bytes: u64,
    zip: Zip,
    data: Pieces,
    handover: Option<Handover>,
}

impl Shelf for Zipped {
    type Made = Blob;

    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), Error> {
        self.bytes += bytes.len() as u64;
        if self.bytes > MOST_BYTES {
            let most = in_words(MOST_BYTES);
            return Err(Error::Encoder(format!(
                "the pictures are more than {most} together, which is too much for a browser. Choose a shorter video or a smaller size, or use the desktop version"
            )));
        }
        let head = self.zip.file(name, bytes)?;
        self.data.add(&head).map_err(failed)?;
        self.data.add(bytes).map_err(failed)
    }

    fn finish(&mut self) -> Result<Option<Blob>, Error> {
        if let Some(h) = &self.handover {
            return h.poll();
        }
        let end = self.zip.end();
        self.data.add(&end).map_err(failed)?;
        let file = self.data.file(&[], "application/zip").map_err(failed)?;
        self.handover = Some(file);
        Ok(None)
    }

    fn remove(&mut self) {
        *self = Self::default();
    }

    /// As for a film: a browser may keep all of it in memory.
    fn most(&self) -> u64 {
        MOST_BYTES
    }

    fn saving(&self) -> Option<(u64, u64)> {
        self.handover.as_ref().map(Handover::saving)
    }
}
