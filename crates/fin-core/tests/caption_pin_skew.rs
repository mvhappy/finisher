//! #316 (arch D48; plan arch-vocabularies Task 4): caption pins are the first real additive
//! step. A reader one schema behind meets `CaptionStyle.safeArea` and `.origin`, `style.add`'s
//! `safeArea` and `origin`, and the op `style.setSafeArea`, none of which it knows.
//!
//! **The older reader.** This code is that reader once the new members are names it does not
//! know: [`as_older`] renames every new key inside the record's ops (`safeArea`, `origin`) and
//! the new op's name to ones no version defines, and stamps the record one version up with
//! this code's version as its floor, which is exactly what a schema-9 reader sees of a
//! schema-10 record. It must keep every known field equal to the newer writer's state, less
//! the new members ([`known`]).

use crate::common;

use std::collections::BTreeMap;

use common::memlog::MemLog;
use common::*;
use fin_core::history::LogRec;
use fin_core::upgrade::{
    Partial, RECORD_FLOOR_KEY, SNAPSHOT_FLOOR_KEY, StepClass, read_record, read_snapshot,
    step_class,
};
use fin_core::{
    CaptionBlock, InsertMode, ItemBody, ItemInsert, Op, ParamValue, Project, SCHEMA_VERSION,
    SafeArea, StyleAdd, StyleSet, StyleSetSafeArea, Track, TrackKind, TrackRemove, Word,
    apply_committed_tolerant, encode_record,
};
use serde_json::{Map, Value, json};

const S: u32 = SCHEMA_VERSION;

/// The keys and op names this step adds, and what the older reader sees in their place.
const RENAMED: &[(&str, &str)] = &[
    ("safeArea", "unknownKey1"),
    ("origin", "unknownKey2"),
    ("style.setSafeArea", "unknown.op"),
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

/// `p` without the members this step adds: what the older reader can hold.
fn known(p: &Project) -> Project {
    let mut p = p.clone();
    for s in p.styles.values_mut() {
        s.safe_area = None;
        s.origin = None;
    }
    p
}

/// The older reader's read and replay of `rec` on `before`: its state and `Partial`.
fn older_replay(rec: &LogRec, before: &Project) -> (Project, Option<Partial>) {
    let (record, partial) = read_record(as_older(rec)).unwrap();
    let dropped = partial
        .as_ref()
        .map(|p| p.dropped.clone())
        .unwrap_or_default();
    let (a, skipped) =
        apply_committed_tolerant(&known(before), &record.intent, &record.bindings, &dropped)
            .unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    (a.project, partial)
}

fn area(left: u32) -> SafeArea {
    SafeArea {
        zone: Some("custom".into()),
        width: 1080,
        height: 1920,
        top: 100,
        bottom: 100,
        left,
        right: 100,
    }
}

/// Caption track `t3` and a pinned copy `st1` of `preset:bold` with `area(200)`, and the
/// record that made it.
fn pinned() -> (MemLog, LogRec) {
    let mut log = MemLog::new(project_with_track());
    let rec = log.commit("main", "tx-style", "ann", vec![add_pinned()]);
    (log, rec)
}

fn add_pinned() -> Op {
    StyleAdd {
        id: "$st".into(),
        name: "Bold".into(),
        from: None,
        set: [("text.size".to_string(), ParamValue::Number(72.0))].into(),
        safe_area: Some(area(200)),
        origin: Some("preset:bold".into()),
    }
    .into()
}

fn caption(id: &str, at: i64) -> Op {
    ItemInsert {
        id: id.into(),
        track: "t3".into(),
        at: secs(at),
        duration: secs(2),
        mode: InsertMode::Overwrite,
        body: ItemBody::Caption {
            block: CaptionBlock {
                words: vec![Word {
                    text: "hi".into(),
                    start: secs(0),
                    end: secs(1),
                }],
                style: "st1".into(),
                overrides: BTreeMap::new(),
                source: None,
            },
        },
    }
    .into()
}

/// The step is additive, but the floor no longer stays 9: 10 → 11 (`track.closeRange`, #724) is
/// breaking, and so is 12 → 13 (`caption.merge` drops the source, #728), so the floor is 13,
/// the version, and a record of this version (15, past the additive 14 → 15 of the content
/// language) carries 14 (it carried 11 at 12, past the additive 11 → 12 of the mask list, #314). A schema-9 or schema-10 reader of a record holding a pinned style meets data one
/// breaking step above it (`NEWER_FORMAT {class: breaking}`; `newer_format.rs`), whatever this
/// step's own class. The stand-in reader of this file still models the additive 9 → 10 read:
/// the newer record stamped with the older reader's version as its floor. (The test-only skew
/// step past it, #317, stamps its own version; its breaking class raises the floor to that
/// version.)
#[test]
fn the_step_is_additive_but_the_floor_is_raised_by_the_later_breaking_steps() {
    assert_eq!(fin_core::REAL_SCHEMA_VERSION, 15);
    assert_eq!(step_class(9), Some(StepClass::Additive));
    assert_eq!(step_class(10), Some(StepClass::Breaking));
    assert_eq!(step_class(12), Some(StepClass::Breaking));
    assert_eq!(step_class(13), Some(StepClass::Breaking));
    assert_eq!(step_class(14), Some(StepClass::Additive));
    #[cfg(not(feature = "test-skew-breaking"))]
    {
        assert_eq!(fin_core::MIN_READER_SCHEMA, 14);
        let (_, rec) = pinned();
        let v: Value = serde_json::from_slice(&encode_record(&rec.record)).unwrap();
        assert_eq!(v["schemaVersion"], json!(S));
        // 15 writes floor 14 (the additive 14 → 15); so does the additive skew build (#317),
        // one version up.
        let want = Some(json!(14));
        assert_eq!(v.get(RECORD_FLOOR_KEY).cloned(), want);
    }
}

#[test]
fn older_reader_keeps_the_style_and_reports_ignored_keys() {
    let (log, rec) = pinned();
    let (state, partial) = older_replay(&rec, &project_with_track());
    let p = partial.unwrap();
    assert_eq!((p.skipped_ops, p.ignored_keys), (0, 2), "{p:?}");
    assert_eq!(state, known(&log.state("main")));
    assert_eq!(state.styles["st1"].text.size, 72.0);
}

#[test]
fn older_reader_skips_set_safe_area() {
    let (mut log, _) = pinned();
    let before = log.state("main");
    let rec = log.commit(
        "main",
        "tx-area",
        "ann",
        vec![
            StyleSetSafeArea {
                style: "st1".into(),
                area: Some(area(300)),
            }
            .into(),
        ],
    );
    let (state, partial) = older_replay(&rec, &before);
    let p = partial.unwrap();
    assert_eq!(
        (p.skipped_ops, p.ignored_keys, p.dropped.clone()),
        (1, 0, vec![0]),
        "{p:?}"
    );
    assert_eq!(state, known(&log.state("main")));
}

#[test]
fn older_reader_gets_the_same_known_fields_from_style_set_safe_zone() {
    let (mut log, _) = pinned();
    let before = log.state("main");
    let rec = log.commit(
        "main",
        "tx-zone",
        "ann",
        vec![
            StyleSet {
                style: "st1".into(),
                path: "safeZone".into(),
                value: Some(ParamValue::Text("tiktok".into())),
            }
            .into(),
        ],
    );
    // The newer writer's inverse holds a `style.setSafeArea` the older one cannot decode.
    assert_eq!(rec.record.inverse.len(), 2);
    let (state, partial) = older_replay(&rec, &before);
    assert!(partial.is_some_and(|p| p.skipped_ops >= 1 && p.dropped.is_empty()));
    assert_eq!(state, known(&log.state("main")));
    assert_eq!(state.styles["st1"].safe_zone, "tiktok");
    // Its undo is the same known fields too: the name back, the area's op skipped.
    let mid = log.state("main");
    let undone = log.undo("main", "ann", "tx-undo").unwrap();
    let (back, partial) = older_replay(&undone, &mid);
    assert_eq!(partial.unwrap().dropped, vec![1]);
    assert_eq!(back, known(&before));
}

#[test]
fn older_reader_applies_a_track_restore_holding_pinned_captions() {
    let (mut log, _) = pinned();
    log.commit(
        "main",
        "tx-caps",
        "ann",
        vec![caption("$a", 0), caption("$b", 3)],
    );
    let before = log.state("main");
    log.commit(
        "main",
        "tx-drop",
        "ann",
        vec![
            TrackRemove {
                track: "t3".into(),
                with_items: true,
            }
            .into(),
        ],
    );
    let gone = log.state("main");
    let undone = log.undo("main", "ann", "tx-undo").unwrap();
    assert_eq!(log.state("main"), before);
    let (state, partial) = older_replay(&undone, &gone);
    assert_eq!(
        partial, None,
        "a track.restore holds nothing new: applied in full"
    );
    assert_eq!(state, known(&before));
    let items = &state.timelines[0].tracks[2].items;
    assert_eq!(items.len(), 2);
}

fn project_with_track() -> Project {
    let mut p = project();
    p.timelines[0]
        .tracks
        .push(Track::new("t3", TrackKind::Caption, "C1"));
    p
}

/// The snapshot side: a state holding a pinned style (an area and an origin) as the older
/// reader sees it, one version up with this code's floor and the new keys renamed. It decodes,
/// says something was left out, and holds every known field of the newer state.
#[test]
fn older_reader_keeps_a_snapshot_holding_a_pinned_style() {
    let (log, _) = pinned();
    let newer = log.state("main");
    assert!(newer.styles["st1"].safe_area.is_some());
    let mut v = serde_json::to_value(&newer).unwrap();
    rename(&mut v);
    v["schemaVersion"] = json!(S + 1);
    v[SNAPSHOT_FLOOR_KEY] = json!(S);
    let (read, dropped) = read_snapshot(v).unwrap();
    assert!(dropped, "the renamed keys are reported as left out");
    assert_eq!(read, known(&newer));
    // Without the stand-in's renaming this code reads every member.
    let mut v = serde_json::to_value(&newer).unwrap();
    v["schemaVersion"] = json!(S + 1);
    v[SNAPSHOT_FLOOR_KEY] = json!(S);
    let (read, dropped) = read_snapshot(v).unwrap();
    assert_eq!((read, dropped), (newer, false));
}
