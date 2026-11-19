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
- After sp7g-d9h-rerun-mode passes review: merge it, un-ignore the two-hop tests, rerun.

## Blockers/questions
- `home/sp6e-j` also takes host API 1.5.0 (schema 7): the second to land takes 1.6
  (`HOST_API`, `PLUGIN_HOST_API`, the `MODEL_SCHEMAS` row) — coordinator's call.
- Probe gaps (channel layout, pre-schema-5 rotation): Gitea issue #9.

## Last verification
- Full set, pinned 1.99.1. At 9c1022e3: fmt PASS; clippy PASS; workspace tests 5209
  pass, 1 FAIL (branch-caused: schema 8 needs host API 1.5 + `MODEL_SCHEMAS` row,
  fixed a6d92e60; `fin-plugin-api` 95 PASS). At a6d92e60: `pnpm test` 1 FAIL
  (branch-caused: plugin-sdk `MODEL_SCHEMA` 7, fixed f5c7e4e8; its tests 27 PASS).
- At f5c7e4e8: gates 40/40 PASS; e2e PASS (4 of 20 scenarios skipped, no GPU);
  sandbox:suite 61 PASS, 0 fail (14 host skips); final `pnpm test` 5152 pass, 1 FAIL:
  `projects.test.ts` moved-project `LEASE_LOST`, passes alone and passed in the first
  run (flaky, not branch code).
