//! `mask.set` and `mask.remove` (plan 6D Task 5): exact inverses (the previous mask, or none;
//! the removed `mask.*` keyframes back on undo), the matte checks (`INVALID_OP` for an asset
//! of another kind, `NOT_FOUND` for none), locked tracks, `$`-bound mattes, and conflicts by
//! the item's mask parameters, like the effect ops'.

use crate::common;

use std::collections::BTreeMap;

use common::ids_json::ids_cover_every_id_in_json;
use common::*;
use fin_core::{
    ApplyMode, AssetAdd, AssetKind, ChangeKind, CommittedTx, CoreError, EffectAdd, EntityKind,
    Interp, Item, KeyframeSet, Mask, MaskRemove, MaskSet, MemIds, Op, ParamSet, ParamValue,
    Project, VideoInfo, apply_internal, apply_tx, apply_tx_mode, rebase_tx,
};
use serde_json::json;

fn matte_add(id: &str) -> Op {
    AssetAdd {
        kind: AssetKind::Matte,
        ..AssetAdd::media(
            id,
            fin_core::AssetLocation::project("media/matte.mp4"),
            secs(100),
            Some(VideoInfo::coded(1920, 1080, secs(30))),
            None,
            "fp2:b5eb50603c46184f9aea1f23e02d2bf8e1701705b08a16d671e841efa1118fd4",
        )
    }
    .into()
}

fn mask(matte: &str, feather: f64) -> Mask {
    Mask {
        matte: matte.into(),
        feather,
        choke: 0.0,
        invert: false,
    }
}

fn set_mask(item: &str, m: Mask) -> Op {
    MaskSet {
        item: item.into(),
        mask: m,
        keyframes: BTreeMap::new(),
    }
    .into()
}

fn remove_mask(item: &str) -> Op {
    MaskRemove { item: item.into() }.into()
}

fn key(item: &str, path: &str, at: i64, v: f64) -> Op {
    KeyframeSet {
        item: item.into(),
        path: path.into(),
        key: None,
        at: Some(secs(at)),
        value: ParamValue::Number(v),
        interp: Interp::Linear,
    }
    .into()
}

fn item<'a>(p: &'a Project, id: &str) -> &'a Item {
    p.timelines[0]
        .tracks
        .iter()
        .flat_map(|t| &t.items)
        .find(|i| i.id == id)
        .unwrap_or_else(|| panic!("no item {id}"))
}

fn code<T: std::fmt::Debug>(r: Result<T, CoreError>) -> String {
    r.unwrap_err().code
}

/// Clips `c1` and `c2` of media `a1` on `t1`, and mattes `a2` and `a3`.
fn with_mattes() -> Project {
    let p = with_clips(&[4, 4]);
    apply(&p, vec![matte_add("$m"), matte_add("$n")]).project
}

/// The item paths a change list records on `id`.
fn paths(a: &fin_core::Applied, id: &str) -> Vec<String> {
    a.diff
        .changes
        .iter()
        .filter(|c| c.id == id && c.kind == EntityKind::Item)
        .map(|c| {
            assert_eq!(c.change, ChangeKind::Updated);
            assert_eq!(c.track.as_deref(), Some("t1"));
            c.path.clone().unwrap_or_default()
        })
        .collect()
}

const MASK_PATHS: [&str; 4] = ["mask.matte", "mask.feather", "mask.choke", "mask.invert"];

#[test]
fn mask_set_then_undo_exact() {
    let p = with_mattes();
    let op = set_mask("c1", mask("a2", 4.0));
    ids_cover_every_id_in_json(&op);
    assert_eq!(op.ids(), ["c1", "a2"]);
    let a = golden_apply(&p, vec![op]);
    assert_eq!(item(&a.project, "c1").common.mask, Some(mask("a2", 4.0)));
    assert_eq!(a.inverse, vec![remove_mask("c1")]);
    assert_eq!(paths(&a, "c1"), MASK_PATHS);
    // The mask's params are the item's again.
    let b = golden_apply(
        &a.project,
        vec![
            ParamSet {
                item: "c1".into(),
                path: "mask.choke".into(),
                value: Some(ParamValue::Number(2.0)),
            }
            .into(),
        ],
    );
    assert_eq!(
        item(&b.project, "c1").common.mask.as_ref().unwrap().choke,
        2.0
    );
}

#[test]
fn mask_replace_inverse_restores_previous() {
    let p = with_mattes();
    let masked = apply(&p, vec![set_mask("c1", mask("a2", 4.0))]).project;
    let mut next = mask("a3", 0.0);
    next.invert = true;
    let a = golden_apply(&masked, vec![set_mask("c1", next.clone())]);
    assert_eq!(item(&a.project, "c1").common.mask, Some(next));
    assert_eq!(a.inverse, vec![set_mask("c1", mask("a2", 4.0))]);
    // A replace keeps the keyframes that animate the mask.
    let keyed = apply(&masked, vec![key("c1", "mask.feather", 1, 8.0)]).project;
    let a = golden_apply(&keyed, vec![set_mask("c1", mask("a3", 0.0))]);
    assert_eq!(
        item(&a.project, "c1").common.keyframes["mask.feather"].len(),
        1
    );
    // An old free-string matte (naming no asset) comes back on undo as it was.
    let mut old = p.clone();
    old.timelines[0].tracks[0].items[0].common.mask = Some(mask("ar1", 0.0));
    let a = golden_apply(&old, vec![set_mask("c1", mask("a2", 0.0))]);
    assert_eq!(a.inverse, vec![set_mask("c1", mask("ar1", 0.0))]);
}

#[test]
fn mask_remove_restores_keyframes_on_undo() {
    let p = with_mattes();
    let keyed = apply(
        &p,
        vec![
            set_mask("c1", mask("a2", 4.0)),
            key("c1", "mask.feather", 1, 8.0),
            key("c1", "mask.feather", 3, 2.0),
            key("c1", "mask.choke", 2, 1.0),
            key("c1", "opacity", 1, 0.5),
        ],
    )
    .project;
    let a = golden_apply(&keyed, vec![remove_mask("c1")]);
    let common = &item(&a.project, "c1").common;
    assert_eq!(common.mask, None);
    assert_eq!(
        common.keyframes.keys().collect::<Vec<_>>(),
        ["opacity"],
        "only the mask's keyframes go"
    );
    let [Op::MaskSet(back)] = &a.inverse[..] else {
        panic!("{:?}", a.inverse)
    };
    assert_eq!(back.mask, mask("a2", 4.0));
    assert_eq!(
        back.keyframes.keys().collect::<Vec<_>>(),
        ["mask.choke", "mask.feather"]
    );
    ids_cover_every_id_in_json(&a.inverse[0]);
    // The removed keys are recorded as the paths are.
    let recorded = paths(&a, "c1");
    for p in MASK_PATHS {
        assert!(recorded.iter().any(|r| r == p), "{p} in {recorded:?}");
    }
    assert!(recorded.iter().any(|r| r.starts_with("mask.feather#")));
    // After the undo the keys keep their ids and still edit by id.
    let undone = undo(&a);
    assert_eq!(undone, keyed);
    let kid = item(&undone, "c1").common.keyframes["mask.feather"][0]
        .id
        .clone();
    let b = apply(
        &undone,
        vec![
            KeyframeSet {
                item: "c1".into(),
                path: "mask.feather".into(),
                key: Some(kid),
                at: None,
                value: ParamValue::Number(5.0),
                interp: Interp::Linear,
            }
            .into(),
        ],
    );
    assert_eq!(
        item(&b.project, "c1").common.keyframes["mask.feather"][0].value,
        ParamValue::Number(5.0)
    );
    // No mask to remove.
    assert_eq!(code(try_apply(&p, vec![remove_mask("c1")])), "NOT_FOUND");
}

#[test]
fn mask_set_non_matte_refused() {
    let p = with_mattes();
    let e = try_apply(&p, vec![set_mask("c1", mask("a1", 0.0))]).unwrap_err();
    assert_eq!(e.code, "INVALID_OP");
    assert_eq!(e.details["asset"], "a1");
    assert_eq!(e.details["kind"], "media");
    let fix = e.fix.as_deref().unwrap_or_default();
    assert!(fix.contains("matte"), "{fix}");
    // A value out of range is the registry's refusal, a non-finite one structural.
    assert_eq!(
        code(try_apply(&p, vec![set_mask("c1", mask("a2", -1.0))])),
        "INVALID_RANGE"
    );
    assert_eq!(
        code(try_apply(&p, vec![set_mask("c1", mask("a2", f64::NAN))])),
        "INVALID_RANGE"
    );
    // Keyframes are an undo's to put back, never a client's.
    let Op::MaskSet(mut s) = set_mask("c1", mask("a2", 0.0)) else {
        unreachable!()
    };
    s.keyframes.insert("mask.feather".into(), vec![]);
    assert_eq!(code(try_apply(&p, vec![Op::MaskSet(s)])), "INVALID_OP");
}

/// `mask.choke`'s domain is −1000…1000 both ways (a negative choke grows the edge, owner
/// 2026-11-15): −1000 and 1000 are accepted as a stored value and as a keyframe, −1000.5 and
/// 1000.5 refused `INVALID_RANGE` as before.
#[test]
fn mask_choke_domain_edges() {
    let p = with_mattes();
    let choked = |c: f64| Mask {
        choke: c,
        ..mask("a2", 0.0)
    };
    for edge in [-1000.0, 1000.0] {
        let b = apply(&p, vec![set_mask("c1", choked(edge))]);
        assert_eq!(
            item(&b.project, "c1").common.mask.as_ref().unwrap().choke,
            edge
        );
        let k = apply(&b.project, vec![key("c1", "mask.choke", 1, edge)]);
        assert_eq!(
            item(&k.project, "c1").common.keyframes["mask.choke"][0].value,
            ParamValue::Number(edge)
        );
    }
    for past in [-1000.5, 1000.5] {
        assert_eq!(
            code(try_apply(&p, vec![set_mask("c1", choked(past))])),
            "INVALID_RANGE",
            "{past}"
        );
        let b = apply(&p, vec![set_mask("c1", choked(0.0))]);
        assert_eq!(
            code(try_apply(
                &b.project,
                vec![key("c1", "mask.choke", 1, past)]
            )),
            "INVALID_RANGE",
            "{past} keyed"
        );
    }
}

#[test]
fn mask_set_unknown_asset_not_found() {
    let p = with_mattes();
    let e = try_apply(&p, vec![set_mask("c1", mask("a9", 0.0))]).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["id"]),
        ("NOT_FOUND", &"a9".into())
    );
    assert_eq!(
        code(try_apply(&p, vec![set_mask("c9", mask("a2", 0.0))])),
        "NOT_FOUND"
    );
    assert_eq!(code(try_apply(&p, vec![remove_mask("c9")])), "NOT_FOUND");
}

#[test]
fn mask_set_locked_track_refused() {
    let p = with_mattes();
    let masked = apply(&p, vec![set_mask("c2", mask("a2", 0.0))]).project;
    let mut locked = masked.clone();
    locked.timelines[0].tracks[0].lock = true;
    for op in [set_mask("c1", mask("a2", 0.0)), remove_mask("c2")] {
        assert_eq!(code(try_apply(&locked, vec![op])), "TRACK_LOCKED");
    }
}

#[test]
fn mask_set_binding_resolves() {
    let p = with_clips(&[4]);
    let a = golden_apply(&p, vec![matte_add("$m"), set_mask("c1", mask("$m", 0.0))]);
    let matte = &a.bindings["$m"];
    assert_eq!(
        &item(&a.project, "c1").common.mask.as_ref().unwrap().matte,
        matte
    );
    // The matte in use cannot be removed.
    assert_eq!(
        code(try_apply(
            &a.project,
            vec![Op::AssetRemove { id: matte.clone() }]
        )),
        "ASSET_IN_USE"
    );
    // An unbound placeholder is refused.
    assert_eq!(
        code(try_apply(&p, vec![set_mask("c1", mask("$x", 0.0))])),
        "UNBOUND_PLACEHOLDER"
    );
    // An undo's restore resolves a placeholder matte bound earlier in its transaction.
    let restore: Op = MaskSet {
        item: "c1".into(),
        mask: mask("$m", 0.0),
        keyframes: BTreeMap::new(),
    }
    .into();
    let got = apply_internal(
        &p,
        &tx(vec![matte_add("$m"), restore]),
        &mut MemIds::after(&p),
    )
    .unwrap();
    assert_eq!(
        item(&got.project, "c1").common.mask.as_ref().unwrap().matte,
        got.bindings["$m"]
    );
}

// ---- rebase ----

fn commit(p: &Project, ops: Vec<Op>, rev: u64, tx_id: &str) -> (Project, CommittedTx) {
    let mut t = tx(ops);
    t.tx_id = tx_id.into();
    t.base_rev = rev - 1;
    let t = fin_core::canonicalize(p, &t).unwrap();
    let a = apply_tx(p, &t, &mut MemIds::after(p)).unwrap_or_else(|e| panic!("{tx_id}: {e}"));
    (
        a.project,
        CommittedTx {
            min_schema_version: None,
            rev,
            tx: t,
            diff: a.diff,
            bindings: a.bindings,
            link: None,
        },
    )
}

fn rebase_ops(base: &Project, theirs: Vec<Op>, ours: Vec<Op>) -> Result<Project, CoreError> {
    let (head, c) = commit(base, theirs, 1, "tx-a");
    let mut t = tx(ours);
    t.tx_id = "tx-b".into();
    rebase_tx(base, &head, &t, &[c], &mut MemIds::after(&head)).map(|r| r.applied.project)
}

fn reason(e: &CoreError) -> String {
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    e.details["reason"].as_str().unwrap().to_string()
}

fn blur(item: &str) -> Op {
    EffectAdd {
        item: item.into(),
        id: "$fx".into(),
        kind: "blur".into(),
        at: None,
        params: BTreeMap::new(),
    }
    .into()
}

#[test]
fn mask_ops_rebase_conflict_like_effects() {
    let p = with_mattes();
    // Two branches setting different masks on one item conflict.
    let e = rebase_ops(
        &p,
        vec![set_mask("c1", mask("a2", 0.0))],
        vec![set_mask("c1", mask("a3", 0.0))],
    )
    .unwrap_err();
    assert_eq!(reason(&e), "SAME_PARAM");
    // A mask and an unrelated effect on the same item merge, either way round.
    let got = rebase_ops(&p, vec![blur("c1")], vec![set_mask("c1", mask("a2", 0.0))]).unwrap();
    let c1 = &item(&got, "c1").common;
    assert_eq!((c1.effects.len(), c1.mask.is_some()), (1, true));
    let got = rebase_ops(&p, vec![set_mask("c1", mask("a2", 0.0))], vec![blur("c1")]).unwrap();
    assert!(item(&got, "c1").common.mask.is_some());
    // Masks on different items merge.
    let got = rebase_ops(
        &p,
        vec![set_mask("c1", mask("a2", 0.0))],
        vec![set_mask("c2", mask("a3", 0.0))],
    )
    .unwrap();
    assert!(item(&got, "c2").common.mask.is_some());
    // A removal meets a concurrent edit of the mask's params.
    let masked = apply(&p, vec![set_mask("c1", mask("a2", 0.0))]).project;
    let feather: Op = ParamSet {
        item: "c1".into(),
        path: "mask.feather".into(),
        value: Some(ParamValue::Number(3.0)),
    }
    .into();
    let e = rebase_ops(&masked, vec![remove_mask("c1")], vec![feather]).unwrap_err();
    assert_eq!(reason(&e), "SAME_PARAM");
    // The matte's removal (once the mask is gone) meets a mask naming it.
    let e = rebase_ops(
        &masked,
        vec![
            set_mask("c1", mask("a3", 0.0)),
            Op::AssetRemove { id: "a2".into() },
        ],
        vec![set_mask("c2", mask("a2", 0.0))],
    )
    .unwrap_err();
    assert_eq!(reason(&e), "REMOVED");
}

// ---- audio tracks ----

/// `with_mattes()` plus clip `c3` of `a1` on the audio track `t2`.
fn with_audio_clip() -> Project {
    let p = with_mattes();
    apply(
        &p,
        vec![insert("$x", "t2", secs(0), "a1", secs(0), secs(4))],
    )
    .project
}

fn mismatch(e: &CoreError, item: &str, track: &str) {
    assert_eq!(e.code, "TRACK_KIND_MISMATCH", "{e:?}");
    assert_eq!(
        (
            &e.details["item"],
            &e.details["track"],
            &e.details["trackKind"]
        ),
        (&json!(item), &json!(track), &json!("audio")),
        "{e:?}"
    );
    let fix = e.fix.as_deref().unwrap_or_default();
    assert!(fix.contains("video track"), "{fix}");
}

fn replays(p: &Project, op: Op) {
    apply_tx_mode(p, &tx(vec![op]), &mut MemIds::after(p), ApplyMode::Replay).unwrap();
}

#[test]
fn mask_set_on_audio_item_refused_under_policy_only() {
    let p = with_audio_clip();
    assert_eq!(item(&p, "c3").id, "c3");
    let op = set_mask("c3", mask("a2", 0.0));
    mismatch(&try_apply(&p, vec![op.clone()]).unwrap_err(), "c3", "t2");
    replays(&p, op);
}

#[test]
fn masked_item_moved_onto_audio_track_refused() {
    let p = with_audio_clip();
    let p = apply(&p, vec![set_mask("c1", mask("a2", 0.0))]).project;
    let mv: Op = fin_core::ItemMove {
        item: "c1".into(),
        track: "t2".into(),
        at: secs(20),
        mode: fin_core::InsertMode::Ripple,
    }
    .into();
    mismatch(&try_apply(&p, vec![mv.clone()]).unwrap_err(), "c1", "t2");
    replays(&p, mv);
}

#[test]
fn masked_item_restored_onto_audio_track_refused() {
    let p = apply(&with_mattes(), vec![set_mask("c2", mask("a2", 0.0))]).project;
    let deleted = apply(&p, vec![delete("c2")]);
    let Op::ItemRestore(mut r) = deleted.inverse[0].clone() else {
        panic!("{:?}", deleted.inverse)
    };
    apply_internal(
        &deleted.project,
        &tx(vec![Op::ItemRestore(r.clone())]),
        &mut MemIds::after(&deleted.project),
    )
    .unwrap();
    r.track = "t2".into();
    let e = apply_internal(
        &deleted.project,
        &tx(vec![Op::ItemRestore(r)]),
        &mut MemIds::after(&deleted.project),
    )
    .unwrap_err();
    mismatch(&e, "c2", "t2");
}

#[test]
fn masked_item_in_track_restored_as_audio_refused() {
    let p = apply(&with_mattes(), vec![set_mask("c2", mask("a2", 0.0))]).project;
    let removed = apply(
        &p,
        vec![
            fin_core::TrackRemove {
                track: "t1".into(),
                with_items: true,
            }
            .into(),
        ],
    );
    let Op::TrackRestore(mut r) = removed.inverse[0].clone() else {
        panic!("{:?}", removed.inverse)
    };
    apply_internal(
        &removed.project,
        &tx(vec![Op::TrackRestore(r.clone())]),
        &mut MemIds::after(&removed.project),
    )
    .unwrap();
    r.track.kind = fin_core::TrackKind::Audio;
    let e = apply_internal(
        &removed.project,
        &tx(vec![Op::TrackRestore(r)]),
        &mut MemIds::after(&removed.project),
    )
    .unwrap_err();
    mismatch(&e, "c2", "t1");
}

#[test]
fn undo_of_remove_across_another_set_conflicts() {
    let p = with_mattes();
    let masked = apply(&p, vec![set_mask("c1", mask("a2", 0.0))]).project;
    // Ours: the inverse of removing the mask (a `mask.set`); theirs: another mask set.
    let removed = apply(&masked, vec![remove_mask("c1")]);
    let e = rebase_ops(
        &removed.project,
        vec![set_mask("c1", mask("a3", 0.0))],
        removed.inverse.clone(),
    )
    .unwrap_err();
    assert_eq!(reason(&e), "SAME_PARAM");
}

#[test]
fn internal_mask_set_with_keyframes_onto_masked_item_refused() {
    let p = with_mattes();
    let keyed = apply(
        &p,
        vec![
            set_mask("c1", mask("a2", 4.0)),
            key("c1", "mask.feather", 1, 8.0),
        ],
    )
    .project;
    let removed = apply(&keyed, vec![remove_mask("c1")]);
    let Op::MaskSet(s) = removed.inverse[0].clone() else {
        panic!("{:?}", removed.inverse)
    };
    assert!(!s.keyframes.is_empty());
    // Onto an item that is masked again, the keys do not come back.
    let again = apply(&removed.project, vec![set_mask("c1", mask("a3", 0.0))]).project;
    let e = apply_internal(
        &again,
        &tx(vec![Op::MaskSet(s)]),
        &mut MemIds::after(&again),
    )
    .unwrap_err();
    assert_eq!(e.code, "INVALID_OP");
}
