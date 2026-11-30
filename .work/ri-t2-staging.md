# ri-t2-staging: remote ingest Task 2, the staging file and its resumable hash (#953, lane l3)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 2 (Batch A): fin-node
`ingest/` (`ingestOpen`, `ingestWrite`, `ingestResume`, `ingestDiscard`), native tests, the
`packages/fin-node` wrapper and its `.d.ts`.

## Status
- Codex review FIX (8 items) fixed; re-review FIX (7 items) fixed test-first: 9aeaeeccb
  (Windows items 1, 4), fe2b451e1 (items 2, 3, 5, 6, 7).
- Accepted departures: dir+bytes on resume/discard, cloned hasher, gathered sniff head, codes,
  per-OS split, hand-written `.d.ts`. Ids are `[a-z0-9_-]{1,64}` (contracts tightened too).

## Next step
- Coordinator re-review, then `land submit` (not submitted).

## Blockers/questions
- None.

## Owed (Windows, lane p3b)
- Rerun at 9aeaeeccb or later: `cargo check -p fin-node --all-targets`,
  `cargo test -p fin-node --test ingest_staging` (now includes
  `discard_refuses_a_tampered_staging_file`).
- Windows rows with no test yet: a junction at the session folder or `data` refused, the DACL
  read by handle, discard of a junction removes the link only.

## Last verification
- fe2b451e1: cargo test -p fin-node all ok (ingest_staging 27, serial 2, cleanup 2); clippy
  -p fin-node -p fin-registry --all-targets -D warnings clean (and fin-node --features
  test-hooks); fmt clean; `pnpm regen` x2 no change; vitest packages/fin-node + contracts
  ingest: 31 files, 263 passed, 1 skipped; gates --fast 32 passed. Windows and macOS OS files
  clippy-clean in a scratch crate (msvc, darwin).
- land-check (heavy) on 182b7f2ba (fe2b451e1 merged with sp4c-edit-breadth): all 20 steps ok.
