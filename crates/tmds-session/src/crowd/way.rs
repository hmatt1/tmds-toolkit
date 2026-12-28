//! The way of a try, small enough for thousands of them: where the car was at every second step, how it was turned, its wheels. Between two of them it is
//! moved on in a straight line, which is off by millimetres. It is for looking at. Whoever wants the drive itself has the buttons.

use tmds_core::cars::CarPose;
use tmds_core::ghosts::{Ghost, roll_wheels};
use tmds_core::tracks::Mtx43;

/// Steps from one sample to the next.
const EVERY: usize = 2;
/// Samples with a common place to start from.
const BLOCK: usize = 16;
/// Farther than this from one sample to the next a car does not drive (u): it was put back.
const JUMP: f32 = 4.0 * EVERY as f32;
const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// So far a line may be from where the car was at each moment (u): a hand's width, of a car that is 2 wide.
const LINE_OFF: f32 = 0.12;
/// Samples that one stretch of a line may reach over.
const LONGEST: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Sample {
    /// From the middle of its block, in units of the block.
    at: [i16; 3],
    /// A quaternion: which number is the largest, and the three others with 10 bits each.
    turned: [u16; 2],
    steering: i8,
    lean: i8,
    /// As in a ghost, the mean of the two in front and of the two behind.
    springs: [u8; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Block {
    /// fx32 raw.
    middle: [i32; 3],
    /// How far the car has driven by its first sample (u).
    driven: f32,
    /// A unit of the samples' places is so many bits of an fx32.
    shift: u8,
}

/// See the module's text.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    /// Steps: the last one is where it ends.
    last: u32,
    blocks: Box<[Block]>,
    samples: Box<[Sample]>,
    /// The samples that a line goes through.
    line: Box<[u16]>,
}

/// Where a car is in a picture: the rows of its rotation, and its place in u.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarPlace {
    pub rotation: [[f32; 3]; 3],
    pub position: [f32; 3],
}

/// The quaternion of a matrix whose rows are the car's axes.
fn quaternion(m: [[f32; 3]; 3]) -> [f32; 4] {
    let trace = m[0][0] + m[1][1] + m[2][2];
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [
            s / 4.0,
            (m[1][2] - m[2][1]) / s,
            (m[2][0] - m[0][2]) / s,
            (m[0][1] - m[1][0]) / s,
        ]
    } else {
        let i = (0..3)
            .max_by(|a, b| m[*a][*a].total_cmp(&m[*b][*b]))
            .unwrap_or(0);
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        let s = (1.0 + m[i][i] - m[j][j] - m[k][k]).max(1e-6).sqrt() * 2.0;
        let mut q = [0.0; 4];
        q[0] = (m[j][k] - m[k][j]) / s;
        q[1 + i] = s / 4.0;
        q[1 + j] = (m[i][j] + m[j][i]) / s;
        q[1 + k] = (m[i][k] + m[k][i]) / s;
        q
    };
    normal(q)
}

fn normal(q: [f32; 4]) -> [f32; 4] {
    let long = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if long > 1e-6 {
        q.map(|v| v / long)
    } else {
        [1.0, 0.0, 0.0, 0.0]
    }
}

fn rows([w, x, y, z]: [f32; 4]) -> [[f32; 3]; 3] {
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + w * z),
            2.0 * (x * z - w * y),
        ],
        [
            2.0 * (x * y - w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + w * x),
        ],
        [
            2.0 * (x * z + w * y),
            2.0 * (y * z - w * x),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

fn pack(q: [f32; 4]) -> [u16; 2] {
    let largest = (0..4)
        .max_by(|a, b| q[*a].abs().total_cmp(&q[*b].abs()))
        .unwrap_or(0);
    let sign = if q[largest] < 0.0 { -1.0 } else { 1.0 };
    let mut bits = largest as u32;
    for (i, v) in q.iter().enumerate() {
        if i != largest {
            let share = (v * sign / HALF + 1.0) / 2.0;
            bits = bits << 10 | (share * 1023.0).round().clamp(0.0, 1023.0) as u32;
        }
    }
    [(bits >> 16) as u16, bits as u16]
}

fn unpack([high, low]: [u16; 2]) -> [f32; 4] {
    let bits = u32::from(high) << 16 | u32::from(low);
    let largest = (bits >> 30) as usize;
    let mut q = [0.0f32; 4];
    let (mut left, mut sum) = (3, 0.0);
    for (i, v) in q.iter_mut().enumerate() {
        if i != largest {
            left -= 1;
            let share = (bits >> (10 * left) & 1023) as f32 / 1023.0;
            *v = (share * 2.0 - 1.0) * HALF;
            sum += *v * *v;
        }
    }
    q[largest] = (1.0 - sum).max(0.0).sqrt();
    normal(q)
}

/// Between two samples.
struct Between<'a> {
    a: (&'a Block, &'a Sample),
    b: (&'a Block, &'a Sample),
    /// How far from the first to the second.
    share: f32,
}

impl Block {
    fn place(&self, s: &Sample) -> [f32; 3] {
        std::array::from_fn(|k| {
            (self.middle[k] + (i32::from(s.at[k]) << self.shift)) as f32 / 4096.0
        })
    }
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

impl Way {
    /// `None` for a ghost without records.
    pub fn of(ghost: &Ghost) -> Option<Self> {
        let records = ghost.records();
        let last = records.len().checked_sub(1)?;
        let distances = ghost.distances_u();
        let count = last.div_ceil(EVERY) + 1;
        let step = |i: usize| (i * EVERY).min(last);
        let mut blocks = Vec::with_capacity(count.div_ceil(BLOCK));
        let mut samples = Vec::with_capacity(count);
        for from in (0..count).step_by(BLOCK) {
            let own = from..(from + BLOCK).min(count);
            let at = |i: usize| records[step(i)].position();
            let span: [(i32, i32); 3] = std::array::from_fn(|k| {
                let all = own.clone().map(|i| at(i)[k]);
                all.fold((i32::MAX, i32::MIN), |(l, h), v| (l.min(v), h.max(v)))
            });
            let middle = span.map(|(low, high)| low + (high - low) / 2);
            // Half of the longest side has to fit into 15 bits.
            let half = span.iter().map(|(low, high)| (high - low) / 2 + 1).max();
            let shift = (32 - half.unwrap_or(1).leading_zeros()).saturating_sub(15) as u8;
            blocks.push(Block {
                middle,
                driven: distances.get(step(from)).copied().unwrap_or(0.0) as f32,
                shift,
            });
            for i in own {
                let r = &records[step(i)];
                let (s, m) = (r.state(), r.matrix().m);
                let axes = [m[0], m[1], m[2]].map(|r| r.map(|v| v as f32 / 4096.0));
                let half = 1 << shift >> 1;
                let off = |k: usize| {
                    let v = (r.position()[k] - middle[k] + half) >> shift;
                    v.clamp(i16::MIN.into(), i16::MAX.into()) as i16
                };
                let mean = |a: u8, b: u8| ((u16::from(a) + u16::from(b)) / 2) as u8;
                let [a, b, c, d] = s.compressions;
                samples.push(Sample {
                    at: [off(0), off(1), off(2)],
                    turned: pack(quaternion(axes)),
                    steering: s.steering,
                    lean: s.lean,
                    springs: [mean(a, b), mean(c, d)],
                });
            }
        }
        let mut way = Self {
            last: u32::try_from(last).ok()?,
            blocks: blocks.into(),
            samples: samples.into(),
            line: Box::default(),
        };
        way.line = way.simple().into();
        Some(way)
    }

    fn at(&self, i: usize) -> [f32; 3] {
        let (block, sample) = self.sample(i);
        block.place(sample)
    }

    fn step_of(&self, i: usize) -> f32 {
        (i * EVERY).min(self.last as usize) as f32
    }

    /// The samples that are needed for a line on which the car is at every moment nearly where it was.
    fn simple(&self) -> Vec<u16> {
        let places: Vec<[f32; 3]> = (0..self.samples.len()).map(|i| self.at(i)).collect();
        let fits = |a: usize, b: usize| {
            let (p, q) = (places[a], places[b]);
            (a + 1..b).all(|i| {
                let share = (i - a) as f32 / (b - a) as f32;
                let there = std::array::from_fn(|k| p[k] + (q[k] - p[k]) * share);
                apart(there, places[i]) <= LINE_OFF
            })
        };
        let mut out = vec![0];
        let mut from = 0;
        while from + 1 < places.len() {
            let mut to = from + 1;
            let is_jump = |i: usize| apart(places[i], places[i + 1]) > JUMP;
            while !is_jump(from)
                && to + 1 < places.len()
                && to + 1 - from <= LONGEST
                && !is_jump(to)
                && fits(from, to + 1)
            {
                to += 1;
            }
            // The longest ghost has fewer samples.
            out.push(to as u16);
            from = to;
        }
        out
    }

    /// Its line, as places with their steps, for whoever draws a stretch between two that follow each other if the second one has a later step: where the car was
    /// put back there is one more place, with the step of the one before.
    pub fn line(&self) -> impl Iterator<Item = ([f32; 3], f32)> + '_ {
        let mut before: Option<(usize, [f32; 3])> = None;
        self.line.iter().flat_map(move |i| {
            let i = usize::from(*i);
            let at = self.at(i);
            let was = before.replace((i, at));
            let jump = was.filter(|(_, p)| apart(*p, at) > JUMP && i - was.map_or(0, |w| w.0) == 1);
            let again = jump.map(|(j, _)| (at, self.step_of(j)));
            again.into_iter().chain([(at, self.step_of(i))])
        })
    }

    /// Itself as bytes, behind what is there. Only [`Way::got`] of the same version reads them.
    pub(super) fn put(&self, out: &mut Vec<u8>) {
        let counts = [self.blocks.len(), self.samples.len(), self.line.len()];
        out.extend(self.last.to_le_bytes());
        out.extend(counts.iter().flat_map(|n| (*n as u32).to_le_bytes()));
        for b in &self.blocks {
            out.extend(b.middle.iter().flat_map(|v| v.to_le_bytes()));
            out.extend(b.driven.to_le_bytes());
            out.push(b.shift);
        }
        for s in &self.samples {
            out.extend(s.at.iter().flat_map(|v| v.to_le_bytes()));
            out.extend(s.turned.iter().flat_map(|v| v.to_le_bytes()));
            out.extend([s.steering as u8, s.lean as u8, s.springs[0], s.springs[1]]);
        }
        out.extend(self.line.iter().flat_map(|v| v.to_le_bytes()));
    }

    /// Reads one, and goes on behind it. `None`: there is no whole one.
    pub(super) fn got(bytes: &mut &[u8]) -> Option<Self> {
        fn next<const N: usize>(bytes: &mut &[u8]) -> Option<[u8; N]> {
            let (own, rest) = bytes.split_first_chunk()?;
            *bytes = rest;
            Some(*own)
        }
        let last = u32::from_le_bytes(next(bytes)?);
        let mut count = || Some(u32::from_le_bytes(next(bytes)?) as usize);
        let [blocks, samples, line] = [count()?, count()?, count()?];
        // As [`Way::of`] makes them: whoever looks for a sample relies on it.
        let is_whole = samples == (last as usize).div_ceil(EVERY) + 1
            && blocks == samples.div_ceil(BLOCK)
            && (1..=samples).contains(&line)
            && bytes.len() >= blocks * 17 + samples * 14 + line * 2;
        if !is_whole {
            return None;
        }
        let blocks = (0..blocks).map(|_| {
            let [x, y, z] = [next(bytes)?, next(bytes)?, next(bytes)?];
            Some(Block {
                middle: [x, y, z].map(i32::from_le_bytes),
                driven: f32::from_le_bytes(next(bytes)?),
                shift: next::<1>(bytes)?[0],
            })
        });
        let blocks: Box<[Block]> = blocks.collect::<Option<_>>()?;
        let of_samples = (0..samples).map(|_| {
            let [x, y, z] = [next(bytes)?, next(bytes)?, next(bytes)?];
            let [a, b] = [next(bytes)?, next(bytes)?];
            let [steering, lean, front, rear] = next(bytes)?;
            Some(Sample {
                at: [x, y, z].map(i16::from_le_bytes),
                turned: [a, b].map(u16::from_le_bytes),
                steering: steering as i8,
                lean: lean as i8,
                springs: [front, rear],
            })
        });
        let of_samples: Box<[Sample]> = of_samples.collect::<Option<_>>()?;
        let of_line = (0..line).map(|_| Some(u16::from_le_bytes(next(bytes)?)));
        let of_line: Box<[u16]> = of_line.collect::<Option<_>>()?;
        let is_good = blocks.iter().all(|b| b.shift < 32)
            && of_line.iter().all(|i| usize::from(*i) < samples);
        is_good.then_some(Self {
            last,
            blocks,
            samples: of_samples,
            line: of_line,
        })
    }

    /// The step at which it ends.
    pub fn last(&self) -> f64 {
        f64::from(self.last)
    }

    /// What it takes in memory.
    pub fn size(&self) -> usize {
        size_of::<Self>()
            + size_of_val(&*self.blocks)
            + size_of_val(&*self.samples)
            + size_of_val(&*self.line)
    }

    /// About what a way of so many steps takes.
    pub fn size_of_steps(steps: usize) -> usize {
        let samples = steps / EVERY + 2;
        size_of::<Self>()
            + samples * size_of::<Sample>()
            + (samples / BLOCK + 1) * size_of::<Block>()
    }

    fn sample(&self, i: usize) -> (&Block, &Sample) {
        let i = i.min(self.samples.len() - 1);
        (&self.blocks[i / BLOCK], &self.samples[i])
    }

    /// The moment as far as there is one. What is no number is the start.
    fn within(&self, ticks: f64) -> f64 {
        if ticks > 0.0 {
            ticks.min(self.last())
        } else {
            0.0
        }
    }

    /// `ticks`: the step, or a moment between two of them.
    fn between(&self, ticks: f64) -> Between<'_> {
        let ticks = self.within(ticks);
        let i = ticks as usize / EVERY;
        let (from, to) = (i * EVERY, ((i + 1) * EVERY).min(self.last as usize));
        let share = if to > from {
            ((ticks - from as f64) / (to - from) as f64) as f32
        } else {
            0.0
        };
        Between {
            a: self.sample(i),
            b: self.sample(i + 1),
            share: share.clamp(0.0, 1.0),
        }
    }

    /// Where the car is. After the end it stands there.
    pub fn place(&self, ticks: f64) -> CarPlace {
        let Between { a, b, share } = self.between(ticks);
        let (from, to) = (a.0.place(a.1), b.0.place(b.1));
        let share = if apart(from, to) > JUMP { 0.0 } else { share };
        let (p, mut q) = (unpack(a.1.turned), unpack(b.1.turned));
        // The same turn has two quaternions.
        if (0..4).map(|k| p[k] * q[k]).sum::<f32>() < 0.0 {
            q = q.map(|v| -v);
        }
        let mix = |a: f32, b: f32| a + (b - a) * share;
        CarPlace {
            rotation: rows(normal(std::array::from_fn(|k| mix(p[k], q[k])))),
            position: std::array::from_fn(|k| mix(from[k], to[k])),
        }
    }

    /// The whole car for whoever sees it from nearby, to be used as a recording's. `radius`: its wheels'.
    pub fn pose(&self, ticks: f64, radius: [i32; 4]) -> CarPose {
        let CarPlace { rotation, position } = self.place(ticks);
        let raw = |v: [f32; 3]| v.map(|v| (v * 4096.0).round() as i32);
        let Between { a, b, share } = self.between(ticks);
        let mix = |a: i32, b: i32| a + ((b - a) as f32 * share).round() as i32;
        let spring = |k: usize| 2 * mix(a.1.springs[k].into(), b.1.springs[k].into());
        CarPose {
            matrix: Mtx43 {
                m: [
                    raw(rotation[0]),
                    raw(rotation[1]),
                    raw(rotation[2]),
                    raw(position),
                ],
            },
            body_roll: 8 * mix(a.1.lean.into(), b.1.lean.into()),
            steering: 64 * mix(a.1.steering.into(), b.1.steering.into()),
            spin: roll_wheels(self.driven(ticks), radius),
            compression: [spring(0), spring(0), spring(1), spring(1)],
        }
    }

    /// How far it has driven, in u.
    fn driven(&self, ticks: f64) -> f64 {
        let i = (self.within(ticks) as usize / EVERY).min(self.samples.len() - 1);
        let first = i / BLOCK * BLOCK;
        let at = |i: usize| {
            let (b, s) = self.sample(i);
            b.place(s)
        };
        let steps = (first..i).map(|i| apart(at(i), at(i + 1)));
        let steps: f32 = steps.filter(|d| *d <= JUMP).sum();
        let here = apart(at(i), self.place(ticks).position);
        f64::from(self.blocks[i / BLOCK].driven) + f64::from(steps + here)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{Drive, ghost};
    use tmds_core::tracks::fx;

    #[test]
    fn a_way_is_the_drive_but_for_millimetres() {
        for drive in [Drive::Straight, Drive::Circle, Drive::Backwards] {
            // An odd and an even number of steps.
            for finish in [300, 301] {
                let g = ghost(drive, finish);
                let way = Way::of(&g).expect("it has records");
                assert_eq!(way.last(), g.last_tick());
                for (i, r) in g.records().iter().enumerate() {
                    let is = way.place(i as f64);
                    let far = apart(is.position, r.position().map(|v| fx::to_f64(v) as f32));
                    // Where it begins to drive from one step to the next, half a step.
                    assert!(far < if i == 11 { 0.26 } else { 0.005 }, "{i}: {far}");
                    for (a, b) in is.rotation.iter().zip(r.matrix().m) {
                        for k in 0..3 {
                            assert!((a[k] - b[k] as f32 / 4096.0).abs() < 0.005, "{i}");
                        }
                    }
                    let (pose, own) = (way.pose(i as f64, [1024; 4]), r.pose());
                    assert!((pose.steering - own.steering).abs() <= 64);
                    assert!((pose.compression[0] - own.compression[0]).abs() <= 2);
                }
                // Before the start and after the end it stands.
                assert_eq!(way.place(-5.0), way.place(0.0));
                assert_eq!(way.place(f64::NAN), way.place(0.0));
                assert_eq!(way.place(1.0e9), way.place(way.last()));
                // Its wheels have rolled as far as it has driven.
                let far = g.distances_u().last().copied().unwrap_or(0.0);
                assert!((way.driven(way.last()) - far).abs() < 0.05);
            }
        }
    }

    #[test]
    fn a_way_is_small() {
        let g = ghost(Drive::Circle, 3600);
        let way = Way::of(&g).expect("it has records");
        let steps = g.records().len();
        assert!(way.size() < 8 * steps, "{} for {steps}", way.size());
        // Its line is small beside it.
        assert!(way.size() - Way::size_of_steps(steps) < way.size() / 20);
    }

    #[test]
    fn a_line_is_where_the_car_was_at_every_moment() {
        for drive in [Drive::Straight, Drive::Circle] {
            let g = ghost(drive, 900);
            let way = Way::of(&g).expect("it has records");
            let line: Vec<_> = way.line().collect();
            assert!(line.len() < 200, "{}", line.len());
            assert_eq!(
                (line[0].1, line[line.len() - 1].1),
                (0.0, way.last() as f32)
            );
            for w in line.windows(2) {
                let ((a, from), (b, to)) = (w[0], w[1]);
                assert!(to > from);
                for step in from as usize..=to as usize {
                    let share = (step as f32 - from) / (to - from);
                    let on_it = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * share);
                    // Half a step more where it begins to drive.
                    assert!(
                        apart(on_it, way.place(step as f64).position) < 0.3,
                        "{step}"
                    );
                }
            }
        }
    }

    /// There is no line to where a car was put back.
    #[test]
    fn a_line_has_a_gap_where_the_car_jumps() {
        let g = ghost(Drive::Straight, 100);
        let mut way = Way::of(&g).expect("it has records");
        // From one block to the next it is put back to the start.
        way.blocks[3].middle = way.blocks[0].middle;
        way.line = way.simple().into();
        let line: Vec<_> = way.line().collect();
        let gaps: Vec<_> = line.windows(2).filter(|w| w[0].1 == w[1].1).collect();
        assert_eq!(gaps.len(), 2, "there, and back from there");
        for w in line.windows(2).filter(|w| w[0].1 < w[1].1) {
            assert!(apart(w[0].0, w[1].0) < 0.5 * (w[1].1 - w[0].1) + 0.6);
        }
    }

    #[test]
    fn every_turn_comes_back() {
        for i in 0..2000 {
            let v = |k: f32| ((i as f32 * k).sin() * 43_758.55).fract();
            let q = normal([v(1.1), v(2.3), v(3.7), v(5.9)]);
            let (want, got) = (rows(q), rows(unpack(pack(quaternion(rows(q))))));
            for (a, b) in want.iter().flatten().zip(got.iter().flatten()) {
                assert!((a - b).abs() < 0.006, "{q:?}: {want:?} {got:?}");
            }
        }
    }
}
