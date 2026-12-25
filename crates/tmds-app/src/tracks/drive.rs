//! Driving yourself, in the Tracks view: the button beside Play, the bar and the race display while somebody drives, the keys, and what can
//! be done with a drive afterwards. The car and the clock are the session's (`tmds-session`, `drive.rs`), the keys `crate::keys`'.

#![forbid(clippy::disallowed_methods)]

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, FontId};
use tmds_core::hzc::Hzc;
use tmds_core::tracks::{HudTime, Track};
use tmds_session::{
    Against, Change, Check, Does, DriveBringBack, DriveKeepLast, DrivePause, DriveResume,
    DriveSetKeys, DriveStart, DriveStop, DriveTakeOver, Driving, GhostKey, GhostsFollow,
    GhostsRemove, GhostsSet, Grade, LastDrive, Moment, PlaybackSeek, PlaybackSet, Retries, Score,
    StartSign, Status, Stored, Wheel, When, Whence, Wish, World, best_is_called, gap, point_name,
    retries_text,
};
use tmds_sim::{CarModel, SetupError, TrackMap};

use super::build::BACK;
use super::camera::Mode;
use super::drive_hint::{self, Hint};
use super::finish_line::{needs_no_card, stored_besides, what_became_of_it};
use super::garage::Car;
use super::ghost_ui::{gap_color, raw_time};
use super::{Playback, TracksView};
use crate::keys::{Chosen, GOES_ON, again, back};
use crate::save::{Kind, Saver};
use crate::viewers::on_a_phone;
use crate::widgets::Widgets;

/// Steps for which the last checkpoint stays on the screen.
const SPLIT_SHOWN: i64 = 200;
/// Late updates in a second from which on it is said that the race is too slow.
const TOO_LATE: u32 = 6;
/// Squared distances from the driver's car (u): nearer than the first, another car is not drawn, nearer than the second it has no
/// shadow. The game's rule for the medals round the player (`docs/formats/ghosts.md` 5.5).
const HIDE: f64 = 0x19A as f64 / 4096.0;
const NO_SHADOW: f64 = 0x5000 as f64 / 4096.0;

/// What of driving is the view's own.
#[derive(Default)]
pub struct DriveView {
    /// A driving key or a pad has been used. Until then the keys are shown with every drive: a phone has none.
    knows_keys: bool,
    /// They are shown now.
    pub(super) keys_open: bool,
    /// Waits for a key to be pressed for this.
    changing: Option<Does>,
    /// Stop was pressed: what is to become of the drive?
    pub(super) stopping: bool,
    /// The camera from before.
    before: Option<Mode>,
    was_on: bool,
    /// The drive that was kept last, until somebody has read that.
    pub(super) kept: Option<GhostKey>,
    /// What [`tmds_session::State::kept_last`] has said before.
    last: Option<(u64, u32)>,
    /// Those of the held drives that the person does not want to be told of any more.
    not_wanted: Vec<u64>,
    /// The kept drive that is being saved as a file.
    saving: Option<u32>,
    /// If that is a run: what of it is being saved. It may be changed before the file is there.
    saving_run: Option<std::sync::Arc<tmds_session::Run>>,
    /// The one that was saved last: what is in its file is said below it.
    told_file: Option<u32>,
    /// The followed ghost is being given another name: which one, and what has been typed.
    renaming: Option<(GhostKey, Option<String>)>,
    /// Ctrl or the like was pressed for this.
    refused_key: bool,
    /// When the finish was seen first, in egui's time.
    finished_at: Option<f64>,
    pub hint: Hint,
    pub saver: Saver,
}

/// So long nothing happens where another button was just before.
const TOO_SOON: f64 = 0.5;
/// From this width of the bar on there is room in it for whom somebody races. Else it is on the card with the keys.
const HAS_AGAINST: f32 = 640.0;
/// Below this a picture has no room for messages between the lines of the finish and the clock.
const LOW: f32 = 360.0;

/// Where the picture of the race has room for what the app has to say. As it was in the last frame: the bars are there before the picture.
#[derive(Clone, Copy)]
struct FreePlace {
    pass: u64,
    /// `None`: a card lies over it.
    rect: Option<egui::Rect>,
}

impl FreePlace {
    fn id() -> egui::Id {
        egui::Id::unique("the free place over the race")
    }
}

/// The free place over the race. `None`: a card is there, or nobody drives.
pub fn free_place(ctx: &egui::Context) -> Option<egui::Rect> {
    let last = ctx.data(|d| d.get_temp::<FreePlace>(FreePlace::id()))?;
    let is_now = ctx.cumulative_pass_nr() <= last.pass + 1;
    last.rect.filter(|_| is_now)
}

fn picture_id() -> egui::Id {
    egui::Id::unique("the picture under messages")
}

/// Where messages lie while nobody drives: over the picture of the open track, of the builder or of the block editor. `None`: none of them is shown.
pub fn picture_place(ctx: &egui::Context) -> Option<egui::Rect> {
    let last = ctx.data(|d| d.get_temp::<FreePlace>(picture_id()))?;
    let is_now = ctx.cumulative_pass_nr() <= last.pass + 1;
    last.rect.filter(|_| is_now)
}

/// `has_row`: at its upper edge are buttons, and messages lie below those.
pub(super) fn tell_picture_place(ui: &egui::Ui, mut rect: egui::Rect, has_row: bool) {
    if has_row {
        *rect.top_mut() += 8.0 + ui.spacing().interact_size.y;
    }
    let place = FreePlace {
        pass: ui.ctx().cumulative_pass_nr(),
        rect: Some(rect),
    };
    ui.ctx().data_mut(|d| d.insert_temp(picture_id(), place));
}

/// What lies there.
pub fn over_the_race() -> egui::Id {
    egui::Id::unique("over_the_race")
}

/// How high that is just now.
fn over_the_race_height(ctx: &egui::Context) -> f32 {
    let id = egui::LayerId::new(egui::Order::Foreground, over_the_race());
    let is_there = ctx.memory(|m| m.areas().is_visible(&id));
    let place = ctx.memory(|m| m.area_rect(over_the_race()));
    place.filter(|_| is_there).map_or(0.0, |r| r.height() + 8.0)
}

/// Letters of a name, as the library takes them.
const NAME: usize = crate::library::rules::MAX_NAME;

/// The word on the button for the last checkpoint, before there is one and after.
pub(super) const TO_THE: [&str; 2] = ["To the start", "Checkpoint"];

/// How the buttons under the picture are drawn: as roomy as they fit into as few rows as there have to be.
#[derive(Clone, Copy)]
struct Fit {
    /// Each is at least so wide.
    least: f32,
    /// Which have their key beside the word.
    keys: fn(Does, &str) -> bool,
}

impl Fit {
    const ALL: [Self; 6] = [
        Self {
            least: 72.0,
            keys: |_, _| true,
        },
        Self {
            least: 0.0,
            keys: |_, _| true,
        },
        // What takes hardly any room, but not "Backspace".
        Self {
            least: 0.0,
            keys: |d, key| key.len() <= 3 || d == Does::Restart,
        },
        Self {
            least: 0.0,
            keys: |_, key| key.len() <= 3,
        },
        Self {
            least: 0.0,
            keys: |d, _| d == Does::Restart,
        },
        Self {
            least: 0.0,
            keys: |_, _| false,
        },
    ];

    /// `row`: the words of the buttons, and their keys. `pair`: the one with another button at its side, and how wide both are.
    fn of(ui: &egui::Ui, row: &[(&str, Option<(Does, &str)>)], pair: (&str, f32)) -> Self {
        let width = |text: &str, small: bool| {
            let font = if small {
                FontId::proportional(SMALL)
            } else {
                egui::TextStyle::Button.resolve(ui.style())
            };
            let text = ui
                .painter()
                .layout_no_wrap(text.to_owned(), font, Color32::WHITE);
            text.size().x
        };
        let space = ui.spacing();
        let rows = |fit: &Self| {
            let (mut rows, mut x) = (1, 0.0);
            for (text, key) in row {
                let key = key.filter(|(d, k)| (fit.keys)(*d, k));
                let key = key.map_or(0.0, |(_, k)| width(k, true) + 2.0 * space.icon_spacing);
                let button = width(text, false) + key + 2.0 * space.button_padding.x;
                let button = if *text == pair.0 {
                    pair.1
                } else {
                    button.max(fit.least)
                };
                if x > 0.0 && x + button > ui.available_width() {
                    (rows, x) = (rows + 1, 0.0);
                }
                x += button + space.item_spacing.x;
            }
            rows
        };
        let fewest = rows(&Self::ALL[5]);
        let mut all = Self::ALL.into_iter();
        all.find(|f| rows(f) <= fewest).unwrap_or(Self::ALL[5])
    }

    fn button(self, text: &str, key: Option<(Does, &str)>) -> egui::Button<'static> {
        let button = egui::Button::new(text.to_owned()).min_size(egui::vec2(self.least, 30.0));
        match key.filter(|(d, k)| (self.keys)(*d, k)) {
            Some((_, key)) => button.shortcut_text(small(key)),
            None => button,
        }
    }
}

/// A key beside a word: smaller and quieter, but it has to be read at a glance.
pub(super) fn small(key: &str) -> egui::RichText {
    egui::RichText::new(key.to_owned())
        .size(SMALL)
        .color(Color32::from_gray(160))
}
const SMALL: f32 = 11.5;

/// What a finish is worth, in words, and how much was missing for more.
pub(super) fn result(
    score: Score,
    won: Option<Grade>,
    goals: &[(Grade, u32)],
) -> (String, Option<String>) {
    let title = match won {
        Some(Grade::Author) => "Author medal!",
        Some(Grade::Gold) => "Gold medal!",
        Some(Grade::Silver) => "Silver medal!",
        Some(Grade::Bronze) => "Bronze medal!",
        None => "No medal this time",
    };
    (title.to_owned(), score.missing(goals))
}

/// What becomes of a run if a drive goes into it that is one's own from this step on, or all of it.
fn into_the_run(driven_from: Option<i64>) -> String {
    let what = match driven_from {
        Some(step) => {
            let raw = step
                .max(0)
                .saturating_mul(i64::from(tmds_core::ghosts::TICK));
            let at = HudTime::from_raw(i32::try_from(raw).unwrap_or(i32::MAX));
            format!("From {at} on the run is what you have driven; what it had there is gone.")
        }
        None => "You have begun again, so this drive replaces the whole run.".to_owned(),
    };
    format!("{what} Ctrl+Z brings the old one back.")
}

/// What becomes of a drive that is in the library. There is no original of it elsewhere, and a browser can clear what it keeps.
const KEPT_HERE: &str = if cfg!(target_arch = "wasm32") {
    "You find it on this track the next time, and in the library. But your browser may clear what it keeps: save a drive that you care about as a \
     file."
} else {
    "You find it on this track the next time, and in the library."
};

/// What becomes of a drive that is only here, said plainly: nobody should lose one by surprise.
const ONLY_HERE: &str = if cfg!(target_arch = "wasm32") {
    "It stays until you close this page. Save it as a file: \"Add file\" opens it again."
} else {
    "It stays until you close the program. Save it as a file: \"Add file\" opens it again."
};

/// How long chosen keys last if they cannot be stored.
const KEYS_LAST: &str = if cfg!(target_arch = "wasm32") {
    "Keys you choose last until you close this page."
} else {
    "Keys you choose last until you close the program."
};

/// What a gamepad does, where there can be one.
const PAD: &str = if cfg!(any(windows, target_os = "macos", target_arch = "wasm32")) {
    "Gamepad: the stick or the cross steers, A or the right trigger accelerates, B, X or the left trigger brakes, Y goes back to the last \
     checkpoint, RB restarts, LB goes back 2 seconds, Menu (Start) pauses, View (Select) changes the camera. Up on the cross is the horn."
} else {
    "Gamepads don't work in this program on Linux yet. They do in the browser version."
};
/// Browsers know the buttons of some pads only by their numbers.
const PAD_LIMIT: &str = if cfg!(target_arch = "wasm32") {
    " If nothing happens, your browser doesn't know this pad's buttons, and it can't be used here."
} else {
    ""
};

/// "2026-12-23", from days since 1970-01-01 ([the rule](https://howardhinnant.github.io/date_algorithms.html#civil_from_days)).
pub fn date(days: u32) -> String {
    let z = u64::from(days) + 719_468;
    let (era, of_era) = (z / 146_097, z % 146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// What is done, in the words of the list of keys, and what there is to know about it.
fn words(d: Does) -> (&'static str, &'static str) {
    match d {
        Does::Left => ("Steer left", ""),
        Does::Right => ("Steer right", ""),
        Does::Accelerate => ("Accelerate", "A on the console"),
        Does::Brake => (
            "Brake, reverse",
            "B on the console. In the air it slows the car, too.",
        ),
        Does::AirBrake => (
            "Slow down in the air only",
            "Down on the console. It does nothing on the ground, so you can hold it for a landing without braking.",
        ),
        Does::Respawn => (
            "Back to the last checkpoint",
            "X on the console. The clock runs on. Before the first checkpoint it is a restart.",
        ),
        Does::Horn => (
            "Horn",
            "R on the console. A stored drive has it, too, whether the sound is on or not.",
        ),
        Does::Restart => (
            "Restart",
            "From the countdown, also after the finish. While you watch a race it begins a drive.",
        ),
        Does::Back => (
            "Back 2 seconds",
            "Undoes a mistake. What was driven since is gone.",
        ),
        Does::Pause => ("Pause", GOES_ON),
        Does::Camera => ("Next camera", "SELECT on the console: near, bumper, far"),
    }
}

/// Text that can be read on any ground.
pub(super) fn say(
    p: &egui::Painter,
    at: egui::Pos2,
    anchor: Align2,
    text: &str,
    size: f32,
    color: Color32,
) {
    let font = FontId::proportional(size);
    let shadow = Color32::from_black_alpha(200);
    let by = (size / 16.0).max(1.0);
    p.text(at + egui::vec2(by, by), anchor, text, font.clone(), shadow);
    p.text(at, anchor, text, font, color);
}

/// What the app's own display takes of the lower edge: see [`super::race_display::lower_edge`].
fn own_lower_edge(width: f32, has_laps: bool) -> [f32; 3] {
    let is_small = width < NARROW;
    let [clock, speed, high] = if is_small {
        [100.0, 120.0, 44.0]
    } else {
        [135.0, 165.0, 56.0]
    };
    let lap = if is_small { 20.0 } else { 25.0 };
    [clock, speed, high + if has_laps { lap } else { 0.0 }]
}

/// Below this width of the picture there is no room for things beside each other.
pub(super) const NARROW: f32 = 520.0;

/// The signs of the start in plain numbers, where the game's own pictures cannot be shown.
pub(super) fn plain_start_sign(p: &egui::Painter, rect: egui::Rect, sign: StartSign) {
    let big = if rect.width() < NARROW { 24.0 } else { 34.0 };
    let middle = egui::pos2(rect.center().x, rect.top() + rect.height() * 0.28);
    let (size, color) = match sign {
        StartSign::Go => (big * 2.0, Color32::from_rgb(120, 230, 120)),
        _ => (big * 2.6, Color32::WHITE),
    };
    say(p, middle, Align2::CENTER_CENTER, sign.text(), size, color);
}

fn keep(fastest: bool) -> DriveKeepLast {
    DriveKeepLast {
        fastest,
        ..DriveKeepLast::of()
    }
}

/// A card in the middle of the picture.
pub(super) fn card(ui: &egui::Ui, rect: egui::Rect, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    let width = (rect.width() - 24.0).clamp(200.0, 460.0);
    egui::Area::new(egui::Id::unique(name))
        .order(egui::Order::Foreground)
        .pivot(Align2::CENTER_CENTER)
        .fixed_pos(rect.center())
        .constrain_to(rect)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(width);
                add(ui);
                if crate::touch::waits_for_fingers(ui.ctx(), name) {
                    crate::widgets::cover(ui);
                }
            });
        });
}

/// A line above the bar with what can be done, and OK. Whether that was pressed.
/// `ok`: the last button, and what it does.
fn line(
    ui: &mut egui::Ui,
    id: &'static str,
    text: &str,
    ok: [&str; 2],
    add: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut close = false;
    egui::Panel::bottom(id).show(ui, |ui| {
        ui.add_space(2.0);
        // Between large buttons the lines of a text would be far apart.
        let is_above = crate::phone::is_for_fingers(ui.ctx());
        if is_above {
            ui.strong(text);
        }
        ui.horizontal_wrapped(|ui| {
            if !is_above {
                ui.strong(text);
            }
            add(ui);
            close = crate::widgets::button_here(ui, ok[0], ok[1]);
        });
        ui.add_space(2.0);
    });
    close
}

/// Whom somebody races at this moment.
fn against_text(p: &Playback) -> String {
    let s = p.state();
    // Before the start: whom it will be.
    let raced = s.drive.wheel().map_or_else(|| s.rival(), |w| w.against);
    let whom = match raced {
        None => "Nobody".to_owned(),
        Some(k) if s.is_my_best(k) || s.races_my_best() => "My best".to_owned(),
        Some(GhostKey::Medal(tmds_core::ghosts::Medal::Gold)) => "Gold".to_owned(),
        Some(k) => {
            let name = p.name(k);
            match name.char_indices().nth(16) {
                Some((at, _)) => format!("{}\u{2026}", &name[..at]),
                None => name,
            }
        }
    };
    format!("Against: {whom}")
}

/// The button with that, and the list behind it. What is chosen there stays, on every track.
pub(super) fn against_list(p: &Playback, w: &mut Widgets<'_>, high: f32) {
    let mut text = against_text(p);
    /// The small arrow at the end of such a button.
    const ARROW: f32 = 8.0;
    // At the end of a row of a small phone.
    let font = egui::TextStyle::Button.resolve(w.ui.style());
    let laid =
        w.ui.painter()
            .layout_no_wrap(text.clone(), font, Color32::WHITE);
    let wide = laid.size().x;
    let needs = wide + 2.0 * w.ui.spacing().button_padding.x;
    if high > 0.0 && needs + ARROW > w.ui.available_width() {
        text = "Against".into();
    }
    let was = std::mem::replace(&mut w.ui.spacing_mut().interact_size.y, high);
    let hover = "Whom you race: whose car is on the track with you, and whose times are compared with yours";
    w.chosen_list(&text, hover, |w| rivals(p, w));
    w.ui.spacing_mut().interact_size.y = was;
}

fn rivals(p: &Playback, w: &mut Widgets<'_>) {
    let by_touch = crate::touch::is_used(w.ui.ctx());
    if by_touch {
        w.ui.spacing_mut().interact_size.y = crate::touch::SMALL;
    }
    let (now, all) = {
        let s = p.state();
        let time = |k: GhostKey| s.score_of(k).map(Score::text);
        let followed = s.followed_rival();
        // What counts from the next start on, which can be somebody new.
        let rival = s.rival();
        let is_followed = followed.is_some() && rival == followed;
        let now = (!is_followed).then(|| s.against());
        let of = |name: &str, time: Option<String>| match time {
            Some(t) => format!("{name} \u{b7} {t}"),
            None => name.to_owned(),
        };
        let best = s.my_best().map(|b| b.score.text());
        let gold = GhostKey::Medal(tmds_core::ghosts::Medal::Gold);
        // A platform track has no ghosts of the game's.
        let has_gold = s.race.as_ref().is_some_and(|r| r.entry(gold).is_some());
        let mine = match best {
            Some(t) => of("My best", Some(t)),
            None if !s.knows_my_best() => "My best \u{b7} not known yet".to_owned(),
            None if has_gold => "My best \u{b7} none yet, so gold".to_owned(),
            None => "My best \u{b7} none yet".to_owned(),
        };
        let gold = of(
            "Gold",
            time(GhostKey::Medal(tmds_core::ghosts::Medal::Gold)),
        );
        let mut all = Vec::new();
        if let Some(k) = followed {
            all.push((None, of(&p.name(k), time(k))));
        }
        all.push((Some(Against::MyBest), mine));
        if has_gold {
            all.push((Some(Against::Gold), gold));
        }
        all.push((Some(Against::Nobody), "Nobody".to_owned()));
        (now, all)
    };
    for (choice, text) in all {
        if w.choice_here(choice == now, &text) {
            p.studio.race_against(choice);
        }
    }
    w.ui.set_max_width(250.0);
    w.ui.weak("A new best is raced from the next start on.");
    if by_touch {
        // The card with the keys, where these are otherwise, is not there for whoever has none.
        w.ui.separator();
        countdown_switch(p, w);
        store_switch(p, w);
        gas_switch(p, w);
        pixels_switch(p, w, true);
    }
}

/// Whether a race that cannot keep up has a picture with fewer pixels. `says`: also what that is, where nobody can rest a mouse on it.
pub(super) fn pixels_switch(p: &Playback, w: &mut Widgets<'_>, says: bool) {
    const DOES: &str =
        "Only while a race can't keep up. Clock, buttons and saved videos stay sharp.";
    let mut on = p.fewer_pixels.get();
    w.checkbox_here(&mut on, "Fewer pixels when it is slow", DOES);
    p.fewer_pixels.set(on);
    if says {
        w.ui.set_max_width(260.0);
        w.ui.vertical(|ui| ui.weak(DOES));
    }
}

/// *Gas by itself*, with what it does and why it is off at first: on a phone nothing can be read beside a mouse.
pub(super) fn gas_switch(p: &Playback, w: &mut Widgets<'_>) {
    const DOES: &str = "Each thumb steers to its side, and the brake is above. A second thumb lets go of the gas for as long as it is down.";
    const WHY: &str = "Off at first: it is easier, but slower, because fast drives let go of the gas again and again.";
    let mut on = p.gas_by_itself.get();
    w.checkbox_here(&mut on, "Gas by itself", DOES);
    p.gas_by_itself.set(on);
    w.ui.set_max_width(260.0);
    w.ui.vertical(|ui| {
        ui.weak(DOES);
        ui.weak(WHY);
    });
}

/// Whether a restart has only the last second of the countdown.
pub(super) fn countdown_switch(p: &Playback, w: &mut Widgets<'_>) {
    let was_short = p.state().wants_short_countdown();
    let mut is_short = was_short;
    let hover = "One second instead of three. Steering counts from that second on: if you like to turn the wheels for longer before the start, switch it \
                 off. The button Drive always has the whole countdown.";
    w.checkbox_here(&mut is_short, "A short countdown after a restart", hover);
    if is_short != was_short {
        w.studio().want_short_countdown(is_short);
    }
}

pub(super) const SMOOTH: &str = "The car glides from step to step on screens that show more than 60 pictures a second. You see it a sixtieth of a second later \
                                 then. The drive itself stays the same.";
pub(super) const REMIND: &str = "Remind me of the keys after a crash";
pub(super) const REMINDS: &str = "One quiet line after a crash, on the roof, in a fall or off the track: which key brings you back. Once in a try, and not any more \
                                  when you have used the one for the last checkpoint.";

/// Which key does what, each with the way to another one. `changing`: for what a key is waited for; `refused_key`: that one could not be taken.
fn keys_grid(
    ui: &mut egui::Ui,
    studio: &tmds_session::Studio,
    (changing, refused_key): (&mut Option<Does>, &mut bool),
    is_narrow: bool,
) {
    if let Some(d) = *changing {
        match crate::keys::chosen(ui.ctx()) {
            Chosen::NotYet => {}
            Chosen::System => *refused_key = true,
            Chosen::Never => *changing = None,
            Chosen::Key(key) => {
                studio.send(DriveSetKeys::of(d, vec![key]));
                *changing = None;
            }
        }
    }
    if changing.is_none() {
        *refused_key = false;
    }
    let keys = studio.read().keys.clone();
    egui::Grid::new("tracks_keys_grid")
        .num_columns(if is_narrow { 1 } else { 3 })
        .striped(true)
        .show(ui, |ui| {
            for d in Does::ALL {
                let (what, more) = words(d);
                let name = |ui: &mut egui::Ui| {
                    let label = ui.label(what);
                    if !more.is_empty() {
                        label.on_hover_text(more);
                    }
                };
                let of: Vec<String> = keys
                    .of(d)
                    .iter()
                    .map(|k| crate::keys::label(ui.ctx(), k))
                    .collect();
                let text = match *changing == Some(d) {
                    true if *refused_key => "not that one, press another".into(),
                    true => "press a key".to_owned(),
                    false if of.is_empty() => "none".to_owned(),
                    false => of.join("  or  "),
                };
                let its_keys = |ui: &mut egui::Ui| {
                    ui.strong(text);
                    let w = &mut Widgets::new(ui, studio);
                    let button = egui::Button::new("Change").small();
                    if w.button_here(button, "Then press the key you want for this") {
                        *changing = Some(d);
                    }
                };
                if is_narrow {
                    ui.vertical(|ui| {
                        name(ui);
                        ui.horizontal_wrapped(its_keys);
                    });
                } else {
                    name(ui);
                    its_keys(ui);
                }
                ui.end_row();
            }
        });
}

/// If any is another one than in the beginning.
fn usual_keys(w: &mut Widgets<'_>) {
    if w.studio().read().keys == tmds_session::Keys::default() {
        return;
    }
    let usual = Does::ALL.map(|d| DriveSetKeys::of(d, Change::Reset).into());
    let hover = "Every key as it was in the beginning";
    w.button_for_all(egui::Button::new("Usual keys"), hover, usual);
}

/// Whether finished drives are stored by themselves. Grey where nothing can be stored.
pub(super) fn store_switch(p: &Playback, w: &mut Widgets<'_>) {
    let was_stored = p.state().wants_finished_stored();
    let can_store = p.state().can_store_finished();
    let mut store = was_stored && can_store;
    let hover = "Every drive that you finish goes into your library, without a question. Switched off, you choose after each finish.";
    let studio = w.studio();
    w.ui.add_enabled_ui(can_store, |ui| {
        let w = &mut Widgets::new(ui, studio);
        w.checkbox_here(&mut store, "Store finished drives", hover);
    });
    if !can_store {
        w.ui.weak("Your library stores nothing at the moment. The page Library says why.");
    } else if store != was_stored {
        studio.want_finished_stored(store);
    }
}

impl TracksView {
    #[cfg(test)]
    pub(super) fn now_knows_keys(&mut self, knows: bool) {
        self.driving.knows_keys = knows;
    }

    #[cfg(test)]
    pub(super) fn knows_keys(&self) -> bool {
        self.driving.knows_keys
    }

    pub(super) fn is_driving(&self) -> bool {
        self.playback.state().drive.is_on()
    }

    /// Beside Play. It is on every race, and only there: this bar is.
    pub(super) fn drive_button(&self, w: &mut Widgets<'_>, has_room: bool) {
        let (size, wide) = if has_room { (18.0, 72.0) } else { (16.0, 54.0) };
        let text = egui::RichText::new("Drive").size(size).strong();
        let button = egui::Button::new(text).min_size(egui::vec2(wide, 30.0));
        let hover = "Drive this track yourself, against the ghosts that are shown";
        let key = {
            let s = self.playback.state();
            crate::keys::shown(w.ui.ctx(), &s.keys, Does::Restart)
        };
        let key = key.map(|k| format!(". Key: {k}")).unwrap_or_default();
        w.button(button, &format!("{hover}{key}"), DriveStart::of);
    }

    /// Pictures between the steps: for whoever watches, and for whoever drives.
    pub(super) fn smooth_option(&self, ui: &mut egui::Ui, text: &str, hover: &str) {
        let smooth = self.playback.state().stage.transport.smooth;
        let w = &mut Widgets::new(ui, &self.playback.studio);
        w.checkbox_with(smooth, text.into(), hover, |on| PlaybackSet {
            smooth: Some(on),
            ..PlaybackSet::of()
        });
    }

    /// Somebody has got to the wheel, or left it, since the last frame.
    fn follow_the_drive(&mut self, ctx: &egui::Context) {
        crate::keys::learn_all(ctx);
        let last = self.playback.state().kept_last();
        if !self.is_driving() {
            // One that undo has taken away and that is there again is told of again, too.
            if let Some((_, n)) = last.filter(|_| last != self.driving.last) {
                self.driving.kept = Some(GhostKey::Number(n));
            }
            self.driving.last = last;
        }
        let (is_on, is_persons) = {
            let s = self.playback.state();
            let is_persons = s.drive.who() == Some(tmds_session::Caller::Person);
            (s.drive.is_on(), is_persons)
        };
        if is_on == self.driving.was_on {
            return;
        }
        self.driving.was_on = is_on;
        self.driving.stopping = false;
        self.driving.changing = None;
        self.sound_open.set(false);
        self.driving.saver.clear();
        if is_on {
            self.driving.hint.begin();
            self.driving.kept = None;
            self.driving.before = Some(self.mode);
            // A test drive begins at once, and has a line for that ([`Self::trial_keys`]).
            let has_no_card = crate::touch::is_used(ctx) || self.is_testing();
            self.driving.keys_open = is_persons && !self.driving.knows_keys && !has_no_card;
            self.set_mode(Mode::Follow);
            return;
        }
        if let Some(id) = self.view_id {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        let before = self.driving.before.take();
        // A kept drive is followed from where it ended.
        if let Some(mode) = before.filter(|_| self.driving.kept.is_none()) {
            self.set_mode(mode);
        }
    }

    /// The whole view while somebody drives: the picture, and a small bar. Whether somebody does.
    pub(super) fn drive_ui(&mut self, ui: &mut egui::Ui) -> bool {
        self.follow_the_drive(ui.ctx());
        if !self.is_driving() {
            return false;
        }
        self.close_a_card(ui.ctx());
        self.follow_the_trial(ui.ctx());
        self.screen.load(super::LOAD_BUDGET);
        let loads_track = self.screen.picture.loading.is_some();
        let loads_cars = self.step_ghosts(ui.ctx());
        if crate::touch::is_used(ui.ctx()) {
            self.drive_by_touch(ui);
        } else {
            egui::Panel::bottom("tracks_drive").show(ui, |ui| self.drive_bar(ui));
            if self.has_lab() {
                self.lab_side(ui);
            }
            self.drive_picture(ui);
        }
        // Escape is for the way back to the builder then, and not a pause.
        if self.has_card() || self.is_testing() {
            crate::keys::card_is_open(ui.ctx());
        }
        let waits = {
            let s = self.playback.state();
            let begun = s.drive.wheel().is_some_and(Wheel::has_begun);
            let is_covered = self.driving.keys_open || self.sound_open.get();
            if !loads_track && !loads_cars && s.is_ready() && !is_covered {
                self.playback.studio.tell_ready_to_drive();
            }
            !begun && !self.driving.keys_open
        };
        // On a lost device nothing is loaded any more, and nothing begins.
        if waits && !self.screen.device_lost() {
            ui.ctx().request_repaint();
        }
        true
    }

    pub(super) fn drive_picture(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        self.viewport(ui);
        self.drive_over(ui, rect);
        self.tell_free_place(ui.ctx(), rect);
    }

    /// Where messages can lie: above the clock and the speed. Under an open card there is no place. A phone on its side has no room for that and the lines of
    /// the finish: the clock says nothing then that those don't, so messages lie over it.
    fn tell_free_place(&self, ctx: &egui::Context, rect: egui::Rect) {
        let has_finished = {
            let s = self.playback.state();
            s.drive.wheel().is_some_and(|w| w.finish_raw().is_some())
        };
        let taken = if has_finished && rect.height() < LOW {
            0.0
        } else {
            self.lower_edge(ctx, rect)[2]
        };
        let mut free = rect;
        free.set_bottom(rect.bottom() - taken - 8.0);
        let place = FreePlace {
            pass: ctx.cumulative_pass_nr(),
            rect: (!self.has_card()).then_some(free),
        };
        ctx.data_mut(|d| d.insert_temp(FreePlace::id(), place));
    }

    /// What stands at the lower edge: how far it reaches from the left, from the right, and upwards.
    fn lower_edge(&self, ctx: &egui::Context, rect: egui::Rect) -> [f32; 3] {
        let [clock, speed, high] = self.display_edge(rect);
        [clock, speed, high + self.tries_height(ctx, rect)]
    }

    /// The same for the race display alone.
    pub(super) fn display_edge(&self, rect: egui::Rect) -> [f32; 3] {
        let s = self.playback.state();
        let has_laps = s.drive.wheel().is_some_and(|w| w.lap().1 > 1);
        if self.has_games_display() {
            super::race_display::lower_edge(rect.size(), has_laps)
        } else {
            own_lower_edge(rect.width(), has_laps)
        }
    }

    /// A card that somebody has opened lies over the picture. That of the finish is none of those.
    pub(super) fn has_card(&self) -> bool {
        self.driving.keys_open || self.sound_open.get() || self.driving.stopping
    }

    /// Escape closes that card, and the race goes on waiting. Not while it asks for a key, nor before the race has begun: closing it begins the countdown
    /// then, and that has a button.
    fn close_a_card(&mut self, ctx: &egui::Context) {
        let has_begun = {
            let s = self.playback.state();
            s.drive.wheel().is_some_and(Wheel::has_begun)
        };
        let can = has_begun && self.has_card() && self.driving.changing.is_none();
        if !can || !crate::keys::leaves_card(ctx) {
            return;
        }
        // What lies on top.
        if self.driving.keys_open {
            self.driving.keys_open = false;
        } else if self.sound_open.get() {
            self.sound_open.set(false);
        } else {
            self.driving.stopping = false;
        }
    }

    /// The driver's car, for the picture.
    pub(super) fn drivers_car(&self) -> Option<Car> {
        let s = self.playback.state();
        let w = s.drive.wheel()?;
        if !self.screen.picture.garage.has_paint(w.skin) {
            return None;
        }
        let lamps = s.looks_of_the_driver().lamps;
        Some(Car {
            lamps: lamps.map(|l| [l.brake, l.reverse]),
            skin: w.skin,
            parts: w.car(self.rig()?)?,
            shadow: true,
            solid: 100,
            tint: [0; 4],
        })
    }

    /// Whether a ghost's car is drawn beside the driver's, and with its shadow. `at`: its place, raw.
    pub(super) fn beside_the_driver(&self, at: [i32; 3]) -> (bool, bool) {
        let s = self.playback.state();
        let Some(w) = s.drive.wheel().filter(|_| self.playback.hide_overlaps) else {
            return (true, true);
        };
        let me = w.position();
        let apart = |k: usize| (f64::from(at[k]) / 4096.0 - f64::from(me[k])).powi(2);
        let apart = apart(0) + apart(1) + apart(2);
        (apart > HIDE, apart >= NO_SHADOW)
    }

    /// Whether the finish is so new that whoever presses something has not seen it yet. To be asked in every pass.
    pub(super) fn has_just_finished(&mut self, ctx: &egui::Context) -> bool {
        self.has_finished_within(ctx, TOO_SOON)
    }

    pub(super) fn has_finished_within(&mut self, ctx: &egui::Context, seconds: f64) -> bool {
        let finished = {
            let s = self.playback.state();
            s.drive.wheel().is_some_and(|w| w.finish_raw().is_some())
        };
        let now = crate::widgets::time(ctx);
        let since = finished.then(|| *self.driving.finished_at.get_or_insert(now));
        self.driving.finished_at = since;
        since.is_some_and(|at| now - at < seconds)
    }

    // --- the bar --------------------------------------------------------------------------------------------

    fn drive_bar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        let ctx = ui.ctx().clone();
        let keys = self.playback.state().keys.clone();
        let is_test = self.is_testing();
        // Escape leads back to the builder then, whatever it does elsewhere.
        let named = |d: Does| {
            let mut own = keys.of(d).iter();
            let is_free = |k: &&String| !(is_test && k.as_str() == "Escape");
            match is_test {
                true => own.find(is_free).map(|k| crate::keys::label(&ctx, k)),
                false => crate::keys::shown(&ctx, &keys, d),
            }
        };
        let hint = |d: Does| {
            let (_, more) = words(d);
            let key = named(d).map(|k| format!(" Key: {k}"));
            let end = if more.ends_with('.') { "" } else { "." };
            format!("{more}{end}{}", key.unwrap_or_default())
        };
        let (paused, over, began, to_start, finished) = {
            let s = self.playback.state();
            let w = s.drive.wheel();
            let status = w.map(Wheel::status);
            let began = w.is_some_and(Wheel::has_begun);
            (
                began && status == Some(Status::Paused),
                matches!(status, Some(Status::Over | Status::Full)),
                began,
                w.is_none_or(drive_hint::goes_to_start),
                w.is_some_and(|w| w.finish_raw().is_some()),
            )
        };
        let looks_back = crate::keys::looks_back(&self.playback.state());
        let is_short = self.playback.state().wants_short_countdown();
        // Nothing has to be decided then, and nothing is left to be paused.
        let is_stored = needs_no_card(&self.playback.state());
        let too_soon = self.has_just_finished(&ctx);
        // Nobody is raced on a track that is being built.
        let has_against = !is_test && ui.available_width() >= HAS_AGAINST;
        let against = format!("{}   ", against_text(&self.playback));
        let held: Vec<(String, bool)> = self
            .held_here()
            .into_iter()
            .map(|(which, score, _, fastest)| {
                (
                    format!("Keep the {which} drive ({})", score.text()),
                    fastest,
                )
            })
            .collect();
        let of = [Does::Pause, Does::Restart, Does::Respawn, Does::Back].map(|d| (d, named(d)));
        let key = |i: usize| of[i].1.as_deref().map(|k| (of[i].0, k));
        let word = TO_THE[usize::from(!to_start)];
        let pause = if paused { "Resume" } else { "Pause" };
        let stops = match (self.shaper.drive.is_some(), is_test) {
            (true, _) => super::shape::trial::BACK,
            (_, true) => BACK,
            _ => "Stop",
        };
        let stops_with = is_test.then_some((Does::Pause, "Esc"));
        // Everything in the bar, with the longer word where there are two: nothing moves away under the pointer.
        let mut row = vec![
            ("Resume", key(0)),
            ("Restart", key(1)),
            (TO_THE[0], key(2)),
            ("Back 2 s", key(3)),
            (stops, stops_with),
            ("Keys", None),
            ("Sound", None),
        ];
        if self.lab.has_room() {
            row.push(("Physics", None));
        }
        if has_against {
            row.push((against.as_str(), None));
        }
        row.extend(held.iter().map(|(text, _)| (text.as_str(), None)));
        let fit = Fit::of(ui, &row, ("Sound", crate::sounds::panel::WITH_CARD));
        let mut open_keys = false;
        let mut open_sound = false;
        let mut stop = false;
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, &self.playback.studio);
            let button = |t: &str| fit.button(t, None);
            w.enabled = began && !over;
            if is_stored {
                w.enabled = true;
                self.watch_it(w, fit.button("Watch", None), too_soon);
            } else if paused {
                w.button(fit.button(pause, key(0)), "Drive on", || DriveResume {});
            } else {
                w.button(fit.button(pause, key(0)), &hint(Does::Pause), || {
                    DrivePause {}
                });
            }
            w.enabled = began;
            w.button_for_all(
                fit.button("Restart", key(1)),
                &hint(Does::Restart),
                again(is_short),
            );
            // Behind the finish the game does nothing with it.
            w.enabled = began && !paused && !finished;
            let why = match (finished, paused) {
                (true, _) => "The race is over.".to_owned(),
                (_, true) => "Drive on first.".to_owned(),
                _ => hint(Does::Respawn),
            };
            let checkpoint = fit.button(word, key(2));
            w.button_for_all(checkpoint, &why, crate::keys::checkpoint());
            w.enabled = began;
            let hover = if looks_back {
                "Looks 2 seconds further back. Your drive stays whole.".into()
            } else {
                hint(Does::Back)
            };
            w.button_for_all(fit.button("Back 2 s", key(3)), &hover, back(looks_back));
            w.enabled = true;
            let hover = if is_test {
                "Everything there is as you left it".into()
            } else if is_stored {
                let became = what_became_of_it(&self.playback.state());
                format!("Stop driving. {became}")
            } else {
                "Stop driving, and choose what becomes of this drive".into()
            };
            stop = w.button_here(fit.button(stops, stops_with), &hover);
            open_keys = w.button_here(button("Keys"), "Which keys do what, and choosing others");
            let is_open = self.sound_open.get();
            let studio = &self.playback.studio;
            open_sound = crate::sounds::panel::button_with_card(w, studio, is_open, 30.0);
            self.lab_button(w, 30.0);
            if has_against {
                against_list(&self.playback, w, 30.0);
            }
            // A finished drive that a restart has taken away.
            for (text, fastest) in &held {
                let hover = "You have finished it and not stored it";
                w.button(button(text), hover, || keep(*fastest));
            }
        });
        if stop {
            if began && !is_test && !is_stored {
                self.playback.studio.send(DrivePause {});
                self.driving.stopping = true;
            } else {
                self.playback.studio.send(DriveStop::of());
            }
        }
        if open_keys {
            self.driving.keys_open = !self.driving.keys_open;
            self.driving.changing = None;
            self.sound_open.set(false);
        }
        if open_sound {
            self.sound_open.set(!self.sound_open.get());
            self.driving.keys_open = false;
        }
        let opened = open_keys && self.driving.keys_open || open_sound && self.sound_open.get();
        if opened && began && !over {
            self.playback.studio.send(DrivePause {});
        }
        ui.add_space(4.0);
    }

    /// The finished drives on this track that are held and not kept: the last one, and the fastest if that is another. On a platform track that is the one
    /// with the fewest retries. What each is called, its finish, what tells it from others, and whether it is the fastest.
    fn held_here(&self) -> Vec<(&'static str, Score, u64, bool)> {
        let s = self.playback.state();
        let here = s.race.as_ref().map(|r| r.source);
        let (last, fastest) = s.held();
        let best = here.as_ref().map_or("fastest", best_is_called);
        let all = [("last", last, false), (best, fastest, true)];
        let of = |(which, d, is_fastest): (&'static str, Option<&LastDrive>, bool)| {
            let d = d.filter(|d| Some(d.track) == here)?;
            Some((which, d.score()?, d.id(), is_fastest))
        };
        all.into_iter().filter_map(of).collect()
    }

    // --- over the picture -----------------------------------------------------------------------------------

    fn drive_over(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let touched = {
            let s = self.playback.state();
            s.drive.wheel().is_some_and(|w| w.touched && !w.has_begun())
        };
        // Whoever has pressed a driving key knows them, and goes on with one, too.
        let runs = {
            let s = self.playback.state();
            let w = s.drive.wheel();
            // A test drive shows them in a line of its own, and who has seen that has not seen the card.
            self.driving.knows_keys |= w.is_some_and(|w| w.touched && !w.is_test());
            w.is_some_and(Wheel::is_running)
        };
        if (touched || runs) && self.driving.changing.is_none() {
            self.driving.keys_open = false;
        }
        if touched || runs {
            self.sound_open.set(false);
        }
        self.driving.stopping &= !runs;
        self.race_display(ui, rect);
        self.show_tries(ui, rect);
        self.show_hint(ui, rect);
        // Fields for the thumbs say themselves what they are.
        let has_keys = !crate::touch::is_used(ui.ctx());
        let wants_keys = has_keys && !self.driving.knows_keys;
        if !self.has_card() && self.trial_has_line(wants_keys) {
            self.show_the_keys(ui, rect);
        }
        if self.driving.keys_open {
            return self.keys_card(ui, rect);
        }
        if self.sound_open.get() {
            return self.sound_card(ui, rect);
        }
        self.sound_trouble(ui, rect);
        let status = self.playback.state().drive.wheel().map(Wheel::status);
        let refused = self
            .playback
            .state()
            .drive
            .wheel()
            .and_then(Wheel::refused)
            .is_some();
        // Whoever looks back into a drive that is over wants to see that.
        let looks_back = crate::keys::looks_back(&self.playback.state());
        let is_over = matches!(status, Some(Status::Over | Status::Full)) && !looks_back;
        self.finish_line(ui, rect);
        if is_over && self.is_testing() {
            self.trial_card(ui, rect);
        } else if is_over && !needs_no_card(&self.playback.state()) || self.driving.stopping {
            // Where the line above says all there is to say, there is no card.
            self.end_card(ui, rect);
        } else if refused && !looks_back {
            self.refused_card(ui, rect);
        }
    }

    fn show_the_keys(&self, ui: &egui::Ui, rect: egui::Rect) {
        let taken = if self.has_games_display() {
            super::race_display::lower_edge(rect.size(), false)
        } else {
            own_lower_edge(rect.width(), false)
        };
        let p = ui.painter().with_clip_rect(rect);
        drive_hint::paint(
            &p,
            rect,
            self.trial_keys(ui, self.driving.knows_keys),
            taken,
            0.0,
        );
    }

    fn show_hint(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let s = self.playback.state();
        let Some(w) = s.drive.wheel() else { return };
        // Whoever has the lab open looks at something else, and stops wherever they like.
        if self.driving.hint.follow(w, !self.has_lab()) {
            let text = drive_hint::text(w, |d| crate::keys::shown(ui.ctx(), &s.keys, d));
            let taken = self.lower_edge(ui.ctx(), rect);
            // Above what is said of a slow computer, and above what else is said.
            let says = w.late() > TOO_LATE || self.screen.fewer.is_news();
            let lift = if says { 26.0 } else { 0.0 };
            let lift = lift + over_the_race_height(ui.ctx());
            drive_hint::paint(&ui.painter().with_clip_rect(rect), rect, text, taken, lift);
        }
    }

    /// Time, speed, lap and the last checkpoint in words, unless the game's own display is there; and what that one does not say.
    fn race_display(&self, ui: &egui::Ui, rect: egui::Rect) {
        let p = ui.painter().with_clip_rect(rect);
        let s = self.playback.state();
        let Driving::At(w) = &s.drive else {
            say(
                &p,
                rect.center(),
                Align2::CENTER_CENTER,
                "Getting the car ready.",
                20.0,
                Color32::WHITE,
            );
            return;
        };
        let small = rect.width() < NARROW;
        let (big, mid) = if small { (24.0, 16.0) } else { (34.0, 20.0) };
        let below = rect.bottom() - 10.0;
        if let Some(sign) = self.plain_sign() {
            plain_start_sign(&p, rect, sign);
        }
        if !self.has_games_display() {
            self.own_display(&p, rect, (big, mid), w);
        }
        let is_waiting = crate::keys::is_waiting(w);
        if is_waiting
            && !self.driving.stopping
            && !self.driving.keys_open
            && !self.sound_open.get()
            // The arrows are there.
            && !self.has_lab()
            // Nothing lies over the block that somebody is about to drive over, and the line below says how.
            && !(self.shaper.drive.is_some() && !w.has_been_driven())
            && w.refused().is_none()
        {
            // A program lets the time go by itself, and no key of the person's does anything for it.
            let (title, more) = if w.who == tmds_session::Caller::Person {
                let is_by_itself =
                    crate::touch::is_used(ui.ctx()) && self.playback.gas_by_itself.get();
                let goes_on = match is_by_itself {
                    true => "Steer or brake to go on.",
                    false => GOES_ON,
                };
                ("Paused", goes_on)
            } else {
                ("A program is at the wheel", "It drives step by step.")
            };
            let center = rect.center();
            say(
                &p,
                center,
                Align2::CENTER_CENTER,
                title,
                big,
                Color32::WHITE,
            );
            let at = center + egui::vec2(0.0, big);
            say(&p, at, Align2::CENTER_CENTER, more, mid, Color32::WHITE);
        }
        // With the lab open its panel says so. At the top, under the game's own display: below it covers the names of places.
        if w.looks_back().is_some() && !self.has_lab() {
            let under = if self.has_games_display() { 0.2 } else { 0.02 };
            let at = egui::pos2(rect.center().x, rect.top() + rect.height() * under + 12.0);
            let said = "Looking back. Your drive waits at its end.";
            say(&p, at, Align2::CENTER_TOP, said, mid * 0.8, Color32::WHITE);
        }
        if w.late() > TOO_LATE {
            let at = egui::pos2(rect.center().x, below);
            let slow = "This computer is busy: the race runs slower.";
            say(&p, at, Align2::CENTER_BOTTOM, slow, 14.0, Color32::WHITE);
        } else if self.screen.fewer.is_news() {
            let at = egui::pos2(rect.center().x, below);
            let fewer = "The picture has fewer pixels now, to keep up.";
            say(&p, at, Align2::CENTER_BOTTOM, fewer, 14.0, Color32::WHITE);
        }
    }

    /// The app's own race display, for whoever does not want the game's.
    fn own_display(&self, p: &egui::Painter, rect: egui::Rect, (big, mid): (f32, f32), w: &Wheel) {
        let below = rect.bottom() - 10.0;
        let left = egui::pos2(rect.left() + 14.0, below);
        say(
            p,
            left,
            Align2::LEFT_BOTTOM,
            // On a platform track the time does not count.
            &match w.is_from_here() {
                true => "Just a try".to_owned(),
                false => w
                    .retries()
                    .map_or_else(|| w.clock().to_string(), |_| retries_text(w.respawns())),
            },
            big,
            Color32::WHITE,
        );
        let speed = format!("{} km/h", w.kmh());
        let right = egui::pos2(rect.right() - 14.0, below);
        say(p, right, Align2::RIGHT_BOTTOM, &speed, big, Color32::WHITE);
        let (lap, laps) = w.lap();
        if laps > 1 {
            let at = egui::pos2(left.x, below - big * 1.25);
            let lap = format!("Lap {lap} of {laps}");
            say(p, at, Align2::LEFT_BOTTOM, &lap, mid, Color32::WHITE);
        }
        let step = w.step_shown();
        let middle = egui::pos2(rect.center().x, rect.top() + rect.height() * 0.28);
        // The last checkpoint, against the ghost that is raced.
        let top = egui::pos2(rect.center().x, rect.top() + 12.0);
        let s = self.playback.state();
        let race = s.race.as_ref();
        let last = w.last_split().filter(|(_, at)| step - at < SPLIT_SHOWN);
        if let Some((split, _)) = last.filter(|_| w.finish_shown().is_none()) {
            let said = format!("{}  {}", point_name(split.point), raw_time(split.time_raw));
            say(p, top, Align2::CENTER_TOP, &said, mid, Color32::WHITE);
            let rival = w.against.and_then(|k| Some((k, race?.driver(k)?)));
            if let Some((k, d)) = rival
                && let Some(gap) = gap(&split, d)
            {
                let at = top + egui::vec2(0.0, mid * 1.4);
                let said = format!("{gap} to {}", self.playback.name_inside(k));
                say(p, at, Align2::CENTER_TOP, &said, mid, gap_color(&gap));
            }
        }
        if w.finish_shown().is_some()
            && let Some(score) = w.score()
            && w.status() != Status::Over
        {
            let goals = race.map(|r| r.goals()).unwrap_or_default();
            let (title, _) = result(score, race.and_then(|r| r.grade_of(score)), &goals);
            say(
                p,
                middle,
                Align2::CENTER_CENTER,
                "Finish!",
                big * 1.6,
                Color32::WHITE,
            );
            // The line that comes instead says that as well. And nobody hunts medals on a track that is being built.
            if !needs_no_card(&s) && !w.is_test() {
                let at = middle + egui::vec2(0.0, big * 1.5);
                let size = mid * 1.2;
                say(p, at, Align2::CENTER_CENTER, &title, size, Color32::WHITE);
            }
        }
    }

    /// Where the simulation cannot go on, because the game itself would do something nobody can know.
    fn refused_card(&self, ui: &egui::Ui, rect: egui::Rect) {
        card(ui, rect, "tracks_refused", |ui| {
            ui.label(
                "It cannot go on from here: too many blocks are close to the car, and the real game would go wrong at this place.",
            );
            ui.add_space(6.0);
            let w = &mut Widgets::new(ui, &self.playback.studio);
            let text = egui::RichText::new("Go back 2 seconds").strong();
            w.button_for_all(egui::Button::new(text), GOES_ON, back(false));
        });
    }

    /// After the finish, or after Stop.
    fn end_card(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let s = self.playback.state();
        let Some(w) = s.drive.wheel() else { return };
        let race = s.race.as_ref();
        let goals = race.map(|r| r.goals()).unwrap_or_default();
        let (title, mut lines): (_, Vec<String>) = match w.score() {
            Some(score) => {
                let won = race.and_then(|r| r.grade_of(score));
                let (title, more) = result(score, won, &goals);
                let time = HudTime::from_raw(score.time_raw).to_string();
                // What counts comes first.
                let (first, time) = match score.retries {
                    Retries::Known(n) => (retries_text(n), Some(format!("Time: {time}"))),
                    _ => (time, None),
                };
                (
                    title,
                    [Some(first), more, time].into_iter().flatten().collect(),
                )
            }
            None if w.step_now() <= 0 => ("Not started yet".to_owned(), Vec::new()),
            None => (
                "Stopped before the finish".to_owned(),
                vec![format!("At {}", w.clock_at_the_end())],
            ),
        };
        // With the countdown, if that is wanted.
        let start = s.start();
        let again_key = crate::keys::shown(ui.ctx(), &s.keys, Does::Restart);
        let is_short = s.wants_short_countdown();
        let can_keep = w.drive().record_count() > 0;
        let can_go_on = w.status() == Status::Paused;
        let finished = w.finish_raw().is_some();
        // A better one that is held already stays beside it.
        let (last, fastest) = s.held();
        let here = race.map(|r| r.source);
        let faster = [last, fastest].into_iter().flatten();
        let faster = faster.filter(|d| Some(d.track) == here && !d.declined);
        let faster = faster.filter_map(LastDrive::score).min_by_key(|f| f.rank());
        let faster = faster.filter(|f| w.score().is_some_and(|now| f.rank() < now.rank()));
        let faster = faster.map(|f| {
            let best = here.as_ref().map_or("fastest", best_is_called);
            let f = f.text();
            format!("From the countdown. You can still keep this drive then, and your {best}, {f}, too: \"Keep the last drive\", \"Keep the {best} drive\".")
        });
        lines.extend(stored_besides(&s));
        // What it replaces if it goes into the run it was taken over from.
        let into_run = w.run.map(|_| into_the_run(w.driven_from()));
        drop(s);
        let mut go_on = false;
        card(ui, rect, "tracks_drive_end", |ui| {
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new(title).size(24.0).strong());
                for (i, l) in lines.iter().enumerate() {
                    let size = if i == 0 { 20.0 } else { 14.0 };
                    let text = egui::RichText::new(l).size(size);
                    ui.label(if i == 0 { text.strong() } else { text });
                }
            });
            ui.add_space(8.0);
            let w = &mut Widgets::new(ui, &self.playback.studio);
            w.ui.horizontal_wrapped(|ui| {
                let w = &mut Widgets::new(ui, &self.playback.studio);
                let button = |t: &str| {
                    egui::Button::new(egui::RichText::new(t).size(16.0))
                        .min_size(egui::vec2(96.0, 32.0))
                };
                w.enabled = can_keep;
                let (keep, hover) = match &into_run {
                    Some(hover) => ("Put it into the run", hover.as_str()),
                    None => ("Keep it", "Makes a ghost of this drive, with its buttons. Ctrl+Z takes it away again."),
                };
                w.button(button(keep), hover, || DriveStop {
                    keep: true,
                    ..DriveStop::of()
                });
                w.enabled = true;
                let hover = if into_run.is_some() {
                    "From the countdown. If you put that drive into the run, it replaces all of it."
                } else if let Some(hover) = &faster {
                    hover
                } else if finished {
                    "From the countdown. You can still keep this drive then: \"Keep the last drive\"."
                } else {
                    "From the countdown. This drive is gone then, unless you keep it first."
                };
                let mut drive_again = button("Drive again");
                if let Some(key) = &again_key {
                    drive_again = drive_again.shortcut_text(small(key));
                }
                w.button_for_all(drive_again, hover, again(is_short));
                w.enabled = can_keep;
                let hover = "Keeps it, too, so that there is something to watch";
                let watch = [
                    DriveStop {
                        keep: true,
                        ..DriveStop::of()
                    }
                    .into(),
                    PlaybackSeek::of(Moment::Step(start)).into(),
                    crate::keys::play().into(),
                ];
                w.button_for_all(button("Watch"), hover, watch);
                w.enabled = true;
                if can_go_on {
                    go_on = w.button_here(button("Drive on"), "It was not meant that way");
                }
                w.button(button("Leave"), "Without keeping it", DriveStop::of);
            });
        });
        if go_on {
            self.playback.studio.send(DriveResume {});
        }
    }

    /// Which keys do what. It comes up with the first drive, and the race waits for it.
    fn keys_card(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let smooth = self.playback.state().stage.transport.smooth;
        let keys_last = self.playback.state().keys_last;
        let playback = &self.playback;
        let changing = &mut self.driving.changing;
        let refused_key = &mut self.driving.refused_key;
        let studio = &self.playback.studio;
        let begins = {
            let s = self.playback.state();
            s.drive.wheel().is_none_or(|w| !w.has_begun())
        };
        let mut close = false;
        let mut remind = !self.driving.hint.off;
        let can_store = self.playback.state().can_store_finished();
        // Beside each other they need more than a phone has.
        let is_narrow = rect.width() < NARROW;
        // What is always in sight.
        let mut around = 234.0;
        around += if can_store { 0.0 } else { 34.0 };
        around += if rect.width() < HAS_AGAINST {
            30.0
        } else {
            0.0
        };
        card(ui, rect, "tracks_keys", |ui| {
            // Whoever has keys has no need of large buttons, and all of it has to be seen.
            crate::phone::dress_usual(ui);
            ui.label(egui::RichText::new("How to drive").size(20.0).strong());
            if on_a_phone(ui) {
                ui.label(
                    "Touch the screen to drive with your thumbs. That is new, and has been tried on few phones so far. These are the keys of a keyboard.",
                );
            }
            egui::ScrollArea::vertical()
                .max_height((rect.height() - around).max(60.0))
                .show(ui, |ui| {
                    keys_grid(ui, studio, (&mut *changing, &mut *refused_key), is_narrow);
                    let last = if keys_last {
                        "Keys you choose are stored on this device."
                    } else {
                        KEYS_LAST
                    };
                    ui.weak(format!("Letters go by their place on the keyboard. {last}"));
                    ui.weak(format!("{PAD}{PAD_LIMIT}"));
                });
            // Always in sight, however long the list is.
            ui.horizontal_wrapped(|ui| {
                let w = &mut Widgets::new(ui, studio);
                w.checkbox_with(smooth, "Smoother picture".into(), SMOOTH, |on| {
                    PlaybackSet {
                        smooth: Some(on),
                        ..PlaybackSet::of()
                    }
                });
                ui.separator();
                ui.label("Camera");
                super::camera_menu::camera_menu(ui, studio, When::Driving);
                if rect.width() < HAS_AGAINST {
                    ui.separator();
                    against_list(playback, &mut Widgets::new(ui, studio), 0.0);
                }
            });
            let w = &mut Widgets::new(ui, studio);
            w.checkbox_here(&mut remind, REMIND, REMINDS);
            countdown_switch(playback, w);
            store_switch(playback, w);
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let w = &mut Widgets::new(ui, studio);
                let text = if begins { "Start" } else { "Close" };
                let text = egui::RichText::new(text).size(16.0).strong();
                let button = egui::Button::new(text).min_size(egui::vec2(96.0, 32.0));
                close = w.button_here(button, "Or steer, accelerate or brake");
                usual_keys(w);
                if begins {
                    w.button(
                        egui::Button::new("Not now"),
                        "Back to watching",
                        DriveStop::of,
                    );
                }
            });
        });
        self.driving.hint.off = !remind;
        if close {
            self.driving.keys_open = false;
            self.driving.changing = None;
        }
    }

    /// The same on the page *Settings*.
    pub(super) fn keys_part(&mut self, ui: &mut egui::Ui) {
        let d = &mut self.driving;
        let studio = &self.playback.studio;
        let is_narrow = ui.available_width() < NARROW;
        ui.scope(|ui| {
            crate::phone::dress_usual(ui);
            keys_grid(ui, studio, (&mut d.changing, &mut d.refused_key), is_narrow);
            usual_keys(&mut Widgets::new(ui, studio));
            ui.weak("Letters go by their place on the keyboard.");
            ui.weak(format!("{PAD}{PAD_LIMIT}"));
        });
    }

    // --- afterwards -----------------------------------------------------------------------------------------

    /// Above the bar: what became of a drive, and what now.
    pub(super) fn kept_line(&mut self, ui: &mut egui::Ui) {
        self.has_been_saved();
        if crate::phone::held(ui.ctx()) != crate::phone::Held::No {
            if self.has_not_stored() {
                crate::phone::wants(ui.ctx());
            }
            // One after the other: first what is stored nowhere, then what has just happened, and last the question that can wait.
            let _ = crate::phone::has_said(ui.ctx())
                || self.last_line(ui)
                || self.undone_line(ui)
                || self.became_line(ui)
                || self.asks_whose(ui);
            return;
        }
        self.undone_line(ui);
        self.asks_whose(ui);
        self.last_line(ui);
        self.became_line(ui);
    }

    /// Whether one of these lines is there on a phone.
    pub(super) fn has_line(&self, ctx: &egui::Context) -> bool {
        let unknown = self.playback.state().unknown_here() > 0;
        let has_kept = || self.driving.kept.is_some_and(|k| self.is_kept_here(k));
        !crate::phone::has_said(ctx) && (unknown || has_kept() || self.has_not_stored())
    }

    /// Whether one of them is about a drive that is stored nowhere.
    fn has_not_stored(&self) -> bool {
        let is_open = |k: GhostKey| {
            let GhostKey::Number(n) = k else { return false };
            let stored = self.playback.state().stored(n);
            self.is_kept_here(k) && matches!(stored, None | Some(Stored::Open { .. }))
        };
        let undone = !self.playback.state().undone.is_empty();
        let mut held = self.held_here().into_iter();
        undone
            || held.any(|h| !self.driving.not_wanted.contains(&h.2))
            || self.driving.kept.is_some_and(is_open)
    }

    fn is_kept_here(&self, key: GhostKey) -> bool {
        let GhostKey::Number(n) = key else {
            return false;
        };
        let s = self.playback.state();
        let there = s.race.as_ref().is_some_and(|r| r.entry(key).is_some());
        there && s.doc.file(n).is_some()
    }

    /// What became of the drive that was kept last. Whether it is said.
    fn became_line(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(key @ GhostKey::Number(n)) = self.driving.kept else {
            return false;
        };
        if !self.is_kept_here(key) {
            // Ctrl+Z, after which a run that was kept is one again, or another track.
            if self.playback.state().doc.file(n).is_none() {
                self.driving.kept = None;
            }
            return false;
        }
        let name = self.playback.name(key);
        let (start, _) = self.playback.ends();
        let stored = self.playback.state().stored(n);
        let mut close = false;
        egui::Panel::bottom("tracks_kept").show(ui, |ui| {
            ui.add_space(2.0);
            let row = &mut ui.spacing_mut().interact_size.y;
            let usual = std::mem::replace(row, crate::phone::TEXT_ROW);
            ui.horizontal_wrapped(|ui| match stored {
                Some(Stored::Kept) => {
                    ui.strong(format!("{name} is stored on this device."));
                    ui.label(KEPT_HERE);
                }
                Some(Stored::Waits) => {
                    ui.strong(format!("{name} is a ghost now."));
                }
                Some(Stored::Binned) => {
                    ui.strong(format!("{name} is in the recycle bin."));
                }
                Some(Stored::Open { .. }) | None => {
                    ui.strong(format!(
                        "{name} is a ghost now, and not stored on this device."
                    ));
                    ui.label(ONLY_HERE);
                }
            });
            ui.spacing_mut().interact_size.y = usual;
            ui.horizontal_wrapped(|ui| {
                let w = &mut Widgets::new(ui, &self.playback.studio);
                let watch = [
                    GhostsFollow::of(key).into(),
                    PlaybackSeek::of(Moment::Step(start)).into(),
                    crate::keys::play().into(),
                ];
                w.button_for_all(egui::Button::new("Watch"), "From the start", watch);
                w.button(egui::Button::new("Drive again"), "", || DriveStart {
                    against: Some(key.into()),
                    ..DriveStart::of()
                });
                self.save_button(ui, n, &name);
                self.keep_button(ui, n, stored);
                let w = &mut Widgets::new(ui, &self.playback.studio);
                self.edit_button(w, key);
                close = w.button_here(egui::Button::new("OK"), "Hides this line; the ghost stays");
            });
            self.driving.saver.show_message(ui);
            ui.add_space(2.0);
        });
        if close {
            self.driving.kept = None;
        }
        true
    }

    /// Ghosts from before it was written down who has driven them: the fastest of them may be somebody's best. Asked once on each track.
    fn asks_whose(&self, ui: &mut egui::Ui) -> bool {
        let text = match self.playback.state().unknown_here() {
            0 => return false,
            1 => "1 ghost here doesn't say who drove it. Is it yours?".to_owned(),
            n => format!("{n} ghosts here don't say who drove them. Are they yours?"),
        };
        let is_one = self.playback.state().unknown_here() == 1;
        let studio = &self.playback.studio;
        let (yes, no) = if is_one {
            ("Mine", "Not mine")
        } else {
            ("All mine", "Let me choose")
        };
        let hover = if is_one {
            "It is shown like any other, and is not your best"
        } else {
            "Each has a box \"Mine\" below the list of ghosts. You are not asked here again."
        };
        let is_chosen = line(ui, "tracks_whose", &text, [no, hover], |ui| {
            let w = &mut Widgets::new(ui, studio);
            let hover =
                "The fastest one that was driven in one go is your best then, and you race it";
            if w.button_here(egui::Button::new(yes), hover) {
                studio.wish(Wish::AllMine(true));
            }
        });
        if is_chosen {
            studio.wish(Wish::AllMine(false));
        }
        true
    }

    /// A finished drive that nobody has kept.
    fn last_line(&mut self, ui: &mut egui::Ui) -> bool {
        let held = self.held_here();
        let ids: Vec<u64> = held.iter().map(|h| h.2).collect();
        if ids.iter().all(|id| self.driving.not_wanted.contains(id)) {
            return false;
        }
        let text = match held[..] {
            [(_, last, ..), (which, best, ..)] => {
                let (last, best) = (last.text(), best.text());
                format!("Your last drive, {last}, and your {which}, {best}, are not stored.")
            }
            [(_, last, ..), ..] => format!("Your last drive, {}, is not stored.", last.text()),
            [] => return false,
        };
        let studio = &self.playback.studio;
        let ok = ["OK", "Hides this line"];
        let close = line(ui, "tracks_last", &text, ok, |ui| {
            let w = &mut Widgets::new(ui, studio);
            let hover = "Makes a ghost of it, with its buttons";
            for (which, _, _, fastest) in held {
                let text = format!("Keep the {which} drive");
                w.button(egui::Button::new(text), hover, || keep(fastest));
            }
        });
        if close {
            self.driving.not_wanted = ids;
        }
        true
    }

    /// Kept drives that Ctrl+Z has taken away, of whichever track: they are nowhere else.
    fn undone_line(&mut self, ui: &mut egui::Ui) -> bool {
        let count = self.playback.state().undone.len();
        let undone = crate::library::ghost::undone(&self.playback.state());
        let Some((text, [back, go, hover])) = undone else {
            return false;
        };
        let studio = &self.playback.studio;
        let ok = [go, hover];
        let close = line(ui, "tracks_undone", &text, ok, |ui| {
            let w = &mut Widgets::new(ui, studio);
            let hover = "A ghost again, with its buttons and its name";
            let all = (0..count).map(|_| DriveBringBack {}.into());
            w.button_for_all(egui::Button::new(back), hover, all);
        });
        if close {
            studio.let_undone_go();
        }
        true
    }

    /// The file that was asked for is there. In a browser nobody can say that ([`crate::save::Saver::is_saved`]).
    fn has_been_saved(&mut self) {
        if self.driving.saver.is_saved()
            && let Some(n) = self.driving.saving.take()
        {
            match self.driving.saving_run.take() {
                Some(run) => self.playback.studio.tell_run_saved(n, &run),
                None => self.playback.studio.tell_saved(n),
            }
        }
    }

    /// What goes along with a drive when somebody passes its file on, if there is anything besides the drive.
    fn in_the_file(&self, number: u32) -> Option<String> {
        let s = self.playback.state();
        let block = s.doc.file(number)?.block()?;
        let day = s.day_of(number).map_or("no day".into(), |d| {
            format!("the day of the drive ({}, UTC)", date(d))
        });
        let name = match block.about.driver {
            Some(_) => "a driver's name",
            None => "no name",
        };
        Some(format!(
            "Besides the drive, its file holds its buttons, its paint, {day}, and {name}."
        ))
    }

    fn save_button(&mut self, ui: &mut egui::Ui, number: u32, name: &str) {
        self.driving.saver.poll();
        let hover = self.in_the_file(number).unwrap_or_default();
        let is_busy = self.driving.saver.is_busy();
        let w = &mut Widgets::new(ui, &self.playback.studio);
        w.enabled = !is_busy;
        if w.button_here(egui::Button::new("Save as a file"), &hover) {
            self.driving.told_file = Some(number);
            self.playback.studio.wish(Wish::Touched(number));
            let file = self.playback.state().file_of(number);
            let run = self.playback.state().doc.run(number).cloned();
            match file {
                Some(bytes) => {
                    self.driving.saving = Some(number);
                    self.driving.saving_run = run;
                    self.driving.saver.start(ui.ctx(), name, Kind::Ghost, bytes);
                }
                None if run.is_some() => {
                    let why = "There is no whole drive to save: this run is still being driven, or it ends in the countdown.";
                    self.driving.saver.fail(why.into());
                }
                None => self.driving.saver.fail("This ghost is gone.".into()),
            }
        }
    }

    /// Whether it is there the next time is the library's matter: only the app can do that.
    fn keep_button(&self, ui: &mut egui::Ui, number: u32, stored: Option<Stored>) {
        let studio = &self.playback.studio;
        let w = &mut Widgets::new(ui, studio);
        let (text, hover, wish) = match stored {
            Some(Stored::Kept) => (
                "Don't keep it",
                "It goes into the library's recycle bin, and stays here until you leave",
                Wish::DontKeep(number),
            ),
            Some(Stored::Binned) => (
                "Put it back",
                "Out of the recycle bin: then it is on this track the next time, too",
                Wish::Keep(number),
            ),
            Some(Stored::Open { can: true }) => (
                "Keep it on this device",
                "Then it is on this track the next time, too",
                Wish::Keep(number),
            ),
            _ => return,
        };
        if w.button_here(egui::Button::new(text), hover) {
            studio.wish(wish);
        }
    }

    /// Whether the person has driven it. Only of what is stored, and of what has a time: nothing else can be a best.
    fn mine_box(&self, ui: &mut egui::Ui, number: u32) {
        let (whence, can) = {
            let s = self.playback.state();
            let has_time = s.finish_step(GhostKey::Number(number)).is_some();
            let is_stored = s.stored(number) == Some(Stored::Kept);
            (s.whence(number), has_time && is_stored)
        };
        if !can || whence == Whence::Program {
            return;
        }
        let mut is_mine = whence == Whence::Mine;
        let was = is_mine;
        let hover = "You have driven it. The fastest of yours that was driven in one go is your best on this track.";
        let studio = &self.playback.studio;
        Widgets::new(ui, studio).checkbox_here(&mut is_mine, "Mine", hover);
        if is_mine != was {
            studio.wish(Wish::Mine(number, is_mine));
        }
    }

    /// Below the list: what can be done with the ghost that is selected, or else followed, if it is one of the project's.
    pub(super) fn own_ghost(&mut self, ui: &mut egui::Ui) {
        let Some(key @ GhostKey::Number(n)) = self.chosen_ghost() else {
            return;
        };
        self.has_been_saved();
        let has_finished = {
            let s = self.playback.state();
            let finish = s.finish_step(key);
            finish.is_some_and(|f| s.own_ticks(key) >= f)
        };
        let (check, has_buttons, can, step) = {
            let s = self.playback.state();
            let has = s.doc.file(n).is_some_and(|f| f.block().is_some());
            let step = s.stage.transport.ticks();
            (
                s.checks.get(&n).cloned(),
                has,
                s.can_take_over(key).is_ok(),
                step,
            )
        };
        let (is_run, copy, is_locked) = {
            let s = self.playback.state();
            let whose = tmds_session::Whose::Own(n);
            (
                s.doc.run(n).is_some(),
                s.doc.copy_of(n),
                s.doc.locked(whose),
            )
        };
        let said = match &check {
            _ if is_run => "Its buttons can be changed.".to_owned(),
            _ if let Some((_, medal)) = copy => format!("A copy of the game's {} ghost.", medal.name()),
            _ if !has_buttons => {
                "This ghost has no buttons in it. You can watch it and race against it, but not take the wheel.".to_owned()
            }
            None | Some(Check::Checking(_)) => "Trying its buttons.".to_owned(),
            Some(Check::Same) => {
                "Checked: its buttons give exactly this drive.".to_owned()
            }
            Some(Check::Differs { to_step, what, .. }) => {
                let at = f64::from(tmds_core::ghosts::TICK) * *to_step as f64 / 4096.0;
                let why = Check::words(what);
                format!("Its buttons give another drive from about {at:.1} s on: {why}.")
            }
            Some(Check::NotChecked(why)) => format!("Its buttons could not be tried: {why}."),
        };
        ui.strong(self.playback.name(key));
        ui.label(said);
        self.mine_box(ui, n);
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, &self.playback.studio);
            w.enabled = can && !has_finished;
            let hover = if can && has_finished {
                "It has finished by then. Go back to a moment before the finish first."
            } else {
                "Takes the wheel at this moment. Everything before it stays as it was driven."
            };
            w.button(egui::Button::new("Drive from here"), hover, || {
                DriveTakeOver::of(GhostKey::Number(n), Moment::Step(step))
            });
            let name = self.playback.name(key);
            if copy.is_none() {
                self.save_button(ui, n, &name);
            }
        });
        let stored = self.playback.state().stored(n);
        ui.horizontal_wrapped(|ui| {
            if is_locked {
                ui.weak("It is locked: unlock it to change it.");
                return self.keep_button(ui, n, stored);
            }
            // Of this ghost only.
            let (of, typed) = self.driving.renaming.get_or_insert((key, None));
            if *of != key {
                (*of, *typed) = (key, None);
            }
            let name = self.playback.name(key);
            let w = &mut Widgets::new(ui, &self.playback.studio);
            w.rename(typed, &name, NAME, |name| GhostsSet {
                name: name.into(),
                ..GhostsSet::of(key)
            });
            if typed.is_some() {
                return;
            }
            self.keep_button(ui, n, stored);
            let w = &mut Widgets::new(ui, &self.playback.studio);
            let (text, hover) = match stored {
                Some(Stored::Kept) => (
                    "Move to the bin",
                    "Takes it off this track, into the library's recycle bin. Ctrl+Z brings it back.",
                ),
                _ => (
                    "Remove",
                    "Takes it off this track. It is not stored: Undo in the message brings it back, and so does Ctrl+Z.",
                ),
            };
            w.button(egui::Button::new(text), hover, || GhostsRemove::of(key));
        });
        if self.driving.kept.is_none() {
            self.driving.saver.show_message(ui);
        }
        // For whoever has no mouse to hold over the button.
        let was_saved = self.driving.told_file == Some(n);
        if let Some(text) = self.in_the_file(n).filter(|_| was_saved) {
            ui.weak(text);
        }
        ui.separator();
    }

    /// Tells the session how its track can be driven on, with the balloons it is shown with. The open track may have been placed anew. If it is not the one that is
    /// driven on, that one stays as it is.
    pub(super) fn bring_grounds(&self) {
        if let Some(o) = &self.opened {
            let is_it = |d: &(Arc<Track>, u8)| d.0.identity() == o.track.identity();
            let mut driven = self.driven.borrow_mut();
            if let Some(d) = driven.as_mut().filter(|d| is_it(d)) {
                *d = (Arc::clone(&o.track), self.options.balloon_variant);
            }
        }
        let balloon = self.driven.borrow().as_ref().map(|d| d.1);
        let Some(balloon) = balloon else { return };
        self.playback.studio.bring_grounds(balloon, self.grounds());
    }

    /// The ground of the track that is driven on.
    pub(super) fn grounds(&self) -> Option<tmds_session::Grounds> {
        let (track, balloon) = self.driven.borrow().clone()?;
        self.ground_of(track, balloon)
    }

    /// What a car drives on. `shown`: a track placed with the balloons that are shown; they decide a collision shape on some tracks.
    pub(super) fn ground_of(
        &self,
        shown: Arc<Track>,
        shown_with: u8,
    ) -> Option<tmds_session::Grounds> {
        let (Some(rom), super::DataState::Ready(data)) = (self.rom.clone(), &self.state) else {
            return None;
        };
        let library = Arc::clone(&data.library);
        Some(Box::new(move |balloon_variant| {
            let read = rom.with_views(|_, vfs| {
                let track = if balloon_variant == shown_with {
                    Arc::clone(&shown)
                } else {
                    let track = shown.with_balloons(&library, vfs, balloon_variant);
                    Arc::new(track.map_err(|e| e.to_string())?)
                };
                let cars = tmds_core::cars::CarLibrary::from_vfs(vfs).map_err(|e| e.to_string())?;
                let env = track.placement.environment;
                let car = CarModel::load(vfs, &cars, env).map_err(|e| e.to_string())?;
                let mut files = HashMap::new();
                for path in track.collision_files() {
                    let bytes = vfs.read_path(&path).map_err(|e| format!("{path}: {e}"))?;
                    files.insert(path.to_ascii_lowercase(), bytes.to_vec());
                }
                Ok::<_, String>((track, car, files))
            });
            let (track, car, files) = read.and_then(|r| r)?;
            let library = Arc::clone(&library);
            // The shapes are made of the files where nobody waits for them.
            Ok(Box::new(move || {
                let map = TrackMap::new(&track, &library.catalog, &mut |path| {
                    let fail = |e: String| SetupError::File(path.to_owned(), e);
                    let bytes = files.get(&path.to_ascii_lowercase());
                    let bytes = bytes.ok_or_else(|| fail("not in the game's files".into()))?;
                    Hzc::parse(bytes).map_err(|e| fail(e.to_string()))
                });
                let map = map.map_err(|e| e.to_string())?;
                let world = World::new(Arc::new(map), Arc::new(car));
                Ok(world.with_rules(tmds_sim::Rules::of(&track)))
            }))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_said_what_of_a_run_is_replaced() {
        let from = into_the_run(Some(120));
        assert!(from.starts_with("From 0:01.99 on"), "{from}");
        assert!(into_the_run(Some(-40)).starts_with("From 0:00.00 on"));
        assert!(into_the_run(None).contains("replaces the whole run"));
    }

    #[test]
    fn a_result_says_what_was_missing() {
        let goals = [
            (Grade::Bronze, 30 * 4096),
            (Grade::Silver, 27 * 4096),
            (Grade::Gold, 25 * 4096),
        ];
        let at = |s: i32, retries| Score {
            time_raw: s * 4096,
            retries,
        };
        let said = |s: i32, won| result(at(s, Retries::DontCount), won, &goals);
        assert_eq!(said(20, Some(Grade::Gold)), ("Gold medal!".into(), None));
        let (title, more) = said(26, Some(Grade::Silver));
        assert_eq!(title, "Silver medal!");
        assert_eq!(more.as_deref(), Some("0:01.00 slower than gold"));
        let (title, more) = said(30, None);
        assert_eq!(title, "No medal this time");
        // As fast as bronze is not bronze.
        assert_eq!(more.as_deref(), Some("0:00.00 slower than bronze"));
        // On a platform track as few as the goal is enough, and the time says nothing.
        let goals = [(Grade::Bronze, 10), (Grade::Silver, 6), (Grade::Gold, 0)];
        let more = |n| result(at(500, Retries::Known(n)), None, &goals).1;
        assert_eq!(more(12).as_deref(), Some("2 retries fewer is bronze"));
        assert_eq!(more(10).as_deref(), Some("4 retries fewer is silver"));
        assert_eq!(more(1).as_deref(), Some("1 retry fewer is gold"));
        assert_eq!(more(0), None);
    }
}

#[cfg(test)]
mod date_tests {
    #[test]
    fn days_have_dates() {
        for (days, date) in [
            (0, "1970-01-01"),
            (59, "1970-03-01"),
            (19_782, "2024-02-29"),
            (20_454, "2026-01-01"),
            (20_810, "2026-12-23"),
        ] {
            assert_eq!(super::date(days), date);
        }
    }
}
