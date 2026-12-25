//! Where the changed block stands in the picture: on the small track of the trial cars, between plain roads. What is seen of it, where its points are, and where
//! the cars drive.

use std::cell::RefCell;
use std::sync::Arc;

use tmds_core::blocks::lift::{FIELDS, LookPiece, forms, lift_look, look_pieces};
use tmds_core::blocks::{BlockName, Lift, OwnBlock};
use tmds_core::hzc::Hzc;
use tmds_core::nsbmd::Nsbmd;
use tmds_core::pieces::{Catalog, collision_file, low_model, model_file};
use tmds_core::tracks::Track;
use tmds_models::lifted::LiftedBase;
use tmds_render::{RenderModel, Rgb5, presets::RaceConfig};
use tmds_session::own_blocks::{Ends, MadeBlock};
use tmds_sim::trial::{Course, Game, Moment, Place};

/// So many straights are before the block in the picture: the start is out of the way.
const BEFORE: u8 = 3;
const CELL: f32 = 32.0;
/// Polygons near and far, and triangles to drive on.
pub type Counts = [usize; 3];

/// A block at one height, on its track.
pub struct Stand {
    pub track: Arc<Track>,
    /// Which of the track's pieces it is.
    pub piece: usize,
    /// The game's model in whose place it is seen.
    pub instead_of: String,
    /// Whether it stands on the ground: nothing of it goes below then.
    is_on_the_ground: bool,
    /// The block's own directions and its place in the world.
    matrix: [[f32; 3]; 4],
    /// How high the road of the game's block is at each point.
    road: Vec<f32>,
    /// The middle of its footprint, by x and z.
    middle: [f32; 2],
    /// How many points there are by z.
    wide: usize,
    far: Vec<LookPiece>,
    /// Of the game's own shape.
    triangles: usize,
    /// The way its road goes.
    turn: u8,
    /// Which form of which block it is.
    form: (BlockName, bool),
    /// That, in the picture's light.
    base: RefCell<Option<LiftedBase>>,
}

impl Stand {
    /// # Errors
    /// In words: the game's files can't be read, or the block fits on no such track.
    pub fn new(game: Game<'_>, block: &MadeBlock, place: Place) -> Result<Self, String> {
        let course = Course::new(game, place, None, BEFORE).map_err(|e| e.to_string())?;
        let env = block.base.environment;
        let piece = game.tracks.catalog.env(env).pieces.get(&block.base.id);
        let piece = piece.ok_or("there is no such block")?;
        let [ground, raised] = forms(env, piece);
        let is_raised = place.is_raised && raised.is_some();
        let form = if is_raised { raised } else { ground };
        let form = form.ok_or("it has no form at this height")?;
        let read = |path: &str| match game.vfs.read_path(path) {
            Ok(b) => Ok(b.into_owned()),
            Err(e) => Err(format!("{path}: {e}")),
        };
        let pieces = |model: &str| {
            let path = model_file(model);
            let file = read(&path)?;
            let file = Nsbmd::parse(&file).map_err(|e| format!("{path}: {e}"))?;
            look_pieces(&file).map_err(|e| format!("{path}: {e}"))
        };
        let path = collision_file(&form.model);
        let driven = Hzc::parse(&read(&path)?).map_err(|e| format!("{path}: {e}"))?;
        let placed = &course.track.placement.pieces[course.piece];
        let matrix = placed.matrix.to_f64().map(|r| r.map(|v| v as f32));
        let points = points_of(block);
        Ok(Self {
            instead_of: model_file(&placed.model).to_ascii_lowercase(),
            piece: course.piece,
            is_on_the_ground: form.is_on_the_ground,
            matrix,
            road: points.iter().map(|p| height_of(&driven, *p)).collect(),
            middle: match (points.first(), points.last()) {
                (Some(a), Some(b)) => [0, 1].map(|i| (a[i] + b[i]) / 2.0),
                _ => [0.0; 2],
            },
            wide: usize::from(block.cells[1]) * FIELDS + 1,
            // Not every block has one for the distance.
            far: pieces(&low_model(&form.model)).unwrap_or_default(),
            triangles: driven.triangles.len(),
            turn: place.turn,
            form: (block.base, is_raised),
            base: RefCell::new(None),
            track: course.track,
        })
    }

    /// The look of the block with these heights, and how much there is to draw and to drive on.
    ///
    /// # Errors
    /// In words: it has too many pieces, or a file is missing.
    pub fn look(
        &self,
        block: &MadeBlock,
        own: Option<&OwnBlock>,
        colours: (RaceConfig, Rgb5),
        catalog: &Catalog,
        read: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Result<(RenderModel, Counts), String> {
        let lift = Lift::new(block.cells, &block.heights).map_err(|e| e.to_string())?;
        let mut base = self.base.borrow_mut();
        let base = match &mut *base {
            Some(base) => base,
            none => {
                let (name, is_raised) = self.form;
                let mut base = LiftedBase::new(name, is_raised, catalog, colours, read)?;
                base.turn = self.turn;
                none.insert(base)
            }
        };
        let model = base.model(&block.recipe(), read)?;
        let near = model.meshes.iter().map(|m| m.primitives.len()).sum();
        let far = lift_look(&self.far, &lift.for_the_distance(), self.is_on_the_ground);
        let far = far.map_or(0, |f| f.len());
        // For both heights, where the game has only one shape.
        let shape = own.and_then(|o| {
            let raised = o.raised.shape.as_ref().filter(|_| !self.is_on_the_ground);
            raised.or(o.ground.shape.as_ref())
        });
        let triangles = shape.map_or(self.triangles, |s| s.mesh().triangles.len());
        Ok((model, [near, far, triangles]))
    }

    fn world(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let m = &self.matrix;
        std::array::from_fn(|k| m[3][k] + x * m[0][k] + y * m[1][k] + z * m[2][k])
    }

    /// How high a point is in this form, in metres above where the game's block has its road.
    fn lifted(&self, cm: i16) -> f32 {
        let cm = if self.is_on_the_ground { cm.max(0) } else { cm };
        f32::from(cm) / 100.0
    }

    /// Where the points of the block are in the picture.
    pub fn points(&self, block: &MadeBlock) -> Vec<[f32; 3]> {
        let all = points_of(block).into_iter().zip(&self.road);
        let all = all.zip(block.heights.iter());
        all.map(|(([x, z], road), cm)| self.world([x, road + self.lifted(*cm), z]))
            .collect()
    }

    /// How many points there are by z.
    pub fn wide(&self) -> usize {
        self.wide
    }

    /// One metre up from there.
    pub fn up(&self) -> [f32; 3] {
        self.matrix[1]
    }

    /// The middle of the block on its road.
    pub fn middle(&self) -> [f32; 3] {
        let [x, z] = self.middle;
        self.world([x, self.road[self.road.len() / 2], z])
    }

    /// Pairs of points beside each other: the net over the block. `ends`: whether it is a border at which a road ends.
    pub fn net<'a>(&'a self, ends: &'a Ends) -> impl Iterator<Item = (usize, usize, bool)> + 'a {
        let (n, wide) = (self.road.len(), self.wide);
        let long = n / wide;
        let along = (0..n).filter(move |i| i % wide + 1 < wide).map(move |i| {
            let is_border = i / wide == 0 || i / wide + 1 == long;
            (i, i + 1, is_border)
        });
        let across = (0..n - wide).map(move |i| {
            let is_border = i % wide == 0 || i % wide + 1 == wide;
            (i, i + wide, is_border)
        });
        along
            .chain(across)
            .map(|(a, b, is_border)| (a, b, is_border && ends.has(a) && ends.has(b)))
    }

    /// Where a car was, on this track: the cars come from others, with a longer or a shorter way to the block.
    pub fn on_its_way(&self, m: &Moment) -> [f32; 3] {
        let p = &self.track.placement.pieces[self.piece];
        let [x, y, z] = p.cell.map(f32::from);
        let [along, up, aside] = m.at.map(|v| v as f32 / 4096.0);
        [
            x * CELL + aside,
            y * 8.0 + up,
            z * CELL + CELL / 2.0 - along,
        ]
    }
}

/// The points of a block in its own directions, in metres.
fn points_of(block: &MadeBlock) -> Vec<[f32; 2]> {
    let [nx, nz] = block.cells.map(|c| usize::from(c) * FIELDS);
    let step = CELL / FIELDS as f32;
    let from = [CELL / 2.0 - CELL * f32::from(block.cells[0]), -CELL / 2.0];
    (0..=nx)
        .flat_map(|i| (0..=nz).map(move |j| [i, j]))
        .map(|[i, j]| [from[0] + i as f32 * step, from[1] + j as f32 * step])
        .collect()
}

/// How high what is driven on is there: the lowest face that looks up and is not below the block. 0, if there is none.
fn height_of(mesh: &Hzc, [x, z]: [f32; 2]) -> f32 {
    // Not on the very border, where a point would lie in no face.
    let inside = |v: f32| v - v.signum() * 0.02;
    let (x, z) = (inside(x), inside(z));
    let m = |v: i32| v as f32 / 4096.0;
    let heights = mesh.triangles.iter().filter_map(|t| {
        let [a, b, c] = t.map(|c| mesh.vertices[usize::from(c)].map(m));
        let cross = (b[0] - a[0]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[0] - a[0]);
        if cross > -1e-4 {
            // Its front looks down, or to a side.
            return None;
        }
        let of =
            |p: [f32; 3], q: [f32; 3]| ((p[0] - x) * (q[2] - z) - (p[2] - z) * (q[0] - x)) / cross;
        let (u, v, w) = (of(b, c), of(c, a), of(a, b));
        let is_in = [u, v, w].iter().all(|s| *s >= -1e-3);
        let y = u * a[1] + v * b[1] + w * c[1];
        (is_in && y > -0.3).then_some(y)
    });
    let lowest = heights.fold(f32::MAX, f32::min);
    if lowest == f32::MAX { 0.0 } else { lowest }
}
