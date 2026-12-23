//! The driven lines.

use eframe::egui::PointerButton;

use super::{Walk, check};

#[test]
fn the_lines_walk_shows_the_same() {
    check("lines", include_str!("lines.txt"), walk);
}

fn walk(a: &mut Walk) {
    a.click("Driven lines", 0);
    // Ghosts that come and go while they are on.
    for ghost in ["Silver", "Bronze", "Gold", "Gold"] {
        a.click(ghost, 0);
    }
    for camera in ["Behind the car", "Above the car", "Overview"] {
        a.click(camera, 0);
        let way = a.on_the_timeline(&[0.3, 0.6]);
        a.drag("timeline", PointerButton::Primary, &way);
    }
    // Off, with other ghosts meanwhile, and on again.
    a.click("Driven lines", 0);
    a.click("Silver", 0);
    a.click("Driven lines", 0);
    a.click("Play", 0);
    a.frames(10);
    a.note("10 frames");
}
