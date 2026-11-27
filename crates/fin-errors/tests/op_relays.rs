//! Every code an op can fail with declares the stale-commit relays' keys (#323 Task 4e review
//! B3). A commit whose `baseRev` is behind the head is rebased (fin-store `commit.rs`): fin-core
//! applies the tx at its base first, and an error there comes back with that `baseRev`
//! (`rebase/engine.rs` `at_base`: every error `apply_tx_mode` returns, each op's with `opIndex`
//! and the tx's `SCHEMA_VERSION`); fin-store adds the tx's `txId` to every error the rebase
//! returns (`with_tx_id`: those, `CONFLICT`, and a damaged record's `INVALID_FORMAT` or
//! `UNBOUND_PLACEHOLDER` from the steps since the base). A typed row refuses a key it does not
//! declare, so each of those rows declares both, optional.
//!
//! An op's error is told by `opIndex` (apply's `at_op` adds it to every one, and each row it
//! reaches declares it); the other codes the relays reach are named here. `fin`'s
//! `tests/catalogue_details.rs` drives a stale refusal through the store and checks it.

use std::collections::{BTreeMap, BTreeSet};

use fin_errors::{catalogue, entries};

/// The codes the relays reach that are not an op's (`txId` always, `baseRev` where `at_base`
/// reaches them).
const NAMED: [(&str, &[&str]); 4] = [
    ("SCHEMA_VERSION", &["baseRev", "txId"]),
    ("CONFLICT", &["txId"]),
    ("INVALID_FORMAT", &["txId"]),
    ("UNBOUND_PLACEHOLDER", &["txId"]),
];

/// The keys each typed row's details declare (its `$defs` entry's `properties`) and those it
/// requires.
fn declared_keys() -> BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)> {
    let cat = catalogue();
    let open: BTreeSet<&str> = entries().filter(|e| e.open).map(|e| e.code).collect();
    let mut out = BTreeMap::new();
    for row in cat["codes"].as_array().unwrap() {
        let code = row["code"].as_str().unwrap();
        if open.contains(code) {
            continue;
        }
        let details = &row["details"];
        let schema = match details["$ref"].as_str() {
            Some(r) => &cat["$defs"][r.rsplit('/').next().unwrap()],
            None => details,
        };
        let keys = schema["properties"]
            .as_object()
            .map(|p| p.keys().cloned().collect())
            .unwrap_or_default();
        let required = schema["required"]
            .as_array()
            .map(|r| {
                r.iter()
                    .filter_map(|k| k.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        out.insert(code.to_string(), (keys, required));
    }
    out
}

#[test]
fn every_op_code_declares_the_stale_commit_relays() {
    let rows = declared_keys();
    let ops: Vec<&String> = rows
        .iter()
        .filter(|(_, (keys, _))| keys.contains("opIndex"))
        .map(|(code, _)| code)
        .collect();
    // The ops' own codes, 4a's and integration's: an empty or tiny set is a broken read.
    for code in ["ASSET_IN_USE", "CLIP_OVERLAP", "MASK_CYCLE", "NOT_FOUND"] {
        assert!(
            ops.iter().any(|c| *c == code),
            "{code} does not declare opIndex"
        );
    }
    let mut missing = Vec::new();
    for code in ops {
        let (keys, required) = &rows[code];
        let lacks: Vec<&str> = ["baseRev", "txId"]
            .into_iter()
            .filter(|k| !keys.contains(*k) || required.contains(*k))
            .collect();
        if !lacks.is_empty() {
            missing.push(format!("{code} lacks (or requires) {}", lacks.join(", ")));
        }
    }
    for (code, want) in NAMED {
        let (keys, required) = rows
            .get(code)
            .unwrap_or_else(|| panic!("{code} is not typed"));
        for k in want {
            if !keys.contains(*k) || required.contains(*k) {
                missing.push(format!("{code} lacks (or requires) {k}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "codes a stale commit's rebase can return must declare baseRev and txId optional:\n{}",
        missing.join("\n")
    );
}
