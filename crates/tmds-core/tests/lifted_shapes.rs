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
    let made = tmds_core::blocks::change_ground(&base, &lift, Some(&grounds), false).unwrap();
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
    for (name, base, lift, grounds, is_on_the_ground, file) in lifted::ground_cases() {
        if file.is_empty() {
            let grounds = Some(&grounds);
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
