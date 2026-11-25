//! `Store::seen_summary` (arch D41, #303, plan Task 4): other authors' records, oldest first,
//! capped, and a bounded query.

use fin_core::{Op, Rational, SCHEMA_VERSION, Tx, VideoInfo};

use super::*;
use crate::{MAIN, Store};

fn store() -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let (data, dir) = (tmp.path().join("data"), tmp.path().join("p"));
    let s = Store::create(&data, &dir, "Demo", Rational::from_int(30), None).unwrap();
    (tmp, s)
}

fn asset(placeholder: &str) -> Op {
    let video = VideoInfo {
        width: 1920,
        height: 1080,
        rate: Rational::from_int(30),
        display: None,
        rotation: None,
        pixel_aspect: None,
    };
    let path = format!("media/{}.mov", placeholder.trim_start_matches('$'));
    fin_core::AssetAdd::media(
        placeholder,
        fin_core::AssetLocation::project(path),
        Rational::from_int(60),
        Some(video),
        None,
        format!("fp2:{}", "0".repeat(64)),
    )
    .into()
}

/// A tx built from its JSON, so it holds whatever optional fields `Tx` gains.
fn tx(id: &str, author: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    serde_json::from_value(serde_json::json!({
        "txId": id, "author": author, "branch": MAIN, "baseRev": base_rev,
        "schemaVersion": SCHEMA_VERSION, "ops": ops,
    }))
    .unwrap()
}

/// Commits one asset per author in `authors`, in order, at the head; answers the head.
fn commit_by(s: &mut Store, authors: &[&str]) -> u64 {
    for a in authors {
        let base = s.head(MAIN);
        let id = format!("t{}", base + 1);
        s.commit(tx(&id, a, base, vec![asset("$a")])).unwrap();
    }
    s.head(MAIN)
}

#[test]
fn summary_lists_other_authors_oldest_first() {
    let (_tmp, mut s) = store();
    let start = s.head(MAIN);
    let head = commit_by(&mut s, &["me", "b", "me", "c", "b"]);
    let sum = s.seen_summary(MAIN, start, head, "me").unwrap();
    assert_eq!(sum.head, head);
    assert_eq!(sum.through, head);
    assert_eq!(sum.more, 0);
    let got: Vec<(u64, &str)> = sum
        .others
        .iter()
        .map(|n| (n.rev, n.author.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![(start + 2, "b"), (start + 4, "c"), (start + 5, "b")]
    );
    assert_eq!(sum.others[0].tx_id, format!("t{}", start + 2));
    assert_eq!(sum.others[0].ids_total, 1);
    assert_eq!(sum.others[0].ids.len(), 1);
    assert_eq!(sum.generation, s.generation_token(MAIN));
}

#[test]
fn summary_is_cut_at_twenty_and_counts_the_rest() {
    let (_tmp, mut s) = store();
    let start = s.head(MAIN);
    let mut authors = vec!["b"; 25];
    authors.insert(3, "me");
    let head = commit_by(&mut s, &authors);
    let sum = s.seen_summary(MAIN, start, head, "me").unwrap();
    assert_eq!(sum.others.len(), SEEN_NOTICES_MAX);
    assert_eq!(sum.more, 5);
    // The last listed record: every other author's record up to it is in the list.
    assert_eq!(sum.through, sum.others.last().unwrap().rev);
    assert_eq!(sum.through, start + 21);
    assert!(sum.others.windows(2).all(|w| w[0].rev < w[1].rev));
}

#[test]
fn window_is_up_to_and_from() {
    let (_tmp, mut s) = store();
    let start = s.head(MAIN);
    let head = commit_by(&mut s, &["b", "b", "b", "b"]);
    let sum = s.seen_summary(MAIN, start + 1, head - 1, "me").unwrap();
    let revs: Vec<u64> = sum.others.iter().map(|n| n.rev).collect();
    assert_eq!(revs, vec![start + 2, start + 3]);
    assert_eq!(sum.through, head - 1);
    // Nothing above the head is listed; the caller refuses such an `upTo`.
    let past = s.seen_summary(MAIN, head, head + 5, "me").unwrap();
    assert!(past.others.is_empty());
    assert_eq!((past.head, past.through), (head, head));
}

#[test]
fn ids_are_capped_with_their_total() {
    let (_tmp, mut s) = store();
    let base = s.head(MAIN);
    let ops: Vec<Op> = (0..18).map(|i| asset(&format!("$a{i}"))).collect();
    s.commit(tx("many", "b", base, ops)).unwrap();
    let sum = s.seen_summary(MAIN, base, base + 1, "me").unwrap();
    assert_eq!(sum.others[0].ids_total, 18);
    assert_eq!(sum.others[0].ids.len(), SEEN_IDS_MAX);
}

#[test]
fn summary_query_is_bounded() {
    let (_tmp, mut s) = store();
    let start = s.head(MAIN);
    let n: usize = std::env::var("FIN_SEEN_BOUNDED_RECORDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10_000);
    let head = commit_by(&mut s, &vec!["b"; n]);
    DECODED.with(|d| d.set(0));
    SCANNED.with(|d| d.set(0));
    let sum = s.seen_summary(MAIN, start, head, "me").unwrap();
    let decoded = DECODED.with(std::cell::Cell::get);
    assert!(decoded <= 21, "{decoded} records decoded");
    // The scan stops at `SEEN_SCAN_MAX` revs past `from` (#634): `more` counts what it read.
    let scanned = SCANNED.with(std::cell::Cell::get);
    assert!(scanned <= SEEN_SCAN_MAX, "{scanned} rows scanned");
    assert_eq!(sum.others.len(), SEEN_NOTICES_MAX);
    let read = (n as u64).min(SEEN_SCAN_MAX);
    assert_eq!(sum.more, read - SEEN_NOTICES_MAX as u64);
    assert_eq!(sum.through, start + SEEN_NOTICES_MAX as u64);
}

/// #634 (cost): a window longer than `SEEN_SCAN_MAX` revs is read in parts. One call scans at
/// most that many rows; `through` stops where the scan did, so the next read goes on from there
/// (and `through < upTo` says the window was not read to its end).
#[test]
fn a_long_window_is_read_in_parts() {
    let (_tmp, mut s) = store();
    let start = s.head(MAIN);
    let mut authors = vec!["me"; SEEN_SCAN_MAX as usize + 40];
    authors[SEEN_SCAN_MAX as usize + 10] = "b";
    let head = commit_by(&mut s, &authors);
    SCANNED.with(|d| d.set(0));
    let first = s.seen_summary(MAIN, start, head, "me").unwrap();
    assert!(SCANNED.with(std::cell::Cell::get) <= SEEN_SCAN_MAX);
    assert_eq!((first.through, first.more), (start + SEEN_SCAN_MAX, 0));
    assert!(first.others.is_empty());
    let next = s.seen_summary(MAIN, first.through, head, "me").unwrap();
    assert_eq!(next.through, head);
    let revs: Vec<u64> = next.others.iter().map(|o| o.rev).collect();
    assert_eq!(revs, vec![start + SEEN_SCAN_MAX + 11]);
}
