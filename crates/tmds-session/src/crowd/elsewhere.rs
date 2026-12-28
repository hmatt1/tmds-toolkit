//! Tries that are driven by a worker that shares no memory with this program: a browser's (`docs/studio/crowds.md` 2). It gets the pack and the world as bytes once, then
//! only the numbers of tries, and sends their ways back. Whether a try is the one in the training is found out there, by the same code.

use std::sync::Arc;

use tmds_sim::World;
use tmds_sim::pack::{Pack, Writer};

use super::{Portion, Way};

/// What a worker drives on.
pub struct Elsewhere {
    pack: Arc<Pack>,
    world: World,
}

impl Elsewhere {
    /// From what [`Portion::to_go_elsewhere`] gives. `None`: something of it is not what it was here, and nobody must drive on that.
    pub fn open(pack: &[u8], world: &[u8]) -> Option<Self> {
        let pack = Arc::new(Pack::read(pack).ok()?);
        let world = World::from_bytes(world)?;
        pack.common().fits(&world).ok()?;
        Some(Self { pack, world })
    }

    /// Drives these tries: for [`Portion::come_back`]. Numbers that the pack does not have are left out.
    pub fn drive(&self, tries: &[u32]) -> Vec<u8> {
        let there = |i: &u32| (*i as usize) < self.pack.rows().len();
        let mut p = Portion {
            crowd: 0,
            pack: Arc::clone(&self.pack),
            world: self.world.clone(),
            list: tries.iter().copied().filter(there).collect(),
            now: None,
            done: Vec::new(),
        };
        p.go(|| true);
        let mut out = Vec::new();
        for (i, way) in &p.done {
            out.extend(i.to_le_bytes());
            out.push(way.is_some().into());
            if let Some(way) = way {
                way.put(&mut out);
            }
        }
        out
    }
}

impl Portion {
    /// Whether both are of one training on one track, so that a worker for the one can drive the other.
    pub fn is_of_the_same(&self, other: &Self) -> bool {
        let (a, b) = (&self.world, &other.world);
        Arc::ptr_eq(&self.pack, &other.pack)
            && Arc::ptr_eq(&a.track, &b.track)
            && Arc::ptr_eq(&a.car, &b.car)
            && a.rules == b.rules
    }

    /// The pack and the world as bytes. `None`: this world can only be driven on here.
    pub fn to_go_elsewhere(&self) -> Option<[Vec<u8>; 2]> {
        let pack = Writer::from_pack(&self.pack).to_file().ok()?;
        Some([pack, self.world.to_bytes()?])
    }

    /// The tries that are still to be driven. One that was begun here begins anew elsewhere.
    pub fn tries(&self) -> Vec<u32> {
        let now = self.now.iter().map(|(i, _)| *i);
        self.list.iter().copied().chain(now).collect()
    }

    /// Takes in what [`Elsewhere::drive`] has made of [`Portion::tries`]. Whether it is just that; if not, the portion is as it was, and can be driven here.
    pub fn come_back(&mut self, mut bytes: &[u8]) -> bool {
        let mut wanted = self.tries();
        let mut done = Vec::with_capacity(wanted.len());
        while let Some((i, rest)) = bytes.split_first_chunk() {
            let i = u32::from_le_bytes(*i);
            let Some((has_way, rest)) = rest.split_first() else {
                return false;
            };
            bytes = rest;
            let way = match has_way {
                0 => None,
                _ => match Way::got(&mut bytes) {
                    Some(way) => Some(way),
                    None => return false,
                },
            };
            let Some(at) = wanted.iter().position(|w| *w == i) else {
                return false;
            };
            wanted.swap_remove(at);
            done.push((i, way));
        }
        if !wanted.is_empty() || !bytes.is_empty() {
            return false;
        }
        (self.list, self.now) = (Vec::new(), None);
        self.done.extend(done);
        true
    }
}
