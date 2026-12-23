# Films as .mp4 (M19, R7)

How a race becomes a film. The first part is built: `crates/tmds-video`, a library without buttons that knows nothing of the game. Drawing the real race, the
commands `video.get_plan` and `video.export`, and the panel come next.

```
Clock --> PictureSource --> texture --> Reader --> NV12 ----> Encoder --> .mp4
     \--> SoundSource ----> 48 000 samples a second, stereo --/
```

| Part | What it does |
|---|---|
| `clock.rs` | which moment of the race a picture shows, and which samples belong to it |
| `settings.rs` | size, rate, quality, start and end; what cannot be; how big the film gets |
| `film.rs` | the traits `PictureSource`, `SoundSource` and `Encoder`, and `Film`, which leads them; progress and cancelling |
| `gpu.rs`, `nv12.wgsl`, `colour.rs` | reading pictures back without waiting, and their colours |
| `media_foundation.rs` | Windows' encoder |
| `web.rs` | the browser's encoder |
| `mp4/`, `avc.rs` | the file |
| `series.rs` | numbered pictures and a WAV file, where there is no encoder |

## Which encoder

| System | Encoder | State |
|---|---|---|
| Windows | **Media Foundation**, H.264 and AAC, in software | built, tested on Windows 11 |
| Chrome, Edge | **WebCodecs**, H.264 and AAC | built, tested under Windows |
| Firefox | WebCodecs, H.264. It has [no AAC](https://developer.mozilla.org/en-US/docs/Web/API/WebCodecs_API/Codec_selection), so the film is silent | built, tested under Windows, without a GPU |
| Safari | WebCodecs; sound from version 26 on | the same code, **not tested** |
| Browsers under Linux, Android, iOS | WebCodecs, if the browser has H.264. No browser on desktop Linux has AAC; Firefox for Android has no WebCodecs | the same code, **not tested** |
| macOS | VideoToolbox and AVFoundation | designed only |
| Linux | GStreamer, or an `ffmpeg` that the person has | designed only |
| everywhere | numbered PNG pictures and a WAV file | built and tested |

**Windows.** The usual way into Media Foundation (`IMFSinkWriter`) is `unsafe` in Rust, and this project forbids that. The Windows Runtime has a second door to the same
encoders: `MediaStreamSource` and `MediaTranscoder`, which the `windows` crate declares as safe functions. So there is **no `unsafe`**. The crate was in the tree
already, for wgpu. Windows may refuse: the editions with an N in their name have no codecs until Microsoft's free Media Feature Pack is installed.

**Why in software.** `MediaTranscoder` can use the graphics card. On the computer where this was tried, with an AMD and an NVIDIA chip, it refused every size with
`MF_E_TRANSFORM_TYPE_NOT_SET`. Others [report the same](https://stackoverflow.com/questions/79657537/how-to-use-amd-av1-hardware-encoder-with-mediatranscoder) with AMD. The software encoder is fast enough (see *Speed*) and gives everybody
the same film.

**macOS, a proposal.** `objc2-av-foundation` is well kept, but its functions are `unsafe`. The crates `videotoolbox` and `avassetwriter` (MIT or Apache-2.0) have safe
functions, but are young and need Swift to build. Whoever has a Mac should try those two first. If they won't do, a small crate of its own (`tmds-video-mac`) would hold the `unsafe` part, as `tmds-oracle` does for the game's code.

**Linux, a proposal.** The `gstreamer` crate needs development packages for every build, which our Linux builds avoid, and a distribution may come without an encoder for H.264. Better: if
the person has `ffmpeg`, start it as a program of its own, give it the pictures through a pipe, and put its output into our file, as we do with Windows'. Nothing is bundled or downloaded. It means running a program from the person's `PATH`, so it
should be asked for, and it is a question for the owner.

## Licences and patents

This is how we understand it, not legal advice.

- H.264 and AAC are covered by **patents**. For H.264, a [pool](https://www.via-la.com/licensing-programs/avc-h-264) licenses them to those who ship encoders. Most have run out; for the last ones we
  found dates from [2027](https://www.techtimes.com/articles/320983/20260719/last-mpeg-4-visual-patent-expires-today-freeing-divx-xvid-globally.htm) to [2031](https://meta.wikimedia.org/wiki/Have_the_patents_for_H.264_MPEG-4_AVC_expired_yet%3F).
- So **the toolkit contains no encoder** for either. It asks the one that the system or the browser brings, whose makers have dealt with this. For the same reason we don't ship x264 (also GPL), OpenH264 or FFmpeg.
- What we write ourselves is the file around it, and that is only a list of where things are.
- What a visitor does with a film is their own matter. It shows the game, which has owners too.

## The clock

A picture's moment is worked out from its number, never added up:

> step of picture *n* = start + *n* x 33 513 982 / (560 190 x rate)

in whole numbers, as `Moment { step, part, of }`: that step, and `part / of` of the way to the next. Sample *k* uses the same formula with 48 000. So after hours as after a second, picture and sound are apart by half a sample at most. `Clock::first_sample_of(step)`
says where the sound of a step begins. The film has every picture whose moment is before the end. At the rate `UPDATES` each picture is exactly one step.

**Two numbers for the same thing.** The session, the mixer and the driving count 30 631 / 512 steps a second (59.826172), this crate 33 513 982 / 560 190 (59.826098). That is one step in four hours. But a mixer that counts by itself is off by a sample after 17 seconds,
and by 18 after five minutes. So in part 2 the mixer has to take each step's number of samples from `Clock::first_sample_of`.

## From the GPU to the encoder

1. The source draws into a texture and may use it again at once.
2. A shader turns it into **NV12** on the GPU: brightness for each pixel, colour for every 2 x 2. That is what encoders take, and 3 MB instead of 8 come back.
3. Three buffers take turns, so nobody waits for the GPU. `Film::go` does what can be done now and returns `Working`, `Waiting` or `Done`. It runs on a thread, or between the frames of a page.

**Colours** are BT.709, with brightness from 16 to 235, and the file and the stream both say so. We work them out ourselves because others guess: told that its pictures are BT.709, Windows turned those below 720 lines into BT.601 and still wrote BT.709 into the file, and red
became (255, 23, 0). The brightness curve is stated as **sRGB** (`1-13-1`), as that is what a screen's pictures are. Many programs write `1-1-1`, which [Macs show paler](https://academysoftwarefoundation.github.io/EncodingGuidelines/WebColorPreservation.html). In Chrome and Firefox under Windows both look the same.

**Sizes** are even: H.264 cannot say an odd one. An odd size is refused with the next even one, not changed silently. Numbered pictures may be odd.

## The file

One index in front (`ftyp`, `moov`, `mdat`), not fragmented: it plays nearly everywhere, and begins while it is still being loaded. Fragmented files would need no second pass, but older players and some editors
don't take them. Our own writer makes it on every system, because the encoders' own habits differ:

- Windows shows the first picture a picture too late, and so do the times that Firefox gives. Only their **order** is used; the times are ours, exact.
- Every encoder of AAC delays the sound, and Windows and Chrome lose their first packet. So a packet of silence goes first, and an edit list says where the film begins. In a browser the delay is measured with a short sound, as no browser tells it.
- Firefox repeats its description inside the pictures, where it doesn't belong. It is taken out.

There is no day or name in the file.

## Memory, room, cancelling, errors

- **Memory** does not grow with the film. Under Windows the film goes to the disk; in a browser into `Blob`s, which the browser can put there. Only the sound beside numbered pictures is kept, 11 MB a minute.
- **Room:** under Windows two working files lie beside the film until it is done, so it needs about twice its size for a moment. The film gets its name only when it is whole. A file that is there is never replaced unless asked.
- **Cancel** works at any moment. After that, or after an error, nothing is left behind.
- **In a hidden tab** a browser gives a page few turns, and the film nearly stands still. Part 2 has to say so, or make films in a worker.

## What a visitor is told

`look` tries the encoder before anything is promised, since some browsers say yes and then fail. The first time it can take Windows several seconds.

| | |
|---|---|
| All is well | the length, *about* how big, *with sound* |
| No AAC | "This browser cannot put sound into an .mp4, so the film will be silent." The WAV file can be offered beside it |
| No H.264 | "This browser cannot make videos." Then: numbered pictures and the sound, in a folder, or in a browser as one zip file of up to 4 GB |

The size is an upper guess: the test film came out at half of it.

## Speed

1920 x 1080 at 60, the test film drawn in memory and sent to the GPU first, on a desktop with 16 cores that was busy with other work, 2026-12-23:

| | Pictures a second | Memory at most |
|---|---|---|
| Windows, 10 seconds | 284 | 710 MB |
| Windows, 5 minutes | 167 | 735 MB |
| Chrome, headless, 1 minute | 135 | 868 MB for the whole browser, 20 MB of it the program's own |

So a film takes less time than it lasts, before the real race is drawn.

## Tests

`examples/made_up/mod.rs` makes a film that says itself what it shows: each picture has its number on it, eight colours and a strip that flashes every 60 steps, and there is a beep at the same step.

- **Everywhere, also in CI:** the clock, the colours against the standard's formula, the file written and read again, damaged files, and `Film` with an encoder that takes things only when it feels like it. With a GPU: the shader gives the same bytes as the processor.
- **With `ffmpeg`, on Windows:** `cargo test -p tmds-video --release -- --include-ignored`. `ffprobe` and `ffmpeg` look at finished films: every picture's number and exact time, colours, and every beep to the sample. Ten seconds of 1080p60, five minutes, other rates and sizes.
- **In real browsers:** `tests/browser/run.py`, without windows and muted. The browser also plays each film, and the colours have to be those that were drawn. Firefox plays every film with blue off by up to 12 of 255, whoever made it.

`ffmpeg` is only for these tests. The program and CI never need it.
