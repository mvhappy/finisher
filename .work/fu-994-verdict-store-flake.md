# fu-994-verdict-store-flake

## Goal
Fix #994: verdict-store "a miss read while a store of its key runs" flaked in loaded full finisherd runs.

## Status
- Cause (inferred, repro not yet run): the lookup's readFile and the store's mkdir/writeFile/rename
  run on the libuv pool; under load the read can land after the rename, so lookup returns "pass".
- Fix (test only): a vi.mock of node:fs/promises holds the store's writeFile until the racing
  lookup has ended; assertions and production code unchanged.

## Next step
- Land through the queue; the issue closes on landing.
## Blockers/questions
- None.

## Last verification
- Repro (lookup readFile delayed 100 ms): before 3/3 failed, after 3/3 passed.
- verdict-store file 10x FIN_STRICT_TIMING=1: 10/10 passed.
- 10 full apps/finisherd runs (--maxWorkers=3): verdict-store passed in all 10.
