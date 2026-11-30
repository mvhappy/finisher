# fu-993-cowriter-flake

## Goal
Fix #993: agent-cowriter "rollback per author" flaked (line 388) in loaded full finisherd runs.

## Status
- Cause: run 2's a2 (parent) and the co-writer brief's c1 both commit the shared root at the
  head each read; whichever lands second is refused, so a2 (or c1) is missing.
- Fix (test only): c1 waits until a2 landed; assertions and production code unchanged.
- Repro (vi.mock holds a2 between snapshot and commit): fails before, passes after.

## Next step
- 10 full apps/finisherd vitest runs (--maxWorkers=3); then comment proof on #993.

## Blockers/questions
- None.

## Last verification
- agent-cowriter.test.ts 10x FIN_STRICT_TIMING=1: 10/10 pass.
