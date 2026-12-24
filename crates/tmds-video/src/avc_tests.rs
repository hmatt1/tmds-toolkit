//! Descriptions made up from their numbers, so that it is known what has to come out.

use super::*;

#[derive(Default)]
struct Made(Vec<bool>);

impl Made {
    fn bits(&mut self, v: u32, n: u32) -> &mut Self {
        self.0.extend((0..n).rev().map(|i| v >> i & 1 == 1));
        self
    }

    fn number(&mut self, v: u32) -> &mut Self {
        let n = (v + 1).ilog2();
        self.bits(0, n).bits(v + 1, n + 1)
    }

    /// As bytes, with a 3 after two zeros where it has to be.
    fn done(&mut self) -> Vec<u8> {
        self.bits(1, 1);
        while !self.0.len().is_multiple_of(8) {
            self.0.push(false);
        }
        let mut out: Vec<u8> = Vec::new();
        for c in self.0.chunks(8) {
            let v = c.iter().fold(0, |v, b| v << 1 | u8::from(*b));
            if v <= 3 && out.ends_with(&[0, 0]) {
                out.push(3);
            }
            out.push(v);
        }
        out
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Says {
    /// Nothing about how to show it.
    Nothing,
    /// Something, but not about colours.
    Other,
    /// Something, with these colours.
    Colours([u8; 3]),
    /// Only colours, and no to everything else.
    Only([u8; 3]),
}

/// 1920 x 1080 in some profile, with one of the three ways to order pictures.
fn sps(profile: u32, order: u32, says: Says) -> Vec<u8> {
    let mut m = Made::default();
    m.bits(0x67, 8).bits(profile, 8).bits(0, 8).bits(42, 8);
    m.number(0);
    if profile == 100 {
        m.number(1).number(0).number(0).bits(0, 2);
    }
    m.number(4).number(order);
    if order == 0 {
        m.number(5);
    } else if order == 1 {
        m.bits(0, 1).number(0).number(3);
        m.number(2).number(9).number(1);
    }
    m.number(4).bits(0, 1).number(119).number(67).bits(1, 1);
    m.bits(1, 1)
        .bits(1, 1)
        .number(0)
        .number(0)
        .number(0)
        .number(4);
    m.bits(u32::from(says != Says::Nothing), 1);
    let colours = |m: &mut Made, c: [u8; 3]| {
        m.bits(1, 1).bits(5, 3).bits(0, 1).bits(1, 1);
        for c in c {
            m.bits(c.into(), 8);
        }
    };
    match says {
        Says::Nothing => return m.done(),
        Says::Only(c) => {
            m.bits(0, 2);
            colours(&mut m, c);
            return m.bits(0, 6).done();
        }
        Says::Other | Says::Colours(_) => {}
    }
    m.bits(1, 1).bits(255, 8).bits(1, 16).bits(1, 16); // square pixels
    m.bits(1, 1).bits(0, 1);
    if let Says::Colours(c) = says {
        colours(&mut m, c);
    } else {
        m.bits(0, 1);
    }
    // No place of colours. Times: many zeros, so threes have to be put in.
    m.bits(0, 1).bits(1, 1).bits(1, 32).bits(120, 32).bits(1, 1);
    m.bits(0, 4).done()
}

fn avc(sps: &[u8]) -> Vec<u8> {
    let mut a = vec![1, 100, 0, 42, 0xff, 0xe1];
    a.extend((sps.len() as u16).to_be_bytes());
    a.extend(sps);
    a.extend([1, 0, 4, 0x68, 0xce, 0x3c, 0x30]);
    a
}

#[test]
fn only_the_colours_change() {
    for profile in [66, 77, 100] {
        for order in [0, 1, 2] {
            let of = |says| avc(&sps(profile, order, says));
            let want = of(Says::Colours(COLOURS));
            assert!(sps(profile, order, Says::Other).contains(&3), "threes");
            assert_eq!(with_colours(&of(Says::Other)), want);
            assert_eq!(with_colours(&of(Says::Colours([6, 6, 6]))), want);
            assert_eq!(with_colours(&want), want);
            assert_eq!(
                with_colours(&of(Says::Nothing)),
                of(Says::Only(COLOURS)),
                "colours are added where nothing was said"
            );
        }
    }
}

#[test]
fn what_we_do_not_know_stays() {
    let good = avc(&sps(100, 0, Says::Other));
    for n in 0..good.len() - 7 {
        assert_eq!(with_colours(&good[..n]), good[..n]);
    }
    let mut seed = 1_u32;
    for _ in 0..20_000 {
        let mut bad = good.clone();
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let at = seed as usize % bad.len();
        bad[at] = (seed >> 24) as u8;
        // No panic.
        let _ = with_colours(&bad);
    }
}

#[test]
fn descriptions_are_taken_out_of_pictures() {
    // The first byte says what a part is: 9 a mark, 7 and 8 descriptions, 5 and 1 pictures. Its upper bits are something else.
    let part = |kind: u8, n: usize| {
        let mut p = (n as u32 + 1).to_be_bytes().to_vec();
        p.push(kind);
        p.extend(vec![kind; n]);
        p
    };
    let whole = [part(9, 1), part(0x67, 20), part(0x68, 4), part(0x65, 300)].concat();
    let want = [part(9, 1), part(0x65, 300)].concat();
    assert_eq!(only_picture(whole.clone()), want);
    assert_eq!(only_picture(want.clone()), want);
    // One that is not like that stays.
    for n in 1..whole.len() {
        let cut = whole[..n].to_vec();
        let ends = [6, 6 + 25, 6 + 25 + 9].contains(&n);
        assert!(ends || only_picture(cut.clone()) == cut, "{n}");
    }
}
