//! **The files of lifted blocks never change** (`lifted/mod.rs`). The same runs in WebAssembly: `examples/lifted_shapes.rs`.

mod lifted;

#[test]
fn rule_1_never_changes() {
    lifted::check();
}

/// Only for a new case, whose file is still empty: it is never written again.
#[test]
#[ignore = "writes the files of new cases"]
fn write_new_ones() {
    for (name, base, lift, is_on_the_ground, file) in lifted::cases() {
        if file.is_empty() {
            let made = tmds_core::blocks::lift_ground(&base, &lift, is_on_the_ground).expect(name);
            let path = format!(
                "{}/tests/data/lifted-{name}.hzc",
                env!("CARGO_MANIFEST_DIR")
            );
            std::fs::write(path, made.bytes()).expect("writes");
            println!("{name}: {} triangles", made.mesh().triangles.len());
        }
    }
}
