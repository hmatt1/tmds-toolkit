//! Which cars are to be seen at the clock's moment, and where. The first piece of the `frame` function of session.md §8.

use tmds_core::cars::{CarParts, CarPose, CarRig, PoseSource};
use tmds_core::ghosts::{Medal, roll_wheels};
use tmds_core::tracks::fx;

use crate::names::GhostKey;
use crate::physics::Who;
use crate::race::{Driver, Entry, Recording};
use crate::session::State;

/// A ghost's car in a frame.
#[derive(Clone, Copy)]
pub struct Placed {
    pub key: GhostKey,
    pub skin: u8,
    pub parts: CarParts,
    pub shadow: bool,
    /// How solid it is, in percent.
    pub solid: u8,
    /// Its name is to be over it, if names are.
    pub name_tag: bool,
}

/// How the cars are shown. These options are still the view's own.
#[derive(Clone, Copy, Debug)]
pub struct CarOptions {
    /// The camera goes with the followed ghost.
    pub following: bool,
    /// The game hides a car on top of another one.
    pub hide_overlaps: bool,
    /// The near model with its wheels.
    pub detailed: bool,
}

fn pose(s: &State, e: &Entry, d: &Driver, rig: &CarRig, detailed: bool) -> Option<CarPose> {
    let t = &s.stage.transport;
    let mut pose = d.ghost.pose_at(e.own_ticks(t.ticks()), t.interpolation())?;
    if detailed {
        pose.spin = roll_wheels(d.distance(e.own_ticks(t.moment())), rig.radius);
    }
    Some(pose)
}

/// How the wheels of a car have rolled in the picture that is shown, for whoever draws a pose of their own there.
pub fn rolled(s: &State, who: Who, rig: &CarRig) -> [i32; 4] {
    let distance = match who {
        Who::Driver => s.drive.wheel().map(crate::Wheel::distance),
        Who::Ghost(key) => {
            let race = s.race.as_ref();
            let of = race.and_then(|r| r.entry(key).zip(r.driver(key)));
            of.map(|(e, d)| d.distance(e.own_ticks(s.stage.transport.moment())))
        }
    };
    roll_wheels(distance.unwrap_or(0.0), rig.radius)
}

/// The cars to draw. `painted`: whether a skin is there; a car without its skin waits, and hides no other one.
pub fn cars(s: &State, rig: &CarRig, o: CarOptions, painted: impl Fn(u8) -> bool) -> Vec<Placed> {
    let Some(race) = &s.race else {
        return Vec::new();
    };
    let mut posed = Vec::new();
    for e in race.on(&s.doc) {
        if let Recording::Ready(d) = &e.recording
            && painted(e.skin)
            && let Some(p) = pose(s, e, d, rig, o.detailed)
        {
            posed.push((e.key, e.skin, p));
        }
    }
    // The rule is the game's for its three medals; the project's own ghosts are all shown, and hide nobody.
    let medals: Vec<(Medal, [f64; 3])> = posed
        .iter()
        .filter_map(|(key, _, p)| Some((key.medal()?, p.matrix.m[3].map(fx::to_f64))))
        .collect();
    let followed = s.focus().map(|(k, _)| k).filter(|_| o.following);
    let seen = if o.hide_overlaps {
        visible(&medals, followed.and_then(GhostKey::medal))
    } else {
        Vec::new()
    };
    let seen = |key: GhostKey| {
        let i = medals.iter().position(|(m, _)| key.medal() == Some(*m));
        i.and_then(|i| seen.get(i)).copied().unwrap_or(Seen::Whole)
    };
    let place = |(key, skin, pose): (GhostKey, u8, CarPose)| {
        let seen = seen(key);
        (seen != Seen::Hidden).then_some(())?;
        let whose = crate::document::Whose::of(race.source, key);
        let solid = s.doc.solid(whose);
        Some(Placed {
            key,
            skin,
            // The only error is an angle that no recording holds.
            parts: rig.assemble(&pose, PoseSource::Recording).ok()?,
            // Nothing that can be seen through darkens the road.
            shadow: seen == Seen::Whole && solid == 100,
            solid,
            name_tag: s.doc.name_tag(whose),
        })
    };
    posed.into_iter().filter_map(place).collect()
}

/// What of a car is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen {
    Whole,
    WithoutShadow,
    Hidden,
}

/// Which medals' cars hide others (ghosts.md §5.5). `at`: the ones that take part and where they are, in u. `followed`: the one the camera
/// is behind, near which no other one is drawn. Of two others in one place the lower medal is.
fn visible(at: &[(Medal, [f64; 3])], followed: Option<Medal>) -> Vec<Seen> {
    // `playerCarUpdate`: squared distances of 0x19A, 0x5000 and 0x200 raw.
    const HIDE: f64 = 0x19A as f64 / 4096.0;
    const NO_SHADOW: f64 = 0x5000 as f64 / 4096.0;
    const PAIR: f64 = 0x200 as f64 / 4096.0;
    let apart = |a: usize, b: usize| -> f64 {
        let (a, b) = (at[a].1, at[b].1);
        (0..3).map(|k| (a[k] - b[k]).powi(2)).sum()
    };
    let is_followed = |i: usize| followed == Some(at[i].0);
    let leader = (0..at.len()).find(|i| is_followed(*i));
    let near = |i: usize| match leader.filter(|f| *f != i).map(|f| apart(f, i)) {
        Some(d) if d <= HIDE => Seen::Hidden,
        Some(d) if d < NO_SHADOW => Seen::WithoutShadow,
        _ => Seen::Whole,
    };
    let mut seen: Vec<Seen> = (0..at.len()).map(near).collect();
    let mut lowest_first: Vec<usize> = (0..at.len()).filter(|i| !is_followed(*i)).collect();
    lowest_first.sort_by_key(|i| at[*i].0.index());
    for (n, i) in lowest_first.iter().enumerate() {
        for j in &lowest_first[n + 1..] {
            let both = seen[*i] != Seen::Hidden && seen[*j] != Seen::Hidden;
            if both && apart(*i, *j) < PAIR {
                seen[*j] = Seen::Hidden;
            }
        }
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{crowd, playback, rig};

    /// By medal; whoever does not take part is as if it were whole. In the list's order, the best first, as in a race.
    fn visible(at: [Option<[f64; 3]>; 3], followed: Option<usize>) -> [Seen; 3] {
        let there = Medal::ALL.into_iter().rev();
        let there: Vec<_> = there.filter_map(|m| Some((m, at[m.index()]?))).collect();
        let seen = super::visible(&there, followed.map(|i| Medal::ALL[i]));
        Medal::ALL.map(|m| {
            let i = there.iter().position(|(k, _)| *k == m);
            i.map_or(Seen::Whole, |i| seen[i])
        })
    }

    #[test]
    fn cars_in_one_place_hide_each_other() {
        use Seen::{Hidden, Whole, WithoutShadow};
        let at = |x: [f64; 3]| x.map(|x| Some([x, 0.0, 0.0]));
        // At the start all three stand in one place: the lowest medal is drawn, or the one that is followed.
        assert_eq!(visible(at([0.0; 3]), None), [Whole, Hidden, Hidden]);
        assert_eq!(visible(at([0.0; 3]), Some(2)), [Hidden, Hidden, Whole]);
        // Near the followed car a shadow is left out, farther away nothing.
        assert_eq!(
            visible(at([2.2, 2.3, 0.0]), Some(2)),
            [WithoutShadow, Hidden, Whole]
        );
        assert_eq!(
            visible(at([2.2, 2.6, 0.0]), Some(2)),
            [WithoutShadow, Whole, Whole]
        );
        assert_eq!(
            visible(at([0.33, 5.0, 0.0]), Some(2)),
            [WithoutShadow, Whole, Whole]
        );
        assert_eq!(visible(at([0.0, 0.36, 0.0]), None), [Whole, Whole, Hidden]);
        // One that is hidden, or switched off, hides nobody.
        assert_eq!(
            visible(at([0.1, 0.4, 0.0]), Some(2)),
            [Hidden, WithoutShadow, Whole]
        );
        let without_bronze = [None, Some([0.0; 3]), Some([0.0; 3])];
        assert_eq!(visible(without_bronze, None), [Whole, Whole, Hidden]);
    }

    #[test]
    fn overlapping_cars_can_all_be_shown() {
        let mut p = playback();
        p.show([true; 3]);
        let rig = rig();
        let options = |hide_overlaps, following| CarOptions {
            following,
            hide_overlaps,
            detailed: true,
        };
        let count =
            |s: &State, hide, following| cars(s, &rig, options(hide, following), |_| true).len();
        let s = p.state();
        assert_eq!((count(s, true, false), count(s, true, true)), (1, 1));
        assert_eq!(count(s, false, false), 3);
        let all = cars(s, &rig, options(false, false), |_| true);
        assert!(all.iter().all(|c| c.shadow));
        // All drive alike here: they stay together.
        p.seek(200.0);
        let s = p.state();
        assert_eq!(count(s, true, true), 1);
        let seen = cars(s, &rig, options(true, true), |_| true);
        assert_eq!(
            seen[0].key,
            GhostKey::Medal(Medal::Gold),
            "gold is followed"
        );
        // Bronze would hide the others here, but not before it has its skin.
        let race = s.race.as_ref().expect("a race");
        let bronze = race
            .entry(GhostKey::Medal(Medal::Bronze))
            .expect("there")
            .skin;
        let there = cars(s, &rig, options(true, false), |s| s != bronze);
        let there: Vec<GhostKey> = there.iter().map(|c| c.key).collect();
        assert_eq!(there, [GhostKey::Medal(Medal::Silver)]);
    }

    /// The project's own ghosts are all shown, and neither hide the medals nor are hidden by them, whoever is followed (R4.5).
    #[test]
    fn the_projects_ghosts_take_no_part_in_the_rule() {
        let mut p = crowd(100);
        p.show([true; 3]);
        let rig = rig();
        let keys = |p: &crate::made_up::Playback, following| -> Vec<GhostKey> {
            let options = CarOptions {
                following,
                hide_overlaps: true,
                detailed: true,
            };
            let all = cars(p.state(), &rig, options, |_| true);
            all.iter().map(|c| c.key).collect()
        };
        // All 103 stand in one place at the start: of the medals bronze is left, or the one that is followed.
        let own: Vec<GhostKey> = (1..=100).map(GhostKey::Number).collect();
        for (following, medal) in [(false, Medal::Bronze), (true, Medal::Gold)] {
            let mut want = vec![GhostKey::Medal(medal)];
            want.extend(&own);
            assert_eq!(keys(&p, following), want);
        }
        p.run(crate::GhostsFollow::of(GhostKey::Number(50)));
        let mut want = vec![GhostKey::Medal(Medal::Bronze)];
        want.extend(&own);
        assert_eq!(keys(&p, true), want);
        assert_eq!(p.state().focus().map(|f| f.0), Some(GhostKey::Number(50)));
    }

    #[test]
    fn detailed_wheels_roll_with_the_road() {
        let mut p = playback();
        let mut spin = |t: f64, detailed| {
            p.seek(t);
            let s = p.state();
            let (key, d) = s.focus().expect("gold");
            let e = s.race.as_ref().and_then(|r| r.entry(key)).expect("there");
            pose(s, e, d, &rig(), detailed).expect("a pose").spin[0]
        };
        let (a, b) = (spin(100.0, true), spin(101.0, true));
        // 0.5 u on a wheel of 0.25 u: 2 radians forwards.
        let turned = (b - a).rem_euclid(0x6488);
        assert!((turned - 8192).abs() < 60, "{turned}");
        assert_eq!(
            (spin(100.0, false) - spin(101.0, false)).rem_euclid(0x6488),
            0x800,
            "the game's"
        );
    }
}
