//! Tracks of Nations Forever for tests, made up of a track that the person's own DS game has: no file of that game or of anybody was used for them.

use serde_json::Value as Json;
use tmds_core::build::Block;
use tmds_core::nations::their_name;
use tmds_core::pieces::Environment;
use tmds_session::build::made_up::gbx::{GROUND, Made};
use tmds_session::build::{BlockKit, parse_block_name};

/// `got`: the answer of `build.get`. `called`: another name for the block with this number in the list, one that is missing here. All of it stands six squares from the corner, as nobody
/// builds in the corner there.
pub fn theirs(
    got: &Json,
    kit: &BlockKit,
    called: impl Fn(usize, u8) -> Option<&'static str>,
) -> Made {
    let list = got["list"].as_array().expect("a list").iter().enumerate();
    let blocks = list.map(|(i, b)| {
        let (_, id) = parse_block_name(b["block"].as_str().expect("a name")).expect("a block");
        let number = |v: &Json| u8::try_from(v.as_u64().expect("a number")).expect("small");
        let cell = [0, 1, 2].map(|k| number(&b["cell"][k]));
        let turn = number(&b["rotation"]);
        let block = Block {
            id,
            cell,
            turn,
            own: None,
        };
        let size = kit
            .rules()
            .size(Environment::Stadium, block)
            .expect("a size");
        let (name, form) = their_name(id).expect("in the table");
        let name = called(i, id).map_or(name, str::to_owned);
        let ground = if cell[1] == 0 { GROUND } else { 0 };
        let there = [cell[0] + 7 - size[0], cell[1] + 1, cell[2] + 6];
        // Not turned is the same in both here: which way it is elsewhere, `tmds-core` tries.
        (name, (4 - turn) % 4, there, ground | u32::from(form))
    });
    Made {
        name: "$o$f80Hill$z climb".into(),
        blocks: blocks.collect(),
        ..Made::default()
    }
}
