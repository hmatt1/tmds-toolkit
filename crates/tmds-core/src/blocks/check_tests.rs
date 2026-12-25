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
    let corner = [-CELL / 2, -CELL / 2];
    Footprint {
        columns: vec![Column { corner, top: 0 }],
    }
}

fn said(given: &Given) -> Vec<Finding> {
    let shape = Shape::build(&given.0, &given.1, None).unwrap().0;
    findings(&shape, Some(&cell()), 372)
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
            f.place().is_some() && text.contains("x ") && !text.ends_with('.'),
            "{text}"
        );
    }
    assert!(said(&high)[0].to_string().contains("x 0.0, y 14.0, z"));
}

#[test]
fn too_many_and_a_grid_that_hides_something() {
    let shape = |g: &Given| Shape::build(&g.0, &g.1, None).unwrap().0;
    let flat = shape(&squares(|_, _| 0, |_, _| false));
    let many = findings(&flat, None, 100);
    assert_eq!(
        many,
        [Finding::ManyTriangles {
            count: 128,
            most: 100
        }]
    );
    // Without the game nobody knows its cells.
    let high = shape(&squares(|_, _| 14 * ONE, |_, _| false));
    assert_eq!(findings(&high, None, 372), []);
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
