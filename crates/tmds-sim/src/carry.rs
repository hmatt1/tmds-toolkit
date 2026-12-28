//! A [`World`] as bytes, for a worker of the same program that shares no memory with it: a browser's. It is no file format: nothing of it is ever stored, and only the same
//! version reads it.

use std::sync::Arc;

use tmds_core::pieces::Environment;

use crate::math::{Frame, Vec3};
use crate::{CarModel, Rules, TrackMap, World};

#[derive(Default)]
pub(crate) struct Out(Vec<u8>);

impl Out {
    pub(crate) fn number(&mut self, v: i32) {
        self.0.extend(v.to_le_bytes());
    }

    pub(crate) fn numbers(&mut self, all: impl IntoIterator<Item = i32>) {
        all.into_iter().for_each(|v| self.number(v));
    }

    pub(crate) fn long(&mut self, v: u64) {
        self.0.extend(v.to_le_bytes());
    }

    /// How many of something follow.
    pub(crate) fn count(&mut self, n: usize) {
        self.0.extend((n as u32).to_le_bytes());
    }

    pub(crate) fn bytes(&mut self, all: &[u8]) {
        self.count(all.len());
        self.0.extend(all);
    }

    pub(crate) fn frame(&mut self, f: &Frame) {
        self.numbers([f.left, f.up, f.forward, f.position].into_iter().flatten());
    }

    /// Whether there is one, and what it is.
    pub(crate) fn maybe<T>(&mut self, v: Option<T>, put: impl FnOnce(&mut Self, T)) {
        self.number(v.is_some().into());
        if let Some(v) = v {
            put(self, v);
        }
    }
}

/// `None` from any of these: the bytes are not what [`Out`] has written.
pub(crate) struct In<'a>(&'a [u8]);

impl In<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let (own, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(own)
    }

    pub(crate) fn number(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    pub(crate) fn numbers<const N: usize>(&mut self) -> Option<[i32; N]> {
        let mut all = [0; N];
        for v in &mut all {
            *v = self.number()?;
        }
        Some(all)
    }

    pub(crate) fn long(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    pub(crate) fn small(&mut self) -> Option<u8> {
        self.number()?.try_into().ok()
    }

    pub(crate) fn yes(&mut self) -> Option<bool> {
        Some(self.number()? != 0)
    }

    pub(crate) fn bytes(&mut self) -> Option<Vec<u8>> {
        let n = self.number()?.try_into().ok()?;
        Some(self.take(n)?.to_vec())
    }

    pub(crate) fn frame(&mut self) -> Option<Frame> {
        let mut row = || self.numbers::<3>();
        let (left, up, forward, position): (Vec3, Vec3, Vec3, Vec3) =
            (row()?, row()?, row()?, row()?);
        Some(Frame {
            left,
            up,
            forward,
            position,
        })
    }

    pub(crate) fn environment(&mut self) -> Option<Environment> {
        Environment::ALL.get(usize::from(self.small()?)).copied()
    }

    /// As many as were written.
    pub(crate) fn list<T>(
        &mut self,
        mut one: impl FnMut(&mut Self) -> Option<T>,
    ) -> Option<Vec<T>> {
        (0..self.number()?).map(|_| one(self)).collect()
    }

    pub(crate) fn maybe<T>(
        &mut self,
        one: impl FnOnce(&mut Self) -> Option<T>,
    ) -> Option<Option<T>> {
        if self.yes()? {
            one(self).map(Some)
        } else {
            Some(None)
        }
    }
}

impl World {
    /// `None` for one that somebody has changed by hand, or that begins from here ([`World::from_here`]).
    pub fn to_bytes(&self) -> Option<Vec<u8>> {
        if self.from.is_some() || self.car.is_modified() {
            return None;
        }
        let mut out = Out::default();
        out.number(match self.rules {
            Rules::Race => 0,
            Rules::Puzzle => 1,
            Rules::TestDrive => 2,
        });
        self.track.carry(&mut out)?;
        self.car.carry(&mut out);
        let bytes = out.0;
        // It was read back when this returns.
        let same = Self::from_bytes(&bytes)?;
        let is_same = same.rules == self.rules && same.track == self.track && same.car == self.car;
        is_same.then_some(bytes)
    }

    /// What [`World::to_bytes`] of the same version has written.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut own = In(bytes);
        let rules = match own.number()? {
            0 => Rules::Race,
            1 => Rules::Puzzle,
            2 => Rules::TestDrive,
            _ => return None,
        };
        let track = Arc::new(TrackMap::carried(&mut own)?);
        let car = Arc::new(CarModel::carried(&mut own)?);
        own.0.is_empty().then(|| Self {
            rules,
            ..Self::new(track, car)
        })
    }
}
