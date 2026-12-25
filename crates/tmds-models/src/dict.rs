//! Dictionaries of the game's model files (`docs/formats/nsbmd.md` 4).

use tmds_core::nsbmd::ResName;

fn name16(s: &str) -> [u8; 16] {
    ResName::new(s).map(|n| n.0).unwrap_or([0; 16])
}

fn bit(name: &[u8; 16], b: u8) -> bool {
    let w = usize::from(b >> 5);
    let word = u32::from_le_bytes([
        name[4 * w],
        name[4 * w + 1],
        name[4 * w + 2],
        name[4 * w + 3],
    ]);
    (word >> (b & 31)) & 1 != 0
}

/// A patricia tree as NitroSystem walks it (root node 0, refBit 127; one node per entry).
fn patricia(names: &[[u8; 16]]) -> Vec<[u8; 4]> {
    let mut nodes: Vec<[u8; 4]> = vec![[127, 0, 0, 0]];
    for (i, key) in names.iter().enumerate() {
        let entry = i as u8;
        let new = nodes.len() as u8;
        if nodes[0][1] == 0 {
            nodes.push([0, new, new, entry]);
            nodes[0][1] = new;
            continue;
        }
        let (mut p, mut x) = (0usize, usize::from(nodes[0][1]));
        while nodes[p][0] > nodes[x][0] {
            p = x;
            x = usize::from(if bit(key, nodes[x][0]) {
                nodes[x][2]
            } else {
                nodes[x][1]
            });
        }
        let other = names[usize::from(nodes[x][3])];
        let d = (0..127u8)
            .rev()
            .find(|&b| bit(key, b) != bit(&other, b))
            .unwrap_or(0);
        let (mut p, mut x) = (0usize, usize::from(nodes[0][1]));
        let mut from_right = false;
        while nodes[p][0] > nodes[x][0] && nodes[x][0] > d {
            p = x;
            from_right = bit(key, nodes[x][0]);
            x = usize::from(if from_right { nodes[x][2] } else { nodes[x][1] });
        }
        nodes.push(if bit(key, d) {
            [d, x as u8, new, entry]
        } else {
            [d, new, x as u8, entry]
        });
        if p == 0 {
            nodes[0][1] = new;
        } else if from_right {
            nodes[p][2] = new;
        } else {
            nodes[p][1] = new;
        }
    }
    nodes
}

/// How long a dictionary is.
pub fn dict_size(n: usize, unit: usize) -> usize {
    8 + 4 * (n + 1) + 4 + unit * n + 16 * n
}

/// Names with some bytes for each, and the tree in which the game looks for them if there are 16 or more.
pub fn dict(names: &[String], unit: usize, data: &[Vec<u8>]) -> Vec<u8> {
    let n = names.len();
    let keys: Vec<[u8; 16]> = names.iter().map(|s| name16(s)).collect();
    let ofs_entry = 8 + 4 * (n + 1);
    let size = dict_size(n, unit);
    let mut out = vec![0u8, n as u8];
    out.extend((size as u16).to_le_bytes());
    out.extend(8u16.to_le_bytes());
    out.extend((ofs_entry as u16).to_le_bytes());
    for node in patricia(&keys) {
        out.extend(node);
    }
    out.extend((unit as u16).to_le_bytes());
    out.extend(((4 + unit * n) as u16).to_le_bytes());
    for d in data {
        out.extend(d);
    }
    for k in &keys {
        out.extend(k);
    }
    out
}

/// Up to the next whole word.
pub fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}
