//! Which cars are to be seen at the clock's moment, and where. The first piece of the `frame` function of session.md §8.

use tmds_core::cars::{CarParts, CarPose, CarRig, PoseSource};
use tmds_core::ghosts::{Medal, roll_wheels};
use tmds_core::tracks::fx;

use crate::names::GhostKey;
use crate::race::Driver;
use crate::session::State;

/// A ghost's car in a frame.
#[derive(Clone, Copy)]
pub struct Placed {
    pub key: GhostKey,
    pub skin: u8,
    pub parts: CarParts,
    pub shadow: bool,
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

fn pose(s: &State, d: &Driver, rig: &CarRig, detailed: bool) -> Option<CarPose> {
    let t = &s.stage.transport;
    let mut pose = d.ghost.pose_at(t.ticks(), t.interpolation())?;
    if detailed {
        pose.spin = roll_wheels(d.distance(t.moment()), rig.radius);
    }
    Some(pose)
}

/// The cars to draw. `painted`: whether a skin is there; a car without its skin waits, and hides no other one.
pub fn cars(s: &State, rig: &CarRig, o: CarOptions, painted: impl Fn(u8) -> bool) -> Vec<Placed> {
    let Some(race) = &s.race else {
        return Vec::new();
    };
    let mut posed = Vec::new();
    for (key, d) in race.shown(&s.doc) {
        let skin = race.entry(key).map_or(0, |e| e.skin);
        if painted(skin)
            && let Some(p) = pose(s, d, rig, o.detailed)
        {
            posed.push((key, skin, p));
        }
    }
    // The rule is the game's for its three medals; the project's own ghosts are all shown.
    let mut at = [None; 3];
    for (key, _, p) in &posed {
        if let Some(m) = key.medal() {
            at[m.index()] = Some(p.matrix.m[3].map(fx::to_f64));
        }
    }
    let focus = s.focus().map(|(k, _)| k).filter(|_| o.following);
    let seen = if o.hide_overlaps {
        visible(at, focus.and_then(GhostKey::medal).map(Medal::index))
    } else {
        [Seen::Whole; 3]
    };
    let place = |(key, skin, pose): (GhostKey, u8, CarPose)| {
        let seen = key.medal().map_or(Seen::Whole, |m| seen[m.index()]);
        (seen != Seen::Hidden).then_some(())?;
        Some(Placed {
            key,
            skin,
            // The only error is an angle that no recording holds.
            parts: rig.assemble(&pose, PoseSource::Recording).ok()?,
            shadow: seen == Seen::Whole,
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

/// Which cars hide others (ghosts.md §5.5). `at`: where the cars are, in u, for those that take part. `followed`: the car the
/// camera is behind, near which no other one is drawn. Of two others in one place the lower medal is.
fn visible(at: [Option<[f64; 3]>; 3], followed: Option<usize>) -> [Seen; 3] {
    // `playerCarUpdate`: squared distances of 0x19A, 0x5000 and 0x200 raw.
    const HIDE: f64 = 0x19A as f64 / 4096.0;
    const NO_SHADOW: f64 = 0x5000 as f64 / 4096.0;
    const PAIR: f64 = 0x200 as f64 / 4096.0;
    let apart = |a: usize, b: usize| -> Option<f64> {
        let (a, b) = (at[a]?, at[b]?);
        Some((0..3).map(|k| (a[k] - b[k]).powi(2)).sum())
    };
    let mut seen = [Seen::Whole; 3];
    for (i, seen) in seen.iter_mut().enumerate() {
        match followed.filter(|&f| f != i).and_then(|f| apart(f, i)) {
            Some(d) if d <= HIDE => *seen = Seen::Hidden,
            Some(d) if d < NO_SHADOW => *seen = Seen::WithoutShadow,
            _ => {}
        }
    }
    for i in 0..3 {
        for j in i + 1..3 {
            let takes_part = |k: usize| followed != Some(k) && seen[k] != Seen::Hidden;
            if takes_part(i) && takes_part(j) && apart(i, j).is_some_and(|d| d < PAIR) {
                seen[j] = Seen::Hidden;
            }
        }
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{playback, rig};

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

    #[test]
    fn detailed_wheels_roll_with_the_road() {
        let mut p = playback();
        let mut spin = |t: f64, detailed| {
            p.seek(t);
            let s = p.state();
            let d = s.focus().expect("gold").1;
            pose(s, d, &rig(), detailed).expect("a pose").spin[0]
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
