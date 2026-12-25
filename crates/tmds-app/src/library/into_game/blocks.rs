//! Blocks of one's own on their way into a copy of the game (`docs/studio/own-blocks.md` 7), in pieces that take some hundredths of a second each. **In a copy every block of one number is the same:** where
//! a track has several under one number, the person says which one all of them become.

use std::collections::BTreeMap;
use std::rc::Rc;

use tmds_core::blocks::{BlockFile, BlockName};
use tmds_core::build::{Layout, OwnKey};
use tmds_core::game_copy::{Change, GameCopy};
use tmds_models::into_game::{
    for_a_copy, looks_of, may_freeze, medals, other_ground_of, shown, shown_long, unseen_paint,
    why_not, with_game, with_its_looks,
};
use tmds_models::open::BlockLook;
use tmds_session::build::BlockKit;

use crate::rom_source::RomSource;
use crate::tracks::plain_name;

/// What is known of a block of one's own.
enum State {
    Unknown,
    Good(Box<BlockFile>, Vec<BlockLook>),
    /// Why it can't go along: goes on after a colon.
    No(String),
}

/// What all places of one number can become.
pub struct Choice {
    /// `None`: the game's own block.
    file: Option<Rc<BlockFile>>,
    /// On the track.
    pub places: usize,
    state: State,
}

impl Choice {
    fn own(file: Rc<BlockFile>, places: usize) -> Self {
        let file = Some(file);
        Self {
            file,
            places,
            state: State::Unknown,
        }
    }

    /// Its own name, for the page only.
    pub fn name(&self) -> String {
        match &self.file {
            Some(f) => format!("\"{}\"", shown(&f.name)),
            None => "the game's own block".to_owned(),
        }
    }

    pub fn is_own(&self) -> bool {
        self.file.is_some()
    }

    pub fn why_not(&self) -> Option<&str> {
        match &self.state {
            State::No(why) => Some(why),
            _ => None,
        }
    }

    /// What is different on the DS, in sentences.
    fn said(&self) -> impl Iterator<Item = String> + '_ {
        let looks = match &self.state {
            State::Good(_, looks) => &looks[..],
            _ => &[],
        };
        looks.iter().flat_map(|l| &l.said).map(|s| shown_long(s))
    }
}

/// All places of one number of the game's blocks.
pub struct Kind {
    of: BlockName,
    /// The same for the person.
    pub called: String,
    pub choices: Vec<Choice>,
    pub chosen: Option<usize>,
}

impl Kind {
    fn chosen(&self) -> Option<&Choice> {
        self.choices.get(self.chosen?)
    }

    /// Whether there is anything to be asked: the places are not alike, or what they have can't go along.
    pub fn is_asked(&self) -> bool {
        let used = self.choices.iter().filter(|c| c.places > 0);
        used.count() > 1 || self.choices.iter().any(|c| c.why_not().is_some())
    }
}

/// What becomes of the game with the chosen blocks.
pub struct Together {
    pub changes: Vec<Change>,
    /// So many of the game's tracks change.
    pub tracks: usize,
    /// What becomes of the medals there.
    pub medals: String,
    pub may_freeze: bool,
}

#[derive(Default)]
pub struct Blocks {
    pub kinds: Vec<Kind>,
    /// Of the choice as it is.
    together: Option<Result<Together, String>>,
    /// The person has said that all of them can also be the game's.
    is_of_a_track: bool,
}

impl Blocks {
    /// Those of a track.
    ///
    /// # Errors
    /// In words: one of them can't be made with this game.
    pub fn of_track(layout: &Layout, kit: &BlockKit) -> Result<Self, String> {
        let mut all: BTreeMap<u8, BTreeMap<Option<OwnKey>, usize>> = BTreeMap::new();
        for (_, b) in layout.blocks() {
            *all.entry(b.id).or_default().entry(b.own).or_default() += 1;
        }
        let mut kinds = Vec::new();
        for (id, all) in all {
            if all.keys().all(Option::is_none) {
                continue;
            }
            let mut choices = Vec::new();
            for (key, places) in &all {
                let Some(own) = key.and_then(|k| layout.carried(k)) else {
                    continue;
                };
                let file = kit.file_of(own).map_err(|e| e.message)?;
                choices.push(Choice::own(Rc::new(file), *places));
            }
            choices.sort_by_key(|c| std::cmp::Reverse(c.places));
            // It is always there, also where one of the person's can't go along.
            choices.push(Choice {
                file: None,
                places: all.get(&None).copied().unwrap_or(0),
                state: State::Unknown,
            });
            let environment = layout.environment();
            let of = BlockName { environment, id };
            let chosen = (all.len() == 1).then_some(0);
            let called = plain_name(kit.library().catalog.env(environment), of);
            kinds.push(Kind {
                of,
                called,
                choices,
                chosen,
            });
        }
        Ok(Self {
            kinds,
            together: None,
            is_of_a_track: true,
        })
    }

    /// One alone, for every track.
    pub fn of_file(file: Rc<BlockFile>) -> Self {
        let of = file.stands_for();
        let choices = vec![Choice::own(file, 0)];
        let kinds = vec![Kind {
            of,
            called: of.to_string(),
            choices,
            chosen: Some(0),
        }];
        Self {
            kinds,
            ..Self::default()
        }
    }

    /// The person has chosen.
    pub fn choose(&mut self, kind: usize, choice: usize) {
        if let Some(k) = self
            .kinds
            .get_mut(kind)
            .filter(|k| k.chosen != Some(choice))
        {
            k.chosen = Some(choice);
            self.together = None;
        }
    }

    /// Whether every place has the block that it has here.
    pub fn is_as_built(&self) -> bool {
        self.kinds.iter().all(|k| {
            let other = |(i, c): (usize, &Choice)| Some(i) != k.chosen && c.places > 0;
            k.chosen.is_some() && !k.choices.iter().enumerate().any(other)
        })
    }

    /// Whether the person's own game would do: nothing of their own is in it.
    pub fn needs_a_copy(&self) -> bool {
        let own = self
            .kinds
            .iter()
            .filter(|k| k.chosen().is_none_or(Choice::is_own));
        own.count() > 0
    }

    pub fn is_chosen(&self) -> bool {
        self.kinds.iter().all(|k| k.chosen.is_some())
    }

    pub fn together(&self) -> Option<Result<&Together, &str>> {
        Some(self.together.as_ref()?.as_ref().map_err(String::as_str))
    }

    /// The files of the copy that are not the game's.
    pub fn changes(&self) -> &[Change] {
        match &self.together {
            Some(Ok(t)) => &t.changes,
            _ => &[],
        }
    }

    /// What one sees in the game differently, each sentence once.
    pub fn said(&self) -> Vec<String> {
        let mut out = Vec::new();
        for s in self
            .kinds
            .iter()
            .filter_map(Kind::chosen)
            .flat_map(Choice::said)
        {
            if !out.contains(&s) {
                out.push(s);
            }
        }
        out
    }

    /// Whether one drives on something of the person's somewhere that has no look: then the game's own block is seen there.
    pub fn is_unseen(&self) -> bool {
        let chosen = self.kinds.iter().filter_map(Kind::chosen);
        chosen.into_iter().any(|c| match &c.state {
            State::Good(file, _) => {
                let parts = [&file.block.ground, &file.block.raised];
                parts.iter().any(|p| p.shape.is_some() && p.look.is_none())
            }
            _ => false,
        })
    }

    /// Whether something is still to be found out: [`Blocks::next_piece`].
    pub fn has_work(&self) -> bool {
        let unknown = |c: &Choice| c.is_own() && matches!(c.state, State::Unknown);
        let is_open = self.kinds.iter().flat_map(|k| &k.choices).any(unknown);
        is_open || self.together.is_none() && self.is_chosen()
    }

    /// The next piece of the work. `turn`: the way the road of a block of the game goes.
    pub fn next_piece(&mut self, kit: &BlockKit, rom: &RomSource, turn: &dyn Fn(BlockName) -> u8) {
        for k in &mut self.kinds {
            let mut all = k.choices.iter_mut();
            let next = all.find(|c| c.is_own() && matches!(c.state, State::Unknown));
            if let Some(c) = next
                && let Some(file) = &c.file
            {
                let turn = turn(k.of);
                let ready = rom.with_views(|_, vfs| ready(file, turn, kit, vfs));
                c.state = match ready.and_then(|r| r) {
                    Ok((file, looks)) => State::Good(Box::new(file), looks),
                    Err(why) => State::No(why),
                };
                // What can't go along nobody has chosen.
                if c.why_not().is_some() && self.is_of_a_track {
                    k.chosen = None;
                }
                return;
            }
        }
        if self.together.is_some() || !self.is_chosen() {
            return;
        }
        let mut all: Vec<(&BlockFile, &[BlockLook])> = Vec::new();
        for c in self.kinds.iter().filter_map(Kind::chosen) {
            match &c.state {
                State::Good(file, looks) => all.push((file, looks)),
                State::No(why) => {
                    self.together = Some(Err(why.clone()));
                    return;
                }
                State::Unknown => {}
            }
        }
        let made = rom.with_views(|rom, vfs| {
            let made = for_a_copy(&all, kit.library(), vfs)?;
            // Whether it has room on the card. The copy itself is made when it is wanted: it is as large as the game.
            GameCopy::of(rom, &made.changes).map_err(|e| e.to_string())?;
            Ok(Together {
                tracks: made.tracks.iter().filter(|t| t.is_changed).count(),
                medals: medals(&made.tracks),
                may_freeze: may_freeze(&made.tracks),
                changes: made.changes,
            })
        });
        self.together = Some(made.and_then(|m| m));
    }
}

/// A block with its looks in the DS's own form.
fn ready(
    file: &BlockFile,
    turn: u8,
    kit: &BlockKit,
    vfs: &tmds_core::vfs::Vfs<'_>,
) -> Result<(BlockFile, Vec<BlockLook>), String> {
    let catalog = &kit.library().catalog;
    file.fits(catalog).map_err(|e| e.to_string())?;
    let file = with_game(vfs, catalog, |game| with_its_looks(file, turn, game))??;
    let made = looks_of(&[&file], vfs, catalog)?.pop();
    let looks = made
        .unwrap_or_else(|| Ok(Vec::new()))
        .map_err(|no| why_not(&no))?;
    if let Some((_, found)) = unseen_paint(&file, &other_ground_of(&file, vfs, catalog)) {
        return Err(format!(
            "its painted ground would not be seen in the game ({found})"
        ));
    }
    Ok((file, looks))
}
