//! The ARM interpreter and the overlay-2 extraction on code built in-test (no ROM bytes): every whitelisted form
//! works, every forbidden form is a typed error, and mutated code never panics.

mod common;

use tmds_core::arm::{self, ArmError, Function, LR_SENTINEL, MAX_STEPS, Memory, Region};
use tmds_core::pieces::code::{
    self, GET_GRID_BASE, GET_GRID_SIZE, MODEL_OFFSETS_BSS, OVERLAY2_RAM, OVERLAY2_SIZE, PREDICATES,
    RACE_SETUP_PTR, SHAPE_COUNT, SHAPE_CTORS, SHAPE_GRIDS, SINIT_TABLE_ENTRY, SINIT_TRACK_PIECE,
    VTABLE_57,
};
use tmds_core::pieces::{CodeTables, Environment, PiecesError, Role};
use tmds_core::rom::Overlay;

const BASE: u32 = 0x0200_0000;
const BX_LR: u32 = 0xE12F_FF1E;

fn mov(rd: u32, imm: u32) -> u32 {
    0xE3A0_0000 | rd << 12 | imm
}
fn str_(rd: u32, rn: u32, off: u32) -> u32 {
    0xE580_0000 | rn << 16 | rd << 12 | off
}
fn strb(rd: u32, rn: u32, off: u32) -> u32 {
    0xE5C0_0000 | rn << 16 | rd << 12 | off
}
fn ldr(rd: u32, rn: u32, off: u32) -> u32 {
    0xE590_0000 | rn << 16 | rd << 12 | off
}
fn cmp(rn: u32, imm: u32) -> u32 {
    0xE350_0000 | rn << 16 | imm
}
fn cond(c: u32, insn: u32) -> u32 {
    (insn & 0x0FFF_FFFF) | c << 28
}
const EQ: u32 = 0x0;
const NE: u32 = 0x1;

fn bytes_of(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn run_with(
    words: &[u32],
    args: &[u32],
    sp: Option<u32>,
    mem: &mut Memory,
) -> Result<arm::Return, ArmError> {
    let b = bytes_of(words);
    let f = Function::new(&b, BASE, BASE, u32::try_from(b.len()).unwrap())?;
    arm::call(&f, args, sp, mem)
}

fn run(words: &[u32], args: &[u32]) -> Result<arm::Return, ArmError> {
    run_with(words, args, None, &mut Memory::new())
}

fn unsupported(words: &[u32]) {
    let r = run(words, &[0, 0, 0, 0]);
    assert!(
        matches!(r, Err(ArmError::Unsupported { .. })),
        "{words:08x?}: {r:?}"
    );
}

#[test]
fn whitelisted_forms_run() {
    let mut mem = Memory::new();
    mem.add(Region::writable("obj", 0x0300_0000, 8, 0xA5))
        .unwrap();
    mem.add(Region::writable("stack", 0x0300_1000, 0x40, 0xA5))
        .unwrap();
    let code = [
        0xE92D_4010,   // push {r4, lr}
        0xE59F_4018,   // ldr r4, [pc, #0x18] -> literal
        mov(1, 0x7F),  // mov r1, #0x7F
        0xE261_2000,   // rsb r2, r1, #0  -> -0x7F
        str_(2, 4, 0), // str r2, [r4]
        0xE281_1001,   // add r1, r1, #1
        strb(1, 4, 4), // strb r1, [r4, #4]
        0xE8BD_8010,   // pop {r4, pc}
        0xE1A0_0000,   // (padding: never executed)
        0x0300_0000,   // literal
    ];
    let ret = run_with(&code, &[], Some(0x0300_1040), &mut mem).unwrap();
    assert!(ret.steps < 10);
    let obj = mem.region("obj").unwrap();
    assert_eq!(&obj.data()[..5], &[0x81, 0xFF, 0xFF, 0xFF, 0x80]);
    assert_eq!(obj.unwritten(), 3);
}

#[test]
fn forbidden_encodings_are_rejected() {
    // cond 0xF and conditions outside AL/EQ/NE/LS/GE/LT/GT.
    for c in [0x2u32, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0xD, 0xF] {
        let r = run(&[cmp(0, 0), cond(c, mov(0, 1)), BX_LR], &[0]);
        assert!(
            matches!(r, Err(ArmError::BadCondition { cond: x, .. }) if x == c),
            "cond {c:#x}: {r:?}"
        );
    }
    unsupported(&[0xE490_0000, BX_LR]); // ldr r0, [r0], #0 (P = 0)
    unsupported(&[0xE5B0_0004, BX_LR]); // ldr r0, [r0, #4]! (W = 1)
    unsupported(&[0xE790_0001, BX_LR]); // ldr r0, [r0, r1] (I = 1)
    unsupported(&[0xE780_1002, BX_LR]); // str r1, [r0, r2]
    unsupported(&[0xE5D0_0000, BX_LR]); // ldrb
    unsupported(&[0xE3B0_0001, BX_LR]); // movs
    unsupported(&[0xE290_0001, BX_LR]); // adds
    unsupported(&[0xE250_0001, BX_LR]); // subs
    unsupported(&[0xE270_0001, BX_LR]); // rsbs
    unsupported(&[0xEB00_0000, BX_LR]); // bl
    unsupported(&[0xE12F_FF10]); // bx r0
    unsupported(&[0xE12F_FF3E]); // blx lr
    unsupported(&[0xE000_0190, BX_LR]); // mul
    unsupported(&[0xE080_0001, BX_LR]); // add r0, r0, r1
    unsupported(&[0xE08F_F180, BX_LR]); // add pc, pc, r0, lsl #3
    unsupported(&[0xE08F_F110, BX_LR]); // add pc, pc, r0, lsl r1
    unsupported(&[0xE3A0_F000]); // mov pc, #0
    unsupported(&[0xE28F_0004, BX_LR]); // add r0, pc, #4 (adr)
    unsupported(&[0xE1A0_0001, BX_LR]); // mov r0, r1
    unsupported(&[0xE150_0001, BX_LR]); // cmp r0, r1
    unsupported(&[0xE371_0001, BX_LR]); // cmn
    unsupported(&[0xE310_0001, BX_LR]); // tst
    unsupported(&[0xE200_0001, BX_LR]); // and
    unsupported(&[0xE10F_0000, BX_LR]); // mrs
    unsupported(&[0xE92D_8000, BX_LR]); // push {pc}
    unsupported(&[0xE8BD_0010, BX_LR]); // pop {r4} (no pc)
    unsupported(&[0xE8B0_8010, BX_LR]); // ldmia r0!, {r4, pc}
    unsupported(&[0xE89D_8010, BX_LR]); // ldmia sp, {r4, pc} (no writeback)
    unsupported(&[0xE92D_2010, BX_LR]); // push {r4, sp}
    unsupported(&[0xEF00_0000]); // swi
    unsupported(&[0xEE00_0000]); // coprocessor
    unsupported(&[0xE59F_F000, BX_LR]); // ldr pc, [pc]
    unsupported(&[0xE590_D000, BX_LR]); // ldr sp, [r0]
    unsupported(&[0xE58F_0000, BX_LR]); // str r0, [pc]
    unsupported(&[0xE3A0_D000, BX_LR]); // mov sp, #0
    unsupported(&[0xE3A1_0000, BX_LR]); // mov r0, #0 with Rn field set
    unsupported(&[0xE351_1000, BX_LR]); // cmp r1, #0 with Rd field set
}

#[test]
fn run_time_invariants_are_enforced() {
    // Conditional before CMP.
    assert!(matches!(
        run(&[cond(EQ, mov(0, 1)), BX_LR], &[0]),
        Err(ArmError::FlagsUndefined { .. })
    ));
    // Return anywhere but the sentinel.
    assert!(matches!(
        run(&[mov(14, 0), BX_LR], &[]),
        Err(ArmError::BadReturn { target: 0, .. })
    ));
    // Callee-saved register not restored.
    assert!(matches!(
        run(&[mov(4, 1), BX_LR], &[]),
        Err(ArmError::CalleeSavedClobbered { reg: 4, .. })
    ));
    // Caller values may not be computed with.
    assert!(matches!(
        run(&[0xE285_0001, BX_LR], &[]),
        Err(ArmError::UndefinedRegister { reg: 5, .. })
    ));
    // Unset argument register.
    assert!(matches!(
        run(&[0xE281_0001, BX_LR], &[7]),
        Err(ArmError::UndefinedRegister { reg: 1, .. })
    ));
    // SP without a stack.
    assert!(matches!(
        run(&[0xE92D_4000, BX_LR], &[]),
        Err(ArmError::UndefinedRegister { reg: 13, .. })
    ));
    // SP not restored.
    let mut mem = Memory::new();
    mem.add(Region::writable("stack", 0x0300_0000, 0x40, 0))
        .unwrap();
    assert!(matches!(
        run_with(&[0xE24D_D004, BX_LR], &[], Some(0x0300_0040), &mut mem),
        Err(ArmError::StackImbalance { .. })
    ));
    // Pop of a slot never pushed.
    assert!(matches!(
        run_with(
            &[0xE24D_D004, 0xE8BD_8000],
            &[],
            Some(0x0300_0040),
            &mut mem
        ),
        Err(ArmError::UnwrittenRead { .. })
    ));
    // Literal outside the function.
    assert!(matches!(
        run(&[0xE59F_0100, BX_LR], &[]),
        Err(ArmError::LiteralOutOfRange { .. })
    ));
    // Access outside every region; stores to read-only regions; misaligned access; unwritten reads.
    let mut mem = Memory::new();
    mem.add(Region::read_only("ro", 0x0300_0000, vec![1, 2, 3, 4]))
        .unwrap();
    mem.add(Region::writable("rw", 0x0300_0100, 8, 0)).unwrap();
    let mut call = |code: &[u32], arg: u32| run_with(code, &[arg], None, &mut mem);
    assert!(matches!(
        call(&[ldr(0, 0, 0), BX_LR], 0x0300_0004),
        Err(ArmError::BadAccess { write: false, .. })
    ));
    assert!(matches!(
        call(&[str_(0, 0, 0), BX_LR], 0x0300_0000),
        Err(ArmError::BadAccess { write: true, .. })
    ));
    assert!(matches!(
        call(&[str_(0, 0, 2), BX_LR], 0x0300_0100),
        Err(ArmError::Misaligned { .. })
    ));
    assert!(matches!(
        call(&[ldr(0, 0, 4), BX_LR], 0x0300_0100),
        Err(ArmError::UnwrittenRead { .. })
    ));
    assert_eq!(
        call(&[ldr(0, 0, 0), BX_LR], 0x0300_0000).unwrap().r0(),
        Some(0x0403_0201)
    );
    // Running off the end, branching out, looping forever.
    assert!(matches!(
        run(&[mov(0, 1)], &[]),
        Err(ArmError::PcOutOfRange { .. })
    ));
    assert!(matches!(
        run(&[0xEA00_0010], &[]),
        Err(ArmError::PcOutOfRange { .. })
    ));
    assert!(matches!(
        run(&[0xEAFF_FFFE], &[]),
        Err(ArmError::StepLimit { limit: MAX_STEPS })
    ));
    // Jump table out of the function.
    assert!(matches!(
        run(&[cmp(0, 0xFF), cond(0x9, 0xE08F_F100), BX_LR], &[0x40]),
        Err(ArmError::PcOutOfRange { .. })
    ));
    // A function must lie inside its image, word-aligned.
    let b = bytes_of(&[BX_LR]);
    assert!(Function::new(&b, BASE, BASE, 8).is_err());
    assert!(Function::new(&b, BASE, BASE + 2, 4).is_err());
    assert!(Function::new(&b, BASE + 4, BASE, 4).is_err());
    assert!(Function::new(&b, BASE, BASE, 0).is_err());
    // Regions may not overlap or wrap.
    let mut mem = Memory::new();
    mem.add(Region::writable("a", 0x100, 0x10, 0)).unwrap();
    assert!(matches!(
        mem.add(Region::writable("b", 0x10C, 4, 0)),
        Err(ArmError::RegionOverlap { .. })
    ));
    assert!(matches!(
        mem.add(Region::writable("c", 0xFFFF_FFFC, 8, 0)),
        Err(ArmError::RegionOverlap { .. })
    ));
    assert_eq!(LR_SENTINEL % 4, 0);
}

const STACK: u32 = 0x0300_0000;
const STACK_TOP: u32 = STACK + 0x40;

fn run_on_stack(code: &[u32], args: &[u32]) -> Result<arm::Return, ArmError> {
    let mut mem = Memory::new();
    mem.add(Region::writable("stack", STACK, 0x40, 0xA5))
        .unwrap();
    run_with(code, args, Some(STACK_TOP), &mut mem)
}

/// P1 regression: a pop restores what memory holds, not what the push recorded.
#[test]
fn pop_reflects_stores_over_pushed_slots() {
    const PUSH_R4_LR: u32 = 0xE92D_4010;
    const POP_R4_PC: u32 = 0xE8BD_8010;
    const PUSH_R0_LR: u32 = 0xE92D_4001;
    const POP_R0_PC: u32 = 0xE8BD_8001;
    const SP: u32 = 13;
    // Untouched slots: the caller's r4 comes back as the caller's value.
    assert!(run_on_stack(&[PUSH_R4_LR, POP_R4_PC], &[]).is_ok());
    // A word store over the pushed r4: the pop loads 5 into r4, which fails the callee-saved check.
    let r = run_on_stack(&[PUSH_R4_LR, mov(1, 5), str_(1, SP, 0), POP_R4_PC], &[]);
    assert!(
        matches!(r, Err(ArmError::CalleeSavedClobbered { reg: 4, .. })),
        "{r:?}"
    );
    // A byte store over part of the pushed r4 also clobbers it.
    let r = run_on_stack(&[PUSH_R4_LR, mov(1, 0x7F), strb(1, SP, 1), POP_R4_PC], &[]);
    assert!(
        matches!(r, Err(ArmError::CalleeSavedClobbered { reg: 4, .. })),
        "{r:?}"
    );
    // For r0 the popped value is the stored one, word or byte.
    let ret = run_on_stack(&[PUSH_R0_LR, mov(1, 9), str_(1, SP, 0), POP_R0_PC], &[3]).unwrap();
    assert_eq!(ret.r0(), Some(9));
    let ret = run_on_stack(
        &[PUSH_R0_LR, mov(1, 0x7F), strb(1, SP, 2), POP_R0_PC],
        &[0x1122_3344],
    )
    .unwrap();
    assert_eq!(ret.r0(), Some(0x117F_3344));
    // Overwriting the saved LR makes the pop return elsewhere.
    let r = run_on_stack(&[PUSH_R4_LR, mov(1, 0), str_(1, SP, 4), POP_R4_PC], &[]);
    assert!(
        matches!(r, Err(ArmError::BadReturn { target: 0, .. })),
        "{r:?}"
    );
    // A slot written, then pushed over again, is the caller's value once more.
    let code = [
        0xE24D_D008, // sub sp, sp, #8
        mov(1, 5),
        str_(1, SP, 0),
        0xE28D_D008, // add sp, sp, #8
        PUSH_R4_LR,
        POP_R4_PC,
    ];
    assert!(run_on_stack(&code, &[]).is_ok());
}

/// P2 regression: a function range may not wrap past 2^32 or contain the LR sentinel.
#[test]
fn function_ranges_must_not_wrap_or_cover_the_sentinel() {
    let base = 0xFFFF_FF00u32;
    let image = vec![0u8; 0x200];
    // Ends exactly at the sentinel: fine.
    assert!(Function::new(&image, base, base, LR_SENTINEL - base).is_ok());
    // Contains the sentinel.
    assert!(matches!(
        Function::new(&image, base, base, LR_SENTINEL - base + 4),
        Err(ArmError::FunctionCoversSentinel { .. })
    ));
    assert!(matches!(
        Function::new(&image, base, LR_SENTINEL, 4),
        Err(ArmError::FunctionCoversSentinel { .. })
    ));
    // Wraps past 2^32 (the image is long enough, so only the wrap check can catch it).
    assert!(matches!(
        Function::new(&image, base, base, 0x104),
        Err(ArmError::FunctionOutsideImage { .. })
    ));
    assert!(matches!(
        Function::new(&image, base, 0xFFFF_FFFC, 8),
        Err(ArmError::FunctionOutsideImage { .. })
    ));
    // Ends exactly at 2^32 (past the sentinel, so only the wrap check applies): `end()` would wrap to 0.
    assert!(matches!(
        Function::new(&image, base, 0xFFFF_FFF4, 12),
        Err(ArmError::FunctionOutsideImage { .. })
    ));
    let f = Function::new(&image, base, base, 0x10).unwrap();
    assert_eq!((f.start(), f.end()), (base, base + 0x10));
}

// ---- A synthetic overlay 2: every pinned function rewritten with simple, whitelisted code. ----

fn put(image: &mut [u8], addr: u32, words: &[u32]) {
    let off = usize::try_from(addr - OVERLAY2_RAM).unwrap();
    for (i, w) in words.iter().enumerate() {
        image[off + 4 * i..off + 4 * i + 4].copy_from_slice(&w.to_le_bytes());
    }
}

/// Shape N is 1 × 1 × 1 with grid byte 1, except shape 1: 2 × 1 × 1 (grid [1, 0], unk_0b 1).
fn shape_ctor(n: u32, size: [u32; 3], unk: u32) -> Vec<u32> {
    let vptr = VTABLE_57 + 12 * (57 - n) + 8;
    let (_, len) = SHAPE_CTORS[n as usize];
    let mut w = vec![
        ldr(1, 15, 0), // patched below: literal offset
        str_(1, 0, 0),
        mov(1, n),
        str_(1, 0, 4),
        mov(1, size[0]),
        strb(1, 0, 8),
        mov(1, size[1]),
        strb(1, 0, 9),
        mov(1, size[2]),
        strb(1, 0, 10),
        mov(1, unk),
        strb(1, 0, 11),
        BX_LR,
    ];
    let words = (len / 4) as usize;
    while w.len() < words - 1 {
        w.push(0);
    }
    w.push(vptr);
    // ldr r1, [pc, #off]: literal at word words-1, pc = 0 + 8.
    w[0] = ldr(1, 15, ((words as u32 - 1) * 4) - 8);
    w
}

fn predicate(role: Role, len: u32) -> Vec<u32> {
    // true for id (10 + role) in every environment; reads raceSetup->environment and requires it < 3.
    let k = 10 + role as u32;
    let mut w = vec![
        cmp(0, 0),
        cond(EQ, mov(0, 0)),
        cond(EQ, BX_LR),
        ldr(1, 0, 0),
        ldr(2, 15, 0), // patched: literal
        ldr(2, 2, 0),
        ldr(2, 2, 0x20),
        cmp(2, 3),
        cond(0xA, mov(0, 7)), // GE: return 7 (invalid)
        cond(0xA, BX_LR),
        cmp(1, k),
        cond(EQ, mov(0, 1)),
        cond(NE, mov(0, 0)),
        BX_LR,
    ];
    let words = (len / 4) as usize;
    while w.len() < words - 1 {
        w.push(0);
    }
    w.push(RACE_SETUP_PTR);
    w[4] = ldr(2, 15, (words as u32 - 1) * 4 - 4 * 4 - 8);
    w
}

fn sinit() -> Vec<u32> {
    let (lo, hi) = MODEL_OFFSETS_BSS;
    let (_, len) = SINIT_TRACK_PIECE;
    let words = (len / 4) as usize;
    let mut w = vec![0xE92D_4010, 0, mov(0, 0)]; // push {r4, lr}; ldr r4, [pc, #..]; mov r0, #0
    for k in 0..(hi - lo) / 4 {
        w.push(str_(0, 4, 4 * k));
    }
    w.push(0xE8BD_8010); // pop {r4, pc}
    while w.len() < words - 1 {
        w.push(0);
    }
    w.push(lo);
    w[1] = ldr(4, 15, (words as u32 - 1) * 4 - 4 - 8);
    w
}

fn synthetic_overlay() -> Vec<u8> {
    let mut image = vec![0u8; OVERLAY2_SIZE as usize];
    for n in 0..SHAPE_COUNT as u32 {
        let (size, unk) = if n == 1 {
            ([2, 1, 1], 1)
        } else {
            ([1, 1, 1], 0)
        };
        put(
            &mut image,
            SHAPE_CTORS[n as usize].0,
            &shape_ctor(n, size, unk),
        );
        let gg = GET_GRID_BASE + GET_GRID_SIZE * n;
        put(
            &mut image,
            gg,
            &[0xE59F_0000, BX_LR, SHAPE_GRIDS[n as usize]],
        );
        put(&mut image, VTABLE_57 + 12 * (57 - n), &[0, 0, gg]);
        let grid: &[u8] = if n == 1 { &[1, 0] } else { &[1] };
        let off = (SHAPE_GRIDS[n as usize] - OVERLAY2_RAM) as usize;
        image[off..off + grid.len()].copy_from_slice(grid);
    }
    for (role, start, len) in PREDICATES {
        put(&mut image, start, &predicate(role, len));
    }
    put(&mut image, SINIT_TRACK_PIECE.0, &sinit());
    put(&mut image, SINIT_TABLE_ENTRY, &[SINIT_TRACK_PIECE.0]);
    image
}

#[test]
fn synthetic_overlay_extracts() {
    let t = CodeTables::extract(&synthetic_overlay()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(t.shapes.len(), 58);
    assert_eq!(t.shapes[1].size, [2, 1, 1]);
    assert_eq!(
        (t.shapes[1].unk_0b, t.shapes[1].grid.clone()),
        (1, vec![1, 0])
    );
    assert!(
        t.shapes
            .iter()
            .enumerate()
            .all(|(n, s)| usize::from(s.id) == n)
    );
    for e in Environment::ALL {
        for role in Role::ALL {
            assert_eq!(
                t.roles(e).get(role).iter().copied().collect::<Vec<_>>(),
                [10 + role as u8]
            );
        }
    }
    assert_eq!(t.model_offsets.len(), 14);
    assert!(t.model_offsets.iter().all(|m| m.offsets == [[0; 3]; 4]));
}

fn expect_code_error(image: &[u8], function: &str) -> ArmError {
    match CodeTables::extract(image) {
        Err(PiecesError::Code {
            function: f,
            source,
        }) if f.starts_with(function) => source,
        other => panic!("expected a code error in {function}, got {other:?}"),
    }
}

fn expect_overlay_error(image: &[u8], needle: &str) {
    match CodeTables::extract(image) {
        Err(PiecesError::Overlay(m)) if m.contains(needle) => {}
        other => panic!("expected an overlay error with {needle:?}, got {other:?}"),
    }
}

#[test]
fn synthetic_overlay_failures_are_typed() {
    let good = synthetic_overlay();
    let ctor0 = SHAPE_CTORS[0].0;

    // A forbidden form in a constructor.
    let mut img = good.clone();
    put(&mut img, ctor0 + 4, &[0xEB00_0000]); // bl
    assert!(matches!(
        expect_code_error(&img, "TrackPieceShape0::TrackPieceShape0"),
        ArmError::Unsupported { .. }
    ));
    // A constructor that leaves unk_0b unwritten (poison remains).
    let mut img = good.clone();
    put(&mut img, ctor0 + 4 * 11, &[mov(2, 0)]);
    expect_overlay_error(&img, "unwritten");
    // unk_0b outside {0, 1}.
    let mut img = good.clone();
    put(&mut img, ctor0 + 4 * 10, &[mov(1, 2)]);
    expect_overlay_error(&img, "unk_0b");
    // Wrong id.
    let mut img = good.clone();
    put(&mut img, ctor0 + 4 * 2, &[mov(1, 9)]);
    expect_overlay_error(&img, "id 9");
    // r0 not preserved (shape 1's constructor has a spare word before its literal).
    let mut img = good.clone();
    put(&mut img, SHAPE_CTORS[1].0 + 4 * 12, &[mov(0, 0), BX_LR]);
    expect_overlay_error(&img, "r0");
    // getGrid pointing elsewhere.
    let mut img = good.clone();
    put(&mut img, GET_GRID_BASE + 8, &[SHAPE_GRIDS[1]]);
    expect_overlay_error(&img, "getGrid returns");
    // Vtable slot not getGrid.
    let mut img = good.clone();
    put(&mut img, VTABLE_57 + 12 * 57 + 8, &[GET_GRID_BASE + 12]);
    expect_overlay_error(&img, "vtable slot");
    // A predicate returning something other than 0/1 (environment index ≥ 3 never happens, so make it 7 for id 10).
    let mut img = good.clone();
    let (_, start, _) = PREDICATES[0];
    put(&mut img, start + 4 * 11, &[cond(EQ, mov(0, 7))]);
    expect_overlay_error(&img, "expected 0 or 1");
    // A predicate true for a NULL piece.
    let mut img = good.clone();
    put(&mut img, start + 4, &[cond(EQ, mov(0, 1))]);
    expect_overlay_error(&img, "true for None");
    // A predicate reading memory that is not declared (the whole RaceSetup is not there).
    let mut img = good.clone();
    put(&mut img, start + 4 * 6, &[ldr(2, 2, 0x24)]);
    assert!(matches!(
        expect_code_error(&img, "trackPieceIsStart"),
        ArmError::BadAccess { .. }
    ));
    // The initializer leaves part of the .bss unwritten, or writes past it.
    let mut img = good.clone();
    put(&mut img, SINIT_TRACK_PIECE.0 + 4 * 3, &[mov(1, 0)]);
    expect_overlay_error(&img, "unwritten");
    let mut img = good.clone();
    put(&mut img, SINIT_TRACK_PIECE.0 + 4 * 3, &[str_(0, 4, 0x2A0)]);
    assert!(matches!(
        expect_code_error(&img, "__sinit_ov002_track_piece"),
        ArmError::BadAccess { write: true, .. }
    ));
    // The static-initializer table does not point at it.
    let mut img = good.clone();
    put(&mut img, SINIT_TABLE_ENTRY, &[0]);
    expect_overlay_error(&img, "static-initializer");
    // Wrong size.
    assert!(matches!(
        CodeTables::extract(&good[..good.len() - 4]),
        Err(PiecesError::Overlay(_))
    ));
}

#[test]
fn overlay_entry_checks() {
    let ok = Overlay {
        id: 2,
        ram_address: OVERLAY2_RAM,
        ram_size: OVERLAY2_SIZE,
        bss_size: 0x540,
        sinit_start: SINIT_TABLE_ENTRY,
        sinit_end: SINIT_TABLE_ENTRY + 0x24,
        file_id: 2,
        flags: 0,
    };
    let len = OVERLAY2_SIZE as usize;
    assert!(code::check_overlay2_entry(&ok, len).is_ok());
    for bad in [
        Overlay {
            flags: 1 << 24,
            ..ok
        },
        Overlay {
            ram_address: OVERLAY2_RAM + 4,
            ..ok
        },
        Overlay {
            ram_size: OVERLAY2_SIZE + 4,
            ..ok
        },
        Overlay {
            sinit_start: SINIT_TABLE_ENTRY + 4,
            ..ok
        },
    ] {
        assert!(code::check_overlay2_entry(&bad, len).is_err(), "{bad:?}");
    }
    assert!(code::check_overlay2_entry(&ok, len - 4).is_err());
}

#[test]
fn mutated_overlays_never_panic() {
    let good = synthetic_overlay();
    // Byte ranges of the code the extraction runs.
    let mut ranges: Vec<(u32, u32)> = SHAPE_CTORS.to_vec();
    ranges.extend(PREDICATES.iter().map(|&(_, a, s)| (a, s)));
    ranges.push(SINIT_TRACK_PIECE);
    ranges.push((GET_GRID_BASE, GET_GRID_SIZE * 58));
    let mut rng = common::Rng::new(0x5EED);
    let (mut ok, mut err) = (0, 0);
    for _ in 0..300 {
        let mut img = good.clone();
        for _ in 0..1 + rng.below(4) {
            let (start, size) = ranges[rng.below(ranges.len())];
            let at = (start - OVERLAY2_RAM) as usize + rng.below(size as usize);
            img[at] = rng.next_u64() as u8;
        }
        match CodeTables::extract(&img) {
            Ok(_) => ok += 1,
            Err(_) => err += 1,
        }
    }
    assert!(err > 0, "mutations were all harmless ({ok} ok)");
}
