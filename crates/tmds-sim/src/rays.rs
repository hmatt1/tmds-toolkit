//! The rays a car feels the world with (`docs/formats/collision.md` 4).

use crate::map::{TrackMap, Triangle};
use crate::math::{ONE, Vec3, add, cross, div, dot_wide, length, scale, sub};
use crate::near::NearPieces;
use crate::trace::{Detail, Trace};

/// The most rays of one step: four wheels, four corners, roof, loop.
pub const MAX_RAYS: usize = 10;

/// What a ray is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RayKind {
    /// Down from a wheel (0..3).
    Wheel(u8),
    /// From under the roof to a corner of the body (0..3).
    Corner(u8),
    /// Out of the roof of a car that lies on it.
    Roof,
    /// Down from the middle of a car in a loop.
    Loop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ray {
    pub kind: RayKind,
    pub start: Vec3,
    /// Nearly of length 1.0.
    pub direction: Vec3,
    pub length: i32,
}

impl Ray {
    #[inline]
    pub fn end(&self) -> Vec3 {
        add(self.start, scale(self.direction, self.length))
    }
}

/// What a ray hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    /// The endless ground at height 0.
    Ground,
    /// A triangle of a body, at the place of the body `placed_as` (see [`crate::Shape`]).
    Mesh {
        body: u16,
        placed_as: u16,
        triangle: u16,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hit {
    /// Along the ray. **Negative** when the surface is behind the ray's start, which counts too.
    pub distance: i32,
    pub normal: Vec3,
    pub point: Vec3,
    /// The surface number, -1 for none.
    pub surface: i32,
    pub target: Target,
}

/// The rays of one step, with the one box around all of them that every mesh is asked for.
pub(crate) struct Rays {
    rays: [Ray; MAX_RAYS],
    count: usize,
    low: Vec3,
    high: Vec3,
}

/// Where the first hit of each ray is, by the order the rays were added in.
pub type FirstHits = [Option<Hit>; MAX_RAYS];

/// Sends up to [`MAX_RAYS`] rays at once through what a car can hit now, and gives the hit the car would use of each: the first
/// in the game's order, not always the nearest. A trace gets every hit. The rays belong together: they share one box, which
/// decides what is tested, so the same ray in other company can hit something else. `None` for more rays than that.
pub fn cast_rays<T: Trace>(
    map: &TrackMap,
    near: &NearPieces,
    rays: &[Ray],
    trace: &mut T,
) -> Option<FirstHits> {
    if rays.len() > MAX_RAYS {
        return None;
    }
    let mut all = Rays::new();
    for r in rays {
        all.add(*r);
    }
    Some(all.cast(map, near, trace))
}

impl Rays {
    pub fn new() -> Self {
        let none = Ray {
            kind: RayKind::Roof,
            start: [0; 3],
            direction: [0; 3],
            length: 0,
        };
        Self {
            rays: [none; MAX_RAYS],
            count: 0,
            low: [i32::MAX; 3],
            high: [i32::MIN; 3],
        }
    }

    /// `queueSegment`. A step has at most [`MAX_RAYS`]; [`cast_rays`] counts its own.
    #[inline]
    pub fn add(&mut self, ray: Ray) {
        for p in [ray.start, ray.end()] {
            self.low = std::array::from_fn(|i| self.low[i].min(p[i]));
            self.high = std::array::from_fn(|i| self.high[i].max(p[i]));
        }
        debug_assert!(self.count < MAX_RAYS);
        if let Some(r) = self.rays.get_mut(self.count) {
            *r = ray;
            self.count += 1;
        }
    }

    /// `castQueuedSegments`: every shape is tested, the last of the list first and the ground at the end, and each ray gets one
    /// hit per shape. The car uses only the first of them, so without a trace a ray that has hit is done.
    pub fn cast<T: Trace>(&self, map: &TrackMap, near: &NearPieces, trace: &mut T) -> FirstHits {
        let rays = &self.rays[..self.count];
        let mut first: FirstHits = [None; MAX_RAYS];
        let mut waiting: u32 = (1 << self.count) - 1;
        for shape in near.shapes().iter().rev() {
            if waiting == 0 && !T::DETAILS {
                break;
            }
            let body = &map.bodies[usize::from(shape.placed_as)];
            // (distance, triangle) of the best hit so far, by ray.
            let mut best: [Option<(i32, u16)>; MAX_RAYS] = [None; MAX_RAYS];
            map.triangles_near(body, self.low, self.high, |t| {
                let triangle = &body.triangles[usize::from(t)];
                for (i, ray) in rays.iter().enumerate() {
                    if !T::DETAILS && waiting & (1 << i) == 0 {
                        continue;
                    }
                    if let Some(d) = distance_to_triangle(ray, triangle)
                        && best[i].is_none_or(|(least, _)| d < least)
                    {
                        best[i] = Some((d, t));
                    }
                }
            });
            for (i, ray) in rays.iter().enumerate() {
                let Some((distance, t)) = best[i] else {
                    continue;
                };
                let triangle = &body.triangles[usize::from(t)];
                let hit = Hit {
                    distance,
                    normal: triangle.normal,
                    point: add(scale(ray.direction, distance), ray.start),
                    surface: triangle.surface,
                    target: Target::Mesh {
                        body: shape.body,
                        placed_as: shape.placed_as,
                        triangle: t,
                    },
                };
                self.note(i, hit, &mut first, &mut waiting, trace);
            }
        }
        for (i, ray) in rays.iter().enumerate() {
            if (T::DETAILS || waiting & (1 << i) != 0)
                && let Some(hit) = hit_ground(ray, map.ground_surface)
            {
                self.note(i, hit, &mut first, &mut waiting, trace);
            }
        }
        first
    }

    #[inline(always)]
    fn note<T: Trace>(
        &self,
        i: usize,
        hit: Hit,
        first: &mut FirstHits,
        waiting: &mut u32,
        trace: &mut T,
    ) {
        let used = first[i].is_none();
        if used {
            first[i] = Some(hit);
            *waiting &= !(1 << i);
        }
        if T::DETAILS {
            trace.detail(&Detail::Hit {
                ray: self.rays[i],
                hit,
                used,
            });
        }
    }
}

/// `intersectSegmentTriangle` (4.3): the signed distance to a triangle whose front faces the ray.
#[inline]
fn distance_to_triangle(ray: &Ray, t: &Triangle) -> Option<i32> {
    let facing = dot_wide(ray.direction, t.cross).wrapping_neg();
    if facing <= 16 {
        return None;
    }
    let from = sub(ray.start, t.corner);
    let u = dot_wide(ray.direction, cross(from, t.edges[1])).wrapping_neg();
    if u < 0 {
        return None;
    }
    let v = dot_wide(ray.direction, cross(t.edges[0], from)).wrapping_neg();
    if v < 0 || u.wrapping_add(v) > facing {
        return None;
    }
    let w = dot_wide(from, t.cross);
    let most = (ray.length as i64).wrapping_mul(facing) >> 12;
    if w < most.wrapping_neg() || w > most {
        return None;
    }
    Some((w.wrapping_mul((1i64 << 56) / facing) >> 44) as i32)
}

/// `PlaneShape::intersectSegment` (4.5) for the ground: a hit when the ray's ends are on different sides, from below too.
#[inline]
fn hit_ground(ray: &Ray, surface: i32) -> Option<Hit> {
    let (start, end) = (ray.start, ray.end());
    if start[1].signum() == end[1].signum() {
        return None;
    }
    let along = div(start[1].wrapping_neg(), end[1].wrapping_sub(start[1]));
    let way = scale(sub(end, start), along);
    Some(Hit {
        distance: length(way),
        normal: [0, ONE, 0],
        point: add(start, way),
        surface,
        target: Target::Ground,
    })
}
