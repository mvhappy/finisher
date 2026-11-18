# sp7g-d9-model

## Goal
Plan 7G Task 9: `asset.update` in the model (schema 8), with owner decisions OD3, OD11 (pins
follow the file) and OD12 (one op, no `asset.refresh`; format changes refused), recorded in
spec 7 §11.1, arch §8.5 and the plan's Decision 11.

## Status
- OD11/OD12 and the format reasons (`frameRateChanged`, `layoutChanged`) committed.
- Full verification set to run after the checkpoint.

## Next step
- Fix the clippy finding from the interrupted run, then run fmt, clippy, workspace tests,
  pnpm test, gates, test:gates and e2e.

## Blockers/questions
- None. Probe gaps (channel layout, pre-schema-5 rotation): Gitea issue #9.

## Last verification
- `asset_update`, `ops_table`, `conflict_rules`: PASS (24, 23, 4); every new check is
  covered by a test that fails without it.
- Interrupted full run: fmt PASS, `FIN_REQUIRE_SERVER=1 cargo test --workspace` PASS
  (551 suites), clippy FAIL (to fix); pnpm suites not reached.
