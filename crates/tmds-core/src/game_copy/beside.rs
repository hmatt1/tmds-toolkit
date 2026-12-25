//! Blocks of one's own **beside** the game's, in a copy: a free number, a row in the catalogue, files with new names, and an icon. No program code changes.
//!
//! **A copy made with this cannot become a patch** ([`super::GameCopy::patch`] refuses): the game's own catalogue and its pictures of the blocks are changed, and would be in it.

use std::sync::Arc;

use super::{Change, CopyError};
use crate::blocks::{BlockName, OwnBlock, Part};
use crate::graphics2d::{CellBank, Palette, block_icon_image, images, load_palette};
use crate::pieces::{
    Catalog, Environment, PieceList, Row, collision_file, free_slot, low_model, model_file,
    with_pillars, with_row,
};
use crate::rom::Rom;
use crate::vfs::Vfs;

/// What a copy with more blocks needs, for [`super::GameCopy::with_new`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Beside {
    pub changes: Vec<Change>,
    pub added: Vec<Change>,
    /// The number that each block has got, in the order in which they were given.
    pub names: Vec<BlockName>,
}

/// An icon is 32 x 32 pixels of one byte, in tiles of 8 x 8.
const ICON: usize = 32;
/// Where the tiles begin in an `.NCGR` file: behind the headers of file, block and characters.
const TILES: usize = 48;

/// Numbers that the program knows by itself, though no catalogue has them: checkpoints of Stadium.
fn is_known_to_the_program(environment: Environment, id: u8, catalog: &Catalog) -> bool {
    id == 0 || id == u8::MAX || !catalog.env(environment).roles_of(id).is_empty()
}

/// These blocks beside those that they stand for: with the same footprint and the same cost, in the same folder of the editor. What a block has nothing of its own for is a second
/// time what the game has.
///
/// # Errors
/// [`CopyError::CannotAdd`]: the block has a role, or pillars and no raised shape of its own, or there is no room in its folder, or no number left.
pub fn beside(
    rom: &Rom<'_>,
    vfs: &Vfs<'_>,
    catalog: &Catalog,
    blocks: &[Arc<OwnBlock>],
) -> Result<Beside, CopyError> {
    beside_as(rom, vfs, catalog, blocks, &[])
}

/// The same, each block with the number that is given for it (`numbers.rs`).
pub(super) fn beside_as(
    rom: &Rom<'_>,
    vfs: &Vfs<'_>,
    catalog: &Catalog,
    blocks: &[Arc<OwnBlock>],
    given: &[u8],
) -> Result<Beside, CopyError> {
    let mut out = Beside::default();
    let mut catalog = catalog.clone();
    for (nth, block) in blocks.iter().enumerate() {
        let (environment, id) = (block.environment, block.stands_for);
        let name = BlockName { environment, id };
        let cannot = |why| CopyError::CannotAdd(name, why);
        let of = catalog.env(environment);
        let piece = of
            .pieces
            .get(&id)
            .filter(|p| p.list == PieceList::TopFolder);
        let piece = piece.ok_or(CopyError::NoSuchBlock(name))?.clone();
        if !of.roles_of(id).is_empty() {
            return Err(cannot(
                "start, finish and checkpoints are known to the program by their numbers",
            ));
        }
        // Rally's 0x2d has other pillars above a 0x39, which is loaded before all others: by these numbers.
        if environment == Environment::Rally && [0x2d, 0x39].contains(&id) {
            return Err(cannot("the program knows it by its number"));
        }
        // Two blocks with one shape are one kind on a track of the toolkit, and count as neighbours there. In the game they are two numbers. Only pillars could tell.
        let is_like = |b: &Arc<OwnBlock>| {
            (b.environment, b.stands_for, &b.raised.shape) == (environment, id, &block.raised.shape)
        };
        if piece.combo_parts.is_some()
            && (block.raised.shape.is_none() || blocks[..nth].iter().any(is_like))
        {
            return Err(cannot(
                "one with pillars needs a raised shape of its own, which no other one has",
            ));
        }
        let ground = piece.ground_model(environment);
        let raised = piece.raised_models(environment);
        if raised.len() > 1 {
            return Err(cannot("the program knows the balloons by their names"));
        }

        // A number whose icon has room for a picture.
        let icons = format!(
            "Graphics/2DSprites/Common/{}",
            block_icon_image(environment)
        );
        let cells = vfs.read_path(&format!("{icons}.ncer"))?;
        let cells =
            CellBank::parse(&cells).map_err(|_| cannot("the game's icons cannot be read"))?;
        let place = |id: u8| {
            let cell = cells.cells().get(usize::from(id))?;
            let (at, len) = cell.tile_range();
            (cell.objs().len() == 1 && len as usize == ICON * ICON).then_some(TILES + at as usize)
        };
        let free = (1..u8::MAX).rev().find(|n| {
            given.get(nth).is_none_or(|g| g == n)
                && !of.pieces.contains_key(n)
                && !is_known_to_the_program(environment, *n, &catalog)
                && place(*n).is_some()
        });
        let number = free.ok_or(cannot("there is no number left"))?;
        let (folder, slot) = free_slot(of, id).ok_or(cannot("its folder in the editor is full"))?;

        // Files with new names, by the number: so two blocks never have the same.
        let dir = format!("Tracks/{}/", environment.short_name());
        let new_name = |raised: bool| format!("Own{number:02X}{}", if raised { "Air" } else { "" });
        let mut names = [String::new(), String::new()];
        let has_one = piece.has_one_shape();
        let heights = [
            (&ground, &block.ground, false),
            (&raised.first().cloned(), &block.raised, true),
        ];
        for (model, part, is_raised) in heights {
            let Some(model) = model else { continue };
            // The one on the ground for both heights, as the game has it for such a block.
            if has_one && is_raised && ground.is_some() && piece.name1.is_some() {
                names[1] = names[0].clone();
                continue;
            }
            let i = usize::from(is_raised || piece.name1.is_none());
            if !names[i].is_empty() {
                continue;
            }
            names[i] = new_name(i == 1);
            let new = format!("{dir}{}", names[i]);
            add_files(vfs, &mut out.added, model, &new, part)?;
        }

        // The row, and with it the catalogue as the next block finds it.
        let row = Row {
            id: number,
            shape_id: piece.shape_id,
            cost: piece.cost,
            env_cost: piece.env_cost,
            names,
        };
        let layout = environment.layout_path();
        let chunk = current(vfs, &out.changes, &layout)?;
        let chunk = with_row(&chunk, folder, slot, &row)
            .map_err(|_| cannot("the game's catalogue cannot be read"))?;
        put(&mut out.changes, &layout, chunk);

        // Its pillars are those of the block that it stands for.
        if let Some([first, ..]) = piece.combo_parts {
            let path = environment.piece_data_path();
            let count = of
                .pieces
                .values()
                .filter(|p| p.combo_parts.is_some())
                .count();
            let chunk = with_pillars(&current(vfs, &out.changes, &path)?, count, number, first);
            put(
                &mut out.changes,
                &path,
                chunk.map_err(|_| cannot("the game's catalogue cannot be read"))?,
            );
        }

        let picture = format!("{icons}.ncgr");
        let mut tiles = current(vfs, &out.changes, &picture)?;
        let nth = out
            .names
            .iter()
            .filter(|n| n.environment == environment)
            .count()
            + 1;
        if let (Some(from), Some(to)) = (place(id), place(number)) {
            let icon = tiles.get(from..from + ICON * ICON).map(<[u8]>::to_vec);
            let icon = icon.ok_or(cannot("the game's icons cannot be read"))?;
            let icon = marked(
                icon,
                nth,
                &palette(rom, vfs, environment).ok_or(cannot("the game's icons cannot be read"))?,
            );
            tiles[to..to + ICON * ICON].copy_from_slice(&icon);
        }
        put(&mut out.changes, &picture, tiles);

        out.names.push(BlockName {
            environment,
            id: number,
        });
        // Read again as the game would, for the next one: the number is taken, and the place in the folder.
        catalog = with_changes(vfs, &catalog, &out.changes)
            .ok_or(cannot("the new catalogue cannot be read"))?;
    }
    Ok(out)
}

/// The catalogue that a game with these files has.
fn with_changes(vfs: &Vfs<'_>, old: &Catalog, changes: &[Change]) -> Option<Catalog> {
    let read = |path: String| current(vfs, changes, &path).ok();
    let layouts: Option<Vec<_>> = Environment::ALL
        .into_iter()
        .map(|e| read(e.layout_path()))
        .collect();
    let data: Option<Vec<_>> = Environment::ALL
        .into_iter()
        .map(|e| read(e.piece_data_path()))
        .collect();
    let (layouts, data) = (layouts?, data?);
    let shop = read(crate::pieces::BLOCK_SHOP_PATH.to_owned())?;
    let l: Vec<&[u8]> = layouts.iter().map(Vec::as_slice).collect();
    let d: Vec<&[u8]> = data.iter().map(Vec::as_slice).collect();
    Catalog::from_chunks(old.code.clone(), &l, &d, &shop).ok()
}

fn current(vfs: &Vfs<'_>, changes: &[Change], path: &str) -> Result<Vec<u8>, CopyError> {
    let there = changes.iter().find(|c| c.path == path);
    Ok(match there {
        Some(c) => c.bytes.clone(),
        None => vfs.read_path(path)?.into_owned(),
    })
}

fn put(changes: &mut Vec<Change>, path: &str, bytes: Vec<u8>) {
    match changes.iter_mut().find(|c| c.path == path) {
        Some(c) => c.bytes = bytes,
        None => changes.push(Change {
            path: path.to_owned(),
            bytes,
        }),
    }
}

/// Model, model for the distance and shape under a new name: the block's own, or the game's a second time.
fn add_files(
    vfs: &Vfs<'_>,
    added: &mut Vec<Change>,
    model: &str,
    new: &str,
    part: &Part,
) -> Result<(), CopyError> {
    let far = part.far.as_ref().or(part.look.as_ref());
    let own = [
        (
            collision_file(model),
            collision_file(new),
            part.shape.as_ref().map(|s| s.bytes().to_vec()),
        ),
        (
            model_file(model),
            model_file(new),
            part.look.as_ref().and_then(super::blocks::look_for_a_ds),
        ),
        (
            model_file(&low_model(model)),
            model_file(&low_model(new)),
            far.and_then(super::blocks::look_for_a_ds),
        ),
    ];
    for (games, path, own) in own {
        let bytes = match own {
            Some(bytes) => bytes,
            // Not every block has a model for the distance.
            None if vfs.find(&games).is_none() => continue,
            None => vfs.read_path(&games)?.into_owned(),
        };
        added.push(Change { path, bytes });
    }
    Ok(())
}

fn palette(rom: &Rom<'_>, vfs: &Vfs<'_>, environment: Environment) -> Option<Palette> {
    let name = block_icon_image(environment);
    let entry = images().into_iter().find(|e| e.name == name)?;
    let source = &entry.palettes.first()?.source;
    load_palette(rom, vfs, source, crate::graphics2d::Depth::Eight).ok()
}

/// The icon with a number in a corner, so that one can tell the two apart. A look of one's own will have a picture of its own one day.
fn marked(mut icon: Vec<u8>, number: usize, palette: &Palette) -> Vec<u8> {
    // 3 x 5 pixels for each figure, a row in three bits.
    const FIGURES: [[u8; 5]; 10] = [
        [7, 5, 5, 5, 7],
        [2, 6, 2, 2, 7],
        [7, 1, 7, 4, 7],
        [7, 1, 7, 1, 7],
        [5, 5, 7, 1, 1],
        [7, 4, 7, 1, 7],
        [7, 4, 7, 5, 7],
        [7, 1, 1, 1, 1],
        [7, 5, 7, 5, 7],
        [7, 5, 7, 1, 7],
    ];
    // Colour 0 is seen through.
    let light = |i: &u8| palette.rgb(*i).iter().map(|c| u32::from(*c)).sum::<u32>();
    let bright = (1..=u8::MAX).max_by_key(light).unwrap_or(1);
    let dark = (1..=u8::MAX).min_by_key(light).unwrap_or(1);
    let mut set = |x: usize, y: usize, colour: u8| {
        icon[(y / 8 * 4 + x / 8) * 64 + y % 8 * 8 + x % 8] = colour;
    };
    for y in 0..14 {
        for x in 0..10 {
            set(ICON - 10 + x, ICON - 14 + y, dark);
        }
    }
    for (y, row) in FIGURES[number % 10].iter().enumerate() {
        for x in (0..3).filter(|x| row >> (2 - x) & 1 == 1) {
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                set(ICON - 8 + 2 * x + dx, ICON - 12 + 2 * y + dy, bright);
            }
        }
    }
    icon
}
