//! A small picture of a track from above, for lists. It is drawn out of the shapes that cars drive on, without a graphics card and without the game's pictures.

use eframe::egui::{Color32, ColorImage};
use tmds_core::pieces::Environment;
use tmds_core::tracks::fx::to_f64;
use tmds_sim::TrackMap;

/// Twice as fine as it is shown, so that edges are smooth.
const FINER: usize = 2;
/// Around the track, as a share of the picture.
const EDGE: f64 = 0.07;
/// So few metres are as wide as the picture at least: a puzzle can have two blocks.
const LEAST: f64 = 160.0;

const CHECKPOINT: [f32; 3] = [70.0, 140.0, 255.0];
const FINISH: [f32; 3] = [235.0, 60.0, 50.0];

/// The ground, and the road from low to high.
fn colours(env: Environment) -> [[f32; 3]; 3] {
    match env {
        Environment::Stadium => [
            [38.0, 58.0, 40.0],
            [128.0, 134.0, 142.0],
            [236.0, 238.0, 242.0],
        ],
        Environment::Desert => [
            [88.0, 66.0, 42.0],
            [168.0, 128.0, 88.0],
            [250.0, 226.0, 186.0],
        ],
        Environment::Rally => [
            [42.0, 54.0, 34.0],
            [142.0, 112.0, 80.0],
            [238.0, 222.0, 196.0],
        ],
    }
}

fn between(a: [f32; 3], b: [f32; 3], share: f32) -> [f32; 3] {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * share)
}

struct Canvas {
    size: [usize; 2],
    pixels: Vec<[f32; 3]>,
    /// What is above is above.
    height: Vec<f64>,
}

impl Canvas {
    /// Fills a triangle where nothing higher is. Its corners: right, down, up.
    fn triangle(&mut self, p: [[f64; 3]; 3], colour: [f32; 3]) {
        let side = |a: [f64; 3], b: [f64; 3], x: f64, y: f64| {
            (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
        };
        let area = side(p[0], p[1], p[2][0], p[2][1]);
        if area.abs() < 1e-9 {
            return;
        }
        let range = |k: usize| {
            let low = p.iter().map(|p| p[k]).fold(f64::MAX, f64::min).max(0.0);
            let high = p.iter().map(|p| p[k]).fold(f64::MIN, f64::max).max(0.0);
            low as usize..(high.ceil() as usize).min(self.size[k])
        };
        for y in range(1) {
            for x in range(0) {
                let at = (x as f64 + 0.5, y as f64 + 0.5);
                let w = [(1, 2), (2, 0), (0, 1)].map(|(a, b)| side(p[a], p[b], at.0, at.1) / area);
                if w.iter().any(|w| *w < 0.0) {
                    continue;
                }
                let up = w[0] * p[0][2] + w[1] * p[1][2] + w[2] * p[2][2];
                let i = y * self.size[0] + x;
                if up >= self.height[i] {
                    (self.height[i], self.pixels[i]) = (up, colour);
                }
            }
        }
    }

    /// Half as large.
    fn smooth(&self) -> ColorImage {
        let size = self.size.map(|s| s / FINER);
        let mean = |x: usize, y: usize| {
            let mut sum = [0.0; 3];
            for dy in 0..FINER {
                for dx in 0..FINER {
                    let p = self.pixels[(y * FINER + dy) * self.size[0] + x * FINER + dx];
                    sum = std::array::from_fn(|k| sum[k] + p[k]);
                }
            }
            let [r, g, b] = sum.map(|v| (v / (FINER * FINER) as f32) as u8);
            Color32::from_rgb(r, g, b)
        };
        let all = (0..size[1]).flat_map(|y| (0..size[0]).map(move |x| (x, y)));
        ColorImage::new(size, all.map(|(x, y)| mean(x, y)).collect())
    }
}

/// The whole track, turned so that it is wider than high.
pub fn draw(track: &TrackMap, size: [usize; 2]) -> ColorImage {
    let [ground, low, high] = colours(track.environment);
    let size = size.map(|s| s * FINER);
    let mut c = Canvas {
        size,
        pixels: vec![ground; size[0] * size[1]],
        height: vec![f64::MIN; size[0] * size[1]],
    };
    let metres = |v: [i32; 3]| v.map(to_f64);
    let add = |a: [f64; 3], b: [f64; 3]| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
    let all = track.bodies.iter().flat_map(|b| &b.triangles);
    let all: Vec<([[f64; 3]; 3], [f64; 3])> = all
        .map(|t| {
            let at = metres(t.corner);
            let edges = t.edges.map(metres);
            ([at, add(at, edges[0]), add(at, edges[1])], metres(t.normal))
        })
        // From above nobody sees what faces down.
        .filter(|(_, normal)| normal[1] > -0.35)
        .collect();
    let of = |k: usize| {
        let all = all.iter().flat_map(|(p, _)| p).map(|p| p[k]);
        all.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)))
    };
    let (x, y, z) = (of(0), of(1), of(2));
    if x.0 > x.1 {
        return c.smooth();
    }
    let is_turned = z.1 - z.0 > x.1 - x.0;
    let (wide, deep) = if is_turned { (z, x) } else { (x, z) };
    let [w, h] = size.map(|s| s as f64 * (1.0 - 2.0 * EDGE));
    let scale = (w / (wide.1 - wide.0).max(LEAST)).min(h / (deep.1 - deep.0).max(1.0));
    let place = |p: [f64; 3]| {
        // A quarter turn, and no mirror: left stays left.
        let (right, down) = match is_turned {
            true => (p[2] - (z.0 + z.1) / 2.0, (x.0 + x.1) / 2.0 - p[0]),
            false => (p[0] - (x.0 + x.1) / 2.0, p[2] - (z.0 + z.1) / 2.0),
        };
        [
            size[0] as f64 / 2.0 + right * scale,
            size[1] as f64 / 2.0 + down * scale,
            p[1],
        ]
    };
    for (p, normal) in &all {
        let middle = (p[0][1] + p[1][1] + p[2][1]) / 3.0;
        let share = ((middle - y.0) / (y.1 - y.0).max(1.0)).clamp(0.0, 1.0) as f32;
        // Light from above and a little from the side: slopes are seen.
        let light = (0.45 + 0.5 * normal[1] + 0.12 * normal[0] - 0.08 * normal[2]).clamp(0.3, 1.0);
        let colour = between(low, high, share).map(|v| v * light as f32);
        c.triangle(p.map(place), colour);
    }
    for t in &track.triggers {
        let (m, n) = (metres(t.centre), metres(t.normal));
        let long = n[0].hypot(n[2]).max(1e-6);
        let [ahead, across] = [[n[0], n[2]], [n[2], -n[0]]].map(|v| v.map(|v| v / long));
        // Wide enough to be seen on a track that fills the grid.
        let [thick, half] = [(2.6 * FINER as f64 / scale).max(3.0), 14.0];
        let corner = |a: f64, b: f64| {
            let of = |k: usize| across[k] * half * a + ahead[k] * thick * 0.5 * b;
            let mut p = place([m[0] + of(0), 0.0, m[2] + of(1)]);
            p[2] = f64::MAX;
            p
        };
        let colour = if t.is_checkpoint() {
            CHECKPOINT
        } else {
            FINISH
        };
        let four = [
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ];
        for [a, b, c3] in [[0, 1, 2], [0, 2, 3]] {
            c.flat([four[a], four[b], four[c3]], colour);
        }
    }
    c.smooth()
}

impl Canvas {
    /// Over everything.
    fn flat(&mut self, p: [[f64; 3]; 3], colour: [f32; 3]) {
        // With heights of its own no share of an endless one is asked for.
        self.triangle(p.map(|p| [p[0], p[1], 1.0e6]), colour);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_above_is_seen() {
        let mut c = Canvas {
            size: [8, 8],
            pixels: vec![[0.0; 3]; 64],
            height: vec![f64::MIN; 64],
        };
        let all = |up: f64| [[-20.0, -20.0, up], [40.0, -20.0, up], [-20.0, 40.0, up]];
        c.triangle(all(5.0), [200.0; 3]);
        c.triangle(all(1.0), [100.0; 3]);
        assert!(c.pixels.iter().all(|p| *p == [200.0; 3]));
        // Turned the other way it is there as well, and beyond the edge nothing happens.
        let [a, b, d] = all(9.0);
        c.triangle([a, d, b], [50.0; 3]);
        assert_eq!(c.smooth().pixels(), vec![Color32::from_gray(50); 16]);
    }
}
