# Films as .mp4 (M19, R7)

How a race becomes a film. The first part is built: `crates/tmds-video`, a library without buttons that knows nothing of the game. Drawing the real race, the
commands `video.get_plan` and `video.export`, and the panel are designed [at the end](#part-2-the-real-race-designed-only).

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
| No AAC | "This browser cannot put sound into an .mp4, so the film will be silent. Chrome and Edge can, on Windows or a Mac. The sound can be saved beside it as a WAV file." (`series::wav`) |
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
wrong. It can be told to make no such pictures (`CODECAPI_AVEncMPVDefaultBPictureCount` = 0 among the video's properties, tried once), but then those films were a quarter larger than the estimate. To be decided with a real race.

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

## Part 2: the real race (designed only)

**A film has a session of its own.** `Session::for_film` takes over the document, the open race and what is known of the ghosts: all of that is in `Arc`s, so it is cheap. Nobody else sends it commands, so the visitor can go on watching, driving
or changing things while the film is made, and nothing of that gets into it. Its clock is only ever put somewhere, and always shows what lies between two steps (`smooth`).

**One picture**, in `FilmRace`, the `PictureSource` in the app:

1. The session's clock goes to `at`. `Session::prepare_looks` says whether lamps, smoke and the wider view of that moment are known. If not, a slice of its jobs runs and the source answers **`NotYet`**, which `Picture` gets as a third kind: in a browser nobody may wait.
2. The camera: `Chase::view(.., smooth)` gives the same view for a moment however it was reached, so a film needs no run-up. Other cameras are a fixed place or go round the car.
3. The cars come from `tmds_session::cars`, moved on between the steps. What the game itself has only in steps stays so: lamps, smoke, signs, display, sky. In slow motion the smoke therefore jumps; that is a later refinement.
4. `Foreground::draws` gets `State::over(.., Audience::Film)`: race display, signs, and the white at the start.
5. All of it becomes a `Frame`, which a `TrackPicture` of the film's own draws into a target of the film's size. Its colour texture goes to `Film`. The track is on the GPU twice while a film is made; how much that is has to be measured first.

**The sound** needs no clock: `Listening` goes from step to step, with a `Chase` of its own for the ears, and begins 300 steps earlier in silence, as after a jump. `Mixer::step` gets the number of samples from outside (`Clock::first_sample_of` of the next step less that of this one) instead of counting them itself.

**What still sits in `TracksView`,** and the order in which it moves out. Each is a step of its own, after which the screen shows the same pictures as before, to the byte (`draw_log`, `picture_tests.rs`):

| | What | Becomes |
|---|---|---|
| 1 | `cars_and_smoke` (`looks.rs`), `start_lamp`, `sky_angle` | functions of the session's `State` and the car's measures |
| 2 | `camera`, `order_origin`, `close`, `clears_black`, haze by camera | a `Shot`: which camera, turned how. The view makes one from its mode and the mouse, a film keeps the one it began with |
| 3 | `over`, with the rule that the display is only there when the camera goes with a car | a function of `State`, `Shot` and `Audience`; the `Holder` for a `TrackPicture` with its renderer, and no more for `Screen` |
| 4 | what `draw` puts together | `Scene::of(state, shot, ..)`, which owns cars, smoke, lines and pictures and lends a `Frame`. View and film both call it: **from here on there are films, without lines and names** |
| 5 | driven lines and trails (`ghost_lines.rs`) | what holds, dresses and renews them, without the panel. A *point* becomes a part of the picture's height, so that a line is as thick in the film as on the screen |
| 6 | names over cars, checkpoint labels, the legend | they are egui's. An egui without a window draws them with the same code into the film's texture, as `test_ui.rs` does today. So they look the same (R7.5), and there is no second way to write text |

Until 5 and 6 are done the panel says that lines and names are left out.

**Where it runs.** On the page's own thread, between frames, for about 10 ms each: the same on the web and on the desktop, whose renderer belongs to that thread. If that proves too slow on the desktop, a thread with a renderer of its own comes later. While somebody drives, the film waits.

**The panel.** A button **Save as video…** beside the playback bar, not while driving. It opens a card:

```
  Save as video
  From  [ the start  v ]   To  [ the finish  v ]      (or: here, where the race stands)
  Size  [ 1920 x 1080 v ]                             (1280 x 720, tall for phones, square)
  [x] With sound
  1:12 long, 110 MB or less, seen through the camera you have now
  > More                                              [ Save video ]
```

- **More:** pictures a second (60, 30), quality, speed (1/4, 1/2, 1, 2), with the countdown, what lies over the picture (race display, names, lines), and *numbered pictures instead*.
- **What `look` says** stands where it matters: beside *With sound*, which is then off and grey, with the WAV file offered.
- **While it is made** a line at the bottom of every page: *Saving a video: 1203 of 4320 pictures, about 20 seconds left*, **Cancel**, on the web *Keep this tab in front*. Closing the program or page asks first.
- **Done:** *Saved as film.mp4*, with **Show in folder**; on the web the download starts. If it got another name, why.
- When the card opens and there are leftovers in the folder used last: *An earlier video was not finished. It takes 3.2 GB.* **Remove it**.

**Order of work:** 1 to 4, then `FilmRace` with pictures only and a film compared with screenshots of the same moments; the sound, compared with the mixer's own output; the commands (`video.get_plan`, `video.export` as a job of the host); the panel; 5; 6.
