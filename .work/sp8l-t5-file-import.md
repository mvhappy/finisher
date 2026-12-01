# sp8l-t5-file-import (#938, 8L Task 5)

## Goal
Import commits as a command's transaction: `commit-tx.ts` extracted from `command-run.ts`, Decision 5 in `plugins/files/run.ts` (import half), tests `plugin-file-import.test.ts`.

## Status
- Done: extraction (2fb2209a7); import run and handler (321da72d2); review round 1 fixes (9bfbfa95e); round 2 fixes (a2ab55a93); round 3 (f82de090b); round 4: no timer over the commit (unbounded hooks), deadline cancels and waits a job in its hooks, lookup answers only its own record.
- Not wired: `makeFileRun` is registered with `fileKind({directions})` and served by `plugin.file.run` in Task 7 (wiring.ts, rpc.ts).

## Next step
Re-review of #938; Task 7 wires `makeFileRun` (wiring.ts, plugin.file.run).

## Blockers/questions
- None.

## Last verification
- Round 4 (load 19-23): finisherd tsc pass; vitest plugin-file-import, plugin-file-kind, plugins-command*, jobs/hooks, jobs/review9b, media-render-kind, media-matte-sweep: 12 files, 212 pass; red on f82de090b shown; fmt --check, clippy -p fin-node, gates.mjs (63) pass.
