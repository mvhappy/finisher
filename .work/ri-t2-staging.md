# ri-t2-staging: remote ingest Task 2, the staging file and its resumable hash (#953, lane l3)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 2 (Batch A): fin-node
`ingest/` (`ingestOpen`, `ingestWrite`, `ingestResume`, `ingestDiscard`), native tests, the
`packages/fin-node` wrapper and its `.d.ts`.

## Status
- Codex review FIX (8 items) fixed; re-review FIX (7 items) fixed test-first: 9aeaeeccb
  (Windows items 1, 4), fe2b451e1 (items 2, 3, 5, 6, 7); re-review 3 (6 items): 590402573;
  re-review 4 (ruling: same-uid races out of scope; poisoning): 090a106b4.
- Accepted departures: dir+bytes on resume/discard, cloned hasher, gathered sniff head, codes,
  per-OS split, hand-written `.d.ts`. Ids are `[a-z0-9_-]{1,64}` (contracts tightened too).

## Next step
- Coordinator runs the land-check on pc-worker, then re-review; `land submit` (not submitted).

## Blockers/questions
- None.

## Owed (Windows, lane p3b)
- Rerun at 090a106b4 or later: `cargo test -p fin-node --test ingest_staging --test
  ingest_staging_serial` (the serial binary now runs on Windows; the root needs an owner-only DACL).

## Last verification
- 090a106b4: cargo test -p fin-node all ok (ingest_staging 29, serial 3, cleanup 2); clippy
  -p fin-node -p fin-registry --all-targets -D warnings clean (and --features test-hooks); fmt
  clean; `pnpm regen` x2 no change; vitest packages/fin-node + contracts ingest: 32 files, 265
  passed, 1 skipped; gates --fast 32; OS files clippy-clean for msvc and darwin (scratch crate).
