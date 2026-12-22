//! Material value strings (`CollisionMesh::parseMaterialValues`, spec `docs/formats/hzc.md` §6.1).

/// A `float(name)=value` property: the value as the game computes it, `atof(value) · 4096.0 + 0.5` truncated
/// toward zero to an fx32.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FloatProperty {
    /// The property name after `NameId` normalization (see [`normalize_name`]).
    pub name: Vec<u8>,
    /// The value text (the last assignment's).
    pub text: Vec<u8>,
    /// The fx32 the game stores ([`atof_fx32`]), or `None` when the game's conversion is undefined (an infinite or
    /// NaN value, or a result outside `s32`) or the value is a hexadecimal float whose significand needs more than
    /// 53 bits ([`StrtodValue::Unmodelled`]).
    pub fx: Option<i32>,
}

/// A `bool(name)=value` property: TRUE exactly when the value text is `true`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoolProperty {
    /// Normalized name.
    pub name: Vec<u8>,
    /// The value.
    pub value: bool,
}

/// A `string(name)=value` property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringProperty {
    /// Normalized name.
    pub name: Vec<u8>,
    /// The value bytes.
    pub value: Vec<u8>,
}

/// Why parsing stopped early (each is undefined behaviour in the game, spec §6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Malformed {
    /// No `(` after the cursor at this byte offset.
    NoOpenParen { at: usize },
    /// No `)` after the `(` at this byte offset.
    NoCloseParen { open: usize },
    /// The `)` at this offset is the string's last byte: the value would start past the end.
    CloseParenLast { close: usize },
}

impl std::fmt::Display for Malformed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoOpenParen { at } => write!(f, "no '(' after offset {at}"),
            Self::NoCloseParen { open } => write!(f, "no ')' after the '(' at offset {open}"),
            Self::CloseParenLast { close } => {
                write!(f, "the ')' at offset {close} is the last byte")
            }
        }
    }
}

/// The typed lists one value string yields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MaterialProperties {
    /// `float` properties, in order of first appearance (a repeated name keeps its place, last value wins).
    pub floats: Vec<FloatProperty>,
    /// `bool` properties.
    pub bools: Vec<BoolProperty>,
    /// `string` properties.
    pub strings: Vec<StringProperty>,
    /// Items of any other type, ignored by the game: their type texts in order.
    pub ignored: Vec<Vec<u8>>,
    /// Set when parsing stopped at a malformed item; the items before it are kept.
    pub malformed: Option<Malformed>,
}

impl MaterialProperties {
    /// Whether the string held no item at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.floats.is_empty()
            && self.bools.is_empty()
            && self.strings.is_empty()
            && self.ignored.is_empty()
            && self.malformed.is_none()
    }
}

/// `NameTable::normalize` with the only options the game sets: `A`–`Z` lower-cased, `/` and `\` become `\`.
#[must_use]
pub fn normalize_name(name: &[u8]) -> Vec<u8> {
    name.iter()
        .map(|&c| match c {
            b'A'..=b'Z' => c + 0x20,
            b'/' => b'\\',
            _ => c,
        })
        .collect()
}

/// The bytes up to the first NUL (what `c_str()` gives).
#[must_use]
pub fn c_str(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    bytes.get(..end).unwrap_or(bytes)
}

fn find(s: &[u8], from: usize, c: u8) -> Option<usize> {
    s.get(from..)?
        .iter()
        .position(|&b| b == c)
        .map(|p| from + p)
}

fn sub(s: &[u8], a: usize, b: usize) -> Vec<u8> {
    s.get(a..b).map(<[u8]>::to_vec).unwrap_or_default()
}

/// Parses a value string exactly as `parseMaterialValues` does (on the bytes before the first NUL). Never fails:
/// a malformed item stops the parse and is reported in [`MaterialProperties::malformed`].
#[must_use]
pub fn parse_material_values(values: &[u8]) -> MaterialProperties {
    let s = c_str(values);
    let mut out = MaterialProperties::default();
    let mut cursor = 0usize;
    while cursor < s.len() {
        let Some(open) = find(s, cursor, b'(') else {
            out.malformed = Some(Malformed::NoOpenParen { at: cursor });
            break;
        };
        let ty = sub(s, cursor, open);
        let Some(close) = find(s, open + 1, b')') else {
            out.malformed = Some(Malformed::NoCloseParen { open });
            break;
        };
        let name = sub(s, open + 1, close);
        // The value starts two bytes after ')'; with ')' last that is past the NUL.
        let value_start = close + 2;
        if value_start > s.len() {
            out.malformed = Some(Malformed::CloseParenLast { close });
            break;
        }
        let value_end = find(s, value_start, b',').unwrap_or(s.len());
        let value = sub(s, value_start, value_end);
        cursor = if value_end < s.len() {
            value_end + 1
        } else {
            value_end
        };
        let key = normalize_name(&name);
        match ty.as_slice() {
            b"float" => {
                let fx = atof_fx32(&value);
                match out.floats.iter_mut().find(|p| p.name == key) {
                    Some(p) => {
                        p.text = value;
                        p.fx = fx;
                    }
                    None => out.floats.push(FloatProperty {
                        name: key,
                        text: value,
                        fx,
                    }),
                }
            }
            b"bool" => {
                let v = value == b"true";
                match out.bools.iter_mut().find(|p| p.name == key) {
                    Some(p) => p.value = v,
                    None => out.bools.push(BoolProperty {
                        name: key,
                        value: v,
                    }),
                }
            }
            b"string" => match out.strings.iter_mut().find(|p| p.name == key) {
                Some(p) => p.value = value,
                None => out.strings.push(StringProperty { name: key, value }),
            },
            _ => out.ignored.push(ty),
        }
    }
    out
}

/// What C99 `strtod` (and so `atof`, which the game's `atof` forwards to `strtod`) makes of the longest valid
/// prefix of a string.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StrtodValue {
    /// A finite value (no valid prefix at all gives 0.0, as C does).
    Finite(f64),
    /// `inf` / `infinity`, any case, with its sign; also a finite spelling whose value overflows `double` (C
    /// returns `±HUGE_VAL`, which is infinity).
    Infinite { negative: bool },
    /// `nan` or `nan(n-char-sequence)`, any case.
    Nan,
    /// A hexadecimal significand with more than 53 significant bits: C rounds it once to `double`, which this
    /// decoder does not model (converting it would round twice when the result is subnormal).
    Unmodelled,
}

/// The C99 `strtod` prefix rules (C99 7.20.1.3): leading white space (`isspace`: space, `\t`, `\n`, `\v`, `\f`,
/// `\r`), an optional sign, then the longest of
/// - `inf` or `infinity` (case-insensitive),
/// - `nan`, optionally followed by `(` [A-Za-z0-9_]* `)` (case-insensitive),
/// - `0x`/`0X` and a non-empty hex digit sequence with an optional `.`, then an optional binary exponent
///   `p`/`P` [sign] digits (taken only when digits follow); `0x` with no hex digit after it (nor `.` + hex digit)
///   is just the `0`,
/// - a decimal digit sequence with an optional `.` (at least one digit), then an optional exponent `e`/`E` [sign]
///   digits (taken only when digits follow);
///
/// and 0.0 when none matches (`none`, `no`, `invalid`, `ice`, `.`, the empty string). Decimal values are correctly
/// rounded; hexadecimal significands of at most 53 significant bits are converted exactly and rounded once (wider
/// ones are [`StrtodValue::Unmodelled`]). A value that overflows `double` is [`StrtodValue::Infinite`].
#[must_use]
pub fn c_strtod(text: &[u8]) -> StrtodValue {
    let at = |i: usize| text.get(i).copied().unwrap_or(0);
    let lower_is = |i: usize, word: &[u8]| {
        word.iter()
            .enumerate()
            .all(|(k, &w)| at(i + k).to_ascii_lowercase() == w)
    };
    let mut i = 0;
    while matches!(at(i), b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r') {
        i += 1;
    }
    let negative = at(i) == b'-';
    if matches!(at(i), b'+' | b'-') {
        i += 1;
    }
    let sign = if negative { -1.0 } else { 1.0 };
    if lower_is(i, b"inf") {
        return StrtodValue::Infinite { negative };
    }
    if lower_is(i, b"nan") {
        return StrtodValue::Nan;
    }
    // Saturating decimal exponent digits (beyond ±1e6 every value has under- or overflowed anyway).
    let exponent = |j: &mut usize| -> Option<i64> {
        let mut k = *j + 1;
        let neg = at(k) == b'-';
        if matches!(at(k), b'+' | b'-') {
            k += 1;
        }
        if !at(k).is_ascii_digit() {
            return None;
        }
        let mut e: i64 = 0;
        while at(k).is_ascii_digit() {
            e = (e * 10 + i64::from(at(k) - b'0')).min(1_000_000);
            k += 1;
        }
        *j = k;
        Some(if neg { -e } else { e })
    };
    let hex = |c: u8| char::from(c).to_digit(16);
    if at(i) == b'0'
        && matches!(at(i + 1), b'x' | b'X')
        && (hex(at(i + 2)).is_some() || (at(i + 2) == b'.' && hex(at(i + 3)).is_some()))
    {
        let mut j = i + 2;
        let mut mantissa: u64 = 0;
        let mut exp2: i64 = 0;
        let mut seen_point = false;
        loop {
            let c = at(j);
            if c == b'.' && !seen_point {
                seen_point = true;
            } else if let Some(d) = hex(c) {
                // Below 2^53 before the step, so below 2^57 after it: no overflow; at 2^53 or more the
                // significand no longer converts to `double` exactly.
                mantissa = mantissa * 16 + u64::from(d);
                if mantissa >= 1u64 << 53 {
                    return StrtodValue::Unmodelled;
                }
                if seen_point {
                    exp2 -= 4;
                }
            } else {
                break;
            }
            j += 1;
        }
        if matches!(at(j), b'p' | b'P')
            && let Some(e) = exponent(&mut j)
        {
            exp2 += e;
        }
        if mantissa == 0 {
            return StrtodValue::Finite(sign * 0.0);
        }
        // 1 ≤ m < 2^53, so `m` is exact. For e ≥ −1000 the one multiply by the exact 2^e is the only rounding
        // (overflow gives infinity, as C's HUGE_VAL). Below that, m · 2^−1000 is still exact and normal, and the
        // multiply by the exact 2^(e+1000) rounds once; when that power is below 2^−1074 the true value is under
        // 2^−2021 and rounds to 0 either way. Exponents are clamped first (beyond ±2200 nothing changes).
        let m = mantissa as f64;
        let e = i32::try_from(exp2.clamp(-2200, 2200)).unwrap_or(0);
        let v = if e < -1000 {
            m * pow2(-1000) * pow2(e + 1000)
        } else {
            m * pow2(e)
        };
        return finite_or_infinite(sign * v, negative);
    }
    // Decimal.
    let start = i;
    while at(i).is_ascii_digit() {
        i += 1;
    }
    let int = text.get(start..i).unwrap_or(&[]);
    let mut frac: &[u8] = &[];
    if at(i) == b'.' {
        let fs = i + 1;
        let mut j = fs;
        while at(j).is_ascii_digit() {
            j += 1;
        }
        frac = text.get(fs..j).unwrap_or(&[]);
        if !int.is_empty() || !frac.is_empty() {
            i = j;
        }
    }
    if int.is_empty() && frac.is_empty() {
        return StrtodValue::Finite(0.0);
    }
    let mut e10 = 0i64;
    if matches!(at(i), b'e' | b'E')
        && let Some(e) = exponent(&mut i)
    {
        e10 = e;
    }
    let digits =
        |d: &[u8]| String::from_utf8_lossy(if d.is_empty() { b"0" } else { d }).into_owned();
    let s = format!("{}.{}e{e10}", digits(int), digits(frac));
    finite_or_infinite(sign * s.parse::<f64>().unwrap_or(0.0), negative)
}

/// 2^k exactly as a `double`: built from its bits (normal for −1022..=1023, subnormal for −1074..−1022), 0 below,
/// infinity above.
fn pow2(k: i32) -> f64 {
    if k > 1023 {
        f64::INFINITY
    } else if k >= -1022 {
        // Biased exponent 1..=2046, zero fraction.
        f64::from_bits(u64::try_from(k + 1023).unwrap_or(0) << 52)
    } else if k >= -1074 {
        // Only fraction bit k + 1074 (0..=51) set.
        f64::from_bits(1u64 << u32::try_from(k + 1074).unwrap_or(0))
    } else {
        0.0
    }
}

/// A converted value: overflow to ±infinity is C's `±HUGE_VAL`, reported as [`StrtodValue::Infinite`].
fn finite_or_infinite(v: f64, negative: bool) -> StrtodValue {
    if v.is_finite() {
        StrtodValue::Finite(v)
    } else {
        StrtodValue::Infinite { negative }
    }
}

/// `(fx32)(atof(text) · 4096.0 + 0.5)` (`parseMaterialValues`), with `atof` as [`c_strtod`]. `None` when C leaves
/// the result undefined (infinite, NaN or outside `s32` after the formula) and for [`StrtodValue::Unmodelled`]
/// input.
#[must_use]
pub fn atof_fx32(text: &[u8]) -> Option<i32> {
    let StrtodValue::Finite(x) = c_strtod(text) else {
        return None;
    };
    let v = x * 4096.0 + 0.5;
    // C converts by truncation toward zero; outside s32 the conversion is undefined.
    if v.is_finite() && v > -2_147_483_649.0 && v < 2_147_483_648.0 {
        Some(v as i32)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grammar_as_the_game_reads_it() {
        let p = parse_material_values(b"float(Grip)=1.5,bool(x)=true,string(s)=abc,bool(y)=TRUE");
        assert_eq!(p.malformed, None);
        assert_eq!(p.floats.len(), 1);
        assert_eq!(p.floats[0].name, b"grip");
        assert_eq!(p.floats[0].fx, Some(6144));
        assert_eq!(
            p.bools
                .iter()
                .map(|b| (b.name.as_slice(), b.value))
                .collect::<Vec<_>>(),
            [(&b"x"[..], true), (&b"y"[..], false)]
        );
        assert_eq!(p.strings[0].value, b"abc");
    }

    #[test]
    fn whitespace_type_is_ignored_and_last_wins_after_normalization() {
        let p = parse_material_values(b"float(a)=1, float(b)=2,float(A)=3");
        assert_eq!(p.ignored, [b" float".to_vec()]);
        assert_eq!(p.floats.len(), 1);
        assert_eq!(p.floats[0].fx, Some(3 * 4096));
        let p = parse_material_values(b"string(a/b)=1,string(A\\B)=2");
        assert_eq!(p.strings.len(), 1);
        assert_eq!(p.strings[0].name, b"a\\b");
        assert_eq!(p.strings[0].value, b"2");
    }

    #[test]
    fn malformed_forms_stop_the_parse() {
        let p = parse_material_values(b":tarmac ");
        assert_eq!(p.malformed, Some(Malformed::NoOpenParen { at: 0 }));
        let p = parse_material_values(b"bool(a)=true,float(x");
        assert_eq!(p.bools.len(), 1);
        assert_eq!(p.malformed, Some(Malformed::NoCloseParen { open: 18 }));
        // ')' as the last byte (spec fix 6).
        let p = parse_material_values(b"bool(a)");
        assert_eq!(p.malformed, Some(Malformed::CloseParenLast { close: 6 }));
        // One byte after ')' is fine: empty value.
        let p = parse_material_values(b"bool(a)=");
        assert_eq!(p.malformed, None);
        assert!(!p.bools[0].value);
        // The value string ends at its first NUL.
        let p = parse_material_values(b"bool(a)=true\0garbage(");
        assert_eq!(p.malformed, None);
        assert!(p.bools[0].value);
        assert!(parse_material_values(b"").is_empty());
    }

    #[test]
    fn float_formula_truncates_toward_zero() {
        assert_eq!(atof_fx32(b"1"), Some(4096));
        assert_eq!(atof_fx32(b"0.5"), Some(2048));
        // -1.0 · 4096 + 0.5 = -4095.5 → -4095 (toward zero, not round-to-nearest).
        assert_eq!(atof_fx32(b"-1"), Some(-4095));
        assert_eq!(atof_fx32(b"  2.5e1xyz"), Some(25 * 4096));
        assert_eq!(atof_fx32(b"abc"), Some(0));
        assert_eq!(atof_fx32(b"."), Some(0));
        assert_eq!(atof_fx32(b"1e"), Some(4096));
        assert_eq!(atof_fx32(b"inf"), None);
        assert_eq!(atof_fx32(b"0x10"), Some(16 * 4096));
        assert_eq!(atof_fx32(b"1e300"), None);
        assert_eq!(atof_fx32(b"524287.9"), Some(2_147_483_238));
        assert_eq!(atof_fx32(b"524288"), None);
    }

    /// D1: C's `atof` prefix rules. Only real `inf`/`infinity`/`nan` prefixes are special; words that merely start
    /// with `i`/`n` convert nothing and give 0.
    #[test]
    fn atof_follows_c99_strtod_prefixes() {
        use StrtodValue::{Finite, Infinite, Nan};
        for zero in [
            &b"none"[..],
            b"no",
            b"invalid",
            b"ice",
            b"in",
            b"na",
            b"",
            b"   ",
            b"+",
            b"-",
            b".",
            b"+.",
            b"e5",
            b"0x",
            b"0X",
            b"0xg",
            b"0x.",
            b"0x.g",
        ] {
            assert_eq!(
                atof_fx32(zero),
                Some(0),
                "{:?}",
                String::from_utf8_lossy(zero)
            );
        }
        for special in [
            &b"inf"[..],
            b"INF",
            b"-inf",
            b"infinity",
            b"INFINITY",
            b"info",
            b"nan",
            b"NaN",
            b"-nan",
            b"nan(123)",
            b"nanx",
            b" \tinf",
        ] {
            assert_eq!(
                atof_fx32(special),
                None,
                "{:?}",
                String::from_utf8_lossy(special)
            );
        }
        assert_eq!(c_strtod(b"-INFINITY"), Infinite { negative: true });
        assert_eq!(c_strtod(b"nan(ab_1)"), Nan);
        assert_eq!(c_strtod(b"invalid"), Finite(0.0));
        // Hexadecimal floats.
        assert_eq!(c_strtod(b"0x1p4"), Finite(16.0));
        assert_eq!(c_strtod(b"0X1.8P1"), Finite(3.0));
        assert_eq!(c_strtod(b"0x.8"), Finite(0.5));
        assert_eq!(c_strtod(b"-0x10"), Finite(-16.0));
        assert_eq!(c_strtod(b"0x1p"), Finite(1.0));
        assert_eq!(c_strtod(b"0x1p-2xyz"), Finite(0.25));
        assert_eq!(c_strtod(b"0x0p99999"), Finite(0.0));
        // Overflow is C's HUGE_VAL: infinite, with the sign.
        assert_eq!(c_strtod(b"0x1p99999"), Infinite { negative: false });
        assert_eq!(c_strtod(b"-0x1p2000"), Infinite { negative: true });
        assert_eq!(
            c_strtod(b"0x1p1023"),
            Finite(f64::from_bits(0x7FE0_0000_0000_0000))
        );
        assert_eq!(c_strtod(b"0x1fffffffffffffp971"), Finite(f64::MAX));
        assert_eq!(c_strtod(b"0x1p1024"), Infinite { negative: false });
        assert_eq!(c_strtod(b"0x1p-1074"), Finite(f64::from_bits(1)));
        assert_eq!(c_strtod(b"0x1p-1022"), Finite(f64::MIN_POSITIVE));
        assert_eq!(c_strtod(b"0x1p-1080"), Finite(0.0));
        // Subnormal results round once: 3 · 2^-1076 = 0.75 · 2^-1074 → 2^-1074; 2^-1075 is a tie → even (0);
        // 3 · 2^-1075 = 1.5 · 2^-1074 is a tie → even (2 · 2^-1074).
        assert_eq!(c_strtod(b"0x3p-1076"), Finite(f64::from_bits(1)));
        assert_eq!(c_strtod(b"0x1p-1075"), Finite(0.0));
        assert_eq!(c_strtod(b"0x3p-1075"), Finite(f64::from_bits(2)));
        // 53 significant bits: exact; one more is not modelled (C would round it once; converting it here would
        // round twice for a subnormal result, e.g. just above half of 2^-1074).
        assert_eq!(
            c_strtod(b"0x1fffffffffffff"),
            Finite(9_007_199_254_740_991.0)
        );
        assert_eq!(c_strtod(b"0x20000000000000"), StrtodValue::Unmodelled);
        assert_eq!(c_strtod(b"0x20000000000001p-1128"), StrtodValue::Unmodelled);
        assert_eq!(
            c_strtod(b"0x1.00000000000001p-1075"),
            StrtodValue::Unmodelled
        );
        assert_eq!(c_strtod(b"0x123456789abcdef0"), StrtodValue::Unmodelled);
        assert_eq!(c_strtod(b"0x000000000000000000001"), Finite(1.0));
        assert_eq!(atof_fx32(b"0x1p4"), Some(65536));
        // Decimal forms.
        assert_eq!(atof_fx32(b" 1.5"), Some(6144));
        assert_eq!(atof_fx32(b"\n\x0b\x0c\r1"), Some(4096));
        assert_eq!(c_strtod(b"1e3"), Finite(1000.0));
        assert_eq!(c_strtod(b"+.5"), Finite(0.5));
        assert_eq!(c_strtod(b"5."), Finite(5.0));
        assert_eq!(c_strtod(b"1e+"), Finite(1.0));
        assert_eq!(c_strtod(b"1E-2"), Finite(0.01));
        assert_eq!(c_strtod(b"1e99999999999999"), Infinite { negative: false });
        assert_eq!(c_strtod(b"1e309"), Infinite { negative: false });
        assert_eq!(c_strtod(b"-1e309"), Infinite { negative: true });
        assert_eq!(c_strtod(b"1.7976931348623157e308"), Finite(f64::MAX));
        assert_eq!(c_strtod(b"1e-99999999999999"), Finite(0.0));
        let StrtodValue::Finite(z) = c_strtod(b"-0") else {
            panic!("-0 is finite")
        };
        assert!(z == 0.0 && z.is_sign_negative());
        // -0 · 4096 + 0.5 = 0.5 → 0.
        assert_eq!(atof_fx32(b"-0"), Some(0));
        // Out of s32 after the formula: undefined in C.
        assert_eq!(atof_fx32(b"0x1p30"), None);
    }
}
