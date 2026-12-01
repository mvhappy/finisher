# sp8l-t5-file-import (#938, 8L Task 5)

## Goal
Import commits as a command's transaction: `commit-tx.ts` extracted from `command-run.ts`, Decision 5 in `plugins/files/run.ts` (import half), tests `plugin-file-import.test.ts`.

## Status
- Done: extraction (2fb2209a7); import run and handler with tests (7/7 green).
- Not wired: `makeFileRun` is registered with `fileKind({directions})` and served by `plugin.file.run` in Task 7 (wiring.ts, rpc.ts).

## Next step
Review of #938; Task 7 wires `makeFileRun` (wiring.ts, plugin.file.run).

## Blockers/questions
- None.

## Last verification
- After merging sp8l-t4-file-kind tip: finisherd tsc pass; vitest plugin-file-import + plugin-file-kind + plugins-command*: 8 files, 106 tests pass; gates.mjs: all 63 pass.
