//! Which ghosts are shown, followed and compared, and how their cars look.

use tmds_core::ghosts::Medal;

use super::{Walk, check};

#[test]
fn the_ghosts_walk_shows_the_same() {
    check("ghosts", include_str!("ghosts.txt"), walk);
}

fn walk(a: &mut Walk) {
    // Behind the car, a little after the start.
    a.click("Play", 0);
    a.frames(20);
    a.click("Pause", 0);
    // The ghosts: a box shows one, its name follows it, and one that is hidden is shown then.
    a.click_box(Medal::Silver);
    a.click_box(Medal::Bronze);
    a.click("Silver", 0);
    a.click("Bronze", 0);
    a.click("silver", 0);
    a.click("gold", 0);
    a.click_box(Medal::Gold);
    a.click_box(Medal::Gold);
    a.click_box(Medal::Silver);
    a.click("Silver", 0);
    a.click("Gold", 0);
    for option in [
        "Detailed cars",
        "Names over the ghosts",
        "Hide ghosts that overlap",
        "Detailed cars",
        "Names over the ghosts",
        "Hide ghosts that overlap",
    ] {
        a.click(option, 0);
    }
    // Nobody left while it plays, and back.
    a.space();
    a.frames(10);
    a.note("10 frames");
    for m in [Medal::Gold, Medal::Silver, Medal::Bronze] {
        a.click_box(m);
    }
    a.space();
    a.click_box(Medal::Bronze);
    a.click("Play", 0);
    a.frames(10);
    a.note("10 frames");
}
