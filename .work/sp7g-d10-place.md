# sp7g-d10-place: plan 7G Task 10 (linking and placing, limits, fin asset add|update)

## Goal
Workspace files placed into `assets/<stem>-<blake3:16>.<ext>` via `asset.probe {place}`; user files
linked; limits before probing (`limits.json`); commit refuses workspace paths; `fin asset update`.

## Status
- Implemented, merged with sp4c-edit-breadth, tests green, mutants killed, *As built* note written.
- Merge rule (needs owner/reviewer confirmation): a `tx.commit {dryRun}` naming a workspace path is
  refused like a real commit; a dry run never sets a placement's `committedAt`.

## Next step
- Run `rtk pnpm e2e` (plan's Step 3), then review and merge into the integration branch.

## Blockers/questions
- Windows-only `placed_by_copy_not_link` has not run (no Windows host used).

## Last verification
- 2026-11-22: unit fin-probe 13, fin-store 148, fin-text 11, fin bins 242; vitest asset-place,
  agent-store, asset-probe, agent-trust, tx-dry-run 51/51; cli_asset_add 7/7, cli_batch 22/22;
  clippy -D warnings (changed crates), tsc finisherd, check-file-size clean; `node scripts/gates.mjs` all 50 passed.
