//! Polygons in the order that sends the fewest corners: the DS holds 6144 of them for a picture, and in a strip two neighbours send their common ones once.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::hash::Hash;

/// As the command that begins one counts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Triangles = 0,
    Quads = 1,
    TriangleStrip = 2,
    QuadStrip = 3,
}

/// So many polygons are looked at behind an edge. More than one is unusual.
const NEIGHBOURS: usize = 8;

/// Polygons with the same number of corners, to be found by their edges.
struct Set<T> {
    all: Vec<Vec<T>>,
    /// Who goes from the first to the second.
    edges: HashMap<(T, T), Vec<usize>>,
    is_used: Vec<bool>,
}

/// A strip that could be made: whose polygons, and its corners.
type Way<T> = (Vec<usize>, Vec<T>);

impl<T: Copy + Eq + Hash> Set<T> {
    fn new(all: Vec<Vec<T>>) -> Self {
        let mut edges: HashMap<(T, T), Vec<usize>> = HashMap::new();
        for (i, p) in all.iter().enumerate() {
            for k in 0..p.len() {
                let edge = (p[k], p[(k + 1) % p.len()]);
                edges.entry(edge).or_default().push(i);
            }
        }
        let is_used = vec![false; all.len()];
        Self {
            all,
            edges,
            is_used,
        }
    }

    /// One that goes from `a` to `b` and is free, and its corners from `a` on.
    fn from(&self, a: T, b: T, taken: &HashSet<usize>) -> Option<(usize, Vec<T>)> {
        let there = self.edges.get(&(a, b))?.iter().take(NEIGHBOURS);
        let mut there = there.filter(|&&i| !self.is_used[i] && !taken.contains(&i));
        let i = *there.next()?;
        let p = &self.all[i];
        let n = p.len();
        let k = (0..n).find(|&k| (p[k], p[(k + 1) % n]) == (a, b))?;
        Some((i, (0..n).map(|j| p[(k + j) % n]).collect()))
    }

    fn neighbours(&self, i: usize) -> Vec<usize> {
        let p = &self.all[i];
        let n = p.len();
        let none = HashSet::from([i]);
        let of = |k: usize| self.from(p[(k + 1) % n], p[k], &none).map(|(i, _)| i);
        (0..n).filter_map(of).collect()
    }

    /// The strips, and the corners of those that are in none.
    fn strips(mut self, way: impl Fn(&Self, usize) -> Way<T>) -> (Vec<Vec<T>>, Vec<T>) {
        let (mut strips, mut single) = (Vec::new(), Vec::new());
        // Those first that have the fewest others beside them, or they are left over.
        let mut degree: Vec<usize> = (0..self.all.len())
            .map(|i| self.neighbours(i).len())
            .collect();
        let mut order: BTreeSet<(usize, usize)> =
            degree.iter().enumerate().map(|(i, d)| (*d, i)).collect();
        while let Some((_, i)) = order.pop_first() {
            let (members, corners) = way(&self, i);
            for &m in &members {
                self.is_used[m] = true;
                order.remove(&(degree[m], m));
            }
            if members.len() > 1 {
                strips.push(corners);
            } else {
                single.extend(&self.all[i]);
            }
            for m in members {
                // Who had this one beside it.
                let p = self.all[m].clone();
                for k in 0..p.len() {
                    let edge = (p[(k + 1) % p.len()], p[k]);
                    let beside = self.edges.get(&edge).into_iter().flatten();
                    let beside: Vec<usize> = beside.take(NEIGHBOURS).copied().collect();
                    for b in beside {
                        if !self.is_used[b] && order.remove(&(degree[b], b)) {
                            degree[b] = self.neighbours(b).len();
                            order.insert((degree[b], b));
                        }
                    }
                }
            }
        }
        (strips, single)
    }
}

fn longest<T>(ways: impl Iterator<Item = Way<T>>) -> Way<T> {
    // The first of equal ones, so that the same polygons always give the same strips.
    let longer = |best: Way<T>, w: Way<T>| if w.0.len() > best.0.len() { w } else { best };
    ways.reduce(longer).unwrap_or_default()
}

/// Corners in pairs, each pair a side that two squares have in common: 0 1, 3 2 go round the first one.
fn of_squares<T: Copy + Eq + Hash>(s: &Set<T>, i: usize) -> Way<T> {
    let q = &s.all[i];
    longest((0..2).map(|r| {
        let at = |k: usize| q[(r + k) % 4];
        let mut taken = HashSet::from([i]);
        let mut members = vec![i];
        let mut sides = VecDeque::from([(at(0), at(1)), (at(3), at(2))]);
        while let Some(&(x, y)) = sides.back()
            && let Some((n, c)) = s.from(x, y, &taken)
        {
            taken.insert(n);
            members.push(n);
            sides.push_back((c[3], c[2]));
        }
        while let Some(&(x, y)) = sides.front()
            && let Some((n, c)) = s.from(y, x, &taken)
        {
            taken.insert(n);
            members.push(n);
            sides.push_front((c[2], c[3]));
        }
        let corners = sides.into_iter().flat_map(|(a, b)| [a, b]);
        (members, corners.collect())
    }))
}

/// Each corner after the second makes a triangle with the two before it, every other one the other way round.
fn of_triangles<T: Copy + Eq + Hash>(s: &Set<T>, i: usize) -> Way<T> {
    let t = &s.all[i];
    longest((0..3).map(|r| {
        let mut taken = HashSet::from([i]);
        let mut members = vec![i];
        let mut c = VecDeque::from([t[r], t[(r + 1) % 3], t[(r + 2) % 3]]);
        loop {
            let (a, b) = (c[c.len() - 2], c[c.len() - 1]);
            // The next one's number is that of its first corner.
            let is_even = c.len().is_multiple_of(2);
            let (a, b) = if is_even { (a, b) } else { (b, a) };
            let Some((n, p)) = s.from(a, b, &taken) else {
                break;
            };
            taken.insert(n);
            members.push(n);
            c.push_back(p[2]);
        }
        // Two at once before the first, or all others would be turned round.
        while let Some((n, p)) = s.from(c[1], c[0], &taken) {
            taken.insert(n);
            let Some((m, q)) = s.from(p[2], c[0], &taken) else {
                taken.remove(&n);
                break;
            };
            taken.insert(m);
            members.extend([n, m]);
            c.push_front(p[2]);
            c.push_front(q[2]);
        }
        (members, c.into_iter().collect())
    }))
}

/// Polygons of three or four corners, as what the DS is told to draw.
pub fn strips<T: Copy + Eq + Hash>(polygons: &[Vec<T>]) -> Vec<(Kind, Vec<T>)> {
    let of =
        |n: usize| -> Vec<Vec<T>> { polygons.iter().filter(|p| p.len() == n).cloned().collect() };
    let (squares, single) = Set::new(of(4)).strips(of_squares);
    let squares = squares.into_iter().map(|c| (Kind::QuadStrip, c));
    let mut out: Vec<(Kind, Vec<T>)> = squares.collect();
    out.push((Kind::Quads, single));
    let (triangles, single) = Set::new(of(3)).strips(of_triangles);
    out.extend(triangles.into_iter().map(|c| (Kind::TriangleStrip, c)));
    out.push((Kind::Triangles, single));
    out.retain(|(_, c)| !c.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the DS makes of it (nds-3d.md 3), each polygon beginning with its least corner.
    fn drawn(all: &[(Kind, Vec<u32>)]) -> Vec<Vec<u32>> {
        let mut out: Vec<Vec<u32>> = Vec::new();
        for (kind, c) in all {
            match kind {
                Kind::Triangles => out.extend(c.chunks(3).map(<[u32]>::to_vec)),
                Kind::Quads => out.extend(c.chunks(4).map(<[u32]>::to_vec)),
                Kind::TriangleStrip => out.extend((0..c.len() - 2).map(|k| {
                    if k % 2 == 0 {
                        vec![c[k], c[k + 1], c[k + 2]]
                    } else {
                        vec![c[k + 1], c[k], c[k + 2]]
                    }
                })),
                Kind::QuadStrip => out.extend(
                    (0..c.len() - 2)
                        .step_by(2)
                        .map(|k| vec![c[k], c[k + 1], c[k + 3], c[k + 2]]),
                ),
            }
        }
        sorted(out)
    }

    fn sorted(mut all: Vec<Vec<u32>>) -> Vec<Vec<u32>> {
        for p in &mut all {
            let least = (0..p.len()).min_by_key(|&k| p[k]).unwrap_or(0);
            p.rotate_left(least);
        }
        all.sort();
        all
    }

    /// A field of squares, `cut`: every one in two triangles.
    fn field(wide: u32, long: u32, cut: bool) -> Vec<Vec<u32>> {
        let at = |x: u32, z: u32| z * (wide + 1) + x;
        let mut out = Vec::new();
        for z in 0..long {
            for x in 0..wide {
                let q = [at(x, z), at(x + 1, z), at(x + 1, z + 1), at(x, z + 1)];
                if cut {
                    out.extend([vec![q[0], q[1], q[2]], vec![q[0], q[2], q[3]]]);
                } else {
                    out.push(q.to_vec());
                }
            }
        }
        out
    }

    #[test]
    fn strips_are_the_same_polygons_with_fewer_corners() {
        let count = |all: &[(Kind, Vec<u32>)]| all.iter().map(|(_, c)| c.len()).sum::<usize>();
        for (polygons, most) in [
            (field(1, 1, false), 4),
            (field(8, 1, false), 18),
            (field(8, 8, false), 8 * 18),
            (field(1, 1, true), 4),
            (field(8, 1, true), 18),
            (field(8, 8, true), 8 * 18 + 12),
            // With holes in it, and turned about so that nothing begins where it should.
            (
                field(9, 7, true).into_iter().step_by(3).collect::<Vec<_>>(),
                3 * 42,
            ),
        ] {
            let mut turned = polygons.clone();
            for (i, p) in turned.iter_mut().enumerate() {
                p.rotate_left(i % 3);
            }
            turned.reverse();
            for p in [&polygons, &turned] {
                let s = strips(p);
                assert_eq!(drawn(&s), sorted(polygons.clone()));
                assert!(count(&s) <= most, "{} of {most}", count(&s));
                assert_eq!(s, strips(p), "always the same");
            }
        }
        // Many on one edge, and one that is there twice.
        let mut fan: Vec<Vec<u32>> = (2..300).map(|i| vec![0, 1, i]).collect();
        fan.push(vec![1, 0, 300]);
        fan.push(vec![0, 1, 2]);
        assert_eq!(drawn(&strips(&fan)), sorted(fan));
    }
}
