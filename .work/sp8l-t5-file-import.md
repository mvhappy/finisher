# sp8l-t5-file-import (#938, 8L Task 5)

## Goal
Import commits as a command's transaction: `commit-tx.ts` extracted from `command-run.ts`, Decision 5 in `plugins/files/run.ts` (import half), tests `plugin-file-import.test.ts`.

## Status
- Done: extraction (2fb2209a7); import run and handler (321da72d2); review round 1 fixes (9bfbfa95e); round 2 fixes (a2ab55a93); round 3: write inside the hook, pre-write bound, record lookup on a failed call.
- Not wired: `makeFileRun` is registered with `fileKind({directions})` and served by `plugin.file.run` in Task 7 (wiring.ts, rpc.ts).

## Next step
Re-review of #938; Task 7 wires `makeFileRun` (wiring.ts, plugin.file.run).

## Blockers/questions
- None.

## Last verification
- Round 3 (load 6-8.6): finisherd tsc pass; vitest plugin-file-import + plugin-file-kind + plugins-command*: 8 files, 116 pass; red on a2ab55a93 shown; mutations (deduped, closed) fail their tests; fmt --check, clippy -p fin-node, gates.mjs (63) pass.
