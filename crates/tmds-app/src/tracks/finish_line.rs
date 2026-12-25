//! What is said under a finish when the drive is stored by itself (`docs/studio/hunting.md` 3): the time, what it is worth, and what has become of it.
//! Nothing has to be clicked. It is there until somebody drives again, goes back or leaves.

#![forbid(clippy::disallowed_methods)]

use eframe::egui::{self, Align2, Color32};
use tmds_session::{Caller, DriveStop, Fate, Grade, Score, State, Verdict, Wish};
use tmds_sim::ghost::{BY_HAND, FROM_ANOTHER, WENT_BACK};

use super::TracksView;
use super::drive::{NARROW, say};
use crate::widgets::Widgets;

/// A new best, or a medal for the first time.
const GOLDEN: Color32 = Color32::from_rgb(255, 214, 90);

/// The finish and what it is beside one's own best. Whether that is something to be glad of. `won`: its medal. What is better, and by how much, is for
/// [`Score`] to say.
fn beside_the_best(
    now: Score,
    won: Option<Grade>,
    known: Option<(Verdict, Option<Grade>)>,
) -> (String, bool) {
    let by = |best: Score| now.beside(best).unwrap_or_default();
    let time = now.text();
    let medal = won.map(|w| format!(" \u{b7} {} medal", w.name()));
    let medal = medal.unwrap_or_default();
    let Some((verdict, first)) = known else {
        return (format!("{time}{medal}"), false);
    };
    match (verdict, first) {
        (Verdict::First, _) => (format!("Your first time here: {time}{medal}"), true),
        (Verdict::Better(best), Some(first)) => {
            let (first, by) = (first.name(), by(best));
            (format!("{time} \u{b7} First {first} here, {by}"), true)
        }
        (Verdict::Better(best), None) => (format!("{time} \u{b7} New best, {}", by(best)), true),
        (Verdict::AsGood, _) => (format!("{time} \u{b7} {}", now.as_good()), false),
        (Verdict::Worse(best), _) => (format!("{time} \u{b7} {} than your best", by(best)), false),
        (Verdict::Apart(bits), _) => {
            let how = match bits {
                b if b & WENT_BACK != 0 => "with going back",
                b if b & FROM_ANOTHER != 0 => "driven on from another drive",
                b if b & BY_HAND != 0 => "with buttons changed by hand",
                _ => "driven step by step",
            };
            (format!("{time} {how}"), false)
        }
    }
}

/// What has become of it.
pub(super) fn become_of(s: &State) -> String {
    match s.at_finish() {
        Some(at) => {
            let name = at.name.as_deref().unwrap_or("Your drive");
            match at.fate {
                Fate::Stored => format!("Stored as {name}"),
                Fate::Waits => format!("{name} is being stored"),
                Fate::OnlyHere => format!("{name} is not stored"),
                Fate::Binned => format!("{name} is in the recycle bin"),
            }
        }
        // It still rolls. That belongs to the drive, too.
        None => "It is stored in a moment".into(),
    }
}

/// The same as a sentence, for whoever leaves the finish.
pub fn what_became_of_it(s: &State) -> &'static str {
    match s.at_finish().map(|a| a.fate) {
        Some(Fate::Stored) => "This drive is stored.",
        Some(Fate::OnlyHere) => {
            "This drive is not stored yet. It stays open in this window, and is tried again."
        }
        Some(Fate::Binned) => "This drive is in the recycle bin.",
        Some(Fate::Waits) | None => "This drive is being stored.",
    }
}

/// Whether the finish at the wheel is stored by itself, or already is. Only the person's own: a program's is never, and a test drive in the builder neither.
/// The finish of a puzzle is stored, too, but has its card (`build/solving.rs`).
fn is_by_itself(s: &State) -> bool {
    s.drive.wheel().is_some_and(|w| {
        let is_by_itself = s.stores_finished() || s.at_finish().is_some();
        let is_theirs = w.who == Caller::Person && !w.is_test();
        w.finish_raw().is_some() && is_theirs && is_by_itself
    })
}

/// Whether this finish has no card, because the drive is stored by itself. What was taken over from a run asks: it can be put there.
pub fn needs_no_card(s: &State) -> bool {
    let is_free = |w: &tmds_session::Wheel| w.run.is_none() && !w.is_kept;
    is_by_itself(s) && s.drive.wheel().is_some_and(is_free)
}

/// On the card of a drive that was taken over from a run: nobody has to choose between the run and their time.
pub fn stored_besides(s: &State) -> Option<String> {
    let at = s.at_finish().filter(|_| is_by_itself(s))?;
    let name = at.name.as_deref().unwrap_or("a drive of its own");
    Some(match at.fate {
        Fate::Stored => format!("It is also stored as {name}."),
        Fate::Waits => format!("It is also being stored as {name}."),
        Fate::OnlyHere => format!("As {name} it is not stored."),
        Fate::Binned => format!("As {name} it is in the recycle bin."),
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
        let Some(now) = s.drive.wheel().and_then(|w| w.score()) else {
            return;
        };
        let race = s.race.as_ref();
        let goals = race.map(|r| r.goals()).unwrap_or_default();
        let won = race.and_then(|r| r.grade_of(now));
        let [mut big, mut mid] = if rect.width() < NARROW {
            [18.0, 14.0]
        } else {
            [26.0, 17.0]
        };
        let p = ui.painter().with_clip_rect(rect);
        let at = egui::pos2(rect.center().x, rect.top() + rect.height() * 0.38);
        let known = s.verdict();
        let (said, is_golden) = beside_the_best(now, won, known);
        let mut below = vec![become_of(&s)];
        if matches!(known, Some((Verdict::AsGood, _))) {
            below.push("the earlier one stays your best".into());
        }
        below.extend(now.nearly(&goals));
        let become_of = below.join(" \u{b7} ");
        // As large as it fits.
        for (text, size) in [(&said, &mut big), (&become_of, &mut mid)] {
            let font = egui::FontId::proportional(*size);
            let wide = p
                .layout_no_wrap(text.clone(), font, Color32::WHITE)
                .size()
                .x;
            *size *= ((rect.width() - 32.0) / wide).clamp(0.5, 1.0);
        }
        let below = at + egui::vec2(0.0, big * 1.2);
        let color = match s.at_finish().map(|a| a.fate) {
            Some(Fate::OnlyHere) => ui.visuals().warn_fg_color,
            _ => Color32::WHITE,
        };
        let lines = [
            (
                at,
                said,
                big,
                if is_golden { GOLDEN } else { Color32::WHITE },
            ),
            (below, become_of, mid, color),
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

    /// In the bar, in the place of **Pause**, which has nothing to do behind the finish. `too_soon`: whoever clicks there now has meant that one.
    pub(super) fn watch_it(
        &self,
        w: &mut Widgets<'_>,
        button: egui::Button<'static>,
        too_soon: bool,
    ) {
        let hover = "Leaves the wheel, and plays this drive from its start";
        if w.button_here(button, hover) && !too_soon {
            self.playback.studio.send(DriveStop::of());
            self.playback.studio.wish(Wish::Watch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each line of the table in `hunting.md` 3.
    #[test]
    fn a_time_is_told_beside_the_best() {
        use Verdict::*;
        let gold = Some(Grade::Gold);
        // The best was so much slower.
        let worth = |by: i32| Score {
            time_raw: 20 * 4096 + by,
            retries: tmds_session::Retries::DontCount,
        };
        let all = [
            (None, None, "0:20.00", false),
            (None, gold, "0:20.00 \u{b7} gold medal", false),
            (
                Some((First, None)),
                None,
                "Your first time here: 0:20.00",
                true,
            ),
            (
                Some((First, gold)),
                gold,
                "Your first time here: 0:20.00 \u{b7} gold medal",
                true,
            ),
            (
                Some((Better(worth(1720)), None)),
                gold,
                "0:20.00 \u{b7} New best, 0:00.41 faster",
                true,
            ),
            // By less than the display shows.
            (
                Some((Better(worth(1)), None)),
                gold,
                "0:20.00 \u{b7} New best, 0:00.01 faster",
                true,
            ),
            (
                Some((Better(worth(1720)), gold)),
                gold,
                "0:20.00 \u{b7} First gold here, 0:00.41 faster",
                true,
            ),
            (
                Some((AsGood, None)),
                gold,
                "0:20.00 \u{b7} As fast as your best",
                false,
            ),
            (
                Some((Worse(worth(-4096)), None)),
                gold,
                "0:20.00 \u{b7} 0:01.00 slower than your best",
                false,
            ),
            (
                Some((Apart(WENT_BACK), None)),
                gold,
                "0:20.00 with going back",
                false,
            ),
            (
                Some((Apart(FROM_ANOTHER), None)),
                None,
                "0:20.00 driven on from another drive",
                false,
            ),
            (
                Some((Apart(BY_HAND), None)),
                None,
                "0:20.00 with buttons changed by hand",
                false,
            ),
            (
                Some((Apart(16), None)),
                None,
                "0:20.00 driven step by step",
                false,
            ),
        ];
        for (known, won, said, is_golden) in all {
            let now = beside_the_best(worth(0), won, known);
            assert_eq!(now, (said.to_owned(), is_golden));
        }
    }
}
