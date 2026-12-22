//! The 270 medal ghosts, by track and medal, and the skins they wear.

use super::GhostError;
use super::file::Ghost;
use crate::tracks::{TrackKind, TrackSource};
use crate::vfs::Vfs;

/// The game picks ghost skins from 0..12 (`random % 13`); 13 to 15 are never worn by a ghost.
pub const GHOST_SKINS: u8 = 13;

/// The medals with a ghost, in the game's ghost order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Medal {
    Bronze,
    Silver,
    Gold,
}

impl Medal {
    pub const ALL: [Medal; 3] = [Medal::Bronze, Medal::Silver, Medal::Gold];

    /// `ghostIndex` 0..2.
    pub fn index(self) -> usize {
        self as usize
    }

    /// `raceSetupGetMedalName`.
    pub fn name(self) -> &'static str {
        ["bronze", "silver", "gold"][self.index()]
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|m| s.eq_ignore_ascii_case(m.name()))
    }
}

/// One of the 270 ghosts' names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MedalGhost {
    pub source: TrackSource,
    pub medal: Medal,
}

impl MedalGhost {
    /// All 270, in the game's track order, bronze to gold.
    pub fn all() -> Vec<MedalGhost> {
        TrackSource::all()
            .into_iter()
            .filter(|s| s.kind == TrackKind::Race)
            .flat_map(|source| Medal::ALL.map(|medal| MedalGhost { source, medal }))
            .collect()
    }

    /// The VFS path, `None` when the track is not a race.
    pub fn path(&self) -> Option<String> {
        let [bronze, silver, gold] = self.source.ghost_paths()?;
        Some(match self.medal {
            Medal::Bronze => bronze,
            Medal::Silver => silver,
            Medal::Gold => gold,
        })
    }

    /// `sta/practice/0 gold`.
    pub fn name(&self) -> String {
        format!("{} {}", self.source.name(), self.medal.name())
    }
}

/// Reads and decodes one medal ghost.
pub fn load_ghost(vfs: &Vfs<'_>, ghost: &MedalGhost) -> Result<Ghost, GhostError> {
    let path = ghost
        .path()
        .ok_or_else(|| GhostError::NoGhosts(ghost.source.name()))?;
    let bytes = vfs.read_path(&path).map_err(|source| GhostError::Vfs {
        path: path.clone(),
        source,
    })?;
    Ghost::decode(&bytes).map_err(|e| GhostError::File {
        path,
        source: Box::new(e),
    })
}

/// A race's three ghosts by [`Medal::index`].
pub fn load_medals(vfs: &Vfs<'_>, source: &TrackSource) -> Result<[Ghost; 3], GhostError> {
    let load = |medal| {
        load_ghost(
            vfs,
            &MedalGhost {
                source: *source,
                medal,
            },
        )
    };
    Ok([
        load(Medal::Bronze)?,
        load(Medal::Silver)?,
        load(Medal::Gold)?,
    ])
}

/// Skins for a race's bronze, silver and gold ghost: three different ones from 0..12, none the player's, as in
/// `raceSetupSetRace`. The game rolls them for each race; this always gives a track the same ones. `None` when the track
/// is not a race.
pub fn ghost_skins(source: &TrackSource, player_skin: Option<u8>) -> Option<[u8; 3]> {
    if source.kind != TrackKind::Race {
        return None;
    }
    let n = source.progress_index()?;
    // 13 is prime, so four steps of any size below it give four different skins; at most one is the player's.
    let (first, step) = (n % GHOST_SKINS, 1 + n / GHOST_SKINS % (GHOST_SKINS - 1));
    let mut skins = (0..4u8)
        .map(|k| (first + k * step) % GHOST_SKINS)
        .filter(|&s| Some(s) != player_skin);
    Some([skins.next()?, skins.next()?, skins.next()?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn names_and_paths() {
        let all = MedalGhost::all();
        assert_eq!(all.len(), 270);
        assert_eq!(all[0].name(), "sta/practice/0 bronze");
        assert_eq!(
            all[269].path().as_deref(),
            Some("ghosts/ral/bonus/4/gold.bin")
        );
        let paths: BTreeSet<_> = all.iter().map(|g| g.path()).collect();
        assert_eq!(paths.len(), 270);
        assert_eq!(Medal::parse("Silver"), Some(Medal::Silver));
        assert_eq!(Medal::parse("author"), None);
        let source = TrackSource::parse("pla/easy/1").unwrap();
        let medal = Medal::Gold;
        assert_eq!(MedalGhost { source, medal }.path(), None);
    }

    #[test]
    fn skins_follow_the_games_rule() {
        let mut seen = BTreeSet::new();
        for g in MedalGhost::all() {
            let s = &g.source;
            for player in std::iter::once(None).chain((0..16).map(Some)) {
                let [a, b, c] = ghost_skins(s, player).unwrap();
                assert!(a != b && b != c && a != c, "{} {player:?}", g.name());
                for skin in [a, b, c] {
                    assert!(skin < GHOST_SKINS && Some(skin) != player);
                    seen.insert(skin);
                }
                assert_eq!(ghost_skins(s, player), Some([a, b, c]));
            }
        }
        assert_eq!(seen.len(), 13);
        let not_a_race = TrackSource::parse("puz/easy/1").unwrap();
        assert_eq!(ghost_skins(&not_a_race, None), None);
        // Fields are public: any number must do.
        let mut odd = TrackSource::parse("ral/bonus/4").unwrap();
        for number in 0..=255 {
            odd.number = number;
            ghost_skins(&odd, Some(3));
        }
    }
}
