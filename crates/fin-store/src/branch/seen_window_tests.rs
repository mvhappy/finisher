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

fn pick(origin: &str, origin_hash: Option<String>) -> Link {
    Link::CherryPick {
        origin: origin.into(),
        from: "x".into(),
        origin_hash,
        recovers: None,
    }
}

fn merge(origin: &str) -> Link {
    Link::Merge {
        merge_id: "m".into(),
        from: "x".into(),
        origin: origin.into(),
    }
}

/// A merge or a pick of her judged edit is her own; a pick only when its `originHash` names
/// that record, a merge only of a judged edit of hers that can be read; a copy another author
/// made is never hers.
#[test]
fn own_copy_reads_the_origin() {
    let (_tmp, s, judged, plain) = store();
    let hash: String = s
        .conn
        .query_row("SELECT tx_hash FROM txs WHERE tx_id = 'e1'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let own = |c: &CommittedTx| own_copy(&s.conn, "fin", c).unwrap();
    assert!(own(&copy(&judged, "fin", merge("e1"))));
    assert!(own(&copy(&judged, "fin", pick("e1", Some(hash.clone())))));
    assert!(
        !own(&copy(&judged, "fin", pick("e1", None))),
        "no originHash"
    );
    let other = Some(format!("{hash}0"));
    assert!(
        !own(&copy(&judged, "fin", pick("e1", other))),
        "another hash"
    );
    assert!(
        !own(&copy(&judged, "fin", merge("e2"))),
        "an unjudged origin"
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
