use super::*;

/// 32 x 32 m in fields of 4 m, as high as `height` says at each corner; `None`: no field there.
fn field(height: impl Fn(i32, i32) -> Option<i32>) -> Vec<Corners> {
    let mut out = Vec::new();
    for x in 0..8 {
        for z in 0..8 {
            let at = |x: i32, z: i32| Some([(4 * x - 16) * ONE, height(x, z)?, (4 * z - 16) * ONE]);
            let all = [at(x, z), at(x, z + 1), at(x + 1, z + 1), at(x + 1, z)];
            if let [Some(a), Some(b), Some(c), Some(d)] = all {
                out.extend([[a, b, c], [a, c, d]]);
            }
        }
    }
    out
}

fn on() -> Footprint {
    Footprint::of_size([1, 1, 1])
}

/// The codes of what is said, with the size in square metres.
fn says(driven: &[Corners], seen: &[Corners], has_floor: bool) -> Vec<(&'static str, i32)> {
    let b = beside(driven, seen, &on(), has_floor).expect("little work");
    let all = b.findings(None).into_iter();
    all.map(|f| match &f {
        Finding::NotAsSeen(_, s) => (f.code(), s.area),
        _ => panic!("{f}"),
    })
    .collect()
}

#[test]
fn what_is_seen_and_driven_on_is_compared() {
    let flat = field(|_, _| Some(0));
    let half = field(|x, _| (x <= 4).then_some(0));
    let high = |by: i32| field(move |_, _| Some(by));
    assert_eq!(says(&flat, &flat, false), []);
    // A third of a metre is not said, a whole one is.
    assert_eq!(says(&flat, &high(ONE / 3), false), []);
    assert_eq!(says(&flat, &high(ONE), false), [("sinks_in", 1024)]);
    assert_eq!(says(&high(ONE), &flat, false), [("floats", 1024)]);
    // Within a metre of what is there nothing is said to be missing.
    let [(unseen, a)] = says(&flat, &half, false)[..] else {
        panic!()
    };
    let [(no_ground, b)] = says(&half, &flat, false)[..] else {
        panic!()
    };
    assert_eq!((unseen, no_ground), ("unseen_ground", "no_ground"));
    assert!(
        (440..=512).contains(&a) && (440..=512).contains(&b),
        "{a} {b}"
    );
    // On the ground there is always the game's own floor.
    assert_eq!(says(&half, &flat, true), []);
    let raised = field(|x, _| (x <= 4).then_some(2 * ONE));
    assert_eq!(says(&raised, &high(2 * ONE), true).len(), 1);
    // A second road ten metres higher is another one.
    let both = [flat.clone(), high(10 * ONE)].concat();
    assert_eq!(says(&both, &flat, false), [("unseen_ground", 1024)]);
}

/// On a slope a small step to the side is a large one up. That is not said.
#[test]
fn a_slope_that_is_a_little_beside_is_as_good() {
    let slope = |by: i32| field(move |x, _| Some(4 * x * ONE + by));
    assert_eq!(says(&slope(0), &slope(ONE / 2 + 200), false), []);
    assert_eq!(
        says(&slope(0), &slope(2 * ONE), false),
        [("sinks_in", 1024)]
    );
}

#[test]
fn a_wall_that_nobody_sees_is_said() {
    let flat = field(|_, _| Some(0));
    let wall = |low: i32, high: i32| -> Vec<Corners> {
        let at = |z: i32, y: i32| [8 * ONE, y, z * ONE];
        let (a, b, c, d) = (at(-16, low), at(16, low), at(16, high), at(-16, high));
        vec![[a, b, c], [a, c, d]]
    };
    let with = |low: i32, high: i32| [flat.clone(), wall(low, high)].concat();
    let driven = with(0, 3 * ONE);
    let [(code, area)] = says(&driven, &flat, false)[..] else {
        panic!()
    };
    assert_eq!(code, "unseen_wall");
    // What is seen within a metre, the ground here, is enough for its lowest part.
    assert!((55..=70).contains(&area), "{area}");
    assert_eq!(says(&driven, &driven, false), []);
    // The other way round one drives through it, which is not said: a bush is no mistake.
    assert_eq!(says(&flat, &driven, false), []);
    // No car gets there.
    assert_eq!(says(&with(-6 * ONE, -ONE), &flat, false), []);
    assert_eq!(says(&with(5 * ONE, 9 * ONE), &flat, false), []);
}

/// What the game's own block has at the same place is left out, and only that.
#[test]
fn the_games_own_faults_are_not_said() {
    let flat = field(|_, _| Some(0));
    let half = field(|x, _| (x <= 4).then_some(0));
    let games = beside(&flat, &half, &on(), false).expect("little work");
    assert_eq!(games.findings(None).len(), 1);
    assert_eq!(games.findings(Some(&games)), []);
    let less = field(|x, _| (x <= 2).then_some(0));
    let worse = beside(&flat, &less, &on(), false).expect("little work");
    assert_eq!(worse.findings(Some(&games)).len(), 1);
    assert_eq!(games.findings(Some(&worse)).len(), 1, "at another place");
}

/// Whatever a look has in it, it is over soon, and no number is too large.
#[test]
fn a_look_that_keeps_busy_is_given_up() {
    let flat = field(|_, _| Some(0));
    let far = 1 << 28;
    let large = [[-far, 0, -far], [-far, 0, far], [far, 1, far]];
    let begun = std::time::Instant::now();
    assert!(beside(&flat, &vec![large; 200_000], &on(), false).is_none());
    let up = [[-far, -far, -far], [-far, far, far], [far, far, -far]];
    let _ = beside(&flat, &[large, up], &on(), false);
    let _ = beside(&[], &[], &on(), true).expect("nothing");
    assert!(begun.elapsed().as_secs() < 20, "{:?}", begun.elapsed());
}

/// The words, with the place.
#[test]
fn it_is_said_where() {
    let (flat, high) = (field(|_, _| Some(0)), field(|_, _| Some(ONE)));
    let b = beside(&high, &flat, &on(), false).expect("little work");
    let all = b.findings(None);
    let text = all[0].to_string();
    assert!(
        text.starts_with(
            "the car floats up to 1.0 m above what is seen, on about 1024 square metres, at x "
        ),
        "{text}"
    );
    let [x, y, z] = all[0].place().expect("a place");
    assert!(
        y == ONE && x.abs() < ONE && z.abs() < ONE,
        "in the middle: {x} {z}"
    );
}

/// Without a look one sees the game's block. Another ground there is said, and one that drives alike is not.
#[test]
fn another_ground_than_the_one_that_is_seen() {
    use crate::blocks::Shape;
    let field = |ground: &dyn Fn(i32, i32) -> SurfaceType| {
        let corners: Vec<Place> = (0..81)
            .map(|n| [(4 * (n / 9) - 16) * ONE, ONE, (4 * (n % 9) - 16) * ONE])
            .collect();
        let quads = (0..8).flat_map(|x| (0..8).map(move |z| (x, z)));
        let all = quads.flat_map(|(x, z)| {
            let (a, s) = ((9 * x + z) as u32, ground(x, z) as i16);
            [([a, a + 1, a + 10], s), ([a, a + 10, a + 9], s)]
        });
        let all: Vec<([u32; 3], i16)> = all.collect();
        Shape::build(&corners, &all, None).expect("a shape").0
    };
    let road = field(&|_, _| SurfaceType::Tarmac);
    let says = |own: &Shape| other_ground(own.mesh(), road.mesh(), &on());
    assert_eq!(says(&road), None);
    assert_eq!(
        says(&field(&|x, _| if x < 4 {
            SurfaceType::Dirt
        } else {
            SurfaceType::Rumble
        })),
        None
    );
    let one = |x: i32, z: i32| {
        if (x, z) == (6, 1) {
            SurfaceType::Grass
        } else {
            SurfaceType::Tarmac
        }
    };
    let f = says(&field(&one)).expect("a field of grass");
    assert_eq!(f.code(), "other_ground_than_seen");
    let [x, y, z] = f
        .place()
        .expect("a place")
        .map(|v| f64::from(v) / f64::from(ONE));
    assert!(
        (8.0..=12.0).contains(&x) && y == 1.0 && (-12.0..=-8.0).contains(&z),
        "{x} {y} {z}"
    );
    let text = f.to_string();
    assert!(text.starts_with("in the real game one drives on grass and sees road, since it has no look of its own that shows it, on about 16 square metres, at x "), "{text}");
    let boost = field(&|x, _| {
        if x == 0 || x == 7 {
            SurfaceType::SpeedBoost
        } else {
            SurfaceType::Tarmac
        }
    });
    let text = says(&boost).expect("two stripes").to_string();
    assert!(
        text.contains("drives on boost") && text.contains("at 2 places, the largest about 128"),
        "{text}"
    );
}
