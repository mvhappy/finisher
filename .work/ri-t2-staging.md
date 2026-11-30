# ri-t2-staging: remote ingest Task 2, the staging file and its resumable hash (#953, lane l3)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 2 (Batch A): fin-node
`ingest/` (`ingestOpen`, `ingestWrite`, `ingestResume`, `ingestDiscard`), native tests, the
`packages/fin-node` wrapper and its `.d.ts`.

## Status
- Codex review FIX (8 items) fixed; re-review FIX (7 items) fixed test-first: 9aeaeeccb
  (Windows items 1, 4), fe2b451e1 (items 2, 3, 5, 6, 7); re-review 3 (6 items): 590402573;
  re-review 4 (ruling: same-uid races out of scope; poisoning): 090a106b4; re-review 5
  (items 1-3) + Windows root test: aedeac1fa; re-review 6 (3 items): this commit.
- Accepted departures: dir+bytes on resume/discard, cloned hasher, gathered sniff head, codes,
  per-OS split, hand-written `.d.ts`. Ids are `[a-z0-9_-]{1,64}` (contracts tightened too).

## Next step
- Coordinator runs the land-check on pc-worker, then re-review; `land submit` (not submitted).

## Blockers/questions
- None.

## Owed (Windows, lane p3b)
- aedeac1fa passed on Windows (p3b): `cargo check -p fin-node --all-targets` clean; ingest_staging
  32/32, serial 1/1, incl. `windows_root::*` (symlink row ran, Developer Mode on) and
  `discard_removes_a_link_at_data_not_its_target`.
- Rerun at aed305b0e or later: `cargo test -p fin-node --features test-hooks --test
  ingest_staging --test ingest_staging_serial`. New since aedeac1fa: Windows `reopen` without
  FILE_NON_DIRECTORY_FILE (`resume_with_a_folder_at_data_is_unsafe`), owner-only test roots.
  The msvc target is not compiled here (ring/blake3 need an MSVC C compiler).

## Last verification
- This commit: cargo test -p fin-node all ok (ingest_staging 34, serial 3, cleanup 2); clippy
  -p fin-node --all-targets -D warnings clean (with and without test-hooks); fmt clean; gates
  --fast 32 passed. No TS or `.d.ts` change, so regen/vitest not rerun.
