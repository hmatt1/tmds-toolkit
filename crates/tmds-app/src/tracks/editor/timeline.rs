//! The timeline of the editor (`docs/studio/editor.md` 3): where things are on it, what a gesture means, and how it is painted. Everything here
//! counts **updates**: 0 is the first step of the countdown.

#![forbid(clippy::disallowed_methods)]

use std::ops::Range;

use eframe::egui::{self, Align2, Color32, FontId, pos2, vec2};
use tmds_core::ghosts::TICK;
use tmds_session::{Buttons, Rewrite, presses_of};

use crate::widgets::{Phase, Touch};

/// The rows, from the top: a button, its name, and what it does.
pub const ROWS: [(Buttons, &str, &str); 7] = [
    (
        Buttons::LEFT,
        "Left",
        "Steers left. Left and right cannot be held together.",
    ),
    (
        Buttons::RIGHT,
        "Right",
        "Steers right. Left and right cannot be held together.",
    ),
    (
        Buttons::ACCELERATE,
        "Accelerate",
        "A on the console: drives forwards",
    ),
    (
        Buttons::BRAKE,
        "Brake",
        "B on the console. It drives backwards, too, and slows the car in the air.",
    ),
    (
        Buttons::DOWN,
        "Down (air)",
        "Down on the console: slows the car in the air, and does nothing on the ground",
    ),
    (
        Buttons::RESPAWN,
        "Back to checkpoint",
        "X on the console: back to the last checkpoint. Before the first one it goes back to the start, which ends the run.",
    ),
    (
        Buttons::HORN,
        "Horn",
        "R on the console. It changes nothing in the drive.",
    ),
];

/// The name of one of the rows' buttons.
pub fn name_of(button: Buttons) -> &'static str {
    let row = ROWS.iter().find(|r| r.0 == button);
    row.map_or("Up", |r| r.1)
}

/// Room for the names of the rows.
const NAMES: [f32; 2] = [126.0, 106.0];
const NAME_SIZE: [f32; 2] = [13.0, 11.0];
/// The ruler: times above, checkpoints below.
const RULER: f32 = 31.0;
const ROW: [f32; 2] = [19.0, 24.0];
/// The strip with the whole run.
const STRIP: [f32; 2] = [10.0, 18.0];
const GAP: f32 = 5.0;
/// Points for a step, at most: more shows nothing more.
const WIDEST: f32 = 12.0;
/// How far a press has to move before it does anything (points): a hand is never quite still, and a click is not to change what it is on.
const SLACK: f32 = 4.0;
/// How near to the end of a bar it is taken by that (points).
const EDGE: f32 = 5.0;
/// Updates behind the end that can be seen, to draw there.
const ROOM: usize = 90;

const CURSOR: Color32 = Color32::from_rgb(245, 245, 245);
const MARK: Color32 = Color32::from_rgb(214, 178, 74);
const PARTED: Color32 = Color32::from_rgb(255, 140, 200);

fn color_of(button: Buttons) -> Color32 {
    match button {
        Buttons::LEFT | Buttons::RIGHT => Color32::from_rgb(110, 165, 225),
        Buttons::ACCELERATE => Color32::from_rgb(105, 185, 110),
        Buttons::BRAKE | Buttons::DOWN => Color32::from_rgb(220, 115, 90),
        _ => Color32::from_rgb(190, 150, 215),
    }
}

/// What is chosen, for typing, copying and deleting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chosen {
    Press(Buttons, Range<usize>),
    /// All buttons of a stretch.
    Time(Range<usize>),
}

impl Chosen {
    pub fn updates(&self) -> &Range<usize> {
        match self {
            Self::Press(_, r) | Self::Time(r) => r,
        }
    }

    pub fn buttons(&self) -> Buttons {
        match self {
            Self::Press(b, _) => *b,
            Self::Time(_) => tmds_session::OF_A_RUN,
        }
    }
}

/// What is held with the mouse or a finger. The changes start from the buttons as they are when it begins to move, not when it is pressed: with the
/// press a number may come in that somebody has just typed.
#[derive(Clone, Debug)]
enum Grip {
    Seek,
    /// Pressed on the rows, and not moved yet.
    Waits {
        at: egui::Pos2,
        shift: bool,
    },
    Draw(Buttons, usize, Vec<Buttons>),
    /// One end of a press; the other stays.
    Edge {
        button: Buttons,
        fixed: usize,
        was: Range<usize>,
        /// How far beside the end it was taken (points).
        beside: f32,
        before: Vec<Buttons>,
    },
    /// A whole press, and where in it it was taken.
    Bar(Buttons, Range<usize>, usize, Vec<Buttons>),
    Stretch(usize),
    /// The strip: how far from the middle of the seen part it was taken.
    Strip(f32),
}

/// What a gesture asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    /// What comes now is an undo step of its own.
    Begin,
    Seek(usize),
    /// The run is to have these buttons.
    Make(Vec<Buttons>),
}

/// The part of the run that is seen, and what is held and chosen in it.
#[derive(Default)]
pub struct Timeline {
    /// The first update that is seen, and points for each; 0 until it has been painted.
    from: f32,
    scale: f32,
    /// All of it is seen, whatever its length and the window's.
    zoomed: bool,
    grip: Option<Grip>,
    pub chosen: Option<Chosen>,
    /// The row that was touched last.
    pub row: Option<Buttons>,
    /// Dragging in the rows chooses a stretch instead of drawing.
    pub choosing: bool,
    /// The cursor of the last frame, to go along with it.
    cursor: usize,
}

/// Where everything is.
#[derive(Clone, Copy)]
pub struct Places {
    pub all: egui::Rect,
    /// The rows, without their names.
    rows: egui::Rect,
    ruler: egui::Rect,
    strip: egui::Rect,
    row: f32,
    /// How large the names are written.
    size: f32,
}

impl Places {
    pub fn height(small: bool) -> f32 {
        let i = usize::from(small);
        RULER + ROWS.len() as f32 * ROW[i] + GAP + STRIP[i]
    }

    pub fn new(all: egui::Rect, small: bool) -> Self {
        let i = usize::from(small);
        let left = all.left() + NAMES[i];
        let part = |top: f32, height: f32| {
            egui::Rect::from_min_max(pos2(left, top), pos2(all.right(), top + height))
        };
        let ruler = part(all.top(), RULER);
        let rows = part(ruler.bottom(), ROWS.len() as f32 * ROW[i]);
        Self {
            all,
            rows,
            ruler,
            strip: part(rows.bottom() + GAP, STRIP[i]),
            row: ROW[i],
            size: NAME_SIZE[i],
        }
    }

    /// What the name of a row stands for, if that is pointed at.
    pub fn tip(&self, at: egui::Pos2) -> Option<&'static str> {
        let is_name = self.rows.y_range().contains(at.y) && at.x < self.rows.left();
        let row = is_name.then(|| self.row_at(at.y))?;
        ROWS.iter().find(|r| r.0 == row).map(|r| r.2)
    }

    fn row_at(&self, y: f32) -> Buttons {
        let i = ((y - self.rows.top()) / self.row).max(0.0) as usize;
        ROWS[i.min(ROWS.len() - 1)].0
    }

    pub fn row_of(&self, i: usize) -> egui::Rect {
        let top = self.rows.top() + i as f32 * self.row;
        egui::Rect::from_min_size(
            pos2(self.rows.left(), top),
            vec2(self.rows.width(), self.row),
        )
    }
}

/// What the timeline is about, for painting.
pub struct Scene<'a> {
    /// `None`: there are none, only the steering.
    pub held: Option<&'a [Buttons]>,
    /// From the first record on, -1 to 1; left is above.
    pub steering: &'a [f32],
    /// In km/h, of this drive and of the one it is compared with.
    pub speeds: &'a [f32],
    pub other_speeds: &'a [f32],
    /// Places where a time is taken: the update, a word, and the gap there.
    pub marks: &'a [(usize, String, Option<String>)],
    /// Behind this one nothing is driven.
    pub end: usize,
    pub parted: Option<usize>,
    pub cursor: usize,
}

/// The update of the first record: before it is the countdown.
pub const START: usize = tmds_session::COUNTDOWN as usize;

/// Seconds of the race at an update.
pub fn seconds(update: f32) -> f32 {
    (update - START as f32) * TICK as f32 / 4096.0
}

impl Timeline {
    /// How many updates are on it: those with buttons or a drive, and some more.
    fn long(s: &Scene<'_>) -> f32 {
        let held = s.held.map_or(0, <[_]>::len);
        (held.max(s.end) + ROOM) as f32
    }

    /// Follows the window, the run and the cursor. Not while something is held, or it would slip away under the finger.
    pub fn follow(&mut self, p: &Places, s: &Scene<'_>) {
        if self.grip.is_some() && self.scale > 0.0 {
            self.cursor = s.cursor;
            return;
        }
        let whole = p.rows.width() / Self::long(s);
        if !self.zoomed || self.scale < whole {
            (self.from, self.scale, self.zoomed) = (0.0, whole, false);
        }
        if s.cursor != self.cursor {
            self.cursor = s.cursor;
            let x = self.x(p, s.cursor as f32);
            if !p.rows.x_range().contains(x) {
                self.from = s.cursor as f32 - p.rows.width() / self.scale * 0.1;
            }
        }
        self.keep_inside(p, s);
    }

    fn keep_inside(&mut self, p: &Places, s: &Scene<'_>) {
        let most = Self::long(s) - p.rows.width() / self.scale;
        self.from = self.from.min(most).max(0.0);
    }

    /// `at`: a place on the screen that stays where it is.
    pub fn zoom(&mut self, p: &Places, s: &Scene<'_>, by: f32, at: f32) {
        let there = self.at(p, at);
        let whole = p.rows.width() / Self::long(s);
        self.scale = (self.scale * by).clamp(whole, WIDEST.max(whole));
        self.zoomed = self.scale > whole;
        self.from = there - (at - p.rows.left()) / self.scale;
        self.keep_inside(p, s);
    }

    /// Round the cursor if that can be seen, for the buttons.
    pub fn zoom_here(&mut self, p: &Places, s: &Scene<'_>, by: f32) {
        let x = self.x(p, s.cursor as f32);
        let seen = p.rows.x_range().contains(x);
        self.zoom(p, s, by, if seen { x } else { p.rows.center().x });
    }

    pub fn show_all(&mut self) {
        self.zoomed = false;
    }

    pub fn go_along(&mut self, p: &Places, s: &Scene<'_>, points: f32) {
        self.from -= points / self.scale;
        self.keep_inside(p, s);
    }

    /// Where the beginning of an update is.
    pub fn x(&self, p: &Places, update: f32) -> f32 {
        p.rows.left() + (update - self.from) * self.scale
    }

    fn at(&self, p: &Places, x: f32) -> f32 {
        self.from + (x - p.rows.left()) / self.scale.max(1.0e-6)
    }

    /// The update under a place; there is none before the first.
    fn update(&self, p: &Places, x: f32) -> usize {
        self.at(p, x).max(0.0) as usize
    }

    /// The boundary between two updates that is nearest.
    fn edge(&self, p: &Places, x: f32) -> usize {
        self.at(p, x).max(0.0).round() as usize
    }

    /// What is chosen is still there: undo, or somebody else, may have changed it.
    pub fn check(&mut self, held: Option<&[Buttons]>) {
        if self.grip.is_some() {
            return;
        }
        let Some(Chosen::Press(button, r)) =
            self.chosen.take_if(|c| matches!(c, Chosen::Press(..)))
        else {
            return;
        };
        let all = held.map(|h| presses_of(h, 0, h.len())).unwrap_or_default();
        let own = all.into_iter().filter(|(b, ..)| *b == button);
        let there = own.map(|(_, a, b)| a..b);
        let there = there.filter(|p| p.start < r.end && r.start < p.end);
        let there = there.min_by_key(|p| p.start);
        self.chosen = there.map(|p| Chosen::Press(button, p));
    }

    /// The press of a button that a place is on, or whose end is near.
    fn press_at(
        &self,
        p: &Places,
        held: &[Buttons],
        button: Buttons,
        x: f32,
    ) -> Option<Range<usize>> {
        let all = presses_of(held, 0, held.len());
        let own = all.into_iter().filter(|(b, ..)| *b == button);
        let away = |r: &Range<usize>| {
            let (a, b) = (self.x(p, r.start as f32), self.x(p, r.end as f32));
            (a - x).max(x - b).max(0.0)
        };
        let near = own.map(|(_, a, b)| a..b).filter(|r| away(r) <= EDGE);
        near.min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    /// The end of a press that is taken at a place: `true` is the later one. A short press has more of its middle left.
    fn end_at(&self, p: &Places, r: &Range<usize>, x: f32) -> Option<bool> {
        let (a, b) = (self.x(p, r.start as f32), self.x(p, r.end as f32));
        let inside = EDGE.min((b - a) / 4.0);
        if x >= b - inside {
            Some(true)
        } else if x <= a + inside {
            Some(false)
        } else {
            None
        }
    }

    /// What is under the pointer, for its shape: an end, or a whole press.
    pub fn cursor_icon(
        &self,
        p: &Places,
        held: Option<&[Buttons]>,
        at: egui::Pos2,
    ) -> egui::CursorIcon {
        use egui::CursorIcon::{Default, Grab, PointingHand, ResizeHorizontal};
        if p.ruler.contains(at) {
            return PointingHand;
        }
        let Some(held) = held.filter(|_| p.rows.contains(at) && !self.choosing) else {
            return Default;
        };
        match self.press_at(p, held, p.row_at(at.y), at.x) {
            Some(r) if self.end_at(p, &r, at.x).is_some() => ResizeHorizontal,
            Some(_) => Grab,
            None => Default,
        }
    }

    /// `can_change`: the buttons are those of a run. `simple`: a finger only chooses and goes along.
    pub fn touch(
        &mut self,
        p: &Places,
        s: &Scene<'_>,
        can_change: bool,
        simple: bool,
        t: Touch,
    ) -> Vec<Wish> {
        if t.phase == Phase::Down || self.grip.is_none() {
            let held = s.held.filter(|_| can_change);
            self.grip = Some(self.take(p, s, held, simple, t));
        }
        let mut wishes = self.pull(p, s, t.at);
        if t.phase != Phase::Up {
            return wishes;
        }
        match self.grip.take() {
            // It has not moved: a click. On a bar it has chosen that already.
            Some(Grip::Waits { at, shift }) => {
                let held = s.held.unwrap_or_default();
                let (button, update) = (p.row_at(at.y), self.update(p, at.x));
                if self.choosing || shift {
                    self.chosen = None;
                    wishes.push(Wish::Seek(update));
                } else if self.press_at(p, held, button, at.x).is_none() {
                    let one = update..update + 1;
                    wishes.push(Wish::Begin);
                    wishes.push(self.set(button, one.clone(), one, held));
                    wishes.push(Wish::Seek(update));
                }
            }
            Some(Grip::Seek) if t.clicked => {
                let chosen = self.chosen.take();
                self.chosen = chosen.filter(|_| simple && p.rows.contains(t.at));
            }
            _ => {}
        }
        wishes
    }

    fn take(
        &mut self,
        p: &Places,
        s: &Scene<'_>,
        held: Option<&[Buttons]>,
        simple: bool,
        t: Touch,
    ) -> Grip {
        if t.at.y >= p.strip.top() - GAP / 2.0 {
            let share = p.strip.width() / Self::long(s);
            let middle = self.from + p.rows.width() / self.scale / 2.0;
            let x = p.strip.left() + middle * share;
            let half = p.rows.width() / self.scale / 2.0 * share;
            // Beside the seen part it jumps there.
            let off = t.at.x - x;
            return Grip::Strip(if off.abs() <= half { off } else { 0.0 });
        }
        let on_rows = t.at.y >= p.rows.top() && t.at.x >= p.rows.left();
        let Some(held) = held.filter(|_| on_rows) else {
            return Grip::Seek;
        };
        let button = p.row_at(t.at.y);
        self.row = Some(button);
        let press = self.press_at(p, held, button, t.at.x);
        if simple {
            self.chosen = press.map(|r| Chosen::Press(button, r));
            return Grip::Seek;
        }
        if !self.choosing && !t.shift {
            self.chosen = press.map(|r| Chosen::Press(button, r));
        }
        Grip::Waits {
            at: t.at,
            shift: t.shift,
        }
    }

    /// What a press on the rows becomes now that it moves.
    fn begin(&self, p: &Places, held: &[Buttons], at: egui::Pos2, shift: bool) -> Grip {
        if self.choosing || shift {
            return Grip::Stretch(self.edge(p, at.x));
        }
        let (button, update, before) = (p.row_at(at.y), self.update(p, at.x), held.to_vec());
        let Some(was) = self.press_at(p, held, button, at.x) else {
            return Grip::Draw(button, update, before);
        };
        let (fixed, end) = match self.end_at(p, &was, at.x) {
            Some(true) => (was.start, was.end),
            Some(false) => (was.end, was.start),
            None => return Grip::Bar(button, was, update, before),
        };
        Grip::Edge {
            button,
            fixed,
            was,
            beside: at.x - self.x(p, end as f32),
            before,
        }
    }

    /// The pointer is here now.
    fn pull(&mut self, p: &Places, s: &Scene<'_>, to: egui::Pos2) -> Vec<Wish> {
        let mut wishes = Vec::new();
        if let Some(Grip::Waits { at, shift }) = self.grip {
            if at.distance(to) < SLACK {
                return wishes;
            }
            self.grip = Some(self.begin(p, s.held.unwrap_or_default(), at, shift));
            wishes.push(Wish::Begin);
        }
        wishes.extend(self.pull_on(p, s, to.x));
        wishes
    }

    fn pull_on(&mut self, p: &Places, s: &Scene<'_>, x: f32) -> Option<Wish> {
        // The last one there can be, for whoever pulls far out of the window.
        let most = Self::long(s) as usize;
        let update = self.update(p, x).min(most);
        match self.grip.clone()? {
            Grip::Waits { .. } => None,
            Grip::Seek => Some(Wish::Seek(update)),
            Grip::Strip(off) => {
                let share = p.strip.width() / Self::long(s);
                let middle = (x - off - p.strip.left()) / share;
                self.from = middle - p.rows.width() / self.scale / 2.0;
                self.keep_inside(p, s);
                None
            }
            Grip::Stretch(from) => {
                let edge = self.edge(p, x).min(most);
                let r = from.min(edge)..from.max(edge);
                self.chosen = Some(Chosen::Time(r)).filter(|c| !c.updates().is_empty());
                None
            }
            Grip::Draw(button, from, before) => {
                let r = from.min(update)..from.max(update) + 1;
                Some(self.set(button, r.clone(), r, &before))
            }
            Grip::Edge {
                button,
                fixed,
                was,
                beside,
                before,
            } => {
                let edge = self.edge(p, x - beside).min(most);
                // A press is at least one update long.
                let r = if edge > fixed || (edge == fixed && fixed == was.start) {
                    fixed..edge.max(fixed + 1)
                } else {
                    edge.min(fixed - 1)..fixed
                };
                let all = was.start.min(r.start)..was.end.max(r.end);
                Some(self.set(button, all, r, &before))
            }
            Grip::Bar(button, was, grabbed, before) => {
                let by = (update as isize - grabbed as isize).max(-(was.start as isize));
                let r = was.start.saturating_add_signed(by)..was.end.saturating_add_signed(by);
                self.chosen = Some(Chosen::Press(button, r));
                let change = Rewrite::Move {
                    from: was.start,
                    to: was.end,
                    by,
                    buttons: button,
                };
                Some(Wish::Make(change.apply(&before)))
            }
        }
    }

    /// `button` is held in `r`, and otherwise not in `all`.
    pub fn set(
        &mut self,
        button: Buttons,
        all: Range<usize>,
        r: Range<usize>,
        before: &[Buttons],
    ) -> Wish {
        let change = Rewrite::Set {
            from: all.start,
            to: all.end,
            buttons: button,
            presses: vec![(button, r.start, r.end)],
        };
        self.chosen = Some(Chosen::Press(button, r));
        Wish::Make(change.apply(before))
    }

    // --- painting -------------------------------------------------------------------------------------------

    pub fn paint(&self, ui: &egui::Ui, p: &Places, s: &Scene<'_>) {
        let v = ui.visuals();
        let all = ui.painter().with_clip_rect(p.all.intersect(ui.clip_rect()));
        let seen = egui::Rect::from_min_max(p.ruler.min, p.rows.max);
        let inside = all.with_clip_rect(seen.intersect(ui.clip_rect()));
        inside.rect_filled(seen, 0.0, v.extreme_bg_color);
        self.paint_speed(&inside, p, s, v);
        let line = egui::Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color);
        let font = FontId::proportional(p.size);
        if let Some(held) = s.held {
            for (i, (_, name, _)) in ROWS.iter().enumerate() {
                let row = p.row_of(i);
                inside.hline(row.x_range(), row.top(), line);
                let at = pos2(p.all.left() + 4.0, row.center().y);
                all.text(at, Align2::LEFT_CENTER, name, font.clone(), v.text_color());
            }
            self.paint_presses(&inside, p, held);
        } else {
            self.paint_steering(&inside, &all, p, s, v);
        }
        self.paint_ruler(&inside, p, s, v);
        // What is not driven any more.
        let end = self.x(p, s.end as f32).max(p.rows.left());
        if end < p.rows.right() {
            let rest = egui::Rect::from_min_max(pos2(end, p.rows.top()), p.rows.max);
            inside.rect_filled(rest, 0.0, Color32::from_black_alpha(110));
        }
        if let Some(Chosen::Time(r)) = &self.chosen {
            let (a, b) = (self.x(p, r.start as f32), self.x(p, r.end as f32));
            let r = egui::Rect::from_x_y_ranges(a..=b, p.rows.y_range());
            let fill = v.selection.bg_fill.gamma_multiply(0.45);
            inside.rect(r, 0.0, fill, v.selection.stroke, egui::StrokeKind::Inside);
        }
        if let Some(at) = s.parted {
            let x = self.x(p, at as f32);
            let dash = egui::Shape::dashed_line(
                &[pos2(x, p.ruler.top()), pos2(x, p.rows.bottom())],
                egui::Stroke::new(1.5, PARTED),
                4.0,
                3.0,
            );
            inside.extend(dash);
        }
        // The beginning of the step: the car is as it was before the buttons of that act.
        let x = self.x(p, s.cursor as f32);
        inside.vline(x, seen.y_range(), egui::Stroke::new(2.0, CURSOR));
        let head = [vec2(-5.0, 0.0), vec2(5.0, 0.0), vec2(0.0, 7.0)];
        let head = head.map(|by| pos2(x, seen.top()) + by).to_vec();
        inside.add(egui::Shape::convex_polygon(
            head,
            CURSOR,
            egui::Stroke::NONE,
        ));
        self.paint_strip(&all, p, s, v);
    }

    /// One place for each two points on the screen, the highest of what is there.
    fn curve(&self, p: &Places, values: &[f32], y: impl Fn(f32) -> f32) -> Vec<egui::Pos2> {
        let mut out = Vec::new();
        let mut x = p.rows.left();
        while x <= p.rows.right() {
            let from = self.at(p, x) - START as f32;
            let to = self.at(p, x + 2.0) - START as f32;
            if from >= 0.0 {
                let a = from as usize;
                let b = (to.ceil() as usize).max(a + 1).min(values.len());
                let Some(all) = values.get(a..b).filter(|v| !v.is_empty()) else {
                    break;
                };
                let far = all
                    .iter()
                    .copied()
                    .fold(0.0f32, |a, b| if b.abs() > a.abs() { b } else { a });
                out.push(pos2(x, y(far)));
            }
            x += 2.0;
        }
        out
    }

    fn paint_speed(&self, painter: &egui::Painter, p: &Places, s: &Scene<'_>, v: &egui::Visuals) {
        let all = s.speeds.iter().chain(s.other_speeds);
        let top = all.copied().fold(1.0f32, f32::max);
        let y = |kmh: f32| p.rows.bottom() - kmh / top * (p.rows.height() - 6.0);
        let own = self.curve(p, s.speeds, y);
        let ground = p.rows.bottom();
        let fill = v.selection.bg_fill.gamma_multiply(0.28);
        let mut mesh = egui::Mesh::default();
        for (i, at) in own.iter().enumerate() {
            mesh.colored_vertex(*at, fill);
            mesh.colored_vertex(pos2(at.x, ground), fill);
            if i > 0 {
                let n = 2 * i as u32;
                mesh.add_triangle(n - 2, n - 1, n);
                mesh.add_triangle(n - 1, n, n + 1);
            }
        }
        painter.add(mesh);
        let other = self.curve(p, s.other_speeds, y);
        let thin = egui::Stroke::new(1.0, v.weak_text_color());
        painter.add(egui::Shape::line(other, thin));
    }

    fn paint_presses(&self, painter: &egui::Painter, p: &Places, held: &[Buttons]) {
        let first = self.from.max(0.0) as usize;
        let last = (self.at(p, p.rows.right()).max(0.0) as usize + 1).min(held.len());
        for (button, from, to) in presses_of(held, first.min(last), last) {
            let Some(i) = ROWS.iter().position(|r| r.0 == button) else {
                continue;
            };
            let row = p.row_of(i).shrink2(vec2(0.0, 2.5));
            // However short it is, it can be seen.
            let (a, b) = (self.x(p, from as f32), self.x(p, to as f32));
            let bar = egui::Rect::from_x_y_ranges(a..=b.max(a + 2.0), row.y_range());
            painter.rect_filled(bar, 3.0, color_of(button));
        }
        if let Some(Chosen::Press(button, r)) = &self.chosen
            && let Some(i) = ROWS.iter().position(|r| r.0 == *button)
        {
            let row = p.row_of(i).shrink2(vec2(0.0, 1.5));
            let (a, b) = (self.x(p, r.start as f32), self.x(p, r.end as f32));
            let bar = egui::Rect::from_x_y_ranges(a..=b.max(a + 2.0), row.y_range());
            let stroke = egui::Stroke::new(2.0, Color32::WHITE);
            painter.rect_stroke(
                bar.expand2(vec2(1.0, 0.0)),
                3.0,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
    }

    fn paint_steering(
        &self,
        inside: &egui::Painter,
        all: &egui::Painter,
        p: &Places,
        s: &Scene<'_>,
        v: &egui::Visuals,
    ) {
        let middle = p.rows.center().y;
        let high = p.rows.height() / 2.0 - 8.0;
        let weak = egui::Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color);
        inside.hline(p.rows.x_range(), middle, weak);
        let curve = self.curve(p, s.steering, |a| middle - a * high);
        inside.add(egui::Shape::line(
            curve,
            egui::Stroke::new(2.0, color_of(Buttons::LEFT)),
        ));
        for (text, y) in [
            ("Left", p.rows.top() + 9.0),
            ("Steering", middle),
            ("Right", p.rows.bottom() - 9.0),
        ] {
            let at = pos2(p.all.left() + 4.0, y);
            all.text(
                at,
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(p.size),
                v.text_color(),
            );
        }
    }

    fn paint_ruler(&self, painter: &egui::Painter, p: &Places, s: &Scene<'_>, v: &egui::Visuals) {
        const EVERY: [f32; 10] = [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 300.0];
        let per_second = self.scale * 4096.0 / TICK as f32;
        let every = EVERY.into_iter().find(|e| e * per_second >= 62.0);
        let every = every.unwrap_or(600.0);
        let grid = v.widgets.noninteractive.bg_stroke.color;
        if self.scale >= 7.0 {
            let first = self.from.max(0.0) as usize;
            for u in first..=self.at(p, p.rows.right()).max(0.0) as usize {
                let x = self.x(p, u as f32);
                painter.vline(
                    x,
                    p.rows.y_range(),
                    egui::Stroke::new(1.0, grid.gamma_multiply(0.6)),
                );
            }
        }
        let font = FontId::proportional(11.5);
        let mut k = (seconds(self.from) / every).floor() as i32;
        while let t = k as f32 * every
            && t <= seconds(self.at(p, p.rows.right()))
        {
            let x = self.x(p, t * 4096.0 / TICK as f32 + START as f32);
            painter.vline(
                x,
                p.ruler.top()..=p.ruler.top() + 5.0,
                egui::Stroke::new(1.0, grid),
            );
            let text = clock(t, every < 1.0);
            let at = pos2(x + 3.0, p.ruler.top() + 1.0);
            painter.text(
                at,
                Align2::LEFT_TOP,
                text,
                font.clone(),
                v.weak_text_color(),
            );
            k += 1;
        }
        let below = p.ruler.bottom() - 1.0;
        let mut taken = f32::NEG_INFINITY;
        for (at, name, gap) in s.marks {
            let x = self.x(p, *at as f32);
            let stroke = egui::Stroke::new(1.5, MARK.gamma_multiply(0.8));
            painter.vline(x, below - 12.0..=p.rows.bottom(), stroke);
            // One that has no room is still a line.
            if x < taken {
                continue;
            }
            let at = pos2(x + 3.0, below);
            let name = painter.text(at, Align2::LEFT_BOTTOM, name, font.clone(), MARK);
            taken = name.right() + 6.0;
            if let Some(gap) = gap {
                let at = pos2(name.right() + 5.0, below);
                let color = super::super::ghost_ui::gap_color(gap);
                taken = painter
                    .text(at, Align2::LEFT_BOTTOM, gap, font.clone(), color)
                    .right()
                    + 6.0;
            }
        }
    }

    fn paint_strip(&self, painter: &egui::Painter, p: &Places, s: &Scene<'_>, v: &egui::Visuals) {
        let share = p.strip.width() / Self::long(s);
        painter.rect_filled(p.strip, 3.0, v.extreme_bg_color);
        let part = |from: f32, to: f32| {
            let x = p.strip.left() + from * share..=p.strip.left() + to * share;
            egui::Rect::from_x_y_ranges(x, p.strip.y_range())
        };
        let driven = part(0.0, s.end as f32).shrink2(vec2(0.0, 3.0));
        painter.rect_filled(driven, 2.0, v.widgets.inactive.bg_fill);
        let seen = part(self.from, self.from + p.rows.width() / self.scale);
        let stroke = v.selection.stroke;
        let fill = v.selection.bg_fill.gamma_multiply(0.6);
        painter.rect(
            seen.intersect(p.strip),
            3.0,
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        let x = p.strip.left() + s.cursor as f32 * share;
        painter.vline(x, p.strip.y_range(), egui::Stroke::new(1.5, CURSOR));
    }
}

/// "0:12", "0:12.4", "-2".
fn clock(seconds: f32, tenths: bool) -> String {
    let sign = if seconds < -0.01 { "-" } else { "" };
    let t = (seconds.abs() * 10.0).round() as i32;
    let (m, s, tenth) = (t / 600, t / 10 % 60, t % 10);
    if tenths {
        format!("{sign}{m}:{s:02}.{tenth}")
    } else if sign.is_empty() {
        format!("{m}:{s:02}")
    } else {
        format!("-{}", t / 10)
    }
}
