//! Pictures of the lines on real tracks, for looking at: `cargo test -p tmds-app --features review-renders -- --ignored
//! write_line_review_renders`, into `TMDS_RENDER_DIR`, which must be outside the repository. The window is painted as the app paints it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
use serde_json::json;
use tmds_core::ghosts::Medal;
use tmds_session::Caller;

use crate::test_gpu::{Gpu, gpu};
use crate::test_ui::{Patience, Window};
use crate::tracks::camera::Mode;
use crate::tracks::ghost_tests::rom_view;
use crate::tracks::view_tests::picture;
use crate::tracks::{Panels, TracksView};
use crate::viewers::SourceView;

pub fn folder() -> PathBuf {
    let dir = match std::env::var_os("TMDS_RENDER_DIR") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => panic!("TMDS_RENDER_DIR is not set (a directory outside the repository)"),
    };
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2);
    let repo = repo
        .and_then(|r| r.canonicalize().ok())
        .expect("the repository");
    std::fs::create_dir_all(&dir).expect("creating TMDS_RENDER_DIR");
    let dir = dir.canonicalize().expect("TMDS_RENDER_DIR");
    assert!(
        !dir.starts_with(&repo),
        "refusing to write into the repository"
    );
    dir
}

struct Show<'g> {
    w: Window,
    v: TracksView,
    gpu: &'g Gpu,
    dir: PathBuf,
}

impl Show<'_> {
    fn settle(&mut self) {
        let patience = Patience::new();
        let mut calm = 0;
        while calm < 4 {
            let v = &mut self.v;
            let rests = self.w.frame(Vec::new(), |ui| v.ui(ui)) == Duration::MAX;
            let there = v.screen.picture.loading.is_none() && v.playback.unread() == 0;
            calm = if rests && there { calm + 1 } else { 0 };
            patience.check("rest");
        }
        assert_eq!(self.w.problems, Vec::<String>::new());
    }

    fn call(&self, name: &str, params: serde_json::Value) {
        let done = self
            .w
            .host
            .shell()
            .session()
            .call(Caller::Person, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
    }

    /// The picture alone.
    fn save(&mut self, name: &str) {
        self.settle();
        let file = self.dir.join(format!("lines_{name}.png"));
        std::fs::write(&file, picture(&self.v).to_png().expect("png")).expect("write");
        println!("{}", file.display());
    }

    fn save_window(&mut self, name: &str) {
        self.settle();
        let file = self.dir.join(format!("window_{name}.png"));
        let v = &mut self.v;
        shoot(&self.w, self.gpu, &file, |ui| v.ui(ui));
        println!("{}", file.display());
    }
}

/// The whole window, painted once more into a picture that can be read.
pub fn shoot(w: &Window, gpu: &Gpu, file: &Path, mut add: impl FnMut(&mut egui::Ui)) {
    let size = w.size;
    let rs = w.render_state.clone().expect("a device");
    let target = rs.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: rs.target_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let ctx = w.ctx.clone();
    let whole =
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
    let input = egui::RawInput {
        screen_rect: Some(whole),
        // The same moment as before.
        time: Some(ctx.input(|i| i.time)),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        egui::CentralPanel::default().show(ui, |ui| add(ui));
    });
    let jobs = ctx.tessellate(std::mem::take(&mut out.shapes), 1.0);
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: size,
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
    let row = (size[0] * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = rs.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("read"),
        size: u64::from(row) * u64::from(size[1]),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let layout = wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(row),
        rows_per_image: None,
    };
    let to = wgpu::TexelCopyBufferInfo {
        buffer: &buffer,
        layout,
    };
    encoder.copy_texture_to_buffer(target.as_image_copy(), to, target.size());
    commands.push(encoder.finish());
    rs.queue.submit(commands);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.expect("maps"));
    let all = wgpu::PollType::Wait {
        submission_index: None,
        timeout: None,
    };
    gpu.device.poll(all).expect("the device");
    let bytes = buffer
        .slice(..)
        .get_mapped_range()
        .expect("mapped")
        .to_vec();
    let rgba: Vec<u8> = bytes
        .chunks(row as usize)
        .flat_map(|r| r[..size[0] as usize * 4].to_vec())
        .collect();
    let png = tmds_render::png_rgba(size[0], size[1], &rgba).expect("png");
    std::fs::write(file, png).expect("write");
}

/// The names of the 90 races.
fn races() -> Vec<String> {
    use tmds_core::tracks::{TrackKind, TrackSource};
    let all = TrackSource::with_track_table().into_iter();
    let races = all.filter(|s| s.kind == TrackKind::Race);
    races.map(|s| s.name()).collect()
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_line_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_line_review_renders") else {
        return;
    };
    let w = Window::new(Some(&shared), [1280, 800]);
    let v = rom_view(&w);
    let mut a = Show {
        w,
        v,
        gpu: &shared,
        dir,
    };
    let by_speed = json!({ "by": "speed" });
    // From behind the car, from above and from far away; thin and thick, on the screen and on the track.
    for (track, name, at) in [
        ("sta/easy/0", "StadiumB1", 700.0),
        ("ral/easy/1", "Rally", 700.0),
    ] {
        a.v.select(track).expect("selects");
        a.v.panels = Some(Panels {
            list: false,
            info: false,
        });
        a.v.playback.show([false, false, true]);
        a.settle();
        a.v.playback.seek(at);
        a.call("lines.set", json!({ "shown": true, "colour": by_speed }));
        for (kind, width) in [
            ("thin", json!({ "width": 2, "width_in": "screen" })),
            ("usual", json!({ "width": null })),
            ("thick", json!({ "width": 14, "width_in": "screen" })),
            ("ribbon", json!({ "width": 0.6, "width_in": "world" })),
            ("broad", json!({ "width": 3, "width_in": "world" })),
        ] {
            a.call("lines.set", width);
            for (camera, mode) in [("behind", Mode::Follow), ("overview", Mode::Overview)] {
                a.v.set_mode(mode);
                if mode == Mode::Overview {
                    a.v.reset_view();
                }
                a.save(&format!("{name}_{kind}_{camera}"));
            }
        }
        a.call("lines.set", json!({ "width": null }));
        for (name_of, set) in [
            ("driven", json!({ "part": "driven" })),
            ("next", json!({ "part": "next" })),
            (
                "strength",
                json!({ "part": null, "opacity": 0.4, "width": 14 }),
            ),
        ] {
            a.call("lines.set", set);
            a.v.set_mode(Mode::Follow);
            a.save(&format!("{name}_{name_of}"));
        }
        // Lines that go past the camera, on both sides and under it.
        a.call("lines.set", json!({ "opacity": null, "width": 20 }));
        for (side, yaw, pitch) in [
            ("left", 0.5, 0.12),
            ("right", -0.5, 0.12),
            ("under", 0.0, 0.35),
        ] {
            a.v.playback
                .turn_behind(|o| (o.yaw, o.pitch, o.distance) = (yaw, pitch, 1.5));
            a.save(&format!("{name}_beside_{side}"));
        }
        a.v.playback.reset_behind();
        a.call("lines.set", json!({ "width": null }));
    }

    // The first loop there is, close by.
    let loops = |v: &TracksView| {
        let d = v.playback.driver(Medal::Gold)?;
        let upside_down = |r: &tmds_core::ghosts::GhostRecord| r.matrix().m[1][1] < -3000;
        d.ghost.records().iter().position(upside_down)
    };
    let mut found = 0;
    for track in races() {
        a.v.select(&track).expect("selects");
        a.settle();
        let Some(at) = loops(&a.v) else { continue };
        println!("a loop on {track} at step {at}");
        a.v.playback.seek(at as f64);
        for (kind, width) in [
            ("screen", json!({ "width": 5, "width_in": "screen" })),
            ("ribbon", json!({ "width": 2, "width_in": "world" })),
        ] {
            a.call("lines.set", width);
            for (side, yaw, distance) in [
                ("behind", 0.0, 1.5),
                ("side", 1.5, 3.0),
                ("slant", 0.7, 4.0),
            ] {
                a.v.set_mode(Mode::Follow);
                a.v.playback
                    .turn_behind(|o| (o.yaw, o.pitch, o.distance) = (yaw, 0.1, distance));
                a.save(&format!("loop{found}_{kind}_{side}"));
            }
        }
        a.v.playback.reset_behind();
        found += 1;
        if found == 2 {
            break;
        }
    }
    assert!(found > 0, "no loop anywhere");

    // The panel, on a desktop and on a phone.
    a.call("lines.set", json!({ "width": null, "width_in": null }));
    for (name, size) in [("desktop", [1280, 1000]), ("phone", [390, 1500])] {
        a.w.size = size;
        // A window that shrinks closes its panels.
        a.settle();
        a.v.panels = Some(Panels {
            list: false,
            info: true,
        });
        a.v.select("sta/easy/0").expect("selects");
        a.v.playback.show([true; 3]);
        a.settle();
        a.v.playback.seek(900.0);
        a.v.set_mode(Mode::Follow);
        for open in [false, true] {
            a.v.lines.is_open = open;
            a.save_window(&format!("{name}_{}", if open { "more" } else { "simple" }));
        }
        // Whose scale it is: silver is followed and has colours of its own.
        a.v.lines.is_open = false;
        a.call("ghosts.follow", json!({ "ghost": "silver" }));
        let own = json!({ "by": "height", "range": "ghost" });
        a.call("lines.set", json!({ "ghosts": "silver", "colour": own }));
        a.save_window(&format!("{name}_scale_of_all"));
        a.v.lines.whose = Some(Medal::Silver.into());
        a.save_window(&format!("{name}_scale_of_silver"));
        a.v.lines.whose = None;
        a.call("lines.set", json!({ "shown": false }));
        a.call("lines.set", json!({ "ghosts": "silver", "shown": true }));
        a.save_window(&format!("{name}_one_still_shown"));
        a.call("lines.set", json!({ "shown": true }));
        a.call(
            "lines.set",
            json!({ "ghosts": "silver", "as_all_others": true }),
        );
        a.call("ghosts.follow", json!({ "ghost": "gold" }));
        a.v.panels = Some(Panels {
            list: false,
            info: false,
        });
        a.save_window(&format!("{name}_picture"));
    }
}

/// Trails: behind the car on three grounds, in a loop, in a jump, after a respawn, of several ghosts, from other cameras, and behind the car
/// that is driven.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_trail_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_trail_review_renders") else {
        return;
    };
    let w = Window::new(Some(&shared), [1280, 800]);
    let v = rom_view(&w);
    let mut a = Show {
        w,
        v,
        gpu: &shared,
        dir,
    };
    let looks = [
        ("own", json!({ "colour": null })),
        ("speed", json!({ "colour": { "by": "speed" } })),
        (
            "screen",
            json!({ "colour": { "by": "speed" }, "width": null, "width_in": "screen" }),
        ),
    ];
    let alone = Some(Panels {
        list: false,
        info: false,
    });
    a.call("lines.set", json!({ "shown": true, "part": "trail" }));
    let views = |a: &mut Show<'_>, name: &str, looks: &[(&str, serde_json::Value)]| {
        for (look, set) in looks {
            a.call("lines.set", json!({ "width": null, "width_in": null }));
            a.call("lines.set", set.clone());
            for (view, yaw, pitch, distance) in [
                ("behind", None, 0.0, 0.0),
                ("side", Some(1.3), 0.25, 3.0),
                ("front", Some(2.6), 0.3, 2.5),
            ] {
                a.v.set_mode(Mode::Follow);
                match yaw {
                    None => a.v.playback.reset_behind(),
                    Some(yaw) => {
                        a.v.playback
                            .turn_behind(|o| (o.yaw, o.pitch, o.distance) = (yaw, pitch, distance))
                    }
                }
                a.save(&format!("trail_{name}_{look}_{view}"));
            }
        }
        a.v.playback.reset_behind();
    };
    for (track, name) in [
        ("sta/easy/0", "stadium"),
        ("ral/easy/1", "rally"),
        ("des/easy/1", "desert"),
    ] {
        a.v.select(track).expect("selects");
        a.v.panels = alone;
        a.v.playback.show([false, false, true]);
        a.settle();
        a.v.playback.seek(700.0);
        views(&mut a, name, &looks);
        a.v.playback.show([true; 3]);
        a.call(
            "lines.set",
            json!({ "width": null, "width_in": null, "colour": null }),
        );
        a.settle();
        for (camera, mode) in [("above", Mode::Above), ("overview", Mode::Overview)] {
            a.v.set_mode(mode);
            a.save(&format!("trail_{name}_three_{camera}"));
        }
        a.v.set_mode(Mode::Follow);
        a.save(&format!("trail_{name}_three_behind"));
    }

    // The first of each there is: upside down, long in the air, put back to a checkpoint.
    use tmds_core::ghosts::{Ghost, GhostRecord};
    let upside_down = |g: &Ghost| {
        let is = |r: &GhostRecord| r.matrix().m[1][1] < -3000;
        g.records().iter().position(is)
    };
    // Falling freely for half a second: each step it falls faster than in the one before.
    let in_the_air = |g: &Ghost| {
        let y: Vec<i32> = g.positions().map(|p| p[1]).collect();
        let falls: Vec<bool> = y
            .windows(3)
            .map(|w| (w[2] - w[1]) - (w[1] - w[0]) < -8)
            .collect();
        falls
            .windows(40)
            .position(|w| w.iter().all(|f| *f))
            .map(|i| i + 38)
    };
    type Find<'a> = &'a dyn Fn(&Ghost) -> Option<usize>;
    let kinds: [(&str, Find<'_>); 2] = [("loop", &upside_down), ("jump", &in_the_air)];
    for (name, find) in kinds {
        let mut found = false;
        'tracks: for track in races() {
            a.v.select(&track).expect("selects");
            a.settle();
            for medal in [Medal::Gold, Medal::Silver, Medal::Bronze] {
                let Some(at) = a.v.playback.driver(medal).and_then(|d| find(&d.ghost)) else {
                    continue;
                };
                println!("{name}: {track}, {medal:?} at step {at}");
                a.v.playback.show(Medal::ALL.map(|m| m == medal));
                a.v.playback.set_focus(medal);
                a.settle();
                a.v.playback
                    .seek(at as f64 + if name == "loop" { 25.0 } else { 0.0 });
                views(&mut a, name, &looks[1..]);
                found = true;
                break 'tracks;
            }
        }
        println!("{name}: {found}");
        a.v.playback.show([true; 3]);
        a.v.playback.set_focus(Medal::Gold);
    }

    // No medal goes back to a checkpoint. So somebody does, on the first track with one that can be reached with the gas alone: as they drive, and
    // as the ghost of that.
    let wheel = |a: &mut Show<'_>| {
        a.call("drive.start", json!({}));
        let patience = Patience::new();
        while a.v.playback.state().drive.wheel().is_none() {
            let v = &mut a.v;
            a.w.frame(Vec::new(), |ui| v.ui(ui));
            patience.check("the wheel");
        }
        a.call("drive.hold", json!({ "accelerate": true }));
    };
    a.call(
        "lines.set",
        json!({ "width": null, "width_in": null, "colour": { "by": "speed" } }),
    );
    let mut found = false;
    for track in races() {
        a.v.select(&track).expect("selects");
        a.v.playback.show([false; 3]);
        a.settle();
        wheel(&mut a);
        let passed = |a: &Show<'_>| {
            let s = a.v.playback.state();
            let w = s.drive.wheel().expect("somebody drives");
            w.last_split().map(|(_, step)| step)
        };
        for _ in 0..30 {
            if passed(&a).is_none() {
                a.call("drive.step", json!({ "steps": 25 }));
            }
        }
        if passed(&a).is_none() {
            a.call("drive.stop", json!({ "keep": false }));
            continue;
        }
        println!("a return on {track}");
        a.call("drive.step", json!({ "steps": 60 }));
        let save = |a: &mut Show<'_>, name: &str| {
            for (view, yaw, pitch, distance) in
                [("behind", 0.0, 0.0, 1.0), ("front", 2.6, 0.5, 5.0)]
            {
                a.v.playback
                    .turn_behind(|o| (o.yaw, o.pitch, o.distance) = (yaw, pitch, distance));
                a.save(&format!("trail_respawn_{name}_{view}"));
            }
            a.v.playback.reset_behind();
        };
        save(&mut a, "1_before");
        a.call("drive.hold", json!({ "respawn": true }));
        a.call("drive.step", json!({ "steps": 3 }));
        a.call("drive.hold", json!({ "respawn": false }));
        save(&mut a, "2_right_after");
        a.call("drive.step", json!({ "steps": 90 }));
        save(&mut a, "3_later");
        a.call("drive.stop", json!({ "keep": true, "name": "Back" }));
        a.settle();
        let d = a.v.playback.driver(tmds_session::GhostKey::Number(1));
        let d = d.expect("kept");
        let n = d.ghost.records().len();
        let at = (1..n).find(|i| d.ghost.is_jump(*i)).expect("a return");
        a.v.playback.seek(at as f64 + 30.0);
        a.v.set_mode(Mode::Follow);
        save(&mut a, "4_ghost");
        a.call("ghosts.remove", json!({ "ghosts": "g1" }));
        found = true;
        break;
    }
    assert!(found, "no track with a checkpoint straight ahead");
    a.v.playback.show([true; 3]);

    // Somebody drives, beside the ghosts' trails.
    a.v.select("sta/easy/0").expect("selects");
    a.v.panels = alone;
    a.settle();
    for (look, set) in &looks {
        a.call("lines.set", json!({ "width": null, "width_in": null }));
        a.call("lines.set", set.clone());
        wheel(&mut a);
        a.call("drive.step", json!({ "steps": 420 }));
        a.save(&format!("trail_driven_{look}"));
        a.save_window(&format!("trail_driven_{look}"));
        a.call("drive.stop", json!({ "keep": false }));
        a.settle();
    }
    // The panel, on a desktop and on a phone.
    a.call("lines.set", json!({ "width": null, "width_in": null }));
    for (name, size) in [("desktop", [1280, 1000]), ("phone", [390, 1500])] {
        a.w.size = size;
        a.settle();
        a.v.panels = Some(Panels {
            list: false,
            info: true,
        });
        a.settle();
        a.v.playback.seek(900.0);
        a.v.set_mode(Mode::Follow);
        a.save_window(&format!("trail_{name}"));
    }
}

/// The bar under the picture, and the editor in its place, in three windows: with the medals alone, with one ghost of one's own and with five that
/// have long names.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_bar_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_bar_review_renders") else {
        return;
    };
    let w = Window::new(Some(&shared), [1280, 800]);
    let v = rom_view(&w);
    let mut a = Show {
        w,
        v,
        gpu: &shared,
        dir,
    };
    a.v.select("sta/easy/0").expect("selects");
    a.settle();
    let sizes = [[1280, 800], [1000, 700], [390, 844]];
    let all = |a: &mut Show<'_>, name: &str| {
        for size in sizes {
            a.w.size = size;
            a.settle();
            let [wide, high] = size;
            if wide > 600 {
                a.v.panels = Some(Panels {
                    list: false,
                    info: true,
                });
            }
            a.save_window(&format!("bar_{name}_{wide}"));
            let picture = a.v.view_id.and_then(|id| a.w.ctx.read_response(id));
            let picture = picture.expect("shown").rect;
            println!(
                "{name} {wide} x {high}: the picture is {:?}",
                picture.size()
            );
        }
    };
    all(&mut a, "medals");
    let names = [
        "Mine",
        "Drive 2",
        "Drive 3 with a later brake",
        "A name of just about forty letters, really",
        "Drive 5",
    ];
    for (i, name) in names.into_iter().enumerate() {
        a.call("drive.start", json!({}));
        let patience = Patience::new();
        while a.v.playback.state().drive.wheel().is_none() {
            let v = &mut a.v;
            a.w.frame(Vec::new(), |ui| v.ui(ui));
            patience.check("the wheel");
        }
        a.call("drive.hold", json!({ "accelerate": true }));
        a.call("drive.step", json!({ "steps": 400 + 20 * i }));
        a.call("drive.stop", json!({ "keep": true, "name": name }));
        a.settle();
        let v = &mut a.v;
        a.w.click("OK", |ui| v.ui(ui));
        if i == 0 {
            all(&mut a, "one");
        }
    }
    all(&mut a, "five");
    a.call("runs.add", json!({ "of": "g1", "open": true }));
    all(&mut a, "editor");
}

/// The list of ghosts on a desktop and on a phone: as it opens, with one ghost selected, with several, looked through, and what a table would change;
/// and cars that can be seen through.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_list_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_list_review_renders") else {
        return;
    };
    let w = Window::new(Some(&shared), [1280, 800]);
    let v = rom_view(&w);
    let mut a = Show {
        w,
        v,
        gpu: &shared,
        dir,
    };
    a.v.select("sta/easy/0").expect("selects");
    a.settle();
    let click = |a: &mut Show<'_>, text: &str| {
        let v = &mut a.v;
        a.w.click(text, |ui| v.ui(ui));
        a.settle();
    };
    let drive = |a: &mut Show<'_>, name: &str, steps: usize| {
        a.call("drive.start", json!({}));
        let patience = Patience::new();
        while a.v.playback.state().drive.wheel().is_none() {
            let v = &mut a.v;
            a.w.frame(Vec::new(), |ui| v.ui(ui));
            patience.check("the wheel");
        }
        a.call("drive.hold", json!({ "accelerate": true }));
        a.call("drive.step", json!({ "steps": steps }));
        a.call("drive.stop", json!({ "keep": true, "name": name }));
        a.settle();
        click(a, "OK");
    };
    let both = |a: &mut Show<'_>, name: &str| {
        for size in [[1280, 800], [390, 844]] {
            a.w.size = size;
            a.settle();
            a.v.panels = Some(Panels {
                list: false,
                info: true,
            });
            a.save_window(&format!("list_{name}_{}", size[0]));
        }
        a.w.size = [1280, 800];
        a.settle();
        a.v.panels = Some(Panels {
            list: false,
            info: true,
        });
        a.settle();
    };
    click(&mut a, "Ghosts and lines (3)");
    both(&mut a, "medals");
    drive(&mut a, "Mine", 420);
    drive(&mut a, "Later brake", 440);
    drive(&mut a, "A name of just about forty letters, really", 460);
    a.call("ghosts.duplicate", json!({ "ghosts": ["gold", "silver"] }));
    a.call(
        "ghosts.set",
        json!({ "ghosts": "g4", "offset_steps": 30, "opacity": 0.4, "add_tags": ["late"] }),
    );
    a.call(
        "ghosts.set",
        json!({ "ghosts": "g2", "add_tags": ["wet", "late"], "locked": true }),
    );
    a.settle();
    both(&mut a, "own");
    click(&mut a, "Later brake");
    both(&mut a, "locked");
    click(&mut a, "Gold, copy");
    both(&mut a, "clicked");
    click(&mut a, "More");
    click(&mut a, "Looks");
    click(&mut a, "Tags");
    both(&mut a, "one");
    a.call("ghosts.select", json!({ "ghosts": { "kind": "drive" } }));
    a.call("ghosts.set", json!({ "ghosts": "g2", "locked": false }));
    a.settle();
    both(&mut a, "several");
    click(&mut a, "Find and sort");
    both(&mut a, "find");
    // One kind only, while others are selected that are not of it.
    a.call(
        "ghosts.select",
        json!({ "ghosts": ["gold", "g1", "g2", "g4"] }),
    );
    a.settle();
    click(&mut a, "Drives");
    both(&mut a, "hidden");
    click(&mut a, "Find and sort");
    // A table that has been through a spreadsheet, from a day on which there was one ghost more.
    a.call("ghosts.set", json!({ "ghosts": "g1", "name": "007" }));
    let text = a.v.playback.state().csv().expect("a table");
    let changed: Vec<String> = text
        .lines()
        .map(|l| {
            let l = l.replace(",007,", ",7,");
            match l.split(',').next() {
                Some("g2") => l.replacen("Later brake", "Late brake", 1),
                Some("silver") => l.replacen(",no,", ",yes,", 1),
                Some("g3") => {
                    let id = l.split(',').nth(2).expect("an id").to_owned();
                    l.replacen(&id, "x0123456789", 1)
                }
                _ => l,
            }
        })
        .collect();
    let path = a.dir.join("table.csv");
    let without: Vec<String> = changed
        .iter()
        .filter(|l| !l.contains("x0123456789"))
        .cloned()
        .collect();
    for (name, lines) in [("table_gone", &changed), ("table", &without)] {
        std::fs::write(&path, lines.join("\r\n")).expect("writes");
        let ctx = a.w.ctx.clone();
        a.v.open_table(&ctx, path.clone());
        let patience = Patience::new();
        while !a.w.text.contains("What this table changes") {
            let v = &mut a.v;
            a.w.frame(Vec::new(), |ui| v.ui(ui));
            patience.check("the table");
        }
        both(&mut a, name);
        click(&mut a, "Not now");
    }
    a.call("ghosts.set", json!({ "ghosts": "g1", "name": "Mine" }));
    a.call("ghosts.select", json!({}));
    // Cars that can be seen through, one behind the other.
    a.call("ghosts.set", json!({ "ghosts": "own", "shown": false }));
    a.call(
        "ghosts.duplicate",
        json!({ "ghosts": ["gold", "gold", "g4"] }),
    );
    let copies: Vec<String> = (1..=6)
        .map(|i| {
            let r = a.w.host.shell().session().call(
                Caller::Person,
                "ghosts.duplicate",
                json!({ "ghosts": "gold" }),
            );
            let n = r.expect("copies")["ghosts"][0].as_str().expect("one").to_owned();
            let set = json!({ "ghosts": n, "offset_steps": 6 * i, "opacity": 0.15 * f64::from(i), "skin": i, "shown": true });
            a.call("ghosts.set", set);
            n
        })
        .collect();
    a.call("ghosts.follow", json!({ "ghost": copies[5] }));
    a.v.playback.seek(900.0);
    a.v.set_mode(Mode::Follow);
    a.v.playback
        .turn_behind(|o| (o.yaw, o.pitch, o.distance) = (0.9, 0.15, 1.6));
    a.save_window("list_glass_1280");
}
