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
  `Footprint.follows` now covers both (verified).

## Next step
- Full set (flock -o slots, pinned 1.99.1): part 1 (fmt, clippy, workspace tests) running;
  part 2 (pnpm test, `node scripts/gates.mjs`, test:gates, e2e, sandbox:suite) next; then
  the `fix(core): 7G batch D Task 9 OD review` commit. Only XCUT-17 and #19 may fail.
- After sp7g-d9h-rerun-mode passes review: merge it, un-ignore the two-hop tests, rerun.

## Blockers/questions
- Probe gaps (channel layout, pre-schema-5 rotation): Gitea issue #9.

## Last verification
- At 526c19d4: `asset_update` 24, `asset_update_history` 2 (+4 ignored), `conflict_rules`
  23, `ops_fonts` 10: PASS.
- At 1d0ba871 (pinned 1.99.1): fmt PASS, clippy PASS; workspace tests and part 2 pending.
