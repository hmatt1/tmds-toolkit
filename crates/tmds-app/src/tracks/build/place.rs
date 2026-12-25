//! The picture in which somebody builds: the track with the block in the hand, the grid on the ground, the open ends, and the camera.
//!
//! After each change the whole track is placed anew, the block in the hand with it (`docs/studio/track-builder.md` 5.5). The picture keeps the models it has.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_core::build::{Block, End, Layout};
use tmds_core::custom::PackedPiece;
use tmds_core::pieces::Environment;
use tmds_core::tracks::{
    CustomSource, GameMemory, Medals, PlaceOptions, TimeOfDay, Track, TrackSource, place,
    vfs_model_exists,
};
use tmds_render::{Camera, LineOverlay};
use tmds_session::build::{BlockAt, BlockKit, NewBlock, OwnRef};
use tmds_session::{BuildMove, BuildPlace};

use super::super::camera::{OVERVIEW_PITCH, Part, keep_above_ground, overview_in};
use super::super::held_lines::{LineDraw, LineId};
use super::super::hills::Hills;
use super::super::over::project;
use super::super::picture::Frame;
use super::super::scene;
use super::super::shape::cannot_change;
use super::super::stage::Stage;
use super::hand::{self, Eye, Hand, Seen};
use super::heard::Cue;
use super::{Act, DataState, PAUSE, TracksView, Work, words};
use crate::model_view::camera::{Keys, Orbit, Pointer, focus_ring};
use crate::rom_source::RomSource;
use crate::widgets::{Over, Widgets, before_the_picture};

/// The lines on the ground, and those of the hand and the ends. No ghost's line has such a number.
const FLOOR: LineId = LineId(u64::MAX);
const MARKS: LineId = LineId(u64::MAX - 1);
/// The edges around what belongs to a puzzle.
const GIVEN: LineId = LineId(u64::MAX - 2);

const GREEN: [u8; 4] = [90, 255, 130, 255];
const ORANGE: [u8; 4] = [255, 170, 40, 255];
const RED: [u8; 4] = [255, 80, 70, 255];
const EDGE: [u8; 4] = [255, 140, 60, 255];
const WHITE: [u8; 4] = [255, 255, 255, 235];
/// Where a block of another game is missing: as on the map of the page from which the track has come.
const MISSING: [u8; 4] = [235, 110, 220, 255];
/// What nobody can move or take away.
const FIXED: [u8; 4] = [110, 190, 255, 255];
const CELL: [f32; 3] = [32.0, 8.0, 32.0];
/// Just above the ground, so that it is seen.
const ON_GROUND: f32 = 0.45;
/// An arrow is hit from so many points away, but never from farther than half a cell.
const NEAR: f32 = 22.0;
/// How high the buttons for a finger are.
const BUTTON: f32 = 34.0;
/// A mouse that has moved by no more than this rests.
const RESTS: f32 = 12.0;
/// How near and how far the camera goes.
const DISTANCE: (f32, f32) = (40.0, 1500.0);
/// With all of it in view the track fills so much of the room.
const FILLS: f32 = 0.92;
/// From so many radians above the horizon a finger may see all of it: from higher up the far blocks are larger, but slopes can't be seen any more.
const STEEPER: [f32; 4] = [OVERVIEW_PITCH, 0.8, 0.95, 1.1];
/// So long the camera needs for most of its way.
const GLIDE: f32 = 0.12;

/// What the stage was made of.
#[derive(PartialEq)]
pub struct Staged {
    layout: Layout,
    hand: Option<Block>,
    time: TimeOfDay,
}

/// What the place of the block in the hand depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeenFor {
    changes: u64,
    hand: Option<Hand>,
    over: Option<[i32; 2]>,
    row: u8,
}

/// What the lines over the track show.
#[derive(Clone, Default, PartialEq)]
pub struct Marks {
    /// The cells of the block in the hand, and in which colour.
    hand: Vec<[u8; 3]>,
    hand_color: [u8; 4],
    /// Those of the blocks that would go.
    goes: Vec<[u8; 3]>,
    chosen: Vec<[u8; 3]>,
    /// Where a block of another game is missing, and whether somebody looks at that place.
    gaps: Vec<([u8; 3], bool)>,
    /// The open ends: where, where to, and whether it is the chosen one.
    ends: Vec<([f32; 3], [i32; 2], bool)>,
}

fn corner(c: [u8; 3]) -> [f32; 3] {
    let v = c.map(f32::from);
    [v[0] * CELL[0] - 16.0, v[1] * CELL[1], v[2] * CELL[2] - 16.0]
}

/// The edges of a block's cells that are not between two of them, thick enough to be seen from afar.
fn outline(o: &mut LineOverlay, cells: &[[u8; 3]], color: [u8; 4]) {
    let has = |c: [i32; 3]| cells.iter().any(|x| x.map(i32::from) == c);
    for c in cells {
        let at = c.map(i32::from);
        let lo = corner(*c);
        // The four edges along each axis: one is seen if not all around it is the block's own.
        for axis in 0..3 {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            for (du, dv) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let side = |by: [i32; 2]| {
                    let mut n = at;
                    n[u] += by[0] * if du == 0 { -1 } else { 1 };
                    n[v] += by[1] * if dv == 0 { -1 } else { 1 };
                    has(n)
                };
                let (a, b, both) = (side([1, 0]), side([0, 1]), side([1, 1]));
                // An edge in the middle of a side, or inside.
                if (a != b) && !both || a && b && both {
                    continue;
                }
                let mut from = lo;
                from[u] += du as f32 * CELL[u];
                from[v] += dv as f32 * CELL[v];
                let mut to = from;
                to[axis] += CELL[axis];
                for grow in [0.0, 0.2, 0.4] {
                    let by = |p: [f32; 3]| {
                        let mut p = p;
                        p[u] += if du == 0 { -grow } else { grow };
                        p[v] += if dv == 0 { -grow } else { grow };
                        p
                    };
                    o.push(by(from), by(to), color);
                }
            }
        }
    }
}

/// Lines down to the ground from what stands above it.
fn legs(o: &mut LineOverlay, cells: &[[u8; 3]], [r, g, b, _]: [u8; 4]) {
    let Some(low) = cells.iter().map(|c| c[1]).min().filter(|y| *y > 0) else {
        return;
    };
    for c in cells.iter().filter(|c| c[1] == low) {
        let [x, y, z] = corner(*c);
        for (dx, dz) in [(0.0, 0.0), (32.0, 0.0), (0.0, 32.0), (32.0, 32.0)] {
            let p = [x + dx, ON_GROUND, z + dz];
            o.push(p, [p[0], y, p[2]], [r, g, b, 110]);
        }
        o.push(
            [x, ON_GROUND, z],
            [x + 32.0, ON_GROUND, z + 32.0],
            [r, g, b, 110],
        );
        o.push(
            [x + 32.0, ON_GROUND, z],
            [x, ON_GROUND, z + 32.0],
            [r, g, b, 110],
        );
    }
}

/// Where an arrow's tip is, from where the road ends.
fn arrow_size(is_chosen: bool) -> f32 {
    if is_chosen { 14.0 } else { 8.0 }
}

fn arrow(o: &mut LineOverlay, at: [f32; 3], to: [i32; 2], is_chosen: bool) {
    let long = arrow_size(is_chosen);
    let color = if is_chosen { GREEN } else { WHITE };
    let (dx, dz) = (to[0] as f32, to[1] as f32);
    let p = |ahead: f32, aside: f32| {
        [
            at[0] + dx * ahead - dz * aside,
            at[1] + 0.8,
            at[2] + dz * ahead + dx * aside,
        ]
    };
    let (tip, a, b) = (p(2.0 + long, 0.0), p(2.0, long * 0.7), p(2.0, -long * 0.7));
    let [r, g, blue, _] = color;
    o.fill([tip, a, b], [r, g, blue, 200]);
    // Seen from below a ramp as well.
    o.fill([tip, b, a], [r, g, blue, 200]);
    o.add_triangle(tip, a, b, [10, 30, 15, 255]);
}

impl Marks {
    fn lines(&self) -> LineOverlay {
        let mut o = LineOverlay::new();
        for (at, to, is_chosen) in &self.ends {
            arrow(&mut o, *at, *to, *is_chosen);
        }
        for (cell, is_chosen) in &self.gaps {
            let color = if *is_chosen { WHITE } else { MISSING };
            outline(&mut o, &[*cell], color);
            legs(&mut o, &[*cell], color);
        }
        outline(&mut o, &self.goes, ORANGE);
        outline(&mut o, &self.chosen, WHITE);
        outline(&mut o, &self.hand, self.hand_color);
        legs(&mut o, &self.hand, self.hand_color);
        o
    }
}

/// The grid on the ground. Its edge is no line like the others: nothing can be built beyond.
fn floor() -> LineOverlay {
    let mut o = LineOverlay::new();
    for grow in [0.0, 0.6, 1.2, 1.8] {
        let (lo, hi) = (-16.0 - grow, 624.0 + grow);
        let corners = [[lo, lo], [hi, lo], [hi, hi], [lo, hi], [lo, lo]];
        for pair in corners.windows(2) {
            let p = |[x, z]: [f32; 2]| [x, ON_GROUND, z];
            o.push(p(pair[0]), p(pair[1]), EDGE);
        }
    }
    for i in 1..20 {
        let at = i as f32 * CELL[0] - 16.0;
        let color = [255, 255, 255, if i % 5 == 0 { 120 } else { 45 }];
        o.push([at, ON_GROUND, -16.0], [at, ON_GROUND, 624.0], color);
        o.push([-16.0, ON_GROUND, at], [624.0, ON_GROUND, at], color);
    }
    o
}

/// The cells of a block, also of one that sticks out or can't stand there: those that are inside.
fn cells_of(kit: &BlockKit, env: Environment, b: Block) -> Vec<[u8; 3]> {
    if let Ok(all) = kit.rules().footprint(env, b) {
        return all;
    }
    let cat = &kit.library().catalog;
    let piece = cat.env(env).pieces.get(&b.id);
    let turned = piece.and_then(|p| cat.shape(p)?.rotate(b.turn));
    let all = turned.into_iter().flat_map(|t| t.occupied());
    let cell = |(dx, dy, dz, _): (i32, i32, i32, _)| {
        let [x, y, z] = b.cell.map(i32::from);
        let one = |v: i32| u8::try_from(v).ok().filter(|v| *v < 20);
        Some([one(x + dx)?, one(y + dy)?, one(z + dz)?])
    };
    all.filter_map(cell).collect()
}

/// The track with the block in the hand as its last one, placed for the picture. Which models are in the game doesn't matter for that.
fn placed(w: &Work, hand: Option<Block>, time: TimeOfDay) -> Result<Track, String> {
    let laps = w.track.laps_driven(&w.kit);
    let packed = w.without_the_moved().to_track(laps, false);
    let mut packed = packed.map_err(|e| e.to_string())?;
    packed.pieces.extend(hand.map(|b| PackedPiece {
        id: b.id,
        rotation: b.turn,
        cell: b.cell,
    }));
    packed.header.piece_count = packed.pieces.len() as u8;
    let table = packed
        .table("built", Some(time))
        .map_err(|e| e.to_string())?;
    let library = w.kit.library();
    let options = PlaceOptions::default();
    let placement = place(
        "built",
        &table,
        &library.catalog,
        &library.code,
        options,
        &|_| false,
    );
    Ok(Track {
        source: TrackSource::custom(CustomSource::PackedFile, w.env(), false),
        path: "built".into(),
        placement: placement.map_err(|e| e.to_string())?,
        table,
        start: None,
        medals: Medals::None,
    })
}

/// How much memory the original game has left for the track. Unlike [`placed`] this counts the simpler models that it loads as well.
pub(super) fn memory(w: &Work, rom: &RomSource) -> Option<GameMemory> {
    let packed = w.track.layout.to_track(w.track.laps_driven(&w.kit), false);
    let table = packed.ok()?.table("built", Some(TimeOfDay::Day)).ok()?;
    let library = w.kit.library();
    let left = rom.with_views(|_, vfs| {
        let size = |path: &str| {
            let mut known = w.sizes.borrow_mut();
            let read = || vfs.read_path(path).map_or(0, |b| b.len());
            *known.entry(path.to_owned()).or_insert_with(read)
        };
        let options = PlaceOptions::default();
        let exists = vfs_model_exists(vfs);
        let placement = place(
            "built",
            &table,
            &library.catalog,
            &library.code,
            options,
            &exists,
        );
        placement.ok().map(|p| p.game_memory(&size))
    });
    left.ok()?
}

impl Work {
    /// The start a little below the middle, looking along the road.
    pub fn first_view(&self) -> Orbit {
        let mut o = Orbit {
            pitch: 0.55,
            distance: 210.0,
            radius: 100.0,
            ..Orbit::default()
        };
        if let Some(e) = self.end {
            let (at, on) = (e.at(), e.onwards());
            let ahead = |i: usize, by: i32| at[i] + by as f32 * 24.0;
            o.target = [ahead(0, on[0]), at[1], ahead(2, on[1])];
            o.yaw = (-on[0] as f32).atan2(-on[1] as f32);
        } else {
            let view = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 400.0));
            self.frame(&mut o, view, &[view], false);
        }
        o
    }

    /// The box around the track, and the corners of every cell that it fills.
    pub fn extent(&self) -> Option<(scene::Bounds, Vec<[f32; 3]>)> {
        let t = placed(self, None, TimeOfDay::Day).ok()?;
        Some((scene::track_bounds(&t), scene::track_points(&t)))
    }

    /// All blocks in one of these parts of the view: in that where the farthest of them is largest.
    fn frame(&self, o: &mut Orbit, view: egui::Rect, parts: &[egui::Rect], by_finger: bool) {
        let Some((bounds, points)) = self.extent() else {
            return;
        };
        // How far a point (of the window) goes aside, one unit ahead of the eye (`Orbit::camera_for`).
        let least = view.width().min(view.height()).max(1.0);
        let point = (Orbit::default().fov_y * 0.5).tan() * 2.0 / least;
        let best_from = |pitch: f32| {
            let all = parts.iter().map(|r| {
                let r = r.scale_from_center(FILLS);
                let (from, to) = (r.min - view.center(), r.max - view.center());
                let part = Part {
                    left: -from.x * point,
                    right: to.x * point,
                    up: -from.y * point,
                    down: to.y * point,
                };
                let o = overview_in(bounds, &points, pitch, part);
                (o, least_height(&o, &points) / point)
            });
            all.max_by(|a, b| a.1.total_cmp(&b.1))
        };
        let from = if by_finger {
            &STEEPER[..]
        } else {
            &STEEPER[..1]
        };
        // As low as it can be: from there it looks as in the game.
        let mut best = None;
        for (all, high) in from.iter().filter_map(|p| best_from(*p)) {
            best = Some(all);
            if high >= crate::phone::FINGER {
                break;
            }
        }
        if let Some(all) = best {
            *o = Orbit {
                radius: 100.0,
                distance: all.distance.max(DISTANCE.0 * 3.0),
                ..all
            };
        }
    }

    /// All of it in what is free of the picture: `corner` has the buttons for the camera, and `below` is as high as what is at the lower edge.
    fn show_all(&mut self, view: egui::Rect, corner: egui::Rect, below: f32, by_finger: bool) {
        let mut all = view;
        all.max.y -= below;
        // Below the buttons, or beside them.
        let (mut under, mut beside) = (all, all);
        under.min.y = corner.bottom();
        beside.max.x = corner.left();
        // One that lies wholly to a side would show the track from there.
        let has_room = |r: &egui::Rect| r.scale_from_center(FILLS).contains(view.center());
        let parts: Vec<_> = [under, beside].into_iter().filter(has_room).collect();
        let parts = if parts.is_empty() {
            &[view][..]
        } else {
            &parts
        };
        let mut o = self.orbit;
        self.frame(&mut o, view, parts, by_finger);
        (self.orbit, self.turned, self.glides_to) = (o, None, None);
    }

    /// Straight down, and back again.
    pub fn look_down(&mut self) {
        let o = &mut self.orbit;
        match self.turned.take() {
            Some((yaw, pitch)) => (o.yaw, o.pitch) = (yaw, pitch),
            None => {
                self.turned = Some((o.yaw, o.pitch));
                let quarter = std::f32::consts::FRAC_PI_2;
                (o.yaw, o.pitch) = ((o.yaw / quarter).round() * quarter, 1.55);
            }
        }
    }

    /// On which block a test drive begins that is to begin here: the chosen one, else the one in the middle of the picture. And in which direction somebody
    /// looks at it, x and z.
    pub fn block_here(&self, aspect: f32) -> Option<(Block, [f32; 2])> {
        let camera = self.orbit.camera_for(aspect);
        let in_the_middle = || {
            let eye = Eye::new(&camera, aspect);
            let place = eye.block([0.0, 0.0], self.cells.as_ref()?)?;
            self.track.layout.get(place)
        };
        let moved = self.hand.and_then(|h| h.from);
        let block = self.chosen.or(moved).or_else(in_the_middle)?;
        let ahead = [0, 2].map(|i| camera.target[i] - camera.eye[i]);
        Some((block, ahead))
    }

    pub fn is_from_above(&self) -> bool {
        self.turned.is_some()
    }

    /// Turns, moves and zooms. Whether anything did, and whether it was turned.
    fn look(&mut self, ui: &egui::Ui, over: &Over, rect: egui::Rect) -> (bool, bool) {
        let size = rect.width().min(rect.height());
        let before = self.orbit;
        let mut keys = self.orbit.apply_keys(ui, &over.response);
        self.drove &= crate::keys::is_any_down(ui.ctx());
        if self.drove {
            (self.orbit, keys) = (before, Keys::default());
        }
        let by = |v: egui::Vec2| v != egui::Vec2::ZERO;
        let o = &mut self.orbit;
        if by(over.turn) {
            let p = Pointer {
                drag: over.turn,
                turning: true,
                ..Pointer::default()
            };
            o.apply(&p, 0.5, size);
            self.turned = None;
        }
        if by(over.pan) {
            o.pan(over.pan.x, over.pan.y, size);
        }
        if over.zoom != 0.0 {
            let aspect = rect.width() / rect.height();
            let before = o.distance;
            let at = over.zoom_at.map(|p| in_view(rect, p));
            let ground = at.and_then(|p| {
                let eye = Eye::new(&o.camera_for(aspect), aspect);
                eye.ground(p, o.target[1])
            });
            o.zoom(over.zoom);
            // In a small picture all of a large track is farther away than that.
            o.distance = o.distance.clamp(DISTANCE.0, DISTANCE.1.max(before));
            // What is under the pointer stays there.
            if let Some(p) = ground {
                let share = 1.0 - o.distance / before;
                for (i, v) in [(0, p[0]), (2, p[1])] {
                    o.target[i] += (v - o.target[i]) * share;
                }
            }
        }
        let any = by(over.turn) || by(over.pan) || over.zoom != 0.0;
        if any || keys.turned || keys.zoomed {
            keep_inside(o);
            self.glides_to = None;
            return (true, by(over.turn) || keys.turned);
        }
        (false, false)
    }

    /// Goes on with a glide. Whether there is one.
    fn glide(&mut self, dt: f32) -> bool {
        let Some(to) = self.glides_to else {
            return false;
        };
        let share = 1.0 - (-dt / GLIDE).exp();
        let mut left = 0.0f32;
        for (v, to) in self.orbit.target.iter_mut().zip(to) {
            *v += (to - *v) * share;
            left = left.max((to - *v).abs());
        }
        if left < 0.5 {
            self.orbit.target = to;
            self.glides_to = None;
        }
        true
    }

    /// The end that somebody points at, if it is another one than the chosen one.
    fn end_at(&self, rect: egui::Rect, c: &Camera, p: egui::Pos2) -> Option<End> {
        // Whoever moves a block may well want it right there.
        if self.hand.is_some_and(|h| h.from.is_some()) {
            return None;
        }
        let away = |e: &End| {
            let (at, on) = (e.at(), e.onwards());
            let ahead = |by: f32| {
                let place = [
                    at[0] + on[0] as f32 * by,
                    at[1] + 0.8,
                    at[2] + on[1] as f32 * by,
                ];
                project(rect, c, place)
            };
            let half_a_cell = ahead(0.0)?.distance(ahead(16.0)?);
            let away = ahead(2.0 + arrow_size(false) * 0.5)?.distance(p);
            (away < NEAR.min(half_a_cell)).then_some((away, *e))
        };
        // With a block in the hand the chosen one is where that goes. With none, a click on it takes one.
        let is_other = |e: &&End| self.hand.is_none() || Some(**e) != self.end;
        let near = self.ends.iter().filter(is_other).filter_map(away);
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, e)| e)
    }

    fn marks(&self) -> Marks {
        let env = self.env();
        let cells = |b: Block| cells_of(&self.kit, env, b);
        let mut m = Marks::default();
        if let Some(s) = &self.seen {
            m.hand = cells(s.block);
            m.hand_color = match &s.result {
                Ok((_, gone)) if gone.is_empty() => GREEN,
                Ok((_, gone)) => {
                    m.goes = gone.iter().flat_map(|b| cells(*b)).collect();
                    ORANGE
                }
                Err(_) => RED,
            };
        }
        // Also where the one stood that is being moved.
        let moved = self.hand.and_then(|h| h.from);
        m.chosen = self.chosen.or(moved).map(cells).unwrap_or_default();
        let at = self.gaps.chosen().map(|(_, o)| o.gap.cell);
        let gaps = self.gaps.open.iter().map(|o| o.gap.cell);
        m.gaps = gaps.map(|cell| (cell, Some(cell) == at)).collect();
        let snaps = self.seen.as_ref().is_some_and(|s| s.snaps);
        let all = self.ends.iter().map(|e| (*e, Some(*e) == self.end));
        // Where the block in the hand goes on, it is in the arrow's place.
        let shown = all.filter(|(_, is_chosen)| !(*is_chosen && snaps));
        m.ends = shown.map(|(e, c)| (e.at(), e.onwards(), c)).collect();
        m
    }
}

/// How high the ground of a block looks at the farthest of these places, one unit ahead of the eye.
fn least_height(o: &Orbit, points: &[[f32; 3]]) -> f32 {
    let eye = o.eye();
    let from = |p: &[f32; 3]| -> [f32; 3] { std::array::from_fn(|i| p[i] - eye[i]) };
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let ahead = from(&o.target).map(|v| v / o.distance);
    let high = points.iter().map(|p| {
        let d = from(p);
        CELL[2] * d[1].abs() / dot(d, d).sqrt() / dot(d, ahead).max(1.0)
    });
    high.fold(f32::MAX, f32::min)
}

/// The camera stays above the ground and near the grid.
fn keep_inside(o: &mut Orbit) {
    for i in [0, 2] {
        o.target[i] = o.target[i].clamp(-100.0, 720.0);
    }
    o.target[1] = o.target[1].min(200.0);
    keep_above_ground(o);
}

/// -1 to 1 from left to right and from top to bottom.
fn in_view(rect: egui::Rect, p: egui::Pos2) -> [f32; 2] {
    let d = p - rect.center();
    [2.0 * d.x / rect.width(), 2.0 * d.y / rect.height()]
}

impl TracksView {
    /// The picture, and what somebody does in it.
    pub(super) fn building_place(&mut self, ui: &mut egui::Ui, acts: Vec<Act>) {
        let size = ui.available_size().max(egui::vec2(32.0, 32.0));
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let studio = self.playback.studio.clone();
        let id = egui::Id::unique("builder_place");
        let over = Widgets::new(ui, &studio).building_place((id, rect), "The track to build");
        self.view_id = Some(id);
        self.aspect = rect.width() / rect.height();
        self.builder.now = over.now;
        let is_narrow = crate::viewers::on_a_phone(ui);
        // On its side a phone is as wide as a small window: what tells is how somebody has got here.
        let has_buttons = is_narrow || over.by_touch || crate::touch::is_used(ui.ctx());

        self.look_around(ui, &over, rect);
        // Where the hand is, before what it does.
        self.see_the_hand(&over, rect);
        let puts = acts.contains(&Act::Put);
        for act in acts {
            self.act(act);
        }
        self.click(&over, rect, puts);
        before_the_picture(ui, &studio);
        self.after_a_change(rect);
        self.see_the_hand(&over, rect);
        self.stage_the_track();
        self.screen.load(super::super::LOAD_BUDGET);
        if self.screen.picture.loading.is_some() && !self.screen.device_lost() {
            ui.ctx().request_repaint();
        }
        self.draw_the_place(ui, rect);
        self.tell_picture();
        self.say_over(ui, rect, has_buttons);
        // What they do is seen in the next frame.
        let corner = self.buttons_over(ui, rect, has_buttons);
        super::super::drive::tell_picture_place(ui, rect, true);
        let is_split = crate::phone::held(ui.ctx()) != crate::phone::Held::No
            && !self.is_one_row(ui.ctx(), rect.width() - 16.0);
        if let Some(w) = self.builder.work.as_mut()
            && std::mem::take(&mut w.shows_all)
        {
            let by_finger = has_buttons || crate::phone::is_for_fingers(ui.ctx());
            // With nothing in the hand they are there as soon as a block is chosen, and a line until then.
            let is_lying = crate::phone::held(ui.ctx()) == crate::phone::Held::Lying;
            let rows = if is_split || w.hand.is_some() && has_buttons && !is_lying {
                2.0
            } else {
                1.0
            };
            let row = crate::phone::at_least(ui, BUTTON);
            let below = 8.0 + rows * (row + ui.spacing().item_spacing.y);
            w.show_all(rect, corner, below, by_finger);
            self.screen.render_needed = true;
            ui.ctx().request_repaint();
        }
        focus_ring(ui, rect, &over.response);
    }

    fn look_around(&mut self, ui: &egui::Ui, over: &Over, rect: egui::Rect) {
        let Some(w) = &mut self.builder.work else {
            return;
        };
        let (looks, turns) = w.look(ui, over, rect);
        self.builder.learnt.look |= turns;
        let glides = w.glide(over.dt);
        if glides {
            ui.ctx().request_repaint();
        }
        self.screen.render_needed |= looks || glides;
    }

    /// Where the block in the hand stands now.
    fn see_the_hand(&mut self, over: &Over, rect: egui::Rect) {
        let aspect = rect.width() / rect.height();
        let Some(w) = &mut self.builder.work else {
            return;
        };
        let camera = w.orbit.camera_for(aspect);
        let eye = Eye::new(&camera, aspect);
        let hand = w.hand.map(|h| Hand {
            is_free: h.is_free || over.shift,
            is_loose: over.shift,
            ..h
        });
        // Whoever points at another arrow chooses that.
        let on_arrow = over.pointer.and_then(|p| w.end_at(rect, &camera, p));
        w.pointer = over.pointer;
        let moved = |at: egui::Pos2| over.pointer.is_none_or(|p| p.distance(at) > RESTS);
        if w.rests_at.is_some_and(moved) {
            (w.rests_at, w.goes_round) = (None, false);
        }
        let is_free = hand.is_some_and(|h| h.is_free);
        match (over.pointer, over.by_touch) {
            // Raised or turned by a key: it stays where it is.
            (Some(_), _) if w.rests_at.is_some() && is_free && w.over.is_some() => {}
            (Some(_), _) if w.rests_at.is_some() && !is_free => w.over = None,
            (Some(p), by_touch) => {
                let is_held = !by_touch && hand.is_some_and(|h| h.from.is_some());
                let [x, z] = if is_held { w.held_at } else { [0, 0] };
                let column = eye.column(in_view(rect, p), w.row);
                w.over = column.map(|c| [c[0] + x, c[1] + z]).or(w.over);
            }
            (None, false) if hand.is_some_and(|h| !h.is_free && !is_lost(w, h.id)) => {
                w.over = None;
            }
            _ => {}
        }
        let hand = hand.filter(|_| on_arrow.is_none());
        let new = SeenFor {
            changes: w.changes,
            hand,
            over: w.over,
            row: w.row,
        };
        if w.seen_for.replace(new) == Some(new) {
            return;
        }
        // One of one's own that is in the hand the track does not have yet.
        let new = hand.and_then(|h| w.carried(h.own?));
        let new = new.filter(|own| w.track.layout.carried(own.key()).is_none());
        let with_it = new.map(|own| {
            let mut l = w.track.layout.clone();
            l.carry(own);
            l
        });
        w.seen = hand.and_then(|h| {
            hand::see(
                (&w.kit, w.puzzle()),
                with_it.as_ref().unwrap_or(&w.track.layout),
                &h,
                w.end.as_ref(),
                &w.offers,
                w.over,
                w.row,
            )
        });
    }

    fn click(&mut self, over: &Over, rect: egui::Rect, puts: bool) {
        let aspect = rect.width() / rect.height();
        let Some(w) = &mut self.builder.work else {
            return;
        };
        // The second half of a double click is none of its own, also not once the hand is empty.
        if over.now - w.put_at < PAUSE {
            return;
        }
        if let Some(p) = over.clicked {
            let camera = w.orbit.camera_for(aspect);
            if let Some(e) = w.end_at(rect, &camera, p) {
                w.choose_end(Some(e));
                (w.over, w.chosen) = (None, None);
                self.screen.render_needed = true;
                return;
            }
            let eye = Eye::new(&camera, aspect);
            if w.hand.is_none() {
                let at = in_view(rect, p);
                let place = w.cells.as_ref().and_then(|c| match over.by_touch {
                    true => eye.block_for_a_finger(at, c),
                    false => eye.block(at, c),
                });
                let found = place.and_then(|i| w.track.layout.get(i));
                match found {
                    // It can be driven from, and nothing else.
                    Some(b) if w.is_given(b) => {
                        (w.chosen, w.said) = (found, Some(words::GIVEN.to_owned()));
                    }
                    // Once more on the same one: it comes along.
                    Some(b) if w.chosen == Some(b) => {
                        let column = eye.column(in_view(rect, p), b.cell[1]);
                        w.pick_up(b, column.filter(|_| !over.by_touch));
                    }
                    _ => {
                        w.chosen = found;
                        w.said.take_if(|s| *s == words::GIVEN);
                    }
                }
                self.screen.render_needed = true;
                return;
            }
            if over.by_touch {
                // A finger only says where. The button puts it there.
                w.over = eye.column(in_view(rect, p), w.row).or(w.over);
                w.goes_round = false;
                self.screen.render_needed = true;
                return;
            }
        }
        if over.clicked.is_some() || puts {
            let rests_at = over
                .pointer
                .filter(|_| w.seen.as_ref().is_some_and(|s| s.snaps));
            w.rests_at = rests_at;
            self.put_it_down();
        }
    }

    pub(super) fn put_it_down(&mut self) {
        let now = self.builder.now;
        let Some(w) = &mut self.builder.work else {
            return;
        };
        if let (None, Some(b)) = (w.hand, w.chosen) {
            return w.pick_up(b, None);
        }
        let Some(Seen {
            block,
            snaps,
            result: Ok(_),
        }) = w.seen
        else {
            if w.seen.is_some() {
                self.cue(Cue::NotPossible);
            }
            return;
        };
        if let Some(old) = w.hand.and_then(|h| h.from) {
            if block != old {
                self.playback.studio.send(BuildMove {
                    cell: Some(block.cell.map(i32::from)),
                    rotation: Some(block.turn.into()),
                    replace: true,
                    ..BuildMove::of(BlockAt::of(w.env(), old))
                });
                w.does = Some(Cue::Place);
                w.left_from = Some(old);
            }
            // The next click picks it up again.
            (w.hand, w.seen, w.chosen, w.put_at) = (None, None, Some(block), now);
            self.builder.learnt.put = true;
            self.screen.render_needed = true;
            return;
        }
        let mut new = NewBlock::of(w.env(), block);
        let own = block.own.and_then(|key| w.carried(key));
        new.own = own.map(OwnRef::This);
        self.playback.studio.send(BuildPlace {
            replace: true,
            ..BuildPlace::of(vec![new])
        });
        (w.put, w.put_at) = (Some((block, snaps)), now);
        w.does = Some(Cue::Place);
        if let Some(h) = w.hand {
            w.has_put(block, h);
        }
        self.builder.learnt.put = true;
        self.builder.shows.goes_on();
    }

    /// The track may be another one now: the hand goes on, and the camera with it.
    fn after_a_change(&mut self, rect: egui::Rect) {
        self.follow_the_builder();
        let follows = !self.builder.stands_still;
        let Some(w) = &mut self.builder.work else {
            return;
        };
        let went_on = std::mem::take(&mut w.went_on);
        let Some(e) = w.end.filter(|_| follows && went_on) else {
            return;
        };
        let aspect = rect.width() / rect.height();
        let eye = Eye::new(&w.orbit.camera_for(aspect), aspect);
        let (at, on) = (e.at(), e.onwards());
        let ahead = [
            at[0] + on[0] as f32 * 48.0,
            at[1],
            at[2] + on[1] as f32 * 48.0,
        ];
        let is_seen = |p: [f32; 3]| {
            let seen = eye.see(p);
            seen.is_some_and(|[x, y]| x.abs() < 0.85 && (-0.85..0.7).contains(&y))
        };
        if !(is_seen(at) && is_seen(ahead)) {
            w.glides_to = Some(ahead);
        }
    }

    /// Makes the picture anew if the track or the hand is another one.
    fn stage_the_track(&mut self) {
        let (DataState::Ready(data), Some(w)) = (&self.state, &mut self.builder.work) else {
            return;
        };
        if let Some(rom) = self
            .rom
            .as_ref()
            .filter(|_| w.memory_of.as_ref() != Some(&w.track.layout))
        {
            w.memory = memory(w, rom);
            w.memory_of = Some(w.track.layout.clone());
        }
        let number = w.number;
        let time = {
            let s = self.playback.studio.read();
            let record = s.building.record(number);
            record.map_or(TimeOfDay::Day, |r| r.time_of_day())
        };
        let hand = w.seen.as_ref().filter(|s| s.result.is_ok());
        let new = Staged {
            layout: w.without_the_moved(),
            hand: hand.map(|s| s.block),
            time,
        };
        if w.staged.as_ref() == Some(&new) {
            return;
        }
        let beside = w.staged.is_some();
        // Should the block in the hand spoil it, the track is shown without.
        let with_hand = placed(w, new.hand, time).map(|t| (t, new.hand.is_some()));
        let made = with_hand.or_else(|_| placed(w, None, time).map(|t| (t, false)));
        // Where the block in the hand can't stand it is not shown, but it will be needed again at once.
        let shown = self.screen.picture.stage();
        let waits = shown.filter(|_| new.hand.is_none() && w.hand.is_some());
        let waits = waits.map(Stage::held_specs).unwrap_or_default();
        let made = made.and_then(|(track, has_hand)| {
            let scene = data.library.scene(w.env(), time);
            let scene = scene.map_err(|e| e.to_string())?;
            let code = &data.library.catalog.code;
            let mut plan = scene::plan(&track, &scene, code, &data.no_cull);
            for s in waits {
                if !plan.specs.contains(&s) {
                    plan.specs.push(s);
                }
            }
            let mut stage = Stage::new(plan, time);
            let last = track.table.pieces.len().saturating_sub(1);
            let mut all = track.placement.pieces.iter();
            stage.held = all.position(|p| p.file_index == last).filter(|_| has_hand);
            Ok::<_, String>((stage, track))
        });
        let on_it = |hand| Hills::with(&new.layout, hand, &|key| w.carried(key));
        let made = made.map(|(stage, track)| {
            let hand = new.hand.filter(|_| stage.held.is_some());
            (stage, track, on_it(hand))
        });
        w.staged = Some(new);
        match made {
            Ok((mut stage, track, hills)) => {
                self.dress(&mut stage, &track, &hills);
                self.open_error = None;
                self.screen.start(stage, beside);
            }
            Err(e) => self.open_error = Some(e),
        }
    }

    fn draw_the_place(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(w) = &mut self.builder.work else {
            return;
        };
        let camera = w.orbit.camera_for(rect.width() / rect.height());
        let given = w.puzzle().map(|p| &p.given);
        if let Some(given) =
            given.filter(|_| !(w.has_edges && self.screen.picture.lines.holds(GIVEN)))
        {
            let all = given.iter().flat_map(|b| cells_of(&w.kit, w.env(), *b));
            let mut edges = LineOverlay::new();
            outline(&mut edges, &all.collect::<Vec<_>>(), FIXED);
            self.screen.put_line(GIVEN, &edges);
            w.has_edges = true;
            self.screen.render_needed = true;
        }
        let marks = w.marks();
        if w.marks.as_ref() != Some(&marks) {
            if !self.screen.picture.lines.holds(FLOOR) {
                self.screen.put_line(FLOOR, &floor());
            }
            self.screen.put_line(MARKS, &marks.lines());
            w.marks = Some(marks);
            self.screen.render_needed = true;
        }
        let line = |id, through| LineDraw { id, through };
        let edges = w.solves.is_some().then(|| line(GIVEN, false));
        let lines = [line(FLOOR, false)].into_iter().chain(edges);
        let lines: Vec<LineDraw> = lines.chain([line(MARKS, true)]).collect();
        let frame = Frame {
            camera,
            origin: camera.eye,
            lines: &lines,
            ..Frame::default()
        };
        self.screen.show(ui, rect, &frame, |_| None);
    }

    /// The buttons over the picture: what the camera does, and on a phone what the keys do. Where those for the camera are.
    fn buttons_over(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        has_buttons: bool,
    ) -> egui::Rect {
        let studio = self.playback.studio.clone();
        let Some(w) = &self.builder.work else {
            return egui::Rect::from_min_size(rect.right_top(), egui::Vec2::ZERO);
        };
        let mut acts = Vec::new();
        let mut follows = !self.builder.stands_still;
        let mut only_used = self.builder.shows.only_used;
        let (is_from_above, has_ends) = (w.is_from_above(), w.ends.len() > 1);
        let (moves, solves) = (w.moved().is_some(), w.solves.is_some());
        let place = rect.shrink(8.0);
        // One row, in which the words are in the middle of their buttons.
        let row = egui::vec2(place.width(), ui.spacing().interact_size.y);
        let row = egui::Rect::from_min_size(place.min, row);
        let right = egui::Layout::right_to_left(egui::Align::Center);
        let above = egui::UiBuilder::new().max_rect(row).layout(right);
        let corner = ui.scope_builder(above, |ui| {
            let mut w = Widgets::new(ui, &studio);
            w.menu("View", "What the camera does", |w| {
                let text = if is_from_above {
                    "Back from above"
                } else {
                    "From above"
                };
                if w.button_here(egui::Button::new(text), "T") {
                    acts.push(Act::FromAbove);
                }
                if w.button_here(egui::Button::new("Show all of it"), "F") {
                    acts.push(Act::ShowAll);
                }
                w.checkbox_here(
                    &mut follows,
                    "Follow the road",
                    "The camera goes on when the next open end is out of sight",
                );
                if !solves {
                    w.checkbox_here(
                        &mut only_used,
                        "Only blocks in use",
                        "All blocks shows only those that are on the track",
                    );
                }
            });
            // What is being moved goes on from no end.
            w.enabled = !moves;
            if has_ends && w.button_here(egui::Button::new("Next end"), "N: the next arrow") {
                acts.push(Act::NextEnd);
            }
            ui.min_rect()
        });
        self.builder.stands_still = !follows;
        self.builder.shows.only_used = only_used;

        let below = egui::Layout::bottom_up(egui::Align::Min);
        let below = egui::UiBuilder::new().max_rect(place).layout(below);
        ui.scope_builder(below, |ui| {
            ui.spacing_mut().interact_size.y = crate::phone::at_least(ui, BUTTON);
            if self.is_one_row(ui.ctx(), place.width()) {
                // One row, or nothing would be left of the block that somebody puts down.
                ui.spacing_mut().button_padding.x = 4.0;
                ui.horizontal(|ui| {
                    for is_first in [true, false] {
                        self.hand_buttons(ui, &studio, (has_buttons, is_first, true), &mut acts);
                    }
                });
                return;
            }
            // What puts it down is nearest to the thumb, and what turns it above.
            for is_first in [true, false] {
                ui.horizontal(|ui| {
                    self.hand_buttons(ui, &studio, (has_buttons, is_first, false), &mut acts)
                });
            }
        });
        let puts = acts.contains(&Act::Put);
        for act in acts {
            self.act(act);
        }
        if puts && self.can_put_now() {
            self.put_it_down();
        }
        corner.inner
    }

    /// Whether all buttons of the hand, or of a chosen block, are beside each other: on a phone on its side, unless its picture is too narrow for that.
    /// `wide`: the room for them.
    fn is_one_row(&self, ctx: &egui::Context, wide: f32) -> bool {
        /// So wide the four of a chosen block are, and all five of one's own.
        const ALL: [f32; 2] = [330.0, 490.0];
        let work = self.builder.work.as_ref();
        let has_hand = work.is_some_and(|w| w.hand.is_some());
        let has_more = work.is_some_and(|w| !Self::others_of_its_kind(w).is_empty());
        let is_lying = crate::phone::held(ctx) == crate::phone::Held::Lying;
        is_lying && (has_hand || wide >= ALL[usize::from(has_more)])
    }

    fn can_put_now(&self) -> bool {
        let now = self.builder.now;
        let w = self.builder.work.as_ref();
        w.is_some_and(|w| now - w.put_at >= PAUSE)
    }

    fn hand_buttons(
        &self,
        ui: &mut egui::Ui,
        studio: &tmds_session::Studio,
        (has_buttons, is_first, is_one_row): (bool, bool, bool),
        acts: &mut Vec<Act>,
    ) {
        let Some(work) = &self.builder.work else {
            return;
        };
        let mut w = Widgets::new(ui, studio);
        // On a phone there are two rows of them, or one with all.
        let is_split = crate::phone::held(w.ui.ctx()) != crate::phone::Held::No && !is_one_row;
        let least = egui::vec2(crate::phone::at_least(w.ui, 0.0), 0.0);
        let from_here = |w: &mut Widgets<'_>, acts: &mut Vec<Act>| {
            let button = egui::Button::new("Drive from here");
            let hover = "Shift+Enter. Puts the car down on it, without a countdown; nothing counts";
            let can = work.chosen.is_some() && work.has_start();
            if can && w.button_here(button, hover) {
                acts.push(Act::FromHere);
            }
        };
        if work.hand.is_none() && !is_first {
            let others = Self::others_of_its_kind(work).len();
            let all = egui::Button::new("Everywhere on this track");
            let hover = format!(
                "Puts it in place of the other {} of this kind as well. One undo takes it back",
                words::blocks(others)
            );
            if others > 0 && w.button_here(all, &hover) {
                acts.push(Act::Everywhere);
            }
            if is_split {
                from_here(&mut w, acts);
            }
            return;
        }
        if work.hand.is_none() {
            let can = is_first && work.chosen.is_some();
            let is_own = can && !work.chosen.is_some_and(|b| work.is_given(b));
            let move_it = egui::Button::new("Move").min_size(least);
            if is_own && w.button_here(move_it, "Or click on it once more") {
                acts.push(Act::PickUp);
            }
            if is_own && w.button_here(egui::Button::new("Remove"), "Del") {
                acts.push(Act::TakeAway);
            }
            // A puzzle is solved with its own blocks.
            if let Some(b) = work.chosen.filter(|_| is_own && work.solves.is_none()) {
                let of = tmds_core::blocks::BlockName {
                    environment: work.env(),
                    id: b.id,
                };
                let why = cannot_change(&work.kit.library().catalog, of);
                w.enabled = why.is_none();
                let hover = why.unwrap_or(
                    "Into the block editor, for a hill or a jump. Back puts it here, and nowhere else",
                );
                if w.button_here(egui::Button::new("Change this block"), hover) {
                    acts.push(Act::Change);
                }
                w.enabled = true;
            }
            if can && !is_split {
                from_here(&mut w, acts);
            }
            return;
        }
        if !has_buttons {
            return;
        }
        let small = egui::vec2(
            crate::phone::at_least(w.ui, 0.0),
            crate::phone::at_least(w.ui, BUTTON),
        );
        if !is_first {
            for (text, act) in [
                ("Turn", Act::Turn { back: false }),
                ("Higher", Act::Height(1)),
                ("Lower", Act::Height(-1)),
            ] {
                if w.button_here(egui::Button::new(text).min_size(small), "") {
                    acts.push(act);
                }
            }
            return;
        }
        let gone = work.seen.as_ref().and_then(|s| s.result.as_ref().ok());
        w.enabled = gone.is_some();
        let text = words::put_it(gone.map_or(0, |(_, gone)| gone.len()));
        let color = egui::Color32::from_rgb(28, 120, 66);
        let put = egui::Button::new(egui::RichText::new(text).strong())
            .min_size(small)
            .fill(color);
        if w.button_here(put, "") {
            acts.push(Act::Put);
        }
        w.enabled = true;
        let back = egui::Button::new("Put back").min_size(small);
        if w.button_here(back, "Nothing in the hand") {
            acts.push(Act::Nothing);
        }
    }

    /// The sign beside the hand, why it can't be there, and the hints.
    fn say_over(&mut self, ui: &egui::Ui, rect: egui::Rect, has_buttons: bool) {
        let Some(w) = &self.builder.work else { return };
        let p = ui.painter().with_clip_rect(rect);
        let camera = w.orbit.camera_for(rect.width() / rect.height());
        if let Some((at, text)) = w.left_at
            && let Some(at) = project(rect, &camera, at)
        {
            left_here(&p, rect, at, text);
        }
        if let Some((_, open)) = w.gaps.chosen() {
            let [x, y, z] = open.gap.cell.map(f32::from);
            let above = [x * CELL[0], (y + 1.0) * CELL[1] + 4.0, z * CELL[2]];
            if let Some(at) = project(rect, &camera, above).filter(|at| rect.contains(*at)) {
                pill(
                    &p,
                    at,
                    &format!("Missing: {}", open.gap.kind.word()),
                    rect.width(),
                );
            }
        }
        if let Some(s) = &w.seen {
            sign(&p, rect, &camera, w, s);
        }
        let mut hints = self.builder.learnt.hints();
        if w.hand.is_none() {
            hints = vec![match (has_buttons, w.solves.is_some()) {
                (true, false) => "Tap a block that stands there to move it or take it away",
                (true, true) => "Tap a block of yours to move it or take it away",
                (false, false) => "Click on a block: move it, or take it away",
                (false, true) => "Click on a block of yours: move it, or take it away",
            }];
        }
        if w.hand.is_some_and(|h| h.from.is_some()) {
            // Every time: it is not clear that nothing is lost.
            hints = vec![
                "Click: put it here",
                "R: turn",
                "Esc: leave it where it was",
            ];
        }
        // The buttons of a chosen block are there, and say more.
        let is_helped = w.chosen.is_some() || has_buttons && w.hand.is_some();
        if !is_helped && !hints.is_empty() {
            let at = rect.center_bottom() - egui::vec2(0.0, 10.0);
            pill(&p, at, &hints.join("     "), rect.width() - 24.0);
        }
        if let Some(l) = &self.screen.picture.loading
            && self.screen.picture.shown.is_none()
        {
            let text = format!("Building the track… {} of {}", l.next, l.plan.specs.len());
            p.text(
                rect.left_top() + egui::vec2(10.0, 10.0),
                egui::Align2::LEFT_TOP,
                text,
                egui::TextStyle::Body.resolve(ui.style()),
                egui::Color32::WHITE,
            );
        }
        if let Some(e) = &self.open_error {
            let text = format!("This track cannot be shown: {e}");
            pill(&p, rect.center(), &text, rect.width() - 24.0);
        }
    }
}

/// Whether a block that is in the hand goes on from no end: it stays where it was.
fn is_lost(w: &Work, id: u8) -> bool {
    w.offers.iter().all(|o| o.id != id)
}

/// Where the car left the road in the last test drive, or could not go on.
fn left_here(p: &egui::Painter, rect: egui::Rect, at: egui::Pos2, text: &str) {
    if !rect.contains(at) {
        return;
    }
    let color = egui::Color32::from_rgb(255, 196, 80);
    let dark = egui::Stroke::new(2.0, egui::Color32::from_gray(15));
    // Below it: above is the sign of the block in the hand, which often goes on right there.
    let below = at + egui::vec2(0.0, 22.0);
    p.line_segment([at, below], egui::Stroke::new(3.0, color));
    p.circle(at, 5.0, color, dark);
    pill(p, below + egui::vec2(0.0, 24.0), text, rect.width());
}

/// A text on a dark ground, with its lower middle there.
fn pill(p: &egui::Painter, at: egui::Pos2, text: &str, wide: f32) {
    let font = egui::FontId::proportional(13.0);
    let text = p.layout(text.to_owned(), font, egui::Color32::WHITE, wide - 20.0);
    let size = text.size() + egui::vec2(20.0, 10.0);
    let place = egui::Align2::CENTER_BOTTOM.anchor_size(at, size);
    p.rect_filled(place, 7.0, egui::Color32::from_black_alpha(190));
    p.galley(
        place.min + egui::vec2(10.0, 5.0),
        text,
        egui::Color32::WHITE,
    );
}

/// A sign as well as a colour: a tick, a number, or a cross with the reason.
fn sign(p: &egui::Painter, rect: egui::Rect, c: &Camera, w: &Work, s: &Seen) {
    let cells = cells_of(&w.kit, w.env(), s.block);
    let Some(top) = cells.iter().map(|c| c[1]).max() else {
        return;
    };
    let n = cells.len() as f32;
    let mid = |i: usize| cells.iter().map(|c| f32::from(c[i]) * CELL[i]).sum::<f32>() / n;
    let above = [mid(0), (f32::from(top) + 1.0) * CELL[1] + 6.0, mid(2)];
    // Of a large one perhaps only a corner can be seen, under the pointer. Where nothing of it is seen, there is nothing to say.
    let itself = [mid(0), f32::from(top) * CELL[1], mid(2)];
    let seen_at = project(rect, c, above).or_else(|| project(rect, c, itself));
    let Some(at) = seen_at.or(w.pointer) else {
        return;
    };
    // In a very small picture there is only its middle.
    let room = rect.shrink(26.0_f32.min(rect.width().min(rect.height()) / 2.0));
    let at = room.clamp(at);
    let ([r, g, b, _], is_there) = match &s.result {
        Ok((_, gone)) if gone.is_empty() => (GREEN, true),
        Ok(_) => (ORANGE, true),
        Err(_) => (RED, false),
    };
    let color = egui::Color32::from_rgb(r, g, b);
    let ink = egui::Stroke::new(3.0, egui::Color32::from_gray(15));
    p.circle(
        at,
        13.0,
        color,
        egui::Stroke::new(1.5, egui::Color32::from_gray(15)),
    );
    let line = |points: &[(f32, f32)]| {
        let points = points.iter().map(|(x, y)| at + egui::vec2(*x, *y));
        p.add(egui::Shape::line(points.collect(), ink));
    };
    match &s.result {
        Ok((_, gone)) if gone.is_empty() => line(&[(-6.0, 0.0), (-1.5, 5.0), (6.5, -5.0)]),
        Ok((_, gone)) => {
            let font = egui::FontId::proportional(16.0);
            let middle = egui::Align2::CENTER_CENTER;
            p.text(at, middle, gone.len().to_string(), font, ink.color);
        }
        Err(_) => {
            line(&[(-5.0, -5.0), (5.0, 5.0)]);
            line(&[(-5.0, 5.0), (5.0, -5.0)]);
        }
    }
    let text = match &s.result {
        Ok((_, gone)) if gone.is_empty() => return,
        Ok((_, gone)) => words::replaces(gone.len()),
        Err(e) => words::cannot(e),
    };
    debug_assert!(is_there == s.result.is_ok());
    let wide = rect.width().min(320.0);
    // Not `clamp`: in a narrow picture both sides are one, but for the rounding.
    let x = at.x.min(rect.right() - wide / 2.0);
    let x = x.max(rect.left() + wide / 2.0);
    let below = (at.y - 18.0).max(rect.top() + 60.0);
    pill(p, egui::pos2(x, below), &text, wide);
}
