//! Crowds: the tries of a training, thousands of them on the open track at once (`docs/formats/ghost-pack.md`, `docs/studio/crowds.md`).
//!
//! A crowd is one thing, and its tries are no ghosts of the list: nothing about them is in the document, and nothing is done for each of them when something
//! else changes. A pack holds only buttons. So every try that is to be seen is driven once, in [`Portion`]s that the host works on, on as many threads as it
//! likes, and what stays of it is its [`Way`]. **Nothing is left out silently:** [`Crowd::count`] always says how many of how many are there, and why.

mod commands;
mod elsewhere;
mod look;
mod way;

use std::cmp::Ordering;
use std::sync::Arc;

use tmds_core::cars::{CarParts, CarRig, PoseSource};
use tmds_core::ghosts::Ghost;
use tmds_sim::ghost::{Kind as RaceKind, Misfit, games_part};
use tmds_sim::pack::{Pack, Row};
use tmds_sim::{Drive, SIM_VERSION, World};

pub use commands::{TryIs, read_pack};
pub use elsewhere::Elsewhere;
pub use look::{CROWD_BY, CrowdBy, CrowdLook, CrowdTaste};
pub use way::{CarPlace, Way};

use crate::error::{Error, Kind};
use crate::session::{Session, State};

const IN_A_BROWSER: bool = cfg!(target_arch = "wasm32");
/// So many tries of a crowd are shown unless somebody wants others, and at most.
pub const USUAL_TRIES: usize = if IN_A_BROWSER { 1000 } else { 5000 };
pub const MAX_TRIES_SHOWN: usize = if IN_A_BROWSER { 5000 } else { 10_000 };
/// What the ways of all crowds may take in memory, in bytes.
const MAX_WAYS: usize = if IN_A_BROWSER { 256 << 20 } else { 1 << 30 };
/// Why none of them can be seen, although it is their track.
const NONE_IS_THE_SAME: &str =
    "None of these tries comes out as it did in the training, so none is shown.";
const OF_ANOTHER_VERSION: &str = "These tries can't be shown: none of them comes out as it did in the training. They were made with another version of the toolkit.";
/// The first ones to be seen are the best ones.
const BEST_FIRST: usize = 50;
/// Updates that are driven before anybody asks whether there is more time.
const UPDATES: usize = 256;
/// Updates in one portion: about 15 ms. The first portions have one try each, so that there is something to see at once.
const PORTION: usize = 16 << 10;
const SINGLE: usize = 64;

#[derive(Clone, Debug, Default)]
enum Try {
    /// Not to be shown, or not driven yet.
    #[default]
    Waits,
    /// Somebody is at it.
    Out,
    Ready(Arc<Way>),
    /// It did not come out as it was in the training, or it ended before the race began.
    Other,
}

/// How many tries are where.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CrowdCount {
    /// They can be seen.
    pub shown: usize,
    /// Wanted, and still to be driven. None while it is switched off.
    pub coming: usize,
    /// They did not come out as in the training, and are not shown.
    pub other: usize,
    /// Wanted, and there is no room for them in memory.
    pub no_room: usize,
    /// In the pack.
    pub all: usize,
}

/// See the module's text.
#[derive(Clone, Debug)]
pub struct Crowd {
    /// Another one for each crowd that was opened.
    pub number: u32,
    pub name: Arc<str>,
    pub pack: Arc<Pack>,
    pub on: bool,
    /// How many are wanted.
    most: usize,
    /// All tries, those first that are to be seen first: any number of them from the start is a fair choice.
    order: Arc<[u32]>,
    /// The place of each try among all: 0 is the best one.
    ranks: Arc<[u32]>,
    /// By their places in the pack.
    tries: Vec<Try>,
    /// From which place in the pack to which one they are chosen; the end is excluded.
    part: [u32; 2],
    /// The first of `order` that are in this part, as many as are wanted, and for each try whether it is one of them.
    chosen: Vec<u32>,
    is_chosen: Vec<bool>,
    /// So many more are wanted, and have no room.
    no_room: usize,
    /// How many of `chosen` have been looked at for whoever drives them.
    handed: usize,
    pub(crate) look: CrowdLook,
    /// By their places in the pack; empty if they are as they are painted.
    colours: Arc<[[u8; 3]]>,
    /// Another number whenever others are chosen or they look different.
    changes: u64,
    ready: usize,
    other: usize,
    /// The last step of the longest one that is wanted.
    long: Option<f64>,
    /// What somebody has begun and not finished.
    begun: Vec<Portion>,
    /// What it is driven on, once that is known, or why it cannot be.
    world: Option<Result<World, String>>,
}

/// Which of two tries is the better one.
fn better(kind: RaceKind, a: &Row, b: &Row) -> Ordering {
    let result = |r: &Row| {
        // On a platform track the retries count before the time.
        let retries = match kind {
            RaceKind::Platform => r.respawns,
            _ => 0,
        };
        (retries, r.finish_time)
    };
    let left = |r: &Row| r.to_finish_m.unwrap_or(f32::MAX);
    match (a.finish_time.is_some(), b.finish_time.is_some()) {
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (true, true) => result(a).cmp(&result(b)),
        (false, false) => left(a)
            .total_cmp(&left(b))
            .then(b.points.total_cmp(&a.points)),
    }
    .then(a.number.cmp(&b.number))
}

/// The tries from the best to the worst.
fn by_rank(kind: RaceKind, rows: &[Row]) -> Vec<u32> {
    let mut all: Vec<u32> = (0..rows.len() as u32).collect();
    all.sort_by(|a, b| better(kind, &rows[*a as usize], &rows[*b as usize]));
    all
}

/// First the best ones, the first and the last one of the training, then in turns the next best one and four that are spread evenly over it.
fn in_order(best: &[u32]) -> Vec<u32> {
    let n = best.len();
    let mut taken = vec![false; n];
    let mut out = Vec::with_capacity(n);
    let mut take = |i: u32| {
        let is_new = !std::mem::replace(&mut taken[i as usize], true);
        if is_new {
            out.push(i);
        }
        is_new
    };
    let mut left = n;
    let mut best = best.iter().copied();
    for i in best.by_ref().take(BEST_FIRST) {
        left -= usize::from(take(i));
    }
    // Numbers with their bits turned round halve what is between them again and again.
    let round = n.next_power_of_two();
    let bits = round.trailing_zeros();
    let turned = |i: u32| {
        if bits == 0 {
            0
        } else {
            i.reverse_bits() >> (32 - bits)
        }
    };
    let ends = [0, n.saturating_sub(1) as u32];
    let mut spread = ends
        .into_iter()
        .chain((0..round as u32).map(turned))
        .filter(|i| (*i as usize) < n);
    while left > 0 {
        let some = spread.by_ref().filter(|i| take(*i)).take(4).count();
        left -= some;
        left -= usize::from(best.by_ref().any(&mut take));
    }
    out
}

impl Crowd {
    fn new(number: u32, name: &str, pack: Arc<Pack>) -> Self {
        let best = by_rank(pack.common().kind, pack.rows());
        let mut ranks = vec![0; best.len()];
        for (place, i) in best.iter().enumerate() {
            ranks[*i as usize] = place as u32;
        }
        Self {
            number,
            name: name.into(),
            on: true,
            most: USUAL_TRIES,
            order: in_order(&best).into(),
            ranks: ranks.into(),
            tries: vec![Try::Waits; best.len()],
            part: [0, best.len() as u32],
            chosen: Vec::new(),
            is_chosen: vec![false; best.len()],
            no_room: 0,
            handed: 0,
            look: CrowdLook::default(),
            colours: Arc::default(),
            changes: 0,
            ready: 0,
            other: 0,
            long: None,
            begun: Vec::new(),
            world: None,
            pack,
        }
    }

    pub fn count(&self) -> CrowdCount {
        CrowdCount {
            shown: if self.on { self.ready } else { 0 },
            coming: match &self.world {
                Some(Err(_)) => 0,
                _ if !self.on => 0,
                _ => self.chosen.len() - self.ready - self.other,
            },
            other: self.other,
            no_room: self.no_room,
            all: self.tries.len(),
        }
    }

    /// Why none of them can be shown, for the person: it is another track, or all that were wanted came out otherwise.
    pub fn trouble(&self) -> Option<&str> {
        if let Err(why) = self.world.as_ref()? {
            return Some(why);
        }
        let is_none_the_same = self.other > 0 && self.other == self.chosen.len();
        is_none_the_same.then_some(match self.is_of_another_version() {
            true => OF_ANOTHER_VERSION,
            false => NONE_IS_THE_SAME,
        })
    }

    /// Whether they were driven with another version of the physics than this one has. Then nobody knows before they are driven whether they come out the same.
    pub fn is_of_another_version(&self) -> bool {
        self.pack.common().sim_version != SIM_VERSION
    }

    /// How many are wanted. Fewer are shown if the pack or the memory has no room for all of them.
    pub fn most(&self) -> usize {
        self.most
    }

    /// The numbers of a try.
    pub fn row(&self, i: u32) -> &Row {
        &self.pack.rows()[i as usize]
    }

    /// Its place among all tries of the pack; 0 is the best one.
    pub fn rank(&self, i: u32) -> u32 {
        self.ranks[i as usize]
    }

    /// The tries that can be seen, by their places in the pack, each with its way.
    pub fn ways(&self) -> impl Iterator<Item = (u32, &Arc<Way>)> {
        let own = self.chosen.iter().filter(|_| self.on);
        own.filter_map(|i| match &self.tries[*i as usize] {
            Try::Ready(way) => Some((*i, way)),
            _ => None,
        })
    }

    /// The last step of the longest one that is wanted, driven or not: so the timeline does not grow while they come in. `None` if it is switched off or
    /// nothing will come of it.
    pub(crate) fn end(&self) -> Option<f64> {
        let is_there = self.on && self.trouble().is_none();
        self.long.filter(|_| is_there)
    }

    fn longest(&self) -> Option<f64> {
        let own = self.chosen.iter();
        let last = |i: &u32| match &self.tries[*i as usize] {
            Try::Ready(way) => Some(way.last()),
            Try::Other => None,
            // The countdown is not recorded.
            Try::Waits | Try::Out => {
                let steps = self
                    .updates_of(*i)
                    .saturating_sub(crate::heard::COUNTDOWN + 1);
                Some(steps as f64)
            }
        };
        own.filter_map(last).reduce(f64::max)
    }

    fn updates_of(&self, i: u32) -> usize {
        self.pack.common().beginning.len() + self.row(i).updates as usize
    }

    /// What its ways take, or will.
    pub fn memory(&self) -> usize {
        let own = self.chosen.iter();
        own.map(|i| Way::size_of_steps(self.updates_of(*i))).sum()
    }

    /// From which share of the training to which one they are chosen.
    pub fn part(&self) -> [f64; 2] {
        self.part.map(|i| f64::from(i) / self.tries.len() as f64)
    }

    /// Whether this one is to be seen, as soon as it is there.
    pub fn shows(&self, i: u32) -> bool {
        self.on && self.is_chosen[i as usize]
    }

    /// See [`Crowd::part`]. There is always one in it.
    fn set_part(&mut self, [from, to]: [f64; 2]) {
        let n = self.tries.len() as f64;
        let place = |v: f64| (v.clamp(0.0, 1.0) * n).round() as u32;
        let from = place(from).min(n as u32 - 1);
        self.part = [from, place(to).max(from + 1)];
    }

    /// Chooses them anew, as far as there is `room` in bytes. The ways of others stay as long as there is room for them, too: somebody who pulls a slider comes
    /// back to them.
    fn choose(&mut self, room: usize) {
        let [from, to] = self.part;
        let mut sum = 0;
        let fits = |i: &u32| {
            sum += Way::size_of_steps(self.updates_of(*i));
            sum <= room
        };
        let own = self
            .order
            .iter()
            .copied()
            .filter(|i| (from..to).contains(i));
        self.chosen = own.take(self.most).take_while(fits).collect();
        self.no_room = self.most.min((to - from) as usize) - self.chosen.len();
        self.is_chosen.fill(false);
        for i in &self.chosen {
            self.is_chosen[*i as usize] = true;
        }
        let held: usize = self
            .tries
            .iter()
            .map(|t| match t {
                Try::Ready(way) => way.size(),
                _ => 0,
            })
            .sum();
        if held > room {
            for (t, _) in self
                .tries
                .iter_mut()
                .zip(&self.is_chosen)
                .filter(|(_, c)| !**c)
            {
                if matches!(t, Try::Ready(_)) {
                    *t = Try::Waits;
                }
            }
        }
        self.handed = 0;
        self.changes += 1;
        self.recount();
    }

    /// Another number whenever others are chosen or they look different.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    pub fn look(&self) -> CrowdLook {
        self.look
    }

    fn set_look(&mut self, look: CrowdLook) {
        if look.by != self.look.by || self.changes == 0 {
            self.colours = look.by.colours(self).into();
        }
        self.look = look;
        self.changes += 1;
    }

    /// The colour of a try, if they have others than those they are painted with.
    pub fn colour(&self, i: u32) -> Option<[u8; 3]> {
        self.colours.get(i as usize).copied()
    }

    fn recount(&mut self) {
        let own = self.chosen.iter();
        let (mut ready, mut other) = (0, 0);
        for i in own {
            match &self.tries[*i as usize] {
                Try::Ready(_) => ready += 1,
                Try::Other => other += 1,
                Try::Waits | Try::Out => {}
            }
        }
        (self.ready, self.other) = (ready, other);
        self.long = self.longest();
    }

    /// The next ones to drive.
    fn portion(&mut self) -> Option<Portion> {
        let Some(Ok(world)) = &self.world else {
            return None;
        };
        if let Some(begun) = self.begun.pop() {
            return Some(begun);
        }
        let (mut list, mut updates) = (Vec::new(), 0);
        while self.handed < self.chosen.len() && updates < PORTION {
            let i = self.chosen[self.handed];
            self.handed += 1;
            if !matches!(self.tries[i as usize], Try::Waits) {
                continue;
            }
            updates += self.updates_of(i);
            self.tries[i as usize] = Try::Out;
            list.push(i);
            if self.handed <= SINGLE {
                break;
            }
        }
        // The next one is taken from the end.
        list.reverse();
        (!list.is_empty()).then(|| Portion {
            crowd: self.number,
            pack: Arc::clone(&self.pack),
            world: world.clone(),
            list,
            now: None,
            done: Vec::new(),
        })
    }

    fn take(&mut self, mut p: Portion) {
        for (i, way) in p.done.drain(..) {
            let own = &mut self.tries[i as usize];
            if matches!(own, Try::Out) {
                *own = way.map_or(Try::Other, |w| Try::Ready(Arc::new(w)));
            }
        }
        if !p.is_done() {
            self.begun.push(p);
        }
        self.recount();
    }

    /// Whether there is something to do for it that nobody does.
    fn waits(&self) -> bool {
        let is_left = !self.begun.is_empty() || self.handed < self.chosen.len();
        self.on && self.trouble().is_none() && is_left
    }

    /// For another session. What somebody works on for this one, the other one has to do itself.
    pub(crate) fn for_film(&self) -> Self {
        let mut new = self.clone();
        new.begun.clear();
        for t in &mut new.tries {
            if matches!(t, Try::Out) {
                *t = Try::Waits;
            }
        }
        new.handed = 0;
        new
    }
}

impl Way {
    /// The whole car, for whoever sees it from nearby.
    pub fn car(&self, ticks: f64, rig: &CarRig) -> Option<CarParts> {
        let pose = self.pose(ticks, rig.radius);
        // The only error is an angle that no recording holds.
        rig.assemble(&pose, PoseSource::Recording).ok()
    }
}

/// Some tries to be driven, with all that it takes. It can be stopped at any time and go on later, on any thread.
#[derive(Clone, Debug)]
pub struct Portion {
    crowd: u32,
    pack: Arc<Pack>,
    world: World,
    list: Vec<u32>,
    now: Option<(u32, Box<Drive>)>,
    done: Vec<(u32, Option<Way>)>,
}

impl Portion {
    /// Goes on for as long as `more` says yes, some updates at least. Whether all of it is done.
    pub fn go(&mut self, more: impl Fn() -> bool) -> bool {
        loop {
            let now = self.now.take().or_else(|| {
                let i = self.list.pop()?;
                match self.pack.drive(i as usize, self.world.clone()) {
                    Ok(d) => Some((i, Box::new(d))),
                    Err(_) => {
                        self.done.push((i, None));
                        None
                    }
                }
            });
            if let Some((i, mut drive)) = now {
                let before = drive.progress().driven;
                if drive.advance(UPDATES).driven > before {
                    self.now = Some((i, drive));
                } else {
                    self.done.push((i, self.way_of(i, &drive)));
                }
            }
            if self.is_done() {
                return true;
            }
            if !more() {
                return false;
            }
        }
    }

    fn is_done(&self) -> bool {
        self.now.is_none() && self.list.is_empty()
    }

    /// Only of a drive that is the one in the training, to the last bit.
    fn way_of(&self, i: u32, drive: &Drive) -> Option<Way> {
        if !self.pack.is_same(i as usize, drive) {
            return None;
        }
        Way::of(&Ghost::decode(&games_part(drive).ok()?).ok()?)
    }

    /// Which tries of which crowd it is about.
    pub fn about(&self) -> (u32, Vec<u32>) {
        let now = self.now.iter().map(|(i, _)| *i);
        let done = self.done.iter().map(|(i, _)| *i);
        let all = self.list.iter().copied().chain(now).chain(done);
        (self.crowd, all.collect())
    }
}

/// Why a pack is not for the open track, for the person.
fn why_not(m: Misfit) -> &'static str {
    match m {
        Misfit::Track => "These tries were driven on another track.",
        Misfit::Kind => "These tries were driven by other rules.",
        Misfit::Balloon => "These tries were driven on this track with other balloons.",
        Misfit::Car => "These tries were driven with another car.",
        Misfit::CarNumbers | Misfit::Meshes => {
            "These tries were driven in another version of the game."
        }
    }
}

/// The last step of the longest try that is to be seen.
pub(crate) fn crowds_end(all: &[Crowd]) -> Option<f64> {
    all.iter().filter_map(Crowd::end).reduce(f64::max)
}

impl State {
    /// The crowds on the open track.
    pub fn crowds(&self) -> &[Crowd] {
        &self.crowds
    }

    /// Whether tries can be seen, or will be.
    pub fn shows_crowds(&self) -> bool {
        crowds_end(&self.crowds).is_some()
    }
}

impl Session {
    /// Puts the tries of a pack onto the open track. They come in from now on, the best ones first. Its number.
    ///
    /// # Errors
    /// No track is open, or the pack is of another one.
    pub fn open_crowd(&mut self, name: &str, pack: Arc<Pack>) -> Result<u32, Error> {
        let race = self.state().race.as_ref();
        let race = race.ok_or_else(|| Error::needs("track", "open its track first"))?;
        if let Some(track) = &race.track {
            let here = tmds_core::ghosts::TrackLayout::of(track).fingerprint();
            if here != pack.common().track.fingerprint {
                let e = Error::new(Kind::RefusedFile, why_not(Misfit::Track));
                return Err(e.with("why", "another_track"));
            }
        }
        let number = self.next_crowd();
        let mut crowd = Crowd::new(number, name, pack);
        let taste = self.state().stage.crowds;
        crowd.most = taste.most.unwrap_or(USUAL_TRIES);
        crowd.set_look(taste.look);
        crowd.choose(self.room_for_ways(number));
        self.state_mut().crowds.push(crowd);
        self.settle();
        Ok(number)
    }

    /// It is called something else.
    pub fn name_crowd(&mut self, number: u32, name: &str) {
        if let Some(c) = self.crowd_mut(number) {
            c.name = name.into();
        }
        self.state_mut().revision += 1;
    }

    /// Takes a crowd off the track.
    pub fn close_crowd(&mut self, number: u32) {
        self.state_mut().crowds.retain(|c| c.number != number);
        self.settle();
    }

    pub fn show_crowd(&mut self, number: u32, on: bool) {
        if let Some(c) = self.crowd_mut(number) {
            c.on = on;
        }
        self.settle();
    }

    /// How many of its tries are to be seen. Those that have been driven already stay.
    pub fn want_tries(&mut self, number: u32, most: usize) {
        let room = self.room_for_ways(number);
        if let Some(c) = self.crowd_mut(number) {
            c.most = most.clamp(1, MAX_TRIES_SHOWN);
            c.choose(room);
        }
        self.settle();
    }

    /// Only tries from this share of the training to that one.
    pub fn want_part_of(&mut self, number: u32, part: [f64; 2]) {
        let room = self.room_for_ways(number);
        if let Some(c) = self.crowd_mut(number) {
            let before = c.part;
            c.set_part(part);
            if c.part == before {
                return;
            }
            c.choose(room);
        }
        self.settle();
    }

    pub fn dress_crowd(&mut self, number: u32, look: CrowdLook) {
        if let Some(c) = self.crowd_mut(number) {
            c.set_look(look);
        }
        self.state_mut().revision += 1;
    }

    fn crowd_mut(&mut self, number: u32) -> Option<&mut Crowd> {
        let mut all = self.state_mut().crowds.iter_mut();
        all.find(|c| c.number == number)
    }

    /// What the others leave.
    fn room_for_ways(&self, number: u32) -> usize {
        let others = self.state().crowds.iter().filter(|c| c.number != number);
        MAX_WAYS.saturating_sub(others.map(Crowd::memory).sum())
    }

    /// Whether it is known now what a crowd is driven on, or that it cannot be here. Else it is asked for.
    fn know_world(&mut self, number: u32, balloon: u8) -> bool {
        let Some(world) = self.ground(balloon) else {
            return false;
        };
        if let Some(c) = self.crowd_mut(number) {
            let fits = |w: World| match c.pack.common().fits(&w) {
                Ok(()) => Ok(w),
                Err(m) => Err(why_not(m).to_owned()),
            };
            c.world = Some(world.and_then(fits));
        }
        true
    }

    /// The next tries to be driven. The host works on as many portions at once as it likes, and gives each one back, done or not. `None`: there is nothing to do
    /// now, or somebody drives, who needs the computer more.
    pub fn next_portion(&mut self) -> Option<Portion> {
        if self.state().drive.is_on() {
            return None;
        }
        let missing = self.state().crowds.iter().filter(|c| c.world.is_none());
        let missing: Vec<(u32, u8)> = missing
            .map(|c| (c.number, c.pack.common().balloon))
            .collect();
        for (number, balloon) in missing {
            if self.know_world(number, balloon) {
                self.settle();
            }
        }
        self.state_mut()
            .crowds
            .iter_mut()
            .filter(|c| c.on)
            .find_map(Crowd::portion)
    }

    /// Takes back what [`Session::next_portion`] has given.
    pub fn give_portion(&mut self, p: Portion) {
        // Its crowd may be gone.
        if let Some(c) = self.crowd_mut(p.crowd) {
            c.take(p);
            self.state_mut().revision += 1;
        }
    }

    /// Whoever worked on these tries has failed, by a mistake of ours: they are not shown, and count as such.
    pub fn portion_broke(&mut self, (number, tries): (u32, Vec<u32>)) {
        if let Some(c) = self.crowd_mut(number) {
            for i in tries {
                c.tries[i as usize] = Try::Other;
            }
            c.recount();
            self.state_mut().revision += 1;
        }
    }

    /// Whether the host has something to do for them.
    pub(crate) fn crowds_wait(&self) -> bool {
        let s = self.state();
        !s.drive.is_on() && s.crowds.iter().any(Crowd::waits)
    }

    /// Whether tries that are to be seen are still to come, whoever works on them.
    pub fn is_driving_crowds(&self) -> bool {
        let mut all = self.state().crowds.iter().filter(|c| c.on);
        all.any(|c| c.count().coming > 0)
    }
}

#[cfg(test)]
mod tests;
