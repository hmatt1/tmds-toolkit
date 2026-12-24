//! Films of the race on the screen: their pictures against those of the view itself, and their sound against what is heard live. The tests without a ROM
//! use made-up ghosts on a made-up scene; they are skipped loudly without a GPU adapter.

use eframe::egui;
use tmds_core::ghosts::Medal;
use tmds_session::{GhostsFollow, GhostsSet, PlaybackSeek};
use tmds_video::{Clock, Filled, Moment, Picture, PictureSource, Ratio, SoundSource};

use super::TracksView;
use super::camera::Mode;
use super::film::{FilmOrder, RaceFilm, Shown};
use super::ghost_tests::{frame, rom_view, settle, view};
use super::view_tests::{assert_no_gpu_errors, picture};
use crate::test_gpu::{Gpu, gpu};
use crate::test_ui::{Patience, Window};
use crate::viewers::SourceView;

const SIZE: (u32, u32) = (640, 360);

fn order() -> FilmOrder {
    FilmOrder {
        size: SIZE,
        countdown: false,
        shown: Shown::default(),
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
fn read(gpu: &Gpu, t: &wgpu::Texture) -> Vec<u8> {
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

/// What draws nothing cannot be compared.
pub fn draws(gpu: &Gpu) -> bool {
    gpu.adapter.get_info().backend != wgpu::Backend::Noop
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
    if !draws(&gpu) {
        return;
    }
    let mut last = Vec::new();
    for mode in [Mode::Follow, Mode::Above, Mode::Overview] {
        v.set_mode(mode);
        let steps = [0.0, 40.0, 200.0];
        // From white, which whoever looks at a race that stands does not see.
        let want = steps.map(|s| on_the_screen(&mut w, &mut v, s));
        let f = film(&w, &v, &order());
        // Another ghost, camera and moment on the screen.
        v.playback.run(GhostsFollow::of(Medal::Bronze));
        v.set_mode(Mode::Overview);
        frame(&mut w, &mut v, Vec::new());
        for (i, step) in steps.into_iter().enumerate().skip(1) {
            let got = pixels(&gpu, &f, i as u64, at(step as i64, 0));
            assert_eq!(differ(&got, &want[i], 0), 0.0, "{mode:?} at {step}");
            assert_ne!(got, last, "{mode:?} at {step}: another picture");
            last = got;
        }
        let start = pixels(&gpu, &f, 0, at(0, 0));
        let is_white = |p: &[u8; 4]| p[..3].iter().all(|v| *v > 240);
        // From afar it is no picture of the game, and has no fades.
        let all_white = start.as_chunks::<4>().0.iter().all(is_white);
        assert_eq!(all_white, mode.needs_ghost(), "{mode:?}");
        v.playback.run(GhostsFollow::of(Medal::Gold));
    }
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
    if draws(&gpu) {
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
    if !draws(&gpu) {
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
}

// --- against the ROM ----------------------------------------------------------------------------------------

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
