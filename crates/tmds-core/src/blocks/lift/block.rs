//! Which file of the game is lifted, and in which form it stands. **As permanent as the rule itself:** with another base, or without its sides, the same heights are another
//! shape.

use super::{LIFT_RULE, Lift, LiftError, lift_ground};
use crate::blocks::Shape;
use crate::hzc::Hzc;
use crate::pieces::{Catalog, Environment, Piece, collision_file};

/// One of the forms of a block, by rule 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Form {
    /// The game's model, whose shape and look are the base.
    pub model: String,
    /// It stands on the ground: nothing of it goes below, and its sides are closed. Else it is one level up at least.
    pub is_on_the_ground: bool,
}

/// The forms of a block, as an own block has them ([`crate::blocks::OwnBlock`]): the first one for the ground, the second one for raised. **One that is the same at both
/// heights has only the first,** and it counts as standing on the ground, since it does so on some tracks; but one that has no model for the ground at all is always
/// raised. Of the balloon and the zeppelin it is the first of the three.
pub fn forms(environment: Environment, piece: &Piece) -> [Option<Form>; 2] {
    let ground = piece.ground_model(environment).map(|model| Form {
        model,
        is_on_the_ground: piece.name1.is_some(),
    });
    let raised = piece.raised_models(environment).into_iter().next();
    let raised = raised.filter(|_| !piece.has_one_shape());
    [
        ground,
        raised.map(|model| Form {
            model,
            is_on_the_ground: false,
        }),
    ]
}

/// What is driven on of a lifted block, in the places where [`crate::blocks::OwnBlock`] has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lifted {
    /// On the ground, or at both heights.
    pub ground: Option<Shape>,
    pub raised: Option<Shape>,
    pub told: Told,
}

/// What the person has to know. **None of it is refused:** a rule that refuses more later would take the ground from drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Told {
    /// The highest place of the road, in centimetres above the level of the block, over all its forms. A block of the game can be 8 m high itself. Roofs that were out of
    /// reach before are not in it.
    pub highest: i32,
    /// The lowest one, below the level of the block if it is less than 0. What stands in the cell below may be in the way there.
    pub lowest: i32,
    /// Some of it that was low enough is so high now that the game does not find the block under the car: it looks in the layer in which the car is, one above and one below.
    pub is_too_high: bool,
    /// The road goes down into the block's own pillar, which reaches up to the level of the block. Only Rally has them, and there the road is some 3 m higher than that.
    pub is_in_its_pillar: bool,
}

/// How far above a layer the car may be, in centimetres: the game rounds to the nearest one, 8 m each, and the car itself is half a metre high.
const FOUND: i32 = 1150;
const LAYER: i32 = 800;

impl Told {
    fn look_at(&mut self, shape: &Shape, lift: &Lift, form: &Form, limit: i32) {
        let cm = |y: i32| (i64::from(y) * 100 / 4096) as i32;
        let lift = lift.for_form(form.is_on_the_ground);
        let mesh = shape.mesh();
        for t in &mesh.triangles {
            let [a, b, c] = t.map(|c| mesh.vertices[usize::from(c)]);
            let [u, v] = [b, c].map(|p| [p[0] - a[0], p[2] - a[2]].map(i64::from));
            // Its front looks up.
            if u[0] * v[1] - u[1] * v[0] >= 0 {
                continue;
            }
            for p in [a, b, c] {
                let before = cm(p[1] - lift.at(p[0], p[2]));
                // What was below the level already is no road, or stands in the ground.
                if before >= 0 {
                    self.lowest = self.lowest.min(cm(p[1]));
                }
                if before <= limit {
                    self.highest = self.highest.max(cm(p[1]));
                    self.is_too_high |= cm(p[1]) > limit;
                }
            }
        }
    }
}

/// A block of the game, lifted: the whole way from what somebody has passed on to the files that are driven on. `cm`: as in [`Lift::new`]. `read`: a file of the game by its
/// path.
///
/// # Errors
/// [`LiftError`]: another rule, no such block, other heights than its footprint has points, or what comes out is no shape.
pub fn lift_block(
    rule: u32,
    catalog: &Catalog,
    environment: Environment,
    block: u8,
    cm: &[i16],
    read: &dyn Fn(&str) -> Result<Vec<u8>, String>,
) -> Result<Lifted, LiftError> {
    if rule != LIFT_RULE {
        return Err(LiftError::Rule(rule));
    }
    let piece = catalog.env(environment).pieces.get(&block);
    let found = piece.and_then(|p| Some((p, catalog.shape(p)?)));
    let (piece, footprint) = found.ok_or(LiftError::NoSuchBlock(block))?;
    let lift = Lift::new([footprint.sx(), footprint.sz()], cm)?;
    let mut told = Told::default();
    let mut shapes = [None, None];
    for (to, form) in shapes.iter_mut().zip(forms(environment, piece)) {
        let Some(form) = form else {
            continue;
        };
        let path = collision_file(&form.model);
        let fail = |e: String| LiftError::File(path.clone(), e);
        let base = Hzc::parse(&read(&path).map_err(fail)?).map_err(|e| fail(e.to_string()))?;
        let shape = lift_ground(&base, &lift, form.is_on_the_ground)?;
        let limit = (i32::from(footprint.sy()) - 1) * LAYER + FOUND;
        let has_pillars = !form.is_on_the_ground && piece.combo_parts.is_some();
        told.look_at(&shape, &lift, &form, limit);
        told.is_in_its_pillar |= has_pillars && told.lowest < 0;
        *to = Some(shape);
    }
    let [ground, raised] = shapes;
    Ok(Lifted {
        ground,
        raised,
        told,
    })
}
