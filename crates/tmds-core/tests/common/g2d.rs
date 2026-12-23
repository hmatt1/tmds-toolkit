//! Encoders for the five 2D file types and the sound archive's waves. The corpus tests rebuild the ROM's files with
//! them from the decoded values (every byte accounted for), the robustness tests build made-up ones.
#![allow(dead_code)]

use tmds_core::graphics2d::{Animations, CellBank, Characters, Depth, Palette, Screen};

fn u16s(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn u32s(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

pub fn container(magic: &[u8; 4], version: u16, blocks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let size = 16 + blocks.iter().map(|(_, d)| 8 + d.len()).sum::<usize>();
    let mut out = magic.to_vec();
    out.extend(u16s(&[0xFEFF, version]));
    out.extend(u32s(&[size as u32]));
    out.extend(u16s(&[16, blocks.len() as u16]));
    for (kind, data) in blocks {
        out.extend_from_slice(*kind);
        out.extend(u32s(&[8 + data.len() as u32]));
        out.extend(data);
    }
    out
}

fn depth_code(d: Depth) -> u32 {
    match d {
        Depth::Four => 3,
        Depth::Eight => 4,
    }
}

pub fn ncgr(depth: Depth, size: Option<(u16, u16)>, mapping: u32, data: &[u8]) -> Vec<u8> {
    let (w, h) = size.unwrap_or((0xFFFF, 0xFFFF));
    let kind = if size.is_some() { 0 } else { 0x100 };
    let mut c = u16s(&[h, w]);
    c.extend(u32s(&[
        depth_code(depth),
        mapping,
        kind,
        data.len() as u32,
        24,
    ]));
    c.extend(data);
    let mut blocks = vec![(b"RAHC", c)];
    if size.is_some() {
        blocks.push((b"SOPC", u16s(&[0, 0, w, h])));
    }
    container(b"RGCN", 0x0101, &blocks)
}

pub fn encode_chars(c: &Characters) -> Vec<u8> {
    ncgr(c.depth(), c.size_tiles(), c.mapping_mode(), c.data())
}

pub fn nclr(depth: Depth, colours: &[u16; 256]) -> Vec<u8> {
    let mut d = u32s(&[depth_code(depth), 0, 512, 16]);
    d.extend(u16s(colours));
    container(b"RLCN", 0x0100, &[(b"TTLP", d)])
}

pub fn encode_palette(p: &Palette) -> Vec<u8> {
    nclr(p.depth(), p.colours())
}

/// Everything of a screen file.
pub struct ScreenFile<'a> {
    pub width: u16,
    pub height: u16,
    pub depth: Depth,
    pub entries: Vec<u16>,
    pub marks: Vec<u8>,
    pub grid: [u8; 16],
    pub link: &'a str,
}

impl ScreenFile<'_> {
    pub fn encode(&self) -> Vec<u8> {
        let size = [u32::from(self.width), u32::from(self.height)];
        let mut scrn = u32s(&[size[0], size[1], 0, u32::from(self.depth == Depth::Eight)]);
        scrn.extend(u16s(&self.entries));
        let mut escr = u32s(&[size[0], size[1], 0, 0]);
        escr.extend(self.entries.iter().flat_map(|e| {
            let e = u32::from(*e);
            (e & 0x3FF | (e >> 12) << 16 | (e & 0xC00) << 16).to_le_bytes()
        }));
        let mut clrf = u32s(&size);
        clrf.extend(&self.marks);
        // NUL-terminated, then padded to 4 bytes.
        let mut link: Vec<u8> = self.link.chars().map(|c| c as u8).collect();
        link.push(0);
        link.resize(link.len().next_multiple_of(4), 0);
        container(
            b"NCSC",
            0x0102,
            &[
                (b"SCRN", scrn),
                (b"ESCR", escr),
                (b"CLRF", clrf),
                (b"CLRC", vec![0; 4]),
                (b"GRID", self.grid.to_vec()),
                (b"LINK", link),
                (b"CMNT", vec![0; 4]),
            ],
        )
    }
}

pub fn encode_screen(s: &Screen) -> Vec<u8> {
    ScreenFile {
        width: s.width(),
        height: s.height(),
        depth: s.depth(),
        entries: s.entries().iter().map(|e| e.0).collect(),
        marks: s.marks().to_vec(),
        grid: *s.grid(),
        link: &s.link(),
    }
    .encode()
}

/// A cell for [`ncer`].
#[derive(Clone, Default)]
pub struct CellSpec {
    pub attributes: u16,
    /// max x, max y, min x, min y.
    pub bounds: [i16; 4],
    pub objs: Vec<[u16; 3]>,
    pub tiles: (u32, u32),
}

pub fn ncer(cells: &[CellSpec], mapping: u32, label: &[u8]) -> Vec<u8> {
    let objs: Vec<u8> = cells
        .iter()
        .flat_map(|c| c.objs.iter().flat_map(|o| u16s(o)))
        .collect();
    let transfer = (24 + 16 * cells.len() + objs.len()).next_multiple_of(4);
    let mut d = u16s(&[cells.len() as u16, 1]);
    d.extend(u32s(&[24, mapping, transfer as u32, 0, 0]));
    let mut at = 0;
    for c in cells {
        d.extend(u16s(&[c.objs.len() as u16, c.attributes]));
        d.extend(u32s(&[at]));
        d.extend(c.bounds.iter().flat_map(|b| b.to_le_bytes()));
        at += 6 * c.objs.len() as u32;
    }
    d.extend(objs);
    d.resize(transfer, 0);
    let largest = cells.iter().map(|c| c.tiles.1).max().unwrap_or(0);
    d.extend(u32s(&[largest, 8]));
    for c in cells {
        d.extend(u32s(&[c.tiles.0, c.tiles.1]));
    }
    container(
        b"RECN",
        0x0100,
        &[
            (b"KBEC", d),
            (b"LBAL", label.to_vec()),
            (b"TXEU", vec![0; 4]),
        ],
    )
}

pub fn encode_cells(b: &CellBank) -> Vec<u8> {
    let cells: Vec<CellSpec> = b
        .cells()
        .iter()
        .map(|c| {
            let b = c.bounds();
            CellSpec {
                attributes: c.attributes(),
                bounds: [b.max_x, b.max_y, b.min_x, b.min_y],
                objs: c.objs().iter().map(|o| o.attributes()).collect(),
                tiles: c.tile_range(),
            }
        })
        .collect();
    ncer(
        &cells,
        (b.tile_unit_bytes() / 32).trailing_zeros(),
        b.label(),
    )
}

/// Each frame gets a result of its own.
pub fn encode_animations(a: &Animations) -> Vec<u8> {
    let (mut sequences, mut frames, mut results) = (Vec::new(), Vec::new(), Vec::new());
    for s in a.sequences() {
        sequences.extend(u16s(&[s.frames.len() as u16, s.loop_start]));
        sequences.extend(u32s(&[0x1_0000, s.mode.code(), frames.len() as u32]));
        for f in &s.frames {
            frames.extend(u32s(&[results.len() as u32]));
            frames.extend(u16s(&[f.duration_ticks, f.filler]));
            results.extend(u16s(&[f.cell]));
        }
    }
    let frames_at = 24 + sequences.len();
    let mut d = u16s(&[a.sequences().len() as u16, (frames.len() / 8) as u16]);
    d.extend(u32s(&[
        24,
        frames_at as u32,
        (frames_at + frames.len()) as u32,
        0,
        0,
    ]));
    d.extend(sequences);
    d.extend(frames);
    d.extend(results);
    d.resize(d.len().next_multiple_of(4), 0xCC);
    container(
        b"RNAN",
        0x0100,
        &[
            (b"KNBA", d),
            (b"LBAL", a.label().to_vec()),
            (b"TXEU", vec![0; 4]),
        ],
    )
}
