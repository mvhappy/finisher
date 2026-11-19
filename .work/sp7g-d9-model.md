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
- Verify f5c7e4e8 (plugin-sdk index, finisherd plugins-models-enable), then part 2: `pnpm test`, `node scripts/gates.mjs`, `pnpm e2e`, `pnpm sandbox:suite`, final `pnpm test`.
- After sp7g-d9h-rerun-mode passes review: merge it, un-ignore the two-hop tests, rerun.

## Blockers/questions
- `home/sp6e-j` also takes host API 1.5.0 (schema 7): the second to land takes 1.6
  (`HOST_API`, `PLUGIN_HOST_API`, the `MODEL_SCHEMAS` row) — coordinator's call.
- Probe gaps (channel layout, pre-schema-5 rotation): Gitea issue #9.

## Last verification
- At 526c19d4: `asset_update` 24, `asset_update_history` 2 (+4 ignored), `conflict_rules`
  23, `ops_fonts` 10: PASS.
- At 9c1022e3 (pinned 1.99.1): fmt PASS, clippy PASS; workspace tests 5209 pass, 1 FAIL
  (`host_api_features::the_model_vocabulary_is_part_of_the_host_api`, branch-caused:
  schema 8 lacked host API 1.5 and a `MODEL_SCHEMAS` row; fixed in a6d92e60).
- At a6d92e60: `cargo test -p fin-plugin-api` 95 PASS; `pnpm test` 5152 pass, 1 FAIL
  (plugin-sdk `MODEL_SCHEMA` still 7, branch-caused; fixed in f5c7e4e8).
