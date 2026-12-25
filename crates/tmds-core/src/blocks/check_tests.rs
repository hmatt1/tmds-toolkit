use super::*;

type Given = (Vec<Place>, Vec<([u32; 3], i16)>);

/// Squares of 4 m over 32 x 32 m, without those that `is_open` names, as high as `height` says.
fn squares(height: impl Fn(i32, i32) -> i32, is_open: impl Fn(i32, i32) -> bool) -> Given {
    let mut c = Vec::new();
    let mut t = Vec::new();
    for x in -4..=4 {
        for z in -4..=4 {
            c.push([x * 4 * ONE, height(x, z), z * 4 * ONE]);
        }
    }
    for x in 0..8 {
        for z in 0..8 {
            if !is_open(x, z) {
                let a = (x * 9 + z) as u32;
                t.extend([([a, a + 1, a + 10], 0), ([a, a + 10, a + 9], 0)]);
            }
        }
    }
    (c, t)
}

/// One cell, one layer.
fn cell() -> Footprint {
    assert_eq!(Footprint::of_size([1, 1, 1]).columns.len(), 1);
    let corner = [-CELL / 2, -CELL / 2];
    Footprint {
        columns: vec![Column { corner, top: 0 }],
    }
}

fn said(given: &Given) -> Vec<Finding> {
    let shape = Shape::build(&given.0, &given.1, None).unwrap().0;
    findings(&shape, &cell(), Environment::Stadium)
}

fn codes(given: &Given) -> Vec<&'static str> {
    said(given).iter().map(Finding::code).collect()
}

#[test]
fn a_plain_hill_has_nothing_to_say() {
    assert_eq!(
        said(&squares(
            |x, z| (8 - x.abs() - z.abs()) * ONE / 2,
            |_, _| false
        )),
        []
    );
    assert_eq!(said(&squares(|_, _| 0, |_, _| false)), []);
}

#[test]
fn each_thing_is_found_and_says_where() {
    // Two holes, of one square and of two; one at the border is none.
    let holes = squares(
        |_, _| ONE,
        |x, z| [(2, 2), (5, 5), (5, 6), (0, 3)].contains(&(x, z)),
    );
    let [Finding::Holes { count: 2, area, at }] = said(&holes)[..] else {
        panic!("{:?}", said(&holes));
    };
    assert_eq!((area, at[1]), (32, ONE));
    assert!(
        (4 * ONE..8 * ONE).contains(&at[0]) && (4 * ONE..12 * ONE).contains(&at[2]),
        "{at:?}"
    );
    // Higher than the car finds it.
    let high = squares(|x, _| if x == 0 { 14 * ONE } else { 0 }, |_, _| false);
    assert!(
        matches!(said(&high)[..], [Finding::TooHigh { count: 32, highest: [0, h, _] }] if h == 14 * ONE)
    );
    assert!(
        said(&squares(
            |x, _| if x == 0 { 10 * ONE } else { 0 },
            |_, _| false
        ))
        .is_empty()
    );
    // One square turned over: it lies under nothing. As the underside of the rest it is none.
    let mut turned = squares(|_, _| 0, |_, _| false);
    for (t, _) in &mut turned.1[20..22] {
        t.swap(0, 1);
    }
    assert_eq!(codes(&turned), ["only_from_below", "holes"]);
    for (_, s) in &mut turned.1[20..22] {
        *s = SurfaceType::LoopDeLoop.value();
    }
    assert_eq!(codes(&turned), ["holes"]);
    let mut both = squares(|_, _| 0, |_, _| false);
    let under: Vec<_> = both
        .1
        .iter()
        .map(|([a, b, c], s)| ([*b, *a, *c], *s))
        .collect();
    both.1.extend(under);
    assert_eq!(codes(&both), [""; 0]);
    // Out of its cell, by 8 m.
    let mut wide = squares(|_, _| 0, |_, _| false);
    wide.0.push([24 * ONE, 0, 0]);
    let last = wide.0.len() as u32 - 1;
    wide.1.push(([76, 77, last], 0));
    assert!(
        matches!(said(&wide)[..], [Finding::Outside { count: 1, by, .. }] if by == 8 * ONE),
        "{:?}",
        said(&wide)
    );
    // A corner that was not caught: 1 cm beside the other one.
    let mut gap = squares(|_, _| 0, |_, _| false);
    let [x, y, z] = gap.0[40];
    gap.0.push([x + 41, y, z]);
    let n = gap.0.len() as u32 - 1;
    gap.1[72].0 = gap.1[72].0.map(|c| if c == 40 { n } else { c });
    assert!(codes(&gap).contains(&"cracks"), "{:?}", codes(&gap));
    for f in said(&high).iter().chain(&said(&holes)).chain(&said(&gap)) {
        let text = f.to_string();
        assert!(
            f.place().is_some() && text.contains(" m, z ") && !text.ends_with('.'),
            "{text}"
        );
    }
    assert!(said(&high)[0].to_string().contains("x 0.0 m, y 14.0 m, z"));
}

#[test]
fn more_triangles_than_the_environment_has() {
    let shape = |n: i32| {
        let at = |i: i32| (2 * i - n) * CELL / 2 / n;
        let corners: Vec<Place> = (0..=n)
            .flat_map(|x| (0..=n).map(move |z| [at(x), 0, at(z)]))
            .collect();
        let all = (0..n * n).map(|i| (i / n * (n + 1) + i % n) as u32);
        let m = n as u32 + 1;
        let triangles: Vec<_> = all
            .flat_map(|a| [([a, a + 1, a + m + 1], 0), ([a, a + m + 1, a + m], 0)])
            .collect();
        Shape::build(&corners, &triangles, None).unwrap().0
    };
    // 338 are more than any in Rally, and not in the other two.
    let of = |e| findings(&shape(13), &cell(), e);
    assert_eq!(of(Environment::Stadium), []);
    let many = Finding::ManyTriangles {
        count: 338,
        environment: Environment::Rally,
    };
    assert_eq!(of(Environment::Rally), std::slice::from_ref(&many));
    assert!(many.to_string().contains("any block of Rally has (197)"));
}

/// The grid of another program: it leaves a triangle out of the cells in which it lies, and is not as ours.
#[test]
fn a_grid_that_hides_something() {
    use crate::hzc::{Parts, write};
    let g = squares(|_, _| 0, |_, _| false);
    let good = Shape::build(&g.0, &g.1, None).unwrap().0;
    let m = good.mesh();
    let with = |change: &dyn Fn(&mut crate::hzc::Grid)| {
        let mut grid = m.grid.clone().unwrap();
        change(&mut grid);
        let parts = Parts {
            vertices: &m.vertices,
            triangles: &m.triangles,
            grid: Some(&grid),
            surfaces: &m.surfaces,
            materials: &[(b"own", b"")],
        };
        let shape = Shape::read(&write(&parts).unwrap()).unwrap();
        findings(&shape, &cell(), Environment::Stadium)
    };
    assert_eq!(with(&|_| {}), []);
    // Every entry for the triangles 5 and 9 names another one instead.
    let hidden = with(&|g| {
        for l in &mut g.links {
            if [5, 9].contains(&l.triangle) {
                l.triangle = 0;
            }
        }
    });
    assert_eq!(
        hidden,
        [Finding::NotInGrid { count: 2 }, Finding::OtherGrid]
    );
    assert!(
        hidden[0]
            .to_string()
            .contains("leaves out 2 triangles: the car falls through")
    );
}

/// Two thousand triangles that each cover everything, on the largest block there could be. Point by point that would be thousands of millions of steps.
#[test]
fn holes_are_found_quickly() {
    let on = Footprint::of_size([20, 1, 20]);
    let far = 10 * CELL;
    let all: Vec<Corners> = (0..2048)
        .map(|i| [[-far, i, -far], [-far, i, 3 * far], [3 * far, i, -far]])
        .collect();
    let began = std::time::Instant::now();
    assert_eq!(holes(&all, &on), None);
    assert!(began.elapsed().as_secs() < 5, "{:?}", began.elapsed());
}

/// Row by row it finds the same as point by point.
#[test]
fn rows_and_points_say_the_same() {
    let mut seed = 3u64;
    let mut next = |n: i32| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as i32 % n
    };
    let (mut met, n) = (0, 64);
    for i in 0..20_000 {
        // Often with corners and edges exactly on points, and thin.
        let step = [1, STEP / 2, STEP][i % 3];
        let mut corner = || {
            [
                (next(CELL) - CELL / 2) / step * step,
                0,
                (next(CELL) - CELL / 2) / step * step,
            ]
        };
        let t = [corner(), corner(), corner()];
        if faces_up(&t) <= 0 {
            continue;
        }
        let x = -CELL / 2 + next(n) * STEP + STEP / 2;
        let from = -CELL / 2 + STEP / 2;
        let row = covered(&t, x, from, n as usize);
        for z in 0..n {
            let is_in = row.as_ref().is_some_and(|r| r.contains(&(z as usize)));
            assert_eq!(is_in, is_under(&t, x, from + z * STEP), "{t:?} {x} {z}");
            met += usize::from(is_in);
        }
    }
    assert!(met > 10_000, "{met}");
}

#[test]
fn how_far_apart_two_things_are() {
    let of = |g: Given| -> Vec<Corners> {
        triangles_of(Shape::build(&g.0, &g.1, None).unwrap().0.mesh())
    };
    let flat = of(squares(|_, _| 0, |_, _| false));
    let hill = of(squares(
        |x, z| if (x, z) == (1, -2) { 3 * ONE } else { 0 },
        |_, _| false,
    ));
    assert_eq!(apart(&flat, &flat).unwrap().0, 0);
    let (far, at) = apart(&hill, &flat).unwrap();
    assert_eq!((far, at), (3 * ONE, [4 * ONE, 3 * ONE, -8 * ONE]));
    // From the side of a triangle, and from beyond its corner.
    let one = [[[0, 0, 0], [0, 0, 4 * ONE], [4 * ONE, 0, 0]]];
    let point = |p: Place| apart(&[[p; 3]], &one).unwrap().0;
    assert_eq!(point([ONE, 2 * ONE, ONE]), 2 * ONE);
    assert_eq!(point([-3 * ONE, 0, 2 * ONE]), 3 * ONE);
    assert_eq!(point([-3 * ONE, 4 * ONE, 0]), 5 * ONE);
    assert_eq!(
        point([4 * ONE, 0, 4 * ONE]),
        (2.0f64.sqrt() * 2.0 * 4096.0).round() as i32
    );
    assert_eq!(apart(&flat, &[]), None);
}
