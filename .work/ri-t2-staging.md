# ri-t2-staging: remote ingest Task 2, the staging file and its resumable hash (#953, lane l3)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 2 (Batch A): fin-node
`ingest/` (`ingestOpen`, `ingestWrite`, `ingestResume`, `ingestDiscard`), native tests, the
`packages/fin-node` wrapper and its `.d.ts`.

## Status
- Built (ee28b0ab3); Codex review FIX, all 8 items fixed test-first (14cd148d9, a7dc83987).
- Accepted departures: dir+bytes on resume/discard, cloned hasher, gathered sniff head, codes,
  per-OS split, hand-written `.d.ts`. Ids are `[a-z0-9_-]{1,64}` (contracts tightened too).

## Next step
- Coordinator re-review, then `land submit` (not submitted).

## Blockers/questions
- None.

## Owed (Windows, lane p3b)
- Second Windows run at a7dc83987 or later: `cargo check -p fin-node --all-targets` and
  `cargo check -p fin-registry --all-targets` (new NtCreateFile staging, `OwnerOnly`,
  `check_handle`), `cargo test -p fin-node --test ingest_staging`.
- Windows rows with no test yet: a junction at the session folder or `data` refused, a hard-linked
  `data` refused, the DACL read by handle, discard of a junction removes the link only.

## Last verification
- 2026-11-29, a7dc83987: ingest_staging 25/25, ingest_staging_serial 1/1; clippy -p fin-node
  -p fin-registry --all-targets -D warnings clean; fmt clean; `pnpm regen` x2 no change;
  vitest packages/fin-node + contracts ingest: 31 files, 263 passed, 1 skipped; gates --fast 32.
- land-check (heavy) on 0af606cc8: every step ok except `rust tests` (fin-store
  `newer_format_then_readable_again_is_writable_by_plain_polls`: a release flake, 1 of 3 alone, no
  fin-store change here, filed #988) and `tree clean` (this file edited mid-run; dc095ad28).
