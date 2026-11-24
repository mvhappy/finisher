//! `Store::log_mentions`, `Store::sweep_doubts` and the sole-writer chain (#363).

use std::path::PathBuf;
use std::time::Duration;

use fin_core::{AssetKind, Op, Rational, SCHEMA_VERSION, Tx, VideoInfo};
use rusqlite::{Connection, params};

use super::*;
use crate::compact::PendingCompaction;
use crate::import::{ForeignFile, ImportReport};
use crate::scan::NotArrivedWhy;
use crate::{BranchCreate, BranchSet, HistoryReq, MAIN};

/// A digest some file is named by.
const D: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
/// Another digest, named nowhere.
const OTHER: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

fn video() -> Option<VideoInfo> {
    Some(VideoInfo {
        width: 1920,
        height: 1080,
        rate: Rational::from_int(30),
        display: None,
        rotation: None,
        pixel_aspect: None,
    })
}

fn add(path: &str) -> Op {
    fin_core::AssetAdd::media("$a", path, Rational::from_int(60), video(), None, "fp").into()
}

fn update(id: &str, path: &str) -> Op {
    fin_core::AssetUpdate {
        id: id.into(),
        kind: AssetKind::Media,
        path: path.into(),
        fingerprint: "fp-2".into(),
        duration: Some(Rational::from_int(60)),
        video: video(),
        audio: None,
        image: None,
        lottie: None,
        font: None,
        lut: None,
        pins: Default::default(),
    }
    .into()
}

fn commit_on(s: &mut Store, branch: &str, id: &str, ops: Vec<Op>) -> fin_core::CommittedTx {
    s.commit(Tx {
        tx_id: id.into(),
        author: "ann".into(),
        branch: branch.into(),
        base_rev: s.head(branch),
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        ops,
    })
    .unwrap()
}

fn store() -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let (data, dir) = (tmp.path().join("data"), tmp.path().join("p"));
    let s = Store::create(&data, &dir, "Demo", Rational::from_int(30), None).unwrap();
    (tmp, s)
}

fn mentions(s: &Store, needles: &[&str]) -> LogMentions {
    let needles: Vec<String> = needles.iter().map(|n| (*n).to_string()).collect();
    s.log_mentions(&needles).unwrap()
}

fn named(s: &Store) -> bool {
    mentions(s, &[D]).mentioned.contains(D)
}

fn matte(prefix: &str) -> String {
    format!("{prefix}matte-{D}.mp4")
}

fn new_branch(s: &mut Store, id: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: id.into(),
        author: "ann".into(),
        name: Some(id.into()),
        from: MAIN.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    })
    .unwrap()
    .branch
    .id
}

fn history(id: &str) -> HistoryReq {
    HistoryReq {
        tx_id: id.into(),
        author: "ann".into(),
        branch: MAIN.into(),
        dry_run: false,
        args_hash: None,
        to: None,
        after_seq: None,
    }
}

fn quarantine_row(s: &Store, hash: &str, bytes: &[u8]) {
    s.conn
        .execute(
            "INSERT INTO quarantine (tx_hash, branch, origin, reason, detail, record_bytes,
                                     added_at, seen_at, current)
             VALUES (?1, 'main', 'local', 'DIVERGED_TAIL', '', ?2, 0, 0, 1)",
            params![hash, bytes],
        )
        .unwrap();
}

// --- log_mentions ---

#[test]
fn a_digest_is_found_in_an_asset_add_on_main() {
    let (_t, mut s) = store();
    assert!(!named(&s));
    commit_on(&mut s, MAIN, "m1", vec![add(&matte("assets/"))]);
    let m = mentions(&s, &[D, OTHER]);
    assert_eq!(m.mentioned.iter().collect::<Vec<_>>(), vec![D], "{m:?}");
    assert!(m.records >= 1);
    assert_eq!(m.unparsed, 0);
}

#[test]
fn a_digest_is_found_on_a_child_branch_and_an_archived_one() {
    let (_t, mut s) = store();
    let br = new_branch(&mut s, "b1");
    commit_on(&mut s, &br, "c1", vec![add(&matte("assets/"))]);
    assert!(named(&s), "on a child branch");
    s.set_branch(BranchSet {
        tx_id: "arch".into(),
        author: "ann".into(),
        branch: br.clone(),
        name: None,
        archived: Some(true),
        dry_run: false,
        args_hash: None,
        expect_head: None,
    })
    .unwrap();
    assert!(named(&s), "on an archived branch");
}

#[test]
fn a_digest_is_found_after_undo_and_after_undo_then_redo() {
    let (_t, mut s) = store();
    commit_on(&mut s, MAIN, "m1", vec![add(&matte("assets/"))]);
    s.undo(history("u1")).unwrap();
    assert!(named(&s), "after undo");
    s.redo(history("r1")).unwrap();
    assert!(named(&s), "after undo then redo");
}

#[test]
fn a_digest_is_found_in_any_path_form() {
    for path in [
        matte("/projects/demo/assets/"),
        matte("./assets/"),
        format!("assets/MATTE-{}.MP4", D.to_ascii_uppercase()),
        format!("C:\\Demo\\assets\\matte-{D}.mp4"),
    ] {
        let (_t, mut s) = store();
        commit_on(&mut s, MAIN, "m1", vec![add(&path)]);
        assert!(named(&s), "{path}");
    }
}

#[test]
fn a_digest_is_found_in_an_asset_update_path() {
    let (_t, mut s) = store();
    let a = commit_on(&mut s, MAIN, "m1", vec![add("/media/a.mov")]);
    let id = a
        .bindings
        .values()
        .next()
        .cloned()
        .expect("a minted asset id");
    assert!(!named(&s));
    commit_on(&mut s, MAIN, "m2", vec![update(&id, &matte("assets/"))]);
    assert!(named(&s));
}

#[test]
fn a_digest_is_found_in_a_quarantined_record_after_a_rewind() {
    // Both rewinds (`import::rewind`, `import::apply`) copy every row they take out of `txs`
    // into `quarantine` first; this is what such a rewind leaves.
    let (_t, mut s) = store();
    commit_on(&mut s, MAIN, "m1", vec![add(&matte("assets/"))]);
    let bytes: Vec<u8> = s
        .conn
        .query_row("SELECT record_bytes FROM txs WHERE tx_id = 'm1'", [], |r| {
            r.get(0)
        })
        .unwrap();
    quarantine_row(&s, "h-m1", &bytes);
    s.conn
        .execute("DELETE FROM txs WHERE tx_id = 'm1'", [])
        .unwrap();
    let m = mentions(&s, &[D]);
    assert!(m.mentioned.contains(D), "{m:?}");
    assert_eq!(m.quarantined, 1);
}

#[test]
fn an_escaped_digest_is_found_and_an_unparsable_escaped_record_is_counted() {
    let (_t, s) = store();
    // `m` and `0` escaped: the raw bytes hold no 64-digit run.
    let escaped = format!(
        r#"{{"ops":[{{"op":"asset.add","path":"assets/\u006datte-\u0030{}.mp4"}}]}}"#,
        &D[1..]
    );
    quarantine_row(&s, "h1", escaped.as_bytes());
    let m = mentions(&s, &[D]);
    assert!(m.mentioned.contains(D), "{m:?}");
    assert_eq!(m.unparsed, 0);

    quarantine_row(&s, "h2", br#"{"path":"\u00"#);
    assert_eq!(mentions(&s, &[OTHER]).unparsed, 1);
    // A record without an escape is matched on its bytes and never parsed.
    quarantine_row(&s, "h3", b"not json at all");
    assert_eq!(mentions(&s, &[OTHER]).unparsed, 1);
}

#[test]
fn an_escaped_key_is_matched_too() {
    let (_t, s) = store();
    let key = format!(r#"{{"\u0030{}":1}}"#, &D[1..]);
    quarantine_row(&s, "h1", key.as_bytes());
    assert!(named(&s));
}

#[test]
fn a_digest_no_record_names_is_not_mentioned() {
    let (_t, mut s) = store();
    commit_on(&mut s, MAIN, "m1", vec![add(&matte("assets/"))]);
    // A digest inside a longer run of hex digits still counts (any window).
    commit_on(
        &mut s,
        MAIN,
        "m2",
        vec![add(&format!("/m/ff{OTHER}ff.mov"))],
    );
    let m = mentions(&s, &[OTHER]);
    assert!(m.mentioned.contains(OTHER));
    let near = format!("{}1", &OTHER[..63]);
    assert!(mentions(&s, &[&near]).mentioned.is_empty());
}

// --- sweep_doubts ---

fn doubts(s: &mut Store) -> Vec<&'static str> {
    s.sweep_doubts().unwrap()
}

fn observe(s: &mut Store, r: &ImportReport) {
    let (kind, dir, now) = (s.storage_kind(), s.project_dir.clone(), s.ctl.now());
    s.follow.observe(r, kind, &dir, vec![], now);
}

#[test]
fn a_fresh_store_that_holds_the_lease_has_no_doubt() {
    let (_t, mut s) = store();
    commit_on(&mut s, MAIN, "m1", vec![add("/m/a.mov")]);
    assert_eq!(doubts(&mut s), Vec::<&str>::new());
}

#[test]
fn a_follower_is_read_only() {
    let (t, _a) = store();
    let mut b = Store::open(&t.path().join("data-b"), &t.path().join("p")).unwrap();
    let d = doubts(&mut b);
    assert!(d.contains(&"readOnly"), "{d:?}");
    assert!(d.contains(&"leaseCheck"), "{d:?}");
}

#[test]
fn a_failing_lease_check_is_a_doubt() {
    let (_t, mut s) = store();
    s.set_test_lease(1, false);
    assert!(doubts(&mut s).contains(&"leaseCheck"));
}

#[test]
fn every_import_status_list_is_a_doubt() {
    let segs = |n: &str| {
        PathBuf::from("p")
            .join(".finisher")
            .join("segments")
            .join(n)
    };
    let cases: Vec<(&str, ImportReport)> = vec![
        (
            "importError",
            ImportReport {
                error: Some(fin_core::CoreError::new("REPLAY_FAILED", "x")),
                ..ImportReport::default()
            },
        ),
        (
            "segmentsWaiting",
            ImportReport {
                waiting: vec!["h".into()],
                ..ImportReport::default()
            },
        ),
        (
            "segmentsPending",
            ImportReport {
                pending: vec!["h".into()],
                ..ImportReport::default()
            },
        ),
        (
            "unknownBranches",
            ImportReport {
                unknown_branches: vec!["br9".into()],
                ..ImportReport::default()
            },
        ),
        (
            "foreignFiles",
            ImportReport {
                foreign: vec![ForeignFile {
                    path: segs("x.seg (1)"),
                    conflict_copy: None,
                    known: 0,
                    quarantined: 0,
                }],
                ..ImportReport::default()
            },
        ),
    ];
    for (code, r) in cases {
        let (_t, mut s) = store();
        observe(&mut s, &r);
        let d = doubts(&mut s);
        assert!(d.contains(&code), "{code}: {d:?}");
    }
    let (_t, mut s) = store();
    for why in [
        NotArrivedWhy::Placeholder,
        NotArrivedWhy::Incomplete,
        NotArrivedWhy::Locked,
    ] {
        let r = ImportReport {
            not_arrived: vec![(s.project_dir.join(".finisher/segments/main/x.seg"), why)],
            ..ImportReport::default()
        };
        observe(&mut s, &r);
        assert!(doubts(&mut s).contains(&"arriving"), "{why:?}");
    }
}

#[test]
fn missing_segments_are_a_doubt() {
    let (_t, mut s) = store();
    let now = s.ctl.now();
    s.export.restore.restored.push(("main/x.seg".into(), now));
    assert!(doubts(&mut s).contains(&"segmentsMissing"));
    let (_t, mut s) = store();
    let Some(then) = s.ctl.now().checked_sub(Duration::from_secs(3600)) else {
        return;
    };
    let r = ImportReport {
        waiting: vec!["h".into()],
        ..ImportReport::default()
    };
    let (kind, dir) = (s.storage_kind(), s.project_dir.clone());
    s.follow.observe(&r, kind, &dir, vec![], then);
    assert!(doubts(&mut s).contains(&"segmentsMissing"));
}

#[test]
fn a_listed_compaction_manifest_is_a_doubt() {
    let mut c = CompactionStatus::default();
    assert!(!compaction_doubt(&c));
    for state in ["arriving", "grace", "waiting", "abandoned", "unreadable"] {
        c.pending = vec![PendingCompaction {
            manifest: "m".into(),
            branch: None,
            writer_id: None,
            state: state.into(),
            reason: None,
            grace_ends_ms: None,
        }];
        assert!(compaction_doubt(&c), "{state}");
    }
}

#[test]
fn an_incomplete_salvage_is_a_doubt() {
    let (_t, mut s) = store();
    set_meta(
        &s.conn,
        "salvageIncomplete",
        r#"[{"copy":"copy.fdb","errors":["x"],"at":0}]"#,
    )
    .unwrap();
    assert!(doubts(&mut s).contains(&"salvageIncomplete"));
    // Acknowledged, it is still a salvage that could not read everything.
    set_meta(
        &s.conn,
        "salvageIncomplete",
        r#"[{"copy":"copy.fdb","errors":["x"],"at":0,"acknowledged":true}]"#,
    )
    .unwrap();
    assert!(doubts(&mut s).contains(&"salvageIncomplete"));
    // A value that does not parse fails closed.
    set_meta(&s.conn, "salvageIncomplete", "{").unwrap();
    assert!(doubts(&mut s).contains(&"salvageIncomplete"));
    set_meta(&s.conn, "salvageIncomplete", "[]").unwrap();
    assert!(!doubts(&mut s).contains(&"salvageIncomplete"));
}

#[test]
fn a_gap_in_a_branch_log_is_a_doubt() {
    let (_t, mut s) = store();
    for i in 0..3 {
        commit_on(
            &mut s,
            MAIN,
            &format!("m{i}"),
            vec![add(&format!("/m/{i}.mov"))],
        );
    }
    let br = new_branch(&mut s, "b1");
    commit_on(&mut s, &br, "c1", vec![add("/m/c.mov")]);
    assert!(!doubts(&mut s).contains(&"logGap"));
    s.conn
        .execute("DELETE FROM txs WHERE tx_id = 'm1'", [])
        .unwrap();
    assert!(doubts(&mut s).contains(&"logGap"), "a middle record");

    let (_t, mut s) = store();
    commit_on(&mut s, MAIN, "m0", vec![add("/m/0.mov")]);
    let br = new_branch(&mut s, "b1");
    commit_on(&mut s, &br, "c1", vec![add("/m/c.mov")]);
    commit_on(&mut s, &br, "c2", vec![add("/m/d.mov")]);
    s.conn
        .execute("DELETE FROM txs WHERE tx_id = 'c1'", [])
        .unwrap();
    assert!(
        doubts(&mut s).contains(&"logGap"),
        "a child branch's first record"
    );

    let (_t, mut s) = store();
    commit_on(&mut s, MAIN, "m0", vec![add("/m/0.mov")]);
    s.conn
        .execute("UPDATE txs SET branch = 'br77' WHERE tx_id = 'm0'", [])
        .unwrap();
    assert!(
        doubts(&mut s).contains(&"logGap"),
        "rows of an unknown branch"
    );
}

// --- the sole-writer chain ---

fn meta_db() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);")
        .unwrap();
    c
}

fn chain(c: &Connection) -> Option<String> {
    meta(c, SOLE_WRITER_EPOCH).unwrap()
}

fn previous(claims: &[(u64, Option<&str>)]) -> Previous {
    Previous {
        record: Some("me".into()),
        damaged: false,
        claims: claims
            .iter()
            .map(|(e, o)| (*e, o.map(str::to_string)))
            .collect(),
    }
}

#[test]
fn the_chain_starts_and_follows_lone_acquisitions() {
    let c = meta_db();
    note_acquired(&c, "me", &previous(&[]), 1, false);
    assert_eq!(chain(&c).as_deref(), Some("1"), "starts");
    note_acquired(&c, "me", &previous(&[]), 2, false);
    assert_eq!(chain(&c).as_deref(), Some("2"), "+1");
    // A leftover claim of our own skipped epoch 3 (owner decision 2026-11-24).
    note_acquired(&c, "me", &previous(&[(3, Some("me"))]), 4, false);
    assert_eq!(chain(&c).as_deref(), Some("4"), "over our own claim");
    assert!(sole_writer(&c, "me", Some(4)).unwrap());
    assert!(!sole_writer(&c, "me", Some(5)).unwrap());
    assert!(!sole_writer(&c, "me", None).unwrap());
}

#[test]
fn another_writer_breaks_the_chain_for_good() {
    let broken = |claims: &[(u64, Option<&str>)], epoch: u64, wait: bool| {
        let c = meta_db();
        set_meta(&c, SOLE_WRITER_EPOCH, "2").unwrap();
        note_acquired(&c, "me", &previous(claims), epoch, wait);
        assert_eq!(
            chain(&c).as_deref(),
            Some(BROKEN),
            "{claims:?} {epoch} {wait}"
        );
        assert!(!sole_writer(&c, "me", Some(epoch)).unwrap());
        // The next lone acquisition finds this one's own claim below it: still broken.
        note_acquired(
            &c,
            "me",
            &previous(&[(epoch, Some("me"))]),
            epoch + 1,
            false,
        );
        assert_eq!(chain(&c).as_deref(), Some(BROKEN), "later at {}", epoch + 1);
        assert!(!sole_writer(&c, "me", Some(epoch + 1)).unwrap());
    };
    broken(&[], 3, true); // the ordering rule saw another writer
    broken(&[(3, Some("you"))], 4, false); // a foreign claim in the skipped epochs
    broken(&[(3, None)], 4, false); // a claim whose owner is unreadable
    broken(&[], 4, false); // a skipped epoch no claim accounts for
    broken(&[], 2, false); // not above the stored epoch
}

#[test]
fn a_foreign_segment_writer_breaks_the_proof_and_keeps_the_chain_from_starting() {
    let c = meta_db();
    set_meta(&c, "serverIds", r#"["me","me-old"]"#).unwrap();
    set_meta(&c, "segmentWriters", r#"["me-old"]"#).unwrap();
    note_acquired(&c, "me", &previous(&[]), 1, false);
    assert!(
        sole_writer(&c, "me", Some(1)).unwrap(),
        "a renewed id of ours"
    );
    set_meta(&c, "segmentWriters", r#"["me-old","you"]"#).unwrap();
    assert!(!sole_writer(&c, "me", Some(1)).unwrap());
    set_meta(&c, "segmentWriters", "not json").unwrap();
    assert!(!sole_writer(&c, "me", Some(1)).unwrap(), "fails closed");
    let fresh = meta_db();
    set_meta(&fresh, "segmentWriters", r#"["you"]"#).unwrap();
    note_acquired(&fresh, "me", &previous(&[]), 1, false);
    assert_eq!(chain(&fresh).as_deref(), Some(BROKEN));
    // A first acquisition that waits never starts it either.
    let waited = meta_db();
    note_acquired(&waited, "me", &previous(&[]), 1, true);
    note_acquired(&waited, "me", &previous(&[(1, Some("me"))]), 2, false);
    assert_eq!(chain(&waited).as_deref(), Some(BROKEN));
}

#[test]
fn a_failed_write_fails_this_lease_and_the_next_lone_one_extends_over_it() {
    let c = meta_db();
    note_acquired(&c, "me", &previous(&[]), 1, false);
    c.execute_batch("PRAGMA query_only = 1").unwrap();
    note_acquired(&c, "me", &previous(&[]), 2, false);
    assert_eq!(chain(&c).as_deref(), Some("1"));
    assert!(!sole_writer(&c, "me", Some(2)).unwrap());
    // Epoch 2 was a lone acquisition of ours: its claim lets the next one extend.
    c.execute_batch("PRAGMA query_only = 0").unwrap();
    note_acquired(&c, "me", &previous(&[(2, Some("me"))]), 3, false);
    assert_eq!(chain(&c).as_deref(), Some("3"));
}

#[test]
fn a_store_extends_its_chain_across_reopens_and_another_server_breaks_it() {
    let (t, s) = store();
    let epoch = |s: &Store| meta(&s.conn, SOLE_WRITER_EPOCH).unwrap();
    assert_eq!(epoch(&s).as_deref(), Some("1"));
    let (data, dir) = (t.path().join("data"), t.path().join("p"));
    s.close().unwrap();
    let mut s = Store::open(&data, &dir).unwrap();
    assert_eq!(epoch(&s).as_deref(), Some("2"));
    assert!(!doubts(&mut s).contains(&"otherWriter"));
    s.close().unwrap();
    // Another server takes the released lease: its acquisition replaced our record.
    let data_b = t.path().join("data-b");
    let mut b = Store::open(&data_b, &dir).unwrap();
    assert!(b.lease().is_some(), "{:?}", b.lease_state());
    assert!(doubts(&mut b).contains(&"otherWriter"));
    b.close().unwrap();
    // Its own lone re-acquisition does not start a chain it never had.
    let mut b = Store::open(&data_b, &dir).unwrap();
    assert!(b.lease().is_some());
    assert!(doubts(&mut b).contains(&"otherWriter"));
    b.close().unwrap();
    // We, back after it, see its record replaced: broken, and still after a lone reopen.
    let mut s = Store::open(&data, &dir).unwrap();
    assert!(s.lease().is_some());
    assert!(doubts(&mut s).contains(&"otherWriter"));
    s.close().unwrap();
    let mut s = Store::open(&data, &dir).unwrap();
    assert!(s.lease().is_some());
    assert_eq!(epoch(&s).as_deref(), Some(BROKEN));
    assert!(doubts(&mut s).contains(&"otherWriter"));
}
