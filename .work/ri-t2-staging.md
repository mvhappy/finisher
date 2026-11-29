# ri-t2-staging: remote ingest Task 2, the staging file and its resumable hash (#953, lane l3)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 2 (Batch A): fin-node
`ingest/{mod,staging}.rs` (`ingestOpen`, `ingestWrite`, `ingestResume`, `ingestDiscard`),
`tests/ingest_staging.rs`, the `packages/fin-node` wrapper and its `.d.ts`.

## Status
- Started: worktree from `sp4c-edit-breadth`; failing tests next.

## Next step
- Write the plan's 13 failing tests, then the implementation.

## Blockers/questions
- None.

## Owed (Windows)
- `staging_is_owner_only` and `staging_dir_link_refused` on Windows (owner-only ACL, reparse points): Task 12.

## Last verification
- None yet.
