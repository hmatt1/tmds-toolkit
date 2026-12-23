//! The input gate for `config/ui`: what `loadFonts` would dereference or index, checked on the walk of the game's own Lua before
//! it runs. Nothing here uses tmds-core, and the gate decides nothing about results. The gates for the other inputs are in the
//! glue, in front of the call they guard (`docs/oracle.md`, "M7").

use crate::lua::{GameGlobals, GameValue};
use crate::tracks::gate::{Entries, global, number, string, table, walked};

/// The fonts `loadFonts` asks for by name.
const FONTS: [&str; 5] = ["font20", "font28", "font32", "font40", "font48"];

fn get<'t>(t: &'t Entries, key: &str) -> &'t GameValue {
    t.iter()
        .find(|(k, _)| matches!(k, GameValue::String(s) if s == key.as_bytes()))
        .map_or(&GameValue::Nil, |(_, v)| v)
}

/// Each font: a resource name, two numbers, a flag, and a list of 1 to 255 {character, width}. Its cells are counted in a byte
/// in which 255 means "none".
pub(super) fn fonts(g: &GameGlobals) -> Result<(), String> {
    for name in FONTS {
        let font = global(g, name)?;
        if !matches!(get(font, "resource"), GameValue::String(s) if !s.is_empty() && !s.contains(&0))
        {
            return Err(format!("{name}: no resource name"));
        }
        for key in ["height", "spaceWidth"] {
            if !matches!(get(font, key), GameValue::Number(_)) {
                return Err(format!("{name}: {key} is not a number"));
            }
        }
        if !matches!(get(font, "upperCaseOnly"), GameValue::Boolean(_)) {
            return Err(format!("{name}: upperCaseOnly is not a boolean"));
        }
        let what = format!("{name}.glyphs");
        let glyphs = walked(table(g, get(font, "glyphs"), &what)?, &what)?;
        if glyphs.len() > 255 {
            return Err(format!("{what}: {} glyphs", glyphs.len()));
        }
        for (_, glyph) in glyphs {
            let glyph = table(g, glyph, &what)?;
            if string(glyph, 1, &what)?.is_empty() {
                return Err(format!("{what}: a glyph without a character"));
            }
            number(glyph, 2, &what)?;
        }
    }
    Ok(())
}
