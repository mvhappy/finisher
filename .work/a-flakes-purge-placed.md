# a-flakes-purge-placed

Goal: fix flakes fin-node::ingest_finish remove_placed_takes_back_only_its_own_file and fin-journal::purge failed_never_purge_is_retried; carry the land fix from a-land-disk-clean (target dir made again after the disk step's cargo clean); land into sp4c-edit-breadth.

## Status
- Both flake fixes committed; a-land-disk-clean (9c95a7a63) merged in.

## Next step
- land submit --lane a --remote home --target sp4c-edit-breadth; land wait --timeout 300m (no LAND_CHECK_SERIAL, per orch).

## Blockers/questions
- None (L4 raised HEAVY_MEMORY_MAX to 10G for presubmit scopes).

## Last verification
- nextest --stress-count 200 of each flaky test under CPU+fsync load: 200/200 both.
- purge.rs 12/12, ingest_finish.rs 21/21; cargo fmt --check clean.
- clippy -D warnings fin-journal+fin-node all targets, plain and test-hooks: clean; pnpm gates 66/66.
- After the merge of f24939bb0: node --test scripts/land-plan.test.mjs 43/43; gates --fast 36/36.
