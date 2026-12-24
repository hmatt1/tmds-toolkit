//! What is said under a finish when the drive is stored by itself (`docs/studio/hunting.md` 3): the time, what it is worth, and what has become of it.
//! Nothing has to be clicked. It is there until somebody drives again, goes back or leaves.

#![forbid(clippy::disallowed_methods)]

use eframe::egui::{self, Align2, Color32};
use tmds_core::tracks::HudTime;
use tmds_session::{DriveStop, Fate, Grade, State, Wish};

use super::TracksView;
use super::drive::{NARROW, say};
use crate::widgets::Widgets;

/// A medal that was missed by less is worth a word: half a second.
const NEAR: u32 = 2048;

/// The time and what it has won, or nearly.
fn worth(time: i32, won: Option<Grade>, goals: &[(Grade, u32)]) -> String {
    let mut said = HudTime::from_raw(time).to_string();
    if let Some(won) = won {
        let name = match won {
            Grade::Author => "author medal",
            Grade::Gold => "gold medal",
            Grade::Silver => "silver medal",
            Grade::Bronze => "bronze medal",
        };
        said.push_str(&format!(" \u{b7} {name}"));
    }
    // As fast as a medal's time is not enough, as in the game: by a hundredth at least, which is all that the display shows.
    let next = goals.iter().find(|(_, goal)| time.unsigned_abs() >= *goal);
    if let Some((grade, goal)) = next {
        let missing = time.unsigned_abs() - goal;
        if missing < NEAR {
            let missing = HudTime::from_raw(missing.max(41) as i32);
            said.push_str(&format!(" \u{b7} {missing} to {}", grade.name()));
        }
    }
    said
}

/// What has become of it.
fn become_of(s: &State) -> String {
    match s.at_finish() {
        Some(at) => {
            let name = at.name.as_deref().unwrap_or("Your drive");
            match at.fate {
                Fate::Stored => format!("Stored as {name}"),
                Fate::Waits => format!("{name} is being stored"),
                Fate::OnlyHere => format!("{name} is not stored yet"),
            }
        }
        // It still rolls. That belongs to the drive, too.
        None => "It is stored in a moment".into(),
    }
}

/// Whether this finish has no card, because the drive is stored by itself. What was taken over from a run asks: it can be put there.
pub fn needs_no_card(s: &State) -> bool {
    s.drive.wheel().is_some_and(|w| {
        let is_by_itself = s.stores_finished() || s.at_finish().is_some();
        w.finish_raw().is_some() && w.run.is_none() && is_by_itself && !w.is_kept
    })
}

impl TracksView {
    /// Whether it is said there.
    pub(super) fn has_finish_line(&self) -> bool {
        let s = self.playback.state();
        let is_shown = s.drive.wheel().is_some_and(|w| w.finish_shown().is_some());
        is_shown && needs_no_card(&s)
    }

    /// Two lines in the upper half of the picture, over the car.
    pub(super) fn finish_line(&self, ui: &egui::Ui, rect: egui::Rect) {
        if !self.has_finish_line() {
            return;
        }
        let s = self.playback.state();
        let Some(time) = s.drive.wheel().and_then(|w| w.finish_shown()) else {
            return;
        };
        let race = s.race.as_ref();
        let goals = race.map(|r| r.goals()).unwrap_or_default();
        let won = race.and_then(|r| r.grade(time));
        let [big, mid] = if rect.width() < NARROW {
            [18.0, 14.0]
        } else {
            [26.0, 17.0]
        };
        let p = ui.painter().with_clip_rect(rect);
        let at = egui::pos2(rect.center().x, rect.top() + rect.height() * 0.38);
        let below = at + egui::vec2(0.0, big * 1.2);
        let color = match s.at_finish().map(|a| a.fate) {
            Some(Fate::OnlyHere) => ui.visuals().warn_fg_color,
            _ => Color32::WHITE,
        };
        let lines = [
            (at, worth(time, won, &goals), big, Color32::WHITE),
            (below, become_of(&s), mid, color),
        ];
        // The sky can be as bright as the letters: a ground like that of the game's own display.
        let of = |(at, text, size, _): &(egui::Pos2, String, f32, Color32)| {
            let font = egui::FontId::proportional(*size);
            let text = p.layout_no_wrap(text.clone(), font, Color32::WHITE);
            egui::Rect::from_center_size(*at, text.size())
        };
        let ground = of(&lines[0]).union(of(&lines[1]));
        let ground = ground.expand2(egui::vec2(12.0, 5.0));
        p.rect_filled(ground, 6.0, Color32::from_black_alpha(150));
        for (at, text, size, color) in &lines {
            say(&p, *at, Align2::CENTER_CENTER, text, *size, *color);
        }
    }

    /// In the bar, in the place of **Pause**, which has nothing to do behind the finish.
    pub(super) fn watch_it(&self, w: &mut Widgets<'_>, button: egui::Button<'static>) {
        if w.button_here(
            button,
            "Leaves the wheel, and plays this drive from its start",
        ) {
            self.playback.studio.send(DriveStop::of());
            self.playback.studio.wish(Wish::Watch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_says_what_it_is_worth() {
        let goals = [
            (Grade::Bronze, 30 * 4096),
            (Grade::Silver, 27 * 4096),
            (Grade::Gold, 25 * 4096),
        ];
        let of = |time: i32, won| worth(time, won, &goals);
        assert_eq!(of(40 * 4096, None), "0:40.00");
        assert_eq!(
            of(26 * 4096, Some(Grade::Silver)),
            "0:26.00 \u{b7} silver medal"
        );
        let near = of(25 * 4096 + 205, Some(Grade::Silver));
        assert_eq!(near, "0:25.05 \u{b7} silver medal \u{b7} 0:00.05 to gold");
        assert_eq!(
            of(24 * 4096, Some(Grade::Gold)),
            "0:24.00 \u{b7} gold medal"
        );
        // As fast is not enough, and nobody reads that nothing is missing.
        let same = of(30 * 4096, None);
        assert_eq!(same, "0:30.00 \u{b7} 0:00.01 to bronze");
        assert_eq!(of(30 * 4096 + 2048, None), "0:30.50");
    }
}
