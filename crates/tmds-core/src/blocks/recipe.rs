//! `recipe.json` in a block's file: what somebody has done to a block of the game (`docs/studio/block-editor.md` 8). **Nothing of the game is in it, only the name of a block.**
//!
//! Whoever opens it makes the block anew out of their own game, by rules that never change. What this version does not know it keeps, and then never makes the shapes anew:
//! passed over, it would become another ground.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::file::is_clear;
use super::lift::{
    Change, FIELDS, Ground, LIFT_RULE, Lift, LiftError, Lifted, change_block, forms,
};
use super::{BlockName, Look, Shape};
use crate::pieces::Catalog;

/// The entry in the file.
pub const RECIPE: &str = "recipe.json";
/// The largest one: 7 x 7 cells take a tenth of it.
pub const MAX_RECIPE: usize = 256 << 10;
const VERSION: u64 = 1;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecipeError {
    #[error("this is not the recipe of a block")]
    NotARecipe,
    #[error("the recipe is damaged: {0} is not as it should be")]
    Field(&'static str),
    #[error(
        "a newer version of the toolkit has made this recipe, and this one does not know {0}: it can't make the block"
    )]
    Newer(String),
    #[error("it is for {} x {} cells, and {name} has {} x {}", .says[0], .says[1], .is[0], .is[1])]
    Cells {
        name: BlockName,
        says: [u8; 2],
        is: [u8; 2],
    },
    #[error(
        "{0} comes out otherwise than the recipe says: it was not made by the same rules, or from another game"
    )]
    OtherShape(&'static str),
    #[error(
        "it changes nothing: on the ground everything below the road's level stays level, and this block has no other form"
    )]
    Nothing,
    #[error(transparent)]
    Lift(#[from] LiftError),
}

impl RecipeError {
    /// Whether nothing is wrong with it, but only a later version can make the block.
    pub fn is_newer(&self) -> bool {
        use LiftError::{GroundRule, HoleRule, Rule};
        matches!(
            self,
            Self::Newer(_) | Self::Lift(Rule(_) | GroundRule(_) | HoleRule(_))
        )
    }
}

/// What is lifted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    /// A block of the game.
    Game(BlockName),
    /// What is in the same file under `base/`. This version can't make it anew yet.
    File,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipe {
    pub base: Base,
    /// The footprint by x and by z.
    pub cells: [u8; 2],
    pub lift_rule: u32,
    /// As [`Lift::new`] takes them.
    pub heights: Vec<i16>,
    /// The number of its rule, and the fields as [`super::Grounds::new`] takes them.
    pub grounds: Option<(u32, Vec<Option<Ground>>)>,
    /// The number of its rule, and the fields as [`super::Holes::new`] takes them.
    pub holes: Option<(u32, Vec<bool>)>,
    /// The SHA-1 of each entry that came out of it.
    pub made: BTreeMap<String, String>,
    /// Which ends somebody has opened: only for the editor, as it changes no shape.
    open_ends: Option<Value>,
    more: Map<String, Value>,
}

/// The entries of the shapes, on the ground and raised.
const SHAPES: [&str; 2] = ["ground.hzc", "raised.hzc"];
/// The same of the looks.
const LOOKS: [&str; 2] = ["ground.glb", "raised.glb"];

impl Recipe {
    pub fn new(base: BlockName, cells: [u8; 2], heights: Vec<i16>) -> Self {
        Self {
            base: Base::Game(base),
            cells,
            lift_rule: LIFT_RULE,
            heights,
            grounds: None,
            holes: None,
            made: BTreeMap::new(),
            open_ends: None,
            more: Map::new(),
        }
    }

    /// Without what is only a word for the editor: it changes no shape, and can be any text.
    pub(crate) fn forget_open_ends(&mut self) {
        self.open_ends = None;
    }

    /// Whether everything in it is known here. Only then the shapes can be made anew.
    pub fn is_understood(&self) -> bool {
        self.more.is_empty()
    }

    /// Whether somebody has given some of its fields another ground.
    pub fn is_painted(&self) -> bool {
        let mut fields = self.grounds.iter().flat_map(|g| &g.1);
        fields.any(Option::is_some)
    }

    /// # Errors
    /// [`RecipeError::NotARecipe`], [`RecipeError::Field`], and [`RecipeError::Newer`] for a version or a ground that is not known here.
    pub fn read(bytes: &[u8]) -> Result<Self, RecipeError> {
        let text = std::str::from_utf8(bytes).ok();
        let text = text.filter(|t| t.len() <= MAX_RECIPE);
        let text = text.ok_or(RecipeError::NotARecipe)?;
        let Ok(Value::Object(mut json)) = serde_json::from_str(text) else {
            return Err(RecipeError::NotARecipe);
        };
        is_clear(text).map_err(RecipeError::Field)?;
        let version = number(json.remove("version").as_ref(), "version")?;
        if version > VERSION {
            return Err(RecipeError::Newer(format!("version {version}")));
        }
        let lift_rule = rule(json.remove("rule").as_ref(), "rule")?;
        let base = json.remove("base");
        let base = match base.as_ref().and_then(Value::as_str) {
            Some("file") => Base::File,
            name => {
                let name = name.and_then(BlockName::parse);
                Base::Game(name.ok_or(RecipeError::Field("base"))?)
            }
        };
        let cells = json.remove("cells");
        let cells = cells.as_ref().and_then(Value::as_array).and_then(|a| {
            let one = |v: &Value| u8::try_from(v.as_u64()?).ok();
            let all: Option<Vec<u8>> = a.iter().map(one).collect();
            <[u8; 2]>::try_from(all?).ok()
        });
        let cells = cells.ok_or(RecipeError::Field("cells"))?;
        let [nx, nz] = cells.map(|c| usize::from(c) * FIELDS);
        let one = |v: &Value| i16::try_from(v.as_i64()?).ok();
        let heights = json.remove("heights");
        let heights = rows(heights.as_ref(), [nx + 1, nz + 1], &one);
        let heights = heights.ok_or(RecipeError::Field("heights"))?;
        // Also how high they are.
        Lift::new(cells, &heights)?;
        let grounds = match json.remove("ground") {
            None | Some(Value::Null) => None,
            Some(Value::Object(mut o)) => {
                let wrong = || RecipeError::Field("ground");
                let rule = rule(o.remove("rule").as_ref(), "ground")?;
                let word = |v: &Value| match v {
                    Value::Null => Some(None),
                    v => Some(Some(v.as_str()?.to_owned())),
                };
                let fields = o.remove("fields");
                let fields = rows(fields.as_ref(), [nx, nz], &word);
                let known = |s: Option<String>| match s {
                    None => Ok(None),
                    Some(s) => match Ground::parse(&s) {
                        Some(g) => Ok(Some(g)),
                        // Somebody else's words are not repeated.
                        None => Err(RecipeError::Newer("one of its grounds".into())),
                    },
                };
                let fields = fields.ok_or_else(wrong)?.into_iter().map(known);
                let fields = fields.collect::<Result<_, _>>()?;
                if !o.is_empty() {
                    return Err(RecipeError::Newer("something about its ground".into()));
                }
                Some((rule, fields))
            }
            Some(_) => return Err(RecipeError::Field("ground")),
        };
        let holes = match json.remove("holes") {
            None | Some(Value::Null) => None,
            Some(Value::Object(mut o)) => {
                let rule = rule(o.remove("rule").as_ref(), "holes")?;
                let fields = o.remove("fields");
                let fields = rows(fields.as_ref(), [nx, nz], &|v| match v.as_u64()? {
                    n @ 0..=1 => Some(n == 1),
                    _ => None,
                });
                if !o.is_empty() {
                    return Err(RecipeError::Newer("something about its holes".into()));
                }
                Some((rule, fields.ok_or(RecipeError::Field("holes"))?))
            }
            Some(_) => return Err(RecipeError::Field("holes")),
        };
        let made = match json.remove("made") {
            None | Some(Value::Null) => BTreeMap::new(),
            Some(Value::Object(o)) => {
                let is_sum = |s: &str| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit());
                let one = |(name, v): (String, Value)| {
                    let sum = v.as_str().filter(|s| is_sum(s))?;
                    Some((name, sum.to_ascii_lowercase()))
                };
                let all: Option<_> = o.into_iter().map(one).collect();
                all.ok_or(RecipeError::Field("made"))?
            }
            Some(_) => return Err(RecipeError::Field("made")),
        };
        Ok(Self {
            base,
            cells,
            lift_rule,
            heights,
            grounds,
            holes,
            made,
            open_ends: json.remove("open_ends"),
            more: json,
        })
    }

    /// The entry: a row of heights on each line, by x, so that a person can read and change it.
    pub fn write(&self) -> Vec<u8> {
        let base = match self.base {
            Base::Game(name) => name.to_string(),
            Base::File => "file".into(),
        };
        let table = |all: Vec<Value>, wide: usize| {
            let rows: Vec<String> = all
                .chunks(wide)
                .map(|r| format!("    {}", Value::from(r.to_vec())))
                .collect();
            format!("[\n{}\n  ]", rows.join(",\n"))
        };
        let wide = usize::from(self.cells[1]) * FIELDS;
        let heights = self.heights.iter().map(|h| json!(h)).collect();
        let mut lines = vec![
            ("version", json!(VERSION).to_string()),
            ("rule", json!(self.lift_rule).to_string()),
            ("base", json!(base).to_string()),
            ("cells", json!(self.cells).to_string()),
            ("heights", table(heights, wide + 1)),
        ];
        if let Some((rule, fields)) = &self.grounds {
            let fields = fields.iter().map(|g| json!(g.map(Ground::name))).collect();
            let fields = table(fields, wide);
            lines.push((
                "ground",
                format!("{{ \"rule\": {rule}, \"fields\": {fields} }}"),
            ));
        }
        if let Some((rule, fields)) = &self.holes {
            let fields = fields.iter().map(|h| json!(u8::from(*h))).collect();
            let fields = table(fields, wide);
            let holes = format!("{{ \"rule\": {rule}, \"fields\": {fields} }}");
            lines.push(("holes", holes));
        }
        if let Some(ends) = &self.open_ends {
            lines.push(("open_ends", ends.to_string()));
        }
        if !self.made.is_empty() {
            lines.push(("made", json!(self.made).to_string()));
        }
        let more = self.more.iter().map(|(k, v)| (k.as_str(), v.to_string()));
        let lines = lines.into_iter().chain(more);
        let lines: Vec<String> = lines.map(|(k, v)| format!("  {}: {v}", json!(k))).collect();
        format!("{{\n{}\n}}\n", lines.join(",\n")).into_bytes()
    }

    /// Makes the shapes out of a game, and holds them against those in [`Recipe::made`], if any are named there. `read`: a file of the game by its path.
    ///
    /// **A form that stays as it was is not made:** what is not in a block's file is the game's, and the tracks that only have that form stay the game's too. So a dip or a hole has no shape
    /// for the ground. That is as permanent as the rules.
    ///
    /// # Errors
    /// [`RecipeError`].
    pub fn make(
        &self,
        catalog: &Catalog,
        read: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    ) -> Result<Lifted, RecipeError> {
        if !self.is_understood() {
            let names: Vec<&str> = self.more.keys().map(String::as_str).collect();
            let is_plain =
                |n: &&str| n.len() <= 20 && n.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
            let names: Vec<&str> = names.into_iter().filter(is_plain).collect();
            let what = if names.is_empty() {
                "all that is in it".into()
            } else {
                names.join(", ")
            };
            return Err(RecipeError::Newer(what));
        }
        let Base::Game(name) = self.base else {
            return Err(RecipeError::Newer("a base of one's own".into()));
        };
        let (environment, block) = (name.environment, name.id);
        let piece = catalog.env(environment).pieces.get(&block);
        let found = piece.and_then(|p| Some((p, catalog.shape(p)?)));
        let (piece, footprint) = found.ok_or(LiftError::NoSuchBlock(block))?;
        let is = [footprint.sx(), footprint.sz()];
        if is != self.cells {
            let says = self.cells;
            return Err(RecipeError::Cells { name, says, is });
        }
        let change = Change {
            lift_rule: self.lift_rule,
            cm: &self.heights,
            grounds: self.grounds.as_ref().map(|(rule, all)| (*rule, &all[..])),
            holes: self.holes.as_ref().map(|(rule, all)| (*rule, &all[..])),
        };
        let mut lifted = change_block(&change, catalog, environment, block, read)?;
        let has_ground = self
            .grounds
            .iter()
            .any(|(_, all)| all.iter().any(Option::is_some));
        let has_holes = self.holes.iter().any(|(_, all)| all.contains(&true));
        let stays = |is_on_the_ground: bool| {
            let is_level = |h: &i16| *h == 0 || *h < 0 && is_on_the_ground;
            let is_whole = is_on_the_ground || !has_holes;
            !has_ground && is_whole && self.heights.iter().all(is_level)
        };
        for (shape, form) in [&mut lifted.ground, &mut lifted.raised]
            .into_iter()
            .zip(forms(environment, piece))
        {
            if form.is_some_and(|f| stays(f.is_on_the_ground)) {
                *shape = None;
            }
        }
        if lifted.ground.is_none() && lifted.raised.is_none() {
            return Err(RecipeError::Nothing);
        }
        for (name, shape) in SHAPES.into_iter().zip([&lifted.ground, &lifted.raised]) {
            let says = self.made.get(name);
            let is_said = SHAPES.iter().any(|n| self.made.contains_key(*n));
            if is_said && says.cloned() != shape.as_ref().map(sum) {
                return Err(RecipeError::OtherShape(name));
            }
        }
        Ok(lifted)
    }

    /// Whether this shape is what came out of it. If not, somebody has changed it elsewhere, and what the recipe says is not what is driven on.
    pub fn has_made(&self, is_raised: bool, shape: &Shape) -> bool {
        self.made.get(SHAPES[usize::from(is_raised)]) == Some(&sum(shape))
    }

    /// The same of a look. One that is not named here was changed elsewhere, and is what is to be seen; else the recipe is.
    pub fn has_made_look(&self, is_raised: bool, look: &Look) -> bool {
        self.made.get(LOOKS[usize::from(is_raised)]) == Some(&hex(&look.sum()))
    }

    /// Notes the look that came out for one form. `None`: there is none.
    pub fn note_look(&mut self, is_raised: bool, look: Option<&Look>) {
        let name = LOOKS[usize::from(is_raised)];
        match look {
            Some(look) => self.made.insert(name.into(), hex(&look.sum())),
            None => self.made.remove(name),
        };
    }

    /// Notes what came out, so that a change made elsewhere is seen, and whoever gets only the recipe can compare.
    pub fn note(&mut self, lifted: &Lifted) {
        for (name, shape) in SHAPES.into_iter().zip([&lifted.ground, &lifted.raised]) {
            match shape {
                Some(shape) => self.made.insert(name.into(), sum(shape)),
                None => self.made.remove(name),
            };
        }
    }
}

fn sum(shape: &Shape) -> String {
    hex(&shape.sum())
}

fn hex(sum: &[u8]) -> String {
    sum.iter().map(|b| format!("{b:02x}")).collect()
}

fn number(v: Option<&Value>, key: &'static str) -> Result<u64, RecipeError> {
    let n = v.and_then(Value::as_u64);
    n.filter(|n| *n > 0).ok_or(RecipeError::Field(key))
}

fn rule(v: Option<&Value>, key: &'static str) -> Result<u32, RecipeError> {
    u32::try_from(number(v, key)?).map_err(|_| RecipeError::Field(key))
}

/// A list of so many rows with so many in each, one behind the other.
fn rows<T>(
    v: Option<&Value>,
    [high, wide]: [usize; 2],
    one: &dyn Fn(&Value) -> Option<T>,
) -> Option<Vec<T>> {
    let rows = v?.as_array().filter(|r| r.len() == high)?;
    let row = |r: &Value| -> Option<Vec<T>> {
        let r = r.as_array().filter(|r| r.len() == wide)?;
        r.iter().map(one).collect()
    };
    let all: Option<Vec<Vec<T>>> = rows.iter().map(row).collect();
    Some(all?.into_iter().flatten().collect())
}

#[cfg(test)]
mod tests {
    use super::super::lift::{Kind, fields};
    use super::*;

    fn hill() -> Recipe {
        let cells = [1, 2];
        let base = BlockName::parse("sta/0x02").unwrap();
        let mut r = Recipe::new(base, cells, Kind::Hill.usual(2).heights(cells));
        let mut all = vec![None; fields(cells)];
        all[17] = Some(Ground::Boost);
        all[127] = Some(Ground::EngineOff);
        r.grounds = Some((1, all));
        let mut holes = vec![false; fields(cells)];
        holes[9] = true;
        r.holes = Some((1, holes));
        r.made.insert(
            "ground.hzc".into(),
            "0123456789abcdef0123456789abcdef01234567".into(),
        );
        r
    }

    #[test]
    fn it_comes_back_as_it_was() {
        let bytes = hill().write();
        let text = std::str::from_utf8(&bytes).unwrap();
        // 9 rows of heights, 8 of fields.
        assert_eq!(
            text.lines().count(),
            2 + 4 + 1 + 9 + 1 + 1 + 8 + 1 + 1 + 8 + 1 + 1
        );
        assert_eq!(Recipe::read(&bytes), Ok(hill()));
        // What nobody knows is kept, and nothing is made then.
        let more = text.replacen('{', "{ \"parts\": [1], \"open_ends\": [\"x\"],", 1);
        let read = Recipe::read(more.as_bytes()).unwrap();
        assert!(!read.is_understood() && hill().is_understood());
        assert_eq!(Recipe::read(&read.write()), Ok(read));
        // The open ends change no shape.
        let ends = text.replacen('{', "{ \"open_ends\": [\"x\"],", 1);
        assert!(Recipe::read(ends.as_bytes()).unwrap().is_understood());
    }

    #[test]
    fn what_is_refused() {
        let bytes = hill().write();
        let text = std::str::from_utf8(&bytes).unwrap();
        let with = |a: &str, b: &str| {
            assert!(text.contains(a), "{a}");
            Recipe::read(text.replacen(a, b, 1).as_bytes()).unwrap_err()
        };
        assert_eq!(Recipe::read(b"{}"), Err(RecipeError::Field("version")));
        assert_eq!(Recipe::read(b"[1]"), Err(RecipeError::NotARecipe));
        assert_eq!(with("sta/0x02", "sta/2"), RecipeError::Field("base"));
        assert_eq!(with("[1,2]", "[2,1]"), RecipeError::Field("heights"));
        assert_eq!(with("[0,0,0", "[0,0"), RecipeError::Field("heights"));
        assert_eq!(with("100", "100.5"), RecipeError::Field("heights"));
        assert_eq!(
            with("100", "1101"),
            RecipeError::Lift(LiftError::Height(1101))
        );
        assert_eq!(with("01234567\"", "\""), RecipeError::Field("made"));
        assert_eq!(
            with("\"rule\": 1", "\"rule\": 1, \"rule\": 1"),
            RecipeError::Field("a field that is there twice")
        );
        // Of a later version: neither guessed at nor passed over, and its words are not repeated.
        let newer = [
            with("\"version\": 1", "\"version\": 2"),
            with("boost", "ice"),
            with("\"holes\": {", "\"holes\": { \"deep\": 1,"),
            with("\"fields\"", "\"more\": 1, \"fields\""),
        ];
        assert!(newer.iter().all(|e| matches!(e, RecipeError::Newer(_))));
        assert!(!newer[1].to_string().contains("ice"));
    }
}
