# sp7g-d10-place: plan 7G Task 10 (linking and placing, limits, fin asset add|update)

## Goal
Workspace files placed into `assets/<stem>-<blake3:16>.<ext>` via `asset.probe {place}`; user files
linked; limits before probing (`limits.json`); commit refuses workspace paths; `fin asset update`.

## Status
- Implemented, merged with sp4c-edit-breadth; review fixes B1, S1-S5 done (see the fix commit).
- Merge rule (needs owner/reviewer confirmation): a `tx.commit {dryRun}` naming a workspace path is
  refused like a real commit; a dry run never sets a placement's `committedAt`.

## Next step
- Run `rtk pnpm e2e` (plan's Step 3), then review and merge into the integration branch.

## Open items (for Task 11 `workspace gc` unless fixed sooner)
- gc must check the project's asset paths (every branch and history) before deleting a placement:
  the commit lands before `committedAt` is marked, so a crash between leaves a committed copy unmarked.
- gc clears `.finisher/tmp/place/`: an interrupted placing removes its staging file, but the native
  stage runs on and may write it again.
- The workspace lock is held through the whole stage and probe (up to a 2 GiB copy); other placings
  and placement-naming commits of the project wait.
- A placed `assets/` file whose `asset_placements` row write fails is left unrecorded (gc lists
  only rows): gc should also list `assets/` files no row and no asset names.
- A catalogued library file may be hydrated before its size limit is checked (the size comes from
  the probe's answer).

## Blockers/questions
- Windows-only `placed_by_copy_not_link` has not run (no Windows host used).

## Last verification
- 2026-11-22 before the review fixes: full set green (see the previous handoff in git log).
- After the fixes (host load 50-77): vitest asset-place + chain-asset-paths 29/31, the 2 failures
  test/hook timeouts from server starts under load; the chain reach gate and the restart test's
  timeout came after. NOT yet rerun: those two files, agent-store, asset-probe, agent-trust,
  tx-dry-run, tsc finisherd, fin cli_asset_add/cli_batch, `node scripts/gates.mjs`.
  check-file-size clean. No Rust changed (clippy/unit runs not needed for this commit).
