//! `Store::log_mentions`, `Store::sweep_doubts` and the sole-writer chain (#363).

use std::path::PathBuf;
use std::time::Duration;

use fin_core::{AssetKind, AssetLocation, Op, Rational, SCHEMA_VERSION, Tx, VideoInfo};
use rusqlite::params;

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

/// A library or linked-folder id (lower-case ULID shape).
const ROOT_ID: &str = "01hzzzzzzzzzzzzzzzzzzzzzzz";

/// `path` below the project folder; `lib:<path>` below a library, `dir:<path>` below a
/// linked folder. A schema-8 `legacy` path (absolute, `./`, Windows) is refused from a
/// commit, so its record bytes are covered by the raw-row tests.
fn loc(path: &str) -> AssetLocation {
    if let Some(p) = path.strip_prefix("lib:") {
        AssetLocation::library(ROOT_ID, p)
    } else if let Some(p) = path.strip_prefix("dir:") {
        AssetLocation::folder(ROOT_ID, p)
    } else {
        AssetLocation::project(path)
    }
}

/// A well-formed fingerprint that names neither digest.
fn fingerprint(c: char) -> String {
    format!("blake3:{}", c.to_string().repeat(64))
}

fn add(path: &str) -> Op {
    fin_core::AssetAdd::media(
        "$a",
        loc(path),
        Rational::from_int(60),
        video(),
        None,
        fingerprint('a'),
    )
    .into()
}

fn update(id: &str, path: &str) -> Op {
    fin_core::AssetUpdate {
        id: id.into(),
        kind: AssetKind::Media,
        location: loc(path),
        fingerprint: fingerprint('b'),
        content_hash: None,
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
        seen_rev: None,
        stack: None,
        subject: None,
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
        stack: None,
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
        matte("assets/"),
        matte("lib:demo/assets/"),
        matte("dir:assets/"),
        format!("assets/MATTE-{}.MP4", D.to_ascii_uppercase()),
    ] {
        let (_t, mut s) = store();
        commit_on(&mut s, MAIN, "m1", vec![add(&path)]);
        assert!(named(&s), "{path}");
    }
}

#[test]
fn a_digest_is_found_in_an_asset_update_path() {
    let (_t, mut s) = store();
    let a = commit_on(&mut s, MAIN, "m1", vec![add("lib:media/a.mov")]);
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
        vec![add(&format!("lib:m/ff{OTHER}ff.mov"))],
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
    commit_on(&mut s, MAIN, "m1", vec![add("lib:m/a.mov")]);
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
            vec![add(&format!("lib:m/{i}.mov"))],
        );
    }
    let br = new_branch(&mut s, "b1");
    commit_on(&mut s, &br, "c1", vec![add("lib:m/c.mov")]);
    assert!(!doubts(&mut s).contains(&"logGap"));
    s.conn
        .execute("DELETE FROM txs WHERE tx_id = 'm1'", [])
        .unwrap();
    assert!(doubts(&mut s).contains(&"logGap"), "a middle record");

    let (_t, mut s) = store();
    commit_on(&mut s, MAIN, "m0", vec![add("lib:m/0.mov")]);
    let br = new_branch(&mut s, "b1");
    commit_on(&mut s, &br, "c1", vec![add("lib:m/c.mov")]);
    commit_on(&mut s, &br, "c2", vec![add("lib:m/d.mov")]);
    s.conn
        .execute("DELETE FROM txs WHERE tx_id = 'c1'", [])
        .unwrap();
    assert!(
        doubts(&mut s).contains(&"logGap"),
        "a child branch's first record"
    );

    let (_t, mut s) = store();
    commit_on(&mut s, MAIN, "m0", vec![add("lib:m/0.mov")]);
    s.conn
        .execute("UPDATE txs SET branch = 'br77' WHERE tx_id = 'm0'", [])
        .unwrap();
    assert!(
        doubts(&mut s).contains(&"logGap"),
        "rows of an unknown branch"
    );
}
