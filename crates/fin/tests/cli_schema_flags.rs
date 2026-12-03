//! `fin schema --flags` (arch D54 Task 6, #230): every long flag of the command line, the
//! global ones included, without dashes, sorted. Committed as `packages/contracts/fin-flags.json`
//! (`scripts/check-registry.mjs`), from which `pnpm regen` mirrors fin-core's `CLI_FLAGS`.

use crate::support;

use support::{assert_error, fin, ok, real_tempdir};

#[test]
fn flags_export_lists_every_long_flag_sorted() {
    let (_guard, dir) = real_tempdir();
    let doc = ok(fin(&dir, &dir, &["schema", "--flags"]));
    assert_eq!(doc["version"], 1, "{doc}");
    let flags: Vec<&str> = doc["flags"]
        .as_array()
        .expect("flags")
        .iter()
        .map(|f| f.as_str().expect("a flag name"))
        .collect();
    let mut sorted = flags.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(flags, sorted, "sorted, without duplicates");
    // Global flags, a command's own and `fin schema`'s.
    for f in [
        "project", "dry-run", "idem-key", "track", "accept", "flags", "outputs",
    ] {
        assert!(flags.contains(&f), "--{f} is missing from {flags:?}");
    }
    assert!(flags.iter().all(|f| !f.starts_with('-')), "no dashes");
}

#[test]
fn flags_takes_nothing_else() {
    let (_guard, dir) = real_tempdir();
    for args in [
        &["schema", "--flags", "status"][..],
        &["schema", "--flags", "--registry"],
        &["schema", "--flags", "--outputs"],
        &["schema", "--flags", "--output"],
    ] {
        assert_error(&fin(&dir, &dir, args), 2, "USAGE");
    }
}
