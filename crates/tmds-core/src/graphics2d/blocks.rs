//! The track editor's pictures of the pieces (`docs/formats/graphics-2d.md` 3.5).

use super::{Artwork, Graphics2dError, Image, Palette, PaletteSource, images, load_palette};
use crate::pieces::Environment;
use crate::rom::Rom;
use crate::vfs::Vfs;

/// In the editor's folders this number stands for another folder, not for a piece.
const FOLDER: u8 = 255;

/// The catalogue name ([`super::ImageEntry::name`]) of an environment's icons.
pub fn block_icon_image(env: Environment) -> &'static str {
    match env {
        Environment::Stadium => "Editor/Cell/StadiumBlocks",
        Environment::Desert => "Editor/Cell/DesertBlocks",
        Environment::Rally => "Editor/Cell/RallyBlocks",
    }
}

/// The cell that `editorUiShowFolder` shows for a piece: the one with the number of its id. `None` for 255, which the
/// editor takes for a folder. The cell can be blank ([`BlockIcons::has_icon`]).
pub fn block_icon_cell(id: u8) -> Option<usize> {
    (id != FOLDER).then_some(usize::from(id))
}

/// An environment's icons, ready to draw: some 300 KiB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockIcons {
    art: Artwork,
    palette: Palette,
}

impl BlockIcons {
    pub fn load(rom: &Rom<'_>, vfs: &Vfs<'_>, env: Environment) -> Result<Self, Graphics2dError> {
        let name = block_icon_image(env);
        let entry = images().into_iter().find(|e| e.name == name);
        let entry = entry.ok_or_else(|| Graphics2dError::MissingRomFile {
            path: name.to_owned(),
        })?;
        let art = entry.load(rom, vfs)?;
        let source = entry.palettes.first().map(|p| &p.source);
        let palette = load_palette(
            rom,
            vfs,
            source.unwrap_or(&PaletteSource::Grey),
            art.depth(),
        )?;
        Ok(Self { art, palette })
    }

    /// The icon of a piece, 32 x 32 pixels in every file of the ROM. `None` for a piece without one: Rally's pillar parts,
    /// which the game places by itself.
    pub fn icon(&self, id: u8) -> Result<Option<Image>, Graphics2dError> {
        let cell = block_icon_cell(id).filter(|c| *c < self.art.cell_count());
        let Some(cell) = cell else {
            return Ok(None);
        };
        let image = self.art.cell(cell, &self.palette, 0)?.image;
        let shown = image.rgba().as_chunks::<4>().0.iter().any(|p| p[3] != 0);
        Ok(shown.then_some(image))
    }

    /// Whether [`Self::icon`] has a picture.
    pub fn has_icon(&self, id: u8) -> bool {
        matches!(self.icon(id), Ok(Some(_)))
    }
}
