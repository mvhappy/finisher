//! Device tags and namespaced ids (spec 4 §4.9.1, stage 1): the tag, the id grammar every
//! parser accepts, and the (number, tag) order.

use fin_core::branch::{id_number, validate_branch_name};
use fin_core::ids::{device_tag, id_order, is_tag, parse_id};
use fin_core::{ID_KINDS, IdAlloc, IdKind, MemIds};

const PROJECT: &str = "01jd0000000000000000000000";
const SERVER: &str = "01jd0000000000000000000001";

/// Golden tags: `crockford32(blake3("fin-device\0" ‖ projectId ‖ "\0" ‖ serverId ‖ "\0" ‖ n))`,
/// the first four characters, `n` in decimal. Changing the derivation changes every tag in
/// every folder, so these never move.
#[test]
fn golden_tags_for_fixed_project_and_server_ids() {
    let tags: Vec<String> = (0..4).map(|n| device_tag(PROJECT, SERVER, n)).collect();
    assert_eq!(tags, ["k7be", "v0qe", "febs", "fbj5"]);
    // Per project: the same server gets other tags in another project.
    assert_ne!(device_tag(SERVER, PROJECT, 0), tags[0]);
    for t in &tags {
        assert!(is_tag(t), "{t}");
    }
}

#[test]
fn tags_are_four_lowercase_crockford_characters() {
    for ok in ["0000", "7kq3", "zzzz", "abhj"] {
        assert!(is_tag(ok), "{ok}");
    }
    for bad in [
        "", "7kq", "7kq33", "7KQ3", "7kqi", "7kql", "7kqo", "7kqu", "7k_3",
    ] {
        assert!(!is_tag(bad), "{bad}");
    }
}

#[test]
fn ids_parse_bare_and_tagged() {
    assert_eq!(parse_id("c12", "c"), Some((12, None)));
    assert_eq!(parse_id("c12_7kq3", "c"), Some((12, Some("7kq3"))));
    assert_eq!(parse_id("br3_7kq3", "br"), Some((3, Some("7kq3"))));
    for bad in [
        "c",
        "c_7kq3",
        "c12_",
        "c12_7kq",
        "c12_7KQ3",
        "c12_7kqi",
        "c12_7kq3_7kq3",
        "c12-7kq3",
        "c12.7kq3",
        "cap1_7kq3",
    ] {
        assert_eq!(parse_id(bad, "c"), None, "{bad}");
    }
    // An id names one kind, tagged or not.
    for kind in ID_KINDS {
        let own = format!("{}7_7kq3", kind.prefix());
        for other in ID_KINDS {
            assert_eq!(
                parse_id(&own, other.prefix()).is_some(),
                kind == other,
                "{own}"
            );
        }
    }
}

#[test]
fn ids_order_by_number_then_tag_bare_first() {
    let mut ids = vec!["c10", "c2_zzzz", "c2", "c2_0000", "c1_7kq3"];
    ids.sort_by(|a, b| id_order(a, b));
    assert_eq!(ids, ["c1_7kq3", "c2", "c2_0000", "c2_zzzz", "c10"]);
}

#[test]
fn branch_ids_take_the_tag() {
    assert_eq!(id_number("br3_7kq3"), Some(3));
    assert_eq!(id_number("br3_7KQ3"), None);
    assert_eq!(id_number("br3_"), None);
}

/// The "like an id" name rule: `br\d+(_[0-9a-hjkmnp-tv-z]{4})?`, any case.
#[test]
fn names_like_tagged_branch_ids_are_refused() {
    for bad in ["br3_7kq3", "BR3_7KQ3", "br12"] {
        assert_eq!(
            validate_branch_name(bad).unwrap_err().code,
            "INVALID_NAME",
            "{bad}"
        );
    }
    for ok in ["br3_7kq", "br3_7kq3x", "br3-7kq3", "try-3_7kq3", "br3_7kqi"] {
        assert_eq!(validate_branch_name(ok), Ok(()), "{ok}");
    }
}

/// `MemIds` mints bare ids and seeds past tagged ones' numbers too.
#[test]
fn mem_ids_seed_past_tagged_ids() {
    let mut p = fin_core::new_project(PROJECT.into(), "n".into(), fin_core::Rational::from_int(30))
        .unwrap();
    p.timelines[0].tracks[0].id = "t9_7kq3".into();
    let mut ids = MemIds::after(&p);
    assert_eq!(ids.next(IdKind::Track), "t10");
    assert_eq!(ids.next(IdKind::Clip), "c1");
}

fn tx(ops: serde_json::Value) -> fin_core::Tx {
    serde_json::from_value(serde_json::json!({
        "txId": "x1", "author": "a", "branch": "main", "baseRev": 0,
        "schemaVersion": fin_core::SCHEMA_VERSION, "ops": ops,
    }))
    .unwrap()
}

/// A literal naming nothing is `NOT_FOUND` with `didYouMean`: the ids in the state with the
/// same prefix and number under any tag, or bare.
#[test]
fn not_found_suggests_the_same_number_under_another_tag() {
    let mut p = fin_core::new_project(PROJECT.into(), "n".into(), fin_core::Rational::from_int(30))
        .unwrap();
    p.timelines[0].tracks[1].id = "t1_7kq3".into();
    let e = fin_core::apply_tx(
        &p,
        &tx(serde_json::json!([{ "op": "track.remove", "track": "t1_zzzz" }])),
        &mut MemIds::after(&p),
    )
    .unwrap_err();
    assert_eq!(e.code, "NOT_FOUND");
    assert_eq!(
        e.details["didYouMean"],
        serde_json::json!(["t1", "t1_7kq3"])
    );
    assert_eq!(
        e.fix.as_deref(),
        Some("ids carry their device tag; copy the whole id")
    );
    // No near id: no hint, the fix as before.
    let e = fin_core::apply_tx(
        &p,
        &tx(serde_json::json!([{ "op": "track.remove", "track": "t7_zzzz" }])),
        &mut MemIds::after(&p),
    )
    .unwrap_err();
    assert_eq!(e.code, "NOT_FOUND");
    assert!(e.details.get("didYouMean").is_none());
}

/// The composers `fin` plans with locally give the same hint as the applier.
#[test]
fn composers_suggest_the_tagged_id() {
    let mut p = fin_core::new_project(PROJECT.into(), "n".into(), fin_core::Rational::from_int(30))
        .unwrap();
    p.timelines[0].tracks[0].id = "t1".into();
    let one = fin_core::Rational::from_int(1);
    let e = fin_core::compose::clip_with_audio(
        &p,
        "t1_7kq3",
        one,
        one,
        "a1",
        one,
        one,
        fin_core::InsertMode::Ripple,
        None,
    )
    .unwrap_err();
    assert_eq!(e.code, "NOT_FOUND");
    assert_eq!(e.details["didYouMean"], serde_json::json!(["t1"]));
}
