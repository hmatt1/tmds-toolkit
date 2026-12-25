//! The looks of blocks as the real game needs them, and what is said about that.

use tmds_core::blocks::BlockFile;
use tmds_core::cars::CarLibrary;
use tmds_core::pieces::Catalog;
use tmds_core::vfs::Vfs;
use tmds_models::open::{BlockLook, Game, NoLook, block_looks};
use tmds_models::race_colours;

/// All looks of a block, or why one of them cannot be made.
pub type Looks = Result<Vec<BlockLook>, NoLook>;

/// Of each of these blocks. The game's cars and colours are read only if there is a look.
pub fn looks_of(
    files: &[&BlockFile],
    vfs: &Vfs<'_>,
    catalog: &Catalog,
) -> Result<Vec<Looks>, Box<dyn std::error::Error>> {
    if files.iter().all(|f| f.looks().next().is_none()) {
        return Ok(files.iter().map(|_| Ok(Vec::new())).collect());
    }
    let read = |path: &str| vfs.read_path(path).ok().map(|b| b.into_owned());
    let game = Game {
        catalog,
        cars: &CarLibrary::from_vfs(vfs)?,
        colours: &race_colours(&read)?,
        read: &read,
    };
    Ok(files.iter().map(|f| block_looks(f, &game)).collect())
}

fn place(raised: bool, far: bool) -> String {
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
