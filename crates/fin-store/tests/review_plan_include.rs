//! A review plan limited by `include` (arch D42, #307; sub-project 5 §8.4): the change list of a
//! per-author review item is planned with the origins its merge would name, so a record that
//! depends on another author's unmerged record shows as `dependsOnSkipped` before the merge, and
//! the list and the merge agree. No `include` is today's plan; `include: []` leaves everything
//! out; more than `MAX_INCLUDE` origins is `INVALID_OP {field: include}`, as for a merge.

use fin_core::history::{EntryStatus, MAX_INCLUDE};
use fin_core::{CommittedTx, CoreError, Edge, Op, Rational, SCHEMA_VERSION, Tx, VideoInfo};
use fin_store::{BranchCreate, MAIN, MergeReq, ReviewPlan, Store, StoreError};
use tempfile::TempDir;

fn secs(n: i64) -> Rational {
    Rational::from_int(n)
}

fn asset() -> Op {
    fin_core::AssetAdd::media(
        "$a",
        fin_core::AssetLocation::project("media/a.mov"),
        secs(600),
        Some(VideoInfo {
            width: 1920,
            height: 1080,
            rate: secs(30),
            display: None,
            rotation: None,
            pixel_aspect: None,
        }),
        None,
        "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f",
    )
    .into()
}

/// `id` as `s` mints it (spec 4 §4.9.1): `a1` → `a1_<tag>`, the tag of `s`'s namespace or of
/// the one its first claim takes.
fn tg(s: &Store, id: &str) -> String {
    let tag = s.namespace().map_or_else(
        || fin_core::ids::device_tag(s.project_id(), s.server_id(), 0),
        |(_, t)| t,
    );
    format!("{id}_{tag}")
}

/// A clip of `asset` (the store's tagged `a1`).
fn insert(asset: &str, id: &str, at: i64, duration: i64) -> Op {
    fin_core::ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(duration),
        mode: fin_core::InsertMode::Ripple,
        body: fin_core::ItemBody::Clip {
            asset: asset.into(),
            source_in: secs(0),
            speed: fin_core::Rational::from_int(1),
        },
    }
    .into()
}

fn trim(clip: &str, delta: i64) -> Op {
    fin_core::ItemTrim {
        item: clip.into(),
        edge: Edge::End,
        delta: secs(delta),
        mode: fin_core::TrimMode::Ripple,
        alone: false,
    }
    .into()
}

fn edit(s: &mut Store, branch: &str, id: &str, author: &str, ops: Vec<Op>) -> CommittedTx {
    let base = s.head(branch);
    s.commit(Tx {
        tx_id: id.into(),
        author: author.into(),
        branch: branch.into(),
        base_rev: base,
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

fn code(e: StoreError) -> CoreError {
    e.into()
}

/// A project whose main holds the asset `a1` and clips `c1`..`c3`, and `br1` forked from it.
fn project() -> (TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = Store::create(
        &tmp.path().join("server-data"),
        &tmp.path().join("p"),
        "Demo",
        secs(30),
        None,
    )
    .unwrap();
    edit(&mut s, MAIN, "s1", "setup", vec![asset()]);
    let a1 = tg(&s, "a1");
    let clips = vec![
        insert(&a1, "$x", 0, 10),
        insert(&a1, "$y", 10, 10),
        insert(&a1, "$z", 20, 10),
    ];
    edit(&mut s, MAIN, "s2", "setup", clips);
    s.create_branch(BranchCreate {
        tx_id: "fork".into(),
        author: "alice".into(),
        name: Some("feature".into()),
        from: MAIN.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    })
    .unwrap();
    (tmp, s)
}

/// br1: `a1` (author A, a new clip `c4`), `bb1` (author B, trims `c4`: depends on `a1`), `a2`
/// (author A, a new clip of its own). Returns br1's (tagged) id.
fn two_authors(s: &mut Store) -> String {
    let (br1, asset, c4) = (tg(s, "br1"), tg(s, "a1"), tg(s, "c4"));
    edit(
        s,
        &br1,
        "a1",
        "agent:editor:A",
        vec![insert(&asset, "$p", 30, 2)],
    );
    edit(s, &br1, "bb1", "agent:fixer:B", vec![trim(&c4, -1)]);
    edit(
        s,
        &br1,
        "a2",
        "agent:editor:A",
        vec![insert(&asset, "$q", 32, 2)],
    );
    br1
}

fn ids(include: &[&str]) -> Vec<String> {
    include.iter().map(|t| t.to_string()).collect()
}

fn statuses(plan: &ReviewPlan) -> Vec<(&str, EntryStatus, Option<&str>)> {
    plan.entries
        .iter()
        .map(|e| (e.tx_id.as_str(), e.status, e.reason.as_deref()))
        .collect()
}

#[test]
fn no_include_is_todays_plan() {
    let (_tmp, mut s) = project();
    let br1 = two_authors(&mut s);
    let plain = s.review_plan(&br1, MAIN).unwrap();
    assert_eq!(s.review_plan_including(&br1, MAIN, None).unwrap(), plain);
    assert!(
        plain
            .entries
            .iter()
            .all(|e| e.status == EntryStatus::WillMerge)
    );
}

#[test]
fn a_subset_marks_the_rest_not_included() {
    let (_tmp, mut s) = project();
    let br1 = two_authors(&mut s);
    // B's item: its own record only. It depends on A's `a1`, which the merge would not copy.
    let b = s
        .review_plan_including(&br1, MAIN, Some(&ids(&["bb1"])))
        .unwrap();
    assert_eq!(
        statuses(&b),
        [
            ("a1", EntryStatus::Excluded, Some("NOT_INCLUDED")),
            (
                "bb1",
                EntryStatus::DependsOnSkipped,
                Some("DEPENDS_ON_SKIPPED")
            ),
            ("a2", EntryStatus::Excluded, Some("NOT_INCLUDED")),
        ]
    );
    let blamed = b.entries.iter().find(|e| e.tx_id == "bb1").unwrap();
    assert_eq!(blamed.blame.as_deref(), Some("a1"));
    let conflicts: Vec<&str> = b.conflicts.iter().map(|c| c.tx_id.as_str()).collect();
    assert_eq!(conflicts, ["bb1"]);
    // A merge with the same include reports the same conflict and writes nothing.
    let before = s.head(MAIN);
    let err = code(
        s.merge(MergeReq {
            tx_id: "m1".into(),
            author: "carol".into(),
            from: br1.clone(),
            into: MAIN.into(),
            skip_conflicting: false,
            dry_run: false,
            args_hash: None,
            include: Some(ids(&["bb1"])),
            source_up_to: Some(b.source.seq),
            source_generation: None,
        })
        .unwrap_err(),
    );
    assert_eq!(err.code, "CONFLICT");
    let listed: Vec<(String, String)> = err.details["conflicts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["txId"].as_str().unwrap().to_owned(),
                c["reason"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [("bb1".to_owned(), "DEPENDS_ON_SKIPPED".to_owned())]
    );
    assert_eq!(s.head(MAIN), before);
    // A's item: its own records merge; B's is left out, not a conflict.
    let a = s
        .review_plan_including(&br1, MAIN, Some(&ids(&["a1", "a2"])))
        .unwrap();
    assert_eq!(
        statuses(&a),
        [
            ("a1", EntryStatus::WillMerge, None),
            ("bb1", EntryStatus::Excluded, Some("NOT_INCLUDED")),
            ("a2", EntryStatus::WillMerge, None),
        ]
    );
    assert!(a.conflicts.is_empty());
    // The heads are the plain plan's.
    let plain = s.review_plan(&br1, MAIN).unwrap();
    assert_eq!((a.source, a.target), (plain.source, plain.target));
}

#[test]
fn an_empty_include_excludes_all() {
    let (_tmp, mut s) = project();
    let br1 = two_authors(&mut s);
    let none = s.review_plan_including(&br1, MAIN, Some(&[])).unwrap();
    assert!(
        none.entries
            .iter()
            .all(|e| e.status == EntryStatus::Excluded
                && e.reason.as_deref() == Some("NOT_INCLUDED")),
        "{:?}",
        statuses(&none)
    );
    assert!(none.conflicts.is_empty());
}

#[test]
fn over_max_include_is_invalid_op() {
    let (_tmp, mut s) = project();
    let br1 = two_authors(&mut s);
    let many: Vec<String> = (0..=MAX_INCLUDE).map(|n| format!("t{n}")).collect();
    let err = code(
        s.review_plan_including(&br1, MAIN, Some(&many))
            .unwrap_err(),
    );
    assert_eq!(
        (err.code.as_str(), &err.details["field"]),
        ("INVALID_OP", &serde_json::json!("include"))
    );
    // At the limit is planned.
    let at_max: Vec<String> = (0..MAX_INCLUDE).map(|n| format!("t{n}")).collect();
    assert!(s.review_plan_including(&br1, MAIN, Some(&at_max)).is_ok());
}
