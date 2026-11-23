//! The catalogue's own rules (#323): unique codes, the code grammar, the append-only ledger
//! (`tests/data/classes.txt`) and the shrink-only list of untyped codes (`tests/data/untyped.txt`).

use std::collections::BTreeMap;

use fin_errors::{Class, entries};

fn data(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// Every ledger line is a row with that class; every row is a line; the file is sorted and
/// holds each code once (what `export_catalogue -- --ledger` writes).
#[test]
fn ledger_holds() {
    let text = data("classes.txt");
    let rows: BTreeMap<&str, Class> = entries().map(|e| (e.code, e.class)).collect();
    let mut lines = Vec::new();
    for line in text.lines() {
        let (code, class) = line.split_once('\t').unwrap_or_else(|| panic!("not CODE<TAB>class: {line:?}"));
        let class: Class = class.parse().unwrap();
        match rows.get(code) {
            None => panic!("no row for {code} (the ledger never loses a code: retire it instead)"),
            Some(c) if *c != class => panic!("{code} changed class: {class} in the ledger, {c} in its row"),
            Some(_) => {}
        }
        lines.push(code);
    }
    let mut sorted = lines.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(lines, sorted, "classes.txt is not sorted or repeats a code: run `cargo run -p fin-errors --example export_catalogue -- --ledger`");
    for code in rows.keys() {
        assert!(lines.binary_search(code).is_ok(), "{code} has no ledger line: run `cargo run -p fin-errors --example export_catalogue -- --ledger`");
    }
}
