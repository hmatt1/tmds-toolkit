//! How long frames take. These print, and check nothing.

use super::{begin, ui};
use crate::test_gpu::gpu;
use crate::test_ui::{Patience, Window};
use crate::tracks::TracksView;
use crate::tracks::camera::Mode;
use crate::tracks::ghost_tests::rom_view;
use crate::viewers::SourceView;

/// Prints how long a frame takes while three ghosts drive in slow motion, with all of the UI, on the GPU. To compare versions, with
/// `--release -- --ignored --nocapture frame_times`.
#[test]
#[ignore = "prints times, checks nothing"]
fn frame_times() {
    let Some(shared) = gpu("frame_times") else {
        return;
    };
    let mut a = begin(Window::new(Some(&shared), [1000, 760]));
    for text in [
        "Silver",
        "Bronze",
        "Hide ghosts that overlap",
        "Lines",
        "1x",
        "1/4x",
        "Play",
    ] {
        a.click(text, 0);
    }
    let mut all = Vec::new();
    for _ in 0..600 {
        let start = std::time::Instant::now();
        let v = &mut a.v;
        a.w.frame(Vec::new(), |u| ui(v, u));
        all.push(start.elapsed());
    }
    assert!(a.w.text.contains("Pause"), "it plays to the last frame");
    all.sort();
    let mean = all.iter().sum::<std::time::Duration>() / 600;
    println!(
        "frame: median {:?}, mean {mean:?}, 95 % under {:?}",
        all[300], all[570]
    );
}

/// Prints how long a frame of 1920 x 1080 takes with 100 and with 500 ghosts beside the medals on a real track (R4.5), with and without
/// their driven lines, without the list and the bar, which are not made for so many yet: until it is handed to the graphics card, and until
/// that has drawn it. In a quiet moment, with `--release -- --ignored --nocapture a_crowd_of_ghosts_takes`.
#[test]
#[ignore = "needs TMDS_ROM, prints times, checks nothing"]
fn a_crowd_of_ghosts_takes() {
    use tmds_core::ghosts::{Ghost, Medal, MedalGhost};
    use tmds_core::tracks::TrackSource;
    use tmds_session::GhostFile;

    let Some(shared) = gpu("a_crowd_of_ghosts_takes") else {
        return;
    };
    let name = "sta/easy/0";
    let source = TrackSource::parse(name).expect("a race");
    let rom = crate::tracks::rom_tests::rom_source();
    let gold = MedalGhost {
        source,
        medal: Medal::Gold,
    };
    let path = gold.path().expect("a file");
    let bytes = rom.with_views(|_, vfs| vfs.read_path(&path).expect("reads").to_vec());
    let bytes = bytes.expect("the ROM");
    let ghost = Ghost::decode(&bytes).expect("a ghost");
    // In a debug build all of them would only take minutes, and say nothing about how fast it is.
    let crowds = if cfg!(debug_assertions) {
        &[0, 10][..]
    } else {
        &[0, 100, 500]
    };
    for own in crowds.iter().copied() {
        let mut w = Window::new(Some(&shared), [1920, 1080]);
        let mut v = rom_view(&w);
        v.select(name).expect("selects");
        let file = GhostFile::new(source, &bytes, &ghost);
        w.host.shell().session().put_ghosts(vec![file; own]);
        // One after another, so that they are seen in a row.
        for i in 1..=own {
            let set = serde_json::json!({ "ghosts": format!("g{i}"), "offset_steps": i * 8, "skin": i % 13 });
            let who = tmds_session::Caller::Start;
            let done = w.host.shell().session().call(who, "ghosts.set", set);
            done.expect("sets");
        }
        v.playback.show([true; 3]);
        let mut frame = |v: &mut TracksView| {
            w.frame(Vec::new(), |ui| {
                v.screen.load(crate::tracks::LOAD_BUDGET);
                v.step_ghosts(ui.ctx());
                v.viewport(ui);
            });
        };
        v.lines.on = true;
        // The track, then the ghosts, which jobs read, then a line per frame.
        let patience = Patience::new();
        while v.screen.picture.lines.len() < own + 3 {
            frame(&mut v);
            assert_eq!(v.screen.picture.lines.error, None);
            patience.check("the lines");
        }
        assert_eq!(v.screen.picture.lines.len(), own + 3);
        for (mode, detailed, lines) in [
            (Mode::Follow, true, false),
            (Mode::Follow, true, true),
            (Mode::Overview, true, true),
            (Mode::Overview, false, false),
        ] {
            v.set_mode(mode);
            v.lines.on = lines;
            v.playback.detailed = detailed;
            v.playback.seek(900.0);
            v.playback.play();
            for _ in 0..30 {
                frame(&mut v);
            }
            let (mut handed, mut drawn) = (Vec::new(), Vec::new());
            for _ in 0..300 {
                let start = std::time::Instant::now();
                frame(&mut v);
                handed.push(start.elapsed());
                let all = wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: None,
                };
                shared.device.poll(all).expect("the device");
                drawn.push(start.elapsed());
            }
            assert!(v.playback.playing(), "to the last frame");
            let errors = (
                &v.screen.picture.errors.render,
                &v.screen.picture.lines.error,
            );
            assert_eq!(errors, (&None, &None));
            let cars = v.ghost_cars().len();
            handed.sort();
            drawn.sort();
            println!(
                "{cars:3} cars, {mode:?}, {}, lines {lines}: handed over median {:?}, 95 % under {:?}; drawn median {:?}, 95 % under {:?}",
                if detailed { "detailed" } else { "simple" },
                handed[150],
                handed[285],
                drawn[150],
                drawn[285]
            );
        }
    }
}

/// Drives that are all a little different from this one: each beside its way, in its own waves, and up to a fifth slower. They start together, as the attempts of
/// a program that learns do.
fn different_drives(file: &[u8], how_many: usize) -> Vec<Vec<u8>> {
    use tmds_core::ghosts::{CarSample, Ghost, RecordWriter};
    let ghost = Ghost::decode(file).expect("a ghost");
    let records = ghost.records();
    let one = |k: usize| {
        let share = |by: usize| (k * by % 1009) as f64 / 1009.0;
        let (slower, beside, waves) = (1.0 - 0.2 * share(617), share(271) * 8.0 - 4.0, share(431));
        let mut out = file[..ghost.stream_offset()].to_vec();
        let mut w = RecordWriter::default();
        let count = (records.len() as f64 / slower) as usize;
        for i in 0..count {
            let from = ((i as f64 * slower) as usize).min(records.len() - 1);
            let pose = records[from].pose();
            let mut matrix = pose.matrix;
            // Beside the way only once it has begun.
            let out_there = (i as f64 / 300.0).min(1.0);
            let side = (beside + (i as f64 / (60.0 + 200.0 * waves)).sin() * 1.5) * out_there;
            for c in 0..3 {
                matrix.m[3][c] += (f64::from(matrix.m[0][c]) * side) as i32;
            }
            let car = CarSample {
                matrix,
                steering: pose.steering,
                body_roll: pose.body_roll,
                compression: pose.compression,
            };
            out.extend_from_slice(w.write(&car, true).as_bytes());
        }
        let long = (out.len() - ghost.stream_offset()) as u32;
        out[8..12].copy_from_slice(&long.to_le_bytes());
        out
    };
    (0..how_many).map(one).collect()
}

/// Prints where the time and the memory go with a crowd on a real track, each part by itself. In a quiet moment, with
/// `--release -- --ignored --nocapture what_a_crowd_costs`, how many in `CROWDS`, such as `100,500`, and a folder for pictures in `CROWD_PICTURES`.
#[test]
#[ignore = "needs TMDS_ROM, prints times, checks nothing"]
fn what_a_crowd_costs() {
    use std::time::{Duration, Instant};
    use tmds_core::ghosts::{Ghost, GhostRecord, Medal, MedalGhost};
    use tmds_core::tracks::TrackSource;
    use tmds_session::{Caller, Driver, GhostFile, Origin};

    let Some(shared) = gpu("what_a_crowd_costs") else {
        return;
    };
    let name = "sta/easy/0";
    let source = TrackSource::parse(name).expect("a race");
    let rom = crate::tracks::rom_tests::rom_source();
    let gold = MedalGhost {
        source,
        medal: Medal::Gold,
    };
    let path = gold.path().expect("a file");
    let bytes = rom.with_views(|_, vfs| vfs.read_path(&path).expect("reads").to_vec());
    let bytes = bytes.expect("the ROM");
    let crowds: Vec<usize> = std::env::var("CROWDS").map_or(vec![10], |all| {
        all.split(',')
            .map(|n| n.parse().expect("a number"))
            .collect()
    });
    let median = |mut all: Vec<Duration>| {
        all.sort();
        (all[all.len() / 2], all[all.len() * 95 / 100])
    };
    let wait = || {
        let all = wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        };
        shared.device.poll(all).expect("the device");
    };
    for own in crowds {
        assert!(own <= tmds_session::MAX_SHOWN, "no more are shown");
        println!("\n===== {own} ghosts");
        let files = different_drives(&bytes, own);
        let ghosts: Vec<Ghost> = files
            .iter()
            .map(|f| Ghost::decode(f).expect("a ghost"))
            .collect();
        let start = Instant::now();
        let kept: Vec<GhostFile> = files
            .iter()
            .zip(&ghosts)
            .map(|(f, g)| GhostFile::new(source, f, g))
            .collect();
        println!(
            "files made of them (with their hashes): {:?}",
            start.elapsed()
        );
        let records: usize = ghosts.iter().map(|g| g.records().len()).sum();
        let mb = |b: usize| b as f64 / f64::from(1 << 20);
        println!(
            "memory: {records} records; files {:.1} MB, decoded {:.1} MB, distances {:.1} MB, lines on the graphics card about {:.1} MB",
            mb(files.iter().map(Vec::len).sum()),
            mb(records * size_of::<GhostRecord>()),
            mb(records * size_of::<f64>()),
            mb(records * 52),
        );
        let mut w = Window::new(Some(&shared), [1920, 1080]);
        let mut v = rom_view(&w);
        v.select(name).expect("selects");
        for _ in 0..20 {
            w.frame(Vec::new(), |ui| {
                v.screen.load(crate::tracks::LOAD_BUDGET);
                v.viewport(ui);
            });
        }
        let track = v.opened.as_ref().expect("open").track.clone();
        let start = Instant::now();
        let some = ghosts.len().min(200);
        for f in &files[..some] {
            let g = Ghost::decode(f).expect("a ghost");
            Driver::on_track(g, &track, Origin::Brought).expect("of this track");
        }
        println!(
            "reading one on one core: {:?}",
            start.elapsed() / some as u32
        );
        drop((ghosts, files));
        let start = Instant::now();
        w.host.shell().session().put_ghosts(kept);
        println!("into the project: {:?}", start.elapsed());
        let call = |w: &Window, name: &str, params: serde_json::Value| {
            let start = Instant::now();
            let done = w.host.shell().session().call(Caller::Start, name, params);
            done.unwrap_or_else(|e| panic!("{name}: {e}"));
            start.elapsed()
        };
        // The paints: all sixteen are there.
        let paints = call(
            &w,
            "ghosts.set",
            serde_json::json!({ "ghosts": "own", "skin": 3 }),
        );
        println!("one change for all of them: {paints:?}");
        v.playback.show([true; 3]);
        let frame = |w: &mut Window, v: &mut TracksView| {
            w.frame(Vec::new(), |ui| {
                v.screen.load(crate::tracks::LOAD_BUDGET);
                v.step_ghosts(ui.ctx());
                v.viewport(ui);
            });
        };
        let start = Instant::now();
        let (mut frames, mut longest) = (0, Duration::ZERO);
        while !v.playback.state().is_ready() || v.screen.picture.loading.is_some() {
            let one = Instant::now();
            frame(&mut w, &mut v);
            longest = longest.max(one.elapsed());
            frames += 1;
            assert!(start.elapsed().as_secs() < 300, "they are read");
        }
        println!(
            "read in the app: {:?}, {frames} frames, the longest {longest:?}",
            start.elapsed()
        );
        for _ in 0..40 {
            frame(&mut w, &mut v);
        }
        for (mode, detailed, names) in [
            (Mode::Follow, true, true),
            (Mode::Follow, true, false),
            (Mode::Overview, true, false),
            (Mode::Follow, false, false),
        ] {
            v.set_mode(mode);
            v.playback.detailed = detailed;
            v.playback.names = names;
            v.playback.seek(900.0);
            v.playback.play();
            for _ in 0..12 {
                frame(&mut w, &mut v);
            }
            let (mut handed, mut drawn) = (Vec::new(), Vec::new());
            for _ in 0..if own > 1000 { 30 } else { 120 } {
                let start = Instant::now();
                frame(&mut w, &mut v);
                handed.push(start.elapsed());
                wait();
                drawn.push(start.elapsed());
            }
            println!(
                "{mode:?}, detailed {detailed}, names {names}: handed over {:?}, drawn {:?} (median, 95 % under); {:?}",
                median(handed),
                median(drawn),
                v.screen.picture.errors.render
            );
            if let Ok(dir) = std::env::var("CROWD_PICTURES") {
                let gpu = v.screen.gpu.as_ref().expect("a device");
                let target = gpu.target.as_ref().expect("a target");
                let r = &mut gpu.shared.renderer.borrow_mut();
                let img = pollster::block_on(r.read_rgba(target)).expect("reads");
                let name = format!("{dir}/{own}_{mode:?}_{detailed}_{names}.png");
                std::fs::write(name, img.to_png().expect("a picture")).expect("writes");
            }
            let (mut places, mut looks, mut models) = (Vec::new(), Vec::new(), Vec::new());
            let mut count = 0;
            for _ in 0..15 {
                let start = Instant::now();
                let cars = v.cars_in_view();
                places.push(start.elapsed());
                let start = Instant::now();
                let (all, _) = v.cars_and_smoke(&cars);
                looks.push(start.elapsed());
                let eye = v.camera().eye;
                let env = v.playback.env();
                let p = &mut v.screen.picture;
                let light = p.shown.as_ref().expect("shown").plan.config;
                let start = Instant::now();
                let (near, many) = crate::tracks::garage::near_and_many(&all, eye);
                let sorted = crate::tracks::garage::far_first(&near, eye);
                let many = crate::tracks::garage::alike(&many);
                let many: Vec<_> = many.iter().collect();
                p.garage.prepare(light, detailed, &sorted, &many);
                let draws = p.garage.draws(env, light, detailed, (&sorted, eye));
                models.push(start.elapsed());
                count = draws.len() + p.garage.crowds(env, light, &many).len();
            }
            println!(
                "   of that: where they are {:?}, their looks {:?}, their {count} parts {:?}",
                median(places),
                median(looks),
                median(models)
            );
        }
        for d in [false, true] {
            let m = v.screen.picture.garage.model(d);
            println!(
                "triangles of a car, detailed {d}: {:?}",
                m.map(|m| m.triangles())
            );
        }
        v.set_mode(Mode::Follow);
        v.playback.detailed = true;
        // All of the app's page, with the list.
        for open in [false, true] {
            v.list.asked.set(open);
            for _ in 0..6 {
                w.frame(Vec::new(), |u| v.ui(u));
            }
            let mut all = Vec::new();
            for _ in 0..if own > 1000 { 15 } else { 60 } {
                let start = Instant::now();
                w.frame(Vec::new(), |u| v.ui(u));
                wait();
                all.push(start.elapsed());
            }
            println!("the whole page, list asked for {open}: {:?}", median(all));
        }
        let lines = call(&w, "lines.set", serde_json::json!({ "shown": true }));
        println!("lines switched on: {lines:?}");
        let start = Instant::now();
        let mut puts = 0;
        frame(&mut w, &mut v);
        while v.screen.picture.lines.error.is_none() && v.step_lines() {
            puts += 1;
            if start.elapsed().as_secs() > 60 {
                break;
            }
        }
        wait();
        println!(
            "{puts} lines uploaded in {:?}, one in each frame; {:?}",
            start.elapsed(),
            v.screen.picture.lines.error
        );
        for _ in 0..3 {
            frame(&mut w, &mut v);
        }
        let mut all = Vec::new();
        for _ in 0..if own > 1000 { 15 } else { 60 } {
            let start = Instant::now();
            frame(&mut w, &mut v);
            wait();
            all.push(start.elapsed());
        }
        println!(
            "with {} lines: {:?}",
            v.screen.picture.lines.len(),
            median(all)
        );
        let mut all = Vec::new();
        for i in 0..5 {
            let share = 0.4 + f64::from(i) * 0.1;
            all.push(call(
                &w,
                "ghosts.set",
                serde_json::json!({ "ghosts": "all", "opacity": share }),
            ));
        }
        println!("a slider for all of them, one step: {:?}", median(all));
    }
}

/// Tries like those of this pack, so many of them: each has one press a little longer or shorter than its original. Those are other drives from there on, as those of
/// a training are.
pub fn a_larger_pack(
    pack: &tmds_sim::pack::Pack,
    world: &tmds_sim::World,
    tries: usize,
) -> tmds_sim::pack::Pack {
    use tmds_sim::pack::{FINISHED, Pack, Row, Writer};
    let begin = pack.common().beginning.len();
    let one = |k: usize| {
        let i = k * 7919 % pack.rows().len();
        let mut held: Vec<_> = pack.presses(i).collect();
        let at = held.len() * (k * 31 % 97) / 97;
        held[at].1 = if k.is_multiple_of(2) {
            held[at].1 + 2
        } else {
            held[at].1.max(3) - 2
        };
        let mut drive = tmds_sim::Drive::new(world.clone(), tmds_sim::RunStart::default());
        drive.extend(&pack.common().beginning).expect("begins");
        drive.advance(usize::MAX);
        let mut presses = Vec::new();
        'all: for (buttons, updates) in held {
            for _ in 0..updates {
                let before = drive.progress().driven;
                drive.extend(&[buttons]).expect("not too long");
                if drive.advance(1).driven == before {
                    break 'all;
                }
                presses.push((buttons, 1));
                if drive.finish_time().is_some() {
                    break 'all;
                }
            }
        }
        let finish_time = drive.finish_time();
        let state = drive.state_at(begin + presses.len()).expect("driven");
        let row = Row {
            decisions: k as u64 * 1000,
            number: k as u32 + 1,
            finish_time,
            to_finish_m: finish_time.map_or(pack.rows()[i].to_finish_m, |_| Some(0.0)),
            end: if finish_time.is_some() { FINISHED } else { 4 },
            respawns: Row::respawns_of(&state),
            check: world.check_v1(&state),
            ..pack.rows()[i]
        };
        (row, presses)
    };
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let made = std::sync::Mutex::new(std::collections::BTreeMap::new());
    std::thread::scope(|s| {
        for _ in 0..cores {
            s.spawn(|| {
                loop {
                    let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if k >= tries {
                        break;
                    }
                    let one = one(k);
                    made.lock().expect("nobody has failed").insert(k, one);
                }
            });
        }
    });
    let mut writer = Writer::new(pack.common().clone()).expect("a pack");
    for (row, presses) in made.into_inner().expect("nobody has failed").into_values() {
        writer.push(row, presses).expect("a try");
    }
    Pack::read(&writer.to_file().expect("a file")).expect("it was just written")
}

/// Writes packs for `tests/browser/crowds.py` into `TMDS_RENDER_DIR`: `CROWDS` says with how many tries, made from those in `PACK`.
#[test]
#[ignore = "needs TMDS_ROM, PACK and TMDS_RENDER_DIR, writes files"]
fn write_larger_packs() {
    use tmds_sim::pack::{Pack, Writer};

    let read = std::fs::read(std::env::var_os("PACK").expect("PACK")).expect("the file");
    let pack = Pack::read(&read).expect("a pack");
    let dir = std::path::PathBuf::from(std::env::var_os("TMDS_RENDER_DIR").expect("a folder"));
    let w = Window::new(None, [900, 700]);
    let mut v = rom_view(&w);
    let name = pack.common().track.name.clone();
    v.select(&name.expect("one of the game's"))
        .expect("selects");
    let world = w.host.shell().world(pack.common().balloon);
    let world = world.expect("its ground");
    let sizes = std::env::var("CROWDS").expect("CROWDS");
    for n in sizes.split(',').filter_map(|n| n.parse().ok()) {
        let large = a_larger_pack(&pack, &world, n);
        let mut writer = Writer::new(large.common().clone()).expect("a pack");
        for (i, row) in large.rows().iter().enumerate() {
            writer.push(*row, large.presses(i)).expect("a try");
        }
        let file = writer.to_file().expect("a file");
        println!("{n} tries: {} bytes", file.len());
        std::fs::write(dir.join(format!("{n}.ghostpack")), file).expect("writes");
    }
}

/// Prints how soon the tries of a pack are there and how long a picture takes with them. `PACK`: the file of one that was driven on one of the game's tracks;
/// `CROWDS`: also with so many tries made from it. In a quiet moment, with `--release -- --ignored --nocapture what_a_training_costs`.
#[test]
#[ignore = "needs TMDS_ROM and PACK, prints times, checks nothing"]
fn what_a_training_costs() {
    use std::time::Instant;
    use tmds_sim::pack::Pack;

    let Some(shared) = gpu("what_a_training_costs") else {
        return;
    };
    let Ok(file) = std::env::var("PACK") else {
        println!("no PACK is given");
        return;
    };
    let bytes = std::fs::read(file).expect("the file");
    let start = Instant::now();
    let pack = Pack::read(&bytes).expect("a pack");
    println!("{} tries read in {:?}", pack.rows().len(), start.elapsed());
    let name = pack.common().track.name.clone().expect("one of the game's");
    let sizes = std::env::var("CROWDS").unwrap_or_default();
    let sizes = sizes.split(',').filter_map(|n| n.parse::<usize>().ok());
    let mut packs = vec![std::sync::Arc::new(pack)];
    for n in std::iter::once(0).chain(sizes) {
        let mut w = Window::new(Some(&shared), [1920, 1080]);
        w.host = crate::host::Host::new(&w.ctx);
        let mut v = rom_view(&w);
        v.select(&name).expect("selects");
        let frame = |w: &mut Window, v: &mut TracksView| {
            w.frame(Vec::new(), |u| v.ui(u));
        };
        let wait = || {
            let all = wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            };
            shared.device.poll(all).expect("the device");
        };
        let patience = Patience::new();
        while v.screen.picture.loading.is_some() || !v.playback.state().is_ready() {
            frame(&mut w, &mut v);
            patience.check("the track");
        }
        for _ in 0..20 {
            frame(&mut w, &mut v);
        }
        if n > 0 {
            let world = w.host.shell().world(packs[0].common().balloon);
            let start = Instant::now();
            packs.push(a_larger_pack(&packs[0], &world.expect("its ground"), n).into());
            println!("(made in {:?})", start.elapsed());
        }
        let pack = packs.last().expect("one").clone();
        let bytes: usize = pack.rows().iter().map(|r| r.updates as usize).sum();
        println!("\n===== {} tries, {bytes} updates", pack.rows().len());
        let start = Instant::now();
        let studio = v.playback.studio.clone();
        let number = {
            let mut s = w.host.shell().session();
            let number = s.open_crowd("A training", pack).expect("opens");
            s.want_tries(number, tmds_session::MAX_TRIES_SHOWN);
            number
        };
        println!("opened in {:?}", start.elapsed());
        v.set_mode(Mode::Overview);
        let (mut first, mut hundred, mut longest, mut frames) = (None, None, start.elapsed(), 0);
        loop {
            let one = Instant::now();
            frame(&mut w, &mut v);
            wait();
            longest = longest.max(one.elapsed());
            frames += 1;
            let count = studio.read().crowds()[0].count();
            if count.shown > 0 {
                first.get_or_insert(start.elapsed());
            }
            if count.shown >= 100 {
                hundred.get_or_insert(start.elapsed());
            }
            if count.coming == 0 {
                println!("{count:?}");
                break;
            }
            // As a screen with 60 pictures a second.
            std::thread::sleep(std::time::Duration::from_millis(16).saturating_sub(one.elapsed()));
        }
        println!(
            "first {first:?}, 100 {hundred:?}, all {:?}, {frames} pictures, the longest {longest:?}",
            start.elapsed()
        );
        let memory = studio.read().crowds()[0].memory();
        println!("ways: {:.1} MB", memory as f64 / f64::from(1 << 20));
        for lines in [false, true] {
            let look = tmds_session::CrowdLook {
                lines,
                ..Default::default()
            };
            w.host.shell().session().dress_crowd(number, look);
            let start = Instant::now();
            loop {
                frame(&mut w, &mut v);
                let count = v.screen.picture.strands.count();
                let shown = studio.read().crowds()[0].count().shown;
                if !lines || count.0 == shown {
                    if lines {
                        println!("{count:?} lines and points after {:?}", start.elapsed());
                    }
                    break;
                }
            }
            for mode in [Mode::Follow, Mode::Overview] {
                v.set_mode(mode);
                v.playback.seek(600.0);
                v.playback.play();
                for _ in 0..12 {
                    frame(&mut w, &mut v);
                }
                let (mut all, mut places) = (Vec::new(), Vec::new());
                for _ in 0..100 {
                    let start = Instant::now();
                    frame(&mut w, &mut v);
                    wait();
                    all.push(start.elapsed());
                    let start = Instant::now();
                    let eye = v.camera().eye;
                    std::hint::black_box(v.tries_in_view(eye, 3));
                    places.push(start.elapsed());
                }
                all.sort();
                places.sort();
                println!(
                    "lines {lines}, {mode:?}: {:?}, 95 % under {:?}; of that the places {:?}; {:?}",
                    all[50], all[95], places[50], v.screen.picture.errors.render
                );
                if let Ok(dir) = std::env::var("CROWD_PICTURES") {
                    let gpu = v.screen.gpu.as_ref().expect("a device");
                    let target = gpu.target.as_ref().expect("a target");
                    let r = &mut gpu.shared.renderer.borrow_mut();
                    let img = pollster::block_on(r.read_rgba(target)).expect("reads");
                    let name = format!("{dir}/pack_{n}_{mode:?}_{lines}.png");
                    std::fs::write(name, img.to_png().expect("a picture")).expect("writes");
                }
            }
        }
        w.host.shell().session().close_crowd(number);
        packs.truncate(1);
    }
}
