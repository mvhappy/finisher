# xcut-230-fin-node-barrel

## Goal
Task 10 of docs/superpowers/plans/2026-11-23-arch-registries.md (#230, XCUT-8): packages/fin-node
`index.js` and `index.d.ts` only re-export feature files (sorted `export *` lines).

## Status
- Step 1 inventory: in the refactor commit body.
- Step 2 pin: test/exports-pin.test.ts (runtime names; type pin via `tsc -p packages/fin-node`).
- Step 3 move: in progress.

## Next step
Verify (vitest packages/fin-node, finisherd typecheck, check-pack-files, gates), commit, push.

## Blockers/questions
- none

## Last verification
- tsc -p packages/fin-node: clean (old barrel, with the pin).
