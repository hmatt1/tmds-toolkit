//! Footprint shapes and their rotation (`docs/formats/track-pieces.md` §2).

/// One footprint shape (`TrackPieceShape`): sizes in cells and the occupancy grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    /// The shape id (`TrackPieceShape::id`), 0..57.
    pub id: u8,
    /// `[sx, sy, sz]`: cells along x, y (height), z.
    pub size: [u8; 3],
    /// `unk_0b`: 1 when the grid has empty cells (the editor's undo then searches the occupied cells).
    pub unk_0b: u8,
    /// Where `getGrid` points in overlay 2.
    pub grid_address: u32,
    /// `sx × sy × sz` bytes; cell `(i, y, z)` is byte `(y × sz + z) × sx + i`. Nonzero means occupied.
    pub grid: Vec<u8>,
}

/// A grid turned by `rotateShapeGrid`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RotatedGrid {
    /// Rotated `[sx', sy, sz']`.
    pub size: [u8; 3],
    /// Same layout as [`Shape::grid`] with the rotated sizes.
    pub cells: Vec<u8>,
}

impl RotatedGrid {
    /// Byte at `(i, y, z)` of the rotated grid.
    pub fn cell(&self, i: usize, y: usize, z: usize) -> Option<u8> {
        let [sx, sy, sz] = self.size.map(usize::from);
        if i >= sx || y >= sy || z >= sz {
            return None;
        }
        self.cells.get((y * sz + z) * sx + i).copied()
    }

    /// Occupied cells as offsets from the piece's cell: `(dx, dy, dz, byte)` with dx = i − (sx' − 1) ≤ 0,
    /// dy = y ≥ 0, dz = z ≥ 0 (a piece at cell (gx, gy, gz) covers x = gx − sx' + 1 ..= gx, y = gy .., z = gz ..).
    pub fn occupied(&self) -> Vec<(i32, i32, i32, u8)> {
        let [sx, sy, sz] = self.size.map(usize::from);
        let mut out = Vec::new();
        for y in 0..sy {
            for z in 0..sz {
                for i in 0..sx {
                    if let Some(b) = self.cell(i, y, z).filter(|&b| b != 0) {
                        let dx = i as i32 - (sx as i32 - 1);
                        out.push((dx, y as i32, z as i32, b));
                    }
                }
            }
        }
        out
    }
}

impl Shape {
    pub fn sx(&self) -> u8 {
        self.size[0]
    }

    pub fn sy(&self) -> u8 {
        self.size[1]
    }

    pub fn sz(&self) -> u8 {
        self.size[2]
    }

    /// Whether some cell is empty (on the ROM, exactly when `unk_0b` is 1).
    pub fn has_holes(&self) -> bool {
        self.grid.contains(&0)
    }

    /// Byte at `(i, y, z)` of the unrotated grid.
    pub fn cell(&self, i: usize, y: usize, z: usize) -> Option<u8> {
        let [sx, sy, sz] = self.size.map(usize::from);
        if i >= sx || y >= sy || z >= sz {
            return None;
        }
        self.grid.get((y * sz + z) * sx + i).copied()
    }

    /// Sizes after `rotation` quarter turns: x and z swap for rotations 1 and 3.
    pub fn rotated_size(&self, rotation: u8) -> [u8; 3] {
        let [sx, sy, sz] = self.size;
        if rotation % 2 == 1 {
            [sz, sy, sx]
        } else {
            [sx, sy, sz]
        }
    }

    /// `rotateShapeGrid(rotation, shape)`; `None` for a rotation above 3 (the game would return a stale buffer).
    pub fn rotate(&self, rotation: u8) -> Option<RotatedGrid> {
        if rotation > 3 {
            return None;
        }
        let [sx, sy, sz] = self.size.map(usize::from);
        let src = |i: usize, y: usize, z: usize| self.cell(i, y, z).unwrap_or(0);
        let mut cells = Vec::with_capacity(sx * sy * sz);
        if (sx == 1 && sz == 1) || rotation == 0 {
            cells.extend_from_slice(&self.grid);
        } else {
            match rotation {
                1 => {
                    for y in 0..sy {
                        for x in (0..sx).rev() {
                            for z in 0..sz {
                                cells.push(src(x, y, z));
                            }
                        }
                    }
                }
                2 => {
                    let layer = sx * sz;
                    for y in 0..sy {
                        for i in 0..layer {
                            let k = y * layer + layer - i - 1;
                            cells.push(self.grid.get(k).copied().unwrap_or(0));
                        }
                    }
                }
                _ => {
                    for y in 0..sy {
                        for x in 0..sx {
                            for z in (0..sz).rev() {
                                cells.push(src(x, y, z));
                            }
                        }
                    }
                }
            }
        }
        let size = if sx == 1 && sz == 1 {
            self.size
        } else {
            self.rotated_size(rotation)
        };
        Some(RotatedGrid { size, cells })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(size: [u8; 3], grid: Vec<u8>) -> Shape {
        Shape {
            id: 0,
            size,
            unk_0b: 0,
            grid_address: 0,
            grid,
        }
    }

    #[test]
    fn rotation_matches_the_spec_table() {
        // 3 × 1 × 2: rows z = 0: [1 2 3], z = 1: [4 5 6].
        let s = shape([3, 1, 2], vec![1, 2, 3, 4, 5, 6]);
        for rot in 0..4u8 {
            let r = s.rotate(rot).unwrap();
            let [sx, _, sz] = s.size.map(usize::from);
            let [rx, _, rz] = r.size.map(usize::from);
            for i in 0..rx {
                for z in 0..rz {
                    let expected = match rot {
                        0 => s.cell(i, 0, z),
                        1 => s.cell(sx - 1 - z, 0, i),
                        2 => s.cell(sx - 1 - i, 0, sz - 1 - z),
                        _ => s.cell(z, 0, sz - 1 - i),
                    };
                    assert_eq!(r.cell(i, 0, z), expected, "rot {rot} ({i}, {z})");
                }
            }
        }
        assert!(s.rotate(4).is_none());
    }

    #[test]
    fn occupied_offsets_extend_minus_x_plus_z() {
        let s = shape([2, 1, 2], vec![1, 1, 0, 1]);
        let occ = s.rotate(0).unwrap().occupied();
        assert_eq!(occ, vec![(-1, 0, 0, 1), (0, 0, 0, 1), (0, 0, 1, 1)]);
    }
}
