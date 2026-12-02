//! The `present` record (#639, owner decision 2026-11-26): a merge's mark of the source
//! records it left out as already present. Its own kind, no ops, record format 5: a file
//! holding one is format 5, so an older reader stops at it ("update needed").

#![cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]

use crate::common;

use common::*;
use fin_core::{
    Link, LogPos, PRESENT_FORMAT, Record, RecordKind, SCHEMA_VERSION, check_record_format,
    encode_record, record_format, upcast_record,
};
use serde_json::json;

const H: &str = "blake3:0000000000000000000000000000000000000000000000000000000000000000";

fn mark(ids: &[&str]) -> Link {
    let mut links = Link::present_marks("m1", "br2", ids.iter().map(|s| s.to_string()).collect());
    let Some(Link::Present { source_at, .. }) = links.first_mut() else {
        panic!("one mark");
    };
    *source_at = Some(LogPos {
        seq: 9,
        hash: H.into(),
    });
    links.remove(0)
}

fn record(link: &Link) -> Record {
    let intent = tx(vec![]);
    let mut r = Record::new_edit(
        "m1-2".into(),
        7,
        SCHEMA_VERSION,
        None,
        "bob".into(),
        1_700_000_000_000,
        intent,
        vec![],
        vec![],
        Default::default(),
    );
    r.set_link(link.clone());
    r
}

/// Its fields after the kind (`mergeId`, `from`, `sourceAt`, `present`), the list sorted and
/// deduplicated; it reads back as the link it was built from.
#[test]
fn present_record_golden() {
    let link = mark(&["u-br", "h-br", "u-br"]);
    let r = record(&link);
    assert_eq!(r.kind, RecordKind::Present);
    let text = String::from_utf8(encode_record(&r)).unwrap();
    assert!(
        text.starts_with(&format!(
            r#"{{"txId":"m1-2","seq":7,"kind":"present","mergeId":"m1","from":"br2","sourceAt":{{"seq":9,"hash":"{H}"}},"present":["h-br","u-br"],"schemaVersion":"#
        )),
        "{text}"
    );
    let back = upcast_record(serde_json::from_str(&text).unwrap()).unwrap();
    assert_eq!(back, r);
    assert_eq!(back.link().unwrap(), link);
    assert_eq!(
        serde_json::to_value(&link).unwrap(),
        json!({"kind": "present", "mergeId": "m1", "from": "br2", "present": ["h-br", "u-br"], "sourceAt": {"seq": 9, "hash": H}})
    );
}

/// Format 5 (its own step after U2 stage 2's one format): every other kind stays at 4.
#[test]
fn present_is_record_format_5() {
    assert_eq!(PRESENT_FORMAT, 5);
    assert_eq!(record_format(RecordKind::Present), (5, 5));
    assert_eq!(record_format(RecordKind::Merge), (4, 4));
    let bytes = encode_record(&record(&mark(&["h-br"])));
    check_record_format(&bytes, 5).unwrap();
    for older in [1, 2, 3, 4] {
        let e = check_record_format(&bytes, older).unwrap_err();
        assert_eq!(e.code, "INVALID_FORMAT");
        assert!(e.message.contains("format 5"), "{e}");
    }
    // Written without its source head, it is damage at 5, as a merge copy's is at 4.
    let mut no_at = mark(&["h-br"]);
    if let Link::Present { source_at, .. } = &mut no_at {
        *source_at = None;
    }
    let e = check_record_format(&encode_record(&record(&no_at)), 5).unwrap_err();
    assert!(e.message.contains("sourceAt"), "{e}");
}

/// A stored mark that names nothing, or a list not sorted and deduplicated, is damage; a
/// field of another kind too; and it carries no ops.
#[test]
fn a_damaged_present_record_is_invalid_format() {
    let damaged = |f: &dyn Fn(&mut Record)| {
        let mut r = record(&mark(&["a", "b"]));
        f(&mut r);
        let e = r.link().unwrap_err();
        assert_eq!(e.code, "INVALID_FORMAT", "{e}");
        e.message
    };
    assert!(damaged(&|r| r.present = Some(vec![])).contains("names no"));
    assert!(damaged(&|r| r.present = Some(vec!["b".into(), "a".into()])).contains("sorted"));
    assert!(damaged(&|r| r.present = None).contains("present"));
    assert!(damaged(&|r| r.merge_id = None).contains("mergeId"));
    assert!(damaged(&|r| r.origin = Some("o".into())).contains("origin"));
    assert!(damaged(&|r| r.intent.ops = vec![av_asset("$a", secs(1))]).contains("no ops"));
}
