# l4-317-land-client-gates

## Goal
The land queue runs the client gates (client-path + skew in 3 shells, check-client-gates --report), strict, in the parallel tests group, with a pinned skew cache (#317).

## Status
- Merged integration again (88f438861): one import conflict in land-plan.test.mjs; land-client-gates.test.mjs fixture adapted (land-target-root.sh, land-submodules.sh stubs; waits made event-based for check-test-waits).

## Next step
- Submit through the queue; the red-run demo (#317) is lane d's.

## Blockers/questions
- None (fu-317-frame-gates has landed).

## Last verification
- `node --test scripts/land-*.test.mjs scripts/build-skew-client.test.mjs`: 185 pass (3 runs); shellcheck land-check.sh, land-presubmit-check.sh clean; gates --fast 33/33; check-test-waits clean; LAND_CHECK_PLAN: spec-only plans no client gates, a Rust change plans them in the tests group.
