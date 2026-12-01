# ri-t2-staging: remote ingest Task 2, the staging file and its resumable hash (#953, lane l3)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 2 (Batch A): fin-node
`ingest/` (`ingestOpen`, `ingestWrite`, `ingestResume`, `ingestDiscard`), native tests, the
`packages/fin-node` wrapper and its `.d.ts`.

## Status
- Review rounds 1-6 fixed; Codex re-review 7 confirms them. Its one Medium (a regression test of
  the fixture helpers under an inheritable Users/Everyone parent ACL) is rejected: it tests test
  scaffolding; `windows_root::a_root_others_may_read_is_refused` covers the product rule, and the
  helpers ran owner-only on a real Windows host at aed305b0e.
- Accepted departures: dir+bytes on resume/discard, cloned hasher, gathered sniff head, codes,
  per-OS split, hand-written `.d.ts`. Ids are `[a-z0-9_-]{1,64}` (contracts tightened too).

## Next step
- `land submit --lane l3 --task 953`, then `land wait` (first try: typecheck of test/ingest-hooks.ts, fixed).

## Blockers/questions
- None.

## Last verification
- aed305b0e on Windows (p3b): `cargo check -p fin-node --all-targets` clean; ingest_staging 33/33,
  serial 1/1, incl. `resume_with_a_folder_at_data_is_unsafe` and `windows_root::*`.
- aed305b0e on Linux: cargo test -p fin-node all ok; clippy -D warnings clean (with and without
  test-hooks); fmt clean; gates --fast 32 passed.
