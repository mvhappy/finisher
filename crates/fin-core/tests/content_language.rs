//! A project's content language (sub-project 9 O19, arch §17.1): the language of its speech and
//! captions, an optional member of the project set by the op `project.setContentLanguage`.
//! The step that adds both is additive: a project written before it reads unchanged, an unset
//! language writes nothing, and a reader one schema behind skips the op and keeps its state.
//!
//! **The older reader.** As in `mask_list_skew.rs`, this code is that reader once the op is a
//! name it does not know: [`as_older`] renames the op and stamps the record one version up with
//! this code's version as its floor.

use crate::common;

use common::memlog::MemLog;
use common::*;
use fin_core::history::LogRec;
use fin_core::rebase::{Footprint, Touch, committed_footprints};
use fin_core::upgrade::{
    MIN_READER_SCHEMA, RECORD_FLOOR_KEY, SNAPSHOT_FLOOR_KEY, StepClass, read_record, read_snapshot,
    step_class,
};
use fin_core::{
    Op, Project, REAL_SCHEMA_VERSION, SCHEMA_VERSION, apply_committed_tolerant, encode_record,
    upcast_record, upcast_snapshot,
};
use serde_json::{Value, json};

const NAME: &str = "project.setContentLanguage";
/// The schema the step goes from: the last one without the member.
const FROM: u32 = 14;

fn set(language: Option<&str>) -> Op {
    let mut v = json!({ "op": NAME });
    if let Some(l) = language {
        v["language"] = json!(l);
    }
    serde_json::from_value(v).unwrap()
}

fn golden(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/upgrade_golden/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap()
}

/// `v` with the version of this code in place of the one it was written at (the record's
/// intent's too): all an additive step changes.
fn stamped(mut v: Value) -> Value {
    v["schemaVersion"] = json!(SCHEMA_VERSION);
    if v.get("intent").is_some() {
        v["intent"]["schemaVersion"] = json!(SCHEMA_VERSION);
    }
    v
}

#[test]
fn project_content_language_defaults_to_unset() {
    let p = project();
    assert_eq!(p.content_language, None);
    // Unset writes nothing, and a project without the key reads as unset.
    let text = serde_json::to_string(&p).unwrap();
    assert!(!text.contains("contentLanguage"), "{text}");
    let back: Project = serde_json::from_str(&text).unwrap();
    assert_eq!(back.content_language, None);
    // Set, it is one string member that reads back.
    let set = apply(&p, vec![set(Some("uk"))]).project;
    let v = serde_json::to_value(&set).unwrap();
    assert_eq!(v["contentLanguage"], json!("uk"));
    assert_eq!(serde_json::from_value::<Project>(v).unwrap(), set);
}

#[test]
fn set_content_language_validates_a_language_tag() {
    let p = project();
    for tag in [
        "en",
        "uk",
        "pt-BR",
        "zh-Hant-TW",
        "sr-Latn",
        "de-CH-1901",
        "es-419",
    ] {
        let a = apply(&p, vec![set(Some(tag))]);
        assert_eq!(a.project.content_language.as_deref(), Some(tag));
        // Nothing else moves, and the undo returns to unset.
        let mut rest = a.project.clone();
        rest.content_language = None;
        assert_eq!(rest, p, "{tag}");
        assert_eq!(undo(&a), p, "{tag}");
    }
    for bad in [
        "",
        " ",
        "e",
        "english_us",
        "en--US",
        "en-",
        "-en",
        "en US",
        "123",
        "en-US-",
    ] {
        let e = try_apply(&p, vec![set(Some(bad))]).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details),
            (
                "INVALID_OP",
                &json!({ "op": NAME, "opIndex": 0, "field": "language", "reason": "language" })
            ),
            "{bad:?}"
        );
    }
    // One spelling in the model: a well-formed tag in another case is refused, and the fix
    // names the canonical one.
    let e = try_apply(&p, vec![set(Some("PT-br"))]).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details),
        (
            "INVALID_OP",
            &json!({ "op": NAME, "opIndex": 0, "field": "language",
                     "reason": "notCanonical", "canonical": "pt-BR" })
        )
    );
    assert!(
        e.fix.as_deref().is_some_and(|f| f.contains("pt-BR")),
        "{e:?}"
    );

    // A set language is replaced, and the op without one returns the project to unset; each
    // undo restores what was there.
    let de = apply(&p, vec![set(Some("de"))]);
    let fr = apply(&de.project, vec![set(Some("fr"))]);
    assert_eq!(fr.project.content_language.as_deref(), Some("fr"));
    assert_eq!(undo(&fr), de.project);
    let unset = apply(&de.project, vec![set(None)]);
    assert_eq!(unset.project, p);
    assert_eq!(undo(&unset), de.project);
}

fn refusal(p: &Project, tag: &str) -> fin_core::CoreError {
    try_apply(p, vec![set(Some(tag))]).unwrap_err()
}

/// A well-formed tag of `bytes` bytes: `en` and distinct variants.
fn tag_of(bytes: usize) -> String {
    let mut tag = String::from("en");
    let mut n = 0;
    while tag.len() < bytes {
        // The last variant takes what is left (5 to 8 characters and its hyphen).
        let left = bytes - tag.len();
        let width = if left > 14 { 8 } else { left - 1 };
        tag.push_str(&format!("-{:a<width$}", n));
        n += 1;
    }
    tag
}

/// The model holds no tag over 64 bytes: one of exactly 64 is held, one of 65 is refused.
#[test]
fn a_content_language_over_64_bytes_is_too_long() {
    let p = project();
    let (fits, over) = (tag_of(64), tag_of(65));
    assert_eq!((fits.len(), over.len()), (64, 65));
    let a = apply(&p, vec![set(Some(&fits))]);
    assert_eq!(a.project.content_language.as_deref(), Some(fits.as_str()));
    let e = refusal(&p, &over);
    assert_eq!(
        (e.code.as_str(), &e.details),
        (
            "INVALID_OP",
            &json!({ "op": NAME, "opIndex": 0, "field": "language", "reason": "tooLong" })
        )
    );
}

/// A refusal quotes at most the head of what it was sent: a megabyte of `language` does not
/// come back in the error.
#[test]
fn a_refusal_does_not_echo_an_oversize_tag_whole() {
    let p = project();
    let long = format!("en-{}", "a".repeat(1 << 20));
    let e = refusal(&p, &long);
    assert_eq!(e.details["reason"], json!("tooLong"));
    let text = serde_json::to_string(&e).unwrap();
    assert!(text.len() < 1024, "{} bytes", text.len());
    assert!(e.message.contains("en-aaaa"), "{}", e.message);
    // A short one is quoted whole.
    assert!(refusal(&p, "english_us").message.contains("\"english_us\""));
}

/// Unset is how a project says it has no language: `und` (BCP 47's undetermined, which the
/// server reads as "none asked") is refused, and the fix says to leave `language` out.
#[test]
fn und_is_refused_because_unset_says_it() {
    let p = project();
    let e = refusal(&p, "und");
    assert_eq!(
        (e.code.as_str(), &e.details),
        (
            "INVALID_OP",
            &json!({ "op": NAME, "opIndex": 0, "field": "language", "reason": "undetermined" })
        )
    );
    assert!(
        e.fix
            .as_deref()
            .is_some_and(|f| f.contains("leave `language` out")),
        "{e:?}"
    );
    // In another case it is the same tag: never `notCanonical`, whose fix would say to send
    // the `und` this refuses.
    for other_case in ["UND", "Und"] {
        let e = refusal(&p, other_case);
        assert_eq!(e.details["reason"], json!("undetermined"), "{other_case}");
        assert_eq!(e.details.get("canonical"), None, "{other_case}");
    }
}

/// Every form the grammar promises is held as written: no registry is consulted.
#[test]
fn every_well_formed_form_is_accepted() {
    let p = project();
    for (form, tag) in [
        ("private use", "x-foo"),
        ("irregular", "i-klingon"),
        ("an extension", "en-u-ca-gregory"),
        ("no linguistic content", "zxx"),
        ("multiple languages", "mul"),
    ] {
        let a = apply(&p, vec![set(Some(tag))]);
        assert_eq!(a.project.content_language.as_deref(), Some(tag), "{form}");
    }
}

/// The op touches the project's own member and nothing else (what another author's edit of it
/// meets is in `content_language_seen.rs`).
#[test]
fn the_op_touches_only_the_projects_language() {
    let p = project();
    let t = fin_core::canonicalize(&p, &tx(vec![set(Some("uk"))])).unwrap();
    let a = fin_core::apply_tx(&p, &t, &mut fin_core::MemIds::after(&p)).unwrap();
    let c = fin_core::CommittedTx {
        min_schema_version: None,
        rev: 1,
        tx: t,
        diff: a.diff,
        bindings: a.bindings,
        link: None,
    };
    let want = Footprint {
        touches: vec![(
            "contentLanguage".to_string(),
            Touch::Param("contentLanguage".into()),
        )],
        ..Footprint::default()
    };
    assert_eq!(committed_footprints(&c).unwrap(), [want]);
}

/// The record as a reader one schema behind sees it (module docs).
fn as_older(rec: &LogRec) -> Value {
    let mut v: Value = serde_json::from_slice(&encode_record(&rec.record)).unwrap();
    for ptr in ["/intent/ops", "/resolved", "/inverse"] {
        for op in v.pointer_mut(ptr).unwrap().as_array_mut().unwrap() {
            if op["op"] == NAME {
                op["op"] = json!("unknown.op");
            }
        }
    }
    v["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    v[RECORD_FLOOR_KEY] = json!(SCHEMA_VERSION);
    v["intent"]["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    v
}

#[test]
fn the_next_schema_step_is_additive_and_older_readers_keep_their_bytes() {
    assert_eq!(REAL_SCHEMA_VERSION, FROM + 1);
    assert_eq!(step_class(FROM), Some(StepClass::Additive));
    // The floor stays where the last breaking step put it: a reader at `FROM` still reads.
    #[cfg(not(feature = "test-skew-breaking"))]
    assert_eq!(MIN_READER_SCHEMA, FROM);

    // A project and a record written before the step read unchanged: byte for byte what was
    // stored but the version, with no `contentLanguage` key.
    let stored: Value = serde_json::from_slice(&golden("snapshot_v14.json")).unwrap();
    let read = upcast_snapshot(stored.clone()).unwrap();
    assert_eq!(read.content_language, None);
    let written = serde_json::to_value(&read).unwrap();
    assert_eq!(written, stamped(stored));
    assert!(written.get("contentLanguage").is_none());
    let stored: Value = serde_json::from_slice(&golden("record_v14_merge.json")).unwrap();
    let read = upcast_record(stored.clone()).unwrap();
    assert_eq!(
        (read.schema_version, read.upcast_from),
        (SCHEMA_VERSION, Some(FROM))
    );
    let written: Value = serde_json::from_slice(&encode_record(&read)).unwrap();
    assert_eq!(written, stamped(stored));

    // The op writes the new member and nothing else.
    let mut log = MemLog::new(with_clips(&[4, 4]));
    let before = log.state("main");
    let before_bytes = serde_json::to_string(&before).unwrap();
    let rec = log.commit("main", "tx-language", "ann", vec![set(Some("uk"))]);
    let after = serde_json::to_string(&log.state("main")).unwrap();
    let member = r#","contentLanguage":"uk""#;
    assert_eq!(after.matches(member).count(), 1, "{after}");
    assert_eq!(after.replace(member, ""), before_bytes);

    // So a reader one schema behind drops the op it does not know and keeps its bytes.
    let (record, partial) = read_record(as_older(&rec)).unwrap();
    let dropped = partial.expect("a partial read").dropped;
    assert_eq!(dropped, vec![0]);
    let (older, skipped) =
        apply_committed_tolerant(&before, &record.intent, &record.bindings, &dropped).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    assert_eq!(serde_json::to_string(&older.project).unwrap(), before_bytes);

    // Beside an op it knows, it applies that one and still skips this.
    let rec = log.commit(
        "main",
        "tx-both",
        "ann",
        vec![
            set(Some("de")),
            serde_json::from_value(
                json!({ "op": "param.set", "item": "c1", "path": "opacity", "value": 0.5 }),
            )
            .unwrap(),
        ],
    );
    let (record, partial) = read_record(as_older(&rec)).unwrap();
    let dropped = partial.expect("a partial read").dropped;
    assert_eq!(dropped, vec![0]);
    let (older, _) =
        apply_committed_tolerant(&before, &record.intent, &record.bindings, &dropped).unwrap();
    let mut known = log.state("main");
    known.content_language = None;
    assert_eq!(older.project, known);
}

/// The snapshot side: a state holding a content language as a reader one schema behind sees
/// it, one version up with this code's floor and the member a key it does not know. It
/// decodes, says something was left out, and holds every field it knows.
#[test]
fn an_older_reader_ignores_the_content_language_in_a_snapshot() {
    let newer = apply(&with_clips(&[4, 4]), vec![set(Some("uk"))]).project;
    let mut known = newer.clone();
    known.content_language = None;
    let as_older = |rename: bool| {
        let mut v = serde_json::to_value(&newer).unwrap();
        if rename {
            let language = v.as_object_mut().unwrap().remove("contentLanguage");
            v["unknownMember"] = language.expect("the member is in the snapshot");
        }
        v["schemaVersion"] = json!(SCHEMA_VERSION + 1);
        v[SNAPSHOT_FLOOR_KEY] = json!(SCHEMA_VERSION);
        v
    };
    let (read, dropped) = read_snapshot(as_older(true)).unwrap();
    assert!(dropped, "the key it does not know is reported as left out");
    assert_eq!(read, known);
    // Without the stand-in's renaming this code reads the member.
    let (read, dropped) = read_snapshot(as_older(false)).unwrap();
    assert_eq!((read, dropped), (newer, false));
}
