//! `tmds models check`: what a `.glb` is, what of it is different here, and what a DS would say to it (`docs/studio/model-import.md`). It needs no game.

use std::fmt::Write as _;
use std::io::Read as _;
use std::path::Path;

use tmds_models::Layer;
use tmds_models::open::{DS_TRIANGLES, MAX_FILE, Opened, Opening, Origin, Subject, open};
use tmds_session::clean_text;

use crate::{Result, write_stdout};

pub fn check(file: &Path) -> Result<()> {
    let fail = |e: std::io::Error| format!("reading {}: {e}", file.display());
    let mut bytes = Vec::new();
    let from = std::fs::File::open(file).map_err(fail)?;
    // One more than can be opened, so that it is refused for that and not for being cut off.
    let read = from.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes);
    read.map_err(fail)?;
    let o = open(&bytes, &Opening::default()).map_err(|e| format!("it can't be opened: {e}"))?;
    write_stdout(text(&o).as_bytes())
}

/// What is said about it. Names and credits can be a stranger's, so they are cleaned.
fn text(o: &Opened) -> String {
    let mut out = String::new();
    let mut line = |t: String| {
        let _ = writeln!(out, "{t}");
    };
    let what = match o.subject() {
        Some(Subject::Block {
            environment, id, ..
        }) => format!(
            ": {}/0x{id:02x}",
            environment.short_name().to_ascii_lowercase()
        ),
        Some(Subject::Car { car, skin, .. }) => {
            format!(": {}/{}", car.name().to_ascii_lowercase(), skin + 1)
        }
        None => String::new(),
    };
    line(match o.origin {
        Origin::Ours => format!("Saved by this toolkit, and not changed since{what}"),
        Origin::Changed => format!("Saved by this toolkit, and again by another program{what}"),
        Origin::Elsewhere => "From elsewhere, or saved without our notes".to_owned(),
    });
    let size = o.size(Layer::Seen);
    let [w, h, l] = size.metres();
    let nodes = &o.document.nodes;
    let count = |layer| nodes.iter().filter(|n| n.layer == layer).count();
    line(format!(
        "{} triangles, {} objects, {} pictures with {} pixels",
        size.triangles,
        count(Layer::Seen),
        size.pictures,
        size.pixels
    ));
    line(format!("{w:.2} m wide, {h:.2} m high, {l:.2} m long"));
    for (layer, what) in [
        (Layer::Collision, "What is driven on"),
        (Layer::Distance, "For the distance"),
    ] {
        if count(layer) > 0 {
            line(format!("{what}: {} triangles", o.size(layer).triangles));
        }
    }
    for c in &o.credits {
        line(format!("The file says: {}", clean_text(c)));
    }
    for d in &o.different {
        line(clean_text(d));
    }
    let share = (size.triangles * 100).div_ceil(DS_TRIANGLES);
    line(format!(
        "On a DS: {share} % of the {DS_TRIANGLES} triangles that one picture holds"
    ));
    out
}
