//! Whether the pictures of several blocks fit into a race of the real game together (`docs/studio/real-ds.md` 3.2).

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use tmds_core::nsbmd::{Nsbmd, Tex0, TexFormat};
use tmds_core::pieces::{Environment, model_file};

use super::nsbmd::ROOM;
use super::{BlockLook, Game};

/// The game has places for 96 pictures, and so many are empty in a race.
const PLACES: [usize; 3] = [45, 48, 38];
/// About how many bytes of colours are left there.
const COLOURS: [usize; 3] = [13_480, 10_528, 10_128];

/// Pictures that are not the game's, and what they take of its memory for pictures and for colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pictures {
    pub count: usize,
    pub bytes: usize,
    pub colours: usize,
}

impl Pictures {
    /// What a race of the game has left for all new blocks of a track.
    pub fn left(environment: Environment) -> Self {
        let e = environment.index();
        Self {
            count: PLACES[e],
            bytes: ROOM[e],
            colours: COLOURS[e],
        }
    }

    fn fit_into(self, there: Self) -> bool {
        self.count <= there.count && self.bytes <= there.bytes && self.colours <= there.colours
    }
}

/// Why some blocks cannot be in one copy of the game. The numbers are their places in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotTogether {
    /// The game goes by the name alone, and would show one of the two pictures on both. **The name can be a stranger's.**
    OneName { picture: String, blocks: [usize; 2] },
    /// What does not fit has no picture there, and nothing says so.
    TooMany(Pictures),
    /// One of its files cannot be read, or not one of the game's.
    Unread(String),
}

/// A picture as the game loads it: its form and size, what is in it, and its colours.
type Loaded = (u32, u32, Vec<u8>, Vec<u16>);

fn loaded(all: &Tex0, i: usize) -> Result<(Loaded, [usize; 2]), String> {
    /// Where in the file it lies, which says nothing of what it is.
    const PLACE: u32 = 0xFFFF;
    let t = &all.textures[i];
    let format = t.format();
    let palette = all.find_palette(&t.name.game_palette_name());
    let colours = palette.map(|p| all.palette_colors(p, format));
    let colours = colours.transpose().map_err(|e| e.to_string())?;
    let (texels, _) = all.image_bytes(t).map_err(|e| e.to_string())?;
    let size = match (palette, format) {
        (None, _) | (_, TexFormat::Direct) => 0,
        // Each begins at a multiple of 16.
        (Some(p), _) => all.game_palette_size(p, format).next_multiple_of(16),
    };
    let is = (t.image_param & !PLACE, t.extra_param, texels.to_vec());
    Ok((
        (is.0, is.1, is.2, colours.unwrap_or_default()),
        [t.game_size(), size],
    ))
}

/// The names of the pictures that every race of an environment has before its first block (`trackSceneLoad`).
fn before_the_blocks(
    environment: Environment,
    game: &Game<'_>,
) -> Result<BTreeSet<String>, String> {
    let ground = tmds_core::tracks::ground_name(environment);
    let mut out = BTreeSet::new();
    for path in [
        format!("tracks/{}/textureBatch", environment.short_name()),
        format!("misc/{ground}/{ground}"),
    ] {
        let path = model_file(&path).to_ascii_lowercase();
        let bytes = (game.read)(&path).ok_or_else(|| format!("the game has no {path}"))?;
        let file = Nsbmd::parse(&bytes).map_err(|e| e.to_string())?;
        let all = file.tex0.iter().flat_map(|t| &t.textures);
        out.extend(all.map(|t| t.name.to_text()));
    }
    Ok(out)
}

/// What the pictures of these blocks take in a race that has all of them. The same picture in several blocks, and near and in the distance, is there once.
///
/// # Errors
/// [`NotTogether`]: they cannot all be seen as they are.
pub fn pictures_together(
    environment: Environment,
    blocks: &[&[BlockLook]],
    game: &Game<'_>,
) -> Result<Pictures, NotTogether> {
    let games = before_the_blocks(environment, game).map_err(NotTogether::Unread)?;
    beside(environment, blocks, &games)
}

/// `games`: the names of what is loaded already.
pub(super) fn beside(
    environment: Environment,
    blocks: &[&[BlockLook]],
    games: &BTreeSet<String>,
) -> Result<Pictures, NotTogether> {
    let mut known: BTreeMap<String, (usize, Loaded)> = BTreeMap::new();
    let mut sum = Pictures::default();
    for (at, look) in blocks
        .iter()
        .enumerate()
        .flat_map(|(at, all)| all.iter().map(move |l| (at, l)))
    {
        let file = Nsbmd::parse(&look.bytes).map_err(|e| NotTogether::Unread(e.to_string()))?;
        let Some(all) = &file.tex0 else { continue };
        for (i, t) in all.textures.iter().enumerate() {
            let name = t.name.to_text();
            // Only named there, and found by that.
            if games.contains(&name) {
                continue;
            }
            let (this, [bytes, colours]) = loaded(all, i).map_err(NotTogether::Unread)?;
            match known.entry(name) {
                Entry::Vacant(v) => {
                    v.insert((at, this));
                    sum.count += 1;
                    sum.bytes += bytes;
                    sum.colours += colours;
                }
                Entry::Occupied(o) if o.get().1 != this => {
                    return Err(NotTogether::OneName {
                        blocks: [o.get().0, at],
                        picture: o.key().clone(),
                    });
                }
                Entry::Occupied(_) => {}
            }
        }
    }
    match sum.fit_into(Pictures::left(environment)) {
        true => Ok(sum),
        false => Err(NotTogether::TooMany(sum)),
    }
}
