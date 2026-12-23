//! A map of the open track from above, with the ghosts' lines and where they are at a moment. It is drawn of the shapes that cars drive on, without a graphics
//! card. **No name is ever drawn into it**: a text in a picture could not be told from one of ours.

use serde::Deserialize;
use serde_json::{Value as Json, json};
use tmds_core::ghosts::Interpolation;
use tmds_core::tracks::fx::to_f64;
use tmds_session::{Error, Kind, Moment, Rgb, State, Whose};
use tmds_sim::World;

/// What `look` can be asked for.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Look {
    /// A moment of the race; where the clock is, if it is left out.
    pub at: Option<Moment>,
    /// Only what is around this place, `[x, z]` in metres.
    pub centre_m: Option<[f64; 2]>,
    /// How far around it, in metres.
    pub radius_m: Option<f64>,
    pub size_px: Option<u32>,
}

/// Pixels on each side, at least and at most.
const SIZES: (u32, u32) = (200, 1200);
/// How many ghosts get a line: more could not be told apart.
const MOST: usize = 12;

const BACK: u8 = 0;
const WALL: u8 = 1;
const EDGE: u8 = 2;
const CHECKPOINT: u8 = 3;
const FINISH: u8 = 4;
/// Greys for the road, from low to high.
const ROAD: u8 = 5;
const GREYS: u8 = 10;
const GHOSTS: u8 = ROAD + GREYS;

/// Colours that can be told apart, also by most people who see red and green alike.
const LINES: [[u8; 3]; MOST] = [
    [230, 80, 0],
    [0, 90, 200],
    [0, 140, 90],
    [170, 0, 140],
    [190, 140, 0],
    [0, 150, 190],
    [150, 60, 20],
    [90, 60, 200],
    [200, 0, 60],
    [60, 110, 0],
    [120, 120, 0],
    [0, 60, 90],
];

struct Canvas {
    size: usize,
    pixels: Vec<u8>,
    /// The height of what is drawn, so that what is above is above.
    height: Vec<f32>,
    /// The place of the upper left corner, and metres in a pixel.
    from: [f64; 2],
    scale: f64,
}

impl Canvas {
    fn at(&self, x: f64, z: f64) -> [f64; 2] {
        [
            (x - self.from[0]) / self.scale,
            (z - self.from[1]) / self.scale,
        ]
    }

    fn set(&mut self, x: i64, y: i64, colour: u8) {
        let size = self.size as i64;
        if (0..size).contains(&x) && (0..size).contains(&y) {
            self.pixels[(y * size + x) as usize] = colour;
        }
    }

    /// Fills a triangle where nothing higher is.
    fn triangle(&mut self, corners: [[f64; 3]; 3], colour: u8) {
        let p = corners.map(|c| self.at(c[0], c[2]));
        let range = |k: usize| {
            let all = p.map(|p| p[k]);
            let low = all.iter().copied().fold(f64::MAX, f64::min).max(0.0);
            let high = all
                .iter()
                .copied()
                .fold(f64::MIN, f64::max)
                .min(self.size as f64);
            low.floor() as usize..(high.ceil().max(0.0) as usize).min(self.size)
        };
        let side = |a: [f64; 2], b: [f64; 2], x: f64, y: f64| {
            (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
        };
        let area = side(p[0], p[1], p[2][0], p[2][1]);
        if area.abs() < 1e-9 {
            return;
        }
        for y in range(1) {
            for x in range(0) {
                let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
                let w = [
                    side(p[1], p[2], cx, cy) / area,
                    side(p[2], p[0], cx, cy) / area,
                    side(p[0], p[1], cx, cy) / area,
                ];
                if w.iter().any(|w| *w < 0.0) {
                    continue;
                }
                let up =
                    (w[0] * corners[0][1] + w[1] * corners[1][1] + w[2] * corners[2][1]) as f32;
                let i = y * self.size + x;
                if up >= self.height[i] {
                    (self.height[i], self.pixels[i]) = (up, colour);
                }
            }
        }
    }

    fn line(&mut self, a: [f64; 2], b: [f64; 2], wide: i64, colour: u8) {
        let long = (b[0] - a[0]).abs().max((b[1] - a[1]).abs());
        // Far outside nothing is seen, and a jump back to a checkpoint would only cross the picture.
        if !long.is_finite() || long > 4.0 * self.size as f64 {
            return;
        }
        let steps = long.ceil().max(1.0) as usize;
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let (x, y) = (
                (a[0] + (b[0] - a[0]) * t) as i64,
                (a[1] + (b[1] - a[1]) * t) as i64,
            );
            for dy in 0..wide {
                for dx in 0..wide {
                    self.set(x + dx - wide / 2, y + dy - wide / 2, colour);
                }
            }
        }
    }

    fn disc(&mut self, at: [f64; 2], radius: i64, colour: u8) {
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dy * dy <= radius * radius {
                    self.set(at[0] as i64 + dx, at[1] as i64 + dy, colour);
                }
            }
        }
    }
}

fn metres(v: [i32; 3]) -> [f64; 3] {
    v.map(to_f64)
}

/// The three corners of a triangle that is one corner and the ways to the other two.
fn corners(corner: [i32; 3], edges: [[i32; 3]; 2]) -> [[f64; 3]; 3] {
    let c = metres(corner);
    let add = |e: [i32; 3]| {
        let e = metres(e);
        [c[0] + e[0], c[1] + e[1], c[2] + e[2]]
    };
    [c, add(edges[0]), add(edges[1])]
}

/// Draws the track, and says in numbers what is where.
///
/// # Errors
/// `invalid` for a place or a size that is none; `not_now` without a track.
pub fn draw(s: &State, world: &World, look: &Look) -> Result<(Vec<u8>, Json), Error> {
    let race = s.race.as_ref();
    let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
    let size = look.size_px.unwrap_or(800);
    if !(SIZES.0..=SIZES.1).contains(&size) {
        return Err(Error::out_of_range(
            "size_px",
            SIZES.0.into(),
            SIZES.1.into(),
        ));
    }
    let bodies = &world.track.bodies;
    let all = || {
        bodies
            .iter()
            .flat_map(|b| &b.triangles)
            .flat_map(|t| corners(t.corner, t.edges))
    };
    let bounds =
        |k: usize| all().fold((f64::MAX, f64::MIN), |(a, b), c| (a.min(c[k]), b.max(c[k])));
    let (x, y, z) = (bounds(0), bounds(1), bounds(2));
    let (centre, radius) = match (look.centre_m, look.radius_m) {
        (None, None) => (
            [(x.0 + x.1) / 2.0, (z.0 + z.1) / 2.0],
            ((x.1 - x.0).max(z.1 - z.0) / 2.0 * 1.04).max(1.0),
        ),
        (Some(c), r) => (c, r.unwrap_or(50.0)),
        (None, Some(_)) => {
            return Err(
                Error::invalid("radius_m needs centre_m, the place it is around")
                    .with("field", "radius_m"),
            );
        }
    };
    if !(radius.is_finite() && (1.0..=5000.0).contains(&radius))
        || centre.iter().any(|c| !(-10_000.0..=10_000.0).contains(c))
    {
        return Err(Error::out_of_range("radius_m", 1.0, 5000.0));
    }
    let side = size as usize;
    let mut c = Canvas {
        size: side,
        pixels: vec![BACK; side * side],
        height: vec![f32::MIN; side * side],
        from: [centre[0] - radius, centre[1] - radius],
        scale: 2.0 * radius / f64::from(size),
    };
    for t in bodies.iter().flat_map(|b| &b.triangles) {
        let up = to_f64(t.normal[1]);
        let at = corners(t.corner, t.edges);
        let middle = (at[0][1] + at[1][1] + at[2][1]) / 3.0;
        let share = ((middle - y.0) / (y.1 - y.0).max(1e-9)).clamp(0.0, 0.999);
        // What faces down is the other side of what faces up.
        let colour = match up {
            u if u > 0.35 => ROAD + (share * f64::from(GREYS)) as u8,
            u if u > -0.35 => WALL,
            _ => continue,
        };
        c.triangle(at, colour);
    }
    let mut places = Vec::new();
    for t in &world.track.triggers {
        let (m, n) = (metres(t.centre), metres(t.normal));
        // Across the way that the line looks.
        let long = (n[0] * n[0] + n[2] * n[2]).sqrt().max(1e-6);
        let across = [n[2] / long * 8.0, -n[0] / long * 8.0];
        let piece = world.track.pieces.get(usize::from(t.piece));
        let number = piece.and_then(|p| p.checkpoint_number);
        let (kind, number, colour) = if t.is_checkpoint() {
            ("checkpoint", number.map(|n| n + 1), CHECKPOINT)
        } else {
            ("finish", None, FINISH)
        };
        let (a, b) = (
            c.at(m[0] - across[0], m[2] - across[1]),
            c.at(m[0] + across[0], m[2] + across[1]),
        );
        c.line(a, b, 3, colour);
        places.push(json!({ "kind": kind, "number": number, "position_m": m }));
    }
    let clock = &s.stage.transport;
    let step = match look.at {
        None => clock.ticks(),
        Some(Moment::Step(n)) => n,
        Some(Moment::RaceS(s)) => (s * tmds_core::ghosts::RECORDS_PER_SECOND).round(),
        Some(Moment::Of(of)) => {
            let entry = race.entry(of.ghost.key);
            let entry =
                entry.ok_or_else(|| Error::new(Kind::NotFound, "there is no such ghost"))?;
            of.step + f64::from(entry.offset)
        }
    };
    if !step.is_finite() {
        return Err(Error::invalid("a moment is a number").with("field", "at"));
    }
    let mut palette = vec![
        [255, 255, 255],
        [90, 90, 90],
        [20, 20, 20],
        [40, 90, 255],
        [220, 0, 0],
    ];
    palette.extend((0..GREYS).map(|g| [140 + g * 10; 3]));
    let mut told = Vec::new();
    let shown: Vec<_> = race.shown(&s.doc).collect();
    for (i, (key, d)) in shown.iter().take(MOST).enumerate() {
        let chosen = s.doc.colour(Whose::of(race.source, *key));
        let rgb = chosen.map_or(LINES[i], |Rgb(c)| c);
        palette.push(rgb);
        let colour = GHOSTS + i as u8;
        let way: Vec<[f64; 2]> = d
            .ghost
            .records()
            .iter()
            .map(|r| metres(r.position()))
            .map(|p| c.at(p[0], p[2]))
            .collect();
        for w in way.windows(2) {
            c.line(w[0], w[1], 2, colour);
        }
        let own = step - f64::from(race.entry(*key).map_or(0, |e| e.offset));
        let Some(pose) = d.ghost.pose_at(own, Interpolation::Off) else {
            continue;
        };
        let at = metres(pose.matrix.m[3]);
        let pixel = c.at(at[0], at[2]);
        c.disc(pixel, 7, EDGE);
        c.disc(pixel, 5, colour);
        let live = d.live(own);
        told.push(json!({ "ghost": key.to_string(), "colour": format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]),
            "position_m": at, "kmh": live.kmh, "at_px": pixel.map(f64::round) }));
    }
    let to = [c.from[0] + 2.0 * radius, c.from[1] + 2.0 * radius];
    let told = json!({
        "track": race.source.name(), "step": step, "size_px": size,
        "map": { "x_to_the_right_m": [c.from[0], to[0]], "z_downwards_m": [c.from[1], to[1]], "m_per_px": c.scale },
        "heights_m": [y.0, y.1], "ghosts": told, "ghosts_left_out": shown.len().saturating_sub(MOST), "places": places,
        "colours": "the road is grey, the lighter the higher; walls dark, checkpoints blue, start and finish red; each ghost's line with a dot where it is",
    });
    Ok((png(size, &c.pixels, &palette), told))
}

// --- the file -----------------------------------------------------------------------------------------------

/// [PNG](https://www.w3.org/TR/png-3/) with a palette: 8 bits for each pixel, and one row filter for all, which is none.
fn png(size: u32, pixels: &[u8], palette: &[[u8; 3]]) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut head = Vec::new();
    head.extend(size.to_be_bytes());
    head.extend(size.to_be_bytes());
    head.extend([8, 3, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &head);
    chunk(&mut out, b"PLTE", &palette.concat());
    let rows = pixels
        .chunks(size as usize)
        .flat_map(|row| std::iter::once(&0).chain(row));
    let rows: Vec<u8> = rows.copied().collect();
    chunk(
        &mut out,
        b"IDAT",
        &miniz_oxide::deflate::compress_to_vec_zlib(&rows, 7),
    );
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let from = out.len();
    out.extend(name);
    out.extend(data);
    let crc = out[from..].iter().fold(u32::MAX, |crc, b| {
        (0..8).fold(crc ^ u32::from(*b), |c, _| {
            if c & 1 == 1 {
                c >> 1 ^ 0xEDB8_8320
            } else {
                c >> 1
            }
        })
    });
    out.extend((!crc).to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_png_is_as_the_standard_has_it() {
        let bytes = png(2, &[0, 1, 1, 0], &[[1, 2, 3], [4, 5, 6]]);
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        // The end is the same in every PNG there is, with its check value.
        assert_eq!(&bytes[bytes.len() - 12..], b"\0\0\0\0IEND\xaeB`\x82");
        let at = bytes.windows(4).position(|w| w == b"IDAT").expect("data");
        let long = u32::from_be_bytes(bytes[at - 4..at].try_into().expect("4")) as usize;
        let rows = miniz_oxide::inflate::decompress_to_vec_zlib(&bytes[at + 4..at + 4 + long])
            .expect("whole");
        assert_eq!(rows, [0, 0, 1, 0, 1, 0]);
    }
}
