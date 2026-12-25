//! The tries of a training that go into its ghost pack (`docs/formats/ghost-pack.md`), and which of them stay when there are too many.
//!
//! What stays: the first, the last, every one that was the best so far, and of all others every n-th. When it is full n doubles, so those that are
//! left lie evenly over the training, however long it becomes. The best ones get a quarter of the room at most: a training that gets better in many small steps
//! would leave none for the others.

use tmds_sim::pack::{Common, Pack, PackError, Row, Writer};
use tmds_sim::{Buttons, Events, State, Stop, World, step};

/// The fewest tries that a limit can say: the first, the last, and some best ones have to fit.
pub const FEWEST: usize = 10;
/// Before any car has finished, coming so much closer to the finish than all others is a new best.
const CLOSER_M: f32 = 5.0;

/// How good a try is; the smallest is the best.
fn rank(row: &Row) -> (i32, f32) {
    match row.finish_time {
        Some(time) => (time, 0.0),
        None => (i32::MAX, row.to_finish_m.unwrap_or(f32::INFINITY)),
    }
}

fn is_better(new: (i32, f32), than: Option<(i32, f32)>) -> bool {
    than.is_none_or(|old| new.0 < old.0 || new.0 == old.0 && new.1 < old.1 - CLOSER_M)
}

pub struct Keeper {
    writer: Writer,
    most: usize,
    most_bytes: usize,
    /// Of all others every so many-th stays.
    every: u32,
    /// All that have ended, kept or not.
    seen: u32,
    best: Option<(i32, f32)>,
    /// The numbers of those that were the best when they ended, the last one is the best.
    bests: Vec<u32>,
}

impl Keeper {
    /// `most` tries in at most `most_bytes`.
    pub fn new(common: Common, most: usize, most_bytes: usize) -> Result<Self, PackError> {
        Ok(Self {
            writer: Writer::new(common)?,
            most: most.max(FEWEST),
            most_bytes,
            every: 1,
            seen: 0,
            best: None,
            bests: Vec::new(),
        })
    }

    /// To go on with the pack of a training that was stopped. Everything that has to be known is in it.
    pub fn go_on(pack: &Pack, most: usize, most_bytes: usize) -> Self {
        let mut out = Self {
            writer: Writer::from_pack(pack),
            most: most.max(FEWEST),
            most_bytes,
            every: 1 << 31,
            seen: pack.rows().last().map_or(0, |r| r.number),
            best: None,
            bests: Vec::new(),
        };
        for row in pack.rows() {
            out.look(row);
        }
        for row in pack.rows() {
            // The last one may be there only because it is the last.
            if row.number < out.seen && !out.bests.contains(&row.number) && row.number > 1 {
                out.every = out.every.min(1 << (row.number - 1).trailing_zeros());
            }
        }
        if out.every == 1 << 31 {
            out.every = 1;
        }
        out
    }

    pub fn common(&self) -> &Common {
        self.writer.common()
    }

    /// How many are kept, and of how many.
    pub fn count(&self) -> (usize, u32) {
        (self.writer.rows().len(), self.seen)
    }

    /// Notes whether it is the best so far.
    fn look(&mut self, row: &Row) {
        if is_better(rank(row), self.best) {
            self.best = Some(rank(row));
            self.bests.push(row.number);
        }
    }

    /// Leaves out what does not stay by the rules above. The last one always does.
    fn thin(&mut self) {
        let (every, last, bests) = (self.every, self.seen, &self.bests);
        self.writer.retain(|r| {
            (r.number - 1).is_multiple_of(every)
                || r.number == last
                || bests.binary_search(&r.number).is_ok()
        });
    }

    /// Leaves out about half of the best ones if they are too many, else about half of the others. `false`: nothing can go.
    fn halve(&mut self) -> bool {
        let before = self.writer.rows().len();
        while self.writer.rows().len() == before {
            let others_can_go = self.every <= self.seen / 2;
            let too_many = self.bests.len() > before / 4 || !others_can_go;
            if self.bests.len() > 2 && too_many {
                // Every second one, but the last is the best of all.
                let last = self.bests.len() - 1;
                let mut i = 0;
                self.bests.retain(|_| {
                    i += 1;
                    i % 2 == 1 || i > last
                });
            } else if others_can_go {
                self.every *= 2;
            } else {
                return false;
            }
            self.thin();
        }
        true
    }

    /// The next try that has ended: its number is given here. `row` without it.
    ///
    /// # Errors
    /// The format has no place for it. It counts all the same.
    pub fn add(
        &mut self,
        row: Row,
        presses: impl IntoIterator<Item = (Buttons, u32)>,
    ) -> Result<(), PackError> {
        self.seen += 1;
        let row = Row {
            number: self.seen,
            ..row
        };
        // The one before is no longer the last.
        self.thin();
        self.writer.push(row, presses)?;
        self.look(&row);
        while self.writer.rows().len() > self.most && self.halve() {}
        Ok(())
    }

    /// The pack as it is now, below its limits: if it takes too much room, more of them go.
    pub fn file(&mut self) -> Result<Vec<u8>, PackError> {
        loop {
            match self.writer.to_file() {
                Ok(file) if file.len() <= self.most_bytes => return Ok(file),
                Ok(_) | Err(PackError::Full) => {}
                Err(e) => return Err(e),
            }
            if !self.halve() {
                return Err(PackError::Full);
            }
        }
    }
}

/// The state after so many updates of these presses, from `state` on.
pub fn drive_on(
    world: &World,
    mut state: State,
    presses: &[(Buttons, u32)],
) -> Result<State, Stop> {
    for &(held, updates) in presses {
        for _ in 0..updates {
            let _: Events = step(world, &mut state, held, &mut ())?;
        }
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use tmds_core::pieces::Environment;
    use tmds_sim::ghost::{About, Kind, TrackRef};
    use tmds_sim::pack::{FINISHED, Training};

    use super::*;

    fn common() -> Common {
        Common {
            track: TrackRef {
                fingerprint: [7; 20],
                name: None,
                layout: None,
            },
            kind: Kind::Race,
            balloon: 0,
            own_ground: None,
            about: About::default(),
            training: Training::default(),
            sim_version: 1,
            car: Environment::Stadium,
            car_numbers: 1,
            meshes: 2,
            beginning: vec![Buttons::NONE; 181],
            other_parts: vec![],
        }
    }

    fn row(time: Option<i32>, left: f32) -> Row {
        Row {
            decisions: 0,
            number: 0,
            updates: 0,
            finish_time: time,
            to_finish_m: Some(left),
            points: 0.0,
            end: if time.is_some() { FINISHED } else { 3 },
            respawns: 0,
            check: 0,
        }
    }

    fn numbers(k: &Keeper) -> Vec<u32> {
        k.writer.rows().map(|r| r.number).collect()
    }

    /// Slowly better, with much chance: 20 000 tries.
    fn long(most: usize, most_bytes: usize, stop_at: Option<u32>) -> Keeper {
        let mut k = Keeper::new(common(), most, most_bytes).unwrap();
        for i in 0..20_000i32 {
            let chance = (i.wrapping_mul(7919)) % 1000;
            let done = i > 5000 && chance > 400;
            let of = match done {
                true => row(Some(400_000 - 10 * i + chance), 0.0),
                false => row(None, 1000.0 - i as f32 / 30.0 + chance as f32 / 9.0),
            };
            let presses = (0..100).map(|p| ([Buttons::ACCELERATE, Buttons::LEFT][p % 2], 4));
            k.add(of, presses).unwrap();
            if Some(k.seen) == stop_at {
                let file = k.file().unwrap();
                k = Keeper::go_on(&Pack::read(&file).unwrap(), most, most_bytes);
            }
        }
        k
    }

    #[test]
    fn what_stays_lies_evenly_over_the_training() {
        let mut k = long(500, usize::MAX, None);
        let all = numbers(&k);
        assert!((250..=500).contains(&all.len()), "{}", all.len());
        assert_eq!((all[0], *all.last().unwrap(), k.seen), (1, 20_000, 20_000));
        // No part of the training is missing.
        let gap = all.windows(2).map(|w| w[1] - w[0]).max().unwrap();
        assert!(gap <= k.every && gap <= 100, "{gap}, every {}", k.every);
        // The best of all is there.
        let best = k.writer.rows().filter_map(|r| r.finish_time).min().unwrap();
        assert_eq!(Some((best, 0.0)), k.best);
        assert_eq!(*k.bests.last().unwrap(), {
            let is_it = |r: &&Row| r.finish_time == Some(best);
            k.writer.rows().find(is_it).unwrap().number
        });
        assert!(k.file().unwrap().len() < 500 * 160);
    }

    #[test]
    fn room_is_a_limit_as_well() {
        let mut k = long(5000, 60_000, None);
        assert!(k.count().0 > 2000);
        let file = k.file().unwrap();
        assert!((20_000..=60_000).contains(&file.len()), "{}", file.len());
        assert_eq!(Pack::read(&file).unwrap().rows().len(), k.count().0);
        assert_eq!(numbers(&k).last(), Some(&20_000));
        // One that nothing fits into.
        let mut k = long(10, 100, None);
        assert_eq!(k.file(), Err(PackError::Full));
    }

    /// Not the same tries stay as without a stop: of what was left out before it nobody knows whether it was better. But they lie as evenly.
    #[test]
    fn after_a_stop_it_goes_on() {
        let through = long(500, usize::MAX, None);
        for at in [3, 700, 9999] {
            let k = long(500, usize::MAX, Some(at));
            let all = numbers(&k);
            assert_eq!(
                (k.seen, k.every, k.best),
                (20_000, through.every, through.best)
            );
            assert_eq!((all[0], *all.last().unwrap()), (1, 20_000));
            assert!((250..=500).contains(&all.len()), "{at}: {}", all.len());
            assert!(all.windows(2).all(|w| w[1] - w[0] <= k.every), "{at}");
        }
    }

    #[test]
    fn few_tries_all_stay_and_a_tiny_limit_holds() {
        let mut k = Keeper::new(common(), 1, usize::MAX).unwrap();
        for i in 0..FEWEST as i32 {
            k.add(row(None, 100.0 - i as f32), [(Buttons::ACCELERATE, 4)])
                .unwrap();
        }
        assert_eq!(k.count(), (FEWEST, FEWEST as u32));
        // Each one the best so far, and still no more than that.
        for i in 0..5000 {
            k.add(row(Some(10_000 - i), 0.0), [(Buttons::ACCELERATE, 4)])
                .unwrap();
            assert!(k.count().0 <= FEWEST);
        }
        assert_eq!(numbers(&k)[0], 1);
        assert_eq!(k.best, Some((5001, 0.0)));
    }
}
