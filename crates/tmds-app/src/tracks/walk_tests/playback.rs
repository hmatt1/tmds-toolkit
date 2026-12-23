//! Play, the timeline, the keys and the speeds.

use std::fmt::Write as _;

use eframe::egui::{Key, Modifiers, PointerButton};

use super::{Walk, check};

#[test]
fn the_playback_walk_shows_the_same() {
    check("playback", include_str!("playback.txt"), walk);
}

fn walk(a: &mut Walk) {
    let none = Modifiers::NONE;
    // Play goes behind the car; the clock, in frames of a sixtieth.
    a.click("Play", 0);
    for _ in 0..4 {
        a.frames(20);
        a.note("20 frames");
    }
    a.click("Pause", 0);
    a.click("Restart", 0);
    for _ in 0..3 {
        a.click("\u{203a}", 0);
    }
    a.click("\u{2039}", 0);
    for k in [Key::Period, Key::Comma, Key::ArrowRight, Key::ArrowLeft] {
        a.key(k, none);
    }
    a.key(Key::ArrowRight, Modifiers::SHIFT);
    a.key(Key::ArrowRight, Modifiers::SHIFT);
    a.key(Key::ArrowLeft, Modifiers::SHIFT);
    // The timeline, paused and playing.
    let way = a.on_the_timeline(&[0.2, 0.3, 0.5, 0.95, 1.2, 0.4]);
    a.drag("timeline", PointerButton::Primary, &way);
    a.key(Key::ArrowRight, none);
    a.space();
    a.frames(10);
    a.note("10 frames");
    let way = a.on_the_timeline(&[0.7, 0.1]);
    a.drag("timeline while it plays", PointerButton::Primary, &way);
    a.space();
    // Every speed, out of the list, which the click on Play closes.
    let mut now = "1x";
    for speed in ["1/4x", "1/2x", "2x", "4x", "1x"] {
        a.click_exactly(now);
        a.click_exactly(speed);
        a.space();
        a.frames(15);
        a.note("15 frames");
        a.space();
        now = speed;
    }
    // To the end, and from there again.
    let way = a.on_the_timeline(&[0.97, 0.97]);
    a.drag("near the end", PointerButton::Primary, &way);
    a.space();
    a.frames(60);
    a.note("60 frames");
    a.space();
    a.frames(10);
    a.note("10 frames");
    // The space bar does what the button does.
    for _ in 0..3 {
        a.key_only(Key::Space);
        let playing = a.w.text.contains("Pause");
        writeln!(
            a.texts,
            "# Space: {}",
            if playing { "plays" } else { "pauses" }
        )
        .expect("writes");
    }
}
