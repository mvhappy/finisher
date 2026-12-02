# sp8l-t5-file-import (#938, 8L Task 5)

## Goal
Import commits as a command's transaction: `commit-tx.ts` extracted from `command-run.ts`, Decision 5 in `plugins/files/run.ts` (import half), tests `plugin-file-import.test.ts`.

## Status
- Done: extraction (2fb2209a7); import run and handler (321da72d2); review round 1 fixes (9bfbfa95e); round 2 fixes (a2ab55a93); round 3 (f82de090b); round 4 (ffaffa82e); round 5 (5fbdbab84); round 6 (4125bab1f); round 7 (f3650beb5); round 8 (a6a19b552); round 9: a dying wait is a failed wait.
- Not wired: `makeFileRun` is registered with `fileKind({directions})` and served by `plugin.file.run` in Task 7 (wiring.ts, rpc.ts).

## Next step
Land #938 (queued, --skip-check; round-10 re-check: ready). Task 7 wires `makeFileRun` (wiring.ts, plugin.file.run).

## Blockers/questions
- None. Pre-existing flakes seen: #1027 (qos-promote), #1053 (warm-review; fails alone on integration 44690e119 too).
- Round-8 finding 3 rejected here (engine-wide terminal-write recovery, outside this diff): #1055.
- Round-9 finding 2 rejected (no issue): `writing` precedes tx.commit's workspace `realpath` checks, but every tx.commit caller (plugin.command.run included) runs that unbounded pre-store filesystem work; a hung project mount blocks any commit.

## Last verification
- Round 9 (load 8.5-20): finisherd tsc pass; vitest plugin-file-import, plugin-file-kind, all test/jobs: 32 files, 374 pass, 3 fail (#1027, #1053; isolation-attempts a_close_mid_isolation at load 20, 3/3 pass alone at load 6); gates.mjs (63) pass.
- Final, on t4 fix + integration merged: regen clean; cargo test fin-errors, fin-node file_stage; fmt; clippy fin-node; fin-node build:test; vitest 44 files 556 pass, 2 fail (#1027, #1053); tsc; gates 65/65.
