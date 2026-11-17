//! Unit tests of the copy-tree walk (`Trees`).

use super::*;

/// The two tables the copy-tree walk reads, with only the columns it reads.
fn db() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE txs (tx_id TEXT PRIMARY KEY, branch TEXT NOT NULL);
         CREATE TABLE record_links (tx_id TEXT PRIMARY KEY, branch TEXT NOT NULL, origin TEXT);
         CREATE INDEX record_links_origin ON record_links (origin) WHERE origin IS NOT NULL;",
    )
    .unwrap();
    c
}

fn copy(c: &Connection, tx: &str, branch: &str, origin: &str) {
    c.execute("INSERT INTO txs VALUES (?1, ?2)", params![tx, branch])
        .unwrap();
    c.execute(
        "INSERT INTO record_links VALUES (?1, ?2, ?3)",
        params![tx, branch, origin],
    )
    .unwrap();
}

/// Review of SYNC-10: one import pass that applies N copies `x_i` of one root `e`, each
/// already copied by an earlier `y_i`, walks `e`'s copy tree once, not N times.
#[test]
fn one_walk_per_copy_tree() {
    let c = db();
    c.execute("INSERT INTO txs VALUES ('e', 'main')", [])
        .unwrap();
    let n = 1_000;
    for i in 0..n {
        copy(&c, &format!("x{i}"), &format!("bx{}", i % 7), "e");
        copy(
            &c,
            &format!("y{i}"),
            &format!("by{}", i % 5),
            &format!("x{i}"),
        );
    }
    let mut trees = Trees::default();
    let mut out = BTreeSet::new();
    for i in 0..n {
        trees.branches(&c, &format!("x{i}"), &mut out).unwrap();
    }
    assert_eq!(trees.walks, 1);
    assert_eq!(out.len(), 1 + 7 + 5, "{out:?}");
    assert!(out.contains("main") && out.contains("bx6") && out.contains("by4"));
    // Another root is a second walk; a missing origin's root is the id itself.
    trees.branches(&c, "gone", &mut out).unwrap();
    trees.branches(&c, "gone", &mut out).unwrap();
    assert_eq!(trees.walks, 2);
}
