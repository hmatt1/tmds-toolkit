//! `TEX0` blocks: texture and palette dictionaries, image parameters, and the texel formats decoded to RGBA8.
//! Spec: `docs/formats/nsbmd.md` §11 (layout), §11.3 (texel formats, hw).

use super::{
    Budget, Dict, MAX_DECODED_TEXELS, MAX_DECODED_TEXTURES, NsbmdError, Reader, ResName, add,
};
use crate::bytes;

/// Upper bound on decoded texels (the largest hardware texture is 1024×1024).
pub const MAX_TEXELS: usize = 1024 * 1024;

/// `GXTexFmt` (`sdk/gx/g3.h:450-461`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TexFormat {
    None,
    A3I5,
    Pltt4,
    Pltt16,
    Pltt256,
    Comp4x4,
    A5I3,
    Direct,
}

impl TexFormat {
    pub fn from_raw(v: u32) -> Self {
        match v & 7 {
            0 => Self::None,
            1 => Self::A3I5,
            2 => Self::Pltt4,
            3 => Self::Pltt16,
            4 => Self::Pltt256,
            5 => Self::Comp4x4,
            6 => Self::A5I3,
            _ => Self::Direct,
        }
    }

    pub fn raw(self) -> u8 {
        match self {
            Self::None => 0,
            Self::A3I5 => 1,
            Self::Pltt4 => 2,
            Self::Pltt16 => 3,
            Self::Pltt256 => 4,
            Self::Comp4x4 => 5,
            Self::A5I3 => 6,
            Self::Direct => 7,
        }
    }

    /// Bits per texel in the texel data (4x4: the 2-bit texel part only).
    pub fn bits_per_texel(self) -> usize {
        match self {
            Self::None => 0,
            Self::Pltt4 | Self::Comp4x4 => 2,
            Self::Pltt16 => 4,
            Self::A3I5 | Self::Pltt256 | Self::A5I3 => 8,
            Self::Direct => 16,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::A3I5 => "A3I5",
            Self::Pltt4 => "4-colour",
            Self::Pltt16 => "16-colour",
            Self::Pltt256 => "256-colour",
            Self::Comp4x4 => "4x4",
            Self::A5I3 => "A5I3",
            Self::Direct => "direct",
        }
    }
}

/// A texture dictionary entry (`NNSG3dResDictTexData`, spec §11.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureEntry {
    pub name: ResName,
    pub image_param: u32,
    pub extra_param: u32,
}

impl TextureEntry {
    /// Image offset in bytes from the texture data (or 4x4 texel data) region.
    pub fn image_offset(&self) -> usize {
        usize::from(self.image_param as u16) * 8
    }

    pub fn format(&self) -> TexFormat {
        TexFormat::from_raw(self.image_param >> 26)
    }

    /// Width from the S size (8 << n).
    pub fn width(&self) -> usize {
        8 << ((self.image_param >> 20) & 7)
    }

    /// Height from the T size.
    pub fn height(&self) -> usize {
        8 << ((self.image_param >> 23) & 7)
    }

    /// `GX_TEXPLTTCOLOR0_TRNS` (bit 29).
    pub fn color0_transparent(&self) -> bool {
        self.image_param & (1 << 29) != 0
    }

    /// `extraParam` original width (bits 0-10), which the game sizes the upload from.
    pub fn orig_width(&self) -> u32 {
        self.extra_param & 0x7FF
    }

    pub fn orig_height(&self) -> u32 {
        (self.extra_param >> 11) & 0x7FF
    }

    /// Texel-data bytes the hardware reads for the S/T size.
    pub fn image_len(&self) -> usize {
        self.width() * self.height() * self.format().bits_per_texel() / 8
    }

    /// Bytes the game uploads (`TextureManager::createTexture`, `texture_manager.cpp:125-143`), from `extraParam`.
    pub fn game_size(&self) -> usize {
        let (w, h) = (self.orig_width() as usize, self.orig_height() as usize);
        match self.format() {
            TexFormat::Direct => w * h * 2,
            TexFormat::Pltt4 | TexFormat::Comp4x4 => w * h / 4,
            TexFormat::Pltt16 => w * h / 2,
            _ => w * h,
        }
    }
}

/// A palette dictionary entry (`NNSG3dResDictPlttData`, spec §11.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaletteEntry {
    pub name: ResName,
    /// Offset in 8-byte units from the palette data.
    pub offset: u16,
    /// Bit 0: 4-colour palette.
    pub flag: u16,
}

impl PaletteEntry {
    pub fn byte_offset(&self) -> usize {
        usize::from(self.offset) * 8
    }
}

/// The `TEX0` block (`NNSG3dResTex`, spec §11). Offsets in the fields are from the block; `offset` is absolute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tex0 {
    pub offset: usize,
    pub size: u32,
    pub tex_vram_key: u32,
    /// Texture data size / 8.
    pub tex_size: u16,
    pub tex_ofs_dict: u16,
    pub tex_flag: u16,
    pub tex_dummy: u16,
    pub tex_ofs_tex: u32,
    pub tex4x4_vram_key: u32,
    /// 4x4 texel data size / 8.
    pub tex4x4_size: u16,
    pub tex4x4_ofs_dict: u16,
    pub tex4x4_flag: u16,
    pub tex4x4_dummy: u16,
    pub tex4x4_ofs_tex: u32,
    pub tex4x4_ofs_pltt_idx: u32,
    pub pltt_vram_key: u32,
    /// Palette data size / 8.
    pub pltt_size: u16,
    pub pltt_flag: u16,
    pub pltt_ofs_dict: u16,
    pub pltt_dummy: u16,
    pub pltt_ofs_data: u32,
    pub tex_dict: Dict,
    pub textures: Vec<TextureEntry>,
    pub pltt_dict: Dict,
    pub palettes: Vec<PaletteEntry>,
    /// The block's bytes (so texels can be decoded without the file).
    data: Vec<u8>,
}

/// A decoded texture: `width × height` RGBA8, rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedTexture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    /// The same texels in the hardware's precision: `GXRgb` colour and 5-bit alpha (0-31).
    pub texels: Vec<Texel5>,
    /// Texels whose palette colour lies outside the palette data the game uploads (drawn as opaque magenta;
    /// the DS would show whatever palette VRAM holds there).
    pub missing_palette_texels: usize,
}

/// A texel at the hardware's precision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Texel5 {
    /// `GXRgb` (5 bits per channel, bit 15 clear).
    pub rgb: u16,
    /// 0 (transparent) to 31 (opaque).
    pub alpha: u8,
}

/// 5-bit → 8-bit channel expansion used for RGBA8 output: `(c << 3) | (c >> 2)` (0 → 0, 31 → 255).
pub fn expand5(c: u8) -> u8 {
    (c << 3) | (c >> 2)
}

const MISSING: Texel5 = Texel5 {
    rgb: 0x7C1F,
    alpha: 31,
};

impl Tex0 {
    pub(crate) fn parse(
        r: &Reader<'_>,
        at: usize,
        size: u32,
        budget: &mut Budget,
    ) -> Result<Self, NsbmdError> {
        let what = "TEX0 header";
        let block = r.bytes(at, bytes::usize_from(size), "TEX0")?;
        let br = Reader::new(block);
        let h = br.bytes(0, 0x3C, what)?;
        let u16_at = |o: usize| u16::from_le_bytes([h[o], h[o + 1]]);
        let u32_at = |o: usize| u32::from_le_bytes([h[o], h[o + 1], h[o + 2], h[o + 3]]);
        // Dictionaries are parsed with block-relative offsets, then shifted to absolute ones.
        let tex_dict = Dict::parse(&br, 0x3C, "texture dictionary", 8, budget)?;
        let pltt_ofs_dict = u16_at(0x34);
        let pltt_dict = Dict::parse(
            &br,
            usize::from(pltt_ofs_dict),
            "palette dictionary",
            4,
            budget,
        )?;
        let mut textures = Vec::with_capacity(tex_dict.len());
        for i in 0..tex_dict.len() {
            let p = tex_dict.entry_data_offset(i);
            textures.push(TextureEntry {
                name: tex_dict.names[i],
                image_param: br.u32(p, "texture dictionary")?,
                extra_param: br.u32(p + 4, "texture dictionary")?,
            });
        }
        let mut palettes = Vec::with_capacity(pltt_dict.len());
        for i in 0..pltt_dict.len() {
            let p = pltt_dict.entry_data_offset(i);
            palettes.push(PaletteEntry {
                name: pltt_dict.names[i],
                offset: br.u16(p, "palette dictionary")?,
                flag: br.u16(p + 2, "palette dictionary")?,
            });
        }
        let shift = |mut d: Dict| {
            d.offset += at;
            d.data_offset += at;
            d
        };
        let t = Self {
            offset: at,
            size,
            tex_vram_key: u32_at(0x08),
            tex_size: u16_at(0x0C),
            tex_ofs_dict: u16_at(0x0E),
            tex_flag: u16_at(0x10),
            tex_dummy: u16_at(0x12),
            tex_ofs_tex: u32_at(0x14),
            tex4x4_vram_key: u32_at(0x18),
            tex4x4_size: u16_at(0x1C),
            tex4x4_ofs_dict: u16_at(0x1E),
            tex4x4_flag: u16_at(0x20),
            tex4x4_dummy: u16_at(0x22),
            tex4x4_ofs_tex: u32_at(0x24),
            tex4x4_ofs_pltt_idx: u32_at(0x28),
            pltt_vram_key: u32_at(0x2C),
            pltt_size: u16_at(0x30),
            pltt_flag: u16_at(0x32),
            pltt_ofs_dict,
            pltt_dummy: u16_at(0x36),
            pltt_ofs_data: u32_at(0x38),
            tex_dict: shift(tex_dict),
            textures,
            pltt_dict: shift(pltt_dict),
            palettes,
            data: block.to_vec(),
        };
        // Regions must lie inside the block.
        let region = |what, ofs: u32, len: usize| -> Result<(), NsbmdError> {
            let o = add(0, ofs, what)?;
            br.bytes(o, len, what).map(|_| ())
        };
        region("texture data", t.tex_ofs_tex, usize::from(t.tex_size) * 8)?;
        region(
            "4x4 texel data",
            t.tex4x4_ofs_tex,
            usize::from(t.tex4x4_size) * 8,
        )?;
        region(
            "4x4 index data",
            t.tex4x4_ofs_pltt_idx,
            usize::from(t.tex4x4_size) * 4,
        )?;
        region(
            "palette data",
            t.pltt_ofs_data,
            usize::from(t.pltt_size) * 8,
        )?;
        Ok(t)
    }

    /// The block's bytes.
    pub fn block_bytes(&self) -> &[u8] {
        &self.data
    }

    pub fn texture(&self, i: usize) -> Result<&TextureEntry, NsbmdError> {
        self.textures.get(i).ok_or(NsbmdError::IndexOutOfRange {
            what: "textures",
            index: i,
            count: self.textures.len(),
        })
    }

    /// Block-relative offset of a texture's texel data (spec §2.1).
    pub fn image_data_offset(&self, t: &TextureEntry) -> Result<usize, NsbmdError> {
        let base = if t.format() == TexFormat::Comp4x4 {
            self.tex4x4_ofs_tex
        } else {
            self.tex_ofs_tex
        };
        add(t.image_offset(), base, "texture image offset")
    }

    /// Block-relative offset of a 4x4 texture's palette-index data: `ofsTexPlttIdx` + image offset / 2.
    pub fn index_data_offset(&self, t: &TextureEntry) -> Result<usize, NsbmdError> {
        add(
            t.image_offset() / 2,
            self.tex4x4_ofs_pltt_idx,
            "4x4 index offset",
        )
    }

    /// A texture's texel data (S/T size), and for 4x4 its index data.
    pub fn image_bytes(&self, t: &TextureEntry) -> Result<(&[u8], Option<&[u8]>), NsbmdError> {
        let r = Reader::new(&self.data);
        let img = r.bytes(self.image_data_offset(t)?, t.image_len(), "texture image")?;
        let idx = if t.format() == TexFormat::Comp4x4 {
            let n = t.width() / 4 * (t.height() / 4) * 2;
            Some(r.bytes(self.index_data_offset(t)?, n, "4x4 index data")?)
        } else {
            None
        };
        Ok((img, idx))
    }

    /// Palette lookup by name as the game does it (`NNS_G3dGetResDataByName`: linear below 16 entries, else the
    /// patricia tree).
    pub fn find_palette(&self, name: &ResName) -> Option<usize> {
        self.pltt_dict.find(name)
    }

    /// Bytes the game uploads for palette `i` used by a texture of `format` (`TextureManager::getPaletteSize`,
    /// `texture_manager.cpp:297-334`).
    pub fn game_palette_size(&self, i: usize, format: TexFormat) -> usize {
        let Some(p) = self.palettes.get(i) else {
            return 0;
        };
        match format {
            TexFormat::Pltt256 => 0x200,
            TexFormat::A3I5 => 0x40,
            TexFormat::Pltt16 => 0x20,
            TexFormat::A5I3 => 0x10,
            TexFormat::Pltt4 => 8,
            _ => {
                let total = usize::from(self.pltt_size) * 8;
                let own = usize::from(p.offset);
                match self.palettes.get(i + 1) {
                    Some(next) if next.offset > p.offset => {
                        ((usize::from(next.offset) - own) * 8) & 0xFFFF
                    }
                    _ => total.wrapping_sub(own * 8) & 0xFFFF,
                }
            }
        }
    }

    /// The palette's colours as the game uploads them, cut at the end of the palette data region.
    pub fn palette_colors(&self, i: usize, format: TexFormat) -> Result<Vec<u16>, NsbmdError> {
        let p = self.palettes.get(i).ok_or(NsbmdError::IndexOutOfRange {
            what: "palettes",
            index: i,
            count: self.palettes.len(),
        })?;
        let start = add(p.byte_offset(), self.pltt_ofs_data, "palette offset")?;
        let region_end =
            bytes::usize_from(self.pltt_ofs_data).saturating_add(usize::from(self.pltt_size) * 8);
        let want = self.game_palette_size(i, format);
        let end = start
            .saturating_add(want)
            .min(region_end)
            .min(self.data.len());
        let bytes = self.data.get(start..end).unwrap_or(&[]);
        Ok(bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .collect())
    }

    /// Decodes texture `tex` with palette `pltt` (as resolved by the game's binding: the texture's `"_pl"`
    /// palette, [`super::bind`]). Formats without a palette (direct) ignore `pltt`; palette formats without one
    /// decode every texel as missing.
    pub fn decode(&self, tex: usize, pltt: Option<usize>) -> Result<DecodedTexture, NsbmdError> {
        let t = self.texture(tex)?;
        let fmt = t.format();
        let palette = match pltt {
            Some(p) => self.palette_colors(p, fmt)?,
            None => Vec::new(),
        };
        let (img, idx) = self.image_bytes(t)?;
        decode_texels(t, img, idx, &palette)
    }

    /// [`Tex0::decode`], first charging `budget` with the texture's size (nothing is decoded or allocated when
    /// the budget would be exceeded).
    pub fn decode_budgeted(
        &self,
        tex: usize,
        pltt: Option<usize>,
        budget: &mut DecodeBudget,
    ) -> Result<DecodedTexture, NsbmdError> {
        let t = self.texture(tex)?;
        budget.charge(t.width(), t.height())?;
        self.decode(tex, pltt)
    }
}

/// A per-model decode budget: at most [`MAX_DECODED_TEXTURES`] textures and [`MAX_DECODED_TEXELS`] texels in
/// total, charged before each decode. A dictionary may hold 255 textures that all alias one 1024×1024 image,
/// so decoding "every texture" of a file must go through one of these.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DecodeBudget {
    textures: usize,
    texels: usize,
}

impl DecodeBudget {
    pub fn new() -> Self {
        Self::default()
    }

    /// Charges one `width × height` texture. On error nothing is charged.
    pub fn charge(&mut self, width: usize, height: usize) -> Result<(), NsbmdError> {
        let too_many = |what, limit| NsbmdError::LimitExceeded { what, limit };
        let textures = self
            .textures
            .checked_add(1)
            .filter(|&n| n <= MAX_DECODED_TEXTURES);
        let textures =
            textures.ok_or_else(|| too_many("decoded textures", MAX_DECODED_TEXTURES))?;
        let texels = width
            .checked_mul(height)
            .and_then(|n| n.checked_add(self.texels))
            .filter(|&n| n <= MAX_DECODED_TEXELS)
            .ok_or_else(|| too_many("decoded texels", MAX_DECODED_TEXELS))?;
        self.textures = textures;
        self.texels = texels;
        Ok(())
    }

    /// Textures charged so far.
    pub fn textures(&self) -> usize {
        self.textures
    }

    /// Texels charged so far.
    pub fn texels(&self) -> usize {
        self.texels
    }
}

/// Decodes texel data (`img`, and `idx` for 4x4) with `palette` (`GXRgb` colours). Spec §11.3 (hw):
/// - A3I5: index bits 0-4, alpha bits 5-7 expanded to 5 bits as `a·4 + a/2`;
/// - 4/16/256-colour: index; colour 0 transparent when bit 29 is set;
/// - 4x4: per 4×4 block one u32 of 2-bit texels and one u16 (palette offset bits 0-13 in 4-byte units, mode
///   bits 14-15); modes 0/1 make texel 3 transparent, mode 1 texel 2 = (P0+P1)/2, mode 3 texels 2/3 =
///   (5·P0+3·P1)/8 and (3·P0+5·P1)/8, per 5-bit channel, truncated (rounding to be checked in L3);
/// - A5I3: index bits 0-2, alpha bits 3-7;
/// - direct: `GXRgb` + bit 15 alpha (0 transparent).
pub fn decode_texels(
    t: &TextureEntry,
    img: &[u8],
    idx: Option<&[u8]>,
    palette: &[u16],
) -> Result<DecodedTexture, NsbmdError> {
    let (w, h) = (t.width(), t.height());
    let n = w * h;
    if n > MAX_TEXELS {
        return Err(NsbmdError::LimitExceeded {
            what: "texels",
            limit: MAX_TEXELS,
        });
    }
    let fmt = t.format();
    if img.len() < n * fmt.bits_per_texel() / 8 {
        return Err(NsbmdError::OutOfBounds {
            what: "texture image",
            offset: 0,
            len: n * fmt.bits_per_texel() / 8,
            size: img.len(),
        });
    }
    let mut missing = 0usize;
    let mut pal = |i: usize, alpha: u8| -> Texel5 {
        match palette.get(i) {
            Some(&c) => Texel5 {
                rgb: c & 0x7FFF,
                alpha,
            },
            None => {
                missing += 1;
                MISSING
            }
        }
    };
    let trns = t.color0_transparent();
    let mut texels = Vec::with_capacity(n);
    match fmt {
        TexFormat::None => {
            return Err(NsbmdError::Invalid {
                what: "texture",
                reason: "format 0 has no texels".into(),
            });
        }
        TexFormat::A3I5 => {
            for &b in &img[..n] {
                let a3 = b >> 5;
                texels.push(pal(usize::from(b & 0x1F), a3 * 4 + a3 / 2));
            }
        }
        TexFormat::A5I3 => {
            for &b in &img[..n] {
                texels.push(pal(usize::from(b & 7), b >> 3));
            }
        }
        TexFormat::Pltt4 | TexFormat::Pltt16 | TexFormat::Pltt256 => {
            let bits = fmt.bits_per_texel();
            let mask = (1usize << bits) - 1;
            for k in 0..n {
                let bit = k * bits;
                let v = (usize::from(img[bit / 8]) >> (bit % 8)) & mask;
                if trns && v == 0 {
                    texels.push(Texel5 { rgb: 0, alpha: 0 });
                } else {
                    texels.push(pal(v, 31));
                }
            }
        }
        TexFormat::Direct => {
            for &c in img[..2 * n].as_chunks::<2>().0 {
                let v = u16::from_le_bytes(c);
                texels.push(Texel5 {
                    rgb: v & 0x7FFF,
                    alpha: if v & 0x8000 != 0 { 31 } else { 0 },
                });
            }
        }
        TexFormat::Comp4x4 => {
            let idx = idx.ok_or(NsbmdError::Invalid {
                what: "4x4 texture",
                reason: "no index data".into(),
            })?;
            let (bw, bh) = (w / 4, h / 4);
            if idx.len() < bw * bh * 2 {
                return Err(NsbmdError::OutOfBounds {
                    what: "4x4 index data",
                    offset: 0,
                    len: bw * bh * 2,
                    size: idx.len(),
                });
            }
            texels.resize(n, Texel5 { rgb: 0, alpha: 0 });
            for by in 0..bh {
                for bx in 0..bw {
                    let b = by * bw + bx;
                    let word = u32::from_le_bytes([
                        img[4 * b],
                        img[4 * b + 1],
                        img[4 * b + 2],
                        img[4 * b + 3],
                    ]);
                    let iv = u16::from_le_bytes([idx[2 * b], idx[2 * b + 1]]);
                    let base = usize::from(iv & 0x3FFF) * 2;
                    let mode = iv >> 14;
                    // A slot is `None` when its colour (or a colour it mixes) is past the palette; a texel is
                    // counted as missing only if it selects such a slot.
                    let look = |i: usize| {
                        palette.get(i).map(|&c| Texel5 {
                            rgb: c & 0x7FFF,
                            alpha: 31,
                        })
                    };
                    let clear = Some(Texel5 { rgb: 0, alpha: 0 });
                    let (p0, p1) = (look(base), look(base + 1));
                    let mixed = |a, b, d| p0.zip(p1).map(|(p0, p1)| mix(p0, p1, a, b, d));
                    let colors: [Option<Texel5>; 4] = match mode {
                        0 => [p0, p1, look(base + 2), clear],
                        1 => [p0, p1, mixed(1, 1, 2), clear],
                        2 => [p0, p1, look(base + 2), look(base + 3)],
                        _ => [p0, p1, mixed(5, 3, 8), mixed(3, 5, 8)],
                    };
                    for y in 0..4 {
                        let row = (word >> (8 * y)) & 0xFF;
                        for x in 0..4 {
                            let v = ((row >> (2 * x)) & 3) as usize;
                            texels[(4 * by + y as usize) * w + 4 * bx + x] = match colors[v] {
                                Some(c) => c,
                                None => {
                                    missing += 1;
                                    MISSING
                                }
                            };
                        }
                    }
                }
            }
        }
    }
    let mut rgba = Vec::with_capacity(4 * n);
    for t in &texels {
        rgba.push(expand5((t.rgb & 31) as u8));
        rgba.push(expand5(((t.rgb >> 5) & 31) as u8));
        rgba.push(expand5(((t.rgb >> 10) & 31) as u8));
        rgba.push(expand5(t.alpha));
    }
    Ok(DecodedTexture {
        width: w,
        height: h,
        rgba,
        texels,
        missing_palette_texels: missing,
    })
}

/// `(a·p0 + b·p1) / d` per 5-bit channel, truncated.
fn mix(p0: Texel5, p1: Texel5, a: u16, b: u16, d: u16) -> Texel5 {
    let ch = |s: u16| (((p0.rgb >> s) & 31) * a + ((p1.rgb >> s) & 31) * b) / d;
    Texel5 {
        rgb: ch(0) | (ch(5) << 5) | (ch(10) << 10),
        alpha: 31,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(fmt: u32, trns: bool) -> TextureEntry {
        TextureEntry {
            name: ResName([0; 16]),
            image_param: (fmt << 26) | (u32::from(trns) << 29),
            extra_param: 8 | (8 << 11),
        }
    }

    #[test]
    fn expansion() {
        assert_eq!(expand5(0), 0);
        assert_eq!(expand5(31), 255);
        assert_eq!(expand5(16), 132);
    }

    #[test]
    fn a3i5_and_pltt16_transparency() {
        let pal: Vec<u16> = (0..32).map(|i| i as u16).collect();
        let img: Vec<u8> = (0..64).map(|i| (7 << 5) | (i % 32) as u8).collect();
        let d = decode_texels(&entry(1, false), &img, None, &pal).unwrap();
        assert_eq!(d.texels[3], Texel5 { rgb: 3, alpha: 31 });
        let img = vec![0x10u8; 32]; // texels 0 then 1
        let d = decode_texels(&entry(3, true), &img, None, &pal).unwrap();
        assert_eq!(d.texels[0].alpha, 0);
        assert_eq!(d.texels[1], Texel5 { rgb: 1, alpha: 31 });
        let d = decode_texels(&entry(3, true), &img, None, &[]).unwrap();
        assert_eq!(d.missing_palette_texels, 32);
    }

    #[test]
    fn comp4x4_modes() {
        // One 8x8 texture = 4 blocks; block 0 mode 1, texels 0,1,2,3 in row 0.
        let mut img = vec![0u8; 16];
        img[0] = 0b11_10_01_00;
        let mut idx = vec![0u8; 8];
        idx[1] = 0x40; // mode 1, offset 0
        let pal = [0x001F, 0x0001];
        let d = decode_texels(&entry(5, false), &img, Some(&idx), &pal).unwrap();
        assert_eq!(d.texels[0].rgb, 0x1F);
        assert_eq!(d.texels[1].rgb, 0x01);
        assert_eq!(d.texels[2].rgb, 16); // (31 + 1) / 2
        assert_eq!(d.texels[3].alpha, 0);
    }
}
