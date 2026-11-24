# arch-303-seen-fixes

## Goal
The seen-rev judgment (#303 Task 2) as a state judgment: `rebase::Judge`
(`seen_judge.rs`, `seen_reads.rs`), the diff judgment deleted.

## Status
- Judgment done in fin-core; store wiring (Task 3) open.
- #582 closable once this lands (`mixed_appends_in_one_record_pass`).
- Decided: an append raced by another author's append after the base is refused by the
  identity rule (`remap_conflict`), a re-read and a retry; before the base it passes.

## Next step (Task 3, store)
- Rebuild the window's frames from the head down with each record's stored `inverse` (as
  `rebase::rewind`), calling `Judge::step` per record; take the base from that rewind (the
  judge checks it equals `window.base`) and call `finish()` (errors unless all stepped).
  An inverse that fails to apply: `CONFLICT {reason: SEEN_TOO_OLD}`.
- Inverses are replayed at `SCHEMA_VERSION`: confirm stored inverses of folded undo/redo and
  merge records are exact and upgraded with their records.
- Pass `Window::mode` with the mode the store applied the tx in.
- Fresh apply of op `k` failed: `Judge::failed_op(tx, k, window)`, else the apply error.
- `SEEN_WINDOW_MAX` stays as it is pending the owner's decision on the benchmark
  (`tests/seen_rev_bench.rs`, release): 4096 records, 2000 items on 20 tracks, 1.97 s
  (rewind 1.77 s, of which project clones `apply.rs:174` 1.05 s; judge steps 0.20 s).

## Blockers/questions
- None.

## Last verification
- `cargo test -p fin-core` (1203 passed, 1 ignored), clippy `--all-targets -D warnings`,
  `cargo fmt --check`, `node scripts/check-file-size.mjs`: green; seen props at 50000 cases:
  green (commutation 11989 checked, put-back 11534 checked; escapes under 0.3%).
