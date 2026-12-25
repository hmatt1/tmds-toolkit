//! Blocks of one's own on a track (`docs/studio/own-blocks.md` 3.1): which piece wears one, and what the car drives on there.
//!
//! **The rules of this file decide drives:** how kinds are made and numbered, how neighbours are counted by them and how their shapes are
//! called. A stored drive hangs on them as it does on [`crate::ghosts::TrackLayout`]. They cannot be changed.

use std::sync::Arc;

use super::{Placement, TrackError};
use crate::blocks::{Look, OwnBlock, Part, Shape};
use crate::pieces::{Environment, collision_file};

/// Which pieces of a track wear which block of one's own.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wears {
    blocks: Vec<Arc<OwnBlock>>,
    /// By the piece's place in the file, an index into `blocks`. Pieces behind its end wear none.
    of: Vec<Option<usize>>,
}

impl Wears {
    /// `of`: for each piece in the order of the file its place in `blocks`.
    pub fn new(blocks: Vec<Arc<OwnBlock>>, of: Vec<Option<usize>>) -> Self {
        Self { blocks, of }
    }

    /// Every piece that wears none yet wears the first of these blocks that stands for its number. `ids`: of all pieces in the order of the file.
    pub fn add_in_place(&mut self, blocks: &[Arc<OwnBlock>], environment: Environment, ids: &[u8]) {
        let first = self.blocks.len();
        self.of.resize(ids.len(), None);
        for (wears, id) in self.of.iter_mut().zip(ids) {
            let stands_here =
                |b: &Arc<OwnBlock>| (b.environment, b.stands_for) == (environment, *id);
            *wears = wears.or_else(|| Some(first + blocks.iter().position(stands_here)?));
        }
        self.blocks.extend_from_slice(blocks);
    }

    pub fn is_empty(&self) -> bool {
        self.of.iter().all(Option::is_none)
    }

    pub(super) fn at(&self, file_index: usize) -> Option<usize> {
        self.of.get(file_index).copied().flatten()
    }

    pub(super) fn block(&self, i: usize) -> Option<&Arc<OwnBlock>> {
        self.blocks.get(i)
    }
}

/// What the pieces that wear a block are driven on as. **Two blocks with the same shapes, as far as a car meets them on this track, are one kind.**
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kind {
    /// The number of the game's block.
    pub stands_for: u8,
    /// `None`: the block has none, or no piece of it on this track is driven on it.
    pub ground: Option<Shape>,
    pub raised: Option<Shape>,
}

impl Kind {
    pub fn sums(&self) -> KindSums {
        let sum = |s: &Option<Shape>| s.as_ref().map_or(KindSums::NONE, Shape::sum);
        KindSums {
            stands_for: self.stands_for,
            ground: sum(&self.ground),
            raised: sum(&self.raised),
        }
    }
}

/// A kind by the checksums of its shapes, as it is in a track's fingerprint and in a ghost's file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KindSums {
    /// The number of the game's block.
    pub stands_for: u8,
    /// [`Shape::sum`], or [`KindSums::NONE`] where it is driven on the game's shape, or on none on this track.
    pub ground: [u8; 20],
    pub raised: [u8; 20],
}

impl KindSums {
    pub const NONE: [u8; 20] = [0; 20];
    /// Bytes of one.
    pub const LEN: usize = 41;

    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let mut out = [self.stands_for; Self::LEN];
        out[1..21].copy_from_slice(&self.ground);
        out[21..].copy_from_slice(&self.raised);
        out
    }

    /// Some behind each other. `None` if there is anything else, one twice, or one without any shape: that is the game's block.
    pub fn read_all(bytes: &[u8]) -> Option<Vec<Self>> {
        let (all, rest) = bytes.as_chunks::<{ Self::LEN }>();
        let mut out: Vec<Self> = Vec::with_capacity(all.len());
        for b in all {
            let sum = |at: usize| std::array::from_fn(|i| b[at + i]);
            let kind = Self {
                stands_for: b[0],
                ground: sum(1),
                raised: sum(21),
            };
            let is_none = (kind.ground, kind.raised) == (Self::NONE, Self::NONE);
            if is_none || out.contains(&kind) {
                return None;
            }
            out.push(kind);
        }
        rest.is_empty().then_some(out)
    }

    /// This block with the shapes of the kind and no other, if it has them. What it has besides is left out: no piece of the track is driven on that.
    pub fn found_in(&self, block: &Arc<OwnBlock>) -> Option<Arc<OwnBlock>> {
        if block.stands_for != self.stands_for {
            return None;
        }
        let mut fitted = OwnBlock::clone(block);
        for (part, sum) in [
            (&mut fitted.ground, self.ground),
            (&mut fitted.raised, self.raised),
        ] {
            if sum == Self::NONE {
                part.shape = None;
            } else if part.shape.as_ref().map(Shape::sum) != Some(sum) {
                return None;
            }
        }
        Some(if fitted == **block {
            Arc::clone(block)
        } else {
            Arc::new(fitted)
        })
    }
}

/// What a track has of one's own.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OwnPieces {
    pub(super) wears: Wears,
    pub(super) kinds: Vec<Kind>,
}

impl OwnPieces {
    /// The own kinds. A piece's [`super::PlacedPiece::kind`] counts them from 1.
    pub fn kinds(&self) -> &[Kind] {
        &self.kinds
    }

    /// The blocks, whether they are driven on or only seen.
    pub fn blocks(&self) -> &[Arc<OwnBlock>] {
        &self.wears.blocks
    }

    pub fn wears(&self) -> &Wears {
        &self.wears
    }
}

/// A piece as far as its kind depends on it, in the order of the race.
pub(crate) struct Worn {
    /// Its place in [`Wears`]'s blocks.
    pub block: Option<usize>,
    /// Whether it is driven on as the raised one: it stands raised, and the block has a shape of its own for that.
    pub raised: bool,
}

/// The kinds of a track, and that of each piece: 0 for the game's block.
pub(super) fn kinds(wears: &Wears, pieces: &[Worn]) -> (Vec<Kind>, Vec<u8>) {
    let of_block = |i: usize, [on_ground, raised]: [bool; 2]| -> Option<Kind> {
        let block = wears.block(i)?;
        let kind = Kind {
            stands_for: block.stands_for,
            ground: block.ground.shape.clone().filter(|_| on_ground),
            raised: block.raised.shape.clone().filter(|_| raised),
        };
        (kind.ground.is_some() || kind.raised.is_some()).then_some(kind)
    };
    numbered(wears.blocks.len(), &of_block, pieces)
}

/// [`kinds`] of blocks whose shapes nobody has made, by their checksums. **The same rule:** two shapes with the same checksum are the same.
pub(crate) fn kinds_by_sums(blocks: &[KindSums], pieces: &[Worn]) -> (Vec<KindSums>, Vec<u8>) {
    let of_block = |i: usize, [on_ground, raised]: [bool; 2]| -> Option<KindSums> {
        let block = blocks.get(i)?;
        let met = |sum: [u8; 20], is_met: bool| if is_met { sum } else { KindSums::NONE };
        let kind = KindSums {
            stands_for: block.stands_for,
            ground: met(block.ground, on_ground),
            raised: met(block.raised, raised),
        };
        ((kind.ground, kind.raised) != (KindSums::NONE, KindSums::NONE)).then_some(kind)
    };
    numbered(blocks.len(), &of_block, pieces)
}

/// `of_block`: what a block is driven on as, if a piece with it stands on the ground, and if one is raised.
fn numbered<K: PartialEq + Clone>(
    count: usize,
    of_block: &dyn Fn(usize, [bool; 2]) -> Option<K>,
    pieces: &[Worn],
) -> (Vec<K>, Vec<u8>) {
    let of_block = |i: usize| {
        let is_met = |raised: bool| {
            let mut all = pieces.iter();
            all.any(|p| p.block == Some(i) && p.raised == raised)
        };
        of_block(i, [is_met(false), is_met(true)])
    };
    let of_block: Vec<Option<K>> = (0..count).map(of_block).collect();
    let mut all: Vec<K> = Vec::new();
    let numbers = pieces.iter().map(|p| {
        let Some(kind) = p.block.and_then(|i| of_block[i].as_ref()) else {
            return 0;
        };
        let at = all.iter().position(|k| k == kind).unwrap_or_else(|| {
            all.push(kind.clone());
            all.len() - 1
        });
        // At most one for each of 127 pieces.
        at as u8 + 1
    });
    let numbers = numbers.collect();
    (all, numbers)
}

const OWN: &str = "own-";
/// Before the checksum of a look. No number of a kind.
const LOOK: &str = "own-look-";

fn look_name(model: &str, look: &Look) -> String {
    let sum: String = look.sum()[..8].iter().map(|b| format!("{b:02x}")).collect();
    match model.rsplit_once('/') {
        Some((folder, _)) => format!("{folder}/{LOOK}{sum}"),
        None => format!("{LOOK}{sum}"),
    }
}

/// Whether a model's name is that of a look of one's own.
pub(super) fn is_own_look(model: &str) -> bool {
    model
        .rsplit('/')
        .next()
        .is_some_and(|n| n.starts_with(LOOK))
}

/// Gives a piece the look of the block it wears. Without one for the distance the near one is shown there, too.
pub(super) fn dress(wears: &Wears, p: &Worn, model: &mut String, low: &mut Option<String>) {
    let Some(part) = p
        .block
        .and_then(|i| wears.block(i))
        .map(|b| b.part(p.raised))
    else {
        return;
    };
    let far = part.far.as_ref().map(|l| look_name(model, l));
    if let Some(near) = &part.look {
        *low = far;
        *model = look_name(model, near);
    } else if far.is_some() {
        *low = far;
    }
}

/// What the shape of a kind is called: as the game calls the block's, with `own-n-` in front. So names are shared among one kind as they are in the
/// game, and never between two.
pub(super) fn shape_name(model: &str, kind: u8) -> String {
    match (kind, model.rsplit_once('/')) {
        (0, _) => model.to_owned(),
        (n, Some((folder, name))) => format!("{folder}/{OWN}{n}-{name}"),
        (n, None) => format!("{OWN}{n}-{model}"),
    }
}

/// What a person should know who has blocks of one's own with pillars.
///
/// **Pillars always have the names that the game gives them,** whatever their block wears: so it is in the real game, where a block that was added beside another one was seen to share
/// its pillars' meshes. A mesh can only be in one place, and the variant counts neighbours of one kind only.
pub const PILLARS_NOTE: &str = "Its pillars are the game's. Where raised blocks with the same pillars stand side by side, one of them can lose a pillar, and a car drives through it. The game itself has that between some of its blocks.";

/// Where a shape comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShapeSource<'a> {
    Own(&'a Shape),
    /// This file of the game.
    Game(String),
}

impl Placement {
    /// Where the shape with this name is ([`super::PlacedPiece::collision_name`], or a pillar's). **Whoever needs the shapes of a track asks here,** never the game's
    /// files by a name of their own making.
    pub fn shape_source(&self, name: &str) -> ShapeSource<'_> {
        let Some((folder, file)) = name.rsplit_once('/') else {
            return ShapeSource::Game(collision_file(name));
        };
        let own = file.strip_prefix(OWN).and_then(|r| r.split_once('-'));
        let own = own.and_then(|(n, model)| Some((n.parse::<usize>().ok()?, model)));
        let Some((number, model)) = own else {
            return ShapeSource::Game(collision_file(name));
        };
        let is_it = |p: &&super::PlacedPiece| {
            let theirs = p.collision_name.as_deref();
            theirs.is_some_and(|n| n.eq_ignore_ascii_case(name))
        };
        let piece = self.pieces.iter().find(is_it);
        let kind = number.checked_sub(1).and_then(|i| self.own.kinds.get(i));
        let shape = piece.zip(kind).and_then(|(p, k)| {
            let shape = if p.is_on_raised_shape {
                &k.raised
            } else {
                &k.ground
            };
            shape.as_ref()
        });
        // Where the kind has none it is driven on the game's.
        shape.map_or_else(
            || ShapeSource::Game(collision_file(&format!("{folder}/{model}"))),
            ShapeSource::Own,
        )
    }

    /// The look of one's own with this name ([`super::PlacedPiece::model`] or `low_model`), and the block it is of. `None`: it is a model of the game. The name has a checksum of
    /// the look in it, so whoever keeps models by their names never shows an old one.
    pub fn own_look(&self, model: &str) -> Option<(&Arc<OwnBlock>, &Look)> {
        if !is_own_look(model) {
            return None;
        }
        let looks = self.own.wears.blocks.iter().flat_map(|b| {
            let parts = [&b.ground, &b.raised].into_iter();
            let looks = parts.flat_map(|p| p.look.iter().chain(&p.far));
            looks.map(move |l| (b, l))
        });
        let is_it = |l: &Look| look_name(model, l).eq_ignore_ascii_case(model);
        looks.into_iter().find(|(_, l)| is_it(l))
    }

    /// The block of one's own that a piece wears, and its part for the height at which the piece stands: that can have a look, a shape, both or neither. **Whoever wants to know what is
    /// somebody's own on a track asks here.**
    pub fn own_part(&self, p: &super::PlacedPiece) -> Option<(&Arc<OwnBlock>, &Part)> {
        let block = self.own.wears.block(p.wears?)?;
        Some((block, block.part(p.is_on_raised_shape)))
    }

    /// Which of the game's three balloons a car can drive on here, 0 to 2: 0 where there is none, or where it has a shape of one's own.
    pub fn balloon_driven_on(&self) -> u8 {
        let names = self
            .pieces
            .iter()
            .filter_map(|p| p.collision_name.as_deref());
        let variants = names.filter_map(|n| match self.shape_source(n) {
            ShapeSource::Game(file) => balloon_variant(file.strip_suffix(".hzc")?),
            ShapeSource::Own(_) => None,
        });
        variants.max().unwrap_or(0)
    }

    /// The balloons it was placed with ([`super::PlaceOptions::balloon_variant`]), as far as it has any.
    pub(crate) fn balloons_placed(&self) -> u8 {
        let names = self
            .pieces
            .iter()
            .filter_map(|p| p.collision_name.as_deref());
        // Without the variant for neighbours, `<digit>_dup`, and without what an own kind has in front.
        let names = names.filter_map(|n| n.get(..n.len().checked_sub(5)?));
        let names = names.map(|n| {
            let file = n.rsplit('/').next().unwrap_or(n);
            let own = file.strip_prefix(OWN).and_then(|r| r.split_once('-'));
            own.map_or(file, |(_, model)| model)
        });
        names.filter_map(balloon_variant).max().unwrap_or(0)
    }

    /// Whether a car drives on anything here that is not the game's. A track that only looks different is still the same track.
    pub fn has_own_ground(&self) -> bool {
        !self.own.kinds.is_empty()
    }
}

/// Whether a piece may wear a block.
pub(super) fn check(
    wears: &Wears,
    environment: Environment,
    file_index: usize,
    id: u8,
    error: &dyn Fn(String) -> TrackError,
) -> Result<(), TrackError> {
    let Some(i) = wears.at(file_index) else {
        return Ok(());
    };
    let block = wears.block(i);
    let block = block.ok_or_else(|| error("it wears a block that is not there".into()))?;
    if (block.environment, block.stands_for) == (environment, id) {
        return Ok(());
    }
    Err(error(format!(
        "it wears a block that stands for {:#04x} in {}",
        block.stands_for,
        block.environment.name()
    )))
}

/// `balloon`, `balloonF`, `balloonFB`, and the same with zeppelins, at the end of a path: 0, 1, 2.
fn balloon_variant(model: &str) -> Option<u8> {
    let name = model.rsplit('/').next()?.to_ascii_lowercase();
    let mut words = ["balloon", "zeppelin"].iter();
    let rest = words.find_map(|w| name.strip_prefix(w))?;
    let i = ["", "f", "fb"].iter().position(|v| *v == rest)?;
    u8::try_from(i).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **Permanent.** Compared with the game's code and with the real game in `tmds-oracle`.
    #[test]
    fn names_of_shapes() {
        assert_eq!(
            shape_name("Tracks/ral/TurboAir", 2),
            "Tracks/ral/own-2-TurboAir"
        );
        assert_eq!(shape_name("Tracks/ral/TurboAir", 0), "Tracks/ral/TurboAir");
    }
}
