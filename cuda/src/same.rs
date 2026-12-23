//! The two sides' states against each other. `cpu_sim::State` and `tmds_sim_gpu::State` come from the same lines of source but are
//! two types to the compiler, so the CPU's is looked at as the GPU's. That both lie in memory alike is not promised by Rust;
//! [`check_layout`] tests it on every kind of state that is compared.

use std::fmt::Debug;

/// `a` as the other crate's twin of its type.
pub fn twin<A: Copy, B: Copy>(a: &A) -> B {
    assert_eq!(
        (size_of::<A>(), align_of::<A>()),
        (size_of::<B>(), align_of::<B>())
    );
    // SAFETY: twins, see the module's text; `check_layout` watches over it.
    unsafe { std::mem::transmute_copy(a) }
}

/// Every field has the same name and value on both sides.
pub fn check_layout<A: Copy + Debug, B: Copy + Debug>(a: &A) {
    let b: B = twin(a);
    assert_eq!(
        format!("{a:?}"),
        format!("{b:?}"),
        "the two crates lay a type out differently"
    );
}

/// Whether all fields are equal; most often all bytes are, padding included, and that is quick to see.
pub fn same<A: Copy, B: Copy + PartialEq>(cpu: &A, gpu: &B) -> bool {
    let bytes = |p: *const u8| unsafe { std::slice::from_raw_parts(p, size_of::<A>()) };
    assert_eq!(size_of::<A>(), size_of::<B>());
    bytes((cpu as *const A).cast()) == bytes((gpu as *const B).cast()) || twin::<A, B>(cpu) == *gpu
}

/// Every field with its path and value, from the `{:#?}` text, which has them all, private ones too.
fn fields(value: &impl Debug) -> Vec<(String, String)> {
    let text = format!("{value:#?}");
    let mut out = Vec::new();
    // The names on the way down, each with the number of its next unnamed child.
    let mut path: Vec<(String, usize)> = vec![(String::new(), 0)];
    for line in text.lines() {
        let line = line.trim().trim_end_matches(',');
        if line.starts_with(['}', ']', ')']) {
            path.pop();
            continue;
        }
        let (name, rest) = match line.split_once(": ") {
            Some((name, rest)) => (name.to_string(), rest),
            None => {
                let next = &mut path.last_mut().unwrap().1;
                *next += 1;
                (format!("{}", *next - 1), line)
            }
        };
        if rest.ends_with(['{', '[', '(']) {
            path.push((name, 0));
        } else {
            let mut full: Vec<&str> = path.iter().skip(2).map(|p| p.0.as_str()).collect();
            full.push(&name);
            out.push((full.join("."), rest.to_string()));
        }
    }
    out
}

/// The fields that differ: "car.lean: CPU 5, GPU 4".
pub fn differences<A: Copy + Debug, B: Copy + Debug>(cpu: &A, gpu: &B) -> String {
    let (cpu, gpu) = (fields(cpu), fields(gpu));
    if cpu.len() != gpu.len() {
        return format!(
            "not the same fields: {:?} / {:?}",
            cpu.iter()
                .find(|c| !gpu.iter().any(|g| g == *c))
                .unwrap_or(&cpu[0]),
            gpu.iter()
                .find(|g| !cpu.iter().any(|c| c == *g))
                .unwrap_or(&gpu[0])
        );
    }
    let all: Vec<String> = cpu
        .iter()
        .zip(&gpu)
        .filter(|(c, g)| c != g)
        .map(|(c, g)| format!("{}: CPU {}, GPU {}", c.0, c.1, g.1))
        .collect();
    let more = all.len().saturating_sub(4);
    let mut text = all[..all.len().min(4)].join("; ");
    if more > 0 {
        text += &format!("; and {more} more fields");
    }
    text
}
