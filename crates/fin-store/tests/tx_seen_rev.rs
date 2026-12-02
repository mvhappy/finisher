//! `Tx.seenRev` through the store (arch D41 #303): a committed record keeps it on `tx.get`,
//! and a database rebuilt from the folder's segments keeps it too.

use crate::integration_support;

use std::fs;

use fin_core::{SCHEMA_VERSION, Tx};
use fin_store::{MAIN, ServedTx, Store, TxStatus};
use integration_support::*;

/// `tx_id` as `tx.get` serves it, after checking its wire JSON carries `seenRev: 3`.
fn served(s: &Store, tx_id: &str) -> ServedTx {
    let TxStatus::Committed(c) = s.tx_status(tx_id).unwrap() else {
        panic!("{tx_id} is not committed");
    };
    let wire = serde_json::to_value(&c).unwrap();
    assert_eq!(wire["tx"]["seenRev"], 3, "{wire}");
    c
}

#[test]
fn seen_rev_survives_tx_get_and_a_rebuild() {
    let e = env();
    let mut a = e.create("a");
    for i in 0..3 {
        commit(
            &mut a,
            &format!("t0-{i}"),
            vec![asset(&format!("/m/{i}.mov"))],
        );
    }
    // The cursor travels with the generation it was read at (Task 3).
    let opts = fin_store::CommitOpts {
        seen_generation: Some(a.generation_token(MAIN)),
        ..Default::default()
    };
    let c = a
        .commit_expecting(
            Tx {
                tx_id: "t1".into(),
                author: "test".into(),
                branch: MAIN.into(),
                base_rev: a.head(MAIN),
                schema_version: SCHEMA_VERSION,
                args_hash: None,
                via: None,
                seen_rev: Some(3),
                stack: None,
                subject: None,
                ops: vec![asset("/m/a.mov")],
            },
            None,
            &opts,
        )
        .unwrap();
    assert_eq!(c.tx.seen_rev, Some(3));
    let got = served(&a, "t1");
    assert_eq!(got.tx.seen_rev, Some(3), "tx.get keeps it");
    assert_eq!((&got.tx.stack, &got.tx.subject), (&None, &None));

    let db = a.db_path().to_path_buf();
    a.close().unwrap();
    fs::remove_dir_all(db.parent().unwrap()).unwrap();

    let a = e.open("a");
    let rebuilt = served(&a, "t1");
    assert_eq!(rebuilt.tx.seen_rev, Some(3), "the rebuild keeps it");
    assert_eq!(rebuilt, got);
}
