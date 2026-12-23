//! The cameras, turned and zoomed by hand.

use eframe::egui::{self, Event, Key, Modifiers, PointerButton};

use super::{Walk, check, wheel};

#[test]
fn the_cameras_walk_shows_the_same() {
    check("cameras", include_str!("cameras.txt"), walk);
}

fn walk(a: &mut Walk) {
    let none = Modifiers::NONE;
    let at = |x, y| egui::pos2(x, y);
    // From above, before anything has been chosen.
    let way = [at(300.0, 250.0), at(340.0, 260.0)];
    a.drag("overview", PointerButton::Primary, &way);
    a.click("Reset view", 0);
    a.click("Behind the car", 0);
    // The camera behind the car: turned, zoomed, by keys, and back.
    let way = [
        at(300.0, 250.0),
        at(340.0, 260.0),
        at(420.0, 220.0),
        at(200.0, 300.0),
    ];
    a.drag("behind", PointerButton::Primary, &way);
    a.drag(
        "behind, other button",
        PointerButton::Secondary,
        &[at(300.0, 250.0), at(330.0, 250.0)],
    );
    a.frame(vec![Event::PointerMoved(at(300.0, 250.0))]);
    for by in [120.0, -400.0] {
        a.frame(vec![wheel(by)]);
        a.frames(20);
        a.note(&format!("wheel {by}"));
    }
    a.key(Key::ArrowUp, none);
    a.key(Key::Plus, none);
    a.space();
    a.frames(10);
    a.note("10 frames");
    a.space();
    a.click("Reset view", 0);
    for camera in ["Above the car", "Overview", "Start line", "Behind the car"] {
        a.click(camera, 0);
        a.click("\u{203a}", 0);
    }
}
