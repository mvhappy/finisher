# ri-t2-staging: remote ingest Task 2, the staging file and its resumable hash (#953, lane l3)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 2 (Batch A): fin-node
`ingest/{mod,staging}.rs` (`ingestOpen`, `ingestWrite`, `ingestResume`, `ingestDiscard`),
`tests/ingest_staging.rs`, the `packages/fin-node` wrapper and its `.d.ts`.

## Status
- Built (ee28b0ab3): 14 native tests (plan 13 + `short_first_chunk_sniffed_at_end`) pass; clippy, fmt clean.
- Departures (in the commit): `ingestResume`/`ingestDiscard` take `dir` (and `bytes`); hasher clone, not re-read.

## Next step
- Package tests (`packages/fin-node`), `pnpm regen` x2, gates --fast, merge integration, land-check.

## Blockers/questions
- None.

## Owed (Windows)
- `staging_is_owner_only` and `staging_dir_link_refused` on Windows (owner-only ACL, reparse points): Task 12.

## Last verification
- None yet.
