# sp8l-t5-file-import (#938, 8L Task 5)

## Goal
Import commits as a command's transaction: `commit-tx.ts` extracted from `command-run.ts`, Decision 5 in `plugins/files/run.ts` (import half), tests `plugin-file-import.test.ts`.

## Status
- Done: extraction (2fb2209a7); import run and handler (321da72d2); review round 1 fixes (9bfbfa95e); round 2 fixes (a2ab55a93); round 3 (f82de090b); round 4 (ffaffa82e); round 5: both waits recover a terminal job, per-hook bounds (prepare 600 s, onSucceeded none), waitJobs rechecks after registering.
- Not wired: `makeFileRun` is registered with `fileKind({directions})` and served by `plugin.file.run` in Task 7 (wiring.ts, rpc.ts).

## Next step
Re-review of #938; Task 7 wires `makeFileRun` (wiring.ts, plugin.file.run).

## Blockers/questions
- None. Pre-existing flakes seen: #1027 (qos-promote), #1053 (warm-review, filed here).

## Last verification
- Round 5 (load 8-14): finisherd tsc pass; vitest import, kind, plugins-command*, media-render-kind, media-matte-sweep, all test/jobs: 40 files, 509 pass, 2 fail (#1027, #1053; same on ffaffa82e's jobs files); fmt --check, clippy -p fin-node, gates.mjs (63) pass.
