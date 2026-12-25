//! The distances without a ghost (`docs/studio/training.md` 4) and the rays: on the made-up track, and with `TMDS_ROM` on the 90 races, where
//! the ways that the gold ghosts drove are the yardstick. Nothing but this test knows them.

use tmds_core::ghosts::{Ghost, load_medals, trigger_look_ahead};
use tmds_core::rom::Rom;
use tmds_core::tracks::{TrackKind, TrackSource, TriggerKind};
use tmds_core::vfs::Vfs;
use tmds_py::course::{Course, MADE_UP, track_name};
use tmds_py::made_up;
use tmds_py::tree::{GROUND, V3, add, dot, length, minus, plain, times, unit};
use tmds_sim::math::{scale, sub, unit as whole_unit};
use tmds_sim::{Buttons, World};

fn made_up_course() -> Course {
    Course::new(MADE_UP, None).unwrap()
}

#[test]
fn the_way_of_the_made_up_track() {
    let c = made_up_course();
    for version in tmds_py::way::VERSIONS {
        the_way(&c, version);
    }
}

fn the_way(c: &Course, version: u32) {
    let way = c.way(version).unwrap();
    // The middle of the road is 505 m long up to the finish; the way cuts its corners.
    let r = &way.report;
    assert!((370.0..=505.0).contains(&r.metres), "{r:?}");
    assert_eq!((r.flights, r.listed, r.order.len()), (0, true, 1));
    assert!(c.doubts(version).unwrap().is_empty());
    // Along the middle of the road the distance to each goal falls, steadily.
    let path: Vec<V3> = made_up::path().into_iter().map(plain).collect();
    let mut last = f32::INFINITY;
    for p in &path {
        let d = way.to(way.order[0], *p).unwrap();
        if last < 5.0 {
            break;
        }
        assert!(d <= last + 0.6, "{d} after {last}");
        last = d;
    }
    assert!(last < 5.0, "{last}");
    // From everywhere it is no shorter than the straight line, but for what the points lie beside it.
    for p in &path {
        for (k, centre) in way.centres.iter().enumerate() {
            let straight = length(minus(*centre, *p));
            assert!(
                way.to(k as u32, *p).is_none_or(|d| d > straight - 20.0),
                "{p:?} {k} {:?} {straight}",
                way.to(k as u32, *p)
            );
        }
    }
    assert!(way.is_on_track(path[100]) && !way.is_on_track([20.0, 0.0, 20.0]));
    assert!(way.to(0, [0.0, 500.0, 0.0]).is_none());
}

/// Rays through the tree against every triangle by itself.
#[test]
fn the_tree_finds_what_all_triangles_have() {
    let c = made_up_course();
    let tree = &c.tree;
    let mut seed = 1u64;
    let mut number = || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 40) as f32 / 16_777_216.0
    };
    let (mut hits, mut ground) = (0, 0);
    for _ in 0..20_000 {
        let from = [
            100.0 + number() * 260.0,
            number() * 12.0,
            60.0 + number() * 460.0,
        ];
        let way = unit([number() - 0.5, (number() - 0.6) * 0.6, number() - 0.5]);
        let mut best: Option<f32> = (way[1] < 0.0 && from[1] > 0.0)
            .then(|| -from[1] / way[1])
            .filter(|d| *d < 90.0);
        for t in &tree.triangles {
            let facing = -dot(way, t.normal);
            let d = dot(minus(from, t.corner), t.normal) / facing;
            if facing <= 1e-6 || !(0.0..90.0).contains(&d) {
                continue;
            }
            // Inside, by the sides of the three edges.
            let p = add(from, times(way, d));
            let c = [
                t.corner,
                add(t.corner, t.edges[0]),
                add(t.corner, t.edges[1]),
            ];
            let inside = (0..3).all(|i| {
                let (a, b) = (c[i], c[(i + 1) % 3]);
                let (e, r) = (minus(b, a), minus(p, a));
                dot(tmds_py::tree::cross(e, r), t.normal) > -1e-2
            });
            if inside && best.is_none_or(|b| d < b) {
                best = Some(d);
            }
        }
        let got = tree.hit(from, way, 90.0);
        match (best, got) {
            (Some(b), Some(h)) => {
                assert!((b - h.far_m).abs() < 0.05, "{b} {h:?}");
                hits += 1;
                ground += usize::from(h.triangle == GROUND);
            }
            (None, None) => {}
            // Only a ray along an edge may be seen by one and missed by the other.
            other => assert!(number() < 0.02, "{other:?} from {from:?} to {way:?}"),
        }
    }
    assert!(
        hits > 5000 && ground > 1000 && ground < hits,
        "{hits} {ground}"
    );
}

#[test]
fn tracks_have_two_names_and_are_kept_back_by_themselves() {
    for (a, b) in [
        ("Stadium B1", "sta/easy/0"),
        ("desert d3", "des/hard/2"),
        ("RallyF2", "ral/bonus/1"),
        ("sta/easy/0", "sta/easy/0"),
        ("made-up", "made-up"),
        ("Stadium G1", "Stadium G1"),
    ] {
        assert_eq!(track_name(a), b);
    }
    let c = made_up_course();
    assert!(!c.is_kept_back(0.0) && c.is_kept_back(1.0));
    // Once in, a track stays in when the share grows.
    let first = (0..=100)
        .find(|k| c.is_kept_back(f64::from(*k) / 100.0))
        .unwrap();
    assert!((first..=100).all(|k| c.is_kept_back(f64::from(k) / 100.0)));
}

// ---- with the game ----

/// The places of the checkpoints and the finish along a drive of one lap, by the race's own rules: metres from the start, and the trigger.
fn gates(path: &[[i32; 3]], world: &World) -> Vec<(f32, u32)> {
    let track = &*world.track;
    let ahead = trigger_look_ahead(track.environment);
    let start = world.start(Buttons::NONE);
    let mut lines = start.race.triggers(track).to_vec();
    let (mut out, mut metres, mut skip) = (Vec::new(), 0.0, track.multilap);
    for pair in path.windows(2) {
        metres += length(plain(sub(pair[1], pair[0])));
        let point = tmds_sim::math::add(pair[1], scale(whole_unit(sub(pair[1], pair[0])), ahead));
        for (k, trigger) in track.triggers.iter().enumerate() {
            let t = &mut lines[k];
            let side = trigger.side(point);
            let crossed = side != t.side && trigger.contains(point);
            let enters = crossed && !t.inside;
            (t.side, t.inside) = (side, crossed);
            if !enters {
                continue;
            }
            if trigger.kind != TriggerKind::Finish {
                if std::mem::take(&mut t.armed) {
                    out.push((metres, k as u32));
                }
            } else if !std::mem::take(&mut skip) && lines.iter().all(|t| !t.armed) {
                out.push((metres, k as u32));
                return out;
            }
        }
    }
    out
}

/// Every race has a way. How good it is against gold's is counted and bounded, so that a change for the worse is noticed; and how well the
/// kit's own doubts, which know nothing of gold, tell the good ones from the others.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_ways_of_the_90_races() {
    let (close, false_ones, good, same_order) = ways_of_the_races(1);
    assert!(close >= 254 && false_ones <= 40, "{close} {false_ones}");
    let of_2 = ways_of_the_races(2);
    assert!(of_2.0 >= 254 && of_2.1 < false_ones, "{of_2:?}");
    assert!(of_2.2 > good && of_2.3 > same_order + 10, "{of_2:?}");
}

/// Of a version of the distances: legs within 10 % of gold's, legs that are much too short, races without such a leg, and with gold's order.
fn ways_of_the_races(version: u32) -> (usize, usize, usize, usize) {
    let rom = std::fs::read(std::env::var_os("TMDS_ROM").expect("TMDS_ROM is not set")).unwrap();
    let opened = Rom::open(&rom).unwrap();
    let vfs = Vfs::from_rom(&opened).unwrap();
    let (mut legs, mut close, mut shorter, mut false_ones, mut longer) = (0, 0, 0, 0, 0);
    let (mut same_order, mut good, mut doubted, mut good_doubted, mut bad_trusted) =
        (0, 0, 0, 0, Vec::new());
    let (mut races, mut slowest, mut unknown) = (0, 0.0f32, 0);
    for source in TrackSource::with_track_table() {
        if source.kind != TrackKind::Race {
            continue;
        }
        races += 1;
        let begin = std::time::Instant::now();
        let c = Course::new(&source.name(), Some(&rom)).unwrap();
        let way = c.way(version).unwrap();
        slowest = slowest.max(begin.elapsed().as_secs_f32());
        let gold: &Ghost = &load_medals(&vfs, &source).unwrap()[2];
        let path: Vec<[i32; 3]> = gold.positions().collect();
        let gates = gates(&path, &c.world);
        assert!(!gates.is_empty(), "{}", c.name);
        let driven: Vec<u32> = gates[..gates.len() - 1].iter().map(|g| g.1).collect();
        same_order += usize::from(driven == way.report.order);
        let mut wrong = 0;
        let mut from = (0.0, plain(path[0]));
        let mut at = 0.0;
        let mut i = 0;
        for &(metres, trigger) in &gates {
            let ours = way.to(trigger, from.1);
            let theirs = metres - from.0;
            legs += 1;
            // In the air nobody knows how far it is: that is no wrong leg.
            let Some(ours) = ours else {
                unknown += 1;
                while at < metres {
                    at += length(plain(sub(path[i + 1], path[i])));
                    i += 1;
                }
                from = (metres, plain(path[i]));
                continue;
            };
            let ratio = ours / theirs;
            if (0.9..=1.1).contains(&ratio) {
                close += 1;
            } else if ratio > 1.1 {
                longer += 1;
            } else if ratio >= 0.7 {
                shorter += 1;
            } else {
                false_ones += 1;
                wrong += 1;
            }
            while at < metres {
                at += length(plain(sub(path[i + 1], path[i])));
                i += 1;
            }
            from = (metres, plain(path[i]));
        }
        let is_good = wrong == 0;
        let is_doubted = !c.doubts(version).unwrap().is_empty();
        good += usize::from(is_good);
        doubted += usize::from(is_doubted);
        good_doubted += usize::from(is_good && is_doubted);
        if !is_good && !is_doubted {
            bad_trusted.push(c.name.clone());
        }
    }
    eprintln!(
        "distances {version}: {races} races, the slowest {slowest:.1} s; {legs} legs: {close} within 10 %, {shorter} up to 30 % shorter, {false_ones} shorter still, \
         {longer} longer; {unknown} not known; gold's order on {same_order}\n{good} races without a leg that is much too short; {doubted} doubted, {good_doubted} of \
         them without need; trusted wrongly: {bad_trusted:?}"
    );
    assert_eq!(races, 90);
    (close, false_ones, good, same_order)
}
