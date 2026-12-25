//! Giving away tracks with blocks of one's own on them, and taking them (`docs/studio/track-builder.md` 9.6), with made-up blocks. With the game's own: `tests/build_with_the_game.rs`, and
//! for every track of the game `tmds-core/tests/own_in_a_track.rs`.

use tmds_core::blocks::Licence;

use super::super::super::made_up::hill;
use super::*;

/// The road of the game's track, which can be built with: from the first block after the start on.
fn roads(l: &Layout) -> Vec<usize> {
    let all = l.blocks().filter(|(_, b)| b.id == 1);
    all.map(|(place, _)| place).collect()
}

/// The game's own track as it is, with so many hills in place of its roads.
fn with_hills(count: usize, own: &Arc<Carried>) -> Layout {
    let mut l = games_track().layout;
    let key = l.carry(Arc::clone(own));
    for place in roads(&l).into_iter().take(count) {
        assert!(l.wear(place, Some(key)));
    }
    l
}

/// Puts it into the project, with everything beside it that is nobody else's business.
fn bring_own(s: &mut Session, l: &Layout) -> u32 {
    let n = bring(s, l);
    for (own, _) in l.own() {
        let worn = l.blocks().filter(|(_, b)| b.own == Some(own.key()));
        let at = |b: Block| json!({ "block": block_name(STA, b.id), "cell": b.cell });
        let blocks: Vec<Json> = worn.map(|(_, b)| at(b)).collect();
        let wear = json!({ "track": track_key(n), "blocks": blocks, "own": own.json() });
        ok(s, "build.wear", wear);
    }
    n
}

fn given(s: &Session, n: u32, with: &GoesAlong) -> Json {
    json_of(&s.share_track(n, with).expect("a file").bytes)
}

/// A hill as `made_up::hill` makes it, with more in its file.
fn hill_by(author: Option<&str>, licence: Option<Licence>) -> Arc<Carried> {
    let mut j = hill("Annas Huegel", STA, 1, 150).json().clone();
    j["author"] = json!(author);
    j["licence"] = json!(licence.as_ref().map(Licence::name));
    Arc::new(Carried::read(&j).expect("ours"))
}

/// All of a file, down to its last value: whatever is in it that is not on this list has no business there.
fn has_only_what_may(j: &Json) {
    let is_hex = |v: &Json, len: usize| {
        let is_it = |s: &str| s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit());
        v.as_str().is_some_and(is_it)
    };
    let numbers = |v: &Json| v.as_array().is_some_and(|a| a.iter().all(Json::is_u64));
    for (key, v) in j.as_object().expect("fields") {
        let is_good = match key.as_str() {
            "format" => v == "tmds-track",
            "version" | "needs" | "laps" => v.is_u64(),
            "environment" => v == "stadium",
            "kind" => v == "race",
            "time_of_day" => v == "sunset",
            "layout" => is_hex(v, 40),
            "from" => v.as_array().expect("a list").iter().all(|p| {
                let o = p.as_object().expect("fields");
                let known = ["track", "moved", "rotation"];
                o.len() == 3 && known.iter().all(|k| o.contains_key(*k))
            }),
            // Runs of the game's track, which say nothing of it.
            "blocks" | "wears" => v.as_array().expect("a list").iter().all(numbers),
            "own" => {
                v.as_array().expect("a list").iter().for_each(is_only_done);
                true
            }
            _ => false,
        };
        assert!(is_good, "{key}: {v}");
    }
}

/// What was done to a block of the game, and two checksums.
fn is_only_done(own: &Json) {
    let o = own.as_object().expect("fields");
    let known = [
        "author",
        "based_on",
        "ground",
        "id",
        "licence",
        "name",
        "raised",
        "recipe",
        "revision",
        "stands_for",
    ];
    assert_eq!(o.len(), known.len());
    assert!(known.iter().all(|k| o.contains_key(*k)), "{own}");
    assert_eq!(own["name"], tmds_core::build::NAMELESS);
    let recipe = own["recipe"].as_object().expect("fields");
    let known = ["base", "cells", "heights", "rule", "version"];
    assert!(recipe.keys().all(|k| known.contains(&k.as_str())), "{own}");
    let rows = recipe["heights"].as_array().expect("rows").iter();
    let all: Vec<&Json> = rows.flat_map(|r| r.as_array().expect("a row")).collect();
    let pulled = all.iter().filter(|h| h.as_i64() != Some(0)).count();
    assert_eq!(
        (all.len(), pulled),
        (81, 1),
        "the one point that was pulled"
    );
}

/// **The heart of it.** All blocks of a track of the game are where the game has them, and some of them wear a hill. The file has none of them, no shape and no look, nothing of the person, and
/// the friend has the same track.
#[test]
fn a_track_of_the_game_with_hills_goes_out_without_the_game() {
    let mut s = session();
    let own = hill_by(Some("Anna Muster"), None);
    let mut odd = own.json().clone();
    odd["mail"] = json!("anna@example.com");
    odd["shape"] = json!("SFpDAAAA");
    let odd = Arc::new(Carried::read(&odd).expect("it is only kept"));
    let l = with_hills(5, &odd);
    let n = bring_own(&mut s, &l);
    let shared = s.share_track(n, &GoesAlong::default()).expect("a file");
    assert_eq!(names(&shared.goes_on_from), ["sta/easy/0"]);
    let j = json_of(&shared.bytes);
    has_only_what_may(&j);
    assert_eq!(
        (&j["needs"], &j["blocks"]),
        (&json!(4), &json!([[0, 0, l.len()]]))
    );
    assert_eq!(j["own"].as_array().map(Vec::len), Some(1));
    let text = String::from_utf8(shared.bytes.clone()).expect("text");
    for private in [
        "Anna", "Muster", "example", "SFpD", "5f0c", "secret", "Users",
    ] {
        assert!(!text.contains(private), "{private}: {text}");
    }
    // Nor the shape itself, as whoever looks for it would write it down.
    let kit = s.state().building.kit().expect("a game");
    let shape = kit.shapes_of(&own).expect("made");
    let shape = shape
        .ground
        .shape
        .as_ref()
        .expect("a shape")
        .bytes()
        .to_vec();
    for i in 0..3 {
        let part = to_base64(&shape[i..i + 24]);
        assert!(!text.contains(&part));
    }
    assert!(!text.contains(&file::to_hex(&shape[..12])));

    // The friend's game makes it, and it is the same track.
    let mut friend = session();
    let one = read_in(&friend, &shared.bytes).expect("reads");
    let (m, is_new) = friend.bring_shared(&one, None, PERSON).expect("comes");
    assert!(is_new);
    let there = &friend.state().doc.built(m).expect("there").layout;
    let plain = |l: &Layout| l.blocks().map(|(_, b)| b.plain()).collect::<Vec<_>>();
    assert_eq!(plain(there), plain(&l));
    let of = |s: &Session, n: u32| {
        let track = s.state().doc.built(n).expect("a track");
        s.state().building.kit().expect("a game").fingerprint(track)
    };
    assert_eq!(of(&friend, m), of(&s, n));
    let (theirs, count) = there.own()[0];
    assert_eq!((count, theirs.sums()), (5, own.sums()));
    // Stored and given on, it is the same once more.
    let again = friend.share_track(m, &GoesAlong::default());
    assert_eq!(json_of(&again.expect("a file").bytes), j);
}

/// Each place that wears one is a change, and nothing else is needed; fewer than five are the game's track.
#[test]
fn hills_count_as_changes() {
    let own = hill("Hill", STA, 1, 150);
    let mut s = session();
    let n = bring_own(&mut s, &with_hills(4, &own));
    let e = s
        .share_track(n, &GoesAlong::default())
        .err()
        .expect("refused");
    assert_eq!(why(&e), "the_games");
    let said = "this is Stadium B1 as the game has it, but for 4 blocks.";
    assert!(e.message.starts_with(said), "{}", e.message);
    let n = bring_own(&mut s, &with_hills(5, &own));
    s.share_track(n, &GoesAlong::default()).expect("it may go");
}

/// Names are the person's, but where a licence asks for them.
#[test]
fn names_of_blocks_need_a_word_too() {
    let mut s = session();
    let n = bring_own(&mut s, &with_hills(5, &hill_by(Some("Jo"), None)));
    let own = |j: &Json| (j["own"][0]["name"].clone(), j["own"][0]["author"].clone());
    let none = given(&s, n, &GoesAlong::default());
    assert_eq!(own(&none), (json!("Block from a friend"), Json::Null));
    let with = GoesAlong {
        block_names: true,
        ..GoesAlong::default()
    };
    assert_eq!(
        own(&given(&s, n, &with)),
        (json!("Annas Huegel"), json!("Jo"))
    );
    let mut s = session();
    let by = hill_by(Some("Jo"), Some(Licence::CcBy));
    let n = bring_own(&mut s, &with_hills(5, &by));
    let named = given(&s, n, &GoesAlong::default());
    assert_eq!(own(&named), (json!("Annas Huegel"), json!("Jo")));
    assert_eq!(named["own"][0]["licence"], "CC-BY-4.0");

    // Whoever wants to be asked is asked, and the track stays here: without the block it would be another one.
    let mut s = session();
    let asks = hill_by(Some("Jo"), Some(Licence::Ask));
    let n = bring_own(&mut s, &with_hills(5, &asks));
    let e = s
        .share_track(n, &GoesAlong::default())
        .err()
        .expect("refused");
    assert_eq!(why(&e), "block_stays");
    assert!(
        e.message.contains("wants to be asked first"),
        "{}",
        e.message
    );
    assert!(
        !e.message.contains("Annas"),
        "a name is personal: {}",
        e.message
    );
    let key = e
        .data
        .iter()
        .find(|(k, _)| *k == "own")
        .map(|(_, v)| v.clone());
    assert_eq!(key, Some(json!(asks.key().to_string())));
}

/// Of one's own from the first block on: that is the plain form, and the same holds there.
#[test]
fn a_track_of_ones_own_with_hills() {
    let mut s = session();
    let mut l = Layout::new(STA);
    let mut odd = hill_by(Some("Anna Muster"), None).json().clone();
    odd["mail"] = json!("anna@example.com");
    let key = l.carry(Arc::new(Carried::read(&odd).expect("it is only kept")));
    for n in 0..5 {
        let own = (n < 2).then_some(key);
        l.put(Block {
            own,
            ..at(1, n * 3, 0, n)
        });
    }
    let n = bring_own(&mut s, &l);
    let bytes = s
        .share_track(n, &GoesAlong::default())
        .expect("a file")
        .bytes;
    let j = json_of(&bytes);
    assert_eq!((&j["needs"], j.get("from")), (&json!(4), None));
    is_only_done(&j["own"][0]);
    let text = String::from_utf8(bytes.clone()).expect("text");
    for private in ["Anna", "Muster", "example", "5f0c", "secret", "Users"] {
        assert!(!text.contains(private), "{private}: {text}");
    }
    let one = read_in(&session(), &bytes).expect("reads");
    assert_eq!(one.track.layout.own()[0].1, 2);
}

/// A drive over the hills needs no block of its own beside the track. One over other hills in the same places was driven on another track.
#[test]
fn a_drive_over_the_hills_goes_along() {
    let mut s = session();
    let layout_of = |l: &Layout| {
        let kit = super::super::super::made_up::kit();
        TrackLayout::of_layout(l, 1, &kit.library().catalog)
    };
    let l = with_hills(5, &hill("Hill", STA, 1, 150));
    let n = bring_own(&mut s, &l);
    let with = |l: &Layout| GoesAlong {
        ghosts: vec![ghost_on(layout_of(l))],
        ..GoesAlong::default()
    };
    let shared = s.share_track(n, &with(&l)).expect("a file");
    assert!(shared.missing_blocks.is_empty());
    let one = read_in(&session(), &shared.bytes).expect("reads");
    assert_eq!(
        (one.ghosts.len(), one.left_out, one.missing_blocks.len()),
        (1, 0, 0)
    );
    // The layout is not in there either: it would bring the game's back.
    let ghost = Ghost::decode(&one.ghosts[0]).expect("a ghost");
    let Extra::Good(b) = read_extra(&one.ghosts[0], &ghost) else {
        panic!("with its buttons");
    };
    assert!(b.track.layout.is_none() && b.about.driver.is_none());
    for other in [
        with_hills(5, &hill("Hill", STA, 1, 250)),
        with_hills(4, &hill("Hill", STA, 1, 150)),
        games_track().layout,
    ] {
        let e = s.share_track(n, &with(&other)).err().expect("refused");
        assert_eq!(why(&e), "other_layout");
    }
}

/// Each of these is a file that somebody could have made to do harm.
#[test]
fn a_strangers_hills_are_made_here_or_refused() {
    let mut s = session();
    let n = bring_own(&mut s, &with_hills(5, &hill("Hill", STA, 1, 150)));
    let good = given(&s, n, &GoesAlong::default());
    let read = |change: &dyn Fn(&mut Json)| {
        let mut j = good.clone();
        change(&mut j);
        read_in(&s, j.to_string().as_bytes())
    };
    let refused = |change: &dyn Fn(&mut Json)| {
        let e = read(change).err().expect("refused");
        assert_eq!(e.kind, Kind::RefusedFile, "{}", e.message);
        why(&e).to_owned()
    };
    // Another checksum than what this game makes: `layout` first, and with a right one the block itself.
    let other = "12".repeat(20);
    assert_eq!(
        refused(&|j| j["own"][0]["ground"] = other.clone().into()),
        "other_game"
    );
    let forged = {
        let mut l = with_hills(5, &hill("Hill", STA, 1, 150));
        let mut j = l.own()[0].0.json().clone();
        j["ground"] = other.clone().into();
        let lie = Arc::new(Carried::read(&j).expect("nobody sees it there"));
        let key = l.carry(lie);
        for place in roads(&l).into_iter().take(5) {
            l.wear(place, Some(key));
        }
        let laps = good["laps"].as_u64().expect("laps") as u8;
        let kit = s.state().building.kit().expect("a game");
        let track = BuiltTrack {
            name: "x".into(),
            layout: l,
            laps,
        };
        file::to_hex(&kit.fingerprint(&track))
    };
    let lies = |j: &mut Json| {
        j["own"][0]["ground"] = other.clone().into();
        j["layout"] = forged.clone().into();
    };
    assert_eq!(refused(&lies), "own_block");
    // Another height than its checksum says.
    let higher = |j: &mut Json| j["own"][0]["recipe"]["heights"][4][4] = 160.into();
    assert_eq!(refused(&higher), "own_block");
    assert_eq!(
        refused(&|j| j["own"][0]["recipe"]["mesh"] = json!([1])),
        "newer"
    );
    assert_eq!(
        refused(&|j| j["own"][0]["recipe"]["rule"] = 99.into()),
        "newer"
    );
    assert_eq!(
        refused(&|j| j["own"][0]["stands_for"] = "sta/0x02".into()),
        "own_block"
    );
    assert_eq!(refused(&|j| j["own"][0] = json!("hill")), "own_block");
    let many = |j: &mut Json| j["own"] = json!(vec![good["own"][0].clone(); 33]);
    assert_eq!(refused(&many), "damaged");
    for wears in [
        json!([[0, 5, 1]]),
        json!([[1, 0, 0]]),
        json!([[1, 99, 0]]),
        json!([]),
    ] {
        assert_eq!(
            refused(&|j| j["wears"] = wears.clone()),
            "damaged",
            "{wears}"
        );
    }
    // Without the number nobody sees them, and then it is another track.
    assert_eq!(refused(&|j| j["needs"] = 3.into()), "other_game");
    // What a stranger puts beside it doesn't come in.
    let odd = read(&|j| {
        j["own"][0]["shape"] = json!("SFpD");
        j["own"][0]["name"] = json!("Theirs");
    });
    let odd = odd.expect("the track is whole");
    let own = odd.track.layout.own()[0].0.json().clone();
    assert_eq!((own.get("shape"), &own["name"]), (None, &json!("Theirs")));
    let hidden = |j: &mut Json| j["own"][0]["name"] = json!("\u{202e}\u{7}");
    assert_eq!(refused(&hidden), "own_block");

    // Cut off anywhere, or with any byte changed, it is refused or read, and nothing falls over.
    let plain = good.to_string().into_bytes();
    for i in 0..plain.len() {
        assert!(read_in(&s, &plain[..i]).is_err());
        for other in [0, b'9', b'"', b'[', 0xff] {
            let mut bytes = plain.clone();
            bytes[i] = other;
            let _ = read_in(&s, &bytes);
        }
    }
}

/// A program hears which blocks go along, and what they are called only if it has asked.
#[test]
fn a_program_gives_hills_too() {
    let mut s = session();
    let n = bring_own(&mut s, &with_hills(5, &hill("Annas Huegel", STA, 1, 150)));
    let key = track_key(n);
    let out = ok(
        &mut s,
        "build.export",
        json!({ "track": key, "to": "return" }),
    );
    assert_eq!(
        (&out["own"][0]["block"], &out["own"][0]["count"]),
        (&json!("sta/0x01"), &json!(5))
    );
    assert!(!out.to_string().contains("Annas"));
    let named = json!({ "track": key, "to": "return", "block_names": true });
    let named = ok(&mut s, "build.export", named);
    assert_eq!(named["own"][0]["name"], "Annas Huegel");
    let mut other = session();
    let from = json!({ "from": { "bytes": named["bytes"] } });
    let r = ok(&mut other, "build.import", from);
    assert_eq!(r["own"][0]["count"], 5);
    let got = ok(
        &mut other,
        "build.get",
        json!({ "track": "t1", "names": true }),
    );
    assert_eq!(got["own"][0]["name"], "Annas Huegel");
}
