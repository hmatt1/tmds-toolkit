//! The driven lines.

use eframe::egui::PointerButton;

use super::{Walk, check};

#[test]
fn the_lines_walk_shows_the_same() {
    check("lines", include_str!("lines.txt"), walk);
}

fn walk(a: &mut Walk) {
    a.click("Lines", 0);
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
    a.click("Off", 0);
    a.click_box(tmds_core::ghosts::Medal::Silver);
    a.click("Lines", 0);
    a.click("Play", 0);
    a.frames(10);
    a.note("10 frames");
    a.space();
    // Trails instead, and lines again.
    a.click("Trails", 0);
    a.click("Lines", 0);
    // How they look: colours by a value, and everything there is.
    a.click("By speed", 0);
    a.click("Purple to yellow", 0);
    a.click("More", 0);
    for choice in [
        "Ribbon on the road",
        "Full",
        "Ahead",
        "Slide",
        "Each one",
        "My own",
        "Add a colour",
    ] {
        a.click(choice, 0);
    }
    // One ghost by itself, and with the others again.
    a.click("Silver", 0);
    a.click("One colour", 0);
    a.click("Show this line", 0);
    a.click("Same as all", 0);
    a.click("All", 0);
    a.click("Less", 0);
    a.click("Off", 0);
}
