# sp7g-d9-model

## Goal
Plan 7G Task 9: `asset.update` in the model (schema 8), with owner decisions OD3, OD11 (pins
follow the file) and OD12 (one op, no `asset.refresh`; format changes refused), recorded in
spec 7 §11.1, arch §8.5 and the plan's Decision 11.

## Status
- `home/sp7g-a1-groundwork` (d718df8a) merged; no schema or migration collision (integration
  is at schema 7 / DB 9, this branch 8 / m0010).
- OD review items written but not built yet: two-hop tests (`#[ignore]`, need
  sp7g-d9h-rerun-mode), rebase-beside-pins tests, face-index preference, fix text, docs.

## Next step
- When a heavy slot frees: run `asset_update_history -- --include-ignored`, confirm the
  two-hop tests fail as predicted and the rest pass; then the full set.
- After sp7g-d9h-rerun-mode passes review: merge it, un-ignore the two-hop tests, rerun.

## Blockers/questions
- Host overloaded (load ~68, swap exhausted, four other worktrees building): the first build
  was stopped at the 30-minute limit.
- Probe gaps (channel layout, pre-schema-5 rotation): Gitea issue #9.

## Last verification
- At 26db36aa: clippy PASS; `asset_update` PASS (24); workspace tests PASS (551) before the
  clippy fix. Nothing built since the merge.
