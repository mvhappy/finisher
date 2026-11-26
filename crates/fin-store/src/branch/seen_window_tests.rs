//! `own_copy` (#760): which copies of the writing author's are her own, by their origin.

use fin_core::{Link, Rational, SCHEMA_VERSION, Tx, VideoInfo};

use super::*;
use crate::{CommitOpts, MAIN, Store};

/// A store whose main holds `fin`'s asset add, judged (`seenRev`), and the same op sent
/// unjudged: their records.
fn store() -> (tempfile::TempDir, Store, CommittedTx, CommittedTx) {
    let tmp = tempfile::tempdir().unwrap();
    let (data, dir) = (tmp.path().join("data"), tmp.path().join("p"));
    let mut s = Store::create(&data, &dir, "Demo", Rational::from_int(30), None).unwrap();
    let add = |n: &str| -> fin_core::Op {
        fin_core::AssetAdd::media(
            "$a",
            fin_core::AssetLocation::project(format!("media/{n}.mov")),
            Rational::from_int(60),
            Some(VideoInfo {
                width: 1920,
                height: 1080,
                rate: Rational::from_int(30),
                display: None,
                rotation: None,
                pixel_aspect: None,
            }),
            None,
            format!("fp2:{}", n.repeat(64)),
        )
        .into()
    };
    let tx = |id: &str, base: u64, seen: Option<u64>, n: &str| Tx {
        tx_id: id.into(),
        author: "fin".into(),
        branch: MAIN.into(),
        base_rev: base,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: seen,
        stack: None,
        subject: None,
        ops: vec![add(n)],
    };
    let opts = CommitOpts {
        expect_rev: None,
        active_only: false,
        seen_generation: Some(s.generation_token(MAIN)),
    };
    let judged = s
        .commit_expecting(tx("e1", 0, Some(0), "1"), None, &opts)
        .unwrap();
    let plain = s.commit(tx("e2", 1, None, "2")).unwrap();
    (tmp, s, judged, plain)
}

/// `of`, re-run as a copy by `author` with `link`.
fn copy(of: &CommittedTx, author: &str, link: Link) -> CommittedTx {
    let mut c = of.clone();
    c.tx.tx_id = "copy".into();
    c.tx.author = author.into();
    c.tx.seen_rev = None;
    c.link = Some(Box::new(link));
    c
}

fn pick(origin: &str, from: &str, recovers: Option<&str>) -> Link {
    Link::CherryPick {
        origin: origin.into(),
        from: from.into(),
        origin_hash: Some("h".into()),
        recovers: recovers.map(str::to_string),
    }
}

fn merge(origin: &str) -> Link {
    Link::Merge {
        merge_id: "m".into(),
        from: "x".into(),
        origin: origin.into(),
        source_at: None,
    }
}

/// A merge of her judged edit is her own, a merge only of a judged edit of hers that can be
/// read; a copy another author made is never hers. A pick names the root whatever it picked,
/// so it is her own only when it can have re-run the root alone: not a recovery, the root on
/// its `from` branch, no other copy of the root. Its `originHash` (always the root's) is not
/// read.
#[test]
fn own_copy_reads_the_origin() {
    let (_tmp, s, judged, plain) = store();
    let own = |c: &CommittedTx| own_copy(&s.conn, "fin", c);
    assert!(own(&copy(&judged, "fin", merge("e1"))));
    assert!(own(&copy(&judged, "fin", pick("e1", MAIN, None))));
    assert!(
        !own(&copy(&judged, "fin", pick("e1", MAIN, Some("q")))),
        "a recovered copy"
    );
    assert!(
        !own(&copy(&judged, "fin", pick("e1", "x", None))),
        "the root on another branch than the pick's source"
    );
    assert!(
        !own(&copy(&judged, "fin", merge("e2"))),
        "an unjudged origin"
    );
    assert!(
        !own(&copy(&judged, "fin", pick("e2", MAIN, None))),
        "a pick of an unjudged root"
    );
    assert!(
        !own(&copy(&judged, "fin", merge("gone"))),
        "an unread origin"
    );
    assert!(
        !own(&copy(&judged, "ann", merge("e1"))),
        "ann's copy of fin's edit"
    );
    assert!(!own(&plain), "no copy");
}

/// A pick of the root once another record copies it (`record_links.origin`) may have re-run
/// that copy: compared. The pick's own row is not another copy.
#[test]
fn a_pick_beside_another_copy_of_its_root_is_not_her_own() {
    let (_tmp, s, judged, _) = store();
    let link = |id: &str| {
        s.conn
            .execute(
                "INSERT INTO record_links (tx_id, branch, seq, kind, author, origin)
                 VALUES (?1, 'x', ?2, 'merge', 'fin', 'e1')",
                rusqlite::params![id, if id == "copy" { 1 } else { 2 }],
            )
            .unwrap()
    };
    link("copy");
    let c = copy(&judged, "fin", pick("e1", MAIN, None));
    assert!(own_copy(&s.conn, "fin", &c), "its own row");
    link("m1");
    assert!(!own_copy(&s.conn, "fin", &c), "a merge copy of the root");
}

/// An origin whose record cannot be read makes the copy compared, not the commit an error
/// (the read is under the write lock); its diff is never read.
#[test]
fn an_unreadable_origin_is_compared_not_an_error() {
    let (_tmp, s, judged, _) = store();
    s.conn
        .execute(
            "UPDATE txs SET record_bytes = x'00', diff = 'not json' WHERE tx_id = 'e1'",
            [],
        )
        .unwrap();
    assert!(!own_copy(
        &s.conn,
        "fin",
        &copy(&judged, "fin", merge("e1"))
    ));
}
