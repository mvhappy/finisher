//! Prints the error catalogue as JSON (`packages/core-types/scripts/generate-errors.mjs` writes
//! it to `packages/contracts/errors.json` and generates `src/generated/errors.ts` from it).
//! `-- --ledger` rewrites `tests/data/classes.txt` instead: sorted, each line once, every row's
//! line added. Deterministic: sorted, no timestamps.

use std::path::Path;

fn main() {
    if std::env::args().any(|a| a == "--ledger") {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/classes.txt");
        let existing = std::fs::read_to_string(&path).unwrap_or_default();
        if let Err(e) = std::fs::write(&path, fin_errors::ledger(&existing)) {
            eprintln!("cannot write {}: {e}", path.display());
            std::process::exit(1);
        }
        return;
    }
    let doc = fin_errors::catalogue();
    match serde_json::to_string_pretty(&doc) {
        Ok(text) => println!("{text}"),
        Err(e) => {
            eprintln!("cannot encode the catalogue: {e}");
            std::process::exit(1);
        }
    }
}
