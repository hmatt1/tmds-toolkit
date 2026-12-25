//! Rays against the whole track (`docs/studio/training-environment.md` 2): all collision triangles in a tree of boxes. The physics' own rays
//! (`tmds_sim::cast_rays`) see only the up to five pieces near the car. Runs on graphics cards as well: see [`crate::episode`].

use tmds_sim::{TrackMap, math::to_f64};

pub type V3 = [f32; 3];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn minus(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn times(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn length(a: V3) -> f32 {
    dot(a, a).sqrt()
}
/// The zero vector stays what it is.
pub fn unit(a: V3) -> V3 {
    times(a, 1.0 / length(a).max(1e-9))
}
/// fx32 numbers as plain ones.
pub fn plain(v: [i32; 3]) -> V3 {
    [
        to_f64(v[0]) as f32,
        to_f64(v[1]) as f32,
        to_f64(v[2]) as f32,
    ]
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Triangle {
    pub corner: V3,
    pub edges: [V3; 2],
    pub normal: V3,
    pub surface: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Node {
    low: V3,
    high: V3,
    /// The first triangle of a leaf, or the second child; the first child is the next node.
    at: u32,
    /// Triangles of a leaf, 0 for others.
    count: u32,
}

/// The ground plane at y = 0, below everything.
pub const GROUND: u32 = u32::MAX;
/// Boxes that can wait for their turn. A tree is never as deep.
const DEEP: usize = 48;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub far_m: f32,
    /// Its place in [`Tree::triangles`], or [`GROUND`].
    pub triangle: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tree {
    nodes: Vec<Node>,
    pub triangles: Vec<Triangle>,
}

impl Tree {
    pub fn new(map: &TrackMap) -> Self {
        let mut triangles: Vec<Triangle> = map
            .bodies
            .iter()
            .flat_map(|b| &b.triangles)
            .map(|t| {
                let edges = t.edges.map(plain);
                Triangle {
                    corner: plain(t.corner),
                    edges,
                    normal: unit(cross(edges[0], edges[1])),
                    surface: t.surface,
                }
            })
            .filter(|t| length(cross(t.edges[0], t.edges[1])) > 1e-4)
            .collect();
        let mut nodes = Vec::new();
        let n = triangles.len();
        if n > 0 {
            build(&mut nodes, &mut triangles, 0, n);
        }
        Self { nodes, triangles }
    }

    /// The nearest thing whose front the ray meets within `far` metres. `way` has the length 1.
    pub fn hit(&self, from: V3, way: V3, far: f32) -> Option<Hit> {
        let mut best = far;
        let mut found = None;
        if way[1] < 0.0 && from[1] > 0.0 && -from[1] / way[1] < best {
            best = -from[1] / way[1];
            found = Some(GROUND);
        }
        let one = |c: f32| 1.0 / if c < 1e-9 && c > -1e-9 { 1e-9 } else { c };
        let inverse = [one(way[0]), one(way[1]), one(way[2])];
        let mut wait = [0u32; DEEP];
        let mut waiting = usize::from(!self.nodes.is_empty());
        while waiting > 0 {
            waiting -= 1;
            let mut i = wait[waiting] as usize;
            loop {
                let node = &self.nodes[i];
                if !meets(node, from, inverse, best) {
                    break;
                }
                if node.count > 0 {
                    let mut k = node.at;
                    while k < node.at + node.count {
                        if let Some(d) = meet(&self.triangles[k as usize], from, way)
                            && d < best
                        {
                            best = d;
                            found = Some(k);
                        }
                        k += 1;
                    }
                    break;
                }
                wait[waiting] = node.at;
                waiting += 1;
                i += 1;
            }
        }
        found.map(|triangle| Hit {
            far_m: best,
            triangle,
        })
    }

    pub fn normal(&self, triangle: u32) -> V3 {
        if triangle == GROUND {
            [0.0, 1.0, 0.0]
        } else {
            self.triangles[triangle as usize].normal
        }
    }

    /// The surface's number (`docs/formats/hzc.md`), -1 where the game's file says nothing.
    pub fn surface(&self, triangle: u32) -> i32 {
        if triangle == GROUND {
            1
        } else {
            self.triangles[triangle as usize].surface
        }
    }
}

fn meets(node: &Node, from: V3, inverse: V3, far: f32) -> bool {
    let (mut near, mut end) = (0.0f32, far);
    let mut i = 0;
    while i < 3 {
        let a = (node.low[i] - from[i]) * inverse[i];
        let b = (node.high[i] - from[i]) * inverse[i];
        let (a, b) = if a < b { (a, b) } else { (b, a) };
        if a > near {
            near = a;
        }
        if b < end {
            end = b;
        }
        i += 1;
    }
    near <= end
}

/// Fronts only, as in the game.
fn meet(t: &Triangle, from: V3, way: V3) -> Option<f32> {
    let n = cross(t.edges[0], t.edges[1]);
    let d = -dot(way, n);
    if d <= 1e-9 {
        return None;
    }
    let r = minus(from, t.corner);
    let u = -dot(way, cross(r, t.edges[1]));
    let v = -dot(way, cross(t.edges[0], r));
    if u < 0.0 || v < 0.0 || u + v > d {
        return None;
    }
    let w = dot(r, n) / d;
    if w >= 0.0 { Some(w) } else { None }
}

fn corners(t: &Triangle) -> [V3; 3] {
    [
        t.corner,
        add(t.corner, t.edges[0]),
        add(t.corner, t.edges[1]),
    ]
}

const NOTHING: (V3, V3) = ([f32::MAX; 3], [f32::MIN; 3]);

fn with((mut low, mut high): (V3, V3), p: V3) -> (V3, V3) {
    for i in 0..3 {
        low[i] = low[i].min(p[i]);
        high[i] = high[i].max(p[i]);
    }
    (low, high)
}

fn build(nodes: &mut Vec<Node>, all: &mut [Triangle], first: usize, n: usize) {
    let part = &mut all[first..first + n];
    let centre = |t: &Triangle| add(t.corner, times(add(t.edges[0], t.edges[1]), 1.0 / 3.0));
    let around = |b, t: &Triangle| corners(t).into_iter().fold(b, with);
    let (low, high) = part.iter().fold(NOTHING, around);
    let (from, to) = part.iter().fold(NOTHING, |b, t| with(b, centre(t)));
    let me = nodes.len();
    nodes.push(Node {
        low,
        high,
        at: first as u32,
        count: n as u32,
    });
    if n <= 4 {
        return;
    }
    let wide = minus(to, from);
    let axis = (0..3)
        .max_by(|&i: &usize, &j| wide[i].total_cmp(&wide[j]))
        .unwrap_or(0);
    part.sort_by(|s, t| centre(s)[axis].total_cmp(&centre(t)[axis]));
    // The cut with the smallest boxes, weighed by what is in them.
    let sweep = |items: &mut dyn Iterator<Item = &Triangle>| -> Vec<f32> {
        items
            .scan(NOTHING, |b, t| {
                *b = around(*b, t);
                let d = minus(b.1, b.0);
                Some(d[0] * d[1] + d[1] * d[2] + d[2] * d[0])
            })
            .collect()
    };
    let (left, right) = (sweep(&mut part.iter()), sweep(&mut part.iter().rev()));
    let cost = |i: usize| left[i - 1] * i as f32 + right[n - i - 1] * (n - i) as f32;
    let cut = (1..n)
        .min_by(|&i, &j| cost(i).total_cmp(&cost(j)))
        .unwrap_or(n / 2);
    build(nodes, all, first, cut);
    let second = nodes.len() as u32;
    build(nodes, all, first + cut, n - cut);
    (nodes[me].at, nodes[me].count) = (second, 0);
}
