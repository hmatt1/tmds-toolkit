//! What the session's first trial has to show (`docs/studio/session.md` §16), as far as it takes the app: the same frame, a hidden
//! window, two callers, and the fences against a widget without a command.

use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, PointerButton};
use serde_json::json;
use tmds_session::made_up::{Drive, file, finish_of, race, unread_race};
use tmds_session::{Caller, Reader};

use super::TracksView;
use super::camera::Mode;
use super::ghost_tests::{frame, settle, view};
use super::view_tests::{assert_no_gpu_errors, picture};
use crate::host::Host;
use crate::test_gpu::gpu;
use crate::test_ui::Window;
use crate::widgets::check::strangers;

const SCRIPT: Caller = Caller::Connection(1);

/// Nothing in the bar reacts to the pointer without sending a command. Run after every frame of the recorded walk.
pub fn walk_check(w: &Window, v: &TracksView) {
    if let Some(bar) = bar(w, v) {
        let found = strangers(&w.ctx, bar, &w.painted);
        assert!(found.is_empty(), "without a command: {found:#?}");
    }
}

/// Where the bar is: below the picture, as wide as the timeline.
fn bar(w: &Window, v: &TracksView) -> Option<egui::Rect> {
    let rect = |id| w.ctx.read_response(id).map(|r| r.rect);
    let (line, picture) = (rect(super::ghost_bar::timeline_id())?, rect(v.view_id?)?);
    Some(egui::Rect::from_min_max(
        egui::pos2(line.left() - 6.0, picture.bottom() + 1.0),
        egui::pos2(line.right() + 6.0, w.size[1] as f32),
    ))
}

fn press(at: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// A click on the timeline and a drag of the camera are seen in the frame they happen in, not one later.
#[test]
fn the_picture_shows_the_same_frame() {
    let Some(shared) = gpu("the_picture_shows_the_same_frame") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 600]);
    let mut v = view(&w);
    v.set_mode(Mode::Follow);
    settle(&mut w, &mut v);
    let start = picture(&v);
    let rail = w.ctx.read_response(super::ghost_bar::timeline_id());
    let at = rail.expect("shown").rect.center();
    frame(&mut w, &mut v, vec![Event::PointerMoved(at)]);
    frame(&mut w, &mut v, vec![press(at, true)]);
    let (seen, step) = (picture(&v), v.playback.ticks());
    assert!((step - v.playback.end() / 2.0).abs() < 2.0, "{step}");
    assert_ne!(seen.rgba, start.rgba);
    frame(&mut w, &mut v, vec![press(at, false)]);
    settle(&mut w, &mut v);
    v.screen.render_needed = true;
    frame(&mut w, &mut v, Vec::new());
    assert!(
        picture(&v).rgba == seen.rgba,
        "it was that moment's picture"
    );

    // The camera behind the car, by hand.
    let at = |x| egui::pos2(x, 150.0);
    frame(&mut w, &mut v, vec![Event::PointerMoved(at(300.0))]);
    frame(&mut w, &mut v, vec![press(at(300.0), true)]);
    for x in [330.0, 380.0, 350.0] {
        let before = (picture(&v), v.playback.behind());
        frame(&mut w, &mut v, vec![Event::PointerMoved(at(x))]);
        let turned = picture(&v);
        assert_ne!(v.playback.behind(), before.1);
        assert_ne!(turned.rgba, before.0.rgba, "{x}: not in this frame");
        // Drawn again, it is the same: nothing was on its way.
        v.screen.render_needed = true;
        frame(&mut w, &mut v, Vec::new());
        assert!(picture(&v).rgba == turned.rgba, "{x}: one frame late");
    }
    frame(&mut w, &mut v, vec![press(at(350.0), false)]);
    assert_no_gpu_errors(&v);
    assert_eq!(w.problems, Vec::<String>::new());
}

/// What eframe does with a minimised window: `logic` alone, about ten times per second.
fn hidden_turns(host: &mut Host, ctx: &egui::Context, done: impl Fn(&Host) -> bool) -> Duration {
    let start = Instant::now();
    let mut input = egui::RawInput::default();
    let info = input.viewports.entry(egui::ViewportId::ROOT).or_default();
    info.minimized = Some(true);
    while !done(host) {
        let _ = ctx.run_logic(&input, |ctx| host.turn(ctx));
        std::thread::sleep(Duration::from_millis(100));
        assert!(start.elapsed() < Duration::from_secs(20), "never ends");
    }
    start.elapsed()
}

/// 100 calls, each waiting for its answer, within two seconds; and the race goes on meanwhile.
#[test]
fn a_hidden_window_serves_calls_and_plays() {
    let ctx = egui::Context::default();
    let mut host = Host::here(&ctx);
    host.studio().bring_race(Some(race()), None);
    let outside = host.caller();
    let program = std::thread::spawn(move || {
        let call = |name: &str, params| {
            let answer = outside
                .call(SCRIPT, name, params)
                .expect("the app is there");
            answer.unwrap_or_else(|e| panic!("{name}: {e}"))
        };
        call("playback.play", json!({}));
        // On a slow computer the race is still being worked out. The clock waits for that, and says so only once it should run.
        let from = loop {
            let is = call("playback.get", json!({}));
            if is["waiting"].is_null() {
                break is["step"].as_f64().expect("a number");
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let start = Instant::now();
        for i in 0..100 {
            let is = call("playback.get", json!({}));
            assert!(
                is["playing"] == true && is["waiting"].is_null(),
                "{i}: {is}"
            );
        }
        let took = start.elapsed();
        std::thread::sleep(Duration::from_secs(1));
        let step = call("playback.get", json!({}))["step"].as_f64();
        call("playback.pause", json!({}));
        let there = call("playback.seek", json!({ "at": { "step": 300 } }));
        assert_eq!(there["step"], 300.0);
        (took, step.expect("a number") - from)
    });
    hidden_turns(&mut host, &ctx, |_| program.is_finished());
    let (took, step) = program.join().expect("no panic");
    println!("100 calls in {took:?}; at step {step:.0} after 1 s more");
    assert!(took < Duration::from_secs(2), "{took:?}");
    // The calls' time and one second, at 59.83 steps each, give or take two turns.
    let expected = (took.as_secs_f64() + 1.0) * 59.83;
    assert!((step - expected).abs() < 15.0, "{step} of {expected}");
}

fn reader() -> Reader {
    Box::new(|g| Ok(file(Drive::Circle, finish_of(g.medal))))
}

/// Ghosts are read without the UI too, on a thread as in the desktop app or without one as on the web.
#[test]
fn ghosts_are_read_in_a_hidden_window() {
    let ctx = egui::Context::default();
    for mut host in [Host::new(&ctx), Host::here(&ctx)] {
        host.studio()
            .bring_race(Some(unread_race()), Some(reader()));
        assert!(!host.studio().read().is_ready());
        let ready = |h: &Host| {
            let studio = h.studio();
            let s = studio.read();
            let race = s.race.as_ref().expect("a race");
            race.ghosts.iter().all(|e| race.driver(e.key).is_some())
        };
        hidden_turns(&mut host, &ctx, ready);
        assert_eq!(host.studio().read().end(), 349.0);
    }
}

fn tap(w: &mut Window, v: &mut TracksView, key: Key, modifiers: Modifiers) {
    for pressed in [true, false] {
        let event = Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        frame(w, v, vec![event]);
    }
}

/// Ctrl+Z whatever has the keyboard, but for a text field, and Ctrl+Y or Ctrl+Shift+Z does it again. AltGr+Z writes a letter on some keyboards.
#[test]
fn only_ctrl_z_undoes() {
    let mut w = Window::new(None, [900, 600]);
    let mut v = view(&w);
    for _ in 0..10 {
        frame(&mut w, &mut v, Vec::new());
    }
    let show_silver = |w: &mut Window, v: &mut TracksView| {
        w.click_at(w.box_of(tmds_core::ghosts::Medal::Silver), |u| {
            v.ghost_frame(u);
            v.viewport(u);
        });
        assert_eq!(v.playback.on(), [false, true, true]);
    };
    show_silver(&mut w, &mut v);
    let command = Modifiers::COMMAND;
    // Nothing was undone yet, so there is nothing to do again.
    for (key, more) in [
        (Key::Z, Modifiers::SHIFT),
        (Key::Y, Modifiers::NONE),
        (Key::Z, Modifiers::ALT),
        (Key::Y, Modifiers::ALT),
    ] {
        tap(&mut w, &mut v, key, command | more);
        assert_eq!(v.playback.on(), [false, true, true], "{more:?}");
    }
    for (key, more) in [(Key::Z, Modifiers::SHIFT), (Key::Y, Modifiers::NONE)] {
        tap(&mut w, &mut v, Key::Z, command);
        assert_eq!(v.playback.on(), [false, false, true]);
        tap(&mut w, &mut v, key, command | more);
        assert_eq!(v.playback.on(), [false, true, true], "{key:?}");
    }
    // A button has the keyboard: Space is its own, Ctrl+Z is not.
    tap(&mut w, &mut v, Key::Tab, Modifiers::NONE);
    let focused = w.ctx.memory(|m| m.focused()).expect("something");
    assert!(focused != super::ghost_bar::timeline_id() && Some(focused) != v.view_id);
    tap(&mut w, &mut v, Key::Z, command);
    assert_eq!(v.playback.on(), [false, false, true]);
    // In a text field it is the field's.
    show_silver(&mut w, &mut v);
    let mut text = String::new();
    for i in 0..4 {
        let key = Event::Key {
            key: Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: command,
        };
        let events = if i == 3 { vec![key] } else { Vec::new() };
        w.frame(events, |ui| {
            v.ghost_frame(ui);
            ui.text_edit_singleline(&mut text).request_focus();
        });
    }
    assert_eq!(v.playback.on(), [false, true, true]);
    assert_eq!(w.problems, Vec::<String>::new());
}

/// What the app was started with is how things begin: Ctrl+Z does not take it back, and nothing is sent that is so already.
#[test]
fn ctrl_z_leaves_the_startup_options() {
    let mut w = Window::new(None, [900, 600]);
    let mut v = view(&w);
    v.show_ghosts(Some("silver,bronze"), Some(1.0))
        .expect("shows them");
    for _ in 0..10 {
        frame(&mut w, &mut v, Vec::new());
    }
    let now = (v.playback.on(), v.playback.ticks());
    assert_eq!(now, ([true, true, false], 60.0));
    tap(&mut w, &mut v, Key::Z, Modifiers::COMMAND);
    assert_eq!((v.playback.on(), v.playback.ticks()), now);
    assert!(w.host.shell().session().history().is_empty());
    let revision = v.playback.state().revision;
    v.show_ghosts(Some("silver,bronze"), None).expect("again");
    frame(&mut w, &mut v, Vec::new());
    assert_eq!(v.playback.state().revision, revision);
    assert_eq!(w.problems, Vec::<String>::new());
}

/// Held still, the timeline sends nothing, and the clock waits all the same.
#[test]
fn a_held_timeline_is_silent() {
    let mut w = Window::new(None, [900, 600]);
    let mut v = view(&w);
    for _ in 0..10 {
        frame(&mut w, &mut v, Vec::new());
    }
    // What is still worked out beside the picture is something new, too.
    let patience = crate::test_ui::Patience::new();
    while w.host.shell().session().is_busy() {
        frame(&mut w, &mut v, Vec::new());
        patience.check("the jobs");
    }
    v.playback.play();
    let rail = w.ctx.read_response(super::ghost_bar::timeline_id());
    let at = rail.expect("shown").rect.center();
    frame(&mut w, &mut v, vec![Event::PointerMoved(at)]);
    frame(&mut w, &mut v, vec![press(at, true)]);
    // Playing may have begun another job, which tells of itself when it is done: only then it is silent.
    let patience = crate::test_ui::Patience::new();
    while w.host.shell().session().is_busy() {
        frame(&mut w, &mut v, Vec::new());
        patience.check("the jobs");
    }
    frame(&mut w, &mut v, Vec::new());
    let held = (v.playback.ticks(), v.playback.state().revision);
    for _ in 0..5 {
        frame(&mut w, &mut v, Vec::new());
        assert_eq!((v.playback.ticks(), v.playback.state().revision), held);
        assert_eq!(v.playback.state().waiting(), Some("held"));
    }
    let on = at + egui::vec2(30.0, 0.0);
    frame(&mut w, &mut v, vec![Event::PointerMoved(on)]);
    assert!(v.playback.ticks() > held.0);
    // Past the end is the end, not an error.
    let past = egui::pos2(899.0, at.y);
    frame(&mut w, &mut v, vec![Event::PointerMoved(past)]);
    assert_eq!(v.playback.ticks(), v.playback.end());
    frame(&mut w, &mut v, vec![Event::PointerMoved(at)]);
    frame(&mut w, &mut v, vec![press(at, false)]);
    frame(&mut w, &mut v, Vec::new());
    assert!(v.playback.playing() && v.playback.ticks() > held.0);
    assert_eq!(w.problems, Vec::<String>::new());
}

/// Condition 4: the person hides silver, a program hides bronze, Ctrl+Z.
#[test]
fn ctrl_z_undoes_the_persons_own() {
    let mut w = Window::new(None, [900, 600]);
    let mut v = view(&w);
    let outside = w.host.caller();
    let program = |w: &mut Window, v: &mut TracksView, params: serde_json::Value| {
        let outside = outside.clone();
        let calls = std::thread::spawn(move || outside.call(SCRIPT, "ghosts.set", params));
        while !calls.is_finished() {
            frame(w, v, Vec::new());
        }
        calls
            .join()
            .expect("no panic")
            .expect("there")
            .expect("works");
    };
    let ctrl_z = |w: &mut Window, v: &mut TracksView| tap(w, v, Key::Z, Modifiers::COMMAND);
    let ui = |v: &mut TracksView, ui: &mut egui::Ui| {
        v.ghost_frame(ui);
        v.viewport(ui);
    };
    for _ in 0..10 {
        frame(&mut w, &mut v, Vec::new());
    }
    v.playback.show([true; 3]);
    frame(&mut w, &mut v, Vec::new());
    w.click_at(w.box_of(tmds_core::ghosts::Medal::Silver), |u| {
        ui(&mut v, u)
    });
    assert_eq!(v.playback.on(), [true, false, true]);
    program(
        &mut w,
        &mut v,
        json!({ "ghosts": "bronze", "shown": false }),
    );
    assert_eq!(v.playback.on(), [false, false, true]);
    ctrl_z(&mut w, &mut v);
    assert_eq!(v.playback.on(), [false, true, true], "silver is back alone");
    assert_eq!(w.problems, Vec::<String>::new());

    // Of the same ghost: nothing happens, and the person is told.
    w.click_at(w.box_of(tmds_core::ghosts::Medal::Silver), |u| {
        ui(&mut v, u)
    });
    program(&mut w, &mut v, json!({ "ghosts": "silver", "shown": true }));
    ctrl_z(&mut w, &mut v);
    assert_eq!(v.playback.on(), [false, true, true]);
    assert_eq!(w.problems.len(), 1);
    assert!(
        w.problems[0].contains("has been changed since"),
        "{:?}",
        w.problems
    );
}

/// The second fence behind the lint: a widget that reaches the bar without a command is found, however it got there.
#[test]
#[allow(clippy::disallowed_methods)]
fn a_widget_without_a_command_is_found() {
    let mut w = Window::new(None, [900, 600]);
    let mut v = view(&w);
    for _ in 0..5 {
        frame(&mut w, &mut v, Vec::new());
        walk_check(&w, &v);
    }
    let place = bar(&w, &v).expect("shown");
    // With and without a name for screen readers, and one that the Tab key leaves out.
    let mut own = false;
    let hidden: [&mut dyn FnMut(&mut egui::Ui); 3] = [
        &mut |ui| drop(ui.checkbox(&mut own, "Mine")),
        &mut |ui| {
            let r = ui.available_rect_before_wrap();
            ui.interact(r, egui::Id::unique("mine"), egui::Sense::drag());
        },
        &mut |ui| {
            let r = ui.available_rect_before_wrap();
            ui.interact(r, egui::Id::unique("sly"), egui::Sense::CLICK);
        },
    ];
    for add in hidden {
        for _ in 0..2 {
            w.frame(Vec::new(), |ui| {
                v.ghost_frame(ui);
                v.viewport(ui);
                let mut helper = ui.new_child(egui::UiBuilder::new().max_rect(place));
                add(&mut helper);
            });
        }
        assert_eq!(strangers(&w.ctx, place, &w.painted).len(), 1);
    }
}

/// What the check finds in the whole of a view that has scroll bars and panels with edges, most of it not moved yet. For the
/// trial's question whether egui's own parts can be told apart; the numbers are in the design.
#[test]
fn eguis_own_parts_can_be_told_apart() {
    let mut w = Window::new(None, [700, 400]);
    for _ in 0..3 {
        w.frame(Vec::new(), |ui| {
            egui::Panel::left("side").resizable(true).show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for i in 0..100 {
                        ui.label(format!("line {i}"));
                    }
                });
            });
        });
    }
    let all = egui::Rect::EVERYTHING;
    let found = strangers(&w.ctx, all, &w.painted);
    println!("{found:#?}");
    // A panel's edge, the scrolled area and its bar, but none of the 100 labels.
    assert!((1..=4).contains(&found.len()), "{found:#?}");
}

/// How often a file takes the fence down, whatever for: by `allow`, `expect` or `warn`, with a reason or without, in a `cfg_attr`, over
/// several lines, or for a whole group of lints.
fn holes(text: &str) -> usize {
    let code: String = text
        .lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .flat_map(str::chars)
        .filter(|c| !c.is_whitespace())
        .collect();
    let mut found = 0;
    for how in ["allow(", "expect(", "warn("] {
        for (at, _) in code.match_indices(how) {
            // An attribute, not a call like `.expect("...")`.
            let is_attribute = code[..at].ends_with(['[', ',']);
            let lints = code[at..].split(']').next().unwrap_or("");
            let all = ["clippy::disallowed_methods", "clippy::all", "clippy::style"];
            let is_ours = all.iter().any(|l| lints.contains(l)) || lints.contains("(warnings");
            found += usize::from(is_attribute && is_ours);
        }
    }
    found
}

#[test]
fn every_way_to_take_the_fence_down_is_seen() {
    let lint = "clippy::disallowed_methods";
    for hole in [
        format!("#[allow({lint})]"),
        format!("#![allow({lint})]"),
        format!("#[expect({lint})]"),
        format!("#[expect(\n    {lint},\n    reason = \"because\",\n)]"),
        format!("#[allow(dead_code, {lint}, reason = \"because\")]"),
        format!("#[cfg_attr(test, allow({lint}))]"),
        "#[allow(clippy::all)]".to_owned(),
        "#![allow(warnings)]".to_owned(),
    ] {
        assert_eq!(
            holes(&format!("fn a() {{}}\n{hole}\nfn b() {{}}")),
            1,
            "{hole}"
        );
    }
    let forbids = format!("#![forbid({lint})]\n// #[allow({lint})]\nx.expect(\"warnings\");");
    assert_eq!(holes(&forbids), 0);
}

/// The views that may still use egui's own widgets, and the files behind the fence. The first list only gets shorter.
#[test]
fn the_fence_stands_where_it_should() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let read = |p: &std::path::Path| std::fs::read_to_string(p).expect("reads");
    let main = read(&src.join("main.rs"));
    let lines: Vec<&str> = main.lines().map(str::trim).collect();
    let mut open = Vec::new();
    for pair in lines.windows(2) {
        if holes(pair[0]) > 0 {
            open.push(pair[1].trim_start_matches("mod ").trim_end_matches(';'));
        }
    }
    let not_moved_yet = [
        "app",
        "blocks",
        "cars",
        "files",
        "hex_view",
        "library",
        "model_view",
        "pictures",
        "save",
        "sounds",
        "texts",
        "tracks",
        "viewers",
    ];
    assert_eq!(open, not_moved_yet);
    assert_eq!(holes(&main), open.len(), "one that is not before a `mod`");

    // Files that have moved, though what is around them has not. `forbid` cannot be taken back inside.
    let moved = [
        "tracks/ghost_bar.rs",
        "tracks/drive.rs",
        "tracks/ghost_lines/panel.rs",
        "tracks/editor/mod.rs",
        "tracks/editor/timeline.rs",
        "tracks/editor/clip.rs",
        "tracks/build/mod.rs",
        "tracks/build/bars.rs",
        "tracks/build/list.rs",
        "tracks/build/place.rs",
        "tracks/build/trial.rs",
        "tracks/build/heard.rs",
        "tracks/build/shown.rs",
    ];
    for name in moved {
        let text = read(&src.join(name));
        let line = "#![forbid(clippy::disallowed_methods)]";
        assert!(text.lines().any(|l| l == line), "{name} has lost its fence");
    }

    // Inside them, and besides them, an exception is written into the file itself.
    let mut files = vec![src];
    let (mut found, mut races) = (Vec::new(), Vec::new());
    while let Some(p) = files.pop() {
        if p.is_dir() {
            let inside = std::fs::read_dir(p).expect("reads").flatten();
            files.extend(inside.map(|e| e.path()));
        } else if p.extension().is_some_and(|e| e == "rs") {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let text = read(&p);
            if name != "main.rs" && holes(&text) > 0 {
                found.push(name.to_owned());
            }
            if text.contains(".bring_race(") {
                races.push(name.to_owned());
            }
        }
    }
    found.sort();
    // The two that make widgets and read keys, the tests' hands, and this file.
    assert_eq!(
        found,
        ["ghosts.rs", "keys.rs", "trial_tests.rs", "widgets.rs"]
    );
    races.sort();
    // One file opens races. The others are tests, `ghosts.rs` with its hands for them.
    assert_eq!(races, ["ghost_ui.rs", "ghosts.rs", "trial_tests.rs"]);
}
