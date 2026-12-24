# Films as .mp4 (M19, R7)

How a race becomes a film. First `crates/tmds-video`, a library without buttons that knows nothing of the game; then [the real race](#part-2-the-real-race), its
commands and its card in the app.

```
Clock --> PictureSource --> texture --> Reader --> NV12 ----> Encoder --> .mp4
     \--> SoundSource ----> 48 000 samples a second, stereo --/
```

| Part | What it does |
|---|---|
| `clock.rs` | which moment of the race a picture shows, and which samples belong to it |
| `settings.rs` | size, rate, quality, speed, start and end; what cannot be; how big the film gets |
| `film.rs` | the traits `PictureSource`, `SoundSource` and `Encoder`, and `Film`, which leads them; progress and cancelling |
| `gpu.rs`, `nv12.wgsl`, `colour.rs` | reading pictures back without waiting, and their colours |
| `media_foundation.rs`, `working.rs` | Windows' encoder, and its files |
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
| macOS | VideoToolbox and AVFoundation | designed only, waits for somebody with a Mac |
| Linux | an `ffmpeg` that the person has | designed only |
| everywhere | numbered PNG pictures and a WAV file | built and tested |

**Windows.** The usual way into Media Foundation (`IMFSinkWriter`) is `unsafe` in Rust, and this project forbids that. The Windows Runtime has a second door to the same
encoders: `MediaStreamSource` and `MediaTranscoder`, which the `windows` crate declares as safe functions. So there is **no `unsafe`**. The crate was in the tree
already, for wgpu. Windows may refuse: the editions with an N in their name have no codecs until Microsoft's free Media Feature Pack is installed.

**Why in software.** `MediaTranscoder` can use the graphics card. On the computer where this was tried, with an AMD and an NVIDIA chip, it refused every size with
`MF_E_TRANSFORM_TYPE_NOT_SET`. Others [report the same](https://stackoverflow.com/questions/79657537/how-to-use-amd-av1-hardware-encoder-with-mediatranscoder) with AMD. The software encoder is fast enough (see *Speed*) and gives everybody
the same film.

**macOS, a proposal.** `objc2-av-foundation` is well kept, but its functions are `unsafe`. The crates `videotoolbox` and `avassetwriter` (MIT or Apache-2.0) have safe
functions, but are young and need Swift to build. Whoever has a Mac should try those two first. If they won't do, a small crate of its own (`tmds-video-mac`) would hold the `unsafe` part, as `tmds-oracle` does for the game's code.

**Linux, decided.** If there is an `ffmpeg` in the person's `PATH`, the toolkit asks once whether it may use it, **with its full path**, and tries it with a short film
before it offers it. It is started as a program of its own, gets the pictures through a pipe, and its output goes into our file, as Windows' does. Nothing is bundled or downloaded. The `gstreamer` crate would need development
packages for every build, which our Linux builds avoid.

## Licences and patents

We are no lawyers, and this is only how we understand it.

- H.264 and AAC are covered by **patents**, each with a pool of its own that licenses them to those who ship encoders: [H.264](https://www.via-la.com/licensing-programs/avc-h-264) and
  [AAC](https://www.via-la.com?p=12415), the latter from the first copy on. Many of the patents have run out; which ones still hold where, we don't know.
- So **the toolkit contains no encoder** for either. It asks the one that the system or the browser brings. For the same reason we don't ship x264 (also GPL), OpenH264 or FFmpeg.
- The licences that come with systems and browsers are often for **personal and non-commercial use**: so say [Microsoft's notice](https://www.microsoft.com/licensing/terms/en-US/product/Notices/MCA) and, in similar words,
  [Chrome's terms](https://www.google.com/chrome/intl/en/eula_text.html). Whoever wants to earn money with films should read them.
- What we write ourselves is the file around it, and that is only a list of where things are.
- A film shows the game, which has owners too.

## The clock

A picture's moment is worked out from its number, never added up:

> step of picture *n* = start + *n* x speed x 30 631 / (512 x rate)

in whole numbers, as `Moment { step, part, of }`: that step, and `part / of` of the way to the next. It is the formula of [session.md](session.md) 6, with the number that the session, the driving and the mixer count with. Sample *k* uses the
same one with 48 000. So after hours as after a second, picture and sound are apart by half a sample at most. `Clock::first_sample_of(step)` says where the sound of a step begins. At the rate `UPDATES` and speed 1 each picture is exactly one step.

- **Pictures lie between steps.** Whoever draws only the step shows one twice about every six seconds at 60 a second. So a source has to draw the moment.
- **Speed** is a fraction from 1/16 to 16. At any other than 1 the film is silent for now, and `look` says so.
- **The film has every picture whose moment is before the end**, and the last one is seen for its whole time. So the sound goes on for up to a picture's length after the end: two steps at 30 pictures a second, one at 60. A
  source that has nothing left leaves silence.
- **At the film's first moment sounds may already be playing.** Whoever makes the sound has to lead up to it.

## From the GPU to the encoder

1. The source draws into a texture and may use it again at once.
2. A shader turns it into **NV12** on the GPU: brightness for each pixel, colour for every 2 x 2. That is what encoders take, and 3 MB instead of 8 come back.
3. Three buffers take turns, so nobody waits for the GPU. `Film::go` does what can be done now and returns `Working`, `Waiting` or `Done`. It runs on a thread, or between the frames of a page.
4. Pictures and sound go to the encoder side by side, and **each ends by itself**. Windows mixes them and waits for whichever is behind. Told only at the very end that no more pictures come, it waited for ever in films of few pictures a second.

**Colours** are BT.709, with brightness from 16 to 235, and the file and the stream both say so. We work them out ourselves because others guess: told that its pictures are BT.709, Windows turned those below 720 lines into BT.601 and still wrote BT.709 into the file, and red
became (255, 23, 0). The brightness curve is stated as **sRGB** (`1-13-1`), as that is what a screen's pictures are. Many programs write `1-1-1`, which [Macs show paler](https://academysoftwarefoundation.github.io/EncodingGuidelines/WebColorPreservation.html). In Chrome and Firefox under Windows both look the same.

**Sizes** are even: H.264 cannot say an odd one. An odd size is refused with the next even one, not changed silently. Numbered pictures may be odd.

## The file

One index in front (`ftyp`, `moov`, `mdat`), not fragmented: it plays nearly everywhere, and begins while it is still being loaded. Fragmented files would need no second pass, but older players and some editors
don't take them. Our own writer makes it on every system, because the encoders' own habits differ:

- Windows shows the first picture a picture too late, and so do the times that Firefox gives. Only their **order** is used; the times are ours, exact.
- Every encoder of AAC delays the sound, and Windows and Chrome lose their first packet. So a packet of silence goes first, and an edit list says where the film begins. In a browser the delay is measured with a short sound, as no browser tells it.
- Firefox repeats its description inside the pictures, where it doesn't belong. It is taken out. Windows doesn't; a test looks.

There is no day or name in the file.

## Memory, room, cancelling, errors

- **Memory** does not grow with the film under Windows, where it goes to the disk. In a browser it goes into `Blob`s, outside of our program. Chrome keeps 2 GB of those in memory and [puts the rest on the disk](https://chromium.googlesource.com/chromium/src/+/master/storage/browser/blob/README.md), up to a tenth of it; on
  Android much less. Firefox keeps all of it in memory. Of numbered pictures the sound is kept until the end, 11 MB a minute.
- **Room under Windows:** two working files lie beside the film until it is done, so twice the estimate has to be free, or it is refused with both numbers.
- **Room in a browser:** a page cannot find out. So a film is refused above an estimate of **2 GB**, which is 21 minutes at 1920 x 1080, 60 a second and *Good*. Chrome can do more. But Firefox had 17 GB of memory in use with a film of 4.9 GB, and
  got stuck at 4 GB when it was to hand it on. And the finished film is **read once more**, piece by piece, before it is handed over: if the
  browser could not keep it, that shows here, and not in a broken download.
- **A finished film is never removed.** If it cannot have its name, because the old one is open in a player or a new one has appeared, it takes the next free one (`film 2.mp4`), and that is said.
- **Cancel** works at any moment. After that, or after an error, nothing is left behind.
- **After a crash** working files stay, perhaps of many GB. `working::leftovers` finds them in a folder, to offer to remove them: only files with our own long ending (`film.mp4.tmds-video-encoding1`) that look like ours and that
  nobody has open. One that turns out to be a whole film is told as such and not removed.
- **Progress** goes on after the last picture: the encoder's rest, then the bytes that are saved. If nothing has moved for 30 seconds, that is said, and the person decides.
- **In a hidden tab** a browser gives a page a turn a second or fewer, and the app, which draws when the browser asks for a picture, may get none at all. The film then stands still. The panel has to say: keep this tab in front.

## What a visitor is told

`look` asks before anything is promised. In a browser it encodes one picture and a short sound, since some browsers say yes and then fail. Under Windows it only has Windows prepare such a film, which finds a missing encoder; one that fails later is an error of the film. The
first time that can take Windows several seconds.

| | |
|---|---|
| All is well | the length, the size *or less*, *with sound* |
| No AAC | "This browser cannot put sound into an .mp4, so the film will be silent. Chrome and Edge can, on Windows or a Mac. The sound can be saved beside it as a WAV file." (`series::Wav`) |
| Slow motion | "Films have sound only at normal speed for now, so this one will be silent." |
| No H.264 | "This browser cannot make videos." Then: numbered pictures and the sound, in a folder, or in a browser as one zip file of up to 4 GB. After five pictures it is worked out whether all of them will fit, and said if not |

The size is an upper guess: the test film came out at half of it, one full of noise at 98 %.

## Speed

1920 x 1080 at 60, the test film drawn in memory and sent to the GPU first, on a desktop with 16 cores that was busy with other work, 2026-12-23:

| | Pictures a second | Memory at most |
|---|---|---|
| Windows, 10 seconds | 284 | 710 MB |
| Windows, 5 minutes | 167 | 735 MB |
| Chrome, headless, 1 minute | 135 | 868 MB for the whole browser, 20 MB of it the program's own |

So a film takes less time than it lasts, before the real race is drawn.

**More than 4 GB,** with pictures full of noise, looked at with `ffmpeg` to the last picture and beep:

| | Film | Size | Of the estimate | Memory at most |
|---|---|---|---|---|
| Windows | 2.5 hours at 2 pictures a second | 4 559 741 767 bytes | 98 % | 0.7 GB |
| Chrome | 33 minutes at 30 a second | 4 938 482 561 bytes | 100 % | 4.0 GB for the whole browser |

**In-between pictures.** At 30 a second and with noise all over the lower half, Windows' encoder, which Firefox uses too, copied some of the pictures between two others from their neighbours, so that they showed the moment before or after. With half as much noise none was
wrong. It can be told to make no such pictures (`CODECAPI_AVEncMPVDefaultBPictureCount` = 0 among the video's properties, tried once), but then those films were a quarter larger than the estimate. With real races it was not needed (see *Checked with real races*).

At the limit for browsers, 13 minutes of the same with 2.0 GB, Chrome had 3.4 GB of memory in use and Firefox 8.7, with the page that tests it.

## Tests

`examples/made_up/mod.rs` makes a film that says itself what it shows: each picture has its number on it, eight colours and a strip that flashes every 60 steps, and there is a beep at the same step.

| | |
|---|---|
| `cargo test -p tmds-video` | everywhere: the clock, the colours against the standard's formula, the file written and read again, damaged files, names and leftovers, and `Film` with an encoder that takes things only when it feels like it |
| `... --test encoder -- --ignored` | needs Windows' encoder: cancelling, names, progress, one picture. CI runs it if its computer has one, and warns if not |
| `... --test gpu --test lost -- --ignored` | needs a GPU, or Windows' stand-in for one: the shader gives the same bytes as the processor; the device is lost in the middle. Without one they fail when asked for, and never pass in silence |
| `... --release -- --include-ignored` | needs `ffmpeg` as well: every picture's number and exact time, colours, and every beep to the sample. One of them makes a film of more than 4 GB and takes ten minutes |
| `tests/browser/run.py` | real browsers, without windows and muted. The browser also plays each film, and the colours have to be those that were drawn. Firefox plays every film with blue off by up to 13 of 255, whoever made it |

`ffmpeg` is only for these tests. The program and CI never need it.

## Part 2: the real race

**Save as video.** beside the playback bar opens a card: from, to, size, with sound, and the rest under **More**. While the film is made a line at the bottom of every page says how far it is, with **Cancel**. The same by command: `video.export`, and `--film` for the desktop app.

| Part | What it does |
|---|---|
| `Session::for_film` (`tmds-session/src/film.rs`) | a copy of the session with the open race, whose clock is only ever put somewhere |
| `Listening::begin_film`, `film_step` (`sounds.rs`) | what is heard, step by step, without a clock |
| `tracks/film.rs` in the app | the race as `PictureSource` and `SoundSource` |
| `tracks/film_card.rs` | the button and the card |
| `films/` | the film that is being made: which encoder, where it goes, progress, the end; `command.rs` answers the commands, `at_start.rs` does `--film` |

**A film has a view of its own.** The first plan was to move everything that draws out of `TracksView`, step by step. Instead a film has a second `TracksView`, with the copied session and without a window: an egui that nobody sees draws it into a
texture of the film's size, as `test_ui.rs` does. So cars, lines, names, labels, the legend and the game's display are those of the screen by construction (R7.5): it is the same code, and nothing can be forgotten. What is there for whoever has a mouse is left out,
and so is the physics lab. What the view needed for that: `Screen`'s renderer is shared by both views, and `TracksView::audience` says who looks.

- **The visitor goes on** watching, driving, opening other tracks. Nothing of that gets into the film: a test makes the same film twice, once with all of that in between, and compares the files.
- **The track is on the graphics card once.** Both views share its models (`Stage::shared`). Only the cars are there twice.
- **A picture is asked for again** (`Picture::NotYet`, `Filled::NotYet`) while something for it is worked out: what the ghosts' tyres and lamps do, a paint, a line. In a browser nobody may wait. The first picture is drawn twice, because there the graphics card tells only later whether all of it fitted.
- **A film's shorter side has 720 points,** whatever its size in pixels and that of the window. So names and lines take the same part of the picture in every film, about as in a window on a desktop.
- **Between the steps** cars, camera and smoke glide. What the game has only in steps stays so: signs, display, sky.
- **The sound** is that of the race, to the sample: a test compares every step with what is heard live, from the start and after a jump. It is mixed at half of what the mixer could do, as loud as the app usually is; the loudest sample of a race was 0.48.
- **It runs on the page's own thread,** about 10 ms between two pictures of the window; 90 ms while the window is hidden. In 7 seconds of filming 6 turns took 20 ms or more, the longest 0.1 s, once. While somebody drives, the film waits.
- **Closing the window or the page asks first,** and leaves nothing behind. Closing the game does not end a film.
- **A silent film** (no AAC, as in Firefox) gets its sound as a WAV file beside it, which is said before it begins. In a browser that is a second download, for which somebody has to click.
- **No name gets into a film** but those over the cars, which can be switched off. The file is called like the track.

**The commands.** `Films::get_plan` and `Films::export` answer them in the app. Whoever lets other programs in takes `to` and `overwrite` out of the parameters, looks at their rights, and gives the path; for `dry_run` they ask for the plan. An answer `not_ready` means: ask again in a moment. A studio without
a window cannot draw and says `needs_app`. The film's job goes on whatever is opened (`Session::begin_film`).

### Checked with real races

| | |
|---|---|
| `cargo test -p tmds-app film` | everywhere, with made-up ghosts: the film's pictures are the screen's to the last bit, with three cameras; the same film twice; names and lines left out; refusals, cancelling, the card by hand. Needs a GPU, or says loudly that it was skipped |
| the same with `TMDS_ROM` and `--include-ignored` | three real tracks against the screen, to the last bit; an .mp4 from Windows' encoder, which `ffmpeg` reads back: every picture is nearer to the one that belongs there than to the one before it, and beeps and engine are where they belong to the sample; `--film` from the command line to the end of the app |
| `crates/tmds-app/tests/browser/films.py` | the whole way of a visitor in Chrome and Edge, without windows and muted: all 1150 pictures and the sound are those of the desktop's film. Once more with the browser's AAC taken away |

| 1280 x 720, 60 a second, with sound, RTX 5070 Ti | Pictures | Time |
|---|---|---|
| Windows | 603 | 6 to 8 s |
| Chrome | 1150 | 5 s |
| Edge | 1150 | 5 to 16 s |

**In-between pictures** (see *Speed*): in a real race Windows copied none from its neighbours, so its encoder keeps them. The estimate of the size was 12 % too high with a car on a detailed track, and is always "or less".

The web version grows by 120 KB, packed (3 %).

### Still open

- **Firefox** offers no graphics adapter without a window here, so nobody has seen the app's own film there. The library's films were tested in it, and the way of a silent film in Chrome.
- **Linux:** the person's `ffmpeg` (see above) is not built. The desktop app offers numbered pictures there, and on a Mac.
- Safari, phones, and computers with little graphics memory have not been tried.
- In slow motion a film is silent.
