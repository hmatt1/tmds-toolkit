//! The lab on the game's own tracks, in drives of the real game: a drift, a jump and its landing, a crash, a loop. Ignored by default; they fail, never
//! pass, without `TMDS_ROM` and `TMDS_EMULATOR_TRACES`. With `TMDS_PICTURES_OUT`, a folder, the windows are written there to be looked at. They show the
//! game: not for the repository.

use std::path::Path;
use std::time::Duration;

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
use serde_json::{Value as Json, json};
use tmds_session::record::{Phase, StepRecord};
use tmds_session::{Caller, Who, sentences};

use crate::test_gpu::gpu;
use crate::test_ui::{Patience, Window};
use crate::tracks::TracksView;
use crate::tracks::camera::Mode;
use crate::tracks::ghost_tests::rom_view;
use crate::tracks::race_display_tests::buttons_of;
use crate::tracks::view_tests::assert_no_gpu_errors;
use crate::viewers::SourceView as _;

/// As the app is: whoever drives here is the person, or the lab would not be theirs to step in.
const ME: Caller = Caller::Person;

struct Show {
    w: Window,
    v: TracksView,
}

impl Show {
    fn new(shared: &crate::test_gpu::Gpu, track: &str) -> Self {
        let w = Window::new(Some(shared), [1360, 820]);
        let mut v = rom_view(&w);
        v.select(track).expect("selects");
        let mut s = Self { w, v };
        s.settle();
        s
    }

    fn settle(&mut self) {
        let patience = Patience::new();
        let mut calm = 0;
        while calm < 4 {
            let v = &mut self.v;
            let rests = self.w.frame(Vec::new(), |ui| v.ui(ui)) >= Duration::from_secs(1);
            let there = v.screen.picture.loading.is_none() && v.playback.unread() == 0;
            calm = if rests && there { calm + 1 } else { 0 };
            patience.check("rest");
        }
        assert_eq!(self.w.problems, Vec::<String>::new());
    }

    fn call(&self, name: &str, params: Json) -> Json {
        let shell = self.w.host.shell();
        let done = shell.session().call(ME, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// The drive of a trace, up to its end or so many steps.
    fn drive(&mut self, trace: &str, most: usize) {
        self.call("drive.start", json!({}));
        for _ in 0..2000 {
            let v = &mut self.v;
            self.w.frame(Vec::new(), |ui| v.ui(ui));
            if self.v.playback.state().drive.wheel().is_some() {
                break;
            }
        }
        let (first, buttons) = buttons_of(trace, trace);
        self.call("drive.step", json!({ "steps": first }));
        let mut held = Json::Null;
        for b in buttons.into_iter().take(most) {
            if b != held {
                self.call("drive.hold", b.clone());
                held = b;
            }
            if self.call("drive.step", json!({ "steps": 1 }))["driven"] != 1 {
                break;
            }
        }
        self.call(
            "drive.hold",
            json!({ "accelerate": false, "brake": false, "left": false, "right": false }),
        );
        self.v.set_mode(Mode::Follow);
    }

    /// The step of the drive that is the most of something, and looks back at it.
    fn find(&mut self, what: impl Fn(&StepRecord) -> Option<i32>) -> i64 {
        let best = {
            let s = self.v.playback.state();
            let end = s.drive.wheel().expect("drives").step_now();
            let worth = |step: i64| {
                let seen = s.look_into_step(Who::Driver, Some(step)).ok()?;
                Some((what(seen.record()?)?, step))
            };
            (1..=end).filter_map(worth).max().expect("there is one").1
        };
        self.go_back_to(best);
        best
    }

    /// Looks at the car from another side than from behind.
    fn turn(&self, yaw_deg: f64, pitch_deg: f64, distance: f64) {
        let to = json!({ "of": "behind", "yaw_deg": yaw_deg, "pitch_deg": pitch_deg, "distance": distance });
        self.call("camera.set", to);
    }

    fn go_back_to(&self, step: i64) {
        let is = self.call("physics.step", json!({ "steps": 0 }));
        let now = is["step"].as_f64().expect("a step") as i64;
        self.call("physics.step", json!({ "steps": step - now }));
    }

    /// What is said about the step that is shown.
    fn said(&self) -> String {
        let s = self.v.playback.state();
        sentences(&s.look_into().expect("a step")).join(" ")
    }

    fn save_running(&mut self, name: &str) {
        for _ in 0..12 {
            let v = &mut self.v;
            self.w.frame(Vec::new(), |ui| v.ui(ui));
        }
        assert!(!self.v.playback.state().stands());
        self.write(name);
    }

    /// The window as it is painted, written down.
    fn save(&mut self, name: &str) {
        self.settle();
        self.write(name);
    }

    fn write(&mut self, name: &str) {
        assert_no_gpu_errors(&self.v);
        let Some(folder) = std::env::var_os("TMDS_PICTURES_OUT").filter(|v| !v.is_empty()) else {
            return;
        };
        let png = window_png(&mut self.w, &mut self.v);
        std::fs::write(Path::new(&folder).join(format!("{name}.png")), png).expect("written");
        println!(">> {name}: {}", self.said());
    }
}

/// The whole window, painted once more into a picture that can be read.
pub(in crate::tracks) fn window_png(w: &mut Window, v: &mut TracksView) -> Vec<u8> {
    let [width, height] = w.size;
    let rs = w.render_state.clone().expect("a device");
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let target = rs.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: rs.target_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let whole = egui::vec2(width as f32, height as f32);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, whole)),
        time: Some(1.0e6),
        ..Default::default()
    };
    let ctx = w.ctx.clone();
    let mut out = ctx.run_ui(input, |ui| {
        egui::CentralPanel::default().show(ui, |ui| v.ui(ui));
    });
    let jobs = ctx.tessellate(std::mem::take(&mut out.shapes), 1.0);
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [width, height],
        pixels_per_point: 1.0,
    };
    let mut renderer = rs.renderer.write();
    for (id, deltas) in &out.textures_delta.set {
        for delta in deltas {
            renderer.update_texture(&rs.device, &rs.queue, *id, delta);
        }
    }
    out.textures_delta.clear();
    let mut encoder = rs.device.create_command_encoder(&Default::default());
    let mut commands = renderer.update_buffers(&rs.device, &rs.queue, &mut encoder, &jobs, &screen);
    let view = target.create_view(&Default::default());
    let mut pass = encoder
        .begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("window"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        })
        .forget_lifetime();
    renderer.render(&mut pass, &jobs, &screen);
    drop(pass);
    // Rows of 256 bytes or a multiple of that.
    let row = (width * 4).div_ceil(256) * 256;
    let buffer = rs.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("window"),
        size: u64::from(row * height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        size,
    );
    commands.push(encoder.finish());
    rs.queue.submit(commands);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.expect("mapped"));
    let wait = wgpu::PollType::wait_indefinitely();
    rs.device.poll(wait).expect("polls");
    let bytes = buffer.slice(..).get_mapped_range().expect("mapped");
    let rows = bytes.chunks_exact(row as usize);
    let rgba: Vec<u8> = rows
        .flat_map(|r| &r[..(width * 4) as usize])
        .copied()
        .collect();
    let image = tmds_render::RgbaImage {
        width,
        height,
        rgba,
    };
    image.to_png().expect("png")
}

fn show(test: &str, track: &str, trace: &str) -> Option<Show> {
    show_until(test, track, trace, usize::MAX)
}

fn show_until(test: &str, track: &str, trace: &str, most: usize) -> Option<Show> {
    let shared = gpu(test)?;
    let mut s = Show::new(&shared, track);
    s.drive(trace, most);
    s.settle();
    // The keys are shown with the first drive.
    let v = &mut s.v;
    s.w.click("Close", |ui| v.ui(ui));
    s.call("physics.open", json!({}));
    s.settle();
    Some(s)
}

/// What a person sees who has paused in the middle of a drive and opens the lab for the first time.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn as_it_first_opens() {
    let trace = "RallyC4-finish-balloon-0";
    let Some(mut s) = show_until("as_it_first_opens", "ral/medium/3", trace, 900) else {
        return;
    };
    assert!(!s.w.text.contains("Part >"), "{}", s.w.text);
    s.save("0-first-opened");
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn a_drift() {
    let Some(mut s) = show("a_drift", "ral/medium/3", "RallyC4-finish-balloon-0") else {
        return;
    };
    s.find(|r| {
        let f = r.friction?;
        let slides = f.side_speed.abs() > f.side_limit && r.surface.counted >= 0;
        let is_whole = r.car_before().wheels.iter().all(|w| w.touches);
        (slides && is_whole && r.forward_speed > 15 << 12).then_some(f.side_speed.abs())
    });
    assert!(s.said().contains("slides sideways"), "{}", s.said());
    s.save("1-drift");
    s.turn(70.0, 25.0, 1.3);
    s.save("1-drift-from-the-side");
    // The part in which the grip works, with its rules.
    s.call("physics.step_stages", json!({ "stages": -5 }));
    assert_eq!(s.v.playback.state().lab_phase(), Some(Phase::Grip));
    (s.v.lab.parts, s.v.lab.details) = (true, true);
    // Tall enough for the rules.
    s.w.size = [1360, 1500];
    s.save("1-drift-grip");
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn a_jump_and_its_landing() {
    let Some(mut s) = show("a_jump_and_its_landing", "des/easy/0", "DesertB1-finish") else {
        return;
    };
    let landing = s.find(|r| {
        let lands = !r.car_before().on_ground && r.after.car.on_ground;
        lands.then_some(r.car_after(Phase::Move).steps_in_air)
    });
    assert!(s.said().contains("lands after"), "{}", s.said());
    s.turn(60.0, 10.0, 1.6);
    s.save("2-landing");
    s.go_back_to(landing - 12);
    assert!(s.said().contains("No wheel touches"), "{}", s.said());
    s.save("2-jump");
    // As whoever drives sees it.
    s.go_back_to(landing - 170);
    s.call(
        "camera.set",
        json!({ "of": "behind", "yaw_deg": null, "pitch_deg": null, "distance": null }),
    );
    s.call("drive.from_here", json!({}));
    s.call("drive.resume", json!({}));
    s.save_running("6-while-it-runs");
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn a_crash() {
    let Some(mut s) = show("a_crash", "sta/easy/0", "StadiumB1-crash-at-speed") else {
        return;
    };
    s.find(|r| r.corners.iter().map(|c| -c.approach).max());
    assert!(s.said().contains("hits something"), "{}", s.said());
    s.call("physics.set_overlays", json!({ "collision": true }));
    s.turn(-60.0, 25.0, 1.6);
    s.save("3-crash");
    // What it was felt with, and why.
    s.call(
        "physics.set_overlays",
        json!({ "collision": false, "forces": false, "contacts": false, "speed": false, "grip": false, "hit_lines": true }),
    );
    s.v.lab.feels = true;
    s.w.size = [1360, 1300];
    s.save("3-crash-hit-lines");
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn a_loop() {
    let Some(mut s) = show("a_loop", "sta/easy/2", "StadiumB3-finish") else {
        return;
    };
    s.find(|r| r.surface.on_loop.then_some(-r.after.car.body.up[1]));
    assert!(s.said().contains("loop"), "{}", s.said());
    // Whoever drives is on board there. With the lab open the camera is behind the car, whichever one is chosen.
    for camera in ["bumper", "near"] {
        s.call("camera.choose", json!({ "camera": camera }));
        s.call("physics.close", json!({}));
        s.settle();
        // The closed lab shows the end of the drive again, and so the loop has to be looked at anew.
        assert!(!s.v.has_lab());
        s.find(|r| r.surface.on_loop.then_some(-r.after.car.body.up[1]));
        let on_board = {
            let state = s.v.playback.state();
            let w = state.drive.wheel().expect("drives");
            w.seen(state.stage.cameras.camera, false).on_board
        };
        assert!(on_board, "the game's camera is on board there: {camera}");
        s.call("physics.open", json!({}));
        s.settle();
        assert!(s.v.has_lab() && !s.v.on_board, "{camera}");
        let v = s.v.playback.state().driver_sees().expect("drives");
        assert_eq!(v.share, 0.0);
    }
    s.save("4-loop-from-behind");
    s.turn(75.0, 5.0, 1.6);
    s.save("4-loop");
    s.call(
        "physics.set_overlays",
        json!({ "surface": true, "checkpoints": true }),
    );
    s.save("4-loop-surfaces");
}

/// A medal says little, and the lab says so.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_medal_is_only_partly_known() {
    let Some(shared) = gpu("a_medal_is_only_partly_known") else {
        return;
    };
    let mut s = Show::new(&shared, "ral/medium/3");
    s.call("physics.open", json!({}));
    s.settle();
    s.call("playback.seek", json!({ "at": { "step": 700 } }));
    s.settle();
    assert_eq!(s.v.mode, Mode::Follow);
    for text in [
        "partly known",
        "Drive your own",
        "Forces: unknown for this ghost",
    ] {
        assert!(s.w.text.contains(text), "no {text:?}:\n{}", s.w.text);
    }
    assert!(
        s.said().contains("four wheels seem to touch"),
        "{}",
        s.said()
    );
    s.save("5-medal");
}
