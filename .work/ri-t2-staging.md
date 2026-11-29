# ri-t2-staging: remote ingest Task 2, the staging file and its resumable hash (#953, lane l3)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 2 (Batch A): fin-node
`ingest/{mod,staging}.rs` (`ingestOpen`, `ingestWrite`, `ingestResume`, `ingestDiscard`),
`tests/ingest_staging.rs`, the `packages/fin-node` wrapper and its `.d.ts`.

## Status
- Built (ee28b0ab3): 14 native tests (plan 13 + `short_first_chunk_sniffed_at_end`) pass; clippy, fmt clean.
- Departures (in the commit): `ingestResume`/`ingestDiscard` take `dir` (and `bytes`); hasher clone, not re-read.

## Next step
- Coordinator review, then `land submit` (not submitted).

## Blockers/questions
- None.

## Owed (Windows, Task 12)
- `staging_windows.rs` not compiled here (no Windows toolchain); `staging_dir_link_refused` and
  `staging_is_owner_only` are `cfg(unix)`: Windows rows (owner-only DACL, reparse points) owed.

## Last verification
- 2026-11-29, ee28b0ab3+: `cargo test -p fin-node --test ingest_staging` 14/14; clippy -p fin-node
  --all-targets -D warnings clean; fmt clean; `pnpm regen` x2 no change; vitest packages/fin-node
  30 files pass (after the ELF fixture fix); `gates.mjs --fast` 32 passed.
- land-check on b35d32b7b (merged with integration): all steps ok; its last step (`rust fin-node`,
  render_facts) hit the 2 h background limit and was rerun alone: 38 passed.
