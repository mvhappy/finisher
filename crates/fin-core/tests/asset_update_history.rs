//! `asset.update` across histories (plan 7G Task 9, OD11, OD12): copies of its undo carried
//! over two hops, rebased beside the font pins it moves, and the face a moved pin lands on.

use crate::common;

use std::collections::BTreeMap;

use common::memlog::MemLog;
use common::stale::{conflict_reason, rebase_over};
use common::*;
use fin_core::{
    AssetAdd, AssetKind, AssetUpdate, AudioInfo, FontFace, FontFile, FontFormat, FontPin,
    FontPinOp, FontSource, FontUnpin, Op, Project, VideoInfo, font_key,
};

/// The face the default caption style uses.
const KEY: &str = "Inter|700|normal";

fn face(index: u32, weight: u16) -> FontFace {
    FontFace {
        index,
        family: "Inter".into(),
        weight,
        italic: false,
        scripts: vec!["Latn".into()],
    }
}

fn font_file(sha: char, faces: Vec<FontFace>) -> FontFile {
    FontFile {
        sha256: sha.to_string().repeat(64),
        size: 1000 + u64::from(sha),
        format: FontFormat::Ttf,
        faces,
    }
}

/// Inter 700 (face 0) and 400 (face 1).
fn file_a() -> FontFile {
    font_file('a', vec![face(0, 700), face(1, 400)])
}

/// Inter 400 (face 0) and 700 (face 1).
fn file_b() -> FontFile {
    font_file('b', vec![face(0, 400), face(1, 700)])
}

fn update(id: &str, kind: AssetKind, path: &str, fp: &str) -> AssetUpdate {
    AssetUpdate {
        id: id.into(),
        kind,
        location: fin_core::AssetLocation::project(path.trim_start_matches('/')),
        fingerprint: fp_of(fp),
        content_hash: None,
        duration: None,
        video: None,
        audio: None,
        image: None,
        lottie: None,
        font: None,
        lut: None,
        pins: BTreeMap::new(),
    }
}

fn font_update(file: FontFile) -> Op {
    let tag = file.sha256[..1].to_string();
    AssetUpdate {
        font: Some(file),
        ..update(
            "a1",
            AssetKind::Font,
            &format!("/fonts/inter-{tag}.ttf"),
            &format!("fp-{tag}"),
        )
    }
    .into()
}

/// The pin of face `index` of `file` (font asset `a1`).
fn pin_on(file: &FontFile, index: u32) -> FontPin {
    let f = file.faces.iter().find(|f| f.index == index).unwrap();
    FontPin {
        family: f.family.clone(),
        weight: f.weight,
        italic: f.italic,
        face: f.index,
        sha256: file.sha256.clone(),
        size: file.size,
        format: file.format,
        scripts: f.scripts.clone(),
        source: FontSource::Asset { asset: "a1".into() },
    }
}

fn pin_op(pin: FontPin) -> Op {
    FontPinOp {
        key: font_key(&pin.family, pin.weight, pin.italic),
        pin,
        fallback: None,
    }
    .into()
}

/// Font asset `a1` holding `file`, with no pin.
fn font_asset(file: FontFile) -> Project {
    let mut add = AssetAdd::media(
        "$f",
        fin_core::AssetLocation::project("fonts/inter-a.ttf"),
        secs(1),
        None,
        None,
        "fp2:cdd4b177f8ace0216b4d633e403dd9b5fac90b934b623fae87ab3ec49f5a99aa",
    );
    add.kind = AssetKind::Font;
    add.duration = None;
    add.font = Some(file);
    apply(&project(), vec![add.into()]).project
}

/// Font asset `a1` (file `a`) with `Inter|700|normal` pinned to its face 0.
fn pinned_font() -> Project {
    apply(&font_asset(file_a()), vec![pin_op(pin_on(&file_a(), 0))]).project
}

/// Media asset `a1` with a video stream and no audio.
fn silent() -> Project {
    let video = VideoInfo::coded(1920, 1080, secs(30));
    let add = AssetAdd::media(
        "$a",
        fin_core::AssetLocation::project("media/a.mov"),
        secs(100),
        Some(video),
        None,
        "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f",
    );
    apply(&project(), vec![add.into()]).project
}

/// The update of `silent`'s `a1` to a file with an audio stream too.
fn gain_audio() -> Op {
    AssetUpdate {
        duration: Some(secs(100)),
        video: Some(VideoInfo::coded(1920, 1080, secs(30))),
        audio: Some(AudioInfo {
            sample_rate: 48_000,
            channels: 2,
        }),
        ..update("a1", AssetKind::Media, "/media/a2.mov", "fp-2")
    }
    .into()
}

/// `u1` and its undo `z1` on `main`, merged into `br`, then `br` merged into `third`; both
/// branches forked before `u1`. The second merge carries the merge copy of the undo.
fn merge_then_merge(genesis: &Project, u: Op) -> Project {
    let mut log = MemLog::new(genesis.clone());
    log.fork("br", "main", 0);
    log.fork("third", "main", 0);
    log.commit("main", "u1", "alice", vec![u]);
    log.undo("main", "alice", "z1").unwrap();
    log.merge("main", "br", "carol", "m1", false).unwrap();
    log.merge("br", "third", "carol", "m2", false).unwrap();
    log.state("third")
}

/// `u1` and its undo `z1` on `main`, both picked into `br`, then `br` merged into `third`;
/// both branches forked before `u1`. The merge carries the pick copy of the undo.
fn pick_then_merge(genesis: &Project, u: Op) -> Project {
    let mut log = MemLog::new(genesis.clone());
    log.fork("br", "main", 0);
    log.fork("third", "main", 0);
    log.commit("main", "u1", "alice", vec![u]);
    log.undo("main", "alice", "z1").unwrap();
    log.pick("u1", "br", "dave", "k1").unwrap().unwrap();
    log.pick("z1", "br", "dave", "k2").unwrap().unwrap();
    log.merge("br", "third", "carol", "m2", false).unwrap();
    log.state("third")
}

/// A copy of an `asset.update` undo that moved a pin back carries `pins`, which only an
/// inverse may: the second hop must re-run it as the undo it copies.
#[test]
fn two_hop_merge_of_a_pin_moving_undo() {
    let p = pinned_font();
    let third = merge_then_merge(&p, font_update(file_b()));
    assert_eq!(third.fonts.pins[KEY], pin_on(&file_a(), 0));
    assert_eq!(third.assets["a1"], p.assets["a1"]);
}

#[test]
fn two_hop_pick_of_a_pin_moving_undo() {
    let p = pinned_font();
    let third = pick_then_merge(&p, font_update(file_b()));
    assert_eq!(third.fonts.pins[KEY], pin_on(&file_a(), 0));
    assert_eq!(third.assets["a1"], p.assets["a1"]);
}

/// The undo of an update that gained a stream removes it, which `streamsMissing` refuses for
/// a client edit only.
#[test]
fn two_hop_merge_of_a_stream_gain_undo() {
    let p = silent();
    let third = merge_then_merge(&p, gain_audio());
    assert_eq!(third.assets["a1"], p.assets["a1"]);
}

#[test]
fn two_hop_pick_of_a_stream_gain_undo() {
    let p = silent();
    let third = pick_then_merge(&p, gain_audio());
    assert_eq!(third.assets["a1"], p.assets["a1"]);
}

/// Rebased beside the pins it moves (CORE-1: a re-run is judged where it lands).
#[test]
fn update_rebased_beside_pins() {
    let p = pinned_font();
    // Their unpin of the key ours moves: at the head there is no pin to move.
    let r = rebase_over(
        &p,
        vec![FontUnpin::new(KEY).into()],
        vec![font_update(file_b())],
    );
    let head = r
        .expect("the update applies where no pin is left")
        .applied
        .project;
    assert!(head.fonts.pins.is_empty());
    assert_eq!(head.assets["a1"].font, Some(file_b()));
    // Their pin of the new file's face beside ours: the pin names the old file at its base and
    // the new one is refused at the head (font.pin checks the asset's file).
    let bare = font_asset(file_a());
    let e = rebase_over(
        &bare,
        vec![font_update(file_b())],
        vec![pin_op(pin_on(&file_a(), 0))],
    )
    .unwrap_err();
    assert_eq!(conflict_reason(&e), "INVALID_OP", "{e:?}");
    // Our update over their pin: the new pin moves with the file.
    let r = rebase_over(
        &bare,
        vec![pin_op(pin_on(&file_a(), 0))],
        vec![font_update(file_b())],
    )
    .unwrap();
    assert_eq!(r.applied.project.fonts.pins[KEY], pin_on(&file_b(), 1));
}

/// A moved pin keeps its face index when the new file has the same face there, else takes
/// the first face with its family, weight and slope.
#[test]
fn moved_pin_keeps_its_index_when_it_matches() {
    // Inter 400 at faces 0 and 1 of the new file; the pin was on face 1 of the old.
    let p = apply(&font_asset(file_a()), vec![pin_op(pin_on(&file_a(), 1))]).project;
    let twins = font_file('c', vec![face(0, 400), face(1, 400), face(2, 700)]);
    let a = golden_apply(&p, vec![font_update(twins.clone())]);
    assert_eq!(a.project.fonts.pins["Inter|400|normal"], pin_on(&twins, 1));
    // The face at the old index is another weight: the first match is taken.
    let shifted = font_file('d', vec![face(0, 400), face(1, 700), face(2, 400)]);
    let a = golden_apply(&p, vec![font_update(shifted.clone())]);
    assert_eq!(
        a.project.fonts.pins["Inter|400|normal"],
        pin_on(&shifted, 0)
    );
}

/// Our unpin rebased over their update that moved the pin: `font.unpin` touches the pin's
/// `sha256`, which the update changed, so the two meet (`SAME_PARAM`).
#[test]
fn unpin_over_a_pin_moving_update_conflicts() {
    let p = pinned_font();
    let e = rebase_over(
        &p,
        vec![font_update(file_b())],
        vec![FontUnpin::new(KEY).into()],
    )
    .unwrap_err();
    assert_eq!(conflict_reason(&e), "SAME_PARAM", "{e:?}");
}

/// Our update over their unpin of the key and a pin of it to another font asset: the update
/// moves only pins still naming its asset, so it applies and the key stays where they put it.
#[test]
fn update_over_a_key_repinned_to_another_asset() {
    let p = pinned_font();
    let other = font_file('c', vec![face(0, 700)]);
    let mut add = AssetAdd::media(
        "$g",
        fin_core::AssetLocation::project("fonts/other.ttf"),
        secs(1),
        None,
        None,
        "fp2:0d6d5bfc11e00185a953d7dffc9309e66fcdb82b05685f91922e20737196b2d9",
    );
    add.kind = AssetKind::Font;
    add.duration = None;
    add.font = Some(other.clone());
    let p = apply(&p, vec![add.into()]).project;
    let a2 = p.assets.keys().find(|k| *k != "a1").unwrap().clone();
    let mut pin = pin_on(&other, 0);
    pin.source = FontSource::Asset { asset: a2.clone() };
    let r = rebase_over(
        &p,
        vec![FontUnpin::new(KEY).into(), pin_op(pin.clone())],
        vec![font_update(file_b())],
    )
    .expect("the update applies; the key names another asset");
    let head = r.applied.project;
    assert_eq!(head.fonts.pins[KEY], pin);
    assert_eq!(head.assets["a1"].font, Some(file_b()));
}
