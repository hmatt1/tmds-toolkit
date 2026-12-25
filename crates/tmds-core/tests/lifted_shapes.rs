//! **The files of lifted blocks never change** (`lifted/mod.rs`). The same runs in WebAssembly: `examples/lifted_shapes.rs`.

mod lifted;

#[test]
fn rule_1_never_changes() {
    lifted::check();
}

/// What gets the ground of its field and what does not, by the one file that has all of it: everything is on sand there.
#[test]
fn what_a_field_covers() {
    let all = lifted::ground_cases();
    let (_, base, lift, grounds, ..) = all.into_iter().find(|c| c.0 == "sixty-degrees").unwrap();
    let made = tmds_core::blocks::change_ground(&base, &lift, (&grounds).into(), false).unwrap();
    let mesh = made.mesh();
    let surfaces = |is_it: &dyn Fn([i32; 3]) -> bool| {
        let all = mesh.triangles.iter().zip(&mesh.surfaces);
        let there = all.filter(|(t, _)| t.iter().all(|c| is_it(mesh.vertices[usize::from(*c)])));
        there.map(|(_, s)| *s).collect::<Vec<_>>()
    };
    let m = 4096;
    let slope =
        |from: i32| surfaces(&|c| c[2] >= 0 && (from * 8 * m..=(from + 1) * 8 * m).contains(&c[0]));
    // At 60 degrees it is ground, a hair steeper a wall. Loops stay loops.
    assert_eq!(slope(-2), [3, 3]);
    assert_eq!(slope(-1), [0, 0]);
    assert_eq!([slope(0), slope(1)], [[9, 9], [10, 10]]);
    let layer = |y: i32| surfaces(&|c| c[2] < 0 && c[1] == y);
    // A roof and what is below it; the underside looks down.
    assert_eq!([layer(6 * m), layer(0)], [[3, 3], [3, 3]]);
    assert_eq!(layer(-m), [6, 6]);
}

/// Only for a new case, whose file is still empty: it is never written again.
#[test]
#[ignore = "writes the files of new cases"]
fn write_new_ones() {
    let write = |name: String, made: tmds_core::blocks::Shape| {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");
        std::fs::write(format!("{folder}/{name}.hzc"), made.bytes()).expect("writes");
        println!("{name}: {} triangles", made.mesh().triangles.len());
    };
    for (name, base, lift, grounds, holes, is_on_the_ground, file) in lifted::hole_cases() {
        if file.is_empty() {
            let fields = tmds_core::blocks::Fields {
                grounds: Some(&grounds),
                holes: Some(&holes),
            };
            let made = tmds_core::blocks::change_ground(&base, &lift, fields, is_on_the_ground);
            write(format!("holes-{name}"), made.expect(name));
        }
    }
    for (name, base, lift, grounds, is_on_the_ground, file) in lifted::ground_cases() {
        if file.is_empty() {
            let grounds = (&grounds).into();
            let made = tmds_core::blocks::change_ground(&base, &lift, grounds, is_on_the_ground);
            write(format!("ground-{name}"), made.expect(name));
        }
    }
    for (name, base, lift, is_on_the_ground, file) in lifted::cases() {
        if file.is_empty() {
            let made = tmds_core::blocks::lift_ground(&base, &lift, is_on_the_ground).expect(name);
            write(format!("lifted-{name}"), made);
        }
    }
}

/// Nothing is left in a hole, at any height, and nothing is gone beside it.
#[test]
fn what_a_hole_takes() {
    let all = lifted::hole_cases();
    let (_, base, lift, _, holes, ..) = all.into_iter().find(|c| c.0 == "across").unwrap();
    let fields = tmds_core::blocks::Fields {
        grounds: None,
        holes: Some(&holes),
    };
    let area = |made: &tmds_core::blocks::Shape| {
        let mesh = made.mesh();
        let of = |t: &[u16; 3]| {
            let [a, b, c] = t.map(|c| mesh.vertices[usize::from(c)].map(i64::from));
            ((b[0] - a[0]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[0] - a[0])).abs()
        };
        // From -4 to 4 m along x nothing is there.
        let is_there = |t: &[u16; 3]| {
            let x = t.map(|c| mesh.vertices[usize::from(c)][0]);
            x.iter().any(|x| x.abs() < 4 * 4096)
        };
        (
            mesh.triangles.iter().map(of).sum::<i64>(),
            mesh.triangles.iter().filter(|t| is_there(t)).count(),
        )
    };
    let whole = area(&tmds_core::blocks::lift_ground(&base, &lift, false).unwrap());
    let made = area(&tmds_core::blocks::change_ground(&base, &lift, fields, false).unwrap());
    // 8 of its 32.32 m are gone, of everything that is seen from above.
    let long = 2 * (16 * 4096 + 660);
    assert_eq!(made.0 * long, whole.0 * (long - 8 * 4096));
    assert!(made.1 == 0 && whole.1 > 0);
}

/// Each box is there with all four walls, or gone with all of them.
#[test]
fn walls_on_the_border_of_a_hole() {
    let all = lifted::hole_cases();
    let (_, base, lift, _, holes, ..) = all.into_iter().find(|c| c.0 == "boxes-on-lines").unwrap();
    let fields = tmds_core::blocks::Fields {
        grounds: None,
        holes: Some(&holes),
    };
    let made = tmds_core::blocks::change_ground(&base, &lift, fields, false).unwrap();
    let mesh = made.mesh();
    // How long the walls of each box are, all together: they have a surface each, from 1 on.
    let area = |surface: i16| {
        let all = mesh.triangles.iter().zip(&mesh.surfaces);
        let its = all.filter(|(_, s)| **s == surface);
        let of = |t: &[u16; 3]| {
            let [a, b, c] = t.map(|c| mesh.vertices[usize::from(c)].map(|v| i64::from(v) / 4096));
            let along = |p: [i64; 3]| p[0] + p[2];
            ((along(b) - along(a)) * (c[1] - a[1]) - (along(c) - along(a)) * (b[1] - a[1])).abs()
        };
        its.map(|(t, _)| of(t)).sum::<i64>() / 2
    };
    // Four walls of 4 x 2 m around the hole; nothing of the one in it, nor of the one in the other cell.
    assert_eq!([1, 2, 3, 4, 5, 6].map(area), [32, 32, 32, 32, 0, 0]);
}
