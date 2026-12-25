//! The looks of blocks as the real game needs them, and what is said about that.

use tmds_core::blocks::{BlockFile, Finding, Footprint, findings};
use tmds_core::pieces::Catalog;
use tmds_core::vfs::Vfs;
use tmds_models::into_game::{self, Looks, place, shown_long, with_game};
use tmds_models::open::{BlockLook, FromGame, Game, GamesLooks, block_looks, not_as_seen};

/// What is seen of a block against what is driven on, for each height: as [`not_as_seen`], in words that can be shown.
pub type Seen = [Option<Result<Vec<Finding>, String>>; 2];

fn seen(file: &BlockFile, game: &Game<'_>) -> Seen {
    not_as_seen(file, game).map(|s| s.map(|s| s.map_err(|why| shown_long(&why))))
}

pub fn seen_of(
    file: &BlockFile,
    vfs: &Vfs<'_>,
    catalog: &Catalog,
) -> Result<Seen, Box<dyn std::error::Error>> {
    if file.looks().next().is_none() && file.recipe().is_none() {
        return Ok([None, None]);
    }
    Ok(with_game(vfs, catalog, |game| seen(file, game))?)
}

/// What there is to say of the shape at one height. Without the corners that almost meet if the lifting rule has made it: that leaves 1 mm at most between them, over all blocks
/// (block-editor.md 2.2), and no wheel finds that.
pub fn of_shape(file: &BlockFile, raised: bool, on: &Footprint) -> Vec<Finding> {
    let Some(shape) = &file.block.part(raised).shape else {
        return Vec::new();
    };
    let recipe = file.recipe().and_then(Result::ok);
    let is_lifted = recipe.is_some_and(|r| r.is_understood() && r.has_made(raised, shape));
    let mut all = findings(shape, on, file.block.environment);
    all.retain(|f| !(is_lifted && matches!(f, Finding::Cracks { .. })));
    all
}

/// Why a block that somebody has painted may not go into the real game as it is, with the way out. `None`: it may.
pub fn unseen_paint(file: &BlockFile, other: &[Option<Finding>; 2]) -> Option<String> {
    let (raised, found) = into_game::unseen_paint(file, other)?;
    let (height, look) = match raised {
        false => ("On the ground", "ground-look"),
        true => ("Raised", "raised-look"),
    };
    Some(format!(
        "its painted ground would not be seen. {height}: {found}. `tmds blocks lift` with the recipe.json out of its file makes it anew, with a look that shows it; or give it one with `tmds blocks make --new-version-of` and `--{look}`"
    ))
}

/// All that there is to say of the looks of a block.
pub struct AboutLooks {
    pub looks: Looks,
    pub seen: Seen,
    /// What of the game is in each of them: raised or not, for the distance or not.
    pub from_game: Vec<(bool, bool, FromGame)>,
}

pub fn about_looks(
    file: &BlockFile,
    vfs: &Vfs<'_>,
    catalog: &Catalog,
) -> Result<AboutLooks, Box<dyn std::error::Error>> {
    if file.looks().next().is_none() {
        return Ok(AboutLooks {
            looks: Ok(Vec::new()),
            seen: seen_of(file, vfs, catalog)?,
            from_game: Vec::new(),
        });
    }
    let about = with_game(vfs, catalog, |game| {
        let looks = block_looks(file, game);
        let paths = vfs.files().map(|n| vfs.index().path(n));
        let games = GamesLooks::read(paths, catalog, game.read);
        let made = looks.as_ref().map_or(&[][..], Vec::as_slice);
        let mut from_game = Vec::new();
        for raised in [false, true] {
            let part = file.block.part(raised);
            for (far, look) in [(false, &part.look), (true, &part.far)] {
                let Some(look) = look else { continue };
                // Without one of its own for the distance the near one is there as well.
                let is_of_it = |l: &&BlockLook| {
                    l.raised == raised && (l.far == far || !far && part.far.is_none())
                };
                let made: Vec<&BlockLook> = made.iter().filter(is_of_it).collect();
                from_game.push((raised, far, games.compare(look.bytes(), &made, game)));
            }
        }
        AboutLooks {
            seen: seen(file, game),
            looks,
            from_game,
        }
    })?;
    Ok(about)
}

/// What of the game is in the looks of a block, in sentences for its first lines.
pub fn from_the_game(all: &[(bool, bool, FromGame)]) -> Vec<String> {
    let mut out = Vec::new();
    for (raised, far, f) in all {
        let at = place(*raised, *far);
        // Of many that are the game's nobody reads the names.
        let same = f.pictures.iter().filter(|p| p.is_exact).count();
        let is_many = same > 3;
        if is_many {
            out.push(format!(
                "{same} of the {} pictures in its look {at} are the game's.",
                f.count
            ));
        }
        for p in f.pictures.iter().filter(|p| !(is_many && p.is_exact)) {
            let name = match shown_long(&p.name) {
                n if n.is_empty() => "without a name".to_owned(),
                n => format!("\"{n}\""),
            };
            let of = format!("the picture \"{}\" of {}", p.games_name, p.of);
            out.push(match p.is_exact {
                true => format!("The picture {name} in its look {at} is {of}."),
                false => format!(
                    "The picture {name} in its look {at} looks like {of}. If it was made from that, the block is not for giving away."
                ),
            });
        }
        if let Some(s) = &f.shape {
            out.push(match s.same {
                0 => format!(
                    "Its look {at} has corners at {} of {} places where {} has them.",
                    s.corners, s.of_corners, s.of
                ),
                n => format!(
                    "{n} of {} triangles of its look {at} are exactly those of {}.",
                    s.triangles, s.of
                ),
            });
        }
        if f.unread > 0 {
            out.push(format!(
                "Of the pictures in its look {at} {} could not be read, and nobody has compared {}.",
                f.unread,
                if f.unread == 1 { "it" } else { "them" }
            ));
        }
    }
    out
}

/// How much of the looks was compared, and what that cannot find: goes on after a colon.
pub fn compared(all: &[(bool, bool, FromGame)]) -> String {
    let n: usize = all.iter().map(|f| f.2.count).sum();
    let pictures = match n {
        1 => "its picture".to_owned(),
        n => format!("its {n} pictures"),
    };
    let how = match (all.iter().all(|f| f.2.are_shapes_compared), n) {
        (true, 0) => "its look was compared with the game's, and has no pictures".to_owned(),
        (true, _) => format!("its look was compared with the game's, with {pictures}"),
        (false, 0) => "its look could not be compared with the game's".into(),
        (false, _) => format!("of its look only {pictures} could be compared with the game's"),
    };
    let found = match all.iter().any(|f| !f.2.pictures.is_empty()) {
        true => "Nothing else was found",
        false => "Nothing was found",
    };
    format!("{how}. {found}, but {}", FromGame::LIMITS)
}

/// `on the ground 88 triangles and squares with 204 corners, in the distance 5 with 18`: what the DS has to draw. `None`: there is no look.
pub fn on_the_ds(all: &[BlockLook]) -> Option<String> {
    let one = |l: &BlockLook| {
        let (at, n, corners) = (place(l.raised, l.far), l.polygons, l.corners);
        format!("{at} {n} triangles and squares with {corners} corners")
    };
    let all: Vec<String> = all.iter().map(one).collect();
    (!all.is_empty()).then(|| all.join("; "))
}

/// What is different there, and where. What holds for the near look is not said again for the distance.
pub fn sentences(all: &[BlockLook]) -> Vec<String> {
    let mut out = Vec::new();
    for l in all {
        let near = all.iter().find(|n| l.far && !n.far && n.raised == l.raised);
        for s in &l.said {
            if near.is_none_or(|n| !n.said.contains(s)) {
                out.push(format!(
                    "Its look {}: {}",
                    place(l.raised, l.far),
                    shown_long(s)
                ));
            }
        }
    }
    out
}
