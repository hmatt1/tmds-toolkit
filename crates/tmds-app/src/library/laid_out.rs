//! A drive on a solution of a puzzle has the layout in its file (`docs/studio/hunting.md` 3.2): so it can be watched also once the solution was changed, or is gone.
//! **Only the library's own copy has it.** The blocks that a puzzle gives are the game's: whatever leaves the library does so without
//! ([`tmds_sim::ghost::to_give_away`], [`super::bundle::write`]). Pure.

use serde_json::Value;
use tmds_core::ghosts::{Ghost, TrackLayout};
use tmds_sim::ghost::{Extra, Kind, read_extra, to_give_away};

use super::ghost::Facts;
use super::index::{GHOST, Index, Item};

/// In a ghost's facts: the SHA-1 of the same file without its layout. It says that there is one, and by it a drive is known again that was given away and has
/// come back. A version that does not know it leaves it there, or drops it: then the file still has the layout.
const GIVEN_AWAY: &str = "given_away";

/// Notes in what the list says of this file whether the layout is in it.
pub fn note(facts: &mut Facts, file: &[u8]) {
    if let Some(other) = to_give_away(file) {
        let hash = sha1_smol::Sha1::from(&other).digest().to_string();
        know(facts, &hash);
    }
}

/// The same where it was found out before.
pub fn know(facts: &mut Facts, hash: &str) {
    facts.more.insert(GIVEN_AWAY.to_owned(), hash.into());
}

/// The layout is not in the file any more.
pub fn forget(facts: &mut Facts) {
    facts.more.remove(GIVEN_AWAY);
}

/// The hash that the file has once it was given away. `None`: it has no layout, as far as the list says.
pub fn given_away(facts: &Facts) -> Option<&str> {
    facts.more.get(GIVEN_AWAY).and_then(Value::as_str)
}

/// The layout of the solution that this was driven on, if it is in the file.
pub fn layout_in(file: &[u8]) -> Option<TrackLayout> {
    let ghost = Ghost::decode(file).ok()?;
    match read_extra(file, &ghost) {
        Extra::Good(b) if b.kind == Kind::Puzzle => b.track.layout,
        _ => None,
    }
}

/// The ghost with these bytes, or the one that they are of without its layout.
pub fn same_drive<'a>(index: &'a Index, file: &str) -> Option<&'a Item> {
    let is_it = |i: &&Item| {
        let facts = i.ghost.as_ref().filter(|_| i.kind == GHOST);
        facts.and_then(given_away) == Some(file)
    };
    index.with_file(file).or_else(|| index.kept().find(is_it))
}

/// Whether the version that is live takes this file for a ghost, of the same track and with the same finish.
#[cfg(all(test, not(target_arch = "wasm32")))]
pub fn is_read_by_the_live_version(file: &[u8], facts: &Facts) -> bool {
    use super::live::ghost::{Look, look};
    let Look::Ghost(old) = look(file) else {
        return false;
    };
    let print = old.track.map(|p| p.0);
    (old.time, old.start, print) == (facts.time, facts.start, facts.track.map(|p| p.0))
}
