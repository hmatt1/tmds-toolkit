//! The lines the ghosts have driven, in the Tracks view: whether they are shown, their colours, and which of them the picture holds. Where
//! they run is `tmds_session`'s (`lines.rs`), and how the picture holds them is in [`super::held_lines`].

use std::collections::BTreeSet;

use eframe::egui;
use tmds_render::LineOverlay;
use tmds_session::{Driver, GhostKey};

use super::TracksView;
use super::camera::Mode;
use super::ghost_ui::color;
use super::held_lines::{LineDraw, LineId};

/// What is chosen for all of them. The choices outlive the track.
#[derive(Default)]
pub struct GhostLines {
    pub on: bool,
}

/// What a ghost's line is called in the picture: no two ghosts have the same.
pub fn line_id(key: GhostKey) -> LineId {
    LineId(match key {
        GhostKey::Number(n) => n.into(),
        GhostKey::Medal(m) => (1 << 32) + m.index() as u64,
    })
}

/// The driven path as lines in one colour.
pub fn line(d: &Driver, [r, g, b]: [u8; 3]) -> LineOverlay {
    let mut o = LineOverlay::new();
    for s in d.path() {
        o.push(s.a, s.b, [r, g, b, 255]);
    }
    o
}

impl TracksView {
    /// The choice beside the picture.
    pub(super) fn lines_option(&mut self, ui: &mut egui::Ui) {
        let hover = "The way each ghost takes, in the colour of its medal";
        let on = ui.checkbox(&mut self.lines.on, "Driven lines");
        if on.on_hover_text(hover).changed() {
            self.screen.picture.lines.error = None;
            self.moved(ui.ctx());
        }
    }

    /// Uploads a driven line that is shown and not there yet. Of ghosts that have been removed nothing is kept, whether lines are on or not.
    pub(super) fn step_lines(&mut self) -> bool {
        let held = &mut self.screen.picture.lines;
        if !held.is_empty() {
            let list: BTreeSet<LineId> = self.playback.list().into_iter().map(line_id).collect();
            held.keep(|id| list.contains(&id));
        }
        if !self.lines.on {
            return false;
        }
        let mut shown = self.playback.shown().into_iter();
        let Some((k, d)) = shown.find(|(k, _)| !held.holds(line_id(*k))) else {
            return false;
        };
        let put = self.screen.put_line(line_id(k), &line(&d, color(k)));
        self.stop_what_failed();
        put
    }

    /// The driven lines of this frame.
    pub(super) fn ghost_lines(&self) -> Vec<LineDraw> {
        if !self.lines.on {
            return Vec::new();
        }
        // Close by, a line that shows through everything would only confuse.
        let through = self.on_top && self.mode != Mode::Follow;
        let shown = self.playback.shown().into_iter();
        let id = |(k, _)| LineDraw {
            id: line_id(k),
            through,
        };
        shown.map(id).collect()
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use tmds_session::made_up::{Drive, ghost};

    use super::*;

    #[test]
    fn the_driven_line_is_whole() {
        let d = Driver::new(ghost(Drive::Straight, 200), None);
        let l = line(&d, [1, 2, 3]).lines;
        assert!(l.windows(2).all(|w| w[0].b == w[1].a), "no gap");
        let (first, last) = (l[0].a, l[l.len() - 1].b);
        assert!((first[2] - 100.0).abs() < 0.01 && (last[2] - 219.5).abs() < 0.01);
        assert!(
            (first[1] - 5.5).abs() < 0.01,
            "through the car, not the road"
        );
        assert!(l.len() < 245, "standing still adds nothing");
        assert_eq!(l[0].color, [1, 2, 3, 255]);
    }
}
