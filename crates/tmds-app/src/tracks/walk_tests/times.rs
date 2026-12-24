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
