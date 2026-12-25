//! The tries of trainings in the picture (`docs/studio/crowds.md`): where each of them is in this frame, which are near enough to be whole cars, and the
//! ways they drive.

use eframe::egui;
use tmds_core::pieces::Environment;
use tmds_render::{CrowdPlace, StrandLook, StrandPoint};
use tmds_session::{Audience, CarPlace, Crowd, Through, TryWay};

use super::TracksView;
use super::garage::{Alike, Car, NEAREST};
use super::ghost_lines::FAINT;
use super::held_strands::BundleDraw;

/// How much of the paint gives way to a colour, of 255.
const TINT: u8 = 215;
/// How thick a try's line is on the screen, in points.
const THICK: f32 = 1.4;
/// So many lines are as strong as somebody has chosen; with more of them each gets weaker, so that one sees where many have driven.
const STRONG: f32 = 120.0;
/// The weakest of them can still be seen by itself.
const WEAKEST: f32 = 0.07;
/// Points of lines that go to the graphics card in one frame: about a millisecond.
const POINTS: usize = 60_000;

/// A try in this frame.
struct Seen<'a> {
    /// How far it is from the eye, squared.
    far: f32,
    skin: u8,
    tint: [u8; 4],
    way: &'a TryWay,
    at: CarPlace,
}

fn skin_of(c: &Crowd) -> u8 {
    c.pack.common().about.skin.unwrap_or(0)
}

impl TracksView {
    /// The tries of this frame: the nearest ones as whole cars, as many as `ghosts` cars leave room for, and all others together. None of them is left out.
    /// Beside somebody who drives there are none.
    pub(super) fn tries_in_view(&self, eye: [f32; 3], ghosts: usize) -> (Vec<Car>, Vec<Alike>) {
        let s = self.playback.state();
        let Some(rig) = self.rig().filter(|_| !s.drive.is_on()) else {
            return Default::default();
        };
        let ticks = s.stage.transport.moment();
        let mut all: Vec<Seen<'_>> = Vec::new();
        for c in s.crowds() {
            let skin = skin_of(c);
            all.extend(c.ways().map(|(i, way)| {
                let at = way.place(ticks);
                let tint = c.colour(i).map_or([0; 4], |[r, g, b]| [r, g, b, TINT]);
                Seen {
                    far: (0..3).map(|k| (at.position[k] - eye[k]).powi(2)).sum(),
                    skin,
                    tint,
                    way,
                    at,
                }
            }));
        }
        let room = NEAREST.saturating_sub(ghosts).min(all.len());
        if room > 0 && room < all.len() {
            all.select_nth_unstable_by(room, |a, b| a.far.total_cmp(&b.far));
        }
        let (near, many) = all.split_at(room);
        let whole = |t: &Seen<'_>| {
            Some(Car {
                skin: t.skin,
                parts: t.way.car(ticks, rig)?,
                shadow: true,
                lamps: None,
                solid: 100,
                tint: t.tint,
            })
        };
        let near = near.iter().filter_map(whole).collect();
        let mut groups: Vec<Alike> = Vec::new();
        for t in many {
            let [r, g, b, share] = t.tint;
            let place = CrowdPlace::new(&t.at.rotation, t.at.position).tinted([r, g, b], share);
            match groups.iter_mut().find(|g| g.is_of(t.skin)) {
                Some(g) => g.places.push(place),
                None => groups.push(Alike::new(t.skin, place)),
            }
        }
        (near, groups)
    }

    /// The paints of the crowds' cars, and how many cars there will be.
    pub(super) fn tries_to_come(&self) -> (Vec<u8>, usize) {
        let s = self.playback.state();
        let mut skins = Vec::new();
        let mut cars = 0;
        for c in s.crowds().iter().filter(|c| c.on) {
            if !skins.contains(&skin_of(c)) {
                skins.push(skin_of(c));
            }
            let count = c.count();
            cars += count.shown + count.coming;
        }
        (skins, cars)
    }

    /// Loads one more thing for the cars of the ghosts and the crowds that are on. Whether there was one.
    pub(super) fn load_cars_of(&mut self, env: Environment, skins: &[u8]) -> bool {
        let detailed = self.playback.detailed;
        let own = skins.iter().copied();
        if self.screen.load_car(env, detailed, own.clone()) {
            return true;
        }
        // Those that are drawn together are always the simple ones.
        let ghosts = {
            let s = self.playback.state();
            let shown = s.race.iter().flat_map(|r| r.shown(&s.doc));
            shown.count()
        };
        let is_crowd = ghosts + self.tries_to_come().1 > NEAREST;
        is_crowd && self.screen.load_car(env, false, own)
    }

    /// The ways of the tries for this frame. New ones go to the graphics card, some in each frame; in a video all of them at once. Which part of them is seen, and
    /// what becomes of them behind something, is as for the lines of ghosts.
    pub(super) fn tries_lines(&mut self, ctx: &egui::Context) -> Vec<BundleDraw> {
        let s = self.playback.state();
        let held = &mut self.screen.picture.strands;
        let is_seen = |c: &&Crowd| c.on && c.look().lines;
        held.keep(
            |n| s.crowds().iter().any(|c| c.number == n),
            |n| {
                let mut all = s.crowds().iter().filter(is_seen);
                all.find(|c| c.number == n).map(Crowd::changes)
            },
        );
        let Some(gpu) = &self.screen.gpu else {
            return Vec::new();
        };
        let mut renderer = gpu.shared.renderer.borrow_mut();
        // Nothing is even made ready for one that had no room on the graphics card.
        let numbers = s.crowds().iter().map(|c| c.number);
        let failed: Vec<u32> = numbers.filter(|n| held.has_failed(*n)).collect();
        let all = s.crowds().iter().filter(is_seen);
        let all = all.filter(|c| !failed.contains(&c.number));
        let mut out = Vec::new();
        let mut room = match self.audience {
            Audience::Film => usize::MAX,
            _ => POINTS,
        };
        for c in all.filter(|_| !s.drive.is_on()) {
            let colour = |i: u32| {
                let [r, g, b] = c.colour(i).unwrap_or([225; 3]);
                [r, g, b, if c.shows(i) { 255 } else { 0 }]
            };
            let mut new = Vec::new();
            for (i, way) in c.ways().filter(|(i, _)| !held.holds(c.number, *i)) {
                if room == 0 {
                    ctx.request_repaint();
                    self.screen.render_needed = true;
                    break;
                }
                let point = |(at, step)| StrandPoint { at, step };
                let points: Vec<StrandPoint> = way.line().map(point).collect();
                room = room.saturating_sub(points.len());
                new.push((i, points));
            }
            if !held.is_painted(c.number, c.changes()) {
                held.paint(&renderer, c.number, c.changes(), colour);
            }
            held.put(&mut renderer, c.number, &new, colour);
            let l = s.doc.line(None);
            let now = s.stage.transport.moment() as f32;
            let through = l.through.unwrap_or(match self.on_top {
                true => Through::Faint,
                false => Through::Hidden,
            });
            let weaker = (STRONG / c.count().shown.max(1) as f32).sqrt();
            let look = StrandLook {
                width: THICK * self.lines.pixels.get(),
                opacity: l.opacity * weaker.clamp(WEAKEST, 1.0),
                hidden: match through {
                    Through::Hidden => 0.0,
                    Through::Faint => FAINT,
                    Through::Full => 1.0,
                },
                part: l.steps().map(|p| p.map(|v| v + now)),
                fades: l.part == tmds_session::LinePart::Trail,
            };
            out.push(BundleDraw {
                bundle: c.number,
                look,
            });
        }
        out
    }
}
