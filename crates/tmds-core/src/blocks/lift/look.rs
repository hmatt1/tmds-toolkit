//! The look of a block, lifted by the same rule as what is driven on.

use super::ground::surface;
use super::{Corner, Ground, Grounds, Lift, LiftError, ONE, Piece, div, pieces_of};
use crate::hzc::Hzc;
use crate::nsbmd::gx::{ColorSource, PrimitiveKind, Vertex};
use crate::nsbmd::{MatrixOp, Model, Nsbmd, NsbmdError};
use crate::tracks::fx::isqrt_u64;

/// The look is not folded in a field that is out of its plane by no more than 5 cm in the middle: that costs polygons, and nobody sees it. In centimetres, for all four
/// corners together.
const UNSEEN: i64 = 20;
/// Where in [`Corner::with`] its direction is, 512 for 1, as the game writes it: three numbers.
pub const DIRECTION: usize = 0;
/// Its colour, 0 to 31, 16 times as large: three numbers.
pub const COLOUR: usize = 3;
/// Its place on the picture, in 1/16 texel: two numbers.
pub const ON: usize = 6;
pub const NUMBERS: usize = 8;

/// A piece of the look. [`Piece::of`]: 16 times the number of the draw, and which of the numbers its corners have: [`HAS_DIRECTION`] and so on.
pub type LookPiece = Piece<NUMBERS>;
pub const HAS_DIRECTION: usize = 1;
/// The game lights it by its direction. Else its colour stays.
pub const IS_LIT: usize = 2;
pub const HAS_COLOUR: usize = 4;
pub const IS_ON_THE_PICTURE: usize = 8;

/// The pieces of a block's model, seen from the block's own place.
///
/// # Errors
/// [`NsbmdError`]: damaged, or moved by its nodes in a way that no block of the game is: those are only shifted.
pub fn look_pieces(file: &Nsbmd) -> Result<Vec<LookPiece>, NsbmdError> {
    let model = file.model()?;
    let mut out = Vec::new();
    for (n, draw) in model.draw_list()?.iter().enumerate() {
        let (scale, place) = size_and_place(model, &draw.matrix)?;
        let Some(shape) = draw.shape() else {
            return Err(moved("a draw without a shape"));
        };
        for p in model.shape_primitives(file, shape)?.primitives {
            let corners = |names: &[usize]| {
                let all = names.iter().map(|k| corner(&p.vertices[*k], scale, place));
                all.collect::<Vec<_>>()
            };
            let polygons = polygons(p.kind, p.vertices.len());
            out.extend(polygons.iter().map(|names| Piece {
                of: n * 16 + has(&p.vertices[names[0]]),
                corners: corners(names),
                is_side: false,
                ground: None,
            }));
        }
    }
    Ok(out)
}

fn moved(reason: &str) -> NsbmdError {
    NsbmdError::Invalid {
        what: "the model of a block",
        reason: reason.into(),
    }
}

/// How large it is drawn, and where.
fn size_and_place(model: &Model, ops: &[MatrixOp]) -> Result<(i64, [i32; 3]), NsbmdError> {
    const LEVEL: [i32; 9] = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];
    let (mut scale, mut place) = (ONE, [0; 3]);
    for op in ops {
        match op {
            MatrixOp::Scale(s) => scale = scale * i64::from(*s) / ONE,
            MatrixOp::Node(i) => {
                let node = model.nodes.get(usize::from(*i));
                let node = node.ok_or_else(|| moved("a node that is not there"))?;
                let is_large = node.scale.is_some_and(|(s, _)| s != [4096; 3]);
                if is_large || node.rot.matrix() != LEVEL {
                    return Err(moved(&format!(
                        "it is turned or stretched: {:?}, {:?}",
                        node.scale,
                        node.rot.matrix()
                    )));
                }
                for (to, by) in place.iter_mut().zip(node.trans.unwrap_or_default()) {
                    *to += by;
                }
            }
            _ => return Err(moved("it turns to the camera, or is bent")),
        }
    }
    Ok((scale, place))
}

fn has(v: &Vertex) -> usize {
    let is_lit = v.color_source == ColorSource::Normal;
    let has = [
        (v.normal.is_some(), HAS_DIRECTION),
        (is_lit, IS_LIT),
        (v.color_source == ColorSource::Color, HAS_COLOUR),
        (v.texcoord.is_some(), IS_ON_THE_PICTURE),
    ];
    has.iter().filter(|h| h.0).map(|h| h.1).sum()
}

fn corner(v: &Vertex, scale: i64, place: [i32; 3]) -> Corner<NUMBERS> {
    let mut with = [0; NUMBERS];
    let colour = v.color.unwrap_or_default();
    for k in 0..3 {
        with[DIRECTION + k] = v.normal.map_or(0, |n| n[k].into());
        with[COLOUR + k] = i32::from(colour >> (5 * k) & 31) * 16;
    }
    for k in 0..2 {
        with[ON + k] = v.texcoord.map_or(0, |t| t[k].into());
    }
    let at = |k: usize| (i64::from(v.position[k]) * scale / ONE) as i32 + place[k];
    let at = std::array::from_fn(at);
    Corner { at, with }
}

/// The corners of each polygon, anticlockwise as the DS draws them.
fn polygons(kind: PrimitiveKind, n: usize) -> Vec<Vec<usize>> {
    match kind {
        PrimitiveKind::Triangles => (0..n / 3)
            .map(|k| vec![3 * k, 3 * k + 1, 3 * k + 2])
            .collect(),
        PrimitiveKind::Quads => (0..n / 4).map(|k| (4 * k..4 * k + 4).collect()).collect(),
        PrimitiveKind::TriangleStrip => (0..n.saturating_sub(2))
            .map(|k| [k, k + 1 + k % 2, k + 2 - k % 2].to_vec())
            .collect(),
        PrimitiveKind::QuadStrip => (0..(n / 2).saturating_sub(1))
            .map(|k| [2 * k, 2 * k + 1, 2 * k + 3, 2 * k + 2].to_vec())
            .collect(),
    }
}

/// The look, lifted by the same rule: the corners' directions turn with the slope, so that the light falls on it as on any other hill.
///
/// # Errors
/// [`LiftError::TooMany`].
pub fn lift_look(
    base: &[LookPiece],
    lift: &Lift,
    is_on_the_ground: bool,
) -> Result<Vec<LookPiece>, LiftError> {
    let all = lift.apply(base, None, is_on_the_ground, UNSEEN)?;
    Ok(light(all, lift))
}

/// What is seen and what is driven on there may be so far apart, 30 cm, and are still the same place.
const TOGETHER: i64 = 3 * ONE / 10;

/// The same, with another ground on some fields: [`Piece::ground`] says which one is to be seen there ([`super::GroundPicture`]). `driven`: the shape of the same form of the block.
/// **Only what is driven on gets it:** not the top of a lamp or of a banner, nor a loop.
///
/// # Errors
/// As [`lift_look`].
pub fn change_look(
    base: &[LookPiece],
    driven: &Hzc,
    lift: &Lift,
    grounds: &Grounds,
    is_on_the_ground: bool,
) -> Result<Vec<LookPiece>, LiftError> {
    let mut all = lift.apply(base, Some(grounds), is_on_the_ground, UNSEEN)?;
    let mut road = lift.apply(&pieces_of(driven), Some(grounds), is_on_the_ground, 0)?;
    // Without what looks down, and without loops.
    road.retain(|q| {
        let is = |g: Ground| surface(q.of as i16 - 1, Some(g)) == g.surface();
        q.ground.is_some_and(is)
    });
    for p in all.iter_mut().filter(|p| p.ground.is_some()) {
        let n = p.corners.len() as i64;
        let middle: [i64; 3] =
            std::array::from_fn(|k| div(p.corners.iter().map(|c| i64::from(c.at[k])).sum(), n));
        let is_it = |q: &Piece<0>| {
            q.ground == p.ground
                && height(q, [middle[0], middle[2]])
                    .is_some_and(|y| (y - middle[1]).abs() <= TOGETHER)
        };
        if !road.iter().any(is_it) {
            p.ground = None;
        }
    }
    Ok(light(all, lift))
}

/// How high a piece is at a place; `None` beside it, or if it is upright.
fn height(p: &Piece<0>, at: [i64; 2]) -> Option<i64> {
    let c = |k: usize| p.corners[k].at.map(i64::from);
    (1..p.corners.len().saturating_sub(1)).find_map(|k| {
        let all = [c(0), c(k), c(k + 1)];
        let turn = |a: [i64; 3], b: [i64; 3]| {
            (b[0] - a[0]) * (at[1] - a[2]) - (b[2] - a[2]) * (at[0] - a[0])
        };
        let parts = [
            turn(all[1], all[2]),
            turn(all[2], all[0]),
            turn(all[0], all[1]),
        ];
        let sum: i64 = parts.iter().sum();
        let is_in = parts.iter().all(|t| *t >= 0) || parts.iter().all(|t| *t <= 0);
        let high = || {
            (0..3)
                .map(|k| parts[k] as f64 * all[k][1] as f64)
                .sum::<f64>()
                / sum as f64
        };
        (is_in && sum != 0).then(|| high() as i64)
    })
}

/// Turns the light with the slope.
fn light(mut all: Vec<LookPiece>, lift: &Lift) -> Vec<LookPiece> {
    if lift.is_level() {
        return all;
    }
    for p in &mut all {
        let side = p.is_side.then(|| {
            // Straight out of the wall.
            let (a, b) = (p.corners[0].at, p.corners[1].at);
            let along = [i64::from(b[0] - a[0]), i64::from(b[2] - a[2])];
            [along[1], 0, -along[0]]
        });
        for c in &mut p.corners {
            let d: [i64; 3] = std::array::from_fn(|k| c.with[DIRECTION + k].into());
            if d == [0; 3] {
                continue;
            }
            let by = lift.steepness(c.at[0], c.at[2]);
            let turned = side.unwrap_or([
                d[0] * ONE - by[0] * d[1],
                d[1] * ONE,
                d[2] * ONE - by[1] * d[1],
            ]);
            let long = isqrt_u64(turned.iter().map(|v| (v * v) as u64).sum());
            for (to, v) in c.with[DIRECTION..].iter_mut().zip(turned) {
                *to = div(v * 512, i64::from(long).max(1)).clamp(-512, 511) as i32;
            }
        }
    }
    all
}
