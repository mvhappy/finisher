# arch-303-seen-fixes

## Goal
The seen-rev judgment (#303 Task 2) as a state judgment: `rebase::Judge`
(`seen_judge.rs`, `seen_reads.rs`), the diff judgment deleted.

## Status
- Judgment done in fin-core; store wiring (Task 3) open.
- #582 closable once this lands (`mixed_appends_in_one_record_pass`).

## Next step (Task 3, store)
- Build the window's frames from the head down with each record's stored `inverse` (as
  `rebase::rewind` does) and call `Judge::step` per record; an inverse that fails to apply is
  `CONFLICT {reason: SEEN_TOO_OLD}`.
- Pass `Window::mode` with the mode the store applied the tx in.
- Fresh apply of op `k` failed: `Judge::failed_op(tx, k, window)`, else the apply error.
- Benchmark (release, `tests/seen_rev_bench.rs`, ignored): 4096 records, 2000 items on 20
  tracks: 2.04 s (rewind 1.84 s, of which project clones `apply.rs:174` 1.16 s; judge steps
  0.20 s). The clone dominates; not optimised yet.

## Blockers/questions
- None.

## Last verification
- `cargo test -p fin-core` (1190 passed), clippy `--all-targets -D warnings`, `cargo fmt
  --check`, `node scripts/check-file-size.mjs`: green; seen props at 40000 cases: green.
