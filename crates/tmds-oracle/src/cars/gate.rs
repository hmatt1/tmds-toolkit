//! The car oracle's input gate: what the game's readers of `config/vehicles` and `config/SkinShop` would dereference, index
//! or allocate, checked on the walk of the game's own Lua before any of them runs. Nothing here uses tmds-core, and the gate
//! decides nothing about results.
//!
//! - Tables `LuaRef::first` walks (`carParams`, `surfaceParams`, `SkinShop`): not empty (it pops what `lua_next` did not push).
//! - `carParams`: names to tables. For each of the three cars: the four vectors are tables of three numbers, `Gears` is a list of 2
//!   to 7 pairs (the game keeps six forward gears and indexes the last one), `UseSpringSteering` is a boolean if present, and
//!   everything else is a number. A **missing** number is let through: the game reads 0.
//! - `surfaceParams`: names to tables of numbers.
//! - `SkinShop`: at most 49 rows (`Progression::skins`) of four numbers and a string without a NUL.

use crate::lua::{GameGlobals, GameValue};
use crate::tracks::gate::{Entries, global, number, string, table, walked};

/// The cars' names, by environment.
pub(super) const CARS: [&str; 3] = ["stadium", "desert", "rally"];
const VECTORS: [&[u8]; 4] = [
    b"FrontWheel",
    b"RearWheel",
    b"ChassisExtentRightFront",
    b"ChassisExtentRightRear",
];

fn name<'v>(key: &'v GameValue, what: &str) -> Result<&'v [u8], String> {
    match key {
        GameValue::String(s) => Ok(s),
        other => Err(format!("{what}: key {other:?} is not a name")),
    }
}

fn get<'t>(t: &'t Entries, key: &[u8]) -> Option<&'t GameValue> {
    t.iter()
        .find(|(k, _)| matches!(k, GameValue::String(s) if s == key))
        .map(|(_, v)| v)
}

/// `carParams` and `surfaceParams`: which of the three cars there are.
pub(super) fn vehicles(g: &GameGlobals) -> Result<[bool; 3], String> {
    let mut found = [false; 3];
    for (key, entry) in walked(global(g, "carParams")?, "carParams")? {
        let car = name(key, "carParams")?;
        let what = format!("carParams.{}", String::from_utf8_lossy(car));
        let entry = table(g, entry, &what)?;
        let Some(e) = CARS
            .iter()
            .position(|c| car.eq_ignore_ascii_case(c.as_bytes()))
        else {
            continue;
        };
        one_car(g, entry, &what)?;
        found[e] = true;
    }
    for (key, entry) in walked(global(g, "surfaceParams")?, "surfaceParams")? {
        let what = format!(
            "surfaceParams.{}",
            String::from_utf8_lossy(name(key, "surfaceParams")?)
        );
        for (k, v) in table(g, entry, &what)? {
            name(k, &what)?;
            if !matches!(v, GameValue::Number(_)) {
                return Err(format!("{what}: {k:?} is {v:?}, not a number"));
            }
        }
    }
    Ok(found)
}

fn one_car(g: &GameGlobals, entry: &Entries, what: &str) -> Result<(), String> {
    for key in VECTORS {
        let at = format!("{what}.{}", String::from_utf8_lossy(key));
        let v = table(g, get(entry, key).unwrap_or(&GameValue::Nil), &at)?;
        for i in 1..=3 {
            number(v, i, &at)?;
        }
    }
    let at = format!("{what}.Gears");
    let gears = table(g, get(entry, b"Gears").unwrap_or(&GameValue::Nil), &at)?;
    // luaL_getn would believe a field "n", so there may be nothing but the list.
    if !(2..=7).contains(&gears.len()) {
        return Err(format!("{at}: {} entries", gears.len()));
    }
    for i in 1..=gears.len() as i32 {
        let pair = gears
            .iter()
            .find(|(k, _)| *k == GameValue::Number(i << 12))
            .ok_or_else(|| format!("{at}: no [{i}]"))?;
        let pair = table(g, &pair.1, &at)?;
        number(pair, 1, &at)?;
        number(pair, 2, &at)?;
    }
    for (key, v) in entry {
        let key = name(key, what)?;
        let ok = match key {
            b"UseSpringSteering" => matches!(v, GameValue::Boolean(_)),
            b"Gears" => true,
            k if VECTORS.contains(&k) => true,
            _ => matches!(v, GameValue::Number(_)),
        };
        if !ok {
            return Err(format!("{what}.{}: {v:?}", String::from_utf8_lossy(key)));
        }
    }
    Ok(())
}

/// `SkinShop`: its number of rows.
pub(super) fn skin_shop(g: &GameGlobals) -> Result<usize, String> {
    let rows = walked(global(g, "SkinShop")?, "SkinShop")?;
    if rows.len() > 49 {
        return Err(format!(
            "SkinShop: {} rows, the game has room for 49",
            rows.len()
        ));
    }
    for (i, (_, row)) in rows.iter().enumerate() {
        let what = format!("SkinShop row {i}");
        let row = table(g, row, &what)?;
        for k in 1..=4 {
            number(row, k, &what)?;
        }
        if string(row, 5, &what)?.contains(&0) {
            return Err(format!("{what}: a NUL in the name"));
        }
    }
    Ok(rows.len())
}

/// Where each whole record of a ghost file ends, counted from the first one, up to its declared size and its own end: by the
/// lengths `readFrame` takes from each flag byte. `Err` if the header fails the track oracle's gate or is not version 4.
pub(crate) fn ghost_records(file: &[u8]) -> Result<Vec<usize>, String> {
    crate::tracks::gate::ghost(file)?;
    let word = |i: usize| {
        file.get(4 * i..4 * i + 4)
            .and_then(|b| b.try_into().ok())
            .map(u32::from_le_bytes)
            .ok_or_else(|| "short header".to_owned())
    };
    if word(0)? != 4 {
        return Err("not version 4".into());
    }
    // In range: the gate has checked the product against the file's length.
    let start = 20 + 4 * (word(3)? as usize) * (word(4)? as usize);
    let stream = file.get(start..).unwrap_or_default();
    let stream = &stream[..stream.len().min(word(2)? as usize)];
    let (mut at, mut ends) = (0, Vec::new());
    while let Some(&f) = stream.get(at) {
        let has = |bit: u8, n: usize| if f & bit != 0 { n } else { 0 };
        let position = match f & 0x38 {
            0 => 0,
            p if p & 0x08 != 0 => 4,
            p if p & 0x10 != 0 => 6,
            _ => 12,
        };
        at += 1 + has(1, 6) + has(2, 6) + position + has(0x40, 1) + has(4, 1) + has(0x80, 4);
        if at > stream.len() {
            break;
        }
        ends.push(at);
    }
    Ok(ends)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_are_counted_while_whole() {
        let file = |size: u32, stream: &[u8]| {
            let mut b: Vec<u8> = [4, 0, size, 1, 1, 7]
                .iter()
                .flat_map(|v: &u32| v.to_le_bytes())
                .collect();
            b.extend(stream);
            b
        };
        // 0x08: 5 bytes; 0x00: 1; 0xFF: 1 + 6 + 6 + 4 + 1 + 1 + 4 = 23.
        let mut stream = vec![8, 0, 0, 0, 0, 0, 0xFF];
        stream.extend([0; 22]);
        assert_eq!(ghost_records(&file(29, &stream)), Ok(vec![5, 6, 29]));
        assert_eq!(
            ghost_records(&file(1000, &stream)),
            Ok(vec![5, 6, 29]),
            "a short file"
        );
        assert_eq!(
            ghost_records(&file(28, &stream)),
            Ok(vec![5, 6]),
            "cut by the size"
        );
        assert_eq!(
            ghost_records(&file(29, &stream[..28])),
            Ok(vec![5, 6]),
            "cut by the file"
        );
        assert_eq!(ghost_records(&file(4, &stream)), Ok(vec![]));
        assert!(ghost_records(&[3, 0, 0, 0]).is_err(), "another version");
        assert!(ghost_records(&file(29, &stream)[..20]).is_err(), "no times");
    }
}
