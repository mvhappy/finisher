//! Commit records: byte-stable encoding, placeholder resolution, upcasting.
// Some tests here pin the real schema's bytes and are off in the test-only skew builds (#317),
// which leaves their helpers unused there.
#![cfg_attr(
    any(feature = "test-skew-additive", feature = "test-skew-breaking"),
    allow(unused_imports, dead_code)
)]

use crate::common;

use std::collections::BTreeMap;

use common::*;
use fin_core::{
    CommittedTx, Diff, Edge, Link, LogPos, MAX_DROP_IDS, MIN_READER, Op, RECORD_FORMAT, Record,
    RecordKind, SCHEMA_VERSION, check_record_format, encode_record, record_format, resolve_ops,
    upcast_record, upcast_snapshot,
};
use serde_json::{Value, json};

fn bindings(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn sample() -> Record {
    let intent = tx(vec![
        av_asset("$a", secs(100)),
        insert("$c", "t1", secs(0), "$a", secs(0), secs(5)),
    ]);
    let b = bindings(&[("$a", "a1"), ("$c", "c1")]);
    let resolved = resolve_ops(&intent.ops, &b).unwrap();
    Record::new_edit(
        intent.tx_id.clone(),
        7,
        SCHEMA_VERSION,
        None,
        intent.author.clone(),
        1_700_000_000_000,
        intent,
        resolved,
        vec![
            fin_core::ItemRemove {
                id: "c1".into(),
                mode: fin_core::DeleteMode::Ripple,
            }
            .into(),
            Op::AssetRemove { id: "a1".into() },
        ],
        b,
    )
}

#[test]
fn record_roundtrip_is_byte_stable() {
    let bytes = encode_record(&sample());
    assert_ne!(bytes.last(), Some(&b'\n'), "no trailing newline");
    let parsed: Record = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(parsed, sample());
    assert_eq!(encode_record(&parsed), bytes);

    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(!text.contains(": ") && !text.contains('\n'), "compact JSON");
    let order = [
        "txId",
        "seq",
        "kind",
        "schemaVersion",
        "parentHash",
        "author",
        "committedAt",
        "intent",
        "resolved",
        "inverse",
        "bindings",
    ];
    let positions: Vec<usize> = order
        .iter()
        .map(|k| text.find(&format!("\"{k}\":")).unwrap())
        .collect();
    assert!(positions.windows(2).all(|w| w[0] < w[1]), "{text}");
    assert!(text.starts_with("{\"txId\":"));
    assert!(text.contains("\"kind\":\"edit\""));
    assert!(text.contains("\"parentHash\":null"));
}

#[test]
fn resolve_ops_substitutes_every_placeholder() {
    let ops = vec![
        av_asset("$a", secs(100)),
        insert("$c", "t1", secs(0), "$a", secs(0), secs(5)),
        Op::ClipTrim {
            clip: "$c".into(),
            edge: Edge::End,
            delta: secs(1),
        },
        Op::ClipDelete { clip: "$c".into() },
        Op::ClipDelete { clip: "c9".into() },
    ];
    let resolved = resolve_ops(&ops, &bindings(&[("$a", "a1"), ("$c", "c4")])).unwrap();
    let text = serde_json::to_string(&resolved).unwrap();
    assert!(!text.contains('$'), "{text}");
    assert_eq!(
        resolved[1],
        insert("c4", "t1", secs(0), "a1", secs(0), secs(5))
    );
    assert_eq!(resolved[4], Op::ClipDelete { clip: "c9".into() });
}

#[test]
fn resolve_ops_unbound_placeholder_errors() {
    let ops = vec![insert("$c", "t1", secs(0), "$a", secs(0), secs(5))];
    let e = resolve_ops(&ops, &bindings(&[("$c", "c1")])).unwrap_err();
    assert_eq!(e.code, "UNBOUND_PLACEHOLDER");
    assert_eq!(e.details["placeholder"], "$a");
    assert_eq!(e.details["opIndex"], 0);
}

fn record_value() -> Value {
    serde_json::from_slice(&encode_record(&sample())).unwrap()
}

#[test]
fn upcast_current_record_is_identity() {
    assert_eq!(upcast_record(record_value()).unwrap(), sample());
}

#[test]
fn upcast_current_snapshot_is_identity() {
    let p = with_clips(&[3, 4]);
    assert_eq!(
        upcast_snapshot(serde_json::to_value(&p).unwrap()).unwrap(),
        p
    );
}

#[test]
fn upcast_rejects_newer() {
    let mut v = record_value();
    v["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    let e = upcast_record(v).unwrap_err();
    assert_eq!(e.code, "NEWER_FORMAT");
    assert_eq!(e.details["schemaVersion"], SCHEMA_VERSION + 1);
    assert_eq!(e.details["supported"], SCHEMA_VERSION);
    assert!(e.fix.is_some());

    let mut p = serde_json::to_value(project()).unwrap();
    p["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    assert_eq!(upcast_snapshot(p).unwrap_err().code, "NEWER_FORMAT");
}

#[test]
fn upcast_rejects_unknown_older_and_malformed() {
    let mut v = record_value();
    v["schemaVersion"] = json!(0);
    assert_eq!(upcast_record(v).unwrap_err().code, "SCHEMA_VERSION");

    let mut v = record_value();
    v.as_object_mut().unwrap().remove("schemaVersion");
    assert_eq!(upcast_record(v).unwrap_err().code, "INVALID_FORMAT");

    let mut v = record_value();
    v["seq"] = json!("seven");
    assert_eq!(upcast_record(v).unwrap_err().code, "INVALID_FORMAT");
}

#[test]
fn upcast_unknown_kind_is_newer_format() {
    let mut v = record_value();
    v["kind"] = json!("squash");
    let e = upcast_record(v).unwrap_err();
    assert_eq!(e.code, "NEWER_FORMAT");
    assert_eq!(e.details["recordKind"], "squash");

    let mut v = record_value();
    v["kind"] = json!(3);
    assert_eq!(upcast_record(v).unwrap_err().code, "INVALID_FORMAT");

    let mut v = record_value();
    v.as_object_mut().unwrap().remove("kind");
    assert_eq!(upcast_record(v).unwrap_err().code, "INVALID_FORMAT");
}

const H: &str = "blake3:0000000000000000000000000000000000000000000000000000000000000000";

/// One link of every kind, with every optional field both set and unset.
fn every_link() -> Vec<Link> {
    vec![
        Link::Edit,
        Link::Undo {
            undoes: vec!["u2".into(), "u1".into()],
        },
        Link::Redo {
            redoes: "u3".into(),
        },
        Link::Merge {
            merge_id: "m1".into(),
            from: "br1".into(),
            origin: "o1".into(),
            source_at: None,
        },
        Link::CherryPick {
            origin: "o2".into(),
            from: "br2".into(),
            origin_hash: Some(H.into()),
            recovers: None,
        },
        Link::CherryPick {
            origin: "o2".into(),
            from: "br2".into(),
            origin_hash: None,
            recovers: None,
        },
        Link::Revert {
            reverts: "m1".into(),
        },
        Link::Checkpoint {
            name: "before-cut".into(),
            recovers: None,
        },
        Link::Branch {
            branch_id: "br3".into(),
            name: "alt".into(),
            fork_seq: 4,
            fork_hash: Some(H.into()),
            epoch: 1,
            recovers: None,
            parent: None,
            appender: None,
        },
        Link::Branch {
            branch_id: "br4".into(),
            name: "empty".into(),
            fork_seq: 0,
            fork_hash: None,
            epoch: 1,
            recovers: None,
            parent: None,
            appender: None,
        },
        Link::BranchSet {
            branch_id: "br3".into(),
            name: Some("alt2".into()),
            archived: None,
            recovers: None,
            appender: None,
            from: None,
            at: None,
        },
        Link::BranchSet {
            branch_id: "br3".into(),
            name: None,
            archived: Some(true),
            recovers: None,
            appender: None,
            from: None,
            at: None,
        },
        // Recovered stand-ins name the quarantined record they stand for (Decision 27).
        Link::CherryPick {
            origin: "o3".into(),
            from: "br2".into(),
            origin_hash: Some(H.into()),
            recovers: Some(H.into()),
        },
        Link::Checkpoint {
            name: "kept".into(),
            recovers: Some(H.into()),
        },
        Link::Branch {
            branch_id: "br5".into(),
            name: "again".into(),
            fork_seq: 0,
            fork_hash: None,
            epoch: 3,
            recovers: Some(H.into()),
            parent: None,
            appender: None,
        },
        Link::BranchSet {
            branch_id: "br3".into(),
            name: Some("alt3".into()),
            archived: None,
            recovers: Some(H.into()),
            appender: None,
            from: None,
            at: None,
        },
        // Plan 5E Decision 1: drops, undrops or both.
        Link::Drop {
            from: "br2".into(),
            drops: vec!["o1".into(), "o2".into()],
            undrops: vec![],
            recovers: None,
        },
        Link::Drop {
            from: "br2".into(),
            drops: vec![],
            undrops: vec!["o1".into()],
            recovers: None,
        },
        Link::Drop {
            from: "br2".into(),
            drops: vec!["o2".into()],
            undrops: vec!["o1".into(), "o3".into()],
            recovers: Some(H.into()),
        },
    ]
    .into_iter()
    .chain(format_4_links())
    .collect()
}

/// A device hash (`device_hash`, 64 lowercase hex).
const DEV: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// The format-4 shapes (U2 stage 2, spec 4 §4.9.2, §4.9.4): a `branch` record naming its
/// parent and appender, a merge copy with `sourceAt`, a transfer and a foreign archive.
fn format_4_links() -> Vec<Link> {
    vec![
        Link::Branch {
            branch_id: "br6".into(),
            name: "own".into(),
            fork_seq: 4,
            fork_hash: Some(H.into()),
            epoch: 1,
            recovers: None,
            parent: Some("main".into()),
            appender: Some(DEV.into()),
        },
        Link::Merge {
            merge_id: "m2".into(),
            from: "br1".into(),
            origin: "o4".into(),
            source_at: Some(LogPos {
                seq: 9,
                hash: H.into(),
            }),
        },
        Link::BranchSet {
            branch_id: "br6".into(),
            name: None,
            archived: None,
            recovers: None,
            appender: Some(DEV.into()),
            from: Some("home".into()),
            at: Some(LogPos {
                seq: 5,
                hash: H.into(),
            }),
        },
        Link::BranchSet {
            branch_id: "br6".into(),
            name: None,
            archived: Some(true),
            recovers: None,
            appender: None,
            from: None,
            at: Some(LogPos {
                seq: 5,
                hash: H.into(),
            }),
        },
    ]
}

/// `sample()` carrying `link`; kinds without ops get none.
fn linked(link: &Link) -> Record {
    let mut r = sample();
    if !link.kind().has_ops() {
        r.intent.ops.clear();
        r.resolved.clear();
        r.inverse.clear();
        r.bindings.clear();
    }
    r.set_link(link.clone());
    r
}

#[test]
fn every_kind_roundtrips_byte_stable() {
    for link in every_link() {
        let record = linked(&link);
        assert_eq!(record.kind, link.kind());
        assert_eq!(record.link().unwrap(), link);
        let bytes = encode_record(&record);
        let parsed: Record = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(parsed, record, "{link:?}");
        assert_eq!(encode_record(&parsed), bytes, "{link:?}");
        let up = upcast_record(serde_json::from_slice(&bytes).unwrap()).unwrap();
        assert_eq!(up, record, "{link:?}");

        // Link fields sit right after `kind`, in Decision 1 order, and only those present.
        let text = std::str::from_utf8(&bytes).unwrap();
        let order = [
            "kind",
            "undoes",
            "redoes",
            "mergeId",
            "from",
            "origin",
            "originHash",
            "reverts",
            "name",
            "branchId",
            "forkSeq",
            "forkHash",
            "archived",
            "recovers",
            "drops",
            "undrops",
            "parent",
            "appender",
            "sourceAt",
            "schemaVersion",
        ];
        let positions: Vec<usize> = order
            .iter()
            .filter_map(|k| text.find(&format!("\"{k}\":")))
            .collect();
        assert!(positions.windows(2).all(|w| w[0] < w[1]), "{text}");
        assert!(
            !text.contains("null,\"schemaVersion\""),
            "absent fields are omitted: {text}"
        );
    }
    // Setting another link clears the fields of the old one.
    let mut r = linked(&every_link()[8]);
    r.set_link(Link::Edit);
    assert_eq!(r.link().unwrap(), Link::Edit);
    let text = String::from_utf8(encode_record(&r)).unwrap();
    assert!(
        text.contains("\"kind\":\"edit\",\"schemaVersion\":"),
        "{text}"
    );
}

#[test]
fn edit_record_has_no_link_fields() {
    let text = String::from_utf8(encode_record(&sample())).unwrap();
    assert!(
        text.contains("\"kind\":\"edit\",\"schemaVersion\":"),
        "{text}"
    );
    assert_eq!(sample().link().unwrap(), Link::Edit);
}

#[test]
fn kind_names_are_camel_case() {
    let names = [
        (RecordKind::Edit, "edit", true, true, true),
        (RecordKind::Undo, "undo", true, true, false),
        (RecordKind::Redo, "redo", true, true, false),
        (RecordKind::Merge, "merge", false, true, false),
        (RecordKind::CherryPick, "cherryPick", true, true, false),
        (RecordKind::Revert, "revert", true, true, false),
        (RecordKind::Checkpoint, "checkpoint", false, false, false),
        (RecordKind::Branch, "branch", false, false, false),
        (RecordKind::BranchSet, "branchSet", false, false, false),
        (RecordKind::Drop, "drop", false, false, false),
        (RecordKind::Present, "present", false, false, false),
    ];
    for (kind, name, content, ops, is_4a) in names {
        assert_eq!(serde_json::to_value(kind).unwrap(), json!(name));
        assert_eq!(
            serde_json::from_value::<RecordKind>(json!(name)).unwrap(),
            kind
        );
        assert_eq!(
            (kind.is_content(), kind.has_ops(), kind.is_4a()),
            (content, ops, is_4a),
            "{name}"
        );
    }
    assert_eq!(
        serde_json::to_value(Link::Merge {
            merge_id: "m".into(),
            from: "br1".into(),
            origin: "o".into(),
            source_at: None,
        })
        .unwrap(),
        json!({"kind": "merge", "mergeId": "m", "from": "br1", "origin": "o"})
    );
    assert_eq!(
        serde_json::to_value(Link::CherryPick {
            origin: "o".into(),
            from: "br1".into(),
            origin_hash: None,
            recovers: None,
        })
        .unwrap(),
        json!({"kind": "cherryPick", "origin": "o", "from": "br1"})
    );
}

#[test]
fn link_fields_must_match_kind() {
    let value =
        |link: &Link| -> Value { serde_json::from_slice(&encode_record(&linked(link))).unwrap() };
    let links = every_link();
    let edit = value(&links[0]);
    let undo = value(&links[1]);
    let merge = value(&links[3]);
    let pick = value(&links[4]);
    let checkpoint = value(&links[7]);
    let branch = value(&links[8]);
    let root = value(&links[9]);
    let set = value(&links[10]);
    let with = |v: &Value, f: &dyn Fn(&mut serde_json::Map<String, Value>)| {
        let mut v = v.clone();
        f(v.as_object_mut().unwrap());
        v
    };
    let bad: Vec<(&str, Value)> = vec![
        (
            "edit with undoes",
            with(&edit, &|m| {
                m.insert("undoes".into(), json!(["u1"]));
            }),
        ),
        (
            "edit with archived",
            with(&edit, &|m| {
                m.insert("archived".into(), json!(true));
            }),
        ),
        (
            "undo without undoes",
            with(&undo, &|m| {
                m.remove("undoes");
            }),
        ),
        (
            "undo with no targets",
            with(&undo, &|m| {
                m.insert("undoes".into(), json!([]));
            }),
        ),
        (
            "undo with redoes",
            with(&undo, &|m| {
                m.insert("redoes".into(), json!("u1"));
            }),
        ),
        (
            "merge without from",
            with(&merge, &|m| {
                m.remove("from");
            }),
        ),
        (
            "merge without mergeId",
            with(&merge, &|m| {
                m.remove("mergeId");
            }),
        ),
        (
            "merge with originHash",
            with(&merge, &|m| {
                m.insert("originHash".into(), json!(H));
            }),
        ),
        (
            "merge with recovers",
            with(&merge, &|m| {
                m.insert("recovers".into(), json!(H));
            }),
        ),
        (
            "cherryPick with mergeId",
            with(&pick, &|m| {
                m.insert("mergeId".into(), json!("m1"));
            }),
        ),
        (
            "cherryPick without origin",
            with(&pick, &|m| {
                m.remove("origin");
            }),
        ),
        (
            "revert as edit",
            with(&value(&links[6]), &|m| {
                m.insert("kind".into(), json!("edit"));
            }),
        ),
        (
            "checkpoint without name",
            with(&checkpoint, &|m| {
                m.remove("name");
            }),
        ),
        (
            "checkpoint with ops",
            with(&checkpoint, &|m| {
                m["intent"]["ops"] = json!([{ "op": "clip.delete", "clip": "c1" }]);
                m.insert(
                    "resolved".into(),
                    json!([{ "op": "clip.delete", "clip": "c1" }]),
                );
            }),
        ),
        (
            "checkpoint with an inverse",
            with(&checkpoint, &|m| {
                m.insert(
                    "inverse".into(),
                    json!([{ "op": "clip.delete", "clip": "c1" }]),
                );
            }),
        ),
        (
            "branch without forkSeq",
            with(&branch, &|m| {
                m.remove("forkSeq");
            }),
        ),
        (
            "branch without forkHash above 0",
            with(&branch, &|m| {
                m.remove("forkHash");
            }),
        ),
        (
            "branch with forkHash at 0",
            with(&root, &|m| {
                m.insert("forkHash".into(), json!(H));
            }),
        ),
        (
            "branch without name",
            with(&branch, &|m| {
                m.remove("name");
            }),
        ),
        (
            "branchSet without branchId",
            with(&set, &|m| {
                m.remove("branchId");
            }),
        ),
        (
            "branchSet with forkSeq",
            with(&set, &|m| {
                m.insert("forkSeq".into(), json!(1));
            }),
        ),
        (
            "undoes not a list",
            with(&undo, &|m| {
                m.insert("undoes".into(), json!("u1"));
            }),
        ),
    ];
    for (what, v) in bad {
        let e = upcast_record(v).unwrap_err();
        assert_eq!(e.code, "INVALID_FORMAT", "{what}: {e}");
        assert_eq!(e.details["kind"], "record", "{what}");
    }
}

/// A `drop` record (plan 5E Decisions 1 and 4): its fields after `recovers` in the order
/// `…, recovers, drops, undrops`, each list sorted and deduplicated by the constructor, no ops,
/// written at record format 3 with min reader 3.
#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn drop_record_golden() {
    let link = Link::new_drop(
        "br2",
        vec!["o2".into(), "o1".into(), "o2".into()],
        vec!["o3".into()],
    )
    .unwrap();
    assert_eq!(
        link,
        Link::Drop {
            from: "br2".into(),
            drops: vec!["o1".into(), "o2".into()],
            undrops: vec!["o3".into()],
            recovers: None,
        }
    );
    let record = linked(&link);
    assert_eq!(record.kind, RecordKind::Drop);
    let bytes = String::from_utf8(encode_record(&record)).unwrap();
    assert_eq!(
        bytes,
        concat!(
            r#"{"txId":"tx-test","seq":7,"kind":"drop","from":"br2","drops":["o1","o2"],"#,
            r#""undrops":["o3"],"schemaVersion":15,"minSchemaVersion":14,"parentHash":null,"author":"test","#,
            r#""committedAt":1700000000000,"intent":{"txId":"tx-test","author":"test","#,
            r#""branch":"main","baseRev":0,"schemaVersion":15,"ops":[]},"resolved":[],"#,
            r#""inverse":[],"bindings":{}}"#
        )
    );
    assert_eq!(
        upcast_record(serde_json::from_str(&bytes).unwrap()).unwrap(),
        record
    );
    // Only drops: no undrops field at all.
    let only = linked(&Link::new_drop("br2", vec!["o1".into()], vec![]).unwrap());
    let text = String::from_utf8(encode_record(&only)).unwrap();
    assert!(
        text.contains(r#""kind":"drop","from":"br2","drops":["o1"],"schemaVersion":"#),
        "{text}"
    );
    // The link as `CommittedTx.link` carries it: empty lists omitted.
    assert_eq!(
        serde_json::to_value(only.link().unwrap()).unwrap(),
        json!({"kind": "drop", "from": "br2", "drops": ["o1"]})
    );
    // One format (U2 stage 2, decision C): a drop is written at 4 as every kind is.
    assert_eq!(record_format(RecordKind::Drop), (4, 4));
}

/// Every other kind encodes exactly as 4B wrote it: the checked-in lines were captured from
/// the 4B build before `drop` existed. Only the op schema version differs (model v3, the
/// stable-keyframe-ids bump), so the lines are compared at the current one.
#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn other_kinds_byte_identical() {
    // Schema 9 names the asset's file by location (arch D40): the lines' `asset.add` is
    // compared in that shape, with the fixtures' project-relative path and fingerprint.
    // A record at 15 carries floor 14 (the breaking 13 → 14 set it; the additive 14 → 15,
    // sub-project 9 O19, kept it), right after `schemaVersion`.
    let golden = include_str!("fixtures/record_kinds_4b.jsonl")
        .replace(
            r#""schemaVersion":2,"parentHash""#,
            &format!(r#""schemaVersion":{SCHEMA_VERSION},"minSchemaVersion":14,"parentHash""#),
        )
        .replace(
            r#""schemaVersion":2"#,
            &format!(r#""schemaVersion":{SCHEMA_VERSION}"#),
        )
        .replace(
            r#""path":"/media/a.mov","fingerprint":"fp""#,
            &format!(
                r#""location":{{"root":{{"kind":"project"}},"path":"media/a.mov"}},"fingerprint":"{}""#,
                fp('0')
            ),
        );
    let want: Vec<&str> = golden.lines().filter(|l| !l.is_empty()).collect();
    let got: Vec<String> = every_link()
        .iter()
        .filter(|l| l.kind() != RecordKind::Drop && !format_4_links().contains(l))
        .map(|l| String::from_utf8(encode_record(&linked(l))).unwrap())
        .collect();
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(&want) {
        assert_eq!(g, w);
        assert!(
            !g.contains("\"drops\"") && !g.contains("\"undrops\""),
            "{g}"
        );
    }
}

/// A `drop` names at least one origin: the constructor refuses with `INVALID_OP` (a request
/// error), a stored record without one is damage (`INVALID_FORMAT`).
#[test]
fn drop_needs_one_non_empty_list() {
    let e = Link::new_drop("br2", vec![], vec![]).unwrap_err();
    assert_eq!(e.code, "INVALID_OP", "{e}");
    let too_many: Vec<String> = (0..=MAX_DROP_IDS).map(|i| format!("o{i}")).collect();
    let e = Link::new_drop(
        "br2",
        too_many[..MAX_DROP_IDS / 2].to_vec(),
        too_many[MAX_DROP_IDS / 2..].to_vec(),
    )
    .unwrap_err();
    assert_eq!(e.code, "INVALID_OP", "{e}");
    assert!(Link::new_drop("br2", too_many[..MAX_DROP_IDS].to_vec(), vec![]).is_ok());
    // Duplicates count once.
    assert!(
        Link::new_drop("br2", vec!["o1".into(); MAX_DROP_IDS + 5], vec![]).is_ok(),
        "deduplicated before counting"
    );

    let good: Value = serde_json::from_slice(&encode_record(&linked(&every_link()[16]))).unwrap();
    let with = |f: &dyn Fn(&mut serde_json::Map<String, Value>)| {
        let mut v = good.clone();
        f(v.as_object_mut().unwrap());
        v
    };
    let bad: Vec<(&str, Value)> = vec![
        (
            "no list",
            with(&|m| {
                m.remove("drops");
            }),
        ),
        (
            "empty drops",
            with(&|m| {
                m.insert("drops".into(), json!([]));
            }),
        ),
        (
            "empty undrops beside drops",
            with(&|m| {
                m.insert("undrops".into(), json!([]));
            }),
        ),
        (
            "no from",
            with(&|m| {
                m.remove("from");
            }),
        ),
        (
            "unsorted",
            with(&|m| {
                m.insert("drops".into(), json!(["o2", "o1"]));
            }),
        ),
        (
            "duplicated",
            with(&|m| {
                m.insert("drops".into(), json!(["o1", "o1"]));
            }),
        ),
        (
            "too many",
            with(&|m| {
                let ids: Vec<String> = (0..=MAX_DROP_IDS).map(|i| format!("o{i:05}")).collect();
                m.insert("drops".into(), json!(ids));
            }),
        ),
        (
            "with ops",
            with(&|m| {
                m["intent"]["ops"] = json!([{ "op": "clip.delete", "clip": "c1" }]);
            }),
        ),
        (
            "with origin",
            with(&|m| {
                m.insert("origin".into(), json!("o1"));
            }),
        ),
    ];
    for (what, v) in bad {
        let e = upcast_record(v).unwrap_err();
        assert_eq!(e.code, "INVALID_FORMAT", "{what}: {e}");
    }
}

/// An origin both dropped and undropped by one record is `INVALID_OP` at write and damage when
/// stored.
#[test]
fn id_in_both_lists_invalid() {
    let e = Link::new_drop("br2", vec!["o1".into(), "o2".into()], vec!["o2".into()]).unwrap_err();
    assert_eq!(e.code, "INVALID_OP", "{e}");
    assert_eq!(e.details["txId"], "o2", "{e}");
    let mut v: Value = serde_json::from_slice(&encode_record(&linked(&every_link()[18]))).unwrap();
    v["undrops"] = json!(["o1", "o2"]);
    assert_eq!(upcast_record(v).unwrap_err().code, "INVALID_FORMAT");
}

#[test]
fn committed_tx_link_omitted_for_edits() {
    let mut c = CommittedTx {
        min_schema_version: None,
        rev: 3,
        tx: sample().intent,
        diff: Diff::default(),
        bindings: BTreeMap::new(),
        link: None,
    };
    let v = serde_json::to_value(&c).unwrap();
    assert!(v.get("link").is_none(), "{v}");
    let back: CommittedTx = serde_json::from_value(v).unwrap();
    assert_eq!(back, c);

    c.link = Some(Box::new(Link::Undo {
        undoes: vec!["u1".into()],
    }));
    let v = serde_json::to_value(&c).unwrap();
    assert_eq!(v["link"], json!({"kind": "undo", "undoes": ["u1"]}));
    assert_eq!(serde_json::from_value::<CommittedTx>(v).unwrap(), c);
}

/// Finite `f64`s from every corner: random bit patterns (subnormals included), `±0.0`, the
/// extremes and values with long decimal expansions.
fn any_finite() -> impl proptest::strategy::Strategy<Value = f64> {
    use proptest::prelude::*;
    prop_oneof![
        3 => any::<u64>().prop_map(f64::from_bits).prop_filter("finite", |x| x.is_finite()),
        1 => (0u64..1 << 52).prop_map(f64::from_bits),
        1 => (0u64..1 << 52).prop_map(|m| -f64::from_bits(m)),
        1 => prop::sample::select(vec![
            0.0, -0.0, f64::MIN_POSITIVE, -f64::MIN_POSITIVE, f64::MAX, f64::MIN, f64::EPSILON,
            5e-324, -5e-324, 0.1, 1.0 / 3.0, 2.0f64.sqrt(), 1e300, 123_456_789.012_345_68,
        ]),
        1 => any::<f64>().prop_filter("finite", |x| x.is_finite()),
    ]
}

/// The floats a clip's common fields carry, in a fixed order.
fn floats_of(c: &fin_core::Common) -> Vec<u64> {
    use fin_core::ParamValue;
    let mut out = vec![c.opacity, c.transform.rotation, c.transform.position[0]];
    for kfs in c.keyframes.values() {
        for k in kfs {
            match &k.value {
                ParamValue::Number(x) => out.push(*x),
                ParamValue::Vec2([x, y]) => out.extend([*x, *y]),
                _ => {}
            }
        }
    }
    for e in &c.effects {
        for v in e.params.values() {
            if let ParamValue::Number(x) = v {
                out.push(*x);
            }
        }
    }
    out.into_iter().map(f64::to_bits).collect()
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(256),
        ..proptest::prelude::ProptestConfig::default()
    })]

    /// B2: parameter values inside ops come back bit for bit from record bytes (serde_json's
    /// `float_roundtrip`), through the reader's path (bytes → `Value` → `upcast_record`), and
    /// the record re-encodes to the same bytes.
    #[test]
    fn param_values_round_trip_through_record_bytes(
        xs in proptest::collection::vec(any_finite(), 7)
    ) {
        use fin_core::{DeleteMode, Effect, InsertMode, Interp, Item, ItemBody, ItemInsert, ItemRestore, Keyframe, ParamValue};
        let mut clip = Item::clip("c1", "a1", secs(0), secs(0), secs(1));
        clip.common.opacity = xs[0];
        clip.common.transform.rotation = xs[1];
        clip.common.transform.position[0] = xs[2];
        clip.common.keyframes.insert("opacity".into(), vec![
            Keyframe { id: "kf1".into(), at: secs(0), value: ParamValue::Number(xs[3]), interp: Interp::Linear },
            Keyframe { id: "kf2".into(), at: secs(1), value: ParamValue::Vec2([xs[4], xs[5]]), interp: Interp::Hold },
        ]);
        clip.common.effects.push(Effect {
            id: "fx1".into(),
            kind: "blur".into(),
            enabled: true,
            params: BTreeMap::from([("radius".to_string(), ParamValue::Number(xs[6]))]),
        });
        let want = floats_of(&clip.common);
        let restore: Op = ItemRestore { item: clip, track: "t1".into(), mode: DeleteMode::Ripple }.into();
        // An insert carries values in its body: a graphic's slots.
        let slots = BTreeMap::from([
            ("a".to_string(), ParamValue::Number(xs[0])),
            ("b".to_string(), ParamValue::Vec2([xs[1], xs[2]])),
        ]);
        let graphic: Op = ItemInsert {
            id: "$g".into(),
            track: "t1".into(),
            at: secs(0),
            duration: secs(1),
            mode: InsertMode::Ripple,
            body: ItemBody::Graphic { asset: "a1".into(), slots: slots.clone(), source_in: fin_core::Rational::zero() },
        }
        .into();
        let mut record = sample();
        record.inverse = vec![restore.clone()];
        record.resolved = vec![restore, graphic];
        let bytes = encode_record(&record);
        let read = upcast_record(serde_json::from_slice(&bytes).unwrap()).unwrap();
        for op in read.inverse.iter().chain(&read.resolved) {
            match op {
                Op::ItemRestore(r) => proptest::prop_assert_eq!(floats_of(&r.item.common), want.clone()),
                Op::ItemInsert(i) => {
                    let ItemBody::Graphic { slots: got, .. } = &i.body else { panic!("{op:?}") };
                    let bits = |m: &BTreeMap<String, ParamValue>| -> Vec<u64> {
                        m.values().flat_map(|v| match v {
                            ParamValue::Number(x) => vec![x.to_bits()],
                            ParamValue::Vec2([x, y]) => vec![x.to_bits(), y.to_bits()],
                            _ => vec![],
                        }).collect()
                    };
                    proptest::prop_assert_eq!(bits(got), bits(&slots));
                }
                other => panic!("{other:?}"),
            }
        }
        proptest::prop_assert_eq!(encode_record(&read), bytes);
    }

    /// 6B-1 Task 11: an `asset.reprobe` (schema 5) comes back from record bytes as it was
    /// written, display, rotation and pixel aspect included, and re-encodes to the same bytes.
    #[test]
    fn reprobe_values_round_trip_through_record_bytes(
        w in 1u32..=16_384, h in 1u32..=16_384, rot in 0usize..4,
        pa in (1i64..=1000, 1i64..=1000), known in proptest::bool::ANY,
    ) {
        use fin_core::{AssetReprobe, AudioInfo, DisplaySize, Rational, Rotation, VideoInfo};
        let rotation = [Rotation::R0, Rotation::R90, Rotation::R180, Rotation::R270][rot];
        let video = VideoInfo {
            display: known.then_some(DisplaySize { width: h, height: w }),
            rotation: known.then_some(rotation),
            pixel_aspect: known.then(|| Rational::new(pa.0, pa.1).unwrap()),
            ..VideoInfo::coded(w, h, Rational::new(30_000, 1001).unwrap())
        };
        let op: Op = AssetReprobe {
            asset: "a1".into(),
            video: Some(video),
            audio: Some(AudioInfo { sample_rate: 48_000, channels: 2 }),
        }
        .into();
        let mut record = sample();
        record.resolved = vec![op.clone()];
        record.inverse = vec![op.clone()];
        let bytes = encode_record(&record);
        let read = upcast_record(serde_json::from_slice(&bytes).unwrap()).unwrap();
        proptest::prop_assert_eq!(&read.resolved, &vec![op]);
        proptest::prop_assert_eq!(encode_record(&read), bytes);
    }
}

/// U2 stage 2, decision C (spec 4 §4.9.2): every record is written at format 4, every kind;
/// "the version follows the content" is gone for new writes (re-blessed from 2/2 and drop's
/// 3/3).
#[test]
fn one_record_format_for_every_kind() {
    assert_eq!((RECORD_FORMAT, MIN_READER), (4, 4));
    for link in every_link() {
        assert_eq!(record_format(link.kind()), (4, 4), "{link:?}");
    }
}

fn link_error(link: Link) -> String {
    let e = linked(&link).link().unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT", "{e}");
    e.message
}

fn pos(seq: u64) -> Option<LogPos> {
    Some(LogPos {
        seq,
        hash: H.into(),
    })
}

/// The format-4 fields' shape, whatever the file (spec 4 §4.9.2, §4.9.4): `parent` and
/// `appender` together, an appender is a device hash, a transfer names `from` and `at`, a
/// `from` is a transfer's, a foreign archive archives.
#[test]
fn format_4_fields_keep_their_shape() {
    let branch = |parent: Option<&str>, appender: Option<&str>| Link::Branch {
        branch_id: "br6".into(),
        name: "own".into(),
        fork_seq: 0,
        fork_hash: None,
        epoch: 1,
        recovers: None,
        parent: parent.map(Into::into),
        appender: appender.map(Into::into),
    };
    assert!(link_error(branch(Some("main"), None)).contains("appender"));
    assert!(link_error(branch(None, Some(DEV))).contains("parent"));
    assert!(link_error(branch(Some("main"), Some("ABC"))).contains("device hash"));
    assert!(link_error(branch(Some("br6"), Some(DEV))).contains("its own parent"));
    let set =
        |archived: Option<bool>, appender: Option<&str>, from: Option<&str>, at| Link::BranchSet {
            branch_id: "br6".into(),
            name: None,
            archived,
            recovers: None,
            appender: appender.map(Into::into),
            from: from.map(Into::into),
            at,
        };
    assert!(link_error(set(None, Some(DEV), None, pos(5))).contains("from"));
    assert!(link_error(set(None, Some(DEV), Some("home"), None)).contains("at"));
    assert!(link_error(set(None, None, Some("home"), pos(5))).contains("from"));
    assert!(link_error(set(None, Some(DEV), Some("elsewhere"), pos(5))).contains("from"));
    assert!(link_error(set(None, None, None, pos(5))).contains("archive"));
    assert!(link_error(set(Some(false), None, None, pos(5))).contains("archive"));
    // A transfer from another device, and one on main from home, are well formed.
    linked(&set(None, Some(DEV), Some(DEV), pos(5)))
        .link()
        .unwrap();
    linked(&set(None, Some(DEV), Some("home"), pos(5)))
        .link()
        .unwrap();
}

/// A record's bytes against the format of the file that holds it (§4.9.6): a format-4
/// `branch` needs `parent` and `appender`, a format-4 `merge` needs `sourceAt`; a format-4
/// field in a file below 4 is damage; older shapes keep decoding at 1-3.
#[test]
fn decode_checks_a_record_against_its_files_format() {
    let bytes = |link: &Link| encode_record(&linked(link));
    let refused = |b: &[u8], format: u32| {
        let e = check_record_format(b, format).unwrap_err();
        assert_eq!(e.code, "INVALID_FORMAT", "{e}");
        e.message
    };
    let new = format_4_links();
    for link in &new {
        check_record_format(&bytes(link), 4).unwrap();
        for old in [2, 3] {
            assert!(refused(&bytes(link), old).contains("format 4"), "{link:?}");
        }
    }
    for link in every_link().iter().filter(|l| !new.contains(l)) {
        let b = bytes(link);
        for old in [2, 3] {
            check_record_format(&b, old).unwrap();
        }
        match link.kind() {
            RecordKind::Branch => assert!(refused(&b, 4).contains("parent")),
            RecordKind::Merge => assert!(refused(&b, 4).contains("sourceAt")),
            _ => check_record_format(&b, 4).unwrap(),
        }
    }
    let edit = encode_record(&sample());
    check_record_format(&edit, 1).unwrap();
    assert_eq!(
        check_record_format(b"not json", 4).unwrap_err().code,
        "INVALID_FORMAT"
    );
}
