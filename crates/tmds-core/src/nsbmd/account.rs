//! L1 byte accounting: every byte of a file belongs to a parsed structure or is zero padding between them.

use super::sbc::SbcCommand;
use super::tex::TexFormat;
use super::{Dict, Nsbmd};
use crate::bytes;

/// What a region of the file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RegionKind {
    FileHeader,
    BlockTable,
    BlockHeader,
    Dictionary,
    ModelHeader,
    NodeData,
    Sbc,
    MaterialBlockHeader,
    BindingList,
    MaterialData,
    ShapeData,
    DisplayList,
    EnvelopeMatrices,
    TexHeader,
    TextureImage,
    Texture4x4Index,
    Palette,
}

/// `[start, end)` of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub start: usize,
    pub end: usize,
    pub kind: RegionKind,
}

/// The accounting of one file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Accounting {
    /// Every structure, sorted by start.
    pub regions: Vec<Region>,
    /// Zero bytes between structures: (start, length, kind of the region before).
    pub padding: Vec<(usize, usize, Option<RegionKind>)>,
    /// Regions that cover exactly the same bytes as an earlier one (shared texture or palette data).
    pub shared: Vec<Region>,
    /// Anything that breaks full accounting: non-zero gaps, partial overlaps, regions past the end, structure
    /// sizes that disagree with their parts.
    pub issues: Vec<String>,
}

impl Accounting {
    /// Every byte is a structure or zero padding, with no partial overlap.
    pub fn is_complete(&self) -> bool {
        self.issues.is_empty()
    }

    /// Total padding bytes.
    pub fn padding_bytes(&self) -> usize {
        self.padding.iter().map(|p| p.1).sum()
    }
}

struct Acc {
    regions: Vec<Region>,
    issues: Vec<String>,
}

impl Acc {
    fn add(&mut self, start: usize, len: usize, kind: RegionKind) {
        match start.checked_add(len) {
            Some(end) => self.regions.push(Region { start, end, kind }),
            None => self
                .issues
                .push(format!("{kind:?} at {start:#x}: length {len} overflows")),
        }
    }

    fn dict(&mut self, d: &Dict) {
        let declared = d.offset.saturating_add(usize::from(d.size_dict_blk));
        let parts = d.parts_end();
        if parts != declared {
            self.issues.push(format!(
                "dictionary at {:#x}: sizeDictBlk ends at {declared:#x}, its parts at {parts:#x}",
                d.offset
            ));
        }
        self.add(
            d.offset,
            declared.max(parts).saturating_sub(d.offset),
            RegionKind::Dictionary,
        );
    }
}

pub(super) fn account(f: &Nsbmd) -> Accounting {
    let mut a = Acc {
        regions: Vec::new(),
        issues: Vec::new(),
    };
    let n_blocks = f.header.block_offsets.len();
    a.add(0, 16, RegionKind::FileHeader);
    a.add(16, 4 * n_blocks, RegionKind::BlockTable);
    a.add(f.mdl0.offset, 8, RegionKind::BlockHeader);
    a.dict(&f.model_dict);
    for m in &f.models {
        a.add(m.offset, 0x40, RegionKind::ModelHeader);
        a.dict(&m.node_dict);
        for n in &m.nodes {
            a.add(n.offset, n.size, RegionKind::NodeData);
        }
        a.add(
            m.offset.saturating_add(bytes::usize_from(m.ofs_sbc)),
            m.sbc_len,
            RegionKind::Sbc,
        );
        let mb = &m.materials;
        a.add(mb.offset, 4, RegionKind::MaterialBlockHeader);
        a.dict(&mb.dict);
        a.dict(&mb.tex_to_mat_dict);
        a.dict(&mb.pltt_to_mat_dict);
        for e in mb.tex_to_mat.iter().chain(&mb.pltt_to_mat) {
            a.add(
                mb.offset.saturating_add(usize::from(e.list_offset)),
                usize::from(e.num_idx),
                RegionKind::BindingList,
            );
        }
        for mat in &mb.materials {
            if usize::from(mat.size) != mat.parts_len() {
                a.issues.push(format!(
                    "material {} at {:#x}: size {:#x}, its parts {:#x}",
                    mat.name,
                    mat.offset,
                    mat.size,
                    mat.parts_len()
                ));
            }
            a.add(
                mat.offset,
                usize::from(mat.size).max(mat.parts_len()),
                RegionKind::MaterialData,
            );
        }
        a.dict(&m.shapes.dict);
        for s in &m.shapes.shapes {
            if s.size != 16 {
                a.issues.push(format!(
                    "shape {} at {:#x}: size {}",
                    s.name, s.offset, s.size
                ));
            }
            a.add(s.offset, 16, RegionKind::ShapeData);
            a.add(
                s.dl_offset,
                bytes::usize_from(s.size_dl),
                RegionKind::DisplayList,
            );
        }
        if !m.evp_mtx.is_empty() {
            a.add(
                m.offset.saturating_add(bytes::usize_from(m.ofs_evp_mtx)),
                m.evp_mtx.len().saturating_mul(84),
                RegionKind::EnvelopeMatrices,
            );
        }
        for i in &m.sbc {
            if let SbcCommand::CallDl { rel, size } = i.cmd {
                a.add(
                    i.offset.saturating_add(bytes::usize_from(rel)),
                    bytes::usize_from(size),
                    RegionKind::DisplayList,
                );
            }
        }
        if m.end() > f.mdl0.offset.saturating_add(bytes::usize_from(f.mdl0.size)) {
            a.issues
                .push(format!("model at {:#x} ends past MDL0", m.offset));
        }
    }
    if let Some(t) = &f.tex0 {
        let base = t.offset;
        a.add(base, 0x3C, RegionKind::TexHeader);
        a.dict(&t.tex_dict);
        a.dict(&t.pltt_dict);
        for e in &t.textures {
            if e.format() == TexFormat::None {
                continue;
            }
            match t.image_data_offset(e) {
                Ok(o) => a.add(
                    base.saturating_add(o),
                    e.image_len(),
                    RegionKind::TextureImage,
                ),
                Err(err) => a.issues.push(err.to_string()),
            }
            if e.format() == TexFormat::Comp4x4 {
                match t.index_data_offset(e) {
                    Ok(o) => a.add(
                        base.saturating_add(o),
                        e.image_len() / 2,
                        RegionKind::Texture4x4Index,
                    ),
                    Err(err) => a.issues.push(err.to_string()),
                }
            }
        }
        // A palette spans what the game uploads for the texture named after it (`<texture>_pl`), cut at the
        // next palette's offset; a palette no texture names spans to the next palette.
        let data = base.saturating_add(bytes::usize_from(t.pltt_ofs_data));
        let data_end = data.saturating_add(usize::from(t.pltt_size) * 8);
        let mut offsets: Vec<usize> = t.palettes.iter().map(|p| p.byte_offset()).collect();
        offsets.sort_unstable();
        offsets.dedup();
        for (i, p) in t.palettes.iter().enumerate() {
            let start = data.saturating_add(p.byte_offset());
            let next = offsets
                .iter()
                .find(|&&o| o > p.byte_offset())
                .map_or(data_end, |&o| data.saturating_add(o));
            let owner = t
                .textures
                .iter()
                .find(|e| e.name.game_palette_name() == p.name)
                .map(|e| e.format());
            let len = match owner {
                Some(fmt) => t.game_palette_size(i, fmt).min(next.saturating_sub(start)),
                None => next.saturating_sub(start),
            };
            a.add(start, len, RegionKind::Palette);
        }
    }

    // Sort, find overlaps and gaps.
    let Acc {
        mut regions,
        mut issues,
    } = a;
    regions.sort_by_key(|r| (r.start, r.end));
    let data = f.bytes();
    let mut out = Accounting::default();
    let mut pos = 0usize;
    let mut last_kind = None;
    let mut prev: Option<Region> = None;
    for r in regions {
        if r.end > data.len() {
            issues.push(format!(
                "{:?} {:#x}..{:#x} is past the end of the file",
                r.kind, r.start, r.end
            ));
        }
        if let Some(p) = prev
            && r.start < p.end.max(pos)
        {
            if r.start == p.start && r.end == p.end && r.kind == p.kind {
                out.shared.push(r);
                continue;
            }
            issues.push(format!(
                "{:?} {:#x}..{:#x} overlaps {:?} {:#x}..{:#x}",
                r.kind, r.start, r.end, p.kind, p.start, p.end
            ));
        }
        if r.start > pos {
            let gap = data.get(pos..r.start).unwrap_or(&[]);
            if gap.iter().all(|&b| b == 0) {
                out.padding.push((pos, r.start - pos, last_kind));
            } else {
                issues.push(format!(
                    "{} unaccounted non-zero bytes at {pos:#x}..{:#x} (before {:?})",
                    gap.iter().filter(|&&b| b != 0).count(),
                    r.start,
                    r.kind
                ));
            }
        }
        pos = pos.max(r.end);
        last_kind = Some(r.kind);
        prev = Some(r);
        out.regions.push(r);
    }
    if pos < data.len() {
        let gap = data.get(pos..).unwrap_or(&[]);
        if gap.iter().all(|&b| b == 0) {
            out.padding.push((pos, data.len() - pos, last_kind));
        } else {
            issues.push(format!(
                "unaccounted non-zero bytes at {pos:#x}..{:#x}",
                data.len()
            ));
        }
    }
    out.issues = issues;
    out
}
