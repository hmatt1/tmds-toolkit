//! Blocks of one's own into a copy of the person's game (`docs/studio/own-blocks.md` 7): their looks in the DS's own form, what of the game changes with them, whether it has room for all of it, and what there
//! is to say about that. The command line and the app ask here alike; [`tmds_core::game_copy`] makes the copy.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::Arc;

use tmds_core::blocks::seen::other_ground;
use tmds_core::blocks::{
    BlockFile, BlockName, Finding, Footprint, Look, OwnBlock, Part, games_shapes,
};
use tmds_core::cars::CarLibrary;
use tmds_core::game_copy::{Change, CopyError, ForTheGame, GameCopy, changes, size_with};
use tmds_core::pieces::{Catalog, Environment};
use tmds_core::tracks::{PlaceOptions, TrackError, TrackLibrary, TrackSource, WARN_BELOW_KB};
use tmds_core::vfs::Vfs;

use crate::lifted::look_file;
use crate::open::{
    BlockLook, Game, NoLook, NotTogether, PicturesTogether, block_looks, ds_looks, is_lifted,
    pictures_together,
};
use crate::race_colours;

/// Somebody else's words within a sentence of ours: without what turns or hides text, and not too long.
pub fn shown(s: &str) -> String {
    shown_long(&s.chars().take(120).collect::<String>())
}

/// All looks of a block, or why one of them cannot be made.
pub type Looks = Result<Vec<BlockLook>, NoLook>;

/// Of each of these blocks.
pub fn looks_of(
    files: &[&BlockFile],
    vfs: &Vfs<'_>,
    catalog: &Catalog,
) -> Result<Vec<Looks>, String> {
    // The game's cars and colours are read only if there is a look.
    if files.iter().all(|f| f.looks().next().is_none()) {
        return Ok(files.iter().map(|_| Ok(Vec::new())).collect());
    }
    with_game(vfs, catalog, |game| {
        files.iter().map(|f| block_looks(f, game)).collect()
    })
}

/// A block with a look wherever only its recipe says how it looks: the block editor stores one, but a track carries none, and older versions stored none. `turn`: the way its road goes
/// ([`crate::lifted::LiftedBase::turn`]).
///
/// # Errors
/// In words: a look cannot be made.
pub fn with_its_looks(file: &BlockFile, turn: u8, game: &Game<'_>) -> Result<BlockFile, String> {
    let recipe = file.recipe().and_then(Result::ok);
    let Some(recipe) = recipe else {
        return Ok(file.clone());
    };
    let mut block = OwnBlock::clone(&file.block);
    for raised in [false, true] {
        if !is_lifted(file, raised) {
            continue;
        }
        let glb = look_file(file.stands_for(), raised, &recipe, turn, game)?;
        let part = match raised {
            true => &mut block.raised,
            false => &mut block.ground,
        };
        part.look = Some(Look::new(&glb));
    }
    let mut out = file.clone();
    out.block = Arc::new(block);
    Ok(out)
}

/// What the reader of looks needs of the game.
pub fn with_game<T>(
    vfs: &Vfs<'_>,
    catalog: &Catalog,
    does: impl FnOnce(&Game<'_>) -> T,
) -> Result<T, String> {
    let read = |path: &str| vfs.read_path(path).ok().map(|b| b.into_owned());
    let game = Game {
        catalog,
        cars: &CarLibrary::from_vfs(vfs).map_err(|e| e.to_string())?,
        colours: &race_colours(&read)?,
        read: &read,
    };
    Ok(does(&game))
}

/// Where one drives on another ground than one sees in the real game, for each height with a shape and without a look.
pub fn other_ground_of(file: &BlockFile, vfs: &Vfs<'_>, catalog: &Catalog) -> [Option<Finding>; 2] {
    let name = file.stands_for();
    let piece = catalog.env(name.environment).pieces.get(&name.id);
    let on = piece.and_then(|p| Some((p, Footprint::of(catalog, p)?)));
    let Some((piece, on)) = on else {
        return [None, None];
    };
    let games = games_shapes(vfs, piece, name.environment);
    [false, true].map(|raised| {
        let part = file.block.part(raised);
        let shape = part.shape.as_ref().filter(|_| part.look.is_none())?;
        let there = games.iter().find(|g| g.0 == raised).or(games.first())?;
        other_ground(shape.mesh(), &there.1, &on)
    })
}

/// Where the painted ground of a block would not be seen in the real game, and what one would see and drive on there: raised or not. `None`: nowhere.
pub fn unseen_paint<'a>(
    file: &BlockFile,
    other: &'a [Option<Finding>; 2],
) -> Option<(bool, &'a Finding)> {
    let recipe = file.recipe().and_then(Result::ok);
    recipe.filter(|r| r.is_painted())?;
    let [ground, raised] = other;
    let ground = ground.as_ref().map(|f| (false, f));
    ground.or_else(|| Some((true, raised.as_ref()?)))
}

/// For each environment with such pictures.
pub type Together = Result<Vec<(Environment, PicturesTogether)>, String>;

/// What the pictures of these blocks take in a race of each environment, or why they cannot be in one copy of the game: goes on after a colon.
pub fn together(
    all: &[(&BlockFile, &[BlockLook])],
    vfs: &Vfs<'_>,
    catalog: &Catalog,
) -> Result<Together, String> {
    if all.iter().all(|a| a.1.is_empty()) {
        return Ok(Ok(Vec::new()));
    }
    with_game(vfs, catalog, |game| {
        let mut out = Vec::new();
        for e in Environment::ALL {
            let here = all.iter().filter(|a| a.0.block.environment == e);
            let (files, looks): (Vec<_>, Vec<_>) = here.copied().unzip();
            let sum = pictures_together(e, &looks, game);
            let sum = sum.map_err(|no| not_together(e, &files, &looks, no))?;
            if sum.count > 0 {
                out.push((e, sum));
            }
        }
        Ok(out)
    })
}

fn not_together(
    e: Environment,
    files: &[&BlockFile],
    looks: &[&[BlockLook]],
    no: NotTogether,
) -> String {
    let name = |i: usize| shown(&files[i].name);
    match no {
        NotTogether::OneName { picture, blocks } => format!(
            "{} and {} have two different pictures with one name, {}, and the game would show one of them on both. Make one of the two looks anew",
            name(blocks[0]),
            name(blocks[1]),
            shown_long(&picture)
        ),
        NotTogether::TooMany(sum) => {
            let left = PicturesTogether::left(e);
            let of = |looks: &&[BlockLook]| !looks.is_empty();
            let with = (0..files.len()).filter(|i| of(&looks[*i])).map(name);
            format!(
                "{} {}. A race in {} has room for {}, and what does not fit is shown without a picture. The same picture in several blocks counts once. Leave a block out, or give them fewer or smaller pictures",
                with.collect::<Vec<_>>().join(", "),
                match pictures(sum) {
                    s if files.len() == 1 => format!("needs {s}"),
                    s => format!("need {s} together"),
                },
                e.name(),
                pictures(left)
            )
        }
        NotTogether::Unread(why) => format!("the pictures cannot be counted: {}", shown_long(&why)),
    }
}

/// `3 pictures of your own with 1200 bytes, and 96 for their colours`
pub fn pictures(p: PicturesTogether) -> String {
    format!(
        "{} {} of your own with {} bytes, and {} for their colours",
        p.count,
        if p.count == 1 { "picture" } else { "pictures" },
        p.bytes,
        p.colours
    )
}

/// `on the ground, in the distance`
pub fn place(raised: bool, far: bool) -> String {
    let height = if raised { "raised" } else { "on the ground" };
    let far = if far { ", in the distance" } else { "" };
    format!("{height}{far}")
}

/// Somebody else's words within a longer sentence of ours.
pub fn shown_long(s: &str) -> String {
    let never = tmds_core::names::is_never_in_a_name;
    s.chars().map(|c| if never(c) { '?' } else { c }).collect()
}

/// `its look on the ground can't be put into the game: ...`
pub fn why_not(no: &NoLook) -> String {
    let at = place(no.raised, no.far);
    format!(
        "its look {at} can't be put into the game: {}",
        shown_long(&no.why)
    )
}

/// What becomes of the game with some blocks in it.
pub struct ForACopy {
    pub changes: Vec<Change>,
    /// Its tracks that have one of them.
    pub tracks: Vec<OnTrack>,
    /// Every block that any of its tracks has.
    pub used: BTreeSet<String>,
    /// What the blocks' own pictures take, for each environment with some.
    pub pictures: Vec<(Environment, PicturesTogether)>,
}

/// All that has to be asked of blocks together before there is a copy with them: whether their pictures and names go together, and whether each of the game's own tracks still has room. Whether
/// a block alone can be seen [`looks_of`] and [`unseen_paint`] have said.
///
/// # Errors
/// In words, which go on after a colon: they cannot be in one copy, or the game would freeze ([`too_full`]). **Names can be a stranger's.**
pub fn for_a_copy(
    blocks: &[(&BlockFile, &[BlockLook])],
    library: &TrackLibrary,
    vfs: &Vfs<'_>,
) -> Result<ForACopy, String> {
    let catalog = &library.catalog;
    let pictures = together(blocks, vfs, catalog)??;
    let ready = blocks.iter().map(|(file, looks)| ForTheGame {
        block: file.block.clone(),
        looks: ds_looks(looks),
    });
    let changed = changes(&ready.collect::<Vec<_>>(), vfs, catalog);
    let changes = changed.map_err(|e| e.to_string())?;
    let own: Vec<Arc<OwnBlock>> = blocks.iter().map(|(f, _)| f.block.clone()).collect();
    let tracks = on_tracks(library, vfs, &own, &changes);
    let (tracks, used) = tracks.map_err(|e| e.to_string())?;
    match too_full(&tracks) {
        Some(why) => Err(why),
        None => Ok(ForACopy {
            changes,
            tracks,
            used,
            pictures,
        }),
    }
}

/// How many KB the fullest of the game's 30 races of an environment leaves, with its three ghosts: measured in all of them (`docs/studio/real-ds.md` 3.3).
/// [`tmds_core::tracks::GameMemory`] would say too much for those: it is for tracks without ghosts, and in these races 37 to 457 KB too high.
const LEAST_LEFT_KB: [i32; 3] = [150, 374, 182];

/// One of the game's tracks that has one of the blocks.
pub struct OnTrack {
    pub name: String,
    /// It stands there at a height for which the block has something.
    pub is_changed: bool,
    /// And one drives on something else there. Another look alone changes no drive.
    pub is_other_ground: bool,
    pub environment: Environment,
    /// So many KB more than with the game's own blocks does the real game need there.
    pub more_kb: i32,
    /// So many it has left at the finish, at most: without ghosts.
    pub left_kb: i32,
}

/// The game's tracks that have one of these blocks, and every block that any track has.
pub fn on_tracks(
    library: &TrackLibrary,
    vfs: &Vfs<'_>,
    blocks: &[Arc<OwnBlock>],
    changes: &[Change],
) -> Result<(Vec<OnTrack>, BTreeSet<String>), TrackError> {
    let (is, was) = (size_with(vfs, changes), size_with(vfs, &[]));
    let (mut tracks, mut used) = (Vec::new(), BTreeSet::new());
    for source in TrackSource::with_track_table() {
        let track = library.load(vfs, &source, PlaceOptions::default())?;
        let p = &track.placement;
        let environment = p.environment;
        let (mut is_there, mut is_changed, mut is_other_ground) = (false, false, false);
        for q in &p.pieces {
            let id = q.id;
            used.insert(BlockName { environment, id }.to_string());
            let own = blocks
                .iter()
                .find(|b| (b.environment, b.stands_for) == (environment, id));
            is_there |= own.is_some();
            let part = own.map(|b| b.part(q.is_on_raised_shape));
            is_changed |= part.is_some_and(|p| *p != Part::default());
            is_other_ground |= part.is_some_and(|p| p.shape.is_some());
        }
        if is_there {
            let left_kb = p.game_memory(&is).left_kb;
            let more_kb = p.game_memory(&was).left_kb - left_kb;
            tracks.push(OnTrack {
                name: source.name(),
                is_changed,
                is_other_ground,
                environment,
                more_kb,
                left_kb,
            });
        }
    }
    Ok((tracks, used))
}

/// What becomes of the medals and ghosts on the tracks that change.
pub fn medals(tracks: &[OnTrack]) -> String {
    let changed = || tracks.iter().filter(|t| t.is_changed);
    let same: Vec<&str> = changed()
        .filter(|t| !t.is_other_ground)
        .map(|t| &t.name[..])
        .collect();
    if same.is_empty() {
        "Their medals and ghosts were driven on the game's blocks and no longer fit.".into()
    } else if same.len() == changed().count() {
        "Only what is seen changes there: one drives as before, and their medals and ghosts still fit.".into()
    } else {
        format!(
            "Their medals and ghosts were driven on the game's blocks and no longer fit, but for those where only what is seen changes: {}.",
            same.join(", ")
        )
    }
}

/// Whether one of the game's own tracks may need more of its memory than there is: a warning, and no reason to refuse anything ([`too_full`]).
pub fn may_freeze(tracks: &[OnTrack]) -> bool {
    let changed = tracks.iter().filter(|t| t.is_changed);
    let left = changed.map(|t| LEAST_LEFT_KB[t.environment.index()] - t.more_kb);
    left.min().is_some_and(|left| left < WARN_BELOW_KB)
}

/// Whether the real game has room for it, on its card and in its memory.
pub fn room(copy: &Result<GameCopy, CopyError>, tracks: &[OnTrack]) -> String {
    let mut t = String::new();
    let _ = match copy {
        Ok(copy) => writeln!(
            t,
            "Room in the game: it fits, and {} KB are left for more.",
            copy.room_left / 1024
        ),
        Err(e) => writeln!(t, "Room in the game: {e}."),
    };
    let changed = tracks.iter().filter(|t| t.is_changed);
    let Some(most) = changed.max_by_key(|t| t.more_kb - LEAST_LEFT_KB[t.environment.index()])
    else {
        return t;
    };
    let least = LEAST_LEFT_KB[most.environment.index()];
    let _ = if most.more_kb > 0 {
        writeln!(
            t,
            "Its memory: up to {} KB more than before are needed on a track that changes ({}). The fullest of the game's races in {} has about {least} KB left.",
            most.more_kb,
            most.name,
            most.environment.name()
        )
    } else {
        writeln!(t, "Its memory: no more than before.")
    };
    if may_freeze(tracks) {
        let _ = writeln!(
            t,
            "  That may be too much for the real game: it can freeze, also at the finish. Simpler shapes need less."
        );
    }
    t
}

/// Why the real game would freeze on one of its own tracks with these blocks: goes on after a colon. **Only where that is beyond doubt;** what may be too much is said and not refused
/// ([`room`]). A block alone cannot be too much: the most triangles and pictures that one can have take a fraction of what there is.
pub fn too_full(tracks: &[OnTrack]) -> Option<String> {
    let changed = tracks.iter().filter(|t| t.is_changed && t.more_kb > 0);
    let worst = changed.min_by_key(|t| t.left_kb)?;
    (worst.left_kb < 0).then(|| {
        format!(
            "the game's track {} would need {} KB more of its memory than before, and that is {} KB more than there is. The game does not look whether any is left, and freezes. Simpler blocks need less, or fewer of them",
            worst.name, worst.more_kb, -worst.left_kb
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Below 40 KB the game was seen to freeze. What counts is how much each environment has, not only how much more is needed.
    #[test]
    fn too_much_for_the_games_memory_is_said() {
        let on = |environment, more_kb, is_changed| OnTrack {
            name: format!("{more_kb}"),
            is_changed,
            is_other_ground: is_changed,
            environment,
            more_kb,
            left_kb: 0,
        };
        let say = |all: &[OnTrack]| room(&Err(CopyError::NoRoom { missing: 7 }), all);
        let warns = |all: &[OnTrack]| say(all).contains("it can freeze, also at the finish");
        use Environment::{Desert, Rally, Stadium};
        for (e, most) in [(Stadium, 110), (Desert, 334), (Rally, 142)] {
            assert!(!warns(&[on(e, most, true)]), "{e:?}");
            assert!(warns(&[on(e, most + 1, true)]), "{e:?}");
        }
        // 120 KB more are too much in Stadium, 200 in Desert are not.
        let text = say(&[
            on(Desert, 200, true),
            on(Stadium, 120, true),
            on(Rally, 400, false),
        ]);
        assert!(
            text.contains("up to 120 KB more") && text.contains("Stadium has about 150 KB"),
            "{text}"
        );
        assert!(text.contains("7 bytes are missing"), "{text}");
        assert!(say(&[on(Stadium, -3, true)]).contains("no more than before"));
        assert!(!say(&[on(Stadium, 500, false)]).contains("Its memory"));
    }

    /// Beyond doubt only below 0, and only where something of the person's stands and needs more than the game's did.
    #[test]
    fn a_track_that_freezes_is_refused() {
        let on = |left_kb, more_kb, is_changed| OnTrack {
            name: format!("sta/{left_kb}"),
            is_changed,
            is_other_ground: is_changed,
            environment: Environment::Stadium,
            more_kb,
            left_kb,
        };
        assert_eq!(
            too_full(&[on(0, 500, true), on(-9, 7, false), on(-9, 0, true)]),
            None
        );
        let no = too_full(&[on(-1, 500, true), on(-20, 600, true), on(5, 700, true)]);
        let no = no.expect("too much");
        assert!(
            no.contains("sta/-20 would need 600 KB more") && no.contains("is 20 KB more"),
            "{no}"
        );
    }

    /// Another look alone changes no drive.
    #[test]
    fn medals_stay_where_only_the_look_changes() {
        let on = |name: &str, is_changed, is_other_ground| OnTrack {
            name: name.into(),
            is_changed,
            is_other_ground,
            environment: Environment::Stadium,
            more_kb: 0,
            left_kb: 0,
        };
        let (look, shape, none) = (
            on("a", true, false),
            on("b", true, true),
            on("c", false, false),
        );
        assert!(medals(&[look, none]).contains("still fit"));
        assert!(medals(&[shape]).ends_with("no longer fit."));
        let both = medals(&[
            on("a", true, false),
            on("b", true, true),
            on("c", false, false),
        ]);
        assert!(both.ends_with("only what is seen changes: a."), "{both}");
    }
}
