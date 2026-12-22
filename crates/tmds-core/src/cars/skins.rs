//! `Scripts/config/SkinShop` (`docs/formats/cars.md` §4): prices, free skins, lock bits and name keys.

use super::CarError;
use super::files::SKINS;
use crate::lua::{Evaluated, Value};
use crate::pieces::Environment;
use crate::pieces::lua_read::{Fields, key_text};

/// VFS path of the chunk.
pub const SKIN_SHOP_PATH: &str = "Scripts/config/SkinShop.luac";
/// `ShopLocks::skinLocks`: 49 bits; the last has no skin.
pub const SKIN_LOCK_BITS: usize = 49;
/// Each car's first six skins are free; the shop's preview (`item + 6`) relies on it.
pub const FREE_SKINS: u8 = 6;
/// Rows of the table: three cars with 16 skins.
const ROWS: usize = 48;

/// One row of the shop table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skin {
    pub car: Environment,
    /// 0..15: the folder under `Cars/<Car>/`.
    pub skin: u8,
    /// `skin + car · 16`: the row's position and its bit in the save's lock table.
    pub lock_bit: usize,
    /// Coppers; 0 for the free skins.
    pub price: i16,
    /// `notInShop`: free from the start, never listed in the shop, and never locked whatever its bit says.
    pub free: bool,
    /// The text key of the game's name (Latin-1 bytes; [`crate::strings::TextTable::get`]).
    pub name_key: Vec<u8>,
    /// Whether the key is only the car, "Skin" and the number, i.e. no real name. True for all 48 in the ROM, whose
    /// texts are placeholders in every language: show [`Skin::plain_name`] instead.
    pub placeholder_name: bool,
    /// `[1]`: no visible effect, purpose unknown.
    pub unknown_1: u8,
}

impl Skin {
    /// The number the game shows: from 1.
    pub fn number(&self) -> u8 {
        self.skin.saturating_add(1)
    }

    /// `Skin 7`, by [`Skin::number`].
    pub fn plain_name(&self) -> String {
        format!("Skin {}", self.number())
    }
}

/// The save's lock bits for skins. A new save has all of them set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkinLocks {
    /// By [`Skin::lock_bit`]; `true` = locked.
    pub bits: [bool; SKIN_LOCK_BITS],
}

impl Default for SkinLocks {
    fn default() -> Self {
        Self {
            bits: [true; SKIN_LOCK_BITS],
        }
    }
}

/// What a save says about a skin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkinState {
    Free,
    Bought,
    Locked,
}

/// The skin table: 48 rows in lock-bit order when read from a chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinShop {
    pub skins: Vec<Skin>,
}

impl SkinShop {
    /// Reads an evaluated `config/SkinShop` (`loadSkinShop`), rows in `lua_next` order. The game assumes that row
    /// `skin + car · 16` is that skin and that each car's first six are the free ones; a table where this does not
    /// hold is an error.
    pub fn read(ev: &Evaluated) -> Result<Self, CarError> {
        let schema = |at: String, reason: String| CarError::Schema {
            path: SKIN_SHOP_PATH.into(),
            at,
            reason,
        };
        let Some(Value::Table(t)) = ev.global(b"SkinShop") else {
            return Err(schema(
                "SkinShop".into(),
                "is missing or not a table".into(),
            ));
        };
        let mut skins = Vec::with_capacity(ROWS);
        for (i, (k, v)) in ev.entries(t).enumerate() {
            let bad = |reason: String| schema(format!("SkinShop row {i}"), reason);
            let (Some(car), Some(skin)) = (
                Environment::ALL.get(i / usize::from(SKINS)).copied(),
                u8::try_from(i % usize::from(SKINS)).ok(),
            ) else {
                return Err(CarError::Limit {
                    path: SKIN_SHOP_PATH.into(),
                    at: "SkinShop".into(),
                    what: "rows",
                    limit: ROWS,
                });
            };
            let Value::Table(row) = v else {
                return Err(bad(format!(
                    "{} is a {}, expected a table",
                    key_text(ev, k),
                    v.type_name()
                )));
            };
            let f = Fields::read(ev, row).map_err(bad)?;
            let num = |n: usize| match f.get(n) {
                Value::Number(x) => Ok(x >> 12),
                other => Err(bad(format!(
                    "[{n}] is a {}, expected a number",
                    other.type_name()
                ))),
            };
            let row_car = num(3)?;
            if i64::from(row_car) != car.index() as i64 {
                return Err(bad(format!(
                    "is for car {row_car}, but its place is skin {skin} of car {}",
                    car.index()
                )));
            }
            // The game keeps a u8.
            let free = num(4)? as u8 != 0;
            if free != (skin < FREE_SKINS) {
                return Err(bad(format!(
                    "skin {skin} is {}, against the rule that the first {FREE_SKINS} are the free ones",
                    if free { "free" } else { "for sale" }
                )));
            }
            let name_key = f.string(ev, 5).map_err(bad)?.to_vec();
            let plain = format!("{}Skin{}", car.name(), skin + 1);
            skins.push(Skin {
                car,
                skin,
                lock_bit: i,
                price: num(2)? as i16,
                free,
                placeholder_name: name_key.eq_ignore_ascii_case(plain.as_bytes()),
                name_key,
                unknown_1: num(1)? as u8,
            });
        }
        if skins.len() != ROWS {
            return Err(schema(
                "SkinShop".into(),
                format!("has {} rows, expected {ROWS}", skins.len()),
            ));
        }
        Ok(Self { skins })
    }

    /// A car's skins, in order.
    pub fn of(&self, car: Environment) -> impl Iterator<Item = &Skin> {
        self.skins.iter().filter(move |s| s.car == car)
    }

    pub fn get(&self, car: Environment, skin: u8) -> Option<&Skin> {
        self.of(car).find(|s| s.skin == skin)
    }

    /// `isSkinLocked`: never with the skins cheat or for a free skin, else the save's bit. `None` for a skin that
    /// does not exist. (The game's `SkinShopEntry::owned` is **not** the opposite: a free skin reports 0 there.)
    pub fn is_locked(
        &self,
        car: Environment,
        skin: u8,
        locks: &SkinLocks,
        skins_cheat: bool,
    ) -> Option<bool> {
        let s = self.get(car, skin)?;
        let bit = *locks.bits.get(s.lock_bit)?;
        Some(!skins_cheat && !s.free && bit)
    }

    /// Free, bought or locked, for a save (without the cheat).
    pub fn state(&self, car: Environment, skin: u8, locks: &SkinLocks) -> Option<SkinState> {
        let locked = self.is_locked(car, skin, locks, false)?;
        Some(if self.get(car, skin)?.free {
            SkinState::Free
        } else if locked {
            SkinState::Locked
        } else {
            SkinState::Bought
        })
    }
}
