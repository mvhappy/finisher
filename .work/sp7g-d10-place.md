# sp7g-d10-place: plan 7G Task 10 (linking and placing, limits, fin asset add|update)

## Goal
Workspace files placed into `assets/<stem>-<blake3:16>.<ext>` via `asset.probe {place}`; user files
linked; limits before probing (`limits.json`); commit refuses workspace paths; `fin asset update`.

## Status
- Code and tests written (fin-probe `place.rs`, fin-node `asset_place.rs`, fin-store
  `place_content_named`, fin-text `face_metrics`, finisherd `agent/workspace/*`, agent 0013,
  fin `limits.rs`, `asset_update.rs`, registry rows). Compiles; clippy clean on the changed crates.
- Paused (owner order 2026-11-21): checkpoint committed by the coordinator; a detached test job
  was still running in the worktree at pause time (its results are not recorded here).

## Next step
- Rerun unit tests (fin-probe, fin-store, fin-text, fin), build fin-node `build:test`, run
  asset-place, agent-store, asset-probe, agent-trust tests and fin's `cli_asset_add`/`cli_batch`; fix.
- Regenerate `registry.json`; mutants; *As built* note; full set.

## Blockers/questions
- none

## Last verification
- 2026-11-21: `tsc -p apps/finisherd` clean; clippy (changed crates) clean; fin unit tests 234/238
  (4 failures fixed since: missing `asset update` sample line, probe payload `place: true`), not rerun.
