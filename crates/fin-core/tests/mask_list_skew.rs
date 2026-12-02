//! #314 (arch D47; plan arch-vocabularies Task 6 point 7): the mask list is an additive step.
//! A reader one schema behind meets `Common.masks` and the ops `mask.add|update|move|drop`,
//! none of which it knows, and `param.set`/`keyframe.set` on `masks.*` paths it cannot resolve.
//!
//! **The older reader.** This code is that reader once the new members are names it does not
//! know: [`as_older`] renames the `masks` key inside the record's ops and the new ops' names to
//! ones no version defines, and stamps the record one version up with this code's version as
//! its floor, which is what a schema-11 reader sees of a schema-12 record. It must keep every
//! known field equal to the newer writer's state, less the new member ([`known`]).

use crate::common;

use common::memlog::MemLog;
use common::*;
use fin_core::history::LogRec;
use fin_core::upgrade::{Partial, RECORD_FLOOR_KEY, StepClass, read_record, step_class};
use fin_core::{AssetAdd, AssetKind, Op, Project, SCHEMA_VERSION, VideoInfo};
use fin_core::{apply_committed_tolerant, encode_record};
use serde_json::{Map, Value, json};

const S: u32 = SCHEMA_VERSION;

/// The keys and op names this step adds, and what the older reader sees in their place.
const RENAMED: &[(&str, &str)] = &[
    ("masks", "unknownKey1"),
    ("mask.add", "unknown.op"),
    ("mask.update", "unknown.op"),
    ("mask.move", "unknown.op"),
    ("mask.drop", "unknown.op"),
];

fn rename(v: &mut Value) {
    match v {
        Value::Object(m) => {
            let old = std::mem::take(m);
            *m = old
                .into_iter()
                .map(|(k, mut x)| {
                    rename(&mut x);
                    if k == "op"
                        && let Some((_, to)) = RENAMED.iter().find(|(f, _)| x == **f)
                    {
                        x = json!(to);
                    }
                    let k = RENAMED
                        .iter()
                        .find(|(f, _)| *f == k)
                        .map_or(k, |(_, t)| (*t).to_string());
                    (k, x)
                })
                .collect::<Map<_, _>>();
        }
        Value::Array(a) => a.iter_mut().for_each(rename),
        _ => {}
    }
}

/// `rec` as the older reader sees it (module docs).
fn as_older(rec: &LogRec) -> Value {
    let mut v: Value = serde_json::from_slice(&encode_record(&rec.record)).unwrap();
    for ptr in ["/intent/ops", "/resolved", "/inverse"] {
        if let Some(ops) = v.pointer_mut(ptr) {
            rename(ops);
        }
    }
    v["schemaVersion"] = json!(S + 1);
    v[RECORD_FLOOR_KEY] = json!(S);
    v["intent"]["schemaVersion"] = json!(S + 1);
    v
}

/// `p` without the member this step adds: what the older reader can hold.
fn known(p: &Project) -> Project {
    let mut p = p.clone();
    for tl in &mut p.timelines {
        for t in &mut tl.tracks {
            for i in &mut t.items {
                i.common.masks.clear();
            }
        }
    }
    p
}

/// The older reader's read and replay of `rec` on `before`: its state, `Partial` and the
/// indexes of the ops it skipped on replay.
fn older_replay(rec: &LogRec, before: &Project) -> (Project, Option<Partial>, Vec<usize>) {
    let (record, partial) = read_record(as_older(rec)).unwrap();
    let dropped = partial
        .as_ref()
        .map(|p| p.dropped.clone())
        .unwrap_or_default();
    let (a, skipped) =
        apply_committed_tolerant(&known(before), &record.intent, &record.bindings, &dropped)
            .unwrap();
    (a.project, partial, skipped)
}

fn op(v: Value) -> Op {
    serde_json::from_value(v).unwrap()
}

fn shape() -> Value {
    json!({ "source": { "kind": "shape", "shape": "ellipse", "center": [0.5, 0.5],
                        "size": [0.5, 0.5] }, "feather": 3.0 })
}

/// Clips `c1`, `c2` on `t1`, matte `a2`, video track `t3` with clip `c3`.
fn base() -> MemLog {
    let p = with_clips(&[4, 4]);
    let matte: Op = AssetAdd {
        kind: AssetKind::Matte,
        ..AssetAdd::media(
            "$m",
            fin_core::AssetLocation::project("media/matte.mp4"),
            secs(100),
            Some(VideoInfo::coded(1920, 1080, secs(30))),
            None,
            "fp2:b5eb50603c46184f9aea1f23e02d2bf8e1701705b08a16d671e841efa1118fd4",
        )
    }
    .into();
    let p = apply(
        &p,
        vec![
            matte,
            op(json!({ "op": "track.add", "id": "$v", "timeline": "tl1", "kind": "video" })),
        ],
    )
    .project;
    let p = apply(
        &p,
        vec![insert("$c", "t3", secs(0), "a1", secs(0), secs(4))],
    )
    .project;
    MemLog::new(p)
}

/// 11 → 12 is additive; the floor is now 13, raised by the breaking 12 → 13 (`caption.merge`
/// drops the source, #728), so a real reader at 11 refuses what this code writes. The stand-in
/// reader of this file still models the additive 11 → 12 read.
#[test]
fn the_step_is_additive_and_the_next_raises_the_floor() {
    assert_eq!(step_class(11), Some(StepClass::Additive));
    assert_eq!(step_class(12), Some(StepClass::Breaking));
    #[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
    assert_eq!(fin_core::MIN_READER_SCHEMA, 14);
}

#[test]
fn older_reader_skips_mask_ops_and_keeps_everything_else() {
    let mut log = base();
    let before = log.state("main");
    let rec = log.commit(
        "main",
        "tx-masks",
        "ann",
        vec![
            op(json!({ "op": "mask.add", "item": "c1", "id": "$k", "mask": shape() })),
            op(json!({ "op": "param.set", "item": "c1", "path": "opacity", "value": 0.5 })),
            op(
                json!({ "op": "mask.add", "item": "c2", "id": "$j", "mask": {
                "source": { "kind": "track", "track": "t3", "channel": "luma" } } }),
            ),
        ],
    );
    let (state, partial, skipped) = older_replay(&rec, &before);
    let p = partial.unwrap();
    assert_eq!((p.dropped.clone(), skipped), (vec![0, 2], vec![]), "{p:?}");
    assert_eq!(state, known(&log.state("main")));
    let c1 = &state.timelines[0].tracks[0].items[0];
    assert_eq!(c1.common.opacity, 0.5, "the known op applied");

    // A param of an entry: the older reader cannot resolve the path and skips the op.
    let mid = log.state("main");
    let rec = log.commit(
        "main",
        "tx-feather",
        "ann",
        vec![
            op(
                json!({ "op": "param.set", "item": "c1", "path": "masks.mk1.feather",
                       "value": 9.0 }),
            ),
            op(json!({ "op": "param.set", "item": "c2", "path": "opacity", "value": 0.25 })),
        ],
    );
    let (state, _, skipped) = older_replay(&rec, &mid);
    assert_eq!(skipped, vec![0]);
    assert_eq!(state, known(&log.state("main")));

    // Moves and drops, and their undo.
    let mid = log.state("main");
    log.commit(
        "main",
        "tx-two",
        "ann",
        vec![op(
            json!({ "op": "mask.add", "item": "c1", "id": "$x", "mask": shape() }),
        )],
    );
    let mid2 = log.state("main");
    let rec = log.commit(
        "main",
        "tx-move",
        "ann",
        vec![
            op(json!({ "op": "mask.move", "item": "c1", "mask": "mk3", "to": 0 })),
            op(json!({ "op": "mask.drop", "item": "c1", "mask": "mk1" })),
            op(json!({ "op": "mask.update", "item": "c2", "mask": "mk2",
                       "source": { "kind": "matte", "matte": "a2" } })),
        ],
    );
    let (state, partial, _) = older_replay(&rec, &mid2);
    assert_eq!(partial.unwrap().dropped, vec![0, 1, 2]);
    assert_eq!(state, known(&log.state("main")));
    assert_eq!(known(&mid), known(&mid2));
}

#[test]
fn older_reader_applies_a_track_restore_holding_masks() {
    let mut log = base();
    log.commit(
        "main",
        "tx-masks",
        "ann",
        vec![
            op(json!({ "op": "mask.add", "item": "c3", "id": "$k", "mask": shape() })),
            op(
                json!({ "op": "mask.add", "item": "c3", "id": "$j", "mask": {
                "source": { "kind": "matte", "matte": "a2" } } }),
            ),
            op(
                json!({ "op": "keyframe.set", "item": "c3", "path": "masks.$k.feather",
                       "at": secs(1), "value": 2.0, "interp": { "type": "linear" } }),
            ),
            op(
                json!({ "op": "keyframe.set", "item": "c3", "path": "masks.$k.feather",
                       "at": secs(3), "value": 8.0, "interp": { "type": "linear" } }),
            ),
        ],
    );
    let before = log.state("main");
    let keyed = |p: &Project| -> Vec<String> {
        let c3 = &p.timelines[0].tracks[2].items[0];
        c3.common.keyframes.keys().cloned().collect()
    };
    assert_eq!(keyed(&before), ["masks.mk1.feather"]);
    log.commit(
        "main",
        "tx-drop",
        "ann",
        vec![op(
            json!({ "op": "track.remove", "track": "t3", "withItems": true }),
        )],
    );
    let gone = log.state("main");
    let undone = log.undo("main", "ann", "tx-undo").unwrap();
    assert_eq!(log.state("main"), before);
    let (state, partial, skipped) = older_replay(&undone, &gone);
    let p = partial.expect("the unknown key is reported");
    assert_eq!(
        (p.skipped_ops, p.dropped.clone(), skipped),
        (0, vec![], vec![])
    );
    assert!(p.ignored_keys >= 1, "{p:?}");
    assert_eq!(state, known(&before), "every item back");
    let items = &state.timelines[0].tracks[2].items;
    assert_eq!(items.len(), 1);
    // The entry's keyframes come back with the item as intended residue: the older reader
    // holds them under a path it cannot resolve (inert until a newer writer reads the list).
    assert_eq!(keyed(&state), ["masks.mk1.feather"]);
    assert_eq!(
        items[0].common.keyframes["masks.mk1.feather"].len(),
        2,
        "both keys kept"
    );
}
