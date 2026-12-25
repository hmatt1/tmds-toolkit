//! Finds a drive to the finish of a track, by trying: from many moments that are kept, short stretches with random buttons, and what gets anywhere new is
//! kept, too. For tracks that have no ghost to follow (`docs/studio/more-tracks.md` 4). It needs the ROM.
//!
//! `cargo run --release -p tmds-sim --example find_drive -- GAME FOLDER SECONDS TRACK...`: a file of buttons for each track that was finished, in the form of
//! `tools/emulator-trace/cases`.
//!
//! A puzzle can have blocks placed: `puz/practice/0+2:8,0,14:3+1:8,0,13:0`, each with its number, its cell and how often it is turned.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use tmds_core::build::Block;
use tmds_core::cars::CarLibrary;
use tmds_core::rom::Rom;
use tmds_core::tracks::{PlaceOptions, TrackLibrary, TrackSource, TriggerKind};
use tmds_core::vfs::Vfs;
use tmds_sim::{Buttons, GRID, State, World, step};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 24) % n as u64) as usize
    }
}

/// A moment that is kept, and how one gets there from the one before.
struct Kept {
    /// `None` once it is too far behind; the way through it stays.
    state: Option<Box<State>>,
    checkpoints: u32,
    from: usize,
    buttons: Vec<Buttons>,
    updates: u32,
    tried: u32,
}

/// Steps from each cell of the grid through the track's blocks to a place, `u16::MAX` where no block leads.
type Way = Vec<u16>;

fn at(c: [i32; 3]) -> Option<usize> {
    let inside = c.iter().all(|v| (0..GRID).contains(v));
    inside.then(|| ((c[1] * GRID + c[0]) * GRID + c[2]) as usize)
}

/// Blocks lead to what is beside them, a level up or down, or two cells on: roads have holes to jump over.
fn way_to(world: &World, goal: u8) -> Way {
    let map = &world.track;
    let mut way = vec![u16::MAX; (GRID * GRID * GRID) as usize];
    let mut open = VecDeque::new();
    for y in 0..GRID {
        for x in 0..GRID {
            for z in 0..GRID {
                if map.piece_at(x, y, z) == Some(goal) {
                    way[at([x, y, z]).expect("inside")] = 0;
                    open.push_back([x, y, z]);
                }
            }
        }
    }
    while let Some(c) = open.pop_front() {
        let here = way[at(c).expect("inside")];
        for dx in -3..=3i32 {
            for dz in -3..=3i32 {
                // From there to here: up only by a slope beside it, down as far as a jump may fall.
                for higher in -2..=6i32 {
                    let n = [c[0] + dx, c[1] + higher, c[2] + dz];
                    let far = dx.abs().max(dz.abs());
                    if far == 0 && higher == 0 || map.piece_at(n[0], n[1], n[2]).is_none() {
                        continue;
                    }
                    if higher < -1 && far != 1 || far == 3 && higher < 0 {
                        continue;
                    }
                    let Some(i) = at(n) else { continue };
                    let jump = if far > 1 { 14 * far } else { 0 }
                        + if higher > 1 { 3 * higher } else { 0 };
                    let cost = here + (4 * far.max(1) + (dx.abs() + dz.abs()).min(2) + jump) as u16;
                    if cost < way[i] {
                        way[i] = cost;
                        open.push_back(n);
                    }
                }
            }
        }
    }
    way
}

/// A place, a speed, and the moments that are kept there.
type Near = ([i32; 3], i32, Vec<usize>);

struct Search<'a> {
    world: &'a World,
    /// To each checkpoint and finish line, in the order of the triggers.
    ways: Vec<Way>,
    kept: Vec<Kept>,
    places: HashMap<(u64, [i32; 3], u8, i32), usize>,
    /// What is kept, by the checkpoints passed (many first) and the cell of the grid, with the best of each cell.
    groups: BTreeMap<(std::cmp::Reverse<u32>, u64), Vec<Near>>,
    rng: Rng,
    /// X may be pressed.
    retries: bool,
    live: usize,
}

/// So many moments are kept at once.
const MOST: usize = 1_200_000;

fn passed(world: &World, s: &State) -> u64 {
    let of = s.race.triggers(&world.track).iter().enumerate();
    of.filter(|(_, t)| !t.armed).map(|(i, _)| 1 << i).sum()
}

impl Search<'_> {
    fn worth(&self, s: &State) -> i32 {
        let map = &self.world.track;
        let p = s.car.body.position;
        let cell = [p[0] >> 17, (p[1] >> 15).max(0), p[2] >> 17];
        let mut near = 3000;
        let state = s.race.triggers(map);
        let is_done = |i: usize| !state[i].armed;
        let left = (0..map.triggers.len()).filter(|&i| {
            matches!(map.triggers[i].kind, TriggerKind::Checkpoint { .. }) && !is_done(i)
        });
        let mut goals: Vec<usize> = left.collect();
        if goals.is_empty() {
            goals = (0..map.triggers.len())
                .filter(|&i| matches!(map.triggers[i].kind, TriggerKind::Finish))
                .collect();
        }
        for i in goals {
            // The car may be a level above its block.
            for down in 0..4 {
                if let Some(c) = at([cell[0], cell[1] - down, cell[2]]) {
                    near = near.min(i32::from(self.ways[i][c].min(3000)) + down);
                }
            }
        }
        s.race.checkpoints_passed as i32 * 4000 - near
    }

    fn keep(&mut self, state: State, from: usize, buttons: Vec<Buttons>, updates: u32) {
        let c = &state.car;
        let p = c.body.position;
        let turn = |v: i32| (v >> 11).clamp(-2, 1) + 2;
        let way = (turn(c.body.forward[0]) * 4 + turn(c.body.forward[2])) as u8;
        let key = (
            passed(self.world, &state),
            p.map(|v| v >> 15),
            way,
            c.speed >> 15,
        );
        let worth = self.worth(&state);
        let p = c.body.position;
        let cell = [p[0] >> 17, p[1] >> 15, p[2] >> 17];
        let checkpoints = state.race.checkpoints_passed;
        let group = (std::cmp::Reverse(checkpoints), key.0);
        let new = Kept {
            state: Some(Box::new(state)),
            checkpoints,
            from,
            buttons,
            updates,
            tried: 0,
        };
        match self.places.get(&key) {
            Some(&i) if self.kept[i].updates <= updates => {}
            _ => {
                self.kept.push(new);
                let i = self.kept.len() - 1;
                self.live += 1;
                self.places.insert(key, i);
                let cells = self.groups.entry(group).or_default();
                match cells.iter_mut().find(|c| c.0 == cell) {
                    Some(c) => {
                        c.1 = c.1.max(worth);
                        c.2.push(i);
                    }
                    None => cells.push((cell, worth, vec![i])),
                }
                cells.sort_by_key(|c| std::cmp::Reverse(c.1));
            }
        }
    }

    /// Lets go of the moments that are farthest behind.
    fn forget(&mut self) {
        while self.live > MOST / 2 {
            let gone: Vec<usize> = if self.groups.len() > 1 {
                let (_, cells) = self.groups.pop_last().expect("a group");
                cells.into_iter().flat_map(|c| c.2).collect()
            } else {
                // Every other one of what is there.
                let cells = self.groups.values_mut().next().expect("a group");
                let mut gone = Vec::new();
                for c in cells {
                    let mut n = 0;
                    c.2.retain(|&i| {
                        n += 1;
                        let stays = n % 2 == 1;
                        if !stays {
                            gone.push(i);
                        }
                        stays
                    });
                }
                gone
            };
            for i in &gone {
                self.kept[*i].state = None;
            }
            self.live -= gone.len();
        }
        let kept = &self.kept;
        self.places.retain(|_, i| kept[*i].state.is_some());
    }

    fn choose(&mut self) -> usize {
        let mut which = 0;
        // Mostly those who have come farthest.
        while which + 1 < self.groups.len() && self.rng.below(4) == 0 {
            which += 1;
        }
        let n = self.groups.values().nth(which).map_or(1, Vec::len);
        let mut cell = 0;
        if self.rng.below(3) == 0 {
            cell = self.rng.below(n);
        } else {
            while cell + 1 < n && self.rng.below(5) != 0 {
                cell += 1;
            }
        }
        let picks: Vec<u64> = (0..5).map(|_| self.rng.next() >> 20).collect();
        let all = &self.groups.values().nth(which).expect("a group")[cell].2;
        let pick = picks.iter().map(|r| all[(*r % all.len() as u64) as usize]);
        pick.min_by_key(|&i| self.kept[i].tried).expect("some")
    }

    /// The buttons to the finish, once it is there.
    fn run(&mut self, time: Duration) -> Option<Vec<Buttons>> {
        let begin = Instant::now();
        let mut s = self.world.start(Buttons::NONE);
        for _ in 0..181 {
            step(self.world, &mut s, Buttons::ACCELERATE, &mut ()).ok()?;
        }
        self.keep(s, usize::MAX, vec![Buttons::ACCELERATE; 181], 181);
        while begin.elapsed() < time {
            if self.live > MOST {
                self.forget();
            }
            let from = self.choose();
            self.kept[from].tried += 1;
            let mut s = **self.kept[from].state.as_ref().expect("it is kept");
            let start = self.kept[from].updates;
            let mut done: Vec<Buttons> = Vec::new();
            let length = 30 + self.rng.below(120);
            // Now and then from a standstill at the last checkpoint. That is a retry. X is alone in its update, and nothing has to come before it: where
            // much is to be drawn the game makes two updates in one picture, and the buttons are read once for each picture. So a button that is
            // let go for one update, to be pressed in the next, may never be let go, and X is not pressed anew.
            if self.retries && s.race.checkpoints_passed > 0 && self.rng.below(25) == 0 {
                for b in [Buttons::RESPAWN, Buttons::NONE] {
                    let _ = step(self.world, &mut s, b, &mut ());
                    done.push(b);
                }
            }
            let mut held = Buttons::ACCELERATE;
            let mut left = 0;
            for _ in 0..length {
                if left == 0 {
                    let pedal = [
                        Buttons::ACCELERATE,
                        Buttons::ACCELERATE,
                        Buttons::ACCELERATE,
                        Buttons::NONE,
                        Buttons::BRAKE,
                    ][self.rng.below(5)];
                    let side = [Buttons::NONE, Buttons::LEFT, Buttons::RIGHT][self.rng.below(3)];
                    held = pedal | side;
                    left = 4 + self.rng.below(34);
                }
                left -= 1;
                let Ok(e) = step(self.world, &mut s, held, &mut ()) else {
                    break;
                };
                done.push(held);
                if e.finish.is_some() {
                    let mut all = vec![done];
                    let mut i = from;
                    while i != usize::MAX {
                        all.push(self.kept[i].buttons.clone());
                        i = self.kept[i].from;
                    }
                    all.reverse();
                    return Some(all.concat());
                }
                if done.len().is_multiple_of(12) {
                    self.keep(s, from, done.clone(), start + done.len() as u32);
                }
            }
        }
        None
    }
}

/// The blocks placed in a puzzle, `2:8,0,14:3`.
fn block(text: &str) -> Block {
    let mut n = text.split([':', ',']).map(|n| n.parse().expect("a number"));
    let mut next = || n.next().expect("number:x,y,z:turn");
    let (id, cell) = (next(), [next(), next(), next()]);
    let turn = next();
    Block {
        id,
        cell,
        turn,
        own: None,
    }
}

/// `a+left:12 a:3`, as `tools/emulator-trace` reads it.
fn written(buttons: &[Buttons]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut at = 0;
    while at < buttons.len() {
        let b = buttons[at];
        let n = buttons[at..].iter().take_while(|o| **o == b).count();
        let names = [
            (Buttons::ACCELERATE, "a"),
            (Buttons::BRAKE, "b"),
            (Buttons::LEFT, "left"),
            (Buttons::RIGHT, "right"),
            (Buttons::RESPAWN, "x"),
        ];
        let names: Vec<&str> = names
            .iter()
            .filter(|(x, _)| b.has(*x))
            .map(|n| n.1)
            .collect();
        let name = if names.is_empty() {
            "-".into()
        } else {
            names.join("+")
        };
        out.push(format!("{name}:{n}"));
        at += n;
    }
    out.chunks(16).map(|l| l.join(" ") + "\n").collect()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut next = |what: &str| args.next().unwrap_or_else(|| panic!("{what} is missing"));
    let (game, folder) = (next("the ROM"), next("a folder"));
    let seconds: u64 = next("the seconds").parse().expect("seconds");
    let mut names: Vec<String> = args.collect();
    // `no-retries`: X is never pressed.
    let retries = !names.iter().any(|n| n == "no-retries");
    names.retain(|n| n != "no-retries");
    let data = std::fs::read(game).expect("the ROM");
    let rom = Rom::open(&data).expect("the ROM");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("its tracks");
    let cars = CarLibrary::from_vfs(&vfs).expect("its cars");
    let turn = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..5 {
            scope.spawn(|| {
                while let Some(name) = names.get(turn.fetch_add(1, Ordering::Relaxed)) {
                    let mut parts = name.split('+');
                    let of = parts.next().unwrap_or_default();
                    let blocks: Vec<&str> = parts.collect();
                    let source = TrackSource::parse(of).expect("a track");
                    let options = PlaceOptions { balloon_variant: 1 };
                    let track = if blocks.is_empty() {
                        library.load(&vfs, &source, options).expect("a track")
                    } else {
                        let puzzle = library.puzzle(&vfs, &source).expect("a puzzle");
                        let mut layout = puzzle.begin();
                        for b in &blocks {
                            layout.put(block(b)).expect("few enough");
                        }
                        let of = library.solution(&vfs, &puzzle, &layout, options);
                        of.expect("a solution")
                    };
                    let world = World::load(&vfs, &library, &cars, &track).expect("a world");
                    let ways = world
                        .track
                        .triggers
                        .iter()
                        .map(|t| way_to(&world, t.piece))
                        .collect();
                    let mut search = Search {
                        world: &world,
                        ways,
                        kept: Vec::new(),
                        places: HashMap::new(),
                        groups: BTreeMap::new(),
                        rng: Rng(0x9E37_79B9 + name.len() as u64 + (seconds << 8)),
                        retries,
                        live: 0,
                    };
                    let begin = Instant::now();
                    let found = search.run(Duration::from_secs(seconds));
                    let most = search.kept.iter().map(|k| k.checkpoints).max().unwrap_or(0);
                    println!(
                        "{name}: {} after {:.0} s, {} moments, {most} of {} checkpoints",
                        if found.is_some() {
                            "finished"
                        } else {
                            "not finished"
                        },
                        begin.elapsed().as_secs_f64(),
                        search.kept.len(),
                        world.track.checkpoint_count
                    );
                    if let Some(b) = found {
                        let (built, line) = match blocks.is_empty() {
                            true => ("", String::new()),
                            false => ("built-", format!("# blocks {}\n", blocks.join(" "))),
                        };
                        let file = format!("{folder}/{built}{}.txt", of.replace('/', "-"));
                        let head = format!("# {of}\n# begins at update 0\n{line}");
                        std::fs::write(file, format!("{head}{}", written(&b))).expect("written");
                    }
                }
            });
        }
    });
}
