//! Films of the race on the screen: their pictures against those of the view itself, and their sound against what is heard live. The tests without a ROM
//! use made-up ghosts on a made-up scene. Without a graphics card they say that they were skipped, past the test runner, which hides what tests that pass say.

use eframe::egui;
use tmds_core::ghosts::Medal;
use tmds_session::{GhostsFollow, GhostsSet, PlaybackSeek};
use tmds_video::{Clock, Filled, Moment, Picture, PictureSource, Ratio, SoundSource};

use super::TracksView;
use super::camera::Mode;
use super::film::{FilmOrder, RaceFilm, Shown};
use super::ghost_tests::{frame, rom_view, settle, view};
use super::view_tests::{assert_no_gpu_errors, picture};
use crate::test_gpu::Gpu;
use crate::test_ui::{Patience, Window};
use crate::viewers::SourceView;

const SIZE: (u32, u32) = (640, 360);

fn order() -> FilmOrder {
    FilmOrder {
        size: SIZE,
        rate: Ratio { num: 60, den: 1 },
        countdown: false,
        shown: Shown::default(),
        music: true,
    }
}

fn film(w: &Window, v: &TracksView, order: &FilmOrder) -> RaceFilm {
    v.race_film(&w.ctx, order).unwrap_or_else(|e| panic!("{e}"))
}

/// Exactly at a step, or a part of the way to the next one.
fn at(step: i64, part: u64) -> Moment {
    Moment {
        step,
        part,
        of: 100,
    }
}

pub fn pixels(gpu: &Gpu, film: &RaceFilm, number: u64, at: Moment) -> Vec<u8> {
    let patience = Patience::new();
    let texture = loop {
        match film.pictures().draw(number, at).expect("a picture") {
            Picture::Texture(t) => break t,
            Picture::NotYet => patience.check("the picture"),
            Picture::Rgba(_) => panic!("it is on the GPU"),
        }
    };
    read(gpu, &texture)
}

/// Reads a texture back.
pub(super) fn read(gpu: &Gpu, t: &wgpu::Texture) -> Vec<u8> {
    let row = (4 * t.width()).next_multiple_of(256);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * t.height()),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut orders = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    orders.copy_texture_to_buffer(
        t.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        t.size(),
    );
    gpu.queue.submit([orders.finish()]);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.expect("mapped"));
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("polls");
    let bytes = buffer.slice(..).get_mapped_range().expect("a range");
    let rows = bytes.chunks(row as usize);
    rows.flat_map(|r| r[..4 * t.width() as usize].to_vec())
        .collect()
}

/// How many pixels differ by more than `by` in red, green or blue, in parts of a thousand.
fn differ(a: &[u8], b: &[u8], by: u8) -> f64 {
    assert_eq!(a.len(), b.len());
    let pairs = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
    let other = pairs.filter(|(a, b)| (0..3).any(|k| a[k].abs_diff(b[k]) > by));
    1000.0 * other.count() as f64 / (a.len() / 4) as f64
}

/// Frames of the whole view until all of it is there.
pub fn settle_whole(w: &mut Window, v: &mut TracksView) {
    let patience = Patience::new();
    let mut quiet = 0;
    while quiet < 4 {
        let delay = w.frame(Vec::new(), |ui| v.ui(ui));
        let loads = v.screen.picture.loading.is_some() || !v.playback.state().is_ready();
        let waits = loads || w.host.shell().session().has_work() || delay.is_zero();
        quiet = if waits { 0 } else { quiet + 1 };
        patience.check("a quiet view");
    }
}

/// The view's own picture in a target of the film's size: what the visitor sees, without egui's texts over it.
fn on_the_screen(w: &mut Window, v: &mut TracksView, step: f64) -> Vec<u8> {
    v.playback
        .run(PlaybackSeek::of(tmds_session::Moment::Step(step)));
    let show = |ui: &mut egui::Ui, v: &mut TracksView| {
        let size = egui::vec2(SIZE.0 as f32, SIZE.1 as f32);
        let rect = egui::Rect::from_min_size(ui.max_rect().min, size);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        v.step_ghosts(ui.ctx());
        v.viewport(&mut ui);
    };
    for _ in 0..3 {
        w.frame(Vec::new(), |ui| show(ui, v));
    }
    assert_no_gpu_errors(v);
    let image = picture(v);
    assert_eq!((image.width, image.height), SIZE);
    image.rgba
}

/// Says it where everybody sees it.
fn say_skipped(test: &str, what: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "\n!!!!! SKIPPED {test}: {what} !!!!!");
}

/// The device, or loudly none.
pub fn gpu(test: &str) -> Option<Gpu> {
    let gpu = crate::test_gpu::gpu(test);
    if gpu.is_none() {
        say_skipped(test, "there is no graphics card");
    }
    gpu
}

/// What draws nothing cannot be compared. Then it is said that this part of `test` was skipped.
pub fn draws(gpu: &Gpu, test: &str) -> bool {
    let draws = gpu.adapter.get_info().backend != wgpu::Backend::Noop;
    if !draws {
        say_skipped(test, "its pictures, as this graphics device draws nothing");
    }
    draws
}

/// The view's picture on all of the window, and nothing for whoever has a mouse.
fn on_all_of_it(ui: &mut egui::Ui, v: &mut TracksView) {
    v.has_dragged = true;
    let whole = ui.ctx().content_rect();
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(whole));
    ui.set_clip_rect(whole);
    v.step_ghosts(ui.ctx());
    v.viewport(&mut ui);
}

/// Until all is there, but for clouds, which never rest.
fn settle_with_clouds(w: &mut Window, v: &mut TracksView) {
    let (patience, mut quiet) = (Patience::new(), 0);
    while quiet < 4 {
        w.frame(Vec::new(), |ui| {
            v.ui(ui);
        });
        let loads = v.screen.picture.loading.is_some() || !v.playback.state().is_ready();
        let waits = loads || v.step_ghosts(&w.ctx) || w.host.shell().session().has_work();
        quiet = if waits { 0 } else { quiet + 1 };
        patience.check("the race");
    }
}

/// All of the window as the visitor sees it, but for what is only there for a mouse: names, lines, labels and the game's display over the picture. It has a film's
/// size, and a point is a pixel in both.
fn whole_screen(gpu: &Gpu, w: &mut Window, v: &mut TracksView, step: f64) -> Vec<u8> {
    v.playback
        .run(PlaybackSeek::of(tmds_session::Moment::Step(step)));
    let patience = Patience::new();
    let mut quiet = 0;
    while quiet < 4 {
        let delay = w.frame(Vec::new(), |ui| on_all_of_it(ui, v));
        let waits = delay.is_zero() || w.host.shell().session().has_work();
        quiet = if waits { 0 } else { quiet + 1 };
        patience.check("a quiet picture");
    }
    assert_no_gpu_errors(v);
    read(gpu, w.shot.as_ref().expect("a picture"))
}

/// The film's picture of this moment against the whole window. egui mixes its colours with a little noise on a screen, and not in a film.
fn assert_same(got: &[u8], want: &[u8], what: &str) {
    let off = differ(got, want, 2);
    assert_eq!(off, 0.0, "{what}: that many of 1000 pixels are others");
}

/// With every camera a film has the pictures of the screen, to the last bit, and what the visitor does afterwards changes none of them.
#[test]
fn a_film_shows_what_the_screen_shows() {
    let Some(gpu) = gpu("a_film_shows_what_the_screen_shows") else {
        return;
    };
    let mut w = Window::new(Some(&gpu), [900, 700]);
    let mut v = view(&w);
    v.playback.names = false;
    v.show = [false; 3];
    settle(&mut w, &mut v);
    if !draws(&gpu, "a_film_shows_what_the_screen_shows") {
        return;
    }
    let mut last = Vec::new();
    for mode in [Mode::Follow, Mode::Above, Mode::Overview] {
        v.set_mode(mode);
        let steps = [0.0, 40.0, 200.0];
        let want = steps.map(|s| on_the_screen(&mut w, &mut v, s));
        let f = film(&w, &v, &order());
        // Another ghost, camera and moment on the screen.
        v.playback.run(GhostsFollow::of(Medal::Bronze));
        v.set_mode(Mode::Overview);
        frame(&mut w, &mut v, Vec::new());
        for (i, step) in steps.into_iter().enumerate() {
            let got = pixels(&gpu, &f, i as u64, at(step as i64, 0));
            assert_eq!(differ(&got, &want[i], 0), 0.0, "{mode:?} at {step}");
            assert_ne!(got, last, "{mode:?} at {step}: another picture");
            last = got;
        }
        v.playback.run(GhostsFollow::of(Medal::Gold));
    }
}

/// The whole picture with everything that can lie over it, also between two steps, and of a race in which one has a head start.
#[test]
fn a_film_has_all_that_lies_over_the_picture() {
    let test = "a_film_has_all_that_lies_over_the_picture";
    let Some(gpu) = gpu(test) else {
        return;
    };
    if !draws(&gpu, test) {
        return;
    }
    let mut w = Window::new(Some(&gpu), [1280, 720]);
    let mut v = view(&w);
    settle(&mut w, &mut v);
    v.playback.names = true;
    v.playback.run(tmds_session::LinesSet {
        shown: true.into(),
        ..tmds_session::LinesSet::of()
    });
    v.playback.run(GhostsSet {
        shown: true.into(),
        offset_steps: (-50).into(),
        ..GhostsSet::of(Medal::Silver)
    });
    v.playback.run(tmds_session::PlaybackSet {
        smooth: Some(true),
        ..tmds_session::PlaybackSet::of()
    });
    settle(&mut w, &mut v);
    let order = FilmOrder {
        size: (1280, 720),
        ..order()
    };
    for mode in [Mode::Follow, Mode::Above, Mode::Overview] {
        v.set_mode(mode);
        let f = film(&w, &v, &order);
        for (n, (step, part)) in (0..).zip([(-30, 0), (60, 0), (60, 50), (200, 25)]) {
            let want = whole_screen(&gpu, &mut w, &mut v, f64::from(step) + part as f64 / 100.0);
            let got = pixels(&gpu, &f, n, at(step.into(), part));
            assert_same(&got, &want, &format!("{mode:?} at {step} and {part} %"));
        }
        // The one with the head start is on its way before the others, and no sign counts down for it.
        let want = whole_screen(&gpu, &mut w, &mut v, -20.0);
        assert!(v.playback.state().start_sign().is_none());
        assert_same(&pixels(&gpu, &f, 9, at(-20, 0)), &want, "the head start");
    }
}

/// A scale of the colours that belongs to one ghost says whose it is. Where the names are off it doesn't: not on the screen, and not in a film.
#[test]
fn a_scale_names_nobody_where_the_names_are_off() {
    let test = "a_scale_names_nobody_where_the_names_are_off";
    let Some(gpu) = gpu(test) else {
        return;
    };
    if !draws(&gpu, test) {
        return;
    }
    let mut w = Window::new(Some(&gpu), [1280, 720]);
    let mut v = view(&w);
    let colour = serde_json::json!({ "by": "speed", "range": { "min": 20, "max": 60 } });
    for params in [
        serde_json::json!({ "shown": true }),
        serde_json::json!({ "ghosts": "silver", "colour": colour }),
    ] {
        let shell = w.host.shell();
        let done = shell
            .session()
            .call(tmds_session::Caller::Person, "lines.set", params);
        done.expect("lines");
    }
    v.playback.run(GhostsSet {
        shown: true.into(),
        ..GhostsSet::of(Medal::Silver)
    });
    settle(&mut w, &mut v);
    v.set_mode(Mode::Above);
    let said = "The line of silver";
    let order = FilmOrder {
        size: (1280, 720),
        ..order()
    };
    let without = FilmOrder {
        shown: Shown {
            names: false,
            ..Shown::default()
        },
        ..order
    };
    v.playback.names = true;
    let named = whole_screen(&gpu, &mut w, &mut v, 100.0);
    assert!(w.text.contains(said), "{}", w.text);
    let f = film(&w, &v, &order);
    assert_same(&pixels(&gpu, &f, 0, at(100, 0)), &named, "with names");
    let left_out = film(&w, &v, &without);
    v.playback.names = false;
    let bare = whole_screen(&gpu, &mut w, &mut v, 100.0);
    assert!(
        !w.text.contains(said) && w.text.contains("km/h"),
        "{}",
        w.text
    );
    let f = film(&w, &v, &order);
    assert_same(&pixels(&gpu, &f, 0, at(100, 0)), &bare, "without names");
    let got = pixels(&gpu, &left_out, 0, at(100, 0));
    assert_same(&got, &bare, "names that only the film leaves out");
}

/// The same moment is the same picture however it was reached, and between two steps it is one of its own.
#[test]
fn a_film_is_the_same_twice() {
    let Some(gpu) = gpu("a_film_is_the_same_twice") else {
        return;
    };
    let mut w = Window::new(Some(&gpu), [900, 700]);
    let mut v = view(&w);
    settle(&mut w, &mut v);
    v.set_mode(Mode::Follow);
    let moments = [at(60, 0), at(60, 50), at(61, 0), at(62, 25), at(250, 10)];
    let one = film(&w, &v, &order());
    let first: Vec<_> = (0..)
        .zip(moments)
        .map(|(n, m)| pixels(&gpu, &one, n, m))
        .collect();
    drop(one);
    // The window is hidden, and the race runs.
    v.playback.play();
    SourceView::hide(&mut v);
    let two = film(&w, &v, &order());
    for (n, m) in (0..5_u32).zip(moments).rev() {
        assert!(
            pixels(&gpu, &two, n.into(), m) == first[n as usize],
            "{m:?}"
        );
    }
    if draws(&gpu, "a_film_is_the_same_twice") {
        for (i, a) in first.iter().enumerate() {
            assert!(first[..i].iter().all(|b| a != b), "picture {i}");
        }
    }
}

/// Names, lines and the race display are in the film, unless they are left out.
#[test]
fn what_lies_over_the_picture_can_be_left_out() {
    let Some(gpu) = gpu("what_lies_over_the_picture_can_be_left_out") else {
        return;
    };
    let mut w = Window::new(Some(&gpu), [900, 700]);
    let mut v = view(&w);
    v.playback.names = true;
    v.playback.run(tmds_session::LinesSet {
        shown: true.into(),
        ..tmds_session::LinesSet::of()
    });
    settle(&mut w, &mut v);
    if !draws(&gpu, "what_lies_over_the_picture_can_be_left_out") {
        return;
    }
    v.set_mode(Mode::Above);
    let shot = |shown: Shown| {
        let f = film(&w, &v, &FilmOrder { shown, ..order() });
        pixels(&gpu, &f, 0, at(100, 0))
    };
    let all = Shown::default();
    let whole = shot(all);
    for (what, less) in [
        (
            "names",
            Shown {
                names: false,
                ..all
            },
        ),
        (
            "lines",
            Shown {
                lines: false,
                ..all
            },
        ),
    ] {
        let other = differ(&whole, &shot(less), 8);
        assert!(other > 0.2, "{what}: {other} of 1000");
    }
}

#[test]
fn what_cannot_be_filmed_is_said() {
    let Some(gpu) = gpu("what_cannot_be_filmed_is_said") else {
        return;
    };
    let mut w = Window::new(Some(&gpu), [900, 700]);
    let mut v = view(&w);
    settle(&mut w, &mut v);
    let why = |v: &TracksView| {
        let e = v.race_film(&w.ctx, &order()).err().expect("refused");
        e.message
    };
    for m in Medal::ALL {
        v.playback.run(GhostsSet {
            shown: false.into(),
            ..GhostsSet::of(m)
        });
    }
    assert!(why(&v).contains("no ghost is shown"), "{}", why(&v));
    v.playback.open(None);
    assert!(why(&v).contains("no track"), "{}", why(&v));
}

/// The samples of a film come in any portions, and are the same ones.
#[test]
fn the_sound_does_not_depend_on_who_asks_for_it() {
    let Some(gpu) = gpu("the_sound_does_not_depend_on_who_asks_for_it") else {
        return;
    };
    let mut w = Window::new(Some(&gpu), [900, 700]);
    let mut v = view(&w);
    v.sound = crate::sounds::race::RaceSound::made_up(crate::sounds::output::output());
    settle(&mut w, &mut v);
    // Near enough to hear it.
    v.above.distance = 20.0;
    let rate = Ratio { num: 60, den: 1 };
    let clock = Clock::new(100, 160, rate, Ratio::ONE);
    let mut all = Vec::new();
    for (mode, portion) in [
        (Mode::Follow, 1024),
        (Mode::Follow, 777),
        (Mode::Above, 1024),
    ] {
        v.set_mode(mode);
        let f = film(&w, &v, &order());
        let mut sound = f.sound(clock).expect("a sound");
        let mut out = Vec::new();
        let patience = Patience::new();
        while (out.len() as u64) < clock.samples() {
            let left = clock.samples() as usize - out.len();
            let mut block = vec![[0.0; 2]; portion.min(left)];
            let first = out.len() as u64;
            // The pictures are at another moment meanwhile.
            f.pictures().draw(0, at(130, 0)).expect("a picture");
            match sound.fill(first, &mut block).expect("a sound") {
                Filled::Yes => out.extend(block),
                Filled::NotYet => patience.check("the sound"),
            }
        }
        // The engine sounds from the first sample on, as it did before.
        let loud = |from: usize| out[from..from + 400].iter().any(|s| s[0].abs() > 0.001);
        assert!(loud(0) && loud(20_000), "{mode:?}");
        all.push(out);
    }
    assert!(all[0] == all[1], "whatever the portions");
    assert!(all[0] != all[2], "from above it is another place to listen");
    // It gets quieter to nothing, so that its end does not click.
    let end = &all[0][clock.samples() as usize - 480..];
    let loudest = |s: &[[f32; 2]]| s.iter().flatten().fold(0.0_f32, |m, v| m.max(v.abs()));
    assert!(loudest(&end[470..]) < 0.03 * loudest(&all[0]));
}

/// The sound of a film of these steps, left and right.
fn sound_of(f: &RaceFilm, from: i64, to: i64) -> Vec<[f32; 2]> {
    let clock = Clock::new(from, to, Ratio { num: 60, den: 1 }, Ratio::ONE);
    let mut sound = f.sound(clock).expect("a sound");
    let mut out = vec![[0.0; 2]; clock.samples() as usize];
    let patience = Patience::new();
    while sound.fill(0, &mut out).expect("a sound") == Filled::NotYet {
        patience.check("the sound");
    }
    out
}

/// Only the music is heard on the screen, and in a film as its order says.
fn only_music(v: &mut TracksView) {
    use tmds_session::{Effect, EffectChange, EffectsSet};
    for e in Effect::sounds() {
        let to = EffectChange {
            on: Some(e == Effect::Music),
            ..EffectChange::default()
        };
        v.playback.run(EffectsSet::one(e, to));
    }
}

/// A film from the middle has the music that a race has there which was watched from its start, and not the piece's beginning. `v`: only the music is on.
fn assert_music_from_the_middle(w: &Window, v: &TracksView, from: i64, to: i64) {
    use crate::sounds::mixer::Mixer;
    let of = |music| film(w, v, &FilmOrder { music, ..order() });
    let got = sound_of(&of(true), from, to);
    let silent = sound_of(&of(false), from, to);
    assert!(silent.iter().all(|s| *s == [0.0; 2]), "without music");
    // Watched: the mixer of a device, step by step from the start.
    let env = v.playback.race().expect("a race").env;
    let (_, bank) = v.sound.kit(v.rom.as_ref(), env).expect("the sounds");
    let mut mixer = Mixer::new(bank, 48_000.0, 0.5);
    let music = tmds_session::heard::Heard {
        play: u32::MAX,
        sound: tmds_session::heard::Sound::Music(env),
        volume: 126,
        pan: 0,
        pitch: 0,
    };
    let (mut before, mut watched) = (Vec::new(), Vec::new());
    (0..from).for_each(|_| mixer.step(&[music], &mut before));
    (from..to).for_each(|_| mixer.step(&[music], &mut watched));
    // The film's last samples fade.
    let n = got.len().min(watched.len() / 2) - 600;
    let one = |s: &[f32], shift: isize| -> f64 {
        let pairs = (40..n - 40).map(|i| (got[i][0], s[2 * i.saturating_add_signed(shift)]));
        pairs.map(|(a, b)| f64::from(a * b)).sum()
    };
    let best = (-40..=40).max_by(|a, b| one(&watched, *a).total_cmp(&one(&watched, *b)));
    let best = best.expect("one");
    // The device and the film each round a step to whole samples.
    assert!(best.abs() <= 1, "{best} samples apart");
    let power = |s: &mut dyn Iterator<Item = f32>| s.map(|v| f64::from(v).powi(2)).sum::<f64>();
    let ours = power(&mut (40..n - 40).map(|i| got[i][0]));
    let theirs = power(&mut (40..n - 40).map(|i| watched[2 * i]));
    let like = one(&watched, best) / (ours * theirs).sqrt();
    println!("from step {from}: {like:.4} alike, {best} samples apart");
    assert!(ours > 1.0 && like > 0.98, "{like} {ours}");
}

#[test]
fn a_film_from_the_middle_has_the_music_of_there() {
    let Some(gpu) = gpu("a_film_from_the_middle_has_the_music_of_there") else {
        return;
    };
    let mut w = Window::new(Some(&gpu), [900, 700]);
    let mut v = view(&w);
    v.sound = crate::sounds::race::RaceSound::made_up(crate::sounds::output::output());
    only_music(&mut v);
    settle(&mut w, &mut v);
    for from in [0, 50, 217] {
        assert_music_from_the_middle(&w, &v, from, from + 60);
    }
}

// --- against the ROM ----------------------------------------------------------------------------------------

/// The whole window of a real race with names, lines, signs at the checkpoints, haze and clouds that move by themselves.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_film_of_a_real_race_has_all_that_lies_over_it() {
    let gpu = gpu("a_film_of_a_real_race_has_all_that_lies_over_it").expect("a GPU");
    let mut w = Window::new(Some(&gpu), [1280, 720]);
    let mut v = rom_view(&w);
    v.select("sta/easy/0").expect("a track");
    // Only the skies of the day turn.
    v.set_time_of_day(tmds_core::tracks::TimeOfDay::Day);
    v.playback.names = true;
    v.show[super::picture::MARKERS] = true;
    v.moving_sky = true;
    v.playback.run(tmds_session::LinesSet {
        shown: true.into(),
        ..tmds_session::LinesSet::of()
    });
    v.playback.run(GhostsSet {
        shown: true.into(),
        offset_steps: (-40).into(),
        ..GhostsSet::of(Medal::Silver)
    });
    v.playback.run(tmds_session::PlaybackSet {
        smooth: Some(true),
        ..tmds_session::PlaybackSet::of()
    });
    settle_with_clouds(&mut w, &mut v);
    let order = FilmOrder {
        size: (1280, 720),
        ..order()
    };
    for mode in [Mode::Follow, Mode::Overview] {
        v.set_mode(mode);
        v.haze = [true; 5];
        for (step, part) in [(-20, 0), (90, 0), (400, 50)] {
            let moment = f64::from(step) + part as f64 / 100.0;
            v.playback
                .run(PlaybackSeek::of(tmds_session::Moment::Step(moment)));
            settle_with_clouds(&mut w, &mut v);
            // The clouds rest for the picture: they are where they are when the film begins.
            w.seconds = 0.0;
            for _ in 0..3 {
                w.frame(Vec::new(), |ui| on_all_of_it(ui, &mut v));
            }
            let want = read(&gpu, w.shot.as_ref().expect("a picture"));
            w.seconds = 1.0 / 60.0;
            let f = film(&w, &v, &order);
            let got = pixels(&gpu, &f, 0, at(step.into(), part));
            assert_same(&got, &want, &format!("{mode:?} at {moment}"));
            if mode == Mode::Overview {
                continue;
            }
            if step < 0 {
                // Only whoever wants the countdown gets its sign, and not whoever has a ghost with a head start.
                let countdown = true;
                let with = film(&w, &v, &FilmOrder { countdown, ..order });
                let other = differ(&pixels(&gpu, &with, 0, at(step.into(), part)), &want, 8);
                assert!(other > 1.0, "no sign: {other}");
            }
            // Ten seconds later in the film, at the same moment of the race, only they have moved.
            let later = pixels(&gpu, &f, 600, at(step.into(), part));
            let other = differ(&got, &later, 4);
            assert!(other > 0.5, "clouds at {moment}: {other}");
            let plain = FilmOrder {
                rate: Ratio { num: 30, den: 1 },
                ..order
            };
            let slow = pixels(&gpu, &film(&w, &v, &plain), 300, at(step.into(), part));
            assert_same(&slow, &later, "as fast at 30 pictures a second");
        }
    }
}

/// A real race with every camera of the game: the film's pictures are the screen's.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_film_of_a_real_race_shows_what_the_screen_shows() {
    let Some(gpu) = gpu("a_film_of_a_real_race_shows_what_the_screen_shows") else {
        return;
    };
    for name in ["sta/easy/0", "des/medium/0", "ral/practice/1"] {
        let mut w = Window::new(Some(&gpu), [1200, 800]);
        let mut v = rom_view(&w);
        v.select(name).expect("a track");
        v.playback.names = false;
        v.show = [false; 3];
        settle_whole(&mut w, &mut v);
        for mode in [Mode::Follow, Mode::Above, Mode::Overview] {
            v.set_mode(mode);
            let steps = [90.0, 400.0, 700.0];
            for step in steps {
                // What the ghosts show there is worked out while somebody looks.
                on_the_screen(&mut w, &mut v, step);
                settle_whole(&mut w, &mut v);
            }
            let want = steps.map(|s| on_the_screen(&mut w, &mut v, s));
            let f = film(&w, &v, &order());
            for (n, (step, want)) in (0..).zip(steps.into_iter().zip(want)) {
                let got = pixels(&gpu, &f, n, at(step as i64, 0));
                assert_eq!(differ(&got, &want, 0), 0.0, "{name} {mode:?} at {step}");
            }
        }
    }
}

/// The same with the game's own music: from the start, from 0:07, where a film is that begins two seconds before it in silence, and from later.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_film_of_a_real_race_has_the_music_of_its_moment() {
    let test = "a_film_of_a_real_race_has_the_music_of_its_moment";
    let gpu = gpu(test).expect("a GPU");
    for name in ["sta/practice/0", "ral/practice/1"] {
        let mut w = Window::new(Some(&gpu), [900, 700]);
        let mut v = rom_view(&w);
        v.select(name).expect("a track");
        only_music(&mut v);
        settle_whole(&mut w, &mut v);
        for from in [0, 419, 700] {
            assert_music_from_the_middle(&w, &v, from, from + 180);
        }
    }
}

/// Somebody drives a platform track with the buttons of `tmds-oracle/tests/drives`, and keeps it: two retries, and a third one where X is pressed again at once,
/// so that the car stands where it stood already and the recording does not jump.
pub fn drive_a_platform_track(w: &mut Window, v: &mut TracksView) {
    use super::drive_tests::platform::{drive_of, held};
    use serde_json::json;
    v.select("pla/practice/0").expect("a track");
    settle_whole(w, v);
    let call = |w: &Window, name: &str, params| {
        let mut session = w.host.shell().session();
        let r = session.call(tmds_session::Caller::Person, name, params);
        r.unwrap_or_else(|e| panic!("{name}: {e}"));
    };
    call(w, "drive.start", json!({}));
    let patience = Patience::new();
    while v.playback.state().drive.wheel().is_none() {
        w.frame(Vec::new(), |ui| v.ui(ui));
        patience.check("the car");
    }
    let mut all = drive_of("pla/practice/0");
    let x = all.iter().rposition(|(_, b)| b.iter().any(|b| b == "x"));
    let x = x.expect("it goes back");
    all.splice(x..x, [(1, vec!["x".to_owned()]), (1, vec![])]);
    all.push((40, vec![]));
    for (n, now) in &all {
        call(w, "drive.hold", held(now));
        call(w, "drive.step", json!({ "steps": n }));
    }
    call(w, "drive.stop", json!({ "keep": true }));
    settle_whole(w, v);
}

/// A platform track has its retries in a film where the screen has them: at each step around every X, for a ghost that is watched, and for a run in the editor.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_film_of_a_platform_track_has_its_retries() {
    let test = "a_film_of_a_platform_track_has_its_retries";
    let Some(gpu) = gpu(test) else {
        return;
    };
    let mut w = Window::new(Some(&gpu), [1280, 720]);
    let mut v = rom_view(&w);
    drive_a_platform_track(&mut w, &mut v);
    let run = tmds_session::RunsAdd {
        name: None,
        open: false,
        ..tmds_session::RunsAdd::of(tmds_session::GhostKey::Number(1))
    };
    v.playback.run(run);
    settle_whole(&mut w, &mut v);
    let order = FilmOrder {
        size: (1280, 720),
        ..order()
    };
    let hidden = FilmOrder {
        shown: Shown {
            race_display: false,
            ..Shown::default()
        },
        ..order
    };
    v.set_mode(Mode::Follow);
    for number in [1, 2] {
        let key = tmds_session::GhostKey::Number(number);
        v.playback.run(GhostsFollow::of(key));
        settle_whole(&mut w, &mut v);
        let f = film(&w, &v, &order);
        let without = film(&w, &v, &hidden);
        let mut seen = Vec::new();
        for (n, step) in (0..).zip([600, 1344, 1345, 2000, 3312, 3313, 3314, 3315, 3400, 5000]) {
            let want = whole_screen(&gpu, &mut w, &mut v, f64::from(step));
            let shown = v.playback.state().race_display(None).expect("shown");
            assert!(shown.is_clock_seen && shown.split.is_none(), "{step}");
            seen.push(shown.retries.expect("a platform track"));
            let got = pixels(&gpu, &f, n, at(step.into(), 0));
            assert_same(&got, &want, &format!("g{number} at {step}"));
            // The number is in the picture, and not only the same as nothing.
            let other = differ(&got, &pixels(&gpu, &without, n, at(step.into(), 0)), 8);
            assert!(other > 5.0, "g{number} at {step}: {other}");
        }
        assert_eq!(seen, [0, 0, 1, 1, 1, 2, 2, 3, 3, 3], "g{number}");
    }
}
