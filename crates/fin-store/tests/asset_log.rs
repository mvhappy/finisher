//! `Store::log_of_asset` (6E Task 29): a branch's records that name one asset, newest `limit`
//! below `before`, oldest first, across the fork into its ancestors, as `Store::log` serves
//! them; every other record is left unread.

mod integration_support;

use fin_core::{Op, Rational, SCHEMA_VERSION, Tx};
use fin_store::{BranchCreate, MAIN, Store};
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

fn commit(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) {
    let base = s.head(branch);
    s.commit(tx(id, branch, base, ops)).unwrap();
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
    assert!(s.log_of_asset("nope", &a, None, 256).is_err());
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
