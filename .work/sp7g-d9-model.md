# sp7g-d9-model

## Goal
Plan 7G Task 9: `asset.update` in the model (schema 8), with owner decisions OD3, OD11 (pins
follow the file) and OD12 (one op, no `asset.refresh`; format changes refused), recorded in
spec 7 §11.1, arch §8.5 and the plan's Decision 11.

## Status
- `home/sp7g-a1-groundwork` (d718df8a) merged; no schema or migration collision.
- Two-hop tests (merge-merge, pick-merge; pin move, stream gain): all four fail as
  predicted at the second hop (`br`'s copy of the undo re-runs as `Client`: `INVALID_OP
  pins`, `streamsMissing`); kept `#[ignore]` for sp7g-d9h-rerun-mode.
- Update over an unpin: `REMOVED`, then `SAME_PARAM` (unpin touches `sha256`);
  `Footprint.follows` now covers both; rerun pending.

## Next step
- Rerun `asset_update_history -- --include-ignored`; keep the two-hop tests ignored if they
  fail as predicted; then the full set and the `fix(core): 7G batch D Task 9 OD review`
  commit.
- After sp7g-d9h-rerun-mode passes review: merge it, un-ignore the two-hop tests, rerun.

## Blockers/questions
- Host overloaded (load ~68, swap exhausted, four other worktrees building): the first build
  was stopped at the 30-minute limit.
- Probe gaps (channel layout, pre-schema-5 rotation): Gitea issue #9.

## Last verification
- At 26db36aa: clippy PASS; `asset_update` PASS (24); workspace tests PASS (551) before the
  clippy fix. Nothing built since the merge.
