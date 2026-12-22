//! NitroSystem resource dictionaries (`NNSG3dResDict`): spec `docs/formats/nsbmd.md` §4.

use super::{Budget, NsbmdError, Reader};

/// A 16-byte resource name (`NNSG3dResName`): NUL-padded; a 16-character name has no NUL.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ResName(pub [u8; 16]);

impl ResName {
    /// The name from a string: `None` if longer than 16 bytes. Shorter names are NUL-padded.
    pub fn new(name: &str) -> Option<Self> {
        let b = name.as_bytes();
        if b.len() > 16 {
            return None;
        }
        let mut out = [0u8; 16];
        out[..b.len()].copy_from_slice(b);
        Some(Self(out))
    }

    /// The four little-endian words the game compares (`NNSG3dResName.val`).
    pub fn words(&self) -> [u32; 4] {
        let w = |i: usize| {
            u32::from_le_bytes([
                self.0[i * 4],
                self.0[i * 4 + 1],
                self.0[i * 4 + 2],
                self.0[i * 4 + 3],
            ])
        };
        [w(0), w(1), w(2), w(3)]
    }

    /// The bytes up to the first NUL (all 16 if there is none).
    pub fn trimmed(&self) -> &[u8] {
        let end = self.0.iter().position(|&b| b == 0).unwrap_or(16);
        &self.0[..end]
    }

    /// The name as text (bytes up to the first NUL, decoded as Latin-1).
    pub fn to_text(&self) -> String {
        self.trimmed().iter().map(|&b| char::from(b)).collect()
    }

    /// The game's palette name for a texture of this name (`TextureManager::createTexture`,
    /// `texture_manager.cpp:144-159`): `"_pl"` written after the first NUL, as far as it fits in 16 bytes.
    /// Bytes after the suffix keep their value (they are the texture name's own padding).
    pub fn game_palette_name(&self) -> ResName {
        let mut out = self.0;
        let mut n = out.iter().position(|&b| b == 0).unwrap_or(16);
        for &c in b"_pl" {
            if n < 16 {
                out[n] = c;
                n += 1;
            }
        }
        ResName(out)
    }

    /// Case-insensitive comparison with a string (the game's `stricmp` on material names).
    pub fn eq_ignore_ascii_case(&self, s: &str) -> bool {
        self.trimmed().eq_ignore_ascii_case(s.as_bytes())
    }
}

impl std::fmt::Debug for ResName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.to_text())
    }
}

impl std::fmt::Display for ResName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_text())
    }
}

/// One patricia-tree node (`NNSG3dResDictTreeNode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeNode {
    pub ref_bit: u8,
    pub idx_left: u8,
    pub idx_right: u8,
    pub idx_entry: u8,
}

/// A parsed dictionary. Offsets are absolute (from the start of the file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dict {
    /// Absolute offset of the dictionary.
    pub offset: usize,
    pub revision: u8,
    /// `sizeDictBlk`: byte size of the whole dictionary.
    pub size_dict_blk: u16,
    /// `dummy_` (not read by the code; 8 in every ROM dictionary).
    pub dummy: u16,
    /// `ofsEntry`, from the dictionary.
    pub ofs_entry: u16,
    /// Tree nodes (`numEntry + 1`; node 0 is the root).
    pub nodes: Vec<TreeNode>,
    /// `sizeUnit`: bytes of data per entry.
    pub size_unit: u16,
    /// `ofsName`, from the entry header.
    pub ofs_name: u16,
    /// Entry names, in entry order.
    pub names: Vec<ResName>,
    /// Absolute offset of entry 0's data.
    pub data_offset: usize,
}

impl Dict {
    /// Parses the dictionary at absolute `offset`, requiring `size_unit` bytes of data per entry.
    pub(crate) fn parse(
        r: &Reader<'_>,
        offset: usize,
        what: &'static str,
        size_unit: u16,
        budget: &mut Budget,
    ) -> Result<Self, NsbmdError> {
        r.aligned(offset, 4, what)?;
        let revision = r.u8(offset, what)?;
        let num = r.u8(offset + 1, what)?;
        budget.structures(usize::from(num))?;
        let size_dict_blk = r.u16(offset + 2, what)?;
        let dummy = r.u16(offset + 4, what)?;
        let ofs_entry = r.u16(offset + 6, what)?;
        let mut nodes = Vec::with_capacity(usize::from(num) + 1);
        for i in 0..=usize::from(num) {
            let p = offset + 8 + 4 * i;
            let b = r.bytes(p, 4, what)?;
            nodes.push(TreeNode {
                ref_bit: b[0],
                idx_left: b[1],
                idx_right: b[2],
                idx_entry: b[3],
            });
        }
        let eh = offset + usize::from(ofs_entry);
        let unit = r.u16(eh, what)?;
        if unit != size_unit {
            return Err(NsbmdError::BadValue {
                what,
                field: "sizeUnit",
                offset: eh,
                found: u64::from(unit),
                expected: u64::from(size_unit),
            });
        }
        let ofs_name = r.u16(eh + 2, what)?;
        let data_offset = eh + 4;
        // The data must be readable (bounded: numEntry <= 255).
        r.bytes(data_offset, usize::from(unit) * usize::from(num), what)?;
        let names_at = eh + usize::from(ofs_name);
        let mut names = Vec::with_capacity(usize::from(num));
        for i in 0..usize::from(num) {
            let b = r.array::<16>(names_at + 16 * i, what)?;
            names.push(ResName(b));
        }
        Ok(Self {
            offset,
            revision,
            size_dict_blk,
            dummy,
            ofs_entry,
            nodes,
            size_unit,
            ofs_name,
            names,
            data_offset,
        })
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Absolute offset of entry `i`'s data.
    pub fn entry_data_offset(&self, i: usize) -> usize {
        self.data_offset + usize::from(self.size_unit) * i
    }

    /// Absolute offset of the name table.
    pub fn names_offset(&self) -> usize {
        self.offset + usize::from(self.ofs_entry) + usize::from(self.ofs_name)
    }

    /// Absolute end of the dictionary as its parts lay it out (entry data and names), which is where the ROM's
    /// dictionaries end; compare with `offset + sizeDictBlk`.
    pub fn parts_end(&self) -> usize {
        let data_end = self.entry_data_offset(self.len());
        let names_end = self.names_offset() + 16 * self.len();
        data_end.max(names_end)
    }

    /// Lookup by name exactly as `NNS_G3dGetResDictIdxByName` does (`res_struct_accessor.c:134-194`): a linear
    /// scan below 16 entries, else the patricia walk. Returns the entry index.
    pub fn find(&self, name: &ResName) -> Option<usize> {
        if self.len() < 16 {
            self.find_linear(name)
        } else {
            self.find_tree(name)
        }
    }

    /// Linear scan (first match wins).
    pub fn find_linear(&self, name: &ResName) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    /// The patricia walk (whatever the entry count). Malformed trees (node or bit indices out of range) give
    /// `None`, never a panic; the walk ends because `refBit` strictly decreases.
    pub fn find_tree(&self, name: &ResName) -> Option<usize> {
        let words = name.words();
        let root = self.nodes.first()?;
        if root.idx_left == 0 {
            return None;
        }
        let mut p = *root;
        let mut x = *self.nodes.get(usize::from(root.idx_left))?;
        while p.ref_bit > x.ref_bit {
            p = x;
            let word = *words.get(usize::from(x.ref_bit >> 5))?;
            let bit = (word >> (x.ref_bit & 31)) & 1;
            let next = if bit == 0 { x.idx_left } else { x.idx_right };
            x = *self.nodes.get(usize::from(next))?;
        }
        let i = usize::from(x.idx_entry);
        (self.names.get(i)? == name).then_some(i)
    }

    /// Entries the patricia walk does not find by their own name (spec §4: none in the ROM).
    pub fn tree_misses(&self) -> Vec<usize> {
        (0..self.len())
            .filter(|&i| self.find_tree(&self.names[i]) != Some(i))
            .collect()
    }
}
