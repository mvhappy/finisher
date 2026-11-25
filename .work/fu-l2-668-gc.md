# fu-l2-668-gc

Goal: #668 items 1 (handle-relative workspace scan) and 6 (committedPaths read incrementally).
Status: item 1 committed (fin-probe `tree_scan.rs`); item 6 in progress (`history.ts` cache).
Next step: item 6 tests and cache; full targeted verification; push to `home`.
Blockers/questions: none.
Owed: Windows runtime of the new scan (and `gc_reparse_point_not_followed`) to #689.
Last verification: `cargo test -p fin-probe` 132 passed; clippy -D warnings (linux + windows-gnu) clean; fmt clean.
