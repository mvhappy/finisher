# l4-781-hooks-config

## Goal
#781: hook dispatch reads a trusted project's hooks file, the files its hooks name and their real paths in the path worker (never on the event loop); late fails closed.

## Status
- Re-check of 7fd4059f1 addressed (stand-ins bind persons' PreCommand only for principals: all; total observe cap; warning status).

## Next step
- L4 coordinator re-check, then merge into sp4c-edit-breadth (closes #781).

## Blockers/questions
- none

## Last verification
- tsc -p apps/finisherd clean; gates file-size, module-escapes, strip-types, cloud-imports pass.
- vitest, 16 files (hooks-*, plugins-hooks, plugin-hook-kind, media-render-hooks, agent-saved-prompts, contracts audit/hooks): 290 passed, 4 skipped.
- Not run: Windows, macOS (dead-mount tests use mkfifo).
