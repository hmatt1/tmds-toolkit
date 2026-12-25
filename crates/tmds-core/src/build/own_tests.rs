//! What a track carries, on a made-up block. With the game's own: `tests/own_in_a_track.rs`.

use std::sync::Arc;

use super::super::{Block, Layout, Rules};
use super::*;
use crate::blocks::lift::points;
use crate::blocks::{Look, Shape};
use crate::ghosts::TrackLayout;
use crate::pieces::Environment;

/// Something to drive on, made up: it is as high as its number.
fn shape(n: i32) -> Shape {
    let corners = [
        [0, n, 0],
        [0, n, 40_000],
        [40_000, n, 0],
        [40_000, n, 40_000],
    ];
    let triangles = [([0, 1, 2], 0), ([2, 1, 3], 0)];
    Shape::build(&corners, &triangles, None).expect("a shape").0
}

/// A block's file as the editor leaves it.
fn file(name: &str, base: &str, height: i16) -> BlockFile {
    let base = BlockName::parse(base).expect("a name");
    let mut heights = vec![0; points([1, 1])];
    heights[40] = height;
    let mut recipe = Recipe::new(base, [1, 1], heights);
    let ground = shape(height.into());
    recipe.made.insert("ground.hzc".into(), hex(&ground.sum()));
    let part = Part {
        shape: Some(ground),
        ..Part::default()
    };
    let block = OwnBlock {
        environment: base.environment,
        stands_for: base.id,
        ground: part,
        raised: Part::default(),
    };
    let mut file = BlockFile::new(block, BlockId([7; 8]), name, [1; 3]);
    file.set_recipe(&recipe);
    file
}

pub(crate) fn hill(name: &str, base: &str, height: i16) -> Arc<Carried> {
    Arc::new(Carried::of(&file(name, base, height)).expect("a hill"))
}

#[test]
fn it_comes_back_as_it_was() {
    let mut mine = file("Hill", "sta/0x02", 200);
    mine.author = Some("Jo".into());
    mine.licence = Some(Licence::CcBy);
    let mut mine = mine.as_ones_own(BlockId([9; 8]));
    mine.revision = 4;
    let one = Carried::of(&mine).expect("a hill");
    let text = one.json().to_string();
    assert!(text.len() < 1000, "{} bytes", text.len());
    // Nothing of what came out of it, but its checksum.
    assert!(!text.contains("made") && text.contains("\"stands_for\":\"sta/0x02\""));
    let again = Carried::read(&serde_json::from_str(&text).expect("JSON")).expect("ours");
    assert_eq!((&again, again.about()), (&one, one.about()));
    assert_eq!(
        (again.sums(), again.stands_for()),
        (one.sums(), one.stands_for())
    );
    let about = again.about();
    assert_eq!(
        (about.revision, &*about.name, &about.author),
        (4, "Hill", &None)
    );
    assert_eq!(about.based_on, mine.based_on);
    assert_eq!(OwnKey::parse(&one.key().to_string()), Some(one.key()));
    assert_eq!(
        format!("{one:?}"),
        format!("{} in place of sta/0x02", one.key())
    );

    // What this version doesn't know stays, and makes another one of it.
    let mut more = one.json().clone();
    more["later"] = json!([1]);
    more["based_on"][0]["mail"] = json!("jo@example.com");
    let more = Carried::read(&more).expect("ours");
    assert_eq!(more.json()["later"], json!([1]));
    assert_ne!(more.key(), one.key());
    assert_eq!(more.only_known(), one);
    assert_eq!(one.only_known(), one);
}

/// Whoever changes it further gets a file of it, and nothing of what is known is lost on the way.
#[test]
fn it_is_a_file_again() {
    let mut mine = file("Hill", "sta/0x02", 200);
    mine.author = Some("Jo".into());
    mine.licence = Some(Licence::CcBy);
    let mut mine = mine.as_ones_own(BlockId([9; 8]));
    (mine.revision, mine.author) = (4, Some("Al".into()));
    let one = Carried::of(&mine).expect("a hill");
    let back = one.file((*mine.block).clone(), [1; 3]);
    let back = BlockFile::read(&back.write().expect("a file")).expect("ours");
    assert_eq!(Carried::of(&back), Ok(one));
    assert_eq!((back.id, back.revision), (mine.id, 4));
    assert_eq!(
        (&back.author, &back.based_on),
        (&mine.author, &mine.based_on)
    );
    // It says that it was made of the game's block, as every file out of the editor does.
    let from = |f: &BlockFile| f.origin(None).answer();
    assert_eq!(from(&back), crate::blocks::FromTheGame::Yes);
}

/// **What goes to others is a list of what may.** Whatever else is in a block, now or in a later version, does not go.
#[test]
fn only_what_was_done_goes_to_others() {
    let mut mine = file("Annas Huegel", "sta/0x02", 200);
    mine.author = Some("Anna Muster".into());
    let one = Carried::of(&mine).expect("a hill");
    let mut odd = one.json().clone();
    odd["mail"] = json!("anna@example.com");
    odd["shape"] = json!("SFpD");
    odd["recipe"]["open_ends"] = json!(["Annas"]);
    let odd = Carried::read(&odd).expect("it is only kept");
    let given = odd.to_give(false).expect("nobody minds");
    let keys = |j: &Value| -> Vec<String> {
        let mut all: Vec<String> = j.as_object().expect("fields").keys().cloned().collect();
        all.sort_unstable();
        all
    };
    let fields = "author based_on ground id licence name raised recipe revision stands_for";
    assert_eq!(keys(given.json()).join(" "), fields);
    let recipe = "base cells heights rule version";
    assert_eq!(keys(&given.json()["recipe"]).join(" "), recipe);
    let text = given.json().to_string();
    for private in ["Anna", "Muster", "example", "SFpD", "open_ends"] {
        assert!(!text.contains(private), "{private}: {text}");
    }
    assert_eq!(given.about().name, NAMELESS);
    // The same one to drive on, and known again.
    assert_eq!((given.sums(), given.recipe()), (one.sums(), one.recipe()));
    assert_eq!(
        (given.about().id, given.about().revision),
        (one.about().id, 1)
    );
    let named = odd.to_give(true).expect("nobody minds");
    assert_eq!(named, one);
    // Nobody can say what that is.
    let mut later = one.json().clone();
    later["recipe"]["mesh"] = json!([1, 2, 3]);
    let later = Carried::read(&later).expect("it is only kept");
    assert_eq!(later.to_give(true), Err(NotGiven::Unknown));
}

/// Whoever wants to be asked is asked, and whoever wants to be named is named, whatever is ticked.
#[test]
fn the_makers_of_a_block_are_heard() {
    let of = |licence: Option<Licence>, before: &[Option<Licence>]| {
        let mut f = file("Hill", "sta/0x02", 200);
        for (i, l) in (1..).zip(before) {
            (f.author, f.licence) = (Some(format!("Maker {i}")), l.clone());
            f = f.as_ones_own(BlockId([i; 8]));
        }
        f.licence = licence;
        Carried::of(&f).expect("a hill")
    };
    let no = |o: Carried| o.to_give(true).expect_err("not without a word");
    let by = Some(Licence::CcBy);
    assert_eq!(no(of(Some(Licence::Ask), &[])), NotAllowed::Asks.into());
    let other = Some(Licence::Other("mine".into()));
    assert_eq!(no(of(other, &[])), NotAllowed::Asks.into());
    let asks = NotGiven::from(NotAllowed::BaseAsks);
    assert_eq!(no(of(None, &[None])), asks);
    assert_eq!(no(of(None, &[Some(Licence::Ask), by.clone()])), asks);
    let share_alike = Some(Licence::CcBySa);
    let more = of(by.clone(), std::slice::from_ref(&share_alike));
    assert_eq!(no(more), NotAllowed::AllowsMore.into());
    assert_eq!(no(of(None, &[share_alike])), NotAllowed::NoLicence.into());
    let mut mine = file("Hill", "sta/0x02", 200);
    (mine.author, mine.licence) = (Some("Jo".into()), by.clone());
    let mine = Carried::of(&mine).expect("a hill");
    assert_eq!(mine.to_give(false).expect("it may"), mine);
    let changed = of(None, &[by]).to_give(false).expect("it may");
    assert_eq!(
        changed.about().based_on[0].author.as_deref(),
        Some("Maker 1")
    );
    // What a maker has written there besides is not for others.
    let mut odd = changed.json().clone();
    odd["based_on"][0]["mail"] = json!("jo@example.com");
    let odd = Carried::read(&odd).expect("it is only kept");
    assert_eq!(odd.to_give(false).expect("it may"), changed);
}

#[test]
fn what_is_no_recipe_is_not_carried() {
    let good = file("Hill", "sta/0x02", 200);
    let plain = |f: &BlockFile| BlockFile::new((*f.block).clone(), f.id, "Hill", [1; 3]);
    assert_eq!(Carried::of(&plain(&good)), Err(NotCarried::NoRecipe));
    let with = |change: &dyn Fn(&mut OwnBlock)| {
        let mut f = good.clone();
        change(Arc::make_mut(&mut f.block));
        Carried::of(&f)
    };
    let other = with(&|b| b.ground.shape = Some(shape(3)));
    assert_eq!(other, Err(NotCarried::OtherShape));
    let more = with(&|b| b.raised.shape = Some(shape(3)));
    assert_eq!(more, Err(NotCarried::OtherShape));
    let look = with(&|b| b.ground.look = Some(Look::new(b"glTF")));
    assert_eq!(look, Err(NotCarried::OwnLook));
    // One that came out of the recipe goes no further, and is no reason against it.
    let mut made = good.clone();
    let look = Look::new(b"glTF");
    let mut recipe = made.recipe().expect("one").expect("ours");
    recipe.made.insert("ground.glb".into(), hex(&look.sum()));
    made.set_recipe(&recipe);
    Arc::make_mut(&mut made.block).ground.look = Some(look);
    assert_eq!(Carried::of(&made), Carried::of(&good));
}

#[test]
fn what_a_stranger_writes_is_checked() {
    let good = hill("Hill", "sta/0x02", 200).json().clone();
    let with = |key: &str, v: Value| {
        let mut j = good.clone();
        j[key] = v;
        Carried::read(&j).map(|c| c.key())
    };
    let field = |key: &'static str| Err(NotCarried::Field(key));
    for (key, bad) in [
        ("stands_for", json!("sta/2")),
        ("ground", json!("12")),
        ("ground", json!("0".repeat(40))),
        ("ground", json!("G".repeat(40))),
        ("ground", json!("é".repeat(20))),
        ("ground", json!(null)),
        ("raised", json!(5)),
        ("recipe", json!("none")),
        ("id", json!("7")),
        ("revision", json!(0)),
        ("name", json!(null)),
        ("name", json!("two\nlines")),
        ("author", json!("\u{202e}oJ")),
        ("licence", json!([])),
        ("based_on", json!([{}])),
    ] {
        assert_eq!(with(key, bad.clone()), field(key), "{key}: {bad}");
    }
    assert_eq!(
        with("stands_for", json!("sta/0x03")),
        Err(NotCarried::OtherBase)
    );
    let mut newer = good["recipe"].clone();
    newer["version"] = json!(2);
    assert!(matches!(
        with("recipe", newer),
        Err(NotCarried::Recipe(RecipeError::Newer(_)))
    ));
    let upper = good["ground"].as_str().expect("a checksum").to_uppercase();
    assert_eq!(
        with("ground", json!(upper)),
        field("ground"),
        "one way to write it"
    );
    assert_eq!(
        Carried::read(&json!([])),
        Err(NotCarried::Field("the whole of it"))
    );
}

fn at(id: u8, z: u8, own: Option<OwnKey>) -> Block {
    let cell = [8, 0, z];
    Block {
        id,
        cell,
        turn: 0,
        own,
    }
}

#[test]
fn a_layout_has_what_its_blocks_wear() {
    let sta = Environment::Stadium;
    let (low, high) = (hill("Low", "sta/0x02", 100), hill("High", "sta/0x02", 300));
    let mut l =
        Layout::from_blocks(sta, &[at(2, 1, None), at(2, 2, None), at(3, 3, None)]).unwrap();
    let plain = l.clone();
    assert!(!l.wear(0, Some(low.key())), "the track doesn't have it yet");
    let key = l.carry(Arc::clone(&low));
    assert!(l.wear(1, Some(key)) && l != plain && !l.has_same_blocks(&plain));
    assert!(!l.wear(2, Some(key)), "it stands for another block");
    assert!(!l.wear(9, None));
    let blocks: Vec<Block> = l.blocks().map(|(_, b)| b).collect();
    assert_eq!(
        Layout::from_blocks(sta, &blocks),
        None,
        "never the game's in silence"
    );
    assert_eq!(
        Layout::with_own(sta, &blocks, [Arc::clone(&low), high]),
        Some(l.clone())
    );
    // What stands nowhere is let go of, and not before.
    let taken = l.take(1).expect("it was there");
    assert_eq!((l.own().len(), l.has_own()), (0, false));
    assert_eq!(l.put(taken), Some(1));
    l.take(1);
    l.tidy();
    assert_eq!(l.put(taken), None);
    let c = super::super::rules::tests::catalog();
    let there = Block {
        cell: [3, 0, 3],
        id: 1,
        ..taken
    };
    let no = Rules::new(&c).place(&Layout::new(sta), there, None);
    assert_eq!(no.unwrap_err(), super::super::Cannot::NotCarried);
}

/// Two with the same shapes are one kind, whatever they are called, and only what is driven on makes another track.
#[test]
fn a_name_makes_no_other_track() {
    let c = super::super::rules::tests::catalog();
    let sta = Environment::Stadium;
    let (a, b) = (
        hill("Hill", "sta/0x02", 100),
        hill("My hill", "sta/0x02", 100),
    );
    let other = hill("Hill", "sta/0x02", 200);
    assert!(a.key() != b.key() && a.sums() == b.sums());
    let print = |own: [&Arc<Carried>; 2]| {
        let blocks = [at(2, 1, Some(own[0].key())), at(2, 2, Some(own[1].key()))];
        let l = Layout::with_own(sta, &blocks, own.map(Arc::clone)).expect("few");
        TrackLayout::of_layout(&l, 1, &c)
    };
    assert_eq!(print([&a, &a]), print([&a, &b]));
    assert_eq!(print([&a, &b]).own_kinds().len(), 1);
    assert_eq!(print([&a, &other]).own_kinds().len(), 2);
    assert_ne!(print([&a, &other]), print([&other, &a]));
    let plain = Layout::from_blocks(sta, &[at(2, 1, None), at(2, 2, None)]).expect("few");
    let plain = TrackLayout::of_layout(&plain, 1, &c);
    assert_eq!(print([&a, &b]).plain(), plain);
    assert_eq!(TrackLayout::parse(plain.bytes()), Some(plain));
    let both = print([&a, &other]);
    assert_eq!(TrackLayout::parse(both.bytes()), Some(both));
}

/// Where a road ends the heights say. What the recipe says of it can be any text, and is none of a track's business.
#[test]
fn open_ends_do_not_go_along() {
    let mut mine = file("Hill", "sta/0x02", 200);
    let plain = Carried::of(&mine).expect("a hill");
    let mut recipe = mine.recipe().expect("one").expect("ours").write();
    let at = recipe.iter().position(|b| *b == b'{').expect("a list") + 1;
    recipe.splice(at..at, *b" \"open_ends\": [\"jo@example.com\"],");
    let recipe = Recipe::read(&recipe).expect("ours");
    assert!(recipe.is_understood());
    mine.set_recipe(&recipe);
    let one = Carried::of(&mine).expect("a hill");
    assert_eq!(one, plain, "it is the same block");
    assert!(!one.json().to_string().contains("example.com"));
    let mut theirs = plain.json().clone();
    theirs["recipe"]["open_ends"] = json!("jo@example.com");
    let theirs = Carried::read(&theirs).expect("nothing is wrong with it");
    assert_eq!(theirs.only_known(), plain);
}
