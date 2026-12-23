//! The lines the ghosts drive, in the Tracks view: which of them the picture holds, and how they are drawn now. How they are to look is in the
//! session's document (`tmds_session`'s `lines.rs`), which the panel beside the picture changes ([`panel`]); how the picture holds them is in
//! [`super::held_lines`].
//!
//! **What a change costs.** A line's places are uploaded once, when it is first shown. Its thickness, colours, strength and the part of it
//! that is seen are a few numbers for each line, written when they change; what the colours stand for is a number for each point. While
//! nothing changes, playing and driving neither upload anything nor ask for memory here.

mod panel;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, Weak};

use tmds_render::{Along, LineOverlay, RibbonLook, RibbonWidth};
use tmds_session::{
    Driver, GhostKey, Gradient, LINE_HEIGHT, Legend, LineBy, LineColour, LineLook, Rgb, Spreads,
    State, Through, Whose, WidthIn,
};

use super::TracksView;
use super::ghosts::color_in;
use super::held_lines::{LineDraw, LineId};

/// What is left of a line behind something where it is to be seen faintly.
const FAINT: f32 = 0.22;
/// How much there is of the line of an original beside that of the run that is edited.
const ORIGINAL: f32 = 0.4;
/// How high a ribbon that lies on the track is above it (u): over what is painted there, under the car.
const ABOVE_THE_ROAD: f32 = 0.12;

pub struct GhostLines {
    /// Whether they are drawn. It follows the document, but for one case: once they have turned out not to fit, they stay off until they
    /// are switched off and on again.
    pub on: bool,
    /// What the document said last.
    wanted: bool,
    /// Whose line the panel changes; `None` for all that have no choice of their own.
    whose: Option<GhostKey>,
    /// The panel shows everything there is.
    is_open: bool,
    /// What the panel has shown last of both kinds of colours, to go back to: for all, and for each ghost.
    before: BTreeMap<Option<Whose>, Before>,
    /// The scale that belongs to the panel's choice.
    scale: RefCell<Kept<LinesScale>>,
    /// Pixels in a point, as the panel has seen it last.
    pixels: Cell<f32>,
    /// All that is wanted is there, as long as this is so.
    complete: Option<(u64, u64, bool)>,
    drawn: RefCell<Drawn>,
    /// What the lines of runs were made of: those change.
    pub(super) runs: BTreeMap<LineId, Weak<Driver>>,
}

impl Default for GhostLines {
    fn default() -> Self {
        Self {
            on: false,
            wanted: false,
            whose: None,
            is_open: false,
            before: BTreeMap::new(),
            scale: RefCell::default(),
            pixels: Cell::new(1.0),
            complete: None,
            drawn: RefCell::default(),
            runs: BTreeMap::new(),
        }
    }
}

/// The last colours by a value, and the last single one; `None` for the ghost's own.
#[derive(Clone, Default)]
struct Before {
    gradient: Option<Arc<Gradient>>,
    one: Option<Rgb>,
}

/// What is worked out once for each state of the session, whose line the panel changes, and whether lines are on.
type Kept<T> = Option<((u64, Option<GhostKey>, bool), Option<T>)>;

/// What the colours stand for.
#[derive(Clone)]
struct LinesScale {
    legend: Legend,
    /// Whose it is, unless it holds for all lines that are drawn.
    whose: Option<GhostKey>,
}

/// What the look of a line is made of.
struct Source {
    key: GhostKey,
    driver: Weak<Driver>,
    start: i32,
    look: LineLook,
    color: [u8; 3],
}

/// What the lines looked like in the last picture. It is worked out again only when something has changed.
#[derive(Default)]
struct Drawn {
    /// The session's state.
    revision: u64,
    /// The lines that are held, whether they are on, whether lines show through the track, pixels in a point.
    of: Option<(u64, bool, bool, u32)>,
    /// All shown ghosts, also those without a line: what the colours stand for depends on them, too.
    from: Vec<Source>,
    lines: Rc<[LineDraw]>,
    /// What the values on the GPU are, where it is not the speed.
    by: BTreeMap<LineId, LineBy>,
    spreads: Spreads,
}

/// What a ghost's line is called in the picture: no two ghosts have the same.
pub fn line_id(key: GhostKey) -> LineId {
    LineId(match key {
        GhostKey::Number(n) => n.into(),
        GhostKey::Medal(m) => (1 << 32) + m.index() as u64,
    })
}

/// The driven path, with the speed as what its colours stand for. The colour is for a picture that knows nothing of looks.
pub fn line(d: &Driver, [r, g, b]: [u8; 3]) -> LineOverlay {
    let mut o = LineOverlay::new();
    let speeds = d.values(LineBy::Speed);
    for s in d.path() {
        let along = Along {
            up: s.up,
            step: s.steps.map(|i| i as f32),
            value: s.steps.map(|i| speeds[i]),
        };
        o.push_along(s.a, s.b, [r, g, b, 255], along);
    }
    o
}

/// A look for the renderer. `own`: the ghost's colour. `range`: what the first and the last colour stand for. `pixels`: in a point.
/// `through`: what becomes of it behind something if nobody has chosen.
fn look(
    l: &LineLook,
    own: [u8; 3],
    range: [f32; 2],
    start: i32,
    pixels: f32,
    through: Through,
) -> RibbonLook {
    let width = l.width.value() as f32;
    let one = |c| [c; tmds_render::ribbon::RAMP];
    RibbonLook {
        width: match l.width.of {
            WidthIn::Screen => RibbonWidth::Screen(width * pixels),
            WidthIn::World => RibbonWidth::World {
                width,
                lift: ABOVE_THE_ROAD - LINE_HEIGHT,
            },
        },
        opacity: l.opacity,
        hidden: match l.through.unwrap_or(through) {
            Through::Hidden => 0.0,
            Through::Faint => FAINT,
            Through::Full => 1.0,
        },
        part: l.steps(),
        start: start as f32,
        range,
        colors: match &l.colour {
            LineColour::Own => one(own),
            LineColour::One(c) => one(c.0),
            LineColour::By(g) => g.ramp(),
        },
    }
}

impl TracksView {
    /// Whether they are shown is the document's to say.
    fn follow_the_choice(&mut self) {
        let wanted = self.playback.state().doc.lines_shown();
        if wanted != self.lines.wanted {
            self.lines.wanted = wanted;
            self.lines.on = wanted;
            self.screen.picture.lines.error = None;
            self.screen.render_needed = true;
        }
    }

    /// The look that a line is drawn with: the run that is edited is always seen, and what it was made of faintly beside it. `edited`: those two.
    fn drawn_as(s: &State, edited: Option<(GhostKey, GhostKey)>, key: GhostKey) -> LineLook {
        let mut l = s.line(key);
        match edited {
            Some((run, _)) if key == run => l.shown = Some(true),
            Some((_, of)) if key == of => {
                (l.shown, l.opacity) = (Some(true), l.opacity * ORIGINAL);
            }
            _ => {}
        }
        l
    }

    /// Whose line the panel changes, as long as there is such a ghost; `None` for all.
    fn line_target(&self) -> Option<GhostKey> {
        let s = self.playback.state();
        let race = s.race.as_ref();
        let is_there = |k: &GhostKey| race.is_some_and(|r| r.entry(*k).is_some());
        self.lines.whose.filter(is_there)
    }

    /// The scale of the colours that the panel changes. If those are of all lines and there are none, that of a line which has some. `None`
    /// if no such line is drawn, or if the scale is hidden.
    fn lines_scale(&self) -> Option<LinesScale> {
        let (target, edited) = (self.line_target(), self.edited());
        let s = self.playback.state();
        let of = (s.revision, target, self.lines.on);
        if let Some((o, scale)) = &*self.lines.scale.borrow()
            && *o == of
        {
            return scale.clone();
        }
        let spreads = &mut self.lines.drawn.borrow_mut().spreads;
        let mut find = || {
            let is_drawn = |k: &GhostKey| {
                Self::drawn_as(&s, edited, *k)
                    .shown
                    .unwrap_or(self.lines.on)
            };
            let race = s.race.as_ref().filter(|_| s.doc.legend_shown())?;
            let drawn = || race.shown(&s.doc).map(|(k, _)| k).filter(is_drawn);
            let common = s.doc.line(None);
            // The followed ghost before the others.
            let mut all = s.focus().map(|f| f.0).into_iter().chain(drawn());
            let key = all.find(|k| {
                let look = s.line(*k);
                let g = look.gradient();
                let fits = match (target, common.gradient()) {
                    (Some(t), _) => t == *k,
                    (None, Some(c)) => g == Some(c),
                    (None, None) => true,
                };
                fits && g.is_some() && is_drawn(k)
            })?;
            let legend = s.legend(key, spreads)?;
            let is_common = drawn().all(|k| s.legend(k, spreads).as_ref() == Some(&legend));
            let whose = (!is_common).then_some(key);
            Some(LinesScale { legend, whose })
        };
        let scale = find();
        self.lines.scale.replace(Some((of, scale.clone())));
        scale
    }

    /// Uploads a driven line that is shown and not there yet. Of ghosts that have been removed nothing is kept, whether lines are on or not.
    /// Before a drive begins it waits for all of them; once it has begun nothing is uploaded any more.
    pub(super) fn step_lines(&mut self) -> bool {
        self.follow_the_choice();
        let edited = self.edited();
        let next = {
            let s = self.playback.state();
            let held = &mut self.screen.picture.lines;
            let now = (s.revision, held.changes(), self.lines.on);
            let drives = s.drive.wheel().is_some_and(|w| w.has_begun());
            if drives || self.lines.complete == Some(now) {
                return false;
            }
            let race = s.race.as_ref();
            if !held.is_empty() {
                let ghosts = || race.into_iter().flat_map(|r| &r.ghosts);
                held.keep(|id| ghosts().any(|e| line_id(e.key) == id));
            }
            let wanted = |key| {
                Self::drawn_as(&s, edited, key)
                    .shown
                    .unwrap_or(self.lines.on)
            };
            let mut shown = race.into_iter().flat_map(|r| r.shown(&s.doc));
            let next = shown.find(|(k, _)| !held.holds(line_id(*k)) && wanted(*k));
            // What does not fit is not tried again and again.
            let can = self.screen.gpu.is_some() && held.error.is_none();
            let next = next.filter(|_| can).map(|(k, d)| (k, d.clone()));
            if next.is_none() {
                self.lines.complete = Some((s.revision, held.changes(), self.lines.on));
            }
            next
        };
        let Some((k, d)) = next else {
            return false;
        };
        self.put(k, &d)
    }

    fn put(&mut self, k: GhostKey, d: &Arc<Driver>) -> bool {
        self.lines.drawn.borrow_mut().by.remove(&line_id(k));
        if let GhostKey::Number(n) = k
            && self.playback.state().doc.run(n).is_some()
        {
            self.lines.runs.insert(line_id(k), Arc::downgrade(d));
        }
        let put = self
            .screen
            .put_line(line_id(k), &line(d, self.playback.color(k)));
        self.stop_what_failed();
        put
    }

    /// The lines of runs that have been driven again since they were uploaded, in the frame in which that happened.
    pub(super) fn renew_lines(&mut self) {
        if self.lines.runs.is_empty() || self.is_driving() {
            return;
        }
        let old: Vec<(GhostKey, Arc<Driver>)> = {
            let s = self.playback.state();
            let held = &self.screen.picture.lines;
            let race = s.race.as_ref();
            let shown = race.into_iter().flat_map(|r| r.shown(&s.doc));
            let is_old = |(k, d): &(GhostKey, &Arc<Driver>)| {
                let was = self.lines.runs.get(&line_id(*k));
                held.holds(line_id(*k)) && was.is_some_and(|w| w.as_ptr() != Arc::as_ptr(d))
            };
            shown
                .filter(is_old)
                .map(|(k, d)| (k, Arc::clone(d)))
                .collect()
        };
        for (k, d) in old {
            self.put(k, &d);
        }
    }

    /// The driven lines of this frame, the first of the list over the others.
    pub(super) fn ghost_lines(&self) -> Rc<[LineDraw]> {
        let s = self.playback.state();
        let held = &self.screen.picture.lines;
        let pixels = self.lines.pixels.get();
        let of = (held.changes(), self.lines.on, self.on_top, pixels.to_bits());
        // The same moment as the cars'.
        held.set_clock(s.stage.transport.moment() as f32);
        let mut drawn = self.lines.drawn.borrow_mut();
        let Drawn {
            revision,
            of: last,
            from,
            lines,
            by,
            spreads,
        } = &mut *drawn;
        let was = std::mem::replace(revision, s.revision);
        let is_same = last.replace(of) == Some(of);
        if is_same && was == s.revision {
            return Rc::clone(lines);
        }
        // "Show lines through the track" is for all lines that have no choice of their own.
        let through = if self.on_top {
            Through::Faint
        } else {
            Through::Hidden
        };
        let race = s.race.as_ref();
        let edited = self.edited();
        let drawn_as = |key| Self::drawn_as(&s, edited, key);
        let shown = || {
            race.into_iter().flat_map(|r| {
                let start = |k| r.entry(k).map_or(0, |e| e.offset);
                r.shown(&s.doc).map(move |(k, d)| (k, d, start(k)))
            })
        };
        // Most of what changes a session has nothing to do with lines, such as a pause.
        let fits = |((key, d, start), f): ((GhostKey, &Arc<Driver>, i32), &Source)| {
            let same = f.key == key && f.start == start;
            same && std::ptr::eq(f.driver.as_ptr(), Arc::as_ptr(d))
                && f.look == drawn_as(key)
                && f.color == color_in(&s, key)
        };
        if is_same && shown().count() == from.len() && shown().zip(&*from).all(fits) {
            return Rc::clone(lines);
        }
        from.clear();
        let mut all = Vec::new();
        for (key, d, start) in shown() {
            let l = drawn_as(key);
            from.push(Source {
                key,
                driver: Arc::downgrade(d),
                start,
                look: l.clone(),
                color: color_in(&s, key),
            });
            if !l.shown.unwrap_or(self.lines.on) {
                continue;
            }
            let id = line_id(key);
            let mut range = [0.0, 1.0];
            if let Some(g) = l.gradient().filter(|_| held.holds(id)) {
                range = s.line_range(key, g, spreads);
                if by.get(&id).copied().unwrap_or_default() != g.by
                    && let Some(gpu) = &self.screen.gpu
                {
                    let values = d.values(g.by);
                    let pairs: Vec<[f32; 2]> = d
                        .path()
                        .iter()
                        .map(|p| p.steps.map(|i| values[i]))
                        .collect();
                    let renderer = &mut gpu.shared.renderer.borrow_mut();
                    held.set_values(renderer, id, pairs.into_iter());
                    by.insert(id, g.by);
                }
            }
            held.dress(
                id,
                look(&l, color_in(&s, key), range, start, pixels, through),
            );
            all.push(LineDraw {
                id,
                through: l.through == Some(Through::Full),
            });
        }
        all.reverse();
        *lines = all.into();
        Rc::clone(lines)
    }
}

#[cfg(all(test, feature = "review-renders", not(target_arch = "wasm32")))]
mod renders;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
