//! `Store::log_of_asset` (6E Task 29): a branch's records that name one asset, newest `limit`
//! below `before`, oldest first, across the fork into its ancestors, as `Store::log` serves
//! them, ending at the asset's newest `asset.add`; every other record, and every record below
//! that add, is left unread.

mod integration_support;

use fin_core::{CoreError, Op, Rational, SCHEMA_VERSION, Tx};
use fin_store::{BranchCreate, CherryPickReq, HistoryReq, MAIN, MergeReq, RevertReq, Store};
use integration_support as is;

fn tx(id: &str, branch: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: branch.into(),
        base_rev,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

fn commit(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) -> fin_core::CommittedTx {
    let base = s.head(branch);
    s.commit(tx(id, branch, base, ops)).unwrap()
}

/// Branch `name` made from main; its id.
fn branch(s: &mut Store, name: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: format!("br-{name}"),
        author: "test".into(),
        name: Some(name.into()),
        from: MAIN.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    })
    .unwrap()
    .branch
    .id
}

/// `asset` moved into `bin` (`None`: out of every bin).
fn mv(asset: &str, bin: Option<&str>) -> Op {
    serde_json::from_value(serde_json::json!({ "op": "asset.move", "asset": asset, "bin": bin }))
        .unwrap()
}

/// A clip of `asset` at `at`.
fn clip(asset: &str, id: &str, at: i64) -> Op {
    fin_core::ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: Rational::from_int(at),
        duration: Rational::from_int(1),
        mode: fin_core::InsertMode::Overwrite,
        body: fin_core::ItemBody::Clip {
            asset: asset.into(),
            source_in: Rational::from_int(0),
            speed: Rational::from_int(1),
        },
    }
    .into()
}

/// The txIds and revs of a log, in its order.
fn ids(log: &fin_store::HistoryLog) -> Vec<(String, u64)> {
    let v = serde_json::to_value(&log.records).unwrap();
    v.as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["tx"]["txId"].as_str().unwrap().to_string(),
                r["rev"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn strs(v: &[(&str, u64)]) -> Vec<(String, u64)> {
    v.iter().map(|(a, b)| ((*a).to_string(), *b)).collect()
}

#[test]
fn log_of_asset_reads_only_the_records_naming_it_across_the_fork() {
    let e = is::env();
    let mut s = e.create("a");
    commit(&mut s, "add-a", MAIN, vec![is::asset("media/a.mov")]);
    commit(&mut s, "add-b", MAIN, vec![is::asset("media/b.mov")]);
    let (a, b) = (is::tg(&s, "a1"), is::tg(&s, "a2"));
    for n in 0..5 {
        commit(&mut s, &format!("b{n}"), MAIN, vec![clip(&b, "$c", n * 2)]);
    }
    commit(&mut s, "a-main", MAIN, vec![clip(&a, "$c", 20)]);
    let feature = s
        .create_branch(BranchCreate {
            tx_id: "br".into(),
            author: "test".into(),
            name: Some("feature".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap()
        .branch
        .id;
    commit(&mut s, "b-feat", &feature, vec![clip(&b, "$c", 30)]);
    commit(&mut s, "a-feat", &feature, vec![clip(&a, "$c", 32)]);
    commit(&mut s, "b-main", MAIN, vec![clip(&b, "$c", 40)]);

    // The asset's add and its two clips, the one below the fork read on main; nothing of b's.
    let log = s.log_of_asset(&feature, &a, None, 256).unwrap();
    assert_eq!(log.head, s.head(&feature));
    assert_eq!(
        ids(&log),
        strs(&[("add-a", 1), ("a-main", 8), ("a-feat", 11)])
    );
    // The newest `limit` below `before`, oldest first: a page back from the head.
    assert_eq!(
        ids(&s.log_of_asset(&feature, &a, None, 2).unwrap()),
        strs(&[("a-main", 8), ("a-feat", 11)])
    );
    assert_eq!(
        ids(&s.log_of_asset(&feature, &a, Some(8), 2).unwrap()),
        strs(&[("add-a", 1)])
    );
    // Main's own: b's records there, not the feature branch's.
    let on_main = ids(&s.log_of_asset(MAIN, &b, None, 256).unwrap());
    assert_eq!(on_main.first().map(|x| x.0.as_str()), Some("add-b"));
    assert_eq!(on_main.len(), 7);
    assert!(on_main.iter().all(|(id, _)| id != "b-feat"));
    // As `log` serves each.
    let full = s.log(&feature, None, 256).unwrap();
    let served = serde_json::to_value(&full.records).unwrap();
    let a_feat = served
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["tx"]["txId"] == "a-feat")
        .unwrap()
        .clone();
    assert_eq!(serde_json::to_value(&log.records).unwrap()[2], a_feat);
    // An unknown asset names nothing; an unknown branch is refused as `log` refuses it.
    assert!(
        s.log_of_asset(MAIN, "a9_x", None, 256)
            .unwrap()
            .records
            .is_empty()
    );
    let err: CoreError = s.log_of_asset("nope", &a, None, 256).unwrap_err().into();
    assert_eq!(err.code, "BRANCH_NOT_FOUND");
}

#[test]
fn log_of_asset_refuses_a_gap_as_damage() {
    let e = is::env();
    let mut s = e.create("a");
    commit(&mut s, "add-a", MAIN, vec![is::asset("media/a.mov")]);
    let a = is::tg(&s, "a1");
    for n in 0..3 {
        commit(&mut s, &format!("c{n}"), MAIN, vec![clip(&a, "$c", n * 2)]);
    }
    rusqlite::Connection::open(s.db_path())
        .unwrap()
        .execute("DELETE FROM txs WHERE tx_id = 'c1'", [])
        .unwrap();
    let err: fin_core::CoreError = s.log_of_asset(MAIN, &a, None, 256).unwrap_err().into();
    assert_eq!(err.code, "DB_ERROR");
    assert_eq!(err.details["seq"], 3);
}

/// An asset's add is the oldest record served: the log below it is not read (review 5, item 3),
/// so neither a record there naming the asset (its bytes made unreadable here: a read of them
/// fails) nor a gap there (item 5: the contiguity check covers only the rows read) is seen. A
/// gap above the add still is.
#[test]
fn log_of_asset_stops_at_the_add_and_checks_only_what_it_read() {
    let e = is::env();
    let mut s = e.create("a");
    commit(&mut s, "add-b", MAIN, vec![is::asset("media/b.mov")]);
    let b = is::tg(&s, "a1");
    for n in 0..300 {
        commit(&mut s, &format!("b{n}"), MAIN, vec![clip(&b, "$c", n * 2)]);
    }
    commit(&mut s, "add-a", MAIN, vec![is::asset("media/a.mov")]);
    let a = is::tg(&s, "a2");
    commit(&mut s, "a0", MAIN, vec![clip(&a, "$c", 700)]);
    commit(&mut s, "a1", MAIN, vec![clip(&a, "$c", 702)]);
    let want = strs(&[("add-a", 302), ("a0", 303), ("a1", 304)]);
    assert_eq!(ids(&s.log_of_asset(MAIN, &a, None, 256).unwrap()), want);
    let db = rusqlite::Connection::open(s.db_path()).unwrap();
    // The row just below the add names the asset and cannot be decoded.
    let junk = format!("not a record: {}", serde_json::to_string(&a).unwrap());
    db.execute(
        "UPDATE txs SET record_bytes = CAST(?1 AS BLOB) WHERE tx_id = 'b299'",
        [&junk],
    )
    .unwrap();
    assert_eq!(ids(&s.log_of_asset(MAIN, &a, None, 256).unwrap()), want);
    // A page ending at the add, and one below it, read nothing below either.
    assert_eq!(
        ids(&s.log_of_asset(MAIN, &a, Some(303), 256).unwrap()),
        strs(&[("add-a", 302)])
    );
    // A gap below the add.
    db.execute("DELETE FROM txs WHERE tx_id = 'b10'", [])
        .unwrap();
    assert_eq!(ids(&s.log_of_asset(MAIN, &a, None, 256).unwrap()), want);
    // One above it, in a row that does not name the asset, is damage still.
    commit(&mut s, "b-late", MAIN, vec![clip(&b, "$c", 800)]);
    commit(&mut s, "a2", MAIN, vec![clip(&a, "$c", 802)]);
    db.execute("DELETE FROM txs WHERE tx_id = 'b-late'", [])
        .unwrap();
    let err: CoreError = s.log_of_asset(MAIN, &a, None, 256).unwrap_err().into();
    assert_eq!(err.code, "DB_ERROR");
    assert_eq!(err.details["seq"], 305);
    assert!(err.details.get("reason").is_none());
}

/// Every record a refresh's aftermath reads of an asset: an undo and a redo (their inverse ops
/// name it), a merge's copy, a `history.revert` of its group, a cherry-pick; and past an undo
/// of its removal, back to its add.
#[test]
fn log_of_asset_reads_undos_redos_copies_and_reverts() {
    let e = is::env();
    let mut s = e.create("a");
    let mut ids_of = vec![];
    for (n, path) in ["media/a.mov", "media/b.mov", "media/c.mov"]
        .iter()
        .enumerate()
    {
        commit(&mut s, &format!("add{n}"), MAIN, vec![is::asset(path)]);
        ids_of.push(is::tg(&s, &format!("a{}", n + 1)));
    }
    let (a, b, c) = (ids_of[0].clone(), ids_of[1].clone(), ids_of[2].clone());
    let bin = commit(
        &mut s,
        "bin",
        MAIN,
        vec![
            fin_core::BinAdd {
                id: "$x".into(),
                name: "X".into(),
                parent: None,
            }
            .into(),
        ],
    )
    .bindings["$x"]
        .clone();
    let (merged, picked) = (branch(&mut s, "merged"), branch(&mut s, "picked"));
    // a: moved on a branch, merged into main, the merge group reverted.
    commit(&mut s, "mva", &merged, vec![mv(&a, Some(&bin))]);
    s.merge(MergeReq {
        tx_id: "g1".into(),
        author: "test".into(),
        from: merged.clone(),
        into: MAIN.into(),
        skip_conflicting: false,
        dry_run: false,
        args_hash: None,
        include: None,
        source_up_to: None,
        source_generation: None,
    })
    .unwrap();
    s.revert(RevertReq {
        tx_id: "rv1".into(),
        author: "test".into(),
        merge_id: "g1".into(),
        branch: MAIN.into(),
        dry_run: false,
        args_hash: None,
    })
    .unwrap();
    // b: moved on another, picked into main.
    commit(&mut s, "mvb", &picked, vec![mv(&b, Some(&bin))]);
    s.cherry_pick(CherryPickReq {
        tx_id: "p1".into(),
        author: "test".into(),
        origin: "mvb".into(),
        into: MAIN.into(),
        dry_run: false,
        args_hash: None,
    })
    .unwrap();
    // c: moved on main, undone, redone.
    commit(&mut s, "mvc", MAIN, vec![mv(&c, Some(&bin))]);
    let history = |tx_id: &str| HistoryReq {
        tx_id: tx_id.into(),
        author: "test".into(),
        stack: None,
        branch: MAIN.into(),
        dry_run: false,
        args_hash: None,
        to: None,
        after_seq: None,
    };
    s.undo(history("u1")).unwrap();
    s.redo(history("r1")).unwrap();
    let txids = |s: &Store, asset: &str| -> Vec<String> {
        ids(&s.log_of_asset(MAIN, asset, None, 256).unwrap())
            .into_iter()
            .map(|x| x.0)
            .collect()
    };
    assert_eq!(txids(&s, &a), ["add0", "g1-1", "rv1"]);
    assert_eq!(txids(&s, &b), ["add1", "p1"]);
    assert_eq!(txids(&s, &c), ["add2", "mvc", "u1", "r1"]);
    // c removed, and the removal undone: the undo's inverse of the removal is no add, so the
    // read goes on to the asset's own.
    commit(
        &mut s,
        "rm-c",
        MAIN,
        vec![Op::AssetRemove { id: c.clone() }],
    );
    s.undo(history("u2")).unwrap();
    assert_eq!(txids(&s, &c), ["add2", "mvc", "u1", "r1", "rm-c", "u2"]);
}
