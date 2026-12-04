# a-flakes-purge-placed

Goal: fix flakes fin-node::ingest_finish remove_placed_takes_back_only_its_own_file and fin-journal::purge failed_never_purge_is_retried; land into sp4c-edit-breadth.

## Status
- Both fixes committed (inode reuse in the test; journal close timing out before reopen).

## Next step
- Resubmit (land submit --lane a --remote home --target sp4c-edit-breadth; land wait) once orch clears it.

## Blockers/questions
- Presubmit check OOM-killed 20:22 UTC during tests (not this branch); no test had failed.

## Last verification
- nextest --stress-count 200 of each test under CPU+fsync load: 200/200 both.
- purge.rs 12/12, ingest_finish.rs 21/21; cargo fmt --check clean.
- clippy -D warnings fin-journal+fin-node all targets, plain and test-hooks: clean; pnpm gates 66/66.
