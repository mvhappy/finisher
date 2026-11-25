# l4-542-543-chain-paths

## Goal
- #542: library.add adds exactly the root the chain checked (fin-node mismatch refused).
- #543: every chain resolver canonicalises in UTF-8 form; no UTF-8 spelling is INVALID_REQUEST notUtf8.

## Status
- Both fixes and tests done; awaiting the coordinator's review and landing into sp4c-edit-breadth.

## Next step
- Coordinator review; then merge (this file goes with the merge commit).

## Blockers/questions
- None.

## Last verification
- tsc -p apps/finisherd/tsconfig.json --noEmit: clean.
- vitest: chain*.test.ts, chain-not-utf8, media-folder-map, device-roots, test/library/ (incl. add-checked-root): 30 files, 300 tests passed.
