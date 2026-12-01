# sp8l-t5-file-import (#938, 8L Task 5)

## Goal
Import commits as a command's transaction: `commit-tx.ts` extracted from `command-run.ts`, Decision 5 in `plugins/files/run.ts` (import half), tests `plugin-file-import.test.ts`.

## Status
- Done: extraction (2fb2209a7); import run and handler (321da72d2); review round 1 fixes (blockers 1-4, optionals 5-6).
- Not wired: `makeFileRun` is registered with `fileKind({directions})` and served by `plugin.file.run` in Task 7 (wiring.ts, rpc.ts).

## Next step
Re-review of #938; Task 7 wires `makeFileRun` (wiring.ts, plugin.file.run).

## Blockers/questions
- None.

## Last verification
- Round 1: finisherd tsc pass; vitest plugin-file-import + plugin-file-kind + plugins-command*: 8 files, 112 tests pass; cargo fmt --check, clippy -p fin-node -D warnings pass; gates.mjs all 63 pass.
